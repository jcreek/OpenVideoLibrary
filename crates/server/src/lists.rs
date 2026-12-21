//! Personal collections, ordered playlists and persistent queues, which their
//! owner may share read-only with every account, and smart collections that
//! store filters instead of entries. Every read filters entries against the
//! reader's current grants and parental limits; writes validate every media
//! path.
use crate::{
    App,
    auth::{self, User, parse},
    error::{Error, Result},
    media,
};
use axum::{
    Extension, Json,
    body::Bytes,
    extract::{Path, State},
    http::StatusCode,
};
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::sync::Arc;
#[derive(Deserialize)]
#[serde(rename_all = "PascalCase", deny_unknown_fields)]
struct Write {
    kind: String,
    name: String,
    #[serde(rename = "ItemIDs")]
    item_ids: Vec<i64>,
    #[serde(default)]
    revision: i64,
    #[serde(default)]
    cursor: usize,
    /// Readable by every account under its own access, or with
    /// `SharedWith`, by the accounts named there only.
    #[serde(default)]
    shared: bool,
    /// Account names a shared list is limited to; empty for every account.
    /// Left out, an update keeps who the list is shared with.
    #[serde(default, rename = "SharedWith")]
    shared_with: Option<Vec<String>>,
    /// Group names a shared list is limited to, as well as `SharedWith`'s
    /// accounts. Either given replaces both; both left out keep who the
    /// list is shared with. Anyone but an administrator names only groups
    /// they belong to.
    #[serde(default, rename = "SharedWithGroups")]
    shared_with_groups: Option<Vec<String>>,
    /// Filters for a smart collection, which has no stored entries.
    #[serde(default)]
    rule: Option<Rule>,
}

/// A smart collection's filters, the same as the library list's.
#[derive(Deserialize, Serialize, Clone, Default)]
#[serde(rename_all = "PascalCase", deny_unknown_fields)]
struct Rule {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    query: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    library: Option<i64>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    series: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    season: Option<i64>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    favorites: bool,
    #[serde(
        default,
        rename = "Continue",
        skip_serializing_if = "std::ops::Not::not"
    )]
    continuing: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    watched: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    stars: Option<i64>,
    /// "added" for the newest first; empty for title order.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    sort: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    genre: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    studio: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    person: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    year_from: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    year_to: Option<i64>,
}

/// Most titles a smart collection shows.
const SMART_LIMIT: i64 = 200;

impl Rule {
    fn valid(&self) -> bool {
        self.season
            .is_none_or(|season| (0..=10_000).contains(&season))
            && self.query.chars().count() <= 200
            && self.series.chars().count() <= 200
            && !self.query.chars().any(char::is_control)
            && !self.series.chars().any(char::is_control)
            && self.stars.is_none_or(|stars| (1..=5).contains(&stars))
            && ["", "title", "added"].contains(&self.sort.as_str())
            && self.genre.trim().chars().count() <= crate::scan::GENRE_CHARS
            && !self.genre.chars().any(char::is_control)
            && self.studio.trim().chars().count() <= crate::scan::GENRE_CHARS
            && !self.studio.chars().any(char::is_control)
            && self.person.trim().chars().count() <= crate::scan::PERSON_CHARS
            && !self.person.chars().any(char::is_control)
            && [self.year_from, self.year_to]
                .iter()
                .flatten()
                .all(|y| (1800..=2200).contains(y))
            && self.year_from.unwrap_or(1800) <= self.year_to.unwrap_or(2200)
    }
    fn params(&self) -> std::collections::HashMap<String, String> {
        let mut q = std::collections::HashMap::new();
        q.insert("q".into(), self.query.clone());
        q.insert("series".into(), self.series.clone());
        if let Some(season) = self.season {
            q.insert("season".into(), season.to_string());
        }
        if let Some(library) = self.library {
            q.insert("library".into(), library.to_string());
        }
        q.insert("favorites".into(), self.favorites.to_string());
        q.insert("continue".into(), self.continuing.to_string());
        if let Some(watched) = self.watched {
            q.insert("watched".into(), watched.to_string());
        }
        if let Some(stars) = self.stars {
            q.insert("stars".into(), stars.to_string());
        }
        q.insert("sort".into(), self.sort.clone());
        q.insert("genre".into(), self.genre.clone());
        q.insert("studio".into(), self.studio.clone());
        q.insert("person".into(), self.person.clone());
        if let Some(year) = self.year_from {
            q.insert("year_from".into(), year.to_string());
        }
        if let Some(year) = self.year_to {
            q.insert("year_to".into(), year.to_string());
        }
        q.insert("limit".into(), SMART_LIMIT.to_string());
        q
    }
}

