pub mod activity;
pub mod api;
pub mod auth;
pub mod db;
pub mod dvr;
pub mod error;
mod exif;
mod fmp4;
pub mod groups;
pub mod hardware;
pub mod lists;
pub mod livetv;
pub mod logos;
mod lyrics;
pub mod media;
mod music;
pub mod playback;
pub mod ratings;
pub mod related;
pub mod scan;
pub mod schedule;
pub mod search;
pub mod sessions;
pub mod transport;
pub mod watch;
use crate::{
    db::Db,
    error::{Error, Result},
};
use axum::{Router, middleware};
use fs2::FileExt;
use std::{
    collections::HashMap,
    fs::{File, OpenOptions},
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};
use tokio::sync::{Mutex, Semaphore};
use tokio_util::{sync::CancellationToken, task::TaskTracker};

#[derive(Clone)]
pub struct Config {
    pub data: PathBuf,
    pub listen: String,
    pub web: PathBuf,
    pub secure_cookies: bool,
    pub max_streams: usize,
    pub transcode_bytes: u64,
    pub min_free_bytes: u64,
    pub scan_interval: Duration,
    pub stream_idle: Duration,
    /// Quiet period before watched library changes are reconciled, or `None`
    /// to disable filesystem watching (`OVL_WATCH=false`).
    pub watch: Option<Duration>,
    /// The writable folder DVR recordings are written to (`OVL_RECORDINGS`),
    /// or `None` to turn recording off. It must be separate from the data
    /// folder and must not lie inside a library's folder.
    pub recordings: Option<PathBuf>,
    /// Recordings that may run at once (`OVL_MAX_RECORDINGS`, at most 16).
    pub max_recordings: usize,
    /// How long finished recordings are kept (`OVL_RECORDING_KEEP`), or
    /// `None` to keep them until deleted.
    pub recording_keep: Option<Duration>,
}
impl Config {
    pub fn from_env() -> Self {
        fn number(key: &str, fallback: u64) -> u64 {
            std::env::var(key)
                .ok()
                .and_then(|s| s.parse().ok())
                .filter(|v| *v > 0)
                .unwrap_or(fallback)
        }
        let mut listen = std::env::var("OVL_LISTEN").unwrap_or(":8096".into());
        if listen.starts_with(':') {
            listen = format!("0.0.0.0{listen}");
        }
        Self {
            data: std::env::var_os("OVL_DATA")
                .map(PathBuf::from)
                .unwrap_or("data".into()),
            web: std::env::var_os("OVL_WEB")
                .map(PathBuf::from)
                .unwrap_or("web/dist".into()),
            listen,
            secure_cookies: std::env::var("OVL_SECURE_COOKIES").as_deref() == Ok("true"),
            max_streams: number("OVL_MAX_STREAMS", 2).min(64) as usize,
            transcode_bytes: number("OVL_TRANSCODE_BYTES", 4 << 30),
            min_free_bytes: number("OVL_MIN_FREE_BYTES", 1 << 30),
            scan_interval: std::env::var("OVL_SCAN_INTERVAL")
                .ok()
                .and_then(|s| humantime::parse_duration(&s).ok())
                .filter(|d| *d >= Duration::from_secs(60))
                .unwrap_or(Duration::from_secs(6 * 3600)),
            stream_idle: Duration::from_secs(300),
            recordings: std::env::var_os("OVL_RECORDINGS")
                .filter(|v| !v.is_empty())
                .map(PathBuf::from),
            max_recordings: number("OVL_MAX_RECORDINGS", 2).min(16) as usize,
            recording_keep: std::env::var("OVL_RECORDING_KEEP")
                .ok()
                .and_then(|s| humantime::parse_duration(&s).ok())
                .filter(|d| *d >= Duration::from_secs(3600)),
            watch: match std::env::var("OVL_WATCH").as_deref() {
                Ok("false" | "0" | "off") => None,
                _ => Some(
                    std::env::var("OVL_WATCH_DELAY")
                        .ok()
                        .and_then(|s| humantime::parse_duration(&s).ok())
                        .filter(|d| {
                            *d >= Duration::from_millis(100) && *d <= Duration::from_secs(3600)
                        })
                        .unwrap_or(Duration::from_secs(5)),
                ),
            },
        }
    }
}
pub struct App {
    pub config: Config,
    pub db: Db,
    pub cancel: CancellationToken,
    pub tasks: TaskTracker,
    pub hashing: Arc<Semaphore>,
    pub inspection: Arc<Semaphore>,
    pub metadata: Arc<Semaphore>,
    pub scans: Arc<Semaphore>,
    pub streams: Mutex<HashMap<String, Arc<playback::Stream>>>,
    pub setup: Mutex<()>,
    pub rates: Mutex<HashMap<std::net::IpAddr, (u32, std::time::Instant)>>,
    /// Set while a leftover sweep or any blocking work it started is still
    /// running, including work abandoned at its time bound. Later sweeps skip
    /// rather than strand another thread on a stalled data directory.
    #[doc(hidden)]
    pub sweeping: Arc<std::sync::atomic::AtomicBool>,
    /// Asks the filesystem watcher to pick up newly registered libraries.
    pub watch_refresh: tokio::sync::Notify,
    /// Library roots with a live filesystem watch.
    pub watched_roots: std::sync::atomic::AtomicUsize,
    /// Watched reconciles run, per library, and how many were full scans.
    #[doc(hidden)]
    pub watch_reconciles: std::sync::atomic::AtomicUsize,
    #[doc(hidden)]
    pub watch_full_scans: std::sync::atomic::AtomicUsize,
    /// Per-account play totals and when they were computed.
    #[doc(hidden)]
    pub activity_totals: std::sync::Mutex<Option<(std::time::Instant, serde_json::Value)>>,
    /// Libraries the watcher left to scheduled scans (changes it could not
    /// reconcile, or a root it could not watch). A scheduled scan covers
    /// them even if they are out of scheduled scans, and any scan that
    /// covers one clears it.
    pub scan_owed: std::sync::Mutex<std::collections::HashSet<i64>>,
    /// Picture thumbnails made at once.
    pub thumbnails: Arc<Semaphore>,
    /// Bytes in the thumbnail cache, once counted; `None` until then.
    pub thumbnail_bytes: std::sync::Mutex<Option<u64>>,
    /// When the last library scan finished, for the administrator dashboard.
    pub last_scan: std::sync::atomic::AtomicI64,
    /// One Live TV tuner refresh at a time.
    pub livetv_refresh: Semaphore,
    /// Intervals of the library scan and Live TV refresh.
    pub schedules: schedule::Schedules,
    /// Live TV channel logos fetched for browsers.
    pub logos: logos::Logos,
    /// Running DVR recordings and the recording scheduler.
    pub dvr: dvr::Dvr,
    /// One play-history export at a time.
    pub history_export: Arc<Semaphore>,
    _lock: File,
}
impl App {
    pub fn open(mut config: Config) -> Result<Arc<Self>> {
        std::fs::create_dir_all(&config.data)?;
        config.data = std::fs::canonicalize(&config.data)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&config.data, std::fs::Permissions::from_mode(0o700))?;
        }
        // Never follow cache/workspace/database symlinks out of application data.
        // Startup cleanup must not traverse a transcodes symlink into media and
        // remove a directory that happens to look like a generated session ID.
        for (name, directory) in [
            ("server.lock", false),
            ("library.db", false),
            ("library.db-wal", false),
            ("library.db-shm", false),
            ("transcodes", true),
            ("artwork", true),
        ] {
            match std::fs::symlink_metadata(config.data.join(name)) {
                Ok(metadata)
                    if metadata.file_type().is_symlink()
                        || (directory && !metadata.is_dir())
                        || (!directory && !metadata.is_file()) =>
                {
                    return Err(Error::new(
                        500,
                        "application data paths must be regular files or directories, never symlinks",
                    ));
                }
                Ok(_) => {}
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => return Err(error.into()),
            }
        }
        let lock = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(config.data.join("server.lock"))?;
        lock.try_lock_exclusive()
            .map_err(|_| Error::new(409, "data directory already in use"))?;
        let db = Db::open(&config.data.join("library.db"))?;
        let schedules =
            schedule::Schedules::load(&config.data.join("library.db"), config.scan_interval);
        // No session exists yet, so every server-named workspace and artwork
        // download is a leftover. One that cannot be removed is logged and
        // retried by maintenance rather than preventing startup.
        let listed = workspace_names(&config.data);
        let mut swept = remove_orphans(&config.data, &listed.names, None);
        swept.uninspected += listed.uninspected;
        if swept != Swept::default() {
            tracing::info!(
                removed = swept.removed,
                failed = swept.failed,
                uninspected = swept.uninspected,
                "startup cleanup"
            );
        }
        Ok(Arc::new(Self {
            config,
            db,
            cancel: CancellationToken::new(),
            tasks: TaskTracker::new(),
            hashing: Arc::new(Semaphore::new(2)),
            inspection: Arc::new(Semaphore::new(2)),
            metadata: Arc::new(Semaphore::new(2)),
            scans: Arc::new(Semaphore::new(1)),
            streams: Mutex::new(HashMap::new()),
            setup: Mutex::new(()),
            rates: Mutex::new(HashMap::new()),
            sweeping: Arc::new(std::sync::atomic::AtomicBool::new(false)),
            watch_refresh: tokio::sync::Notify::new(),
            watched_roots: std::sync::atomic::AtomicUsize::new(0),
            watch_reconciles: std::sync::atomic::AtomicUsize::new(0),
            watch_full_scans: std::sync::atomic::AtomicUsize::new(0),
            livetv_refresh: Semaphore::new(1),
            last_scan: std::sync::atomic::AtomicI64::new(0),
            scan_owed: Default::default(),
            thumbnails: Arc::new(Semaphore::new(2)),
            thumbnail_bytes: Default::default(),
            activity_totals: std::sync::Mutex::new(None),
            schedules,
            history_export: Arc::new(Semaphore::new(1)),
            logos: logos::Logos::default(),
            dvr: dvr::Dvr::default(),
            _lock: lock,
        }))
    }
    pub fn router(self: &Arc<Self>) -> Router {
        api::routes(self.clone()).layer(middleware::from_fn(api::security_headers))
    }
    pub fn background(self: &Arc<Self>) {
        watch::start(self.clone());
        livetv::start(self.clone());
        dvr::start(self.clone());
        let app = self.clone();
        self.tasks.spawn(async move {
            let mut maintenance=tokio::time::interval(Duration::from_secs(60));
            maintenance.tick().await;
            // The next interval scan is due one interval after the last one
            // (or startup); a changed interval moves it at once.
            let mut changed=app.schedules.subscribe();
            let mut last_scan=tokio::time::Instant::now();
            // An interval scan that found another scan running (such as a
            // watched reconcile) is retried each minute, not skipped.
            let mut scan_wanted=false;
            // Which daily slots have run, so each runs once however the loop
            // wakes (the wait ending, a tick or a change, or late).
            let mut daily=schedule::DailyRuns::default();
            loop {
                // A daily time is checked on every pass, at least each minute
                // (the maintenance tick ends the wait), against the wall clock.
                let (due,daily_mode)=match app.schedules.scan_daily() {
                    Some(minute)=>{
                        let now=auth::now();
                        match app.db.call(move|c| Ok(schedule::slots(c,minute,now)?)).await {
                            Ok((previous,next))=>{
                                if daily.due(minute,previous) {
                                    tracing::info!(slot=previous,"daily library scan");
                                    last_scan=tokio::time::Instant::now();
                                    scan_wanted=scan::start_scope(app.clone(),scan::Scope::Scheduled).await.is_err();
                                }
                                (tokio::time::Instant::now()+Duration::from_secs((next-now).max(1) as u64),true)
                            }
                            Err(_)=>(tokio::time::Instant::now()+Duration::from_secs(3600),true),
                        }
                    }
                    None=>{ daily.clear(); (last_scan+app.schedules.scan(),false) }
                };
                tokio::select! {
                _=app.cancel.cancelled()=>break,
                _=changed.changed()=>{},
                _=maintenance.tick()=>{
                    if scan_wanted { scan_wanted=scan::start_scope(app.clone(),scan::Scope::Scheduled).await.is_err(); }
                    let _=app.db.call(|c| {c.execute("DELETE FROM sessions WHERE expires<=?",[auth::now()])?;c.execute("DELETE FROM ovl_progress_order WHERE updated<=?",[auth::now()-86400])?;activity::prune(c)?;sessions::prune(c)?;Ok(())}).await;
                    // Its own task, so a slow sweep holds neither scans nor shutdown.
                    let sweeper=app.clone();
                    app.tasks.spawn(async move { tokio::select! {
                        _=sweeper.cancel.cancelled()=>{},
                        result=sweeper.sweep_orphans(ABANDONED_DOWNLOAD_AGE)=>if let Err(error)=result { tracing::warn!(reason=%error.1,"leftover cleanup failed"); },
                    }});
                },
                // A daily slot is run at the top of the next pass.
                _=tokio::time::sleep_until(due)=>if !daily_mode {
                    last_scan=tokio::time::Instant::now(); scan_wanted=scan::start_scope(app.clone(),scan::Scope::Scheduled).await.is_err();
                }
            }}
        });
    }
    /// Removes leftover server-owned files: workspaces in `transcodes/` that no
    /// live session owns, and artwork downloads in `artwork/` older than
    /// `download_age`. Only server-generated names are touched and symlinks are
    /// never followed. A file that cannot be removed is logged and counted, and
    /// the next sweep retries it. While an earlier sweep's blocking work is
    /// still running, this returns at once with nothing swept.
    pub async fn sweep_orphans(self: &Arc<Self>, download_age: Duration) -> Result<Swept> {
        self.sweep_with(download_age, SWEEP_TIMEOUT, workspace_names)
            .await
    }
    /// [`App::sweep_orphans`] with its time bound and workspace listing given,
    /// so tests can stall the listing past the bound.
    #[doc(hidden)]
    pub async fn sweep_with(
        self: &Arc<Self>,
        download_age: Duration,
        limit: Duration,
        list: fn(&Path) -> Workspaces,
    ) -> Result<Swept> {
        use std::sync::atomic::Ordering;
        /// Clears the flag once the sweep and every blocking job it started end.
        struct Busy(Arc<std::sync::atomic::AtomicBool>);
        impl Drop for Busy {
            fn drop(&mut self) {
                self.0.store(false, Ordering::Release);
            }
        }
        if self.sweeping.swap(true, Ordering::AcqRel) {
            tracing::warn!("leftover cleanup skipped: earlier cleanup work still running");
            return Ok(Swept::default());
        }
        let busy = Arc::new(Busy(self.sweeping.clone()));
        let data = self.config.data.clone();
        let held = busy.clone();
        let listed = crate::media::bounded_blocking(
            &self.tasks,
            limit,
            ("leftover listing timed out", "leftover worker failed"),
            move || {
                let _held = held;
                Ok(list(&data))
            },
        )
        .await??;
        // A session creates its workspace and registers it under this lock with
        // no await in between, and removes its workspace before unregistering.
        // So a listed workspace that is not registered here has no session.
        let orphans: Vec<String> = {
            let streams = self.streams.lock().await;
            listed
                .names
                .into_iter()
                .filter(|name| !streams.contains_key(name))
                .collect()
        };
        let data = self.config.data.clone();
        let held = busy.clone();
        let mut swept = crate::media::bounded_blocking(
            &self.tasks,
            limit,
            ("leftover cleanup timed out", "leftover worker failed"),
            move || {
                let _held = held;
                Ok(remove_orphans(&data, &orphans, Some(download_age)))
            },
        )
        .await??;
        drop(busy);
        swept.uninspected += listed.uninspected;
        if swept != Swept::default() {
            tracing::info!(
                removed = swept.removed,
                failed = swept.failed,
                uninspected = swept.uninspected,
                "leftover cleanup"
            );
        }
        Ok(swept)
    }
    pub async fn shutdown(&self) {
        self.cancel.cancel();
        self.tasks.close();
        self.tasks.wait().await;
        if let Err(error) = self.db.shutdown().await {
            tracing::error!(%error,"database shutdown failed");
        }
    }
}

