//! Administrator activity: current playback sessions, recent playback
//! history with bounded retention, and the state of scheduled work.
use crate::{
    App,
    auth::{self, User},
    error::{Error, Result},
    playback::Stream,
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

/// Records a started session. A failure is logged and never stops playback.
pub async fn record(app: &Arc<App>, stream: &Stream) {
    let (user, item, live, started) = (stream.owner, stream.item, stream.live, stream.started);
    let mode: String = stream.mode.chars().take(32).collect();
    let result = app
        .db
        .call(move |c| {
            let title = title(c, live, item)?;
            c.execute(
                "INSERT INTO ovl_playback_history(user_id,item_id,channel_id,title,live,mode,started) VALUES(?,?,?,?,?,?,?)",
                params![user, (!live).then_some(item), live.then_some(item), title, live, mode, started],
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
    let streams: Vec<(String, Arc<Stream>)> = app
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
    let scan_interval = app.config.scan_interval.as_secs();
    let out = app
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
            let totals = c
                .prepare("SELECT u.name,count(*),max(h.started) FROM ovl_playback_history h JOIN users u ON u.id=h.user_id WHERE h.started>=? GROUP BY h.user_id ORDER BY count(*) DESC,u.name LIMIT ?")?
                .query_map(params![auth::now() - TOTALS_DAYS * 86400, RECENT], |r| {
                    Ok(json!({"user": r.get::<_, String>(0)?, "plays": r.get::<_, i64>(1)?, "last": r.get::<_, i64>(2)?}))
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            let tuners = c
                .prepare("SELECT name,refreshed,error FROM ovl_tuners ORDER BY id LIMIT 50")?
                .query_map([], |r| {
                    Ok(json!({"name": r.get::<_, String>(0)?, "refreshed": r.get::<_, Option<i64>>(1)?, "error": r.get::<_, Option<String>>(2)?}))
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            Ok(json!({
                "sessions": current,
                "history": history,
                "totals": totals,
                "totals_days": TOTALS_DAYS,
                "retention_days": HISTORY_DAYS,
                "tasks": [
                    {"name": "library-scan", "running": scanning, "interval_seconds": scan_interval, "last_finished": (last_scan > 0).then_some(last_scan)},
                    {"name": "live-tv-refresh", "interval_seconds": crate::livetv::REFRESH_INTERVAL.as_secs(), "tuners": tuners},
                    {"name": "maintenance", "interval_seconds": 60},
                ],
            }))
        })
        .await?;
    Ok(Json(out))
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
    if !*done.borrow() {
        let _ = done.wait_for(|v| *v).await;
    }
    tracing::info!(session = %id, by = u.id, "administrator stopped a playback session");
    Ok(Json(json!({"ok": true})))
}
