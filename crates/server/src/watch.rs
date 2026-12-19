//! Filesystem watching for registered library roots.
//!
//! Change notifications only choose what to reconcile. They feed the same
//! scanner as interval and manual scans, which adds and updates records and
//! never removes them, so a missing, empty or replaced mount cannot delete
//! anything. A removed file leaves its record, as a full scan does.
//!
//! Work is bounded:
//! - events queue in a bounded channel, and an overflow schedules full scans;
//! - each library keeps at most [`MAX_PATHS`] pending paths, past which it
//!   gets one full scan instead;
//! - reconciliation waits for quiet ([`Config::watch`](crate::Config)), but at
//!   most [`MAX_WAIT_FACTOR`] times that after the first change;
//! - it holds the single scan permit, so it never runs beside another scan;
//! - watch setup is blocking (a recursive watch walks the tree), so it runs on
//!   the tracked blocking pool with a time bound, one call at a time.
//!
//! Watching is best effort. A root that cannot be watched (unavailable, or out
//! of kernel watches) is logged and retried at the next resync, and interval
//! scans still run. Network filesystems may not report remote changes.

use crate::{App, scan};
use notify::{
    Event, EventKind, RecursiveMode, Watcher,
    event::{ModifyKind, RenameMode},
};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
use tokio::sync::mpsc;

/// Pending paths per library before it falls back to one full scan.
pub const MAX_PATHS: usize = 256;
/// Queued notifications before an overflow schedules full scans.
const QUEUE: usize = 4096;
/// The longest a busy library waits, as a multiple of the quiet period.
pub const MAX_WAIT_FACTOR: u32 = 10;
/// Bound for one blocking watch or unwatch call.
const WATCH_TIMEOUT: Duration = Duration::from_secs(60);
/// How often registered roots are re-checked for new libraries or a mount
/// that was replaced or came back.
const RESYNC: Duration = Duration::from_secs(60);

/// A watched root and the identity of the directory the watch was placed on.
struct Watched {
    root: PathBuf,
    music: bool,
    identity: Option<(u64, u64)>,
}

/// Changes waiting for a quiet period before reconciliation.
#[derive(Default)]
struct Pending {
    paths: Vec<PathBuf>,
    full: bool,
    first: Option<Instant>,
    last: Option<Instant>,
}

impl Pending {
    fn touch(&mut self, now: Instant) {
        self.first.get_or_insert(now);
        self.last = Some(now);
    }
    fn add(&mut self, path: PathBuf, now: Instant) {
        self.touch(now);
        if self.full || self.paths.iter().any(|p| path.starts_with(p)) {
            return;
        }
        self.paths.retain(|p| !p.starts_with(&path));
        if self.paths.len() >= MAX_PATHS {
            self.full = true;
            self.paths.clear();
        } else {
            self.paths.push(path);
        }
    }
    fn everything(&mut self, now: Instant) {
        self.touch(now);
        self.full = true;
        self.paths.clear();
    }
    fn due(&self, now: Instant, quiet: Duration) -> bool {
        match (self.first, self.last) {
            (Some(first), Some(last)) => {
                now.duration_since(last) >= quiet
                    || now.duration_since(first) >= quiet * MAX_WAIT_FACTOR
            }
            _ => false,
        }
    }
}

#[cfg(unix)]
fn identity(path: &Path) -> Option<(u64, u64)> {
    use std::os::unix::fs::MetadataExt;
    std::fs::symlink_metadata(path)
        .ok()
        .filter(|m| m.is_dir())
        .map(|m| (m.dev(), m.ino()))
}
#[cfg(not(unix))]
fn identity(path: &Path) -> Option<(u64, u64)> {
    std::fs::symlink_metadata(path)
        .ok()
        .filter(|m| m.is_dir())
        .map(|_| (0, 0))
}

/// What a notification asks for: nothing, a path or a whole rescan.
enum Change {
    Ignore,
    Path,
    Rescan,
}

fn classify(event: &Event) -> Change {
    if event.need_rescan() {
        return Change::Rescan;
    }
    match event.kind {
        // Removal never deletes records, and the old name of a rename is a
        // removal. Reads change nothing.
        EventKind::Remove(_)
        | EventKind::Access(_)
        | EventKind::Modify(ModifyKind::Name(RenameMode::From)) => Change::Ignore,
        EventKind::Create(_) | EventKind::Modify(_) | EventKind::Any | EventKind::Other => {
            Change::Path
        }
    }
}

/// The registered library whose root holds `path`; the deepest, if legacy
/// databases registered overlapping roots.
fn owner<'a>(watched: &'a HashMap<i64, Watched>, path: &Path) -> Option<(i64, &'a Watched)> {
    watched
        .iter()
        .filter(|(_, w)| path.starts_with(&w.root))
        .max_by_key(|(_, w)| w.root.components().count())
        .map(|(id, w)| (*id, w))
}