/// How long an artwork download may sit under its temporary name before
/// maintenance treats it as abandoned. A save writes and renames at once.
pub const ABANDONED_DOWNLOAD_AGE: Duration = Duration::from_secs(10 * 60);
const SWEEP_TIMEOUT: Duration = Duration::from_secs(60);

/// What one leftover sweep did: files removed, removals that failed, and
/// locations it could not inspect (so any leftovers there were not tried).
/// Every failure and uninspected location is also logged once per sweep.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Swept {
    pub removed: usize,
    pub failed: usize,
    pub uninspected: usize,
}

/// Server-named workspaces found in `transcodes/`, and how many entries or
/// locations the listing could not inspect.
#[doc(hidden)]
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Workspaces {
    pub names: Vec<String>,
    pub uninspected: usize,
}

/// Whether `name` is a server-generated token: 64 hex characters.
fn generated(name: &str) -> bool {
    name.len() == 64 && name.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Whether `path` is a real directory, not a symlink to one. Startup refuses
/// symlinked `transcodes` and `artwork`; this keeps a later swap from
/// redirecting a sweep.
/// A location that cannot be inspected is logged and counted in `uninspected`.
fn real_dir(path: &Path, uninspected: &mut usize) -> bool {
    match std::fs::symlink_metadata(path) {
        Ok(metadata) if metadata.is_dir() => true,
        Ok(_) => {
            *uninspected += 1;
            tracing::warn!(path = %path.display(), "leftover cleanup skipped: not a real directory");
            false
        }
        Err(error) => {
            inspection_failed(path, &error, uninspected);
            false
        }
    }
}

/// Logs and counts a failure to inspect a cleanup location. A missing one is
/// normal and neither logged nor counted.
fn inspection_failed(path: &Path, error: &std::io::Error, uninspected: &mut usize) {
    if error.kind() != std::io::ErrorKind::NotFound {
        *uninspected += 1;
        tracing::warn!(%error, path = %path.display(), "leftover cleanup could not inspect; leftovers there are not removed");
    }
}

/// Server-named session workspaces: real directories, never symlinks.
#[doc(hidden)]
pub fn workspace_names(data: &Path) -> Workspaces {
    let mut listed = Workspaces::default();
    let transcodes = data.join("transcodes");
    if !real_dir(&transcodes, &mut listed.uninspected) {
        return listed;
    }
    let entries = match std::fs::read_dir(&transcodes) {
        Ok(entries) => entries,
        Err(error) => {
            inspection_failed(&transcodes, &error, &mut listed.uninspected);
            return listed;
        }
    };
    for entry in entries {
        let entry = match entry {
            Ok(entry) => entry,
            Err(error) => {
                inspection_failed(&transcodes, &error, &mut listed.uninspected);
                continue;
            }
        };
        match entry.file_type() {
            Ok(kind) if kind.is_dir() => {}
            Ok(_) => continue,
            Err(error) => {
                inspection_failed(&entry.path(), &error, &mut listed.uninspected);
                continue;
            }
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        if generated(&name) {
            listed.names.push(name);
        }
    }
    listed
}

/// Removes the named workspaces and `artwork/poster-<token>` downloads: all of
/// them when `download_age` is `None` (startup, with no save in progress),
/// otherwise those last modified at least that long ago. A download whose
/// modification time is in the future (the clock stepped back) waits for the
/// next startup. Neither removal follows a symlink.
fn remove_orphans(data: &Path, workspaces: &[String], download_age: Option<Duration>) -> Swept {
    let mut swept = Swept::default();
    fn outcome(swept: &mut Swept, result: std::io::Result<()>, path: &Path) {
        match result {
            Ok(()) => swept.removed += 1,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => {
                swept.failed += 1;
                tracing::warn!(%error, path = %path.display(), "leftover not removed; will retry");
            }
        }
    }
    // Only server-generated names, whatever listing supplied them. The
    // directory is checked again in case it was swapped since the listing,
    // but only when there is something to remove, so a location the listing
    // could not inspect is not logged and counted twice.
    let workspaces: Vec<&String> = workspaces.iter().filter(|name| generated(name)).collect();
    if !workspaces.is_empty() && real_dir(&data.join("transcodes"), &mut swept.uninspected) {
        for name in workspaces {
            let path = data.join("transcodes").join(name);
            outcome(&mut swept, std::fs::remove_dir_all(&path), &path);
        }
    }
    let artwork = data.join("artwork");
    let entries = if real_dir(&artwork, &mut swept.uninspected) {
        match std::fs::read_dir(&artwork) {
            Ok(entries) => Some(entries),
            Err(error) => {
                inspection_failed(&artwork, &error, &mut swept.uninspected);
                None
            }
        }
    } else {
        None
    };
    if let Some(entries) = entries {
        for entry in entries {
            let entry = match entry {
                Ok(entry) => entry,
                Err(error) => {
                    inspection_failed(&artwork, &error, &mut swept.uninspected);
                    continue;
                }
            };
            let name = entry.file_name().to_string_lossy().into_owned();
            if !name.strip_prefix("poster-").is_some_and(generated) {
                continue;
            }
            // DirEntry metadata does not follow a symlink.
            let metadata = match entry.metadata() {
                Ok(metadata) => metadata,
                Err(error) => {
                    inspection_failed(&entry.path(), &error, &mut swept.uninspected);
                    continue;
                }
            };
            let stale = match download_age {
                None => true,
                Some(limit) => metadata
                    .modified()
                    .ok()
                    .and_then(|modified| modified.elapsed().ok())
                    .is_some_and(|age| age >= limit),
            };
            if metadata.is_file() && stale {
                outcome(
                    &mut swept,
                    std::fs::remove_file(entry.path()),
                    &entry.path(),
                );
            }
        }
    }
    swept
}

impl Drop for App {
    fn drop(&mut self) {
        // Release the flock explicitly: a concurrent fork may briefly inherit
        // the open description before exec closes it, delaying close-only unlock.
        let _ = FileExt::unlock(&self._lock);
    }
}