async fn validate(app: &Arc<App>, u: User, b: &Write) -> Result<Vec<i64>> {
    if !["collection", "playlist", "queue"].contains(&b.kind.as_str())
        || b.name.trim().is_empty()
        || b.name.chars().count() > 200
        || b.item_ids.len() > 1000
        || b.cursor > b.item_ids.len()
    {
        return Err(Error::new(400, "invalid list"));
    }
    if let Some(rule) = &b.rule
        && (b.kind != "collection" || !b.item_ids.is_empty() || b.cursor != 0 || !rule.valid())
    {
        return Err(Error::new(
            400,
            "a smart collection has valid filters and no titles",
        ));
    }
    if b.shared && b.kind == "queue" {
        return Err(Error::new(400, "a playback queue cannot be shared"));
    }
    if let Some(names) = &b.shared_with
        && ((!b.shared && !names.is_empty())
            || names.len() > MAX_READERS
            || names
                .iter()
                .any(|n| n.is_empty() || n.chars().count() > 200)
            || names.iter().collect::<std::collections::HashSet<_>>().len() != names.len())
    {
        return Err(Error::new(400, "invalid list sharing"));
    }
    if let Some(groups) = &b.shared_with_groups
        && ((!b.shared && !groups.is_empty())
            || groups.len() > MAX_GROUPS
            || groups
                .iter()
                .any(|g| g.is_empty() || g.chars().count() > 64)
            || groups
                .iter()
                .collect::<std::collections::HashSet<_>>()
                .len()
                != groups.len())
    {
        return Err(Error::new(400, "invalid list sharing"));
    }
    if b.kind == "collection"
        && b.item_ids
            .iter()
            .collect::<std::collections::HashSet<_>>()
            .len()
            != b.item_ids.len()
    {
        return Err(Error::new(400, "duplicate collection item"));
    }
    let mut libraries = Vec::with_capacity(b.item_ids.len() + 1);
    // A smart collection's library must be one its owner may read now.
    if let Some(library) = b.rule.as_ref().and_then(|r| r.library) {
        libraries.push(library);
    }
    for id in &b.item_ids {
        libraries.push(media::item(app, u, *id).await?.1);
    }
    Ok(libraries)
}
pub async fn all(
    State(app): State<Arc<App>>,
    Extension(u): Extension<User>,
) -> Result<Json<Value>> {
    // Your own lists first, then up to 100 lists others have shared.
    Ok(Json(app.db.call(move|c|{let mut s=c.prepare(&format!("SELECT {SUMMARY} FROM ovl_lists l WHERE l.owner_id=?1 ORDER BY l.updated DESC,l.id DESC LIMIT 100"))?;
        let mut out=s.query_map([u.id],summary)?.collect::<std::result::Result<Vec<_>,_>>()?;
        let mut s=c.prepare(&format!("SELECT {SUMMARY} FROM ovl_lists l WHERE l.id IN (SELECT list_id FROM ovl_list_shares UNION SELECT list_id FROM ovl_list_readers WHERE user_id=?1 UNION SELECT lg.list_id FROM ovl_group_members m JOIN ovl_list_groups lg ON lg.group_id=m.group_id WHERE m.user_id=?1 AND EXISTS(SELECT 1 FROM ovl_list_limited k WHERE k.list_id=lg.list_id) AND NOT EXISTS(SELECT 1 FROM ovl_list_shares k2 WHERE k2.list_id=lg.list_id)) AND l.owner_id<>?1 AND l.kind<>'queue' ORDER BY l.updated DESC,l.id DESC LIMIT 100"))?;
        out.extend(s.query_map([u.id],summary)?.collect::<std::result::Result<Vec<_>,_>>()?);Ok(Value::Array(out))}).await?))
}
/// The most groups a list can be shared with.
const MAX_GROUPS: usize = 20;
/// The most accounts a list can be shared with by name.
const MAX_READERS: usize = 50;