/// Runs a blocking watch operation with a bound. While an earlier operation is
/// still stuck past its bound, later ones are skipped rather than queue more
/// blocked threads behind the watcher lock.
async fn blocking_watch(
    app: &App,
    watcher: &Arc<Mutex<notify::RecommendedWatcher>>,
    busy: &Arc<AtomicBool>,
    op: impl FnOnce(&mut notify::RecommendedWatcher) -> notify::Result<()> + Send + 'static,
) -> Result<(), String> {
    struct Busy(Arc<AtomicBool>);
    impl Drop for Busy {
        fn drop(&mut self) {
            self.0.store(false, Ordering::Release);
        }
    }
    if busy.swap(true, Ordering::AcqRel) {
        return Err("earlier watch setup still running".into());
    }
    let held = Busy(busy.clone());
    let watcher = watcher.clone();
    let result = crate::media::bounded_blocking(
        &app.tasks,
        WATCH_TIMEOUT,
        ("watch setup timed out", "watch worker failed"),
        move || {
            let _held = held;
            let mut watcher = watcher
                .lock()
                .map_err(|_| std::io::Error::other("watcher lock poisoned"))?;
            op(&mut watcher).map_err(std::io::Error::other)
        },
    )
    .await;
    match result {
        Ok(Ok(())) => Ok(()),
        Ok(Err(error)) => Err(error.to_string()),
        Err(error) => Err(error.1),
    }
}

/// Starts watching registered library roots until shutdown. Does nothing when
/// watching is disabled.
pub fn start(app: Arc<App>) {
    let Some(quiet) = app.config.watch else {
        return;
    };
    let (tx, mut rx) = mpsc::channel::<notify::Result<Event>>(QUEUE);
    let overflow = Arc::new(AtomicBool::new(false));
    let lost = overflow.clone();
    let watcher = match notify::recommended_watcher(move |event| {
        if tx.try_send(event).is_err() {
            lost.store(true, Ordering::Release);
        }
    }) {
        Ok(watcher) => Arc::new(Mutex::new(watcher)),
        Err(error) => {
            tracing::warn!(%error, "filesystem watching unavailable; interval scans continue");
            return;
        }
    };
    let task = app.clone();
    app.tasks.spawn(async move {
        let app = task;
        let busy = Arc::new(AtomicBool::new(false));
        let mut watched: HashMap<i64, Watched> = HashMap::new();
        let mut pending: HashMap<i64, Pending> = HashMap::new();
        let mut resync = tokio::time::interval(RESYNC);
        let mut flush = tokio::time::interval(quiet.min(Duration::from_secs(1)));
        flush.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        resync.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tokio::select! {
                _ = app.cancel.cancelled() => break,
                _ = resync.tick() => {
                    sync_roots(&app, &watcher, &busy, &mut watched, &mut pending).await;
                }
                _ = app.watch_refresh.notified() => {
                    sync_roots(&app, &watcher, &busy, &mut watched, &mut pending).await;
                }
                event = rx.recv() => {
                    let Some(event) = event else { break };
                    let now = Instant::now();
                    match event {
                        Ok(event) => match classify(&event) {
                            Change::Ignore => {
                                // A removed or replaced root needs a new watch.
                                if event.paths.iter().any(|p| watched.values().any(|w| &w.root == p)) {
                                    sync_roots(&app, &watcher, &busy, &mut watched, &mut pending).await;
                                }
                            }
                            Change::Rescan => for path in &event.paths {
                                if let Some((id, _)) = owner(&watched, path) {
                                    pending.entry(id).or_default().everything(now);
                                }
                            },
                            Change::Path => for path in event.paths {
                                if let Some((id, w)) = owner(&watched, &path) {
                                    let entry = pending.entry(id).or_default();
                                    if path == w.root { entry.everything(now) } else { entry.add(path, now) }
                                }
                            },
                        },
                        Err(error) => {
                            tracing::warn!(%error, "filesystem watch error; scheduling full scans");
                            overflow.store(true, Ordering::Release);
                        }
                    }
                }
                _ = flush.tick() => {
                    let now = Instant::now();
                    if overflow.swap(false, Ordering::AcqRel) {
                        tracing::warn!("filesystem change queue overflowed; scheduling full scans");
                        for id in watched.keys() {
                            pending.entry(*id).or_default().everything(now);
                        }
                    }
                    let due: Vec<i64> = pending
                        .iter()
                        .filter(|(_, p)| p.due(now, quiet))
                        .map(|(id, _)| *id)
                        .collect();
                    if due.is_empty() {
                        continue;
                    }
                    // Wait for any running scan rather than run beside it.
                    let permit = tokio::select! {
                        _ = app.cancel.cancelled() => break,
                        permit = app.scans.clone().acquire_owned() => match permit {
                            Ok(permit) => permit,
                            Err(_) => break,
                        },
                    };
                    for id in due {
                        let (Some(change), Some(w)) = (pending.remove(&id), watched.get(&id)) else { continue };
                        reconcile(&app, id, w, change).await;
                        if app.cancel.is_cancelled() {
                            break;
                        }
                    }
                    drop(permit);
                }
            }
        }
    });
}

