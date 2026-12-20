//! Each account's sign-ins: where it is signed in, and signing other
//! sessions out. Administrators can sign any account out everywhere.
use crate::{
    App,
    auth::{self, User},
    error::{Error, Result},
};
use axum::{
    Extension, Json,
    extract::{Path, State},
    http::HeaderMap,
};
use rusqlite::params;
use serde_json::{Value, json};
use std::sync::Arc;

/// Sign-ins listed per account; a session lasts a day, so more than this
/// is unusual.
const LISTED: i64 = 200;

/// Removes details of sessions that no longer exist; run with the other
/// per-minute maintenance.
pub fn prune(c: &rusqlite::Connection) -> rusqlite::Result<()> {
    c.execute(
        "DELETE FROM ovl_session_info WHERE NOT EXISTS(SELECT 1 FROM sessions s WHERE s.token=ovl_session_info.token)",
        [],
    )?;
    Ok(())
}

/// The caller's live sign-ins, newest first, marking the one making the
/// request. Sessions from before sign-in details were kept are counted.
pub async fn mine(
    State(app): State<Arc<App>>,
    Extension(u): Extension<User>,
    headers: HeaderMap,
) -> Result<Json<Value>> {
    let current = auth::digest(&auth::session_token(&headers));
    Ok(Json(
        app.db
            .call(move |c| {
                let now = auth::now();
                let sessions = c
                    .prepare("SELECT i.id,i.created,s.expires,i.device,s.token=? FROM sessions s JOIN ovl_session_info i ON i.token=s.token WHERE s.user_id=? AND s.expires>? ORDER BY i.created DESC,i.id LIMIT ?")?
                    .query_map(params![current, u.id, now, LISTED], |r| {
                        Ok(json!({"id": r.get::<_, String>(0)?, "created": r.get::<_, i64>(1)?, "expires": r.get::<_, i64>(2)?, "device": r.get::<_, String>(3)?, "current": r.get::<_, bool>(4)?}))
                    })?
                    .collect::<rusqlite::Result<Vec<_>>>()?;
                let earlier: i64 = c.query_row(
                    "SELECT count(*) FROM sessions s WHERE s.user_id=? AND s.expires>? AND NOT EXISTS(SELECT 1 FROM ovl_session_info i WHERE i.token=s.token)",
                    params![u.id, now],
                    |r| r.get(0),
                )?;
                let recorded: i64 = c.query_row(
                    "SELECT count(*) FROM sessions s JOIN ovl_session_info i ON i.token=s.token WHERE s.user_id=? AND s.expires>?",
                    params![u.id, now],
                    |r| r.get(0),
                )?;
                Ok(json!({"sessions": sessions, "earlier": earlier, "unlisted": (recorded - LISTED).max(0)}))
            })
            .await?,
    ))
}

/// Signs out one of the caller's own sessions by its public ID.
pub async fn sign_out(
    State(app): State<Arc<App>>,
    Extension(u): Extension<User>,
    Path(id): Path<String>,
) -> Result<Json<Value>> {
    let removed = app
        .db
        .call(move |c| {
            Ok(c.execute(
                "DELETE FROM sessions WHERE user_id=? AND token=(SELECT token FROM ovl_session_info WHERE id=?)",
                params![u.id, id],
            )?)
        })
        .await?;
    if removed == 0 {
        return Err(Error::new(404, "session not found"));
    }
    Ok(Json(json!({"ok": true})))
}

/// Signs out every session of the caller's except the one making the
/// request, including any from before sign-in details were kept.
pub async fn sign_out_others(
    State(app): State<Arc<App>>,
    Extension(u): Extension<User>,
    headers: HeaderMap,
) -> Result<Json<Value>> {
    let current = auth::digest(&auth::session_token(&headers));
    let removed = app
        .db
        .call(move |c| {
            Ok(c.execute(
                "DELETE FROM sessions WHERE user_id=? AND token<>?",
                params![u.id, current],
            )?)
        })
        .await?;
    Ok(Json(json!({"signed_out": removed})))
}

/// Signs an account out everywhere, as an administrator. Signing yourself
/// out this way ends the request's own session too.
pub async fn sign_out_account(
    State(app): State<Arc<App>>,
    Extension(u): Extension<User>,
    Path(id): Path<i64>,
) -> Result<Json<Value>> {
    auth::admin(u)?;
    let removed = app
        .db
        .call(move |c| {
            if !c.query_row("SELECT EXISTS(SELECT 1 FROM users WHERE id=?)", [id], |r| {
                r.get::<_, bool>(0)
            })? {
                return Err(Error::new(404, "account not found"));
            }
            Ok(c.execute("DELETE FROM sessions WHERE user_id=?", [id])?)
        })
        .await?;
    tracing::info!(
        account = id,
        by = u.id,
        removed,
        "administrator signed an account out everywhere"
    );
    Ok(Json(json!({"signed_out": removed})))
}
