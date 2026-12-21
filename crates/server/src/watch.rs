//! Filesystem watching for registered library roots.
//!
//! Change notifications only choose what to reconcile. They feed the same
//! scanner as interval and manual scans, which adds and updates records and
//! never removes them, so a missing, empty or replaced mount cannot delete
//! anything. A removed file leaves its record, as a full scan does.
//!
//! Work is bounded:
//! - only creations, removals, renames and finished writes are requested
//!   ([`EVENTS`]); opens and reads, including the scanner's own, are not, so
//!   a scan cannot generate the events that would schedule another;
//! - events queue in a bounded channel that is drained while a reconcile
//!   runs. An overflow, here or in the kernel, schedules full scans;
//! - each library keeps at most [`MAX_PATHS`] pending paths, past which it
//!   gets one full scan instead;
//! - reconciliation waits for quiet ([`Config::watch`](crate::Config)), but at
//!   most [`MAX_WAIT_FACTOR`] times that after the first change;
//! - one reconcile shares one scan budget across all its paths, and holds the
//!   single scan permit, so it never runs beside another scan;
//! - watch setup and root checks are blocking (a recursive watch walks the
//!   tree), so they run on the tracked blocking pool with a time bound, one
//!   call at a time; a stalled call makes later ones skip, not queue;
//! - symlinks are never followed, so a watch cannot leave the root.
//!
//! Watching is best effort. A root that cannot be watched (unavailable, or out
//! of kernel watches) is logged and retried with exponential backoff, and
//! scheduled scans cover it, even a library otherwise out of them
//! ([`App::scan_owed`](crate::App)). A recursive watch whose setup takes longer than
//! its bound counts as failed even if it later completes, so a very large
//! tree on slow storage may never count as watched. Events are not drained
//! while watches are being placed, so a burst during a long setup can
//! overflow the queue and cause full scans. Network filesystems may not report remote
//! changes, and mounts nested inside a root are not re-watched when they
//! change.

