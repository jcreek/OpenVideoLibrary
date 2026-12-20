//! DVR: scheduled recordings of Live TV channels.
//!
//! Recordings are written only to a separately configured folder
//! (`OVL_RECORDINGS`), never to the data folder or inside a library's folder,
//! as stream copies in MPEG-TS. The server creates each file itself
//! (create-new, by name) and hands FFmpeg the open file, so FFmpeg never opens
//! a path in the folder. Every recording is bounded: at most
//! [`MAX_DURATION`] long, [`crate::Config::max_recordings`] at once, checked
//! against the free-space reserve before and during recording, and stopped
//! when its owner loses Live TV. A recording cut short by a restart is kept
//! as interrupted and continued in a new recording if its end is still ahead.
//!
//! The folder may itself be a library's folder, so recordings can be browsed
//! and played: that is the one library folder the server writes to, and only
//! because an administrator made it both. While recording, a file has a
//! `.partial` suffix, which the scanner ignores; it is renamed when done. A
//! marker file (`.ovl-recordings`) is created in the folder with its first
//! recording; once recordings exist, a folder without it (an unmounted share,
//! say) is treated as unavailable rather than recorded into or cleaned up.
use crate::{
    App,
    auth::{self, User},
    error::{Error, Result},
};
use axum::body::Bytes;
use axum::{
    Extension, Json,
    extract::{Path, State},
    http::StatusCode,
};
use rusqlite::{OptionalExtension, params};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio_util::sync::CancellationToken;

/// The longest one recording may be.
pub const MAX_DURATION: i64 = 12 * 3600;
/// How far ahead a recording may be scheduled.
pub const MAX_AHEAD: i64 = 30 * 86400;
/// Scheduled recordings one account may have waiting.
pub const MAX_PENDING: i64 = 100;
/// Recordings a list returns, newest first.
const LIST_LIMIT: i64 = 500;
/// Recordings of any status one account may have; finished ones count until
/// deleted or expired.
pub const MAX_PER_ACCOUNT: i64 = 1000;
/// Bytes of a title kept in a file name.
const NAME_BYTES: usize = 150;
/// The marker that shows the configured folder is the one recorded into.
pub const MARKER: &str = ".ovl-recordings";
/// The suffix of a file being recorded.
pub const PARTIAL: &str = ".partial";
/// How long a filesystem check of the folder may take before it counts as
/// unavailable (a hung network share).
const FS_TIMEOUT: Duration = Duration::from_secs(10);
/// Seconds after its end that a recording FFmpeg has not finished is ended.
const END_GRACE: u64 = 30;
/// Characters of a title kept.
const TITLE_MAX: usize = 200;
/// How often a running recording checks free space and its owner's access.
const CHECK_EVERY: Duration = Duration::from_secs(5);

/// Why a running recording was asked to stop.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Reason {
    Stopped,
    Ended,
    Full,
    Revoked,
}

struct Active {
    cancel: CancellationToken,
    reason: Arc<Mutex<Option<Reason>>>,
}

/// Running recordings and the scheduler's wake-up.
#[derive(Default)]
pub struct Dvr {
    active: Mutex<HashMap<i64, Active>>,
    wake: tokio::sync::Notify,
}

impl Dvr {
    fn stop(&self, id: i64, reason: Reason) -> bool {
        let active = self.active.lock().unwrap_or_else(|e| e.into_inner());
        let Some(entry) = active.get(&id) else {
            return false;
        };
        let mut why = entry.reason.lock().unwrap_or_else(|e| e.into_inner());
        why.get_or_insert(reason);
        entry.cancel.cancel();
        true
    }
}

/// Runs blocking filesystem work off the executor, bounded by
/// [`FS_TIMEOUT`]; a stalled share counts as unavailable.
async fn blocking<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> Option<T> {
    tokio::time::timeout(FS_TIMEOUT, tokio::task::spawn_blocking(f))
        .await
        .ok()?
        .ok()
}

