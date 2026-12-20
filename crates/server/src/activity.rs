//! Administrator activity: current playback sessions, recent playback
//! history with bounded retention, and the state of scheduled work.
use crate::{
    App,
    auth::{self, User},
    error::{Error, Result},
};
use axum::{
    Extension, Json,
    extract::{Path, State},
};
use rusqlite::{OptionalExtension, params};
use serde_json::{Value, json};
use std::sync::{Arc, atomic::Ordering};

/// History older than this is removed.
pub const HISTORY_DAYS: i64 = 90;
/// At most this many history rows are kept.
pub const HISTORY_ROWS: i64 = 100_000;
/// Entries returned for recent history and per-account totals.
const RECENT: i64 = 100;
/// The window per-account totals cover.
const TOTALS_DAYS: i64 = 30;
/// How long an administrator's stop waits for the session to be reaped.
const STOP_WAIT: std::time::Duration = std::time::Duration::from_secs(30);
/// How long per-account totals are reused; computing them reads up to a
/// month of history on the single database thread.
const TOTALS_CACHE: std::time::Duration = std::time::Duration::from_secs(60);

/// A readable title for a library item or a live channel.
fn title(c: &rusqlite::Connection, live: bool, item: i64) -> rusqlite::Result<String> {
    let sql = if live {
        "SELECT name FROM ovl_channels WHERE id=?"
    } else {
        "SELECT CASE WHEN series<>'' THEN series||' S'||printf('%02d',season)||'E'||printf('%02d',episode)||' · '||title ELSE title END FROM items WHERE id=?"
    };
    Ok(c.query_row(sql, [item], |r| r.get(0))
        .optional()?
        .unwrap_or_default())
}

/// A start of the same title by the same account within this long of the
/// play's latest restart, such as a seek or track change that restarts a
/// session, is the same play.
pub const REPEAT_WINDOW: i64 = 600;

/// Records a play in the background, so playback never waits for the
/// database and a dropped request cannot strand a registered session.
pub fn record_play(app: &Arc<App>, user: i64, item: i64, live: bool, mode: &str) {
    let task = app.clone();
    let mode = mode.to_owned();
    // The start time is taken now, not when the task runs.
    let started = auth::now();
    app.tasks.spawn(async move {
        tokio::select! {
            _ = task.cancel.cancelled() => {}
            () = record(&task, user, item, live, &mode, started) => {}
        }
    });
}

/// Records a play unless the account started the same title within
/// [`REPEAT_WINDOW`]. A failure is logged and never stops playback.
pub async fn record(app: &Arc<App>, user: i64, item: i64, live: bool, mode: &str, started: i64) {
    let mode: String = mode.chars().take(32).collect();
    let result = app
        .db
        .call(move |c| {
            let column = if live { "channel_id" } else { "item_id" };
            // Either side of the latest restart, so starts recorded slightly
            // out of order still merge.
            let repeat: Option<i64> = c
                .query_row(
                    &format!("SELECT id FROM ovl_playback_history WHERE last_seen BETWEEN ? AND ? AND user_id=? AND {column}=? ORDER BY id DESC LIMIT 1"),
                    params![started - REPEAT_WINDOW, started + REPEAT_WINDOW, user, item],
                    |r| r.get(0),
                )
                .optional()?;
            if let Some(play) = repeat {
                c.execute(
                    "UPDATE ovl_playback_history SET last_seen=max(last_seen,?) WHERE id=?",
                    params![started, play],
                )?;
                return Ok(());
            }
            let title: String = title(c, live, item)?.chars().take(EXPORT_TEXT as usize).collect();
            c.execute(
                "INSERT INTO ovl_playback_history(user_id,item_id,channel_id,title,live,mode,started,last_seen) VALUES(?,?,?,?,?,?,?,?)",
                params![user, (!live).then_some(item), live.then_some(item), title, live, mode, started, started],
            )?;
            Ok(())
        })
        .await;
    if let Err(error) = result {
        tracing::warn!(reason = %error.1, "playback history not recorded");
    }
}