use crate::{App, scan};
use notify::{
    Event, EventKind, EventKindMask, RecursiveMode, Watcher,
    event::{AccessKind, AccessMode, ModifyKind, RenameMode},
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
/// The longest wait before retrying a root that could not be watched.
const MAX_BACKOFF: Duration = Duration::from_secs(3600);
/// At most one watch-error warning per this period.
const ERROR_LOG: Duration = Duration::from_secs(60);

/// Notifications requested. Linux reports a finished write as a close after
/// writing rather than one event per write, so a large copy is not a flood.
/// macOS FSEvents coalesces writes itself and has no close event.
#[cfg(target_os = "macos")]
pub const EVENTS: EventKindMask = EventKindMask::CREATE
    .union(EventKindMask::REMOVE)
    .union(EventKindMask::MODIFY_NAME)
    .union(EventKindMask::MODIFY_DATA);
#[cfg(not(target_os = "macos"))]
pub const EVENTS: EventKindMask = EventKindMask::CREATE
    .union(EventKindMask::REMOVE)
    .union(EventKindMask::MODIFY_NAME)
    .union(EventKindMask::ACCESS_CLOSE);

/// A registered root, the identity of the directory a watch was placed on
/// (`None`: not watched), and when an unwatched root is next tried.
struct Watched {
    root: PathBuf,
    kind: scan::Kind,
    identity: Option<(u64, u64)>,
    failures: u32,
    retry_at: Instant,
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
        // A finished write.
        EventKind::Access(AccessKind::Close(AccessMode::Write)) => Change::Path,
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

/// The paths to rescan for a changed file. A sidecar NFO sets its media
/// file's rating, so each media file it could belong to is rescanned. Paths
/// that do not exist are skipped by the partial scan, so nothing is read here.
/// A series' `tvshow.nfo` gives genres to the episodes below its folder, so
/// that folder is rescanned. The scan reads only that exact name.
fn rescan_paths(path: PathBuf) -> Vec<PathBuf> {
    if path.file_name().is_some_and(|n| n == "tvshow.nfo")
        && let Some(folder) = path.parent()
    {
        return vec![folder.to_path_buf()];
    }
    if path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("nfo"))
    {
        // Media extensions are matched case-insensitively by the scanner.
        return crate::scan::VIDEO_EXTENSIONS
            .iter()
            .flat_map(|ext| [ext.to_string(), ext.to_ascii_uppercase()])
            .map(|ext| path.with_extension(ext))
            .collect();
    }
    vec![path]
}

/// The wait before retrying a root after `failures` consecutive failures.
fn backoff(failures: u32) -> Duration {
    RESYNC
        .saturating_mul(1 << failures.saturating_sub(1).min(6))
        .min(MAX_BACKOFF)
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
    let watcher = match notify::RecommendedWatcher::new(
        move |event| {
            if tx.try_send(event).is_err() {
                lost.store(true, Ordering::Release);
            }
        },
        notify::Config::default()
            .with_event_kinds(EVENTS)
            .with_follow_symlinks(false),
    ) {
        Ok(watcher) => Arc::new(Mutex::new(watcher)),
        Err(error) => {
            tracing::warn!(%error, "filesystem watching unavailable; scheduled scans continue, and libraries out of them are scanned only when asked");
            return;
        }
    };
    let task = app.clone();
    app.tasks.spawn(async move {
        let app = task;
        let busy = Arc::new(AtomicBool::new(false));
        let mut watched: HashMap<i64, Watched> = HashMap::new();
        let mut pending: HashMap<i64, Pending> = HashMap::new();
        let mut reconciling: Option<tokio::task::JoinHandle<()>> = None;
        let mut logged: Option<Instant> = None;
        let mut resync = tokio::time::interval(RESYNC);
        let mut flush = tokio::time::interval(quiet.min(Duration::from_secs(1)));
        flush.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        resync.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            let mut sync = false;
            tokio::select! {
                _ = app.cancel.cancelled() => break,
                _ = resync.tick() => sync = true,
                _ = app.watch_refresh.notified() => sync = true,
                _ = async { reconciling.as_mut().expect("guarded").await }, if reconciling.is_some() => {
                    reconciling = None;
                }
                event = rx.recv() => {
                    let Some(event) = event else { break };
                    let now = Instant::now();
                    match event {
                        Ok(event) => match classify(&event) {
                            Change::Ignore => {
                                // A removed or replaced root needs a new watch.
                                if event.paths.iter().any(|p| watched.values().any(|w| &w.root == p)) {
                                    sync = true;
                                }
                            }
                            // A kernel queue overflow names no path: every
                            // library may have missed changes.
                            Change::Rescan if event.paths.is_empty() => overflow.store(true, Ordering::Release),
                            Change::Rescan => for path in &event.paths {
                                if let Some((id, _)) = owner(&watched, path) {
                                    pending.entry(id).or_default().everything(now);
                                }
                            },
                            Change::Path => for path in event.paths.into_iter().flat_map(rescan_paths) {
                                if let Some((id, w)) = owner(&watched, &path) {
                                    let entry = pending.entry(id).or_default();
                                    if path == w.root { entry.everything(now) } else { entry.add(path, now) }
                                }
                            },
                        },
                        // Errors (for example an unreadable directory met while
                        // placing a watch) do not mean changes were lost, so
                        // they are logged, at most once a minute, not scanned.
                        Err(error) => {
                            // Out of kernel watches while adding a new
                            // directory: that subtree is unwatched, so the
                            // library is re-watched with backoff and fully
                            // scanned once the watch is placed again.
                            if matches!(error.kind, notify::ErrorKind::MaxFilesWatch) {
                                for path in &error.paths {
                                    if let Some((id, _)) = owner(&watched, path)
                                        && let Some(w) = watched.get_mut(&id)
                                        && w.identity.is_some()
                                    {
                                        w.identity = None;
                                        w.failures = 1;
                                        w.retry_at = now + backoff(1);
                                    }
                                }
                                app.watched_roots.store(
                                    watched.values().filter(|w| w.identity.is_some()).count(),
                                    Ordering::Release,
                                );
                            }
                            if logged.is_none_or(|at| at.elapsed() >= ERROR_LOG) {
                                logged = Some(now);
                                tracing::warn!(%error, "filesystem watch error");
                            }
                        }
                    }
                }
                _ = flush.tick() => {
                    let now = Instant::now();
                    if overflow.swap(false, Ordering::AcqRel) {
                        tracing::warn!("filesystem changes were lost; scheduling full scans");
                        for id in watched.keys() {
                            pending.entry(*id).or_default().everything(now);
                        }
                    }
                    if reconciling.is_some() {
                        continue;
                    }
                    let due: Vec<(i64, PathBuf, scan::Kind, Pending)> = pending
                        .iter()
                        .filter(|(_, p)| p.due(now, quiet))
                        .map(|(id, _)| *id)
                        .collect::<Vec<_>>()
                        .into_iter()
                        .filter_map(|id| {
                            let change = pending.remove(&id)?;
                            let w = watched.get(&id)?;
                            Some((id, w.root.clone(), w.kind, change))
                        })
                        .collect();
                    if !due.is_empty() {
                        // Its own task, so events keep draining meanwhile.
                        reconciling = Some(app.tasks.spawn(reconcile(app.clone(), due)));
                    }
                }
            }
            if sync {
                tokio::select! {
                    _ = app.cancel.cancelled() => break,
                    _ = sync_roots(&app, &watcher, &busy, &mut watched, &mut pending) => {}
                }
            }
        }
    });
}