/// The configured recording folder, checked: it exists, is a folder, is
/// separate from the data folder and does not lie inside a library's folder
/// (it may be one). Once recordings have been written into this folder (by
/// its resolved path), it must carry the marker; `start` writes the marker
/// when missing and nothing has been recorded there yet.
async fn destination(app: &Arc<App>, start: bool) -> Result<PathBuf> {
    let Some(configured) = app.config.recordings.clone() else {
        return Err(Error::new(409, "recordings are not configured"));
    };
    let data = app.config.data.clone();
    let roots: Vec<String> = app
        .db
        .call(|c| {
            Ok(c.prepare("SELECT path FROM libraries")?
                .query_map([], |r| r.get(0))?
                .collect::<rusqlite::Result<_>>()?)
        })
        .await?;
    let unavailable = || Error::new(503, "recording folder unavailable");
    let dest = blocking(move || {
        let unavailable = || Error::new(503, "recording folder unavailable");
        let dest = std::fs::canonicalize(&configured).map_err(|_| unavailable())?;
        if !std::fs::metadata(&dest)
            .map_err(|_| unavailable())?
            .is_dir()
        {
            return Err(unavailable());
        }
        let data = std::fs::canonicalize(&data).unwrap_or(data);
        if dest.starts_with(&data) || data.starts_with(&dest) {
            return Err(Error::new(
                409,
                "the recording folder must be separate from the data folder",
            ));
        }
        for root in roots {
            let root = PathBuf::from(root);
            let root = std::fs::canonicalize(&root).unwrap_or(root);
            if dest.starts_with(&root) && dest != root {
                return Err(Error::new(
                    409,
                    "the recording folder lies inside a library's folder",
                ));
            }
        }
        Ok(dest)
    })
    .await
    .unwrap_or_else(|| Err(unavailable()))?;
    let folder = dest.to_string_lossy().into_owned();
    let recorded: bool = app
        .db
        .call(move |c| {
            Ok(c.query_row(
                "SELECT EXISTS(SELECT 1 FROM ovl_recordings WHERE folder=? AND file IS NOT NULL)",
                [folder],
                |r| r.get(0),
            )?)
        })
        .await?;
    let marker = dest.join(MARKER);
    blocking(move || {
        let unavailable = || Error::new(503, "recording folder unavailable");
        match std::fs::symlink_metadata(&marker) {
            Ok(meta) if meta.is_file() => Ok(()),
            Ok(_) => Err(unavailable()),
            Err(_) if recorded => Err(Error::new(
                503,
                "recording folder unavailable: its marker file (.ovl-recordings) is missing; is it mounted?",
            )),
            Err(_) if !start => Ok(()),
            Err(_) => {
                use std::io::Write;
                match std::fs::OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(&marker)
                {
                    Ok(mut file) => {
                        let _ = file.write_all(b"OpenVideoLibrary recordings folder\n");
                        Ok(())
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => Ok(()),
                    Err(_) => Err(unavailable()),
                }
            }
        }
    })
    .await
    .unwrap_or_else(|| Err(unavailable()))?;
    Ok(dest)
}

/// Whether a recording written into `folder` belongs to the configured
/// folder. A record with none noted counts as here.
async fn here(app: &App, folder: Option<&str>) -> bool {
    if app.config.recordings.is_none() {
        return false;
    }
    match (folder, configured_folder(app).await) {
        (None, _) => true,
        (Some(folder), Some(current)) => current.to_string_lossy() == folder,
        // Unresolvable now: assume it is, so the folder check answers.
        (Some(_), None) => true,
    }
}

/// The configured folder's canonical path, if it resolves; for refusing a
/// library that would contain it.
pub async fn configured_folder(app: &App) -> Option<PathBuf> {
    let configured = app.config.recordings.clone()?;
    blocking(move || std::fs::canonicalize(configured).ok())
        .await
        .flatten()
}

async fn free_space(dest: PathBuf) -> Option<u64> {
    blocking(move || fs2::available_space(dest).ok())
        .await
        .flatten()
}

async fn size_of(path: PathBuf) -> i64 {
    blocking(move || std::fs::symlink_metadata(path).map(|m| m.len() as i64).ok())
        .await
        .flatten()
        .unwrap_or(0)
}

/// Removes a recording's file: a regular file directly in the folder, by
/// name. A missing file is fine; anything else there is left alone.
async fn remove_file(dest: &std::path::Path, name: &str) -> Result<()> {
    if name.is_empty() || name.contains(['/', '\\']) || name == "." || name == ".." {
        return Err(Error::new(500, "recording file name rejected"));
    }
    let path = dest.join(name);
    let checked = path.clone();
    let Some(found) = blocking(move || std::fs::symlink_metadata(checked)).await else {
        return Err(Error::new(503, "recording folder unavailable"));
    };
    match found {
        Ok(meta) if meta.is_file() => Ok(tokio::fs::remove_file(&path).await?),
        Ok(_) => {
            tracing::warn!(
                file = name,
                "recording entry is not a regular file; left in place"
            );
            Ok(())
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error.into()),
    }
}

/// A file name for a recording: its title, start and ID, with only plain
/// characters kept.
pub fn file_name(id: i64, title: &str, start: i64) -> String {
    let clean: String = title
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || " -_()".contains(c) {
                c
            } else {
                '_'
            }
        })
        .collect();
    let mut end = 0;
    for (at, c) in clean.char_indices() {
        if at + c.len_utf8() > NAME_BYTES {
            break;
        }
        end = at + c.len_utf8();
    }
    let clean = clean[..end].trim();
    let when = humantime::format_rfc3339_seconds(
        std::time::UNIX_EPOCH + Duration::from_secs(start.max(0) as u64),
    )
    .to_string();
    let when = when[..16.min(when.len())].replace([':', 'T'], "-");
    format!(
        "{} {when} [{id}].ts",
        if clean.is_empty() { "Recording" } else { clean }
    )
}