/// Summary columns; `?1` is the reader. The accounts a list is limited to
/// are shown to its owner only.
/// A share on a queue or filters on a non-collection, which an older build
/// could leave behind by changing a list's kind, count as absent.
const SUMMARY: &str = "l.id,l.kind,l.name,l.revision,l.cursor,l.owner_id=?1,l.kind<>'queue' AND (EXISTS(SELECT 1 FROM ovl_list_shares h WHERE h.list_id=l.id) OR EXISTS(SELECT 1 FROM ovl_list_readers r WHERE r.list_id=l.id) OR EXISTS(SELECT 1 FROM ovl_list_groups lg WHERE lg.list_id=l.id AND EXISTS(SELECT 1 FROM ovl_list_limited k WHERE k.list_id=lg.list_id) AND NOT EXISTS(SELECT 1 FROM ovl_list_shares k2 WHERE k2.list_id=lg.list_id))),l.kind='collection' AND EXISTS(SELECT 1 FROM ovl_smart_lists m WHERE m.list_id=l.id),(SELECT name FROM users o WHERE o.id=l.owner_id),CASE WHEN l.owner_id=?1 AND NOT EXISTS(SELECT 1 FROM ovl_list_shares h WHERE h.list_id=l.id) THEN (SELECT json_group_array(name) FROM (SELECT u.name FROM ovl_list_readers r JOIN users u ON u.id=r.user_id WHERE r.list_id=l.id ORDER BY u.name)) ELSE '[]' END,CASE WHEN l.owner_id=?1 AND NOT EXISTS(SELECT 1 FROM ovl_list_shares h WHERE h.list_id=l.id) THEN (SELECT json_group_array(name) FROM (SELECT g.name FROM ovl_list_groups lg JOIN ovl_groups g ON g.id=lg.group_id WHERE lg.list_id=l.id AND EXISTS(SELECT 1 FROM ovl_list_limited k WHERE k.list_id=lg.list_id) AND NOT EXISTS(SELECT 1 FROM ovl_list_shares k2 WHERE k2.list_id=lg.list_id) ORDER BY g.name)) ELSE '[]' END";
/// Lists `?1` may read without owning them: shared with every account, or
/// with `?1` by name.
const SHARED: &str = "l.kind<>'queue' AND (EXISTS(SELECT 1 FROM ovl_list_shares h WHERE h.list_id=l.id) OR EXISTS(SELECT 1 FROM ovl_list_readers r WHERE r.list_id=l.id AND r.user_id=?1) OR EXISTS(SELECT 1 FROM ovl_list_groups lg JOIN ovl_group_members m ON m.group_id=lg.group_id WHERE lg.list_id=l.id AND m.user_id=?1 AND EXISTS(SELECT 1 FROM ovl_list_limited k WHERE k.list_id=lg.list_id) AND NOT EXISTS(SELECT 1 FROM ovl_list_shares k2 WHERE k2.list_id=lg.list_id)))";

fn summary(r: &rusqlite::Row) -> rusqlite::Result<Value> {
    Ok(
        json!({"id":r.get::<_,i64>(0)?,"kind":r.get::<_,String>(1)?,"name":r.get::<_,String>(2)?,"revision":r.get::<_,i64>(3)?,"cursor":r.get::<_,i64>(4)?,"mine":r.get::<_,bool>(5)?,"shared":r.get::<_,bool>(6)?,"smart":r.get::<_,bool>(7)?,"owner":r.get::<_,Option<String>>(8)?.unwrap_or_default(),"shared_with":serde_json::from_str::<Value>(&r.get::<_,String>(9)?).unwrap_or_else(|_|json!([])),"shared_with_groups":serde_json::from_str::<Value>(&r.get::<_,String>(10)?).unwrap_or_else(|_|json!([]))}),
    )
}