/// Reconciles due changes while holding the scan permit, after waiting for
/// any running scan.
async fn reconcile(app: Arc<App>, due: Vec<(i64, PathBuf, scan::Kind, Pending)>) {
    let _permit = tokio::select! {
        _ = app.cancel.cancelled() => return,
        permit = app.scans.clone().acquire_owned() => match permit {
            Ok(permit) => permit,
            Err(_) => return,
        },
    };
    for (id, root, kind, change) in due {
        let started = Instant::now();
        if change.full {
            // This does not clear an owed mark: at worst one extra
            // scheduled scan of the library.
            scan::full_library(&app, id, root, kind).await;
        } else {
            let mut budget = scan::Budget::new();
            for path in &change.paths {
                if budget.exhausted() {
                    tracing::warn!(
                        library = id,
                        "watched changes exceed one scan's budget; scheduled scans will finish them"
                    );
                    app.scan_owed.lock().unwrap().insert(id);
                    break;
                }
                let result = scan::library(
                    &app,
                    id,
                    root.clone(),
                    Some(path.clone()),
                    kind,
                    &mut budget,
                )
                .await;
                if let Err(error) = result
                    && !budget.exhausted()
                {
                    tracing::warn!(library = id, %error, "watched change not reconciled; records preserved; scheduled scans will retry");
                    app.scan_owed.lock().unwrap().insert(id);
                }
                if app.cancel.is_cancelled() {
                    return;
                }
            }
        }
        app.watch_reconciles.fetch_add(1, Ordering::AcqRel);
        if change.full {
            app.watch_full_scans.fetch_add(1, Ordering::AcqRel);
        }
        tracing::info!(
            library = id,
            full = change.full,
            paths = change.paths.len(),
            elapsed_ms = started.elapsed().as_millis() as u64,
            "watched changes reconciled"
        );
        if app.cancel.is_cancelled() {
            return;
        }
    }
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
    // One bounded blocking call checks every root, so hung mounts strand at
    // most one thread, and a later check skips while it is stuck.
    let roots: Vec<PathBuf> = libraries.iter().map(|(_, root, _)| root.clone()).collect();
    let identities = match crate::media::bounded_blocking(
        &app.tasks,
        WATCH_TIMEOUT,
        ("library root check timed out", "library root check failed"),
        {
            let busy = busy.clone();
            move || {
                struct Release(Arc<AtomicBool>);
                impl Drop for Release {
                    fn drop(&mut self) {
                        self.0.store(false, Ordering::Release);
                    }
                }
                if busy.swap(true, Ordering::AcqRel) {
                    return Err(std::io::Error::other("earlier watch work still running"));
                }
                let _release = Release(busy);
                Ok(roots.iter().map(|root| identity(root)).collect::<Vec<_>>())
            }
        },
    )
    .await
    {
        Ok(Ok(identities)) => identities,
        Ok(Err(error)) => {
            // While a stalled call holds watch work, new libraries and changed
            // roots are not picked up. Existing watches keep working.
            static SKIPPED: Mutex<Option<Instant>> = Mutex::new(None);
            if let Ok(mut last) = SKIPPED.lock()
                && last.is_none_or(|at| at.elapsed() >= Duration::from_secs(600))
            {
                *last = Some(Instant::now());
                tracing::warn!(%error, "library roots not rechecked; a filesystem call is stalled");
            }
            return;
        }
        Err(error) => {
            tracing::warn!(reason = %error.1, "library roots not rechecked");
            return;
        }
    };
    let now = Instant::now();
    for ((id, root, kind), current) in libraries.into_iter().zip(identities) {
        let previous = watched.get(&id);
        let previous_identity = previous.map(|w| w.identity);
        if previous_identity == Some(current) && current.is_some() {
            continue;
        }
        if previous.is_some_and(|w| w.identity.is_none() && w.failures > 0 && now < w.retry_at) {
            continue;
        }
        let failures = previous.map_or(0, |w| w.failures);
        if previous_identity.flatten().is_some() || failures > 0 {
            let old = root.clone();
            // A watch on a vanished directory may already be gone, and a
            // failed watch may have left some directories watched.
            let _ = blocking_watch(app, watcher, busy, move |w| w.unwatch(&old)).await;
        }
        let (mut identity, mut failures) = (None, 0);
        if current.is_some() {
            let target = root.clone();
            match blocking_watch(app, watcher, busy, move |w| {
                w.watch(&target, RecursiveMode::Recursive)
            })
            .await
            {
                Ok(()) => identity = current,
                Err(error) => {
                    failures = previous.map_or(0, |w| w.failures).saturating_add(1);
                    tracing::warn!(library = id, %error, retry_in_s = backoff(failures).as_secs(), "library root not watched; scheduled scans cover it");
                    app.scan_owed.lock().unwrap().insert(id);
                }
            }
        }
        // Changes before a root is first watched are left to scheduled and
        // manual scans, as before watching existed; a library out of
        // scheduled scans is owed one. A root that changed or came back
        // since it was last seen needs a full scan.
        if previous_identity.is_none() {
            app.scan_owed.lock().unwrap().insert(id);
        }
        if previous_identity.is_some() && identity.is_some() {
            pending.entry(id).or_default().everything(Instant::now());
        }
        watched.insert(
            id,
            Watched {
                root,
                kind,
                identity,
                failures,
                retry_at: Instant::now() + backoff(failures),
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
    fn a_changed_nfo_rescans_its_media_siblings() {
        let paths = super::rescan_paths("/lib/a/Film.NFO".into());
        assert!(paths.contains(&PathBuf::from("/lib/a/Film.mkv")));
        assert!(paths.contains(&PathBuf::from("/lib/a/Film.mp4")));
        assert!(paths.contains(&PathBuf::from("/lib/a/Film.MKV")));
        assert!(
            paths
                .iter()
                .all(|p| p.parent() == Some(std::path::Path::new("/lib/a")))
        );
        assert_eq!(
            super::rescan_paths("/lib/a/Film.mkv".into()),
            vec![PathBuf::from("/lib/a/Film.mkv")]
        );
        // A series' tvshow.nfo rescans its folder.
        assert_eq!(
            super::rescan_paths("/lib/Show/tvshow.nfo".into()),
            vec![PathBuf::from("/lib/Show")]
        );
        // Another case is an ordinary NFO, as the scan reads it.
        assert!(
            !super::rescan_paths("/lib/Show/TVShow.nfo".into())
                .contains(&PathBuf::from("/lib/Show"))
        );
    }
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
    fn failed_watches_back_off_to_an_hour() {
        assert_eq!(backoff(1), RESYNC);
        assert_eq!(backoff(2), RESYNC * 2);
        assert_eq!(backoff(4), RESYNC * 8);
        assert_eq!(backoff(40), MAX_BACKOFF);
    }

    #[test]
    fn only_finished_writes_among_access_events_reconcile() {
        use notify::event::{AccessKind, AccessMode, CreateKind, RemoveKind};
        let kind = |kind| Event::new(kind).add_path("/lib/a.mkv".into());
        assert!(matches!(
            classify(&kind(EventKind::Access(AccessKind::Close(
                AccessMode::Write
            )))),
            Change::Path
        ));
        assert!(matches!(
            classify(&kind(EventKind::Access(AccessKind::Open(AccessMode::Any)))),
            Change::Ignore
        ));
        assert!(matches!(
            classify(&kind(EventKind::Remove(RemoveKind::File))),
            Change::Ignore
        ));
        assert!(matches!(
            classify(&kind(EventKind::Create(CreateKind::File))),
            Change::Path
        ));
        let overflow = Event::new(EventKind::Other).set_flag(notify::event::Flag::Rescan);
        assert!(matches!(classify(&overflow), Change::Rescan));
        assert!(
            !EVENTS.intersects(EventKindMask::ACCESS_OPEN | EventKindMask::ACCESS_CLOSE_NOWRITE)
        );
    }

    #[test]
    fn the_deepest_overlapping_root_owns_a_path() {
        let mut watched = HashMap::new();
        for (id, root) in [(1, "/media"), (2, "/media/tv")] {
            watched.insert(
                id,
                Watched {
                    root: root.into(),
                    kind: scan::Kind::Video,
                    identity: None,
                    failures: 0,
                    retry_at: Instant::now(),
                },
            );
        }
        assert_eq!(owner(&watched, Path::new("/media/tv/a.mkv")).unwrap().0, 2);
        assert_eq!(owner(&watched, Path::new("/media/film.mkv")).unwrap().0, 1);
        assert!(owner(&watched, Path::new("/other/a.mkv")).is_none());
    }
}