/// Applies history retention; run with the other per-minute maintenance.
pub fn prune(c: &rusqlite::Connection) -> rusqlite::Result<()> {
    c.execute(
        "DELETE FROM ovl_playback_history WHERE started<?",
        [auth::now() - HISTORY_DAYS * 86400],
    )?;
    c.execute(
        "DELETE FROM ovl_playback_history WHERE id<=(SELECT id FROM ovl_playback_history ORDER BY id DESC LIMIT 1 OFFSET ?)",
        [HISTORY_ROWS],
    )?;
    Ok(())
}

/// Current sessions, recent history, per-account totals and scheduled work.
pub async fn activity(
    State(app): State<Arc<App>>,
    Extension(u): Extension<User>,
) -> Result<Json<Value>> {
    auth::admin(u)?;
    let streams: Vec<(String, Arc<crate::playback::Stream>)> = app
        .streams
        .lock()
        .await
        .iter()
        .map(|(id, s)| (id.clone(), s.clone()))
        .collect();
    let mut sessions = Vec::with_capacity(streams.len());
    for (id, s) in &streams {
        sessions.push((
            json!({
                "id": id, "user_id": s.owner, "item_id": s.item, "live": s.live,
                "mode": s.mode, "started": s.started,
                "last_request": s.touched.load(Ordering::Relaxed),
                "finished": s.finished.load(Ordering::Acquire),
                "error": s.error.lock().await.clone(),
                "accelerator": s.accelerator.lock().await.clone(),
            }),
            s.owner,
            s.live,
            s.item,
        ));
    }
    let scanning = app.scans.available_permits() == 0;
    let last_scan = app.last_scan.load(Ordering::Relaxed);
    let mut scan_task = app.schedules.describe(crate::schedule::LIBRARY_SCAN);
    scan_task["running"] = scanning.into();
    scan_task["last_finished"] = (last_scan > 0).then_some(last_scan).into();
    let mut livetv_task = app.schedules.describe(crate::schedule::LIVE_TV_REFRESH);
    let cached = app
        .activity_totals
        .lock()
        .expect("totals cache")
        .as_ref()
        .filter(|(at, _)| at.elapsed() < TOTALS_CACHE)
        .map(|(_, totals)| totals.clone());
    let fresh = cached.is_none();
    let mut out = app
        .db
        .call(move |c| {
            let mut current = Vec::with_capacity(sessions.len());
            for (mut session, owner, live, item) in sessions {
                session["user"] = c
                    .query_row("SELECT name FROM users WHERE id=?", [owner], |r| r.get::<_, String>(0))
                    .optional()?
                    .unwrap_or_default()
                    .into();
                session["title"] = title(c, live, item)?.into();
                current.push(session);
            }
            current.sort_by_key(|s| std::cmp::Reverse(s["started"].as_i64()));
            let history = c
                .prepare("SELECT h.started,u.name,h.title,h.live,h.mode FROM ovl_playback_history h JOIN users u ON u.id=h.user_id ORDER BY h.id DESC LIMIT ?")?
                .query_map([RECENT], |r| {
                    Ok(json!({"started": r.get::<_, i64>(0)?, "user": r.get::<_, String>(1)?, "title": r.get::<_, String>(2)?, "live": r.get::<_, bool>(3)?, "mode": r.get::<_, String>(4)?}))
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            let totals = match cached {
                Some(totals) => totals,
                None => Value::Array(c
                .prepare("SELECT u.name,count(*),max(h.started) FROM ovl_playback_history h JOIN users u ON u.id=h.user_id WHERE h.started>=? GROUP BY h.user_id ORDER BY count(*) DESC,u.name LIMIT ?")?
                .query_map(params![auth::now() - TOTALS_DAYS * 86400, RECENT], |r| {
                    Ok(json!({"user": r.get::<_, String>(0)?, "plays": r.get::<_, i64>(1)?, "last": r.get::<_, i64>(2)?}))
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?),
            };
            let tuners = c
                .prepare("SELECT name,refreshed,error FROM ovl_tuners ORDER BY id LIMIT 50")?
                .query_map([], |r| {
                    Ok(json!({"name": r.get::<_, String>(0)?, "refreshed": r.get::<_, Option<i64>>(1)?, "error": r.get::<_, Option<String>>(2)?}))
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            livetv_task["tuners"] = tuners.into();
            // When a daily time is set, the next run it gives.
            let now = auth::now();
            for task in [&mut scan_task, &mut livetv_task] {
                let next = match task["daily_at"].as_str() {
                    Some(at) => {
                        let minute = at[..2].parse::<i64>().unwrap_or(0) * 60
                            + at[3..].parse::<i64>().unwrap_or(0);
                        Some(crate::schedule::slots(c, minute, now)?.1)
                    }
                    None => None,
                };
                task["next_run"] = next.into();
            }
            let offset: i64 = c.query_row(
                "SELECT unixepoch(datetime(?1,'unixepoch','localtime'))-?1",
                [now],
                |r| r.get(0),
            )?;
            Ok(json!({
                "sessions": current,
                "history": history,
                "totals": totals,
                "totals_days": TOTALS_DAYS,
                "retention_days": HISTORY_DAYS,
                "utc_offset_seconds": offset,
                "tasks": [
                    scan_task,
                    livetv_task,
                    {"name": "maintenance", "interval_seconds": 60},
                ],
            }))
        })
        .await?;
    if fresh {
        *app.activity_totals.lock().expect("totals cache") =
            Some((std::time::Instant::now(), out["totals"].clone()));
    }
    out["totals_cached_seconds"] = TOTALS_CACHE.as_secs().into();
    Ok(Json(out))
}

/// Rows read per database call while exporting, so an export never holds
/// the database thread for the whole history.
const EXPORT_CHUNK: i64 = 5000;
/// Characters of a title or account name exported, so a chunk stays small
/// whatever an item's metadata holds.
const EXPORT_TEXT: i64 = 500;

/// One CSV field: quoted, and with a leading character a spreadsheet would
/// read as a formula made literal.
fn csv_field(out: &mut String, value: &str) {
    out.push('"');
    if value.starts_with(['=', '+', '-', '@', '\t', '\r']) {
        out.push('\'');
    }
    out.push_str(&value.replace('"', "\"\""));
    out.push('"');
}

/// RFC 3339 for a stored start, or empty for one no clock could give.
fn csv_time(out: &mut String, started: i64) {
    if (0..253_402_300_800).contains(&started) {
        let when = std::time::UNIX_EPOCH + std::time::Duration::from_secs(started as u64);
        out.push_str(&humantime::format_rfc3339_seconds(when).to_string());
    }
}

/// The next chunk of rows below `before`, formatted, with the lowest ID read
/// and whether the chunk was full. Formatting happens on the database thread
/// with the read, never on the request executor.
fn export_chunk(
    c: &rusqlite::Connection,
    before: i64,
) -> rusqlite::Result<(String, Option<i64>, bool)> {
    let mut out = String::new();
    let mut last = None;
    let mut rows = 0;
    let mut statement = c.prepare_cached(
        "SELECT h.id,h.started,substr(u.name,1,?3),substr(h.title,1,?3),h.mode,h.live FROM ovl_playback_history h JOIN users u ON u.id=h.user_id WHERE h.id<?1 ORDER BY h.id DESC LIMIT ?2",
    )?;
    let mut query = statement.query(params![before, EXPORT_CHUNK, EXPORT_TEXT])?;
    while let Some(r) = query.next()? {
        rows += 1;
        last = Some(r.get::<_, i64>(0)?);
        csv_time(&mut out, r.get(1)?);
        for column in 2..5 {
            out.push(',');
            csv_field(&mut out, &r.get::<_, String>(column)?);
        }
        out.push_str(if r.get::<_, bool>(5)? {
            ",yes\r\n"
        } else {
            ",no\r\n"
        });
    }
    Ok((out, last, rows == EXPORT_CHUNK))
}

/// The retained play history as CSV, most recently recorded first, as an
/// administrator. The body is streamed one chunk at a time; one export runs
/// at a time, until its body ends or the client goes away.
pub async fn export_history(
    State(app): State<Arc<App>>,
    Extension(u): Extension<User>,
) -> Result<axum::response::Response> {
    use axum::http::header;
    use axum::response::IntoResponse;
    auth::admin(u)?;
    let permit = app
        .history_export
        .clone()
        .try_acquire_owned()
        .map_err(|_| Error::new(429, "an export is already running"))?;
    tracing::info!(by = u.id, "play history export started");
    struct Export {
        app: Arc<App>,
        before: Option<i64>,
        _permit: tokio::sync::OwnedSemaphorePermit,
    }
    let header_row = futures_util::stream::once(async {
        Ok::<_, std::io::Error>(axum::body::Bytes::from_static(
            b"started_utc,account,title,mode,live\r\n",
        ))
    });
    let state = Export {
        app,
        before: Some(i64::MAX),
        _permit: permit,
    };
    let rows = futures_util::stream::unfold(state, |mut state| async move {
        let before = state.before?;
        // Stopping aborts the body rather than ending it, so a client never
        // mistakes a cut-off export for a complete one.
        if state.app.cancel.is_cancelled() {
            state.before = None;
            return Some((Err(std::io::Error::other("server stopping")), state));
        }
        // One retry when the database queue is full, then the export ends.
        let mut result = state
            .app
            .db
            .call(move |c| Ok(export_chunk(c, before)?))
            .await;
        if matches!(&result, Err(error) if error.0.as_u16() == 503) {
            tokio::time::sleep(std::time::Duration::from_millis(200)).await;
            result = state
                .app
                .db
                .call(move |c| Ok(export_chunk(c, before)?))
                .await;
        }
        match result {
            Ok((text, last, full)) => {
                state.before = last.filter(|_| full);
                Some((Ok(axum::body::Bytes::from(text)), state))
            }
            Err(error) => {
                tracing::warn!(reason = %error.1, "play history export ended early");
                state.before = None;
                Some((Err(std::io::Error::other(error.1)), state))
            }
        }
    });
    use futures_util::StreamExt;
    Ok((
        [
            (header::CONTENT_TYPE, "text/csv; charset=utf-8"),
            (
                header::CONTENT_DISPOSITION,
                "attachment; filename=\"play-history.csv\"",
            ),
        ],
        axum::body::Body::from_stream(header_row.chain(rows)),
    )
        .into_response())
}

/// Stops any session, as an administrator, and waits for its process to be
/// reaped.
pub async fn stop_session(
    State(app): State<Arc<App>>,
    Extension(u): Extension<User>,
    Path(id): Path<String>,
) -> Result<Json<Value>> {
    auth::admin(u)?;
    let stream = app
        .streams
        .lock()
        .await
        .get(&id)
        .cloned()
        .ok_or_else(|| Error::new(404, "stream not found"))?;
    let mut done = stream.done.clone();
    stream.cancel.cancel();
    tracing::info!(session = %id, by = u.id, "administrator stopped a playback session");
    // Bounded: cleanup that stalls (a slow workspace removal) is reported
    // rather than holding the request open.
    if !*done.borrow()
        && tokio::time::timeout(STOP_WAIT, done.wait_for(|v| *v))
            .await
            .is_err()
    {
        return Err(Error::new(
            504,
            "stop requested; the session is still being cleaned up",
        ));
    }
    Ok(Json(json!({"ok": true})))
}