pub async fn one(
    State(app): State<Arc<App>>,
    Extension(u): Extension<User>,
    Path(id): Path<i64>,
) -> Result<Json<Value>> {
    let (mut out,entries)=app.db.call(move|c|{
        // Readable by its owner, or by anyone once shared.
        let (mut out,rule)=c.query_row(&format!("SELECT {SUMMARY},(SELECT count(*) FROM ovl_list_entries WHERE list_id=l.id),(SELECT rule FROM ovl_smart_lists m WHERE m.list_id=l.id AND l.kind='collection') FROM ovl_lists l WHERE l.id=?2 AND (l.owner_id=?1 OR {SHARED})"),params![u.id,id],|r|{let mut out=summary(r)?;out["entry_count"]=r.get::<_,i64>(11)?.into();Ok((out,r.get::<_,Option<String>>(12)?))}).optional()?.ok_or_else(||Error::new(404,"list not found"))?;
        if let Some(rule)=rule{
            // Run the filters for this reader, as the library list does.
            let rule:Rule=serde_json::from_str(&rule).map_err(|_|Error::new(500,"smart collection unreadable"))?;
            // Only the owner sees the filters: they can name a library or a
            // search the reader has no business knowing.
            out["rule"]=if out["mine"]==true{serde_json::to_value(&rule).map_err(|_|Error::new(500,"smart collection unreadable"))?}else{Value::Null};
            let rows=crate::api::query_items(c,u,&rule.params())?;
            let entries=rows.into_iter().enumerate().map(|(position,item)|json!({"position":position,"item":item})).collect::<Vec<_>>();
            return Ok((out,entries));
        }
        out["rule"]=Value::Null;
        let mut s=c.prepare(&format!("SELECT i.id,f.library_id,i.title,i.series,i.season,i.episode,i.overview,coalesce(p.position,0),coalesce(p.watched,0),e.position,{} FROM ovl_list_entries e JOIN items i ON i.id=e.item_id JOIN media_files f ON f.id=(SELECT min(f2.id) FROM media_files f2 WHERE f2.item_id=i.id AND (? OR EXISTS(SELECT 1 FROM access a WHERE a.library_id=f2.library_id AND a.user_id=?))) LEFT JOIN progress p ON p.item_id=i.id AND p.user_id=? WHERE e.list_id=? ORDER BY e.position LIMIT 1000",crate::api::RATING_COLUMN))?;
        let entries=s.query_map(params![u.admin,u.id,u.id,id],|r|Ok(json!({"position":r.get::<_,i64>(9)?,"item":crate::api::item_row(r)?})))?.collect::<std::result::Result<Vec<_>,_>>()?;drop(s);Ok((out,entries))
    }).await?;
    // Re-resolve symlinks, and omit unavailable mounts without changing saved order.
    let mut visible = Vec::new();
    for e in entries {
        match media::item(&app, u, e["item"]["id"].as_i64().expect("integer item ID")).await {
            Ok(_) => visible.push(e),
            Err(error) if error.0 == StatusCode::NOT_FOUND => {}
            Err(error) => return Err(error),
        }
    }
    // Other readers, and smart collections, count only what is shown, so a
    // shared list never reveals how many titles a reader cannot see.
    if out["mine"] != true || out["smart"] == true {
        out["entry_count"] = visible.len().into();
    }
    out["entries"] = Value::Array(visible);
    Ok(Json(out))
}
pub async fn create(
    State(app): State<Arc<App>>,
    Extension(u): Extension<User>,
    body: Bytes,
) -> Result<(StatusCode, Json<Value>)> {
    let b: Write = parse(&body)?;
    let libraries = validate(&app, u, &b).await?;
    let id = app
        .db
        .call(move |c| {
            let tx = c.transaction()?;
            check_grants(&tx, u, &libraries)?;
            if tx.query_row(
                "SELECT count(*) FROM ovl_lists WHERE owner_id=?",
                [u.id],
                |r| r.get::<_, i64>(0),
            )? >= 100
            {
                return Err(Error::new(409, "list limit reached"));
            }
            tx.execute(
                "INSERT INTO ovl_lists(owner_id,kind,name,cursor,updated) VALUES(?,?,?,?,?)",
                params![u.id, b.kind, b.name, b.cursor as i64, auth::now()],
            )?;
            let id = tx.last_insert_rowid();
            for (pos, item) in b.item_ids.iter().enumerate() {
                tx.execute(
                    "INSERT INTO ovl_list_entries VALUES(?,?,?)",
                    params![id, pos as i64, item],
                )?;
            }
            set_options(&tx, id, u, &b)?;
            tx.commit()?;
            Ok(id)
        })
        .await?;
    Ok((StatusCode::CREATED, Json(json!({"id":id,"revision":1}))))
}
pub async fn update(
    State(app): State<Arc<App>>,
    Extension(u): Extension<User>,
    Path(id): Path<i64>,
    body: Bytes,
) -> Result<Json<Value>> {
    let b: Write = parse(&body)?;
    let libraries = validate(&app, u, &b).await?;
    let revision=app.db.call(move|c|{let tx=c.transaction()?;
        check_grants(&tx,u,&libraries)?;
        let rev=tx.query_row("SELECT revision FROM ovl_lists WHERE id=? AND owner_id=?",params![id,u.id],|r|r.get::<_,i64>(0)).optional()?.ok_or_else(||Error::new(404,"list not found"))?;
        if b.revision!=rev{return Err(Error::new(409,"list changed; reload before saving"));}
        tx.execute("UPDATE ovl_lists SET kind=?,name=?,cursor=?,revision=revision+1,updated=? WHERE id=?",params![b.kind,b.name,b.cursor as i64,auth::now(),id])?;
        tx.execute("DELETE FROM ovl_list_entries WHERE list_id=?",[id])?;
        for (pos,item) in b.item_ids.iter().enumerate(){tx.execute("INSERT INTO ovl_list_entries VALUES(?,?,?)",params![id,pos as i64,item])?;}set_options(&tx,id,u,&b)?;tx.commit()?;Ok(rev+1)
    }).await?;
    Ok(Json(json!({"id":id,"revision":revision})))
}
pub async fn delete(
    State(app): State<Arc<App>>,
    Extension(u): Extension<User>,
    Path(id): Path<i64>,
) -> Result<Json<Value>> {
    app.db
        .call(move |c| {
            if c.execute(
                "DELETE FROM ovl_lists WHERE id=? AND owner_id=?",
                params![id, u.id],
            )? == 0
            {
                return Err(Error::new(404, "list not found"));
            }
            Ok(())
        })
        .await?;
    Ok(Json(json!({"ok":true})))
}