/// Loads an account as the authentication middleware would.
fn load_user(c: &rusqlite::Connection, id: i64) -> Result<Option<User>> {
    Ok(c.query_row(
        "SELECT u.id,u.admin,pc.max_age,coalesce(pc.block_unrated,0) FROM users u LEFT JOIN ovl_parental pc ON pc.user_id=u.id WHERE u.id=?",
        [id],
        |r| Ok(User::new(r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
    )
    .optional()?)
}

/// The most recordings running at any moment in `[start, stop)`, counting
/// the given intervals and one more.
pub fn peak(intervals: &[(i64, i64)], start: i64, stop: i64) -> usize {
    let mut edges: Vec<(i64, i32)> = Vec::new();
    for &(s, e) in intervals {
        let (s, e) = (s.max(start), e.min(stop));
        if s < e {
            edges.push((s, 1));
            edges.push((e, -1));
        }
    }
    // Ends before starts at the same moment: back-to-back is no overlap.
    edges.sort();
    let (mut now, mut most) = (0i32, 0i32);
    for (_, d) in edges {
        now += d;
        most = most.max(now);
    }
    most as usize + 1
}

fn row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Value> {
    Ok(json!({
        "id": r.get::<_, i64>(0)?,
        "channel_id": r.get::<_, i64>(1)?,
        "channel_name": r.get::<_, String>(2)?,
        "title": r.get::<_, String>(3)?,
        "start": r.get::<_, i64>(4)?,
        "stop": r.get::<_, i64>(5)?,
        "status": r.get::<_, String>(6)?,
        "file": r.get::<_, Option<String>>(7)?,
        "bytes": r.get::<_, i64>(8)?,
        "error": r.get::<_, Option<String>>(9)?,
        "owner": r.get::<_, String>(10)?,
    }))
}
const COLUMNS: &str = "r.id,r.channel_id,r.channel_name,r.title,r.start,r.stop,r.status,r.file,r.bytes,r.error,u.name";

async fn require(app: &App, u: User) -> Result<()> {
    if app.db.call(move |c| crate::livetv::allowed(c, u)).await? {
        Ok(())
    } else {
        Err(Error::new(403, "live TV not allowed"))
    }
}

/// `GET /livetv/recordings`: the caller's recordings (an administrator's
/// list has everyone's), newest first, and whether recording is configured.
pub async fn list(
    State(app): State<Arc<App>>,
    Extension(u): Extension<User>,
) -> Result<Json<Value>> {
    require(&app, u).await?;
    let recordings = app
        .db
        .call(move |c| {
            Ok(c.prepare(&format!(
                "SELECT {COLUMNS} FROM ovl_recordings r JOIN users u ON u.id=r.user_id
                 WHERE ? OR r.user_id=? ORDER BY r.start DESC,r.id DESC LIMIT ?"
            ))?
            .query_map(params![u.admin, u.id, LIST_LIMIT], row)?
            .collect::<rusqlite::Result<Vec<_>>>()?)
        })
        .await?;
    Ok(Json(json!({
        "configured": app.config.recordings.is_some(),
        "max_recordings": app.config.max_recordings,
        "recordings": recordings,
    })))
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase", deny_unknown_fields)]
pub struct NewRecording {
    #[serde(rename = "ChannelID")]
    channel_id: i64,
    #[serde(default)]
    start: Option<i64>,
    #[serde(default)]
    stop: Option<i64>,
    /// Instead of Start and Stop: record from now for this long, so a
    /// client's clock does not matter.
    #[serde(default)]
    seconds: Option<i64>,
    #[serde(default)]
    title: Option<String>,
}

/// `POST /livetv/recordings`: schedules a recording of a channel. A start
/// in the past means now.
pub async fn create(
    State(app): State<Arc<App>>,
    Extension(u): Extension<User>,
    body: Bytes,
) -> Result<(StatusCode, Json<Value>)> {
    let b: NewRecording = auth::parse(&body)?;
    require(&app, u).await?;
    // Unconfigured, unavailable or misplaced folders are reported at once.
    destination(&app, false).await?;
    let now = auth::now();
    let (start, stop) = match (b.start, b.stop, b.seconds) {
        (Some(start), Some(stop), None) => (start.max(now), stop),
        (None, None, Some(seconds)) if seconds > 0 => (now, now.saturating_add(seconds)),
        _ => {
            return Err(Error::new(
                400,
                "give Start and Stop, or a positive Seconds alone",
            ));
        }
    };
    if stop <= start {
        return Err(Error::new(
            400,
            "a recording must end after it starts and in the future",
        ));
    }
    if stop - start > MAX_DURATION {
        return Err(Error::new(400, "a recording may be at most 12 hours long"));
    }
    if start > now + MAX_AHEAD {
        return Err(Error::new(
            400,
            "a recording may start at most 30 days ahead",
        ));
    }
    let title = b
        .title
        .map(|t| t.trim().to_owned())
        .filter(|t| !t.is_empty());
    if title
        .as_ref()
        .is_some_and(|t| t.chars().any(char::is_control))
    {
        return Err(Error::new(400, "title must not contain control characters"));
    }
    let max = app.config.max_recordings;
    let created = app
        .db
        .call(move |c| {
            let tx = c.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
            let channel: String = tx
                .query_row("SELECT name FROM ovl_channels WHERE id=?", [b.channel_id], |r| r.get(0))
                .optional()?
                .ok_or_else(|| Error::new(404, "channel not found"))?;
            let (pending, total): (i64, i64) = tx.query_row(
                "SELECT count(*) FILTER (WHERE status='scheduled'),count(*) FROM ovl_recordings WHERE user_id=?",
                [u.id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?;
            if pending >= MAX_PENDING {
                return Err(Error::new(409, "too many scheduled recordings"));
            }
            if total >= MAX_PER_ACCOUNT {
                return Err(Error::new(
                    409,
                    "too many recordings; delete some first",
                ));
            }
            let busy: Vec<(i64, i64)> = tx
                .prepare("SELECT start,stop FROM ovl_recordings WHERE status IN ('scheduled','recording') AND start<? AND stop>?")?
                .query_map(params![stop, start], |r| Ok((r.get(0)?, r.get(1)?)))?
                .collect::<rusqlite::Result<_>>()?;
            if peak(&busy, start, stop) > max {
                return Err(Error::new(
                    409,
                    format!("{max} recordings are already scheduled at that time"),
                ));
            }
            let title: String = title
                .or_else(|| Some(channel.trim().to_owned()).filter(|c| !c.is_empty()))
                .unwrap_or_else(|| "Recording".to_owned())
                .chars()
                .take(TITLE_MAX)
                .collect();
            let channel: String = channel.chars().take(200).collect();
            tx.execute(
                "INSERT INTO ovl_recordings(user_id,channel_id,channel_name,title,start,stop,status,created) VALUES(?,?,?,?,?,?,'scheduled',?)",
                params![u.id, b.channel_id, channel, title, start, stop, now],
            )?;
            let id = tx.last_insert_rowid();
            let created = tx.query_row(
                &format!("SELECT {COLUMNS} FROM ovl_recordings r JOIN users u ON u.id=r.user_id WHERE r.id=?"),
                [id],
                row,
            )?;
            tx.commit()?;
            Ok(created)
        })
        .await?;
    app.dvr.wake.notify_one();
    Ok((StatusCode::CREATED, Json(created)))
}

/// A recording the caller may change: their own, or any for an
/// administrator. Others' are not found.
async fn owned(app: &App, u: User, id: i64) -> Result<(String, Option<String>, Option<String>)> {
    app.db
        .call(move |c| {
            c.query_row(
                "SELECT status,file,folder FROM ovl_recordings WHERE id=? AND (? OR user_id=?)",
                params![id, u.admin, u.id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?
            .ok_or_else(|| Error::new(404, "recording not found"))
        })
        .await
}

/// `POST /livetv/recordings/{id}/stop`: cancels a scheduled recording, or
/// ends a running one early and keeps what was recorded (it finishes
/// shortly after the answer).
pub async fn stop(
    State(app): State<Arc<App>>,
    Extension(u): Extension<User>,
    Path(id): Path<i64>,
) -> Result<StatusCode> {
    require(&app, u).await?;
    let (status, _, _) = owned(&app, u, id).await?;
    match status.as_str() {
        "scheduled" => {
            let changed = app
                .db
                .call(move |c| {
                    Ok(c.execute(
                        "UPDATE ovl_recordings SET status='cancelled' WHERE id=? AND status='scheduled'",
                        [id],
                    )?)
                })
                .await?;
            if changed == 0 && !app.dvr.stop(id, Reason::Stopped) {
                return Err(Error::new(409, "the recording has already finished"));
            }
            app.dvr.wake.notify_one();
            Ok(StatusCode::NO_CONTENT)
        }
        "recording" if app.dvr.stop(id, Reason::Stopped) => Ok(StatusCode::NO_CONTENT),
        _ => Err(Error::new(409, "the recording is not scheduled or running")),
    }
}

/// `DELETE /livetv/recordings/{id}`: removes a recording that is not
/// running, and its file.
pub async fn delete(
    State(app): State<Arc<App>>,
    Extension(u): Extension<User>,
    Path(id): Path<i64>,
) -> Result<StatusCode> {
    require(&app, u).await?;
    let (status, file, folder) = owned(&app, u, id).await?;
    if status == "recording" {
        return Err(Error::new(409, "stop the recording before deleting it"));
    }
    if let Some(file) = &file
        && here(&app, folder.as_deref()).await
    {
        // An unavailable folder keeps the record, so the file is not lost
        // track of. A file in another folder (recording was moved, or is
        // off) is not reachable: only its record goes.
        match destination(&app, false).await {
            Ok(dest) => remove_file(&dest, file).await?,
            Err(e) if e.0 != StatusCode::CONFLICT => return Err(e),
            Err(_) => {}
        }
    }
    let removed = app
        .db
        .call(move |c| {
            Ok(c.execute(
                "DELETE FROM ovl_recordings WHERE id=? AND status<>'recording'",
                [id],
            )?)
        })
        .await?;
    if removed == 0 {
        return Err(Error::new(409, "the recording started; stop it first"));
    }
    Ok(StatusCode::NO_CONTENT)
}

/// Starts the scheduler: recovery, then recordings as they fall due, and
/// retention.
pub fn start(app: Arc<App>) {
    let task = app.clone();
    app.tasks.spawn(async move {
        let app = task;
        if let Err(error) = recover(&app).await {
            tracing::warn!(%error, "recording recovery failed");
        }
        let mut retention = tokio::time::Instant::now();
        loop {
            let next = match run_due(&app).await {
                Ok(next) => next,
                Err(error) => {
                    tracing::warn!(%error, "recording scheduler pass failed");
                    Duration::from_secs(30)
                }
            };
            if tokio::time::Instant::now() >= retention {
                retention = tokio::time::Instant::now() + Duration::from_secs(3600);
                if let Err(error) = retain(&app).await {
                    tracing::warn!(%error, "recording retention failed");
                }
            }
            tokio::select! {
                _ = app.cancel.cancelled() => break,
                _ = app.dvr.wake.notified() => {}
                _ = tokio::time::sleep(next) => {}
            }
        }
    });
}

/// Recordings a restart cut short become interrupted, their partial file
/// renamed and kept (or removed when empty); one whose end is more than a
/// minute ahead continues in a new recording.
async fn recover(app: &Arc<App>) -> Result<()> {
    let cut: Vec<(i64, Option<String>, Option<String>)> = app
        .db
        .call(|c| {
            Ok(
                c.prepare("SELECT id,file,folder FROM ovl_recordings WHERE status='recording'")?
                    .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
                    .collect::<rusqlite::Result<_>>()?,
            )
        })
        .await?;
    if cut.is_empty() {
        return Ok(());
    }
    let dest = destination(app, false).await.ok();
    let mut results = Vec::new();
    for (id, file, folder) in cut {
        let reachable = match (&dest, folder.as_deref()) {
            (Some(dest), Some(folder)) => dest.to_string_lossy() == folder,
            (Some(_), None) => true,
            (None, _) => false,
        };
        let (file, bytes) = match (&dest, file) {
            (Some(dest), Some(file)) if reachable => settle(dest, &file).await,
            // Not settled: the file on disk still has its partial name.
            (_, Some(file)) => (Some(format!("{file}{PARTIAL}")), 0),
            (_, None) => (None, 0),
        };
        results.push((id, file, bytes));
    }
    let now = auth::now();
    app.db
        .call(move |c| {
            let tx = c.transaction()?;
            for (id, file, bytes) in results {
                tx.execute(
                    "UPDATE ovl_recordings SET status='interrupted',file=?,bytes=?,error='interrupted by a restart' WHERE id=?",
                    params![file, bytes, id],
                )?;
                tx.execute(
                    "INSERT INTO ovl_recordings(user_id,channel_id,channel_name,title,start,stop,status,created)
                     SELECT user_id,channel_id,channel_name,substr(title||' (continued)',1,200),?2,stop,'scheduled',?2 FROM ovl_recordings WHERE id=?1 AND stop>?2+60",
                    params![id, now],
                )?;
            }
            tx.commit()?;
            Ok(())
        })
        .await
}

/// Finishes a recording's file: the partial file is renamed to its name
/// when it has content, or removed when empty. Returns the name kept, if
/// any, and its size.
async fn settle(dest: &std::path::Path, name: &str) -> (Option<String>, i64) {
    let partial = format!("{name}{PARTIAL}");
    let bytes = size_of(dest.join(&partial)).await;
    if bytes == 0 {
        let _ = remove_file(dest, &partial).await;
        // A file already renamed (a restart after the rename) is kept.
        let done = size_of(dest.join(name)).await;
        return if done > 0 {
            (Some(name.to_owned()), done)
        } else {
            (None, 0)
        };
    }
    let (from, to) = (dest.join(&partial), dest.join(name));
    let renamed = blocking(move || {
        // Never replace an existing file of that name.
        if std::fs::symlink_metadata(&to).is_ok() {
            return false;
        }
        std::fs::rename(from, to).is_ok()
    })
    .await
    .unwrap_or(false);
    if renamed {
        (Some(name.to_owned()), bytes)
    } else {
        (Some(partial), bytes)
    }
}

struct Due {
    id: i64,
    user: i64,
    channel: i64,
    title: String,
    start: i64,
    stop: i64,
}

/// Fails recordings whose end passed before they could start, starts due
/// ones while there is room (others wait for a running one to end), and
/// returns how long until the next one is due (at most a minute).
async fn run_due(app: &Arc<App>) -> Result<Duration> {
    let now = auth::now();
    let (due, next): (Vec<Due>, Option<i64>) = app
        .db
        .call(move |c| {
            c.execute(
                "UPDATE ovl_recordings SET status='failed',error='not recorded: the server was stopped, or too many recordings were running' WHERE status='scheduled' AND stop<=?",
                [now],
            )?;
            let due = c
                .prepare("SELECT id,user_id,channel_id,title,start,stop FROM ovl_recordings WHERE status='scheduled' AND start<=? ORDER BY start,id LIMIT 32")?
                .query_map([now], |r| {
                    Ok(Due { id: r.get(0)?, user: r.get(1)?, channel: r.get(2)?, title: r.get(3)?, start: r.get(4)?, stop: r.get(5)? })
                })?
                .collect::<rusqlite::Result<_>>()?;
            let next = c.query_row(
                "SELECT min(start) FROM ovl_recordings WHERE status='scheduled' AND start>?",
                [now],
                |r| r.get(0),
            )?;
            Ok((due, next))
        })
        .await?;
    for due in due {
        let id = due.id;
        if app.config.recordings.is_none() {
            finish(
                app,
                id,
                "failed",
                Some("recordings are not configured".into()),
                None,
            )
            .await;
            continue;
        }
        let active = Active {
            cancel: app.cancel.child_token(),
            reason: Arc::new(Mutex::new(None)),
        };
        let (cancel, reason) = (active.cancel.clone(), active.reason.clone());
        {
            let mut running = app.dvr.active.lock().unwrap_or_else(|e| e.into_inner());
            // Full: it waits, and a running recording's end wakes the
            // scheduler. It fails only if its own end passes first.
            if running.len() >= app.config.max_recordings {
                break;
            }
            // Registered before it is claimed, so a stop in between finds it.
            running.insert(id, active);
        }
        let claimed = app
            .db
            .call(move |c| {
                Ok(c.execute(
                    "UPDATE ovl_recordings SET status='recording' WHERE id=? AND status='scheduled'",
                    [id],
                )?)
            })
            .await;
        if !matches!(claimed, Ok(1)) {
            app.dvr
                .active
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .remove(&id);
            claimed?;
            continue;
        }
        let task = app.clone();
        app.tasks.spawn(async move {
            let app = task;
            let outcome = record(&app, &due, cancel, reason).await;
            app.dvr
                .active
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .remove(&id);
            if let Some((status, error, file, bytes)) = outcome {
                let saved = finish(&app, id, status, error, Some((file.clone(), bytes))).await;
                // Its record is gone (its owner was deleted): so is the file.
                if saved == Some(0)
                    && let Some(file) = file
                    && let Ok(dest) = destination(&app, false).await
                {
                    let _ = remove_file(&dest, &file).await;
                }
            }
            app.dvr.wake.notify_one();
        });
    }
    let wait = next.map_or(60, |n| (n - auth::now()).clamp(1, 60));
    Ok(Duration::from_secs(wait as u64))
}

/// Saves a recording's result, retrying a busy database. Returns the rows
/// changed, or `None` when it could not be saved (recovery at the next start
/// settles it).
async fn finish(
    app: &Arc<App>,
    id: i64,
    status: &'static str,
    error: Option<String>,
    file: Option<(Option<String>, i64)>,
) -> Option<usize> {
    let error = error.map(|e| e.chars().take(500).collect::<String>());
    for attempt in 0..3 {
        let (error, file) = (error.clone(), file.clone());
        let result = app
            .db
            .call(move |c| {
                Ok(match file {
                    Some((file, bytes)) => c.execute(
                        "UPDATE ovl_recordings SET status=?,error=?,file=?,bytes=? WHERE id=?",
                        params![status, error, file, bytes, id],
                    )?,
                    None => c.execute(
                        "UPDATE ovl_recordings SET status=?,error=? WHERE id=?",
                        params![status, error, id],
                    )?,
                })
            })
            .await;
        match result {
            Ok(changed) => return Some(changed),
            Err(error) => {
                tracing::warn!(%error, recording = id, attempt, "recording result not saved");
                if app.cancel.is_cancelled() {
                    return None;
                }
                tokio::time::sleep(Duration::from_secs(1 << attempt)).await;
            }
        }
    }
    None
}

type Outcome = Option<(&'static str, Option<String>, Option<String>, i64)>;

/// Runs one recording until its end by the clock. `None` when the server is
/// stopping: the row stays `recording` for recovery at the next start.
async fn record(
    app: &Arc<App>,
    due: &Due,
    cancel: CancellationToken,
    reason: Arc<Mutex<Option<Reason>>>,
) -> Outcome {
    let failed = |message: &str| Some(("failed", Some(message.to_owned()), None, 0));
    let (user, channel) = (due.user, due.channel);
    let checked = app
        .db
        .call(move |c| {
            let Some(owner) = load_user(c, user)? else {
                return Ok(None);
            };
            if !crate::livetv::allowed(c, owner)? {
                return Ok(None);
            }
            Ok(
                c.query_row("SELECT url FROM ovl_channels WHERE id=?", [channel], |r| {
                    r.get::<_, String>(0)
                })
                .optional()?
                .map(|url| (owner, url)),
            )
        })
        .await;
    let (owner, url) = match checked {
        Ok(Some(found)) => found,
        Ok(None) => return failed("the channel or its owner's live TV access is gone"),
        Err(e) => return failed(&e.1),
    };
    if !crate::livetv::allowed_stream(&url) {
        return failed("the channel's address is not allowed");
    }
    let dest = match destination(app, true).await {
        Ok(dest) => dest,
        Err(e) => return failed(&e.1),
    };
    if free_space(dest.clone())
        .await
        .is_none_or(|free| free < app.config.min_free_bytes)
    {
        return failed("the recording folder is full");
    }
    let name = file_name(due.id, &due.title, due.start);
    let partial = format!("{name}{PARTIAL}");
    // Noted before the file exists, so a crash between the two leaves a
    // record recovery can settle rather than an untracked file.
    let (id, stored, folder) = (due.id, name.clone(), dest.to_string_lossy().into_owned());
    if app
        .db
        .call(move |c| {
            Ok(c.execute(
                "UPDATE ovl_recordings SET file=?,folder=? WHERE id=?",
                params![stored, folder, id],
            )?)
        })
        .await
        .is_err()
    {
        return failed("the recording could not be saved");
    }
    let created = {
        let path = dest.join(&partial);
        blocking(move || {
            std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(path)
        })
        .await
    };
    let file = match created {
        Some(Ok(file)) => file,
        _ => return failed("the recording file could not be created"),
    };
    let remaining = (due.stop - auth::now()).max(1);
    let mut args = crate::playback::live_input_args(&url);
    // One video and one audio track, as live playback takes: an HLS master
    // playlist is otherwise downloaded in every variant at once. FFmpeg ends
    // the recording at its length (and so writes out what it holds); a
    // stream that stalls or jumps in time is ended by the clock, a little
    // after its end, below.
    args.extend([
        "-t".to_owned(),
        remaining.to_string(),
        "-map".into(),
        "0:v:0?".into(),
        "-map".into(),
        "0:a:0?".into(),
        "-c".into(),
        "copy".into(),
        "-f".into(),
        "mpegts".into(),
        "pipe:3".into(),
    ]);
    let process = crate::media::process_media(
        app,
        "ffmpeg",
        args,
        None,
        Duration::from_secs(remaining as u64 + 120),
        1024,
        cancel.clone(),
        vec![file],
    );
    tokio::pin!(process);
    let began = tokio::time::Instant::now();
    let end = tokio::time::Instant::now() + Duration::from_secs(remaining as u64 + END_GRACE);
    let mut tick = tokio::time::interval(CHECK_EVERY);
    tick.tick().await;
    let mut ticks = 0u32;
    let result = loop {
        tokio::select! {
            result = &mut process => break result,
            _ = tokio::time::sleep_until(end), if !cancel.is_cancelled() => {
                reason.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert(Reason::Ended);
                cancel.cancel();
            }
            _ = tick.tick() => {
                ticks += 1;
                let mut why = None;
                if free_space(dest.clone()).await.is_none_or(|free| free < app.config.min_free_bytes) {
                    why = Some(Reason::Full);
                } else if ticks.is_multiple_of(6) {
                    let allowed = app.db.call(move |c| Ok(match load_user(c, owner.id)? {
                        Some(owner) => crate::livetv::allowed(c, owner)?,
                        None => false,
                    })).await;
                    if matches!(allowed, Ok(false)) {
                        why = Some(Reason::Revoked);
                    }
                }
                if let Some(why) = why {
                    reason.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert(why);
                    cancel.cancel();
                }
            }
        }
    };
    let why = *reason.lock().unwrap_or_else(|e| e.into_inner());
    if why.is_none() && app.cancel.is_cancelled() {
        return None;
    }
    let (file, bytes) = settle(&dest, &name).await;
    let (status, error) = match (why, result) {
        (Some(Reason::Ended), _) => ("completed", None),
        (Some(Reason::Stopped), _) => ("completed", Some("stopped early".to_owned())),
        (Some(Reason::Full), _) => ("failed", Some("the recording folder is full".to_owned())),
        (Some(Reason::Revoked), _) => ("failed", Some("live TV access was removed".to_owned())),
        (None, Ok(_)) if auth::now() >= due.stop - 5 => ("completed", None),
        // A source that died well before the end failed; one sent faster
        // than real time reaches the length early too, so most of the way
        // there counts as recorded, with a note.
        (None, Ok(_)) if began.elapsed().as_secs() * 2 < remaining as u64 => {
            ("failed", Some("the stream ended early".to_owned()))
        }
        (None, Ok(_)) => (
            "completed",
            Some("the stream ended before the scheduled end".to_owned()),
        ),
        (None, Err(e)) => ("failed", Some(format!("recording failed: {}", e.1))),
    };
    Some((status, error, file, bytes))
}

/// Deletes finished recordings, and their files, older than the configured
/// retention; one whose file cannot be removed is skipped, not retried
/// before the rest.
async fn retain(app: &Arc<App>) -> Result<()> {
    let Some(keep) = app.config.recording_keep else {
        return Ok(());
    };
    let Ok(dest) = destination(app, false).await else {
        return Ok(());
    };
    let current = dest.to_string_lossy().into_owned();
    let before = auth::now() - keep.as_secs() as i64;
    let mut after = (i64::MIN, i64::MIN);
    for _ in 0..10 {
        let old: Vec<(i64, i64, Option<String>, Option<String>)> = app
            .db
            .call(move |c| {
                Ok(c.prepare("SELECT id,stop,file,folder FROM ovl_recordings WHERE status IN ('completed','failed','cancelled','interrupted') AND stop<? AND (stop,id)>(?,?) ORDER BY stop,id LIMIT 100")?
                    .query_map(params![before, after.0, after.1], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?
                    .collect::<rusqlite::Result<_>>()?)
            })
            .await?;
        let Some(&(last, stop, _, _)) = old.last() else {
            break;
        };
        after = (stop, last);
        for (id, _, file, folder) in old {
            // A file in another folder is not reachable: its record goes.
            if let Some(file) = file
                && folder.as_deref().is_none_or(|f| f == current)
                && let Err(error) = remove_file(&dest, &file).await
            {
                tracing::warn!(%error, recording = id, "old recording not removed");
                continue;
            }
            app.db
                .call(move |c| {
                    c.execute("DELETE FROM ovl_recordings WHERE id=?", [id])?;
                    Ok(())
                })
                .await?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overlaps_are_counted_at_their_busiest() {
        assert_eq!(peak(&[], 0, 10), 1);
        assert_eq!(peak(&[(0, 10)], 0, 10), 2);
        // Back to back is not an overlap.
        assert_eq!(peak(&[(0, 5), (10, 20)], 5, 10), 1);
        // Two that do not overlap each other count one at a time.
        assert_eq!(peak(&[(0, 4), (6, 10)], 0, 10), 2);
        assert_eq!(peak(&[(0, 6), (4, 10)], 0, 10), 3);
    }

    #[test]
    fn file_names_are_plain() {
        assert_eq!(
            file_name(7, "News: Late/Edition", 0),
            "News_ Late_Edition 1970-01-01-00-00 [7].ts"
        );
        assert_eq!(file_name(8, "../..", 0), "_____ 1970-01-01-00-00 [8].ts");
        assert_eq!(file_name(9, "", 0), "Recording 1970-01-01-00-00 [9].ts");
        assert!(file_name(1, &"x".repeat(500), 0).len() < 200);
        // Long names in other scripts stay within a file name's 255 bytes.
        let cjk = file_name(123_456, &"録".repeat(200), 1_800_000_000);
        assert!(cjk.len() <= 200 && cjk.starts_with("録"), "{cjk}");
    }
}
