//! Groups of accounts, kept by administrators, that lists can be shared
//! with. Membership is read when a list is read, so leaving a group ends
//! access to its lists at once.
use crate::{
    App,
    auth::{self, User, parse},
    error::{Error, Result},
};
use axum::{
    Extension, Json,
    body::Bytes,
    extract::{Path, State},
    http::StatusCode,
};
use rusqlite::{OptionalExtension, params};
use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::Arc;

/// The most groups a server keeps.
pub const MAX_GROUPS: i64 = 100;
/// The most accounts in one group.
pub const MAX_MEMBERS: usize = 500;

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase", deny_unknown_fields)]
struct Write {
    name: String,
    /// Account names, replacing the group's members.
    members: Vec<String>,
}

/// A group name: trimmed, 1 to 64 characters, with no control characters
/// and none of the invisible ones that make two names look alike.
pub fn valid_name(name: &str) -> bool {
    let n = name.chars().count();
    (1..=64).contains(&n)
        && name.trim() == name
        && !name.chars().any(|c| {
            c.is_control()
                || matches!(c, '\u{00AD}' | '\u{061C}' | '\u{180E}' | '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2060}'..='\u{206F}' | '\u{FEFF}')
        })
}

fn check(b: &Write) -> Result<()> {
    if !valid_name(&b.name) {
        return Err(Error::new(400, "invalid group name"));
    }
    if b.members.len() > MAX_MEMBERS
        || b.members
            .iter()
            .any(|m| m.is_empty() || m.chars().count() > 200)
        || b.members
            .iter()
            .collect::<std::collections::HashSet<_>>()
            .len()
            != b.members.len()
    {
        return Err(Error::new(400, "invalid group members"));
    }
    Ok(())
}

/// Replaces a group's members with the named accounts, all of which must
/// exist.
fn set_members(c: &rusqlite::Connection, id: i64, members: &[String]) -> Result<()> {
    c.execute("DELETE FROM ovl_group_members WHERE group_id=?", [id])?;
    for name in members {
        let user: Option<i64> = c
            .query_row("SELECT id FROM users WHERE name=?", [name], |r| r.get(0))
            .optional()?;
        let user = user.ok_or_else(|| Error::new(400, "unknown account"))?;
        c.execute(
            "INSERT INTO ovl_group_members(group_id,user_id) VALUES(?,?)",
            params![id, user],
        )?;
    }
    Ok(())
}

fn taken(e: rusqlite::Error) -> Error {
    match e {
        rusqlite::Error::SqliteFailure(f, _)
            if f.extended_code == rusqlite::ffi::SQLITE_CONSTRAINT_UNIQUE =>
        {
            Error::new(409, "group name in use")
        }
        e => e.into(),
    }
}

/// `GET /groups`: for an administrator every group with its members; for
/// anyone else the groups they belong to, without members.
pub async fn all(
    State(app): State<Arc<App>>,
    Extension(u): Extension<User>,
) -> Result<Json<Value>> {
    Ok(Json(
        app.db
            .call(move |c| {
                let mut s = c.prepare(
                    "SELECT g.id,g.name,CASE WHEN ?1 THEN (SELECT json_group_array(name) FROM
                       (SELECT u.name FROM ovl_group_members m JOIN users u ON u.id=m.user_id
                        WHERE m.group_id=g.id ORDER BY u.name)) ELSE '[]' END
                     FROM ovl_groups g
                     WHERE ?1 OR EXISTS(SELECT 1 FROM ovl_group_members m WHERE m.group_id=g.id AND m.user_id=?2)
                     ORDER BY g.name,g.id",
                )?;
                let groups = s
                    .query_map(params![u.admin, u.id], |r| {
                        Ok(json!({
                            "id": r.get::<_, i64>(0)?,
                            "name": r.get::<_, String>(1)?,
                            "members": serde_json::from_str::<Value>(&r.get::<_, String>(2)?)
                                .unwrap_or_else(|_| json!([])),
                        }))
                    })?
                    .collect::<rusqlite::Result<Vec<_>>>()?;
                Ok(Value::Array(groups))
            })
            .await?,
    ))
}

/// `POST /groups`: an administrator adds a group.
pub async fn create(
    State(app): State<Arc<App>>,
    Extension(u): Extension<User>,
    body: Bytes,
) -> Result<(StatusCode, Json<Value>)> {
    auth::admin(u)?;
    let b: Write = parse(&body)?;
    check(&b)?;
    let id = app
        .db
        .call(move |c| {
            let tx = c.transaction()?;
            let count: i64 = tx.query_row("SELECT count(*) FROM ovl_groups", [], |r| r.get(0))?;
            if count >= MAX_GROUPS {
                return Err(Error::new(409, "too many groups"));
            }
            tx.execute("INSERT INTO ovl_groups(name) VALUES(?)", [&b.name])
                .map_err(taken)?;
            let id = tx.last_insert_rowid();
            set_members(&tx, id, &b.members)?;
            tx.commit()?;
            Ok(id)
        })
        .await?;
    Ok((StatusCode::CREATED, Json(json!({"id": id}))))
}

/// `PUT /groups/{id}`: an administrator renames a group and replaces its
/// members.
pub async fn update(
    State(app): State<Arc<App>>,
    Extension(u): Extension<User>,
    Path(id): Path<i64>,
    body: Bytes,
) -> Result<Json<Value>> {
    auth::admin(u)?;
    let b: Write = parse(&body)?;
    check(&b)?;
    app.db
        .call(move |c| {
            let tx = c.transaction()?;
            if tx
                .execute(
                    "UPDATE ovl_groups SET name=? WHERE id=?",
                    params![b.name, id],
                )
                .map_err(taken)?
                == 0
            {
                return Err(Error::new(404, "group not found"));
            }
            set_members(&tx, id, &b.members)?;
            tx.commit()?;
            Ok(())
        })
        .await?;
    Ok(Json(json!({"ok": true})))
}

/// `DELETE /groups/{id}`: an administrator removes a group. Lists shared
/// with it stay limited to their other readers, if any.
pub async fn remove(
    State(app): State<Arc<App>>,
    Extension(u): Extension<User>,
    Path(id): Path<i64>,
) -> Result<Json<Value>> {
    auth::admin(u)?;
    let gone = app
        .db
        .call(move |c| Ok(c.execute("DELETE FROM ovl_groups WHERE id=?", [id])?))
        .await?;
    if gone == 0 {
        return Err(Error::new(404, "group not found"));
    }
    Ok(Json(json!({"ok": true})))
}