/// Stores who a list is shared with and its smart filters. `writer` is the
/// account writing it, its owner.
fn set_options(c: &rusqlite::Connection, id: i64, writer: User, b: &Write) -> Result<()> {
    let everyone = |c: &rusqlite::Connection| -> Result<()> {
        c.execute("DELETE FROM ovl_list_readers WHERE list_id=?", [id])?;
        // Also by hand, for a table made before the cascade.
        c.execute("DELETE FROM ovl_list_groups WHERE list_id=?", [id])?;
        c.execute("DELETE FROM ovl_list_limited WHERE list_id=?", [id])?;
        c.execute(
            "INSERT OR IGNORE INTO ovl_list_shares(list_id) VALUES(?)",
            [id],
        )?;
        Ok(())
    };
    match (b.shared, &b.shared_with, &b.shared_with_groups) {
        (false, _, _) => {
            c.execute("DELETE FROM ovl_list_shares WHERE list_id=?", [id])?;
            c.execute("DELETE FROM ovl_list_readers WHERE list_id=?", [id])?;
            // Its group rows go with the limited mark (a cascade), and by
            // hand for a table made before the cascade.
            c.execute("DELETE FROM ovl_list_groups WHERE list_id=?", [id])?;
            c.execute("DELETE FROM ovl_list_limited WHERE list_id=?", [id])?;
        }
        // An update that does not say keeps who the list is shared with: a
        // limited list stays limited, even once its readers are gone, unless
        // it is also shared with everyone (as an older build may leave it).
        (true, None, None) => {
            let limited: bool = c.query_row(
                "SELECT (EXISTS(SELECT 1 FROM ovl_list_limited WHERE list_id=?1)
                         OR EXISTS(SELECT 1 FROM ovl_list_readers WHERE list_id=?1))
                 AND NOT EXISTS(SELECT 1 FROM ovl_list_shares WHERE list_id=?1)",
                [id],
                |r| r.get(0),
            )?;
            if !limited {
                everyone(c)?;
            }
        }
        // Accounts, groups or both named. What is left out is kept, so a
        // client that knows nothing of groups (sending `SharedWith` only)
        // never opens a list limited to groups to every account. With no
        // accounts and no groups left, the list is shared with everyone.
        (true, names, groups) => {
            // Groups first, checked before anything changes. Anyone but an
            // administrator names only groups they are in, or that the list
            // is already shared with; any other answers as an unknown one.
            let groups = match groups {
                None => None,
                Some(groups) => {
                    let mut ids = Vec::with_capacity(groups.len());
                    for group in groups {
                        let found: Option<i64> = c
                            .query_row(
                                "SELECT g.id FROM ovl_groups g WHERE g.name=?1
                                 AND (?2 OR EXISTS(SELECT 1 FROM ovl_group_members m WHERE m.group_id=g.id AND m.user_id=?3)
                                  OR EXISTS(SELECT 1 FROM ovl_list_groups lg JOIN ovl_list_limited l ON l.list_id=lg.list_id
                                            WHERE lg.list_id=?4 AND lg.group_id=g.id
                                            AND NOT EXISTS(SELECT 1 FROM ovl_list_shares h WHERE h.list_id=?4)))",
                                params![group, writer.admin, writer.id, id],
                                |r| r.get(0),
                            )
                            .optional()?;
                        ids.push(found.ok_or_else(|| Error::new(400, "unknown group"))?);
                    }
                    Some(ids)
                }
            };
            let mut readers = None;
            if let Some(names) = names {
                let mut ids = Vec::with_capacity(names.len());
                for name in names {
                    let reader: Option<i64> = c
                        .query_row("SELECT id FROM users WHERE name=?", [name], |r| r.get(0))
                        .optional()?;
                    match reader {
                        None => return Err(Error::new(400, "unknown account")),
                        Some(reader) if reader == writer.id => {
                            return Err(Error::new(400, "a list cannot be shared with its owner"));
                        }
                        Some(reader) => ids.push(reader),
                    }
                }
                readers = Some(ids);
            }
            // Whether any account or group would be left.
            let limited = c.query_row(
                "SELECT NOT EXISTS(SELECT 1 FROM ovl_list_shares WHERE list_id=?1)
                 AND (EXISTS(SELECT 1 FROM ovl_list_limited WHERE list_id=?1)
                      OR EXISTS(SELECT 1 FROM ovl_list_readers WHERE list_id=?1))",
                [id],
                |r| r.get::<_, bool>(0),
            )?;
            let kept_readers = limited
                && readers.is_none()
                && c.query_row(
                    "SELECT EXISTS(SELECT 1 FROM ovl_list_readers WHERE list_id=?)",
                    [id],
                    |r| r.get::<_, bool>(0),
                )?;
            let kept_groups = limited
                && groups.is_none()
                && c.query_row(
                    "SELECT EXISTS(SELECT 1 FROM ovl_list_groups lg WHERE lg.list_id=?1
                     AND EXISTS(SELECT 1 FROM ovl_list_limited k WHERE k.list_id=?1))",
                    [id],
                    |r| r.get::<_, bool>(0),
                )?;
            let any = kept_readers
                || kept_groups
                || readers.as_ref().is_some_and(|r| !r.is_empty())
                || groups.as_ref().is_some_and(|g| !g.is_empty());
            if !any {
                everyone(c)?;
            } else {
                if !limited {
                    // From shared with everyone, or an older build's mix:
                    // only what was named now.
                    c.execute("DELETE FROM ovl_list_readers WHERE list_id=?", [id])?;
                    c.execute("DELETE FROM ovl_list_limited WHERE list_id=?", [id])?;
                }
                // Group rows left without the mark (a database that had the
                // first, uncascaded table, or rows deleted with foreign keys
                // off) never count; drop them before the mark returns.
                if !c.query_row(
                    "SELECT EXISTS(SELECT 1 FROM ovl_list_limited WHERE list_id=?)",
                    [id],
                    |r| r.get::<_, bool>(0),
                )? {
                    c.execute("DELETE FROM ovl_list_groups WHERE list_id=?", [id])?;
                }
                c.execute("DELETE FROM ovl_list_shares WHERE list_id=?", [id])?;
                c.execute(
                    "INSERT OR IGNORE INTO ovl_list_limited(list_id) VALUES(?)",
                    [id],
                )?;
                if let Some(groups) = groups {
                    c.execute("DELETE FROM ovl_list_groups WHERE list_id=?", [id])?;
                    for group in groups {
                        c.execute(
                            "INSERT OR IGNORE INTO ovl_list_groups(list_id,group_id) VALUES(?,?)",
                            params![id, group],
                        )?;
                    }
                }
                if let Some(readers) = readers {
                    c.execute("DELETE FROM ovl_list_readers WHERE list_id=?", [id])?;
                    for reader in readers {
                        c.execute(
                            "INSERT INTO ovl_list_readers(list_id,user_id) VALUES(?,?)",
                            params![id, reader],
                        )?;
                    }
                }
            }
        }
    }
    match &b.rule {
        Some(rule) => {
            let rule = serde_json::to_string(rule).map_err(|_| Error::new(400, "invalid list"))?;
            c.execute(
                "INSERT INTO ovl_smart_lists(list_id,rule) VALUES(?,?) ON CONFLICT(list_id) DO UPDATE SET rule=excluded.rule",
                params![id, rule],
            )?;
        }
        None => {
            c.execute("DELETE FROM ovl_smart_lists WHERE list_id=?", [id])?;
        }
    }
    Ok(())
}