async fn reconcile(app: &Arc<App>, id: i64, w: &Watched, change: Pending) {
    let started = Instant::now();
    if change.full {
        scan::full_library(app, id, w.root.clone(), w.music).await;
    } else {
        for path in &change.paths {
            if let Err(error) =
                scan::library(app, id, w.root.clone(), Some(path.clone()), w.music).await
            {
                tracing::warn!(library = id, %error, "watched change not reconciled; records preserved");
            }
            if app.cancel.is_cancelled() {
                return;
            }
        }
    }
    tracing::info!(
        library = id,
        full = change.full,
        paths = change.paths.len(),
        elapsed_ms = started.elapsed().as_millis() as u64,
        "watched changes reconciled"
    );
}

/// Watches new libraries and re-watches roots that were replaced, remounted or
/// unavailable. A root whose directory changed gets a full scan, which keeps
/// the empty-mount protection: no media in a library with records is an
/// unavailable root, and nothing is removed.
async fn sync_roots(
    app: &Arc<App>,
    watcher: &Arc<Mutex<notify::RecommendedWatcher>>,
    busy: &Arc<AtomicBool>,
    watched: &mut HashMap<i64, Watched>,
    pending: &mut HashMap<i64, Pending>,
) {
    let Ok(libraries) = scan::libraries(app).await else {
        return;
    };
    for (id, root, music) in libraries {
        let probe = root.clone();
        let current = tokio::time::timeout(
            WATCH_TIMEOUT,
            app.tasks.spawn_blocking(move || identity(&probe)),
        )
        .await
        .ok()
        .and_then(Result::ok)
        .flatten();
        let previous = watched.get(&id).map(|w| w.identity);
        if previous == Some(current) && current.is_some() {
            continue;
        }
        if previous.flatten().is_some() {
            let old = root.clone();
            // A watch on a vanished directory may already be gone.
            let _ = blocking_watch(app, watcher, busy, move |w| w.unwatch(&old)).await;
        }
        let mut identity = None;
        if current.is_some() {
            let target = root.clone();
            match blocking_watch(app, watcher, busy, move |w| {
                w.watch(&target, RecursiveMode::Recursive)
            })
            .await
            {
                Ok(()) => identity = current,
                Err(error) => {
                    tracing::warn!(library = id, %error, "library root not watched; interval scans continue");
                }
            }
        }
        // Changes before a root is first watched are left to interval and
        // manual scans, as before watching existed. A root that changed or
        // came back since it was last seen needs a full scan.
        if previous.is_some() && identity.is_some() {
            pending.entry(id).or_default().everything(Instant::now());
        }
        watched.insert(
            id,
            Watched {
                root,
                music,
                identity,
            },
        );
    }
    app.watched_roots.store(
        watched.values().filter(|w| w.identity.is_some()).count(),
        Ordering::Release,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pending_paths_merge_and_fall_back_to_a_full_scan() {
        let now = Instant::now();
        let mut p = Pending::default();
        p.add("/lib/a/x.mkv".into(), now);
        p.add("/lib/a".into(), now);
        p.add("/lib/a/y.mkv".into(), now);
        assert_eq!(p.paths, vec![PathBuf::from("/lib/a")]);
        assert!(!p.full);
        for i in 0..MAX_PATHS {
            p.add(format!("/lib/b{i}").into(), now);
        }
        assert!(p.full);
        assert!(p.paths.is_empty());
    }

    #[test]
    fn pending_changes_wait_for_quiet_but_not_forever() {
        let quiet = Duration::from_secs(2);
        let start = Instant::now();
        let mut p = Pending::default();
        assert!(!p.due(start, quiet));
        p.add("/lib/a".into(), start);
        assert!(!p.due(start + Duration::from_secs(1), quiet));
        assert!(p.due(start + quiet, quiet));
        // Constant changes still reconcile after the longest wait.
        let mut t = start;
        while t < start + quiet * MAX_WAIT_FACTOR {
            p.add("/lib/a".into(), t);
            t += Duration::from_secs(1);
        }
        p.add("/lib/a".into(), t);
        assert!(p.due(t, quiet));
    }

    #[test]
    fn the_deepest_overlapping_root_owns_a_path() {
        let mut watched = HashMap::new();
        for (id, root) in [(1, "/media"), (2, "/media/tv")] {
            watched.insert(
                id,
                Watched {
                    root: root.into(),
                    music: false,
                    identity: None,
                },
            );
        }
        assert_eq!(owner(&watched, Path::new("/media/tv/a.mkv")).unwrap().0, 2);
        assert_eq!(owner(&watched, Path::new("/media/film.mkv")).unwrap().0, 1);
        assert!(owner(&watched, Path::new("/other/a.mkv")).is_none());
    }
}