// Recheck grants in the same serialized transaction as a replacement. A grant
// change may have completed while filesystem validation was in progress.
fn check_grants(c: &rusqlite::Connection, u: User, libraries: &[i64]) -> Result<()> {
    for library in libraries {
        if !auth::allowed(c, u, *library)? {
            return Err(Error::new(404, "media unavailable"));
        }
    }
    Ok(())
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase", deny_unknown_fields)]
struct Cursor {
    revision: i64,
    cursor: usize,
}

/// Cursor changes never replace entries, including entries hidden by offline
/// mounts or revoked permissions. Positions refer to the persisted ordering.
pub async fn cursor(
    State(app): State<Arc<App>>,
    Extension(u): Extension<User>,
    Path(id): Path<i64>,
    body: Bytes,
) -> Result<Json<Value>> {
    let b: Cursor = parse(&body)?;
    let revision = app.db.call(move |c| {
        let tx = c.transaction()?;
        let (kind, revision, end): (String, i64, i64) = tx.query_row(
            "SELECT kind,revision,(SELECT coalesce(max(position)+1,0) FROM ovl_list_entries WHERE list_id=ovl_lists.id) FROM ovl_lists WHERE id=? AND owner_id=?",
            params![id,u.id], |r| Ok((r.get(0)?,r.get(1)?,r.get(2)?)),
        ).optional()?.ok_or_else(|| Error::new(404,"list not found"))?;
        if kind != "queue" || b.cursor > end as usize {
            return Err(Error::new(400,"invalid queue cursor"));
        }
        if b.revision != revision {
            return Err(Error::new(409,"list changed; reload before saving"));
        }
        tx.execute("UPDATE ovl_lists SET cursor=?,revision=revision+1,updated=? WHERE id=?",params![b.cursor as i64,auth::now(),id])?;
        tx.commit()?;
        Ok(revision+1)
    }).await?;
    Ok(Json(json!({"id":id,"revision":revision})))
}
