use crate::{
    App,
    auth::{self, User, admin, parse},
    error::{Error, Result},
    lists, media, playback, scan,
};
use axum::{
    Extension, Json, Router,
    body::Bytes,
    extract::{DefaultBodyLimit, Path, Query, Request, State},
    http::{HeaderValue, header},
    middleware::{self, Next},
    response::Response,
    routing::{get, post, put},
};
use rusqlite::{OptionalExtension, params, params_from_iter, types::Value as Sql};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{collections::HashMap, sync::Arc};
pub fn routes(app: Arc<App>) -> Router {
    let protected = Router::new()
        .route(
            "/me",
            get(
                |State(app): State<Arc<App>>, Extension(u): Extension<User>| async move {
                    let live = app.db.call(move |c| crate::livetv::allowed(c, u)).await?;
                    let mut me = serde_json::to_value(u)
                        .map_err(|_| Error::new(500, "account unavailable"))?;
                    me["LiveTV"] = live.into();
                    Ok::<_, Error>(Json(me))
                },
            ),
        )
        .route("/logout", post(auth::logout))
        .route("/me/preferences", get(preferences).put(set_preferences))
        .route("/me/sessions", get(crate::sessions::mine))
        .route(
            "/me/sessions/{id}",
            axum::routing::delete(crate::sessions::sign_out),
        )
        .route(
            "/me/sessions/sign-out-others",
            post(crate::sessions::sign_out_others),
        )
        .route(
            "/users/{id}/sessions",
            axum::routing::delete(crate::sessions::sign_out_account),
        )
        .route("/libraries", get(libraries).post(add_library))
        .route("/libraries/{id}/schedule", put(library_schedule))
        .route("/libraries/{id}/scan", post(library_scan))
        .route("/users", get(users).post(add_user))
        .route("/users/{id}/access", put(grants))
        .route("/users/{id}/password", post(password))
        .route("/users/{id}/parental", put(parental))
        .route("/users/{id}/livetv", put(crate::livetv::set_access))
        .route("/admin/activity", get(crate::activity::activity))
        .route(
            "/admin/activity/history.csv",
            get(crate::activity::export_history),
        )
        .route("/admin/schedules/{name}", put(crate::schedule::set))
        .route(
            "/admin/sessions/{id}",
            axum::routing::delete(crate::activity::stop_session),
        )
        .route(
            "/livetv/tuners",
            get(crate::livetv::tuners).post(crate::livetv::add_tuner),
        )
        .route(
            "/livetv/tuners/{id}",
            axum::routing::delete(crate::livetv::delete_tuner),
        )
        .route(
            "/livetv/tuners/{id}/refresh",
            post(crate::livetv::refresh_tuner),
        )
        .route("/livetv/channels", get(crate::livetv::channels))
        .route("/livetv/channels/{id}/logo", get(crate::logos::logo))
        .route("/livetv/guide", get(crate::livetv::guide))
        .route(
            "/livetv/recordings",
            get(crate::dvr::list).post(crate::dvr::create),
        )
        .route(
            "/livetv/recordings/{id}",
            axum::routing::delete(crate::dvr::delete),
        )
        .route("/livetv/recordings/{id}/stop", post(crate::dvr::stop))
        .route("/livetv/channels/{id}/playback", post(playback::start_live))
        .route("/items", get(items))
        .route("/series", get(series))
        .route("/genres", get(genres))
        .route("/studios", get(studios))
        .route("/items/{id}/people", get(people))
        .route("/people", get(person_page))
        .route("/people/image", get(crate::media::person_page_image))
        .route("/music/albums", get(crate::music::albums))
        .route("/music/artists", get(crate::music::artists))
        .route("/music/artists/image", get(crate::music::artist_image))
        .route("/music/tracks", get(crate::music::tracks))
        .route("/scan", get(scan_status).post(scan_start))
        .route("/items/{id}", axum::routing::patch(edit_item))
        .route("/items/{id}/related", get(crate::related::related))
        .route("/items/{id}/progress", put(progress))
        .route("/items/{id}/user-data", get(user_data).put(set_user_data))
        .route("/items/{id}/file", get(media::file))
        .route("/items/{id}/probe", get(media::probe))
        .route("/items/{id}/telemetry", post(telemetry))
        .route("/items/{id}/artwork", get(media::artwork))
        .route(
            "/items/{id}/people/{position}/image",
            get(media::person_image),
        )
        .route("/items/{id}/subtitles", post(media::subtitle))
        .route("/items/{id}/lyrics", get(crate::lyrics::get))
        .route("/items/{id}/match", post(media::metadata_match))
        .route("/items/{id}/playback", post(playback::start))
        .route("/playback/{session}/{file}", get(playback::segment))
        .route("/playback/{session}", axum::routing::delete(playback::stop))
        .route("/capabilities", get(media::capabilities))
        .route(
            "/groups",
            get(crate::groups::all).post(crate::groups::create),
        )
        .route(
            "/groups/{id}",
            put(crate::groups::update).delete(crate::groups::remove),
        )
        .route("/lists", get(lists::all).post(lists::create))
        .route("/lists/{id}/cursor", put(lists::cursor))
        .route(
            "/lists/{id}",
            get(lists::one).put(lists::update).delete(lists::delete),
        )
        .route_layer(middleware::from_fn_with_state(
            app.clone(),
            auth::authenticate,
        ));
    Router::new()
        .nest(
            "/api/v1",
            protected
                .route("/status", get(status))
                .route("/setup", post(auth::setup))
                .route("/login", post(auth::login)),
        )
        .fallback_service(
            tower_http::services::ServeDir::new(app.config.web.clone())
                .append_index_html_on_directories(true),
        )
        .layer(DefaultBodyLimit::max(MAX_BODY))
        .layer(middleware::from_fn(body_deadline))
        .layer(
            tower_http::trace::TraceLayer::new_for_http().on_response(
                tower_http::trace::DefaultOnResponse::new().level(tracing::Level::INFO),
            ),
        )
        .with_state(app)
}
const MAX_BODY: usize = 64 * 1024;
/// Total time a client may take to send a request body, on every route
/// (including unauthenticated setup and login). Bodies are small and buffered,
/// so a stalled or trickling upload cannot hold a handler open.
pub const BODY_DEADLINE: std::time::Duration = std::time::Duration::from_secs(15);
async fn body_deadline(req: Request, next: Next) -> Result<Response> {
    let (parts, body) = req.into_parts();
    let limited = http_body_util::Limited::new(body, MAX_BODY);
    let bytes = match tokio::time::timeout(BODY_DEADLINE, http_body_util::BodyExt::collect(limited))
        .await
    {
        Err(_) => return Err(Error::new(408, "request body timed out")),
        Ok(Err(error)) if error.is::<http_body_util::LengthLimitError>() => {
            return Err(Error::new(413, "request body too large"));
        }
        Ok(Err(_)) => return Err(Error::new(400, "invalid request body")),
        Ok(Ok(collected)) => collected.to_bytes(),
    };
    Ok(next
        .run(Request::from_parts(parts, axum::body::Body::from(bytes)))
        .await)
}
pub async fn security_headers(req: Request, next: Next) -> Response {
    let path = req.uri().path().to_owned();
    let mut res = next.run(req).await;
    let success = res.status().is_success();
    let h = res.headers_mut();
    h.insert(
        "X-Content-Type-Options",
        HeaderValue::from_static("nosniff"),
    );
    h.insert("Referrer-Policy", HeaderValue::from_static("same-origin"));
    h.insert("X-Frame-Options", HeaderValue::from_static("DENY"));
    h.insert("Content-Security-Policy",HeaderValue::from_static("default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data:; media-src 'self' blob:; worker-src 'self' blob:; connect-src 'self'"));
    h.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static(if path.starts_with("/assets/") && success {
            "public, max-age=31536000, immutable"
        } else {
            "no-store"
        }),
    );
    res
}
async fn status(State(app): State<Arc<App>>) -> Result<Json<Value>> {
    Ok(Json(app.db.call(|c|Ok(json!({"setup":c.query_row("SELECT count(*) FROM users",[],|r|r.get::<_,i64>(0))?==0}))).await?))
}
async fn libraries(
    State(app): State<Arc<App>>,
    Extension(u): Extension<User>,
) -> Result<Json<Value>> {
    Ok(Json(app.db.call(move|c|{
        let mut s=c.prepare("SELECT id,name,CASE WHEN EXISTS(SELECT 1 FROM ovl_music_libraries m WHERE m.library_id=l.id) THEN 'music' WHEN EXISTS(SELECT 1 FROM ovl_photo_libraries p WHERE p.library_id=l.id) THEN 'photo' WHEN EXISTS(SELECT 1 FROM ovl_musicvideo_libraries v WHERE v.library_id=l.id) THEN 'musicvideo' ELSE kind END,offline,coalesce((SELECT scheduled FROM ovl_library_settings o WHERE o.library_id=l.id),1) FROM libraries l WHERE ? OR EXISTS(SELECT 1 FROM access a WHERE a.library_id=l.id AND a.user_id=?) ORDER BY id")?;
        let rows=s.query_map(params![u.admin,u.id],|r|Ok(json!({"id":r.get::<_,i64>(0)?,"name":r.get::<_,String>(1)?,"kind":r.get::<_,String>(2)?,"offline":r.get::<_,bool>(3)?,"scheduled":r.get::<_,bool>(4)?})))?;
        Ok(Value::Array(rows.collect::<std::result::Result<Vec<_>,_>>()?))
    }).await?))
}
#[derive(Deserialize)]
#[serde(rename_all = "PascalCase", deny_unknown_fields)]
struct Library {
    name: String,
    path: String,
    kind: String,
}
async fn add_library(
    State(app): State<Arc<App>>,
    Extension(u): Extension<User>,
    body: Bytes,
) -> Result<impl axum::response::IntoResponse> {
    admin(u)?;
    let b: Library = parse(&body)?;
    if b.name.is_empty()
        || !["movie", "tv", "music", "photo", "musicvideo"].contains(&b.kind.as_str())
    {
        return Err(Error::new(400, "invalid library"));
    }
    let path = tokio::fs::canonicalize(b.path)
        .await
        .map_err(|_| Error::new(400, "library directory unavailable"))?;
    if path.starts_with(&app.config.data) || app.config.data.starts_with(&path) {
        return Err(Error::new(
            400,
            "media and application data directories must be separate",
        ));
    }
    if !tokio::fs::metadata(&path).await?.is_dir() {
        return Err(Error::new(400, "library directory unavailable"));
    }
    // Recordings are written into their folder: a library may be that
    // folder, to browse recordings, but must not contain it.
    if let Some(recordings) = crate::dvr::configured_folder(&app).await
        && recordings.starts_with(&path)
        && recordings != path
    {
        return Err(Error::new(
            409,
            "the library would contain the recording folder",
        ));
    }
    let out = app
        .db
        .call(move |c| {
            let tx = c.transaction()?;
            // Nested roots would index one file under two libraries' grants.
            let roots = tx
                .prepare("SELECT path FROM libraries")?
                .query_map([], |r| r.get::<_, String>(0))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            if roots
                .iter()
                .map(std::path::Path::new)
                .any(|root| root.starts_with(&path) || path.starts_with(root))
            {
                return Err(Error::new(409, "library roots must not overlap"));
            }
            let music = b.kind == "music";
            let photo = b.kind == "photo";
            let musicvideo = b.kind == "musicvideo";
            tx.execute(
                "INSERT INTO libraries(name,path,kind) VALUES(?,?,?)",
                params![
                    b.name,
                    path.to_string_lossy(),
                    if music || photo || musicvideo {
                        "movie"
                    } else {
                        &b.kind
                    }
                ],
            )
            .map_err(|_| Error::new(409, "library exists"))?;
            let id = tx.last_insert_rowid();
            if music {
                tx.execute(
                    "INSERT INTO ovl_music_libraries(library_id) VALUES(?)",
                    [id],
                )?;
            }
            if photo {
                tx.execute(
                    "INSERT INTO ovl_photo_libraries(library_id) VALUES(?)",
                    [id],
                )?;
            }
            if musicvideo {
                tx.execute(
                    "INSERT INTO ovl_musicvideo_libraries(library_id) VALUES(?)",
                    [id],
                )?;
            }
            tx.commit()?;
            Ok(json!({"id":id}))
        })
        .await?;
    app.watch_refresh.notify_one();
    Ok((axum::http::StatusCode::CREATED, Json(out)))
}
async fn add_user(
    State(app): State<Arc<App>>,
    Extension(u): Extension<User>,
    body: Bytes,
) -> Result<impl axum::response::IntoResponse> {
    admin(u)?;
    Ok((
        axum::http::StatusCode::CREATED,
        Json(auth::create(app, parse(&body)?, false).await?),
    ))
}
async fn users(State(app): State<Arc<App>>, Extension(u): Extension<User>) -> Result<Json<Value>> {
    admin(u)?;
    Ok(Json(
        app.db
            .call(|c| {
                let mut s = c.prepare("SELECT u.id,u.name,u.admin,pc.max_age,coalesce(pc.block_unrated,0),EXISTS(SELECT 1 FROM ovl_livetv_access lt WHERE lt.user_id=u.id) FROM users u LEFT JOIN ovl_parental pc ON pc.user_id=u.id ORDER BY u.id LIMIT 10000")?;
                let users = s
                    .query_map([], |r| {
                        Ok((
                            r.get::<_, i64>(0)?,
                            r.get::<_, String>(1)?,
                            r.get::<_, bool>(2)?,
                            r.get::<_, Option<i64>>(3)?,
                            r.get::<_, bool>(4)?,
                            r.get::<_, bool>(5)?,
                        ))
                    })?
                    .collect::<std::result::Result<Vec<_>, _>>()?;
                let mut out = vec![];
                for (id, name, admin, max_age, block_unrated, live_tv) in users {
                    let mut s = c.prepare(
                        "SELECT library_id FROM access WHERE user_id=? ORDER BY library_id",
                    )?;
                    let libs = s
                        .query_map([id], |r| r.get::<_, i64>(0))?
                        .collect::<std::result::Result<Vec<_>, _>>()?;
                    out.push(json!({"id":id,"name":name,"admin":admin,"libraries":libs,
                        "parental":{"max_age":max_age,"block_unrated":block_unrated},
                        "live_tv":admin||live_tv}));
                }
                Ok(Value::Array(out))
            })
            .await?,
    ))
}
#[derive(Deserialize)]
#[serde(rename_all = "PascalCase", deny_unknown_fields)]
struct Access {
    libraries: Vec<i64>,
}
async fn grants(
    State(app): State<Arc<App>>,
    Extension(u): Extension<User>,
    Path(id): Path<i64>,
    body: Bytes,
) -> Result<Json<Value>> {
    admin(u)?;
    let b: Access = parse(&body)?;
    if b.libraries.len() > 1000 {
        return Err(Error::new(400, "too many libraries"));
    }
    app.db
        .call(move |c| {
            let tx = c.transaction()?;
            let is_admin: bool = tx
                .query_row("SELECT admin FROM users WHERE id=?", [id], |r| r.get(0))
                .optional()?
                .ok_or_else(|| Error::new(404, "account not found"))?;
            if is_admin {
                return Err(Error::new(400, "administrator already has all libraries"));
            }
            tx.execute("DELETE FROM access WHERE user_id=?", [id])?;
            for l in b.libraries {
                tx.execute("INSERT INTO access VALUES(?,?)", params![id, l])
                    .map_err(|_| Error::new(400, "invalid or duplicate library"))?;
            }
            tx.commit()?;
            Ok(())
        })
        .await?;
    Ok(Json(json!({"ok":true})))
}
#[derive(Deserialize)]
#[serde(rename_all = "PascalCase", deny_unknown_fields)]
struct Parental {
    max_age: Option<i64>,
    block_unrated: bool,
}
/// Sets a viewer's parental limit. Administrators see everything, so a limit
/// on one is refused rather than stored with no effect.
async fn parental(
    State(app): State<Arc<App>>,
    Extension(u): Extension<User>,
    Path(id): Path<i64>,
    body: Bytes,
) -> Result<Json<Value>> {
    admin(u)?;
    let b: Parental = parse(&body)?;
    if b.max_age
        .is_some_and(|age| !(0..=crate::ratings::MAX_AGE).contains(&age))
    {
        return Err(Error::new(400, "invalid parental limit"));
    }
    app.db
        .call(move |c| {
            let tx = c.transaction()?;
            let is_admin: bool = tx
                .query_row("SELECT admin FROM users WHERE id=?", [id], |r| r.get(0))
                .optional()?
                .ok_or_else(|| Error::new(404, "account not found"))?;
            if is_admin {
                return Err(Error::new(400, "administrators are not limited"));
            }
            if b.max_age.is_none() && !b.block_unrated {
                tx.execute("DELETE FROM ovl_parental WHERE user_id=?", [id])?;
            } else {
                tx.execute(
                    "INSERT INTO ovl_parental(user_id,max_age,block_unrated) VALUES(?,?,?)
                     ON CONFLICT(user_id) DO UPDATE SET max_age=excluded.max_age,block_unrated=excluded.block_unrated",
                    params![id, b.max_age, b.block_unrated],
                )?;
            }
            tx.commit()?;
            Ok(())
        })
        .await?;
    Ok(Json(json!({"ok":true})))
}
#[derive(Deserialize)]
#[serde(rename_all = "PascalCase", deny_unknown_fields)]
struct Password {
    password: String,
}
async fn password(
    State(app): State<Arc<App>>,
    Extension(u): Extension<User>,
    Path(id): Path<i64>,
    body: Bytes,
) -> Result<Json<Value>> {
    admin(u)?;
    let b: Password = parse(&body)?;
    if !(12..=72).contains(&b.password.len()) {
        return Err(Error::new(400, "password must be 12–72 bytes"));
    }
    let permit = app
        .hashing
        .clone()
        .try_acquire_owned()
        .map_err(|_| Error::new(429, "password hashing busy"))?;
    let hash = app
        .tasks
        .spawn_blocking(move || {
            let _permit = permit;
            bcrypt::hash(b.password, bcrypt::DEFAULT_COST)
        })
        .await
        .map_err(|_| Error::new(500, "password hashing failed"))?
        .map_err(|_| Error::new(500, "password hashing failed"))?;
    app.db
        .call(move |c| {
            let tx = c.transaction()?;
            if tx.execute(
                "UPDATE users SET password=? WHERE id=?",
                params![hash.as_bytes(), id],
            )? == 0
            {
                return Err(Error::new(404, "account not found"));
            }
            tx.execute("DELETE FROM sessions WHERE user_id=?", [id])?;
            tx.commit()?;
            Ok(())
        })
        .await?;
    Ok(Json(json!({"ok":true})))
}
/// SQL for an item row's optional rating column, read by [`item_row`].
pub const RATING_COLUMN: &str =
    "(SELECT r.label FROM ovl_item_ratings r WHERE r.item_id=i.id) AS official_rating,
    (SELECT r.source FROM ovl_item_ratings r WHERE r.item_id=i.id) AS official_rating_source,
    (SELECT d.year FROM ovl_item_details d WHERE d.item_id=i.id) AS year";
pub fn item_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Value> {
    let mut row = json!({"id":r.get::<_,i64>(0)?,"library_id":r.get::<_,i64>(1)?,"title":r.get::<_,String>(2)?,"series":r.get::<_,String>(3)?,"season":r.get::<_,i64>(4)?,"episode":r.get::<_,i64>(5)?,"overview":r.get::<_,String>(6)?,"position":r.get::<_,f64>(7)?,"watched":r.get::<_,bool>(8)?});
    for column in ["official_rating", "official_rating_source"] {
        if let Ok(index) = r.as_ref().column_index(column) {
            row[column] = json!(r.get::<_, Option<String>>(index)?);
        }
    }
    if let Ok(index) = r.as_ref().column_index("year") {
        row["year"] = json!(r.get::<_, Option<i64>>(index)?);
    }
    Ok(row)
}
async fn items(
    State(app): State<Arc<App>>,
    Extension(u): Extension<User>,
    Query(q): Query<HashMap<String, String>>,
) -> Result<Json<Value>> {
    Ok(Json(
        app.db
            .call(move |c| {
                let tx = c.transaction()?;
                // Pin the main read snapshot before checking external data_version
                // or using cached IDs. External commits cannot mix old matches
                // with newer item metadata within one response.
                tx.query_row("SELECT 1 FROM main.items LIMIT 1", [], |r| {
                    r.get::<_, i64>(0)
                })
                .optional()?;
                let rows = run_item_query(&tx, u, &q)?;
                if !tx.is_autocommit() {
                    tx.commit()?;
                }
                Ok(Value::Array(rows))
            })
            .await?,
    ))
}

fn run_item_query(
    c: &rusqlite::Connection,
    u: User,
    q: &HashMap<String, String>,
) -> Result<Vec<Value>> {
    let (sql, args) = item_query(c, u, q)?;
    let mut s = c.prepare(&sql)?;
    let rows = s
        .query_map(params_from_iter(args), item_row)?
        .collect::<std::result::Result<Vec<_>, _>>()?;
    Ok(rows)
}

/// The library list's query in its own read transaction, for smart
/// collections.
pub(crate) fn query_items(
    c: &mut rusqlite::Connection,
    u: User,
    q: &HashMap<String, String>,
) -> Result<Vec<Value>> {
    let tx = c.transaction()?;
    tx.query_row("SELECT 1 FROM main.items LIMIT 1", [], |r| {
        r.get::<_, i64>(0)
    })
    .optional()?;
    let rows = run_item_query(&tx, u, q)?;
    if !tx.is_autocommit() {
        tx.commit()?;
    }
    Ok(rows)
}
/// Below this many of the reader's own watched or starred titles, a filter on
/// them starts from those rows rather than reading every title.
const SELECTIVE: i64 = 2000;
/// Shared production query builder, also used by the reproducible SQL profiler.
pub fn item_query(
    c: &rusqlite::Connection,
    u: User,
    q: &HashMap<String, String>,
) -> Result<(String, Vec<Sql>)> {
    let limit = q
        .get("limit")
        .and_then(|v| v.parse::<i64>().ok())
        .filter(|v| *v > 0 && *v <= 200)
        .unwrap_or(100);
    let offset = q
        .get("offset")
        .and_then(|v| v.parse::<i64>().ok())
        .unwrap_or(0)
        .max(0);
    let continuing = q.get("continue").is_some_and(|v| v == "true");
    let favorites = q.get("favorites").is_some_and(|v| v == "true");
    // Discovery filters: watched state, the reader's own star rating at
    // least so many, and the newest additions first.
    let watched = match q.get("watched").map(String::as_str) {
        None | Some("") => None,
        Some("true") => Some(true),
        Some("false") => Some(false),
        Some(_) => return Err(Error::new(400, "watched must be true or false")),
    };
    let stars = match q.get("stars").map(String::as_str) {
        None | Some("") => None,
        Some(v) => Some(
            v.parse::<i64>()
                .ok()
                .filter(|v| (1..=5).contains(v))
                .ok_or_else(|| Error::new(400, "stars must be 1 to 5"))?,
        ),
    };
    let added = match q.get("sort").map(String::as_str) {
        None | Some("") | Some("title") => false,
        Some("added") => true,
        Some(_) => return Err(Error::new(400, "sort must be title or added")),
    };
    // A genre (matched without regard to case) and a range of years, from
    // the titles' NFOs or file names.
    let genre = match q.get("genre").map(|g| g.trim()) {
        None | Some("") => None,
        Some(g)
            if g.chars().count() <= crate::scan::GENRE_CHARS
                && !g.chars().any(char::is_control) =>
        {
            Some(g.to_owned())
        }
        Some(_) => return Err(Error::new(400, "genre must be at most 64 characters")),
    };
    let studio = match q.get("studio").map(|g| g.trim()) {
        None | Some("") => None,
        Some(g)
            if g.chars().count() <= crate::scan::GENRE_CHARS
                && !g.chars().any(char::is_control) =>
        {
            Some(g.to_owned())
        }
        Some(_) => return Err(Error::new(400, "studio must be at most 64 characters")),
    };
    let person = match q.get("person").map(|g| g.trim()) {
        None | Some("") => None,
        Some(g)
            if g.chars().count() <= crate::scan::PERSON_CHARS
                && !g.chars().any(char::is_control) =>
        {
            Some(g.to_owned())
        }
        Some(_) => return Err(Error::new(400, "person must be at most 128 characters")),
    };
    let year = |key: &str| -> Result<Option<i64>> {
        match q.get(key).map(String::as_str) {
            None | Some("") => Ok(None),
            Some(v) => v
                .parse::<i64>()
                .ok()
                .filter(|y| (1800..=2200).contains(y))
                .map(Some)
                .ok_or_else(|| Error::new(400, "years must be 1800 to 2200")),
        }
    };
    let years = match (year("year_from")?, year("year_to")?) {
        (None, None) => None,
        (from, to) => {
            let (from, to) = (from.unwrap_or(1800), to.unwrap_or(2200));
            if from > to {
                return Err(Error::new(400, "year_from must not be after year_to"));
            }
            Some((from, to))
        }
    };
    // Watched state and stars are checked on each row, keeping the library,
    // title and search plans below, unless the reader has few such titles:
    // then reading every title to find them costs more than sorting them,
    // so the query starts from the reader's own rows instead. A census that
    // stops at the bound tells the two apart, as for search.
    let few = |sql: &str, args: Vec<Sql>| -> Result<bool> {
        Ok(c.query_row(
            &format!("SELECT count(*)<{SELECTIVE} FROM ({sql} LIMIT {SELECTIVE})"),
            params_from_iter(args),
            |r| r.get::<_, bool>(0),
        )?)
    };
    // Not with a search: checking each of up to 2000 rows against it costs
    // about a millisecond a row, far more than the search's own plans.
    // Each filter with few matches is read from its own rows; the others
    // stay checks on each row.
    let searching = q.get("q").is_some_and(|v| !v.is_empty());
    let watched_few = !searching
        && watched == Some(true)
        && few(
            "SELECT 1 FROM progress WHERE user_id=? AND watched=1",
            vec![u.id.into()],
        )?;
    let stars_few = !searching
        && match stars {
            Some(stars) => few(
                "SELECT 1 FROM ovl_user_items WHERE user_id=? AND stars>=?",
                vec![u.id.into(), stars.into()],
            )?,
            None => false,
        };
    let genre_few = !searching
        && match &genre {
            Some(genre) => few(
                "SELECT 1 FROM ovl_item_genres WHERE genre=?",
                vec![genre.clone().into()],
            )?,
            None => false,
        };
    let studio_few = !searching
        && match &studio {
            Some(studio) => few(
                "SELECT 1 FROM ovl_item_studios WHERE studio=?",
                vec![studio.clone().into()],
            )?,
            None => false,
        };
    let person_few = !searching
        && match &person {
            Some(person) => few(
                "SELECT 1 FROM ovl_item_people WHERE name=? UNION ALL SELECT 1 FROM ovl_item_artists WHERE name=?",
                vec![person.clone().into(), person.clone().into()],
            )?,
            None => false,
        };
    let years_few = !searching
        && match years {
            Some((from, to)) => few(
                "SELECT 1 FROM ovl_item_details WHERE year BETWEEN ? AND ?",
                vec![from.into(), to.into()],
            )?,
            None => false,
        };
    let selective = watched_few || stars_few || genre_few || studio_few || person_few || years_few;
    // Newest first has its own order.
    if !continuing
        && !favorites
        && !added
        && !selective
        && ["q", "series", "season"]
            .iter()
            .all(|key| q.get(*key).is_none_or(String::is_empty))
        && let Some(library) = q.get("library").and_then(|id| id.parse::<i64>().ok())
    {
        // Page the covering library/title index before fetching progress or
        // metadata; watched state and stars are checked on each row as it is
        // read, so the title order still comes from the index.
        let mut discovery = String::new();
        let mut discovery_args: Vec<Sql> = vec![];
        if let Some(watched) = watched {
            discovery.push_str(" AND coalesce((SELECT pw.watched FROM progress pw WHERE pw.user_id=? AND pw.item_id=b.item_id),0)=?");
            discovery_args.extend([u.id.into(), (watched as i64).into()]);
        }
        if let Some(stars) = stars {
            discovery.push_str(" AND EXISTS(SELECT 1 FROM ovl_user_items ui WHERE ui.user_id=? AND ui.item_id=b.item_id AND ui.stars>=?)");
            discovery_args.extend([u.id.into(), stars.into()]);
        }
        if let Some(genre) = &genre {
            discovery.push_str(" AND EXISTS(SELECT 1 FROM ovl_item_genres g WHERE g.item_id=b.item_id AND g.genre=?)");
            discovery_args.push(genre.clone().into());
        }
        if let Some(studio) = &studio {
            discovery.push_str(" AND EXISTS(SELECT 1 FROM ovl_item_studios s WHERE s.item_id=b.item_id AND s.studio=?)");
            discovery_args.push(studio.clone().into());
        }
        if let Some(person) = &person {
            discovery.push_str(" AND (EXISTS(SELECT 1 FROM ovl_item_people pp WHERE pp.name=? AND pp.item_id=b.item_id) OR EXISTS(SELECT 1 FROM ovl_item_artists pa WHERE pa.name=? AND pa.item_id=b.item_id))");
            discovery_args.push(person.clone().into());
            discovery_args.push(person.clone().into());
        }
        if let Some((from, to)) = years {
            discovery.push_str(" AND EXISTS(SELECT 1 FROM ovl_item_details d WHERE d.item_id=b.item_id AND d.year BETWEEN ? AND ?)");
            discovery_args.extend([from.into(), to.into()]);
        }
        let sql = format!("WITH page AS MATERIALIZED (
            SELECT b.item_id AS id,b.library_id,b.title,b.file_id
            FROM ovl_browse_order b
            WHERE b.library_id=? AND (? OR EXISTS(SELECT 1 FROM access a WHERE a.library_id=? AND a.user_id=?))
            AND {}{}
            ORDER BY b.title,b.item_id,b.file_id LIMIT ? OFFSET ?
        )
        SELECT i.id,page.library_id,i.title,i.series,i.season,i.episode,i.overview,
            coalesce(p.position,0),coalesce(p.watched,0),{}
        FROM page CROSS JOIN items i ON i.id=page.id
        LEFT JOIN progress p ON p.item_id=i.id AND p.user_id=?
        ORDER BY page.title,page.id,page.file_id", crate::ratings::clause("b.item_id"), discovery, RATING_COLUMN);
        let [rating_limit, unknown, unrated, _] = u.rating_args();
        let mut args: Vec<Sql> = vec![
            library.into(),
            (u.admin as i64).into(),
            library.into(),
            u.id.into(),
            rating_limit.into(),
            unknown.into(),
            unrated.into(),
            rating_limit.into(),
        ];
        args.extend(discovery_args);
        args.extend([limit.into(), offset.into(), u.id.into()]);
        return Ok((sql, args));
    }
    let mut sql = format!(
        "SELECT i.id,f.library_id,i.title,i.series,i.season,i.episode,i.overview,coalesce(p.position,0),coalesce(p.watched,0),{RATING_COLUMN} FROM items i JOIN media_files f ON f.item_id=i.id LEFT JOIN progress p ON p.item_id=i.id AND p.user_id=? WHERE (? OR EXISTS(SELECT 1 FROM access a WHERE a.library_id=f.library_id AND a.user_id=?))",
    );
    let mut args: Vec<Sql> = vec![u.id.into(), (u.admin as i64).into(), u.id.into()];
    if let Some(q) = q.get("q").filter(|s| !s.is_empty()) {
        sql.push_str(" AND i.id IN(SELECT rowid FROM search WHERE search MATCH ?)");
        args.push(format!("\"{}\"*", q.replace('"', "\"\"")).into());
    }
    for (param, col) in [
        ("library", "f.library_id"),
        ("series", "i.series"),
        ("season", "i.season"),
    ] {
        if let Some(v) = q.get(param).filter(|s| !s.is_empty()) {
            sql.push_str(&format!(" AND {col}=?"));
            args.push(v.clone().into());
        }
    }
    if continuing {
        sql.push_str(" AND p.position>0 AND p.watched=0");
    }
    // After the search argument, so its cached-plan swap below is unaffected.
    if favorites {
        sql.push_str(" AND EXISTS(SELECT 1 FROM ovl_user_items ui WHERE ui.user_id=? AND ui.item_id=i.id AND ui.favorite=1)");
        args.push(u.id.into());
    }
    match watched {
        Some(true) if watched_few => {
            sql.push_str(" AND coalesce(p.watched,0)=1 AND i.id IN(SELECT item_id FROM progress WHERE user_id=? AND watched=1)");
            args.push(u.id.into());
        }
        Some(true) => sql.push_str(" AND coalesce(p.watched,0)=1"),
        Some(false) => sql.push_str(" AND coalesce(p.watched,0)=0"),
        None => {}
    }
    if let Some(stars) = stars {
        sql.push_str(if stars_few {
            " AND i.id IN(SELECT item_id FROM ovl_user_items WHERE user_id=? AND stars>=?)"
        } else {
            " AND EXISTS(SELECT 1 FROM ovl_user_items ui WHERE ui.user_id=? AND ui.item_id=i.id AND ui.stars>=?)"
        });
        args.extend([u.id.into(), stars.into()]);
    }
    if let Some(genre) = &genre {
        sql.push_str(if genre_few {
            " AND i.id IN(SELECT item_id FROM ovl_item_genres WHERE genre=?)"
        } else {
            " AND EXISTS(SELECT 1 FROM ovl_item_genres g WHERE g.item_id=i.id AND g.genre=?)"
        });
        args.push(genre.clone().into());
    }
    if let Some(studio) = &studio {
        sql.push_str(if studio_few {
            " AND i.id IN(SELECT item_id FROM ovl_item_studios WHERE studio=?)"
        } else {
            " AND EXISTS(SELECT 1 FROM ovl_item_studios s WHERE s.item_id=i.id AND s.studio=?)"
        });
        args.push(studio.clone().into());
    }
    if let Some(person) = &person {
        sql.push_str(if person_few {
            " AND i.id IN(SELECT item_id FROM ovl_item_people WHERE name=? UNION SELECT item_id FROM ovl_item_artists WHERE name=?)"
        } else {
            " AND (EXISTS(SELECT 1 FROM ovl_item_people pp WHERE pp.name=? AND pp.item_id=i.id) OR EXISTS(SELECT 1 FROM ovl_item_artists pa WHERE pa.name=? AND pa.item_id=i.id))"
        });
        args.push(person.clone().into());
        args.push(person.clone().into());
    }
    if let Some((from, to)) = years {
        sql.push_str(if years_few {
            " AND i.id IN(SELECT item_id FROM ovl_item_details WHERE year BETWEEN ? AND ?)"
        } else {
            " AND EXISTS(SELECT 1 FROM ovl_item_details d WHERE d.item_id=i.id AND d.year BETWEEN ? AND ?)"
        });
        args.extend([from.into(), to.into()]);
    }
    sql.push_str(" AND ");
    sql.push_str(&crate::ratings::clause("i.id"));
    args.extend(u.rating_args().map(Sql::from));
    // Items keep their id across scans, so a higher id was added later.
    // Within a library, the (library, item) index then gives the order.
    sql.push_str(
        if added && q.get("library").is_some_and(|s| !s.is_empty()) {
            " ORDER BY f.item_id DESC,f.id DESC"
        } else if added {
            " ORDER BY i.id DESC"
        } else if q.get("series").is_some_and(|s| !s.is_empty()) {
            " ORDER BY i.season,i.episode,i.id"
        } else if continuing {
            " ORDER BY p.updated DESC,i.id"
        } else {
            " ORDER BY i.title,i.id"
        },
    );
    sql.push_str(" LIMIT ? OFFSET ?");
    args.extend([limit.into(), offset.into()]);
    // The measured unfiltered browse plan otherwise scans every media file and
    // sorts the whole library. The title index can stop after offset + limit.
    // A bounded census distinguishes broad FTS matches from selective searches.
    // Only broad, unfiltered title ordering uses the title index; sparse matches
    // keep SQLite's rowid plan. The MATCH expression and result ordering stay
    // identical. Never use correlated FTS: the profile showed a large regression.
    let plan = if ["library", "series", "season"]
        .iter()
        .all(|key| q.get(*key).is_none_or(|v| v.is_empty()))
        && !continuing
        && !favorites
        && !added
        && !selective
    {
        if let Some(term) = q.get("q").filter(|v| !v.is_empty()) {
            crate::search::plan(c, &format!("\"{}\"*", term.replace('"', "\"\"")))?
        } else {
            crate::search::Plan::Sparse
        }
    } else {
        crate::search::Plan::Sparse
    };
    if let crate::search::Plan::Cached(id) = plan {
        sql=sql.replace("i.id IN(SELECT rowid FROM search WHERE search MATCH ?)","EXISTS(SELECT 1 FROM ovl_query_cache.entries ce WHERE ce.query_id=? AND ce.item_id=i.id)");
        args[3] = id.into();
    }
    let broad_search = matches!(
        plan,
        crate::search::Plan::Broad | crate::search::Plan::Cached(_)
    );
    if ["library", "series", "season"]
        .iter()
        .all(|key| q.get(*key).is_none_or(|v| v.is_empty()))
        && !continuing
        && !favorites
        && !added
        && !selective
        && (q.get("q").is_none_or(|v| v.is_empty()) || broad_search)
    {
        sql = sql.replace(
            "FROM items i JOIN",
            "FROM items i INDEXED BY items_title JOIN",
        );
    }
    Ok((sql, args))
}
/// The genres of titles a reader may see in one library (?1) or all (NULL),
/// for an administrator (?2) or a reader (?3), with the parental check of
/// ratings::clause as numbered parameters ?4 to ?7 (`User::rating_args`).
/// The genre index is walked one name at a time (case-folded), and each name
/// is shown only if a visible title has it, in that title's spelling. This
/// avoids reading every title's genres or counting them. At most 500 names
/// are returned, from at most 20,000 looked at.
pub const GENRES_SQL: &str = "WITH RECURSIVE names(genre,n) AS (
        SELECT (SELECT genre FROM ovl_item_genres ORDER BY genre LIMIT 1),0
        UNION ALL
        SELECT (SELECT genre FROM ovl_item_genres WHERE genre>names.genre ORDER BY genre LIMIT 1),n+1
        FROM names WHERE names.genre IS NOT NULL AND n<19999
    )
    SELECT shown FROM (
        SELECT (SELECT g.genre FROM ovl_item_genres g JOIN media_files f ON f.item_id=g.item_id
            WHERE g.genre=names.genre AND (?1 IS NULL OR f.library_id=?1)
            AND (?2 OR EXISTS(SELECT 1 FROM access a WHERE a.library_id=f.library_id AND a.user_id=?3))
            AND (?4>=1000 OR coalesce((SELECT coalesce(r.age,?5) FROM ovl_item_ratings r WHERE r.item_id=g.item_id),?6)<=?7)
            LIMIT 1) AS shown
        FROM names WHERE names.genre IS NOT NULL
    ) WHERE shown IS NOT NULL LIMIT 500";
/// Files a reader may open (?1 library or NULL, ?2 administrator, ?3 user),
/// and all files. The libraries are listed once, so only their files are
/// read; both counts use covering indexes.
pub const GENRE_CENSUS_SQL: &str = "SELECT (SELECT count(*) FROM media_files f
    WHERE f.library_id IN(SELECT l.id FROM libraries l WHERE (?1 IS NULL OR l.id=?1)
        AND (?2 OR l.id IN(SELECT a.library_id FROM access a WHERE a.user_id=?3)))),
    (SELECT count(*) FROM media_files)";
/// The genres of the titles a reader may see, read from those titles (for
/// a small library or few grants), with the parameters of [`GENRES_SQL`].
/// The parental check is on the file's title, so it runs once a title.
pub const GENRES_BY_TITLE_SQL: &str = "SELECT g.genre FROM media_files f JOIN ovl_item_genres g ON g.item_id=f.item_id
    WHERE f.library_id IN(SELECT l.id FROM libraries l WHERE (?1 IS NULL OR l.id=?1)
        AND (?2 OR l.id IN(SELECT a.library_id FROM access a WHERE a.user_id=?3)))
    AND (?4>=1000 OR coalesce((SELECT coalesce(r.age,?5) FROM ovl_item_ratings r WHERE r.item_id=f.item_id),?6)<=?7)
    GROUP BY g.genre ORDER BY g.genre LIMIT 500";
/// Names a title can be listed under, each kept in its own table with the
/// same shape and read with the same plans.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Facet {
    Genre,
    Studio,
}
/// [`GENRES_SQL`] and [`GENRES_BY_TITLE_SQL`] over the studios table.
static STUDIO_PLANS: std::sync::LazyLock<(String, String)> = std::sync::LazyLock::new(|| {
    let studios = |sql: &str| {
        sql.replace("ovl_item_genres", "ovl_item_studios")
            .replace("genre", "studio")
    };
    (studios(GENRES_SQL), studios(GENRES_BY_TITLE_SQL))
});
/// The genre names a reader may see, and which plan found them ("titles"
/// or "names"). Reading the reachable titles' genres costs a read of each
/// of their genre rows; walking the names costs a read of every row of each
/// name no reachable title has. A reader who may open at most half the
/// files starts from those titles, others walk the names. With similar
/// genres per title and a parental limit hiding few titles, either reads
/// about half of all genre rows at most; the parental limit is not counted,
/// so a reach it mostly hides can read up to every genre row.
pub fn genre_names(
    c: &rusqlite::Connection,
    u: User,
    library: Option<i64>,
) -> rusqlite::Result<(Vec<String>, &'static str)> {
    facet_names(c, u, library, Facet::Genre)
}
/// The studio plans, [`GENRES_SQL`] and [`GENRES_BY_TITLE_SQL`] over the
/// studios table, for tests and the profiler.
pub fn studio_plans() -> (&'static str, &'static str) {
    (&STUDIO_PLANS.0, &STUDIO_PLANS.1)
}
/// As [`genre_names`], for any [`Facet`].
pub fn facet_names(
    c: &rusqlite::Connection,
    u: User,
    library: Option<i64>,
    facet: Facet,
) -> rusqlite::Result<(Vec<String>, &'static str)> {
    let (reach, files): (i64, i64) =
        c.query_row(GENRE_CENSUS_SQL, params![library, u.admin, u.id], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })?;
    let by_title = reach * 2 <= files;
    let sql: &str = match (facet, by_title) {
        (Facet::Genre, true) => GENRES_BY_TITLE_SQL,
        (Facet::Genre, false) => GENRES_SQL,
        (Facet::Studio, true) => &STUDIO_PLANS.1,
        (Facet::Studio, false) => &STUDIO_PLANS.0,
    };
    let plan = if by_title { "titles" } else { "names" };
    let [limit, unknown, unrated, _] = u.rating_args();
    let names = c
        .prepare_cached(sql)?
        .query_map(
            params![library, u.admin, u.id, limit, unknown, unrated, limit],
            |r| r.get::<_, String>(0),
        )?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok((names, plan))
}
/// `GET /genres`: the genres of the titles the reader may see, optionally
/// in one library.
async fn genres(
    State(app): State<Arc<App>>,
    Extension(u): Extension<User>,
    Query(q): Query<HashMap<String, String>>,
) -> Result<Json<Value>> {
    facet_list(app, u, q, Facet::Genre).await
}
/// The `name` of a person page: trimmed, 1 to 128 characters, no control
/// characters.
pub(crate) fn person_name(q: &HashMap<String, String>) -> Result<String> {
    match q.get("name").map(|n| n.trim()) {
        Some(n)
            if !n.is_empty()
                && n.chars().count() <= crate::scan::PERSON_CHARS
                && !n.chars().any(char::is_control) =>
        {
            Ok(n.to_owned())
        }
        _ => Err(Error::new(400, "name must be 1 to 128 characters")),
    }
}

/// Most credits a person page lists.
const PERSON_CREDITS: usize = 500;

/// The SQL of a person's credits in the titles a reader may see, one row
/// each: the title's row (as [`item_row`] reads it, from a file in a library
/// the reader may see), then `credit_kind`, `credit_role` and the name as
/// stored (`credit_name`); most recent title first, titles with no year
/// last. Parameters: the name, admin, user id, then the rating arguments.
fn person_credits_sql(artists: bool, limit: usize) -> String {
    let artists = if artists {
        " UNION ALL SELECT item_id,position,'artist','',name,1 FROM ovl_item_artists WHERE name=?1"
    } else {
        ""
    };
    format!(
        "SELECT i.id,
          (SELECT f.library_id FROM media_files f WHERE f.item_id=i.id
            AND (?2 OR EXISTS(SELECT 1 FROM access a WHERE a.library_id=f.library_id AND a.user_id=?3))
            ORDER BY f.id LIMIT 1),
          i.title,i.series,i.season,i.episode,i.overview,coalesce(p.position,0),coalesce(p.watched,0),{RATING_COLUMN},
          c.kind AS credit_kind,c.role AS credit_role,c.name AS credit_name
         FROM (SELECT item_id,position,kind,role,name,0 g FROM ovl_item_people WHERE name=?1{artists}) c
         JOIN items i ON i.id=c.item_id
         LEFT JOIN progress p ON p.item_id=i.id AND p.user_id=?3
         LEFT JOIN ovl_item_details d ON d.item_id=i.id
         WHERE EXISTS(SELECT 1 FROM media_files f WHERE f.item_id=c.item_id
          AND (?2 OR EXISTS(SELECT 1 FROM access a WHERE a.library_id=f.library_id AND a.user_id=?3))
          AND {})
         ORDER BY d.year IS NULL,d.year DESC,i.title,i.id,c.g,c.position LIMIT {limit}",
        crate::ratings::clause("f.item_id")
    )
}

/// Titles, most recent first, in which a reader may see `name` credited as
/// cast or crew, each with the name as its NFO spells it.
pub(crate) async fn person_titles(
    app: &App,
    u: User,
    name: String,
    limit: usize,
) -> Result<Vec<(i64, String)>> {
    app.db
        .call(move |c| {
            let [rating, unknown, unrated, _] = u.rating_args();
            let mut titles: Vec<(i64, String)> = Vec::new();
            let mut s = c.prepare_cached(&person_credits_sql(false, PERSON_CREDITS))?;
            let rows = s.query_map(
                params![name, u.admin, u.id, rating, unknown, unrated, rating],
                |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>("credit_name")?)),
            )?;
            for row in rows {
                let (id, stored) = row?;
                if !titles.iter().any(|(t, _)| *t == id) {
                    titles.push((id, stored));
                    if titles.len() >= limit {
                        break;
                    }
                }
            }
            Ok(titles)
        })
        .await
}

/// `GET /people?name=`: a person page. The person's credits in the titles
/// the caller may see (library grant and parental limit), most recent title
/// first, at most 500: each title as in the library list, with the kind and
/// role there. 404 when the caller can see no credit, so a page tells
/// nothing about titles the caller may not see. One statement, so the
/// credits and their titles agree.
async fn person_page(
    State(app): State<Arc<App>>,
    Extension(u): Extension<User>,
    Query(q): Query<HashMap<String, String>>,
) -> Result<Json<Value>> {
    let name = person_name(&q)?;
    Ok(Json(
        app.db
            .call(move |c| {
                let [rating, unknown, unrated, _] = u.rating_args();
                let credits: Vec<Value> = c
                    .prepare_cached(&person_credits_sql(true, PERSON_CREDITS))?
                    .query_map(
                        params![name, u.admin, u.id, rating, unknown, unrated, rating],
                        |r| {
                            Ok(json!({
                                "item": item_row(r)?,
                                "kind": r.get::<_, String>("credit_kind")?,
                                "role": r.get::<_, String>("credit_role")?,
                            }))
                        },
                    )?
                    .collect::<rusqlite::Result<_>>()?;
                if credits.is_empty() {
                    return Err(Error::new(404, "person not found"));
                }
                Ok(json!({"name": name, "credits": credits}))
            })
            .await?,
    ))
}

/// `GET /items/{id}/people`: the title's cast and crew in its NFO's order,
/// if the caller may see the title (library grant and parental limit).
async fn people(
    State(app): State<Arc<App>>,
    Extension(u): Extension<User>,
    Path(id): Path<i64>,
) -> Result<Json<Value>> {
    Ok(Json(
        app.db
            .call(move |c| {
                let [limit, unknown, unrated, _] = u.rating_args();
                let visible: bool = c.query_row(
                    &format!(
                        "SELECT EXISTS(SELECT 1 FROM media_files f WHERE f.item_id=?
                         AND (? OR EXISTS(SELECT 1 FROM access a WHERE a.library_id=f.library_id AND a.user_id=?))
                         AND {})",
                        crate::ratings::clause("f.item_id")
                    ),
                    params![id, u.admin, u.id, limit, unknown, unrated, limit],
                    |r| r.get(0),
                )?;
                if !visible {
                    return Err(Error::new(404, "item not found"));
                }
                let people = c
                    .prepare_cached(
                        // Cast and crew in their NFO order, then the artists:
                        // a person's position (for its image) is unchanged.
                        "SELECT kind,name,role FROM (SELECT 0 g,position,kind,name,role FROM ovl_item_people WHERE item_id=?1 UNION ALL SELECT 1,position,'artist',name,'' FROM ovl_item_artists WHERE item_id=?1) ORDER BY g,position",
                    )?
                    .query_map([id], |r| {
                        Ok(json!({"kind": r.get::<_, String>(0)?, "name": r.get::<_, String>(1)?, "role": r.get::<_, String>(2)?}))
                    })?
                    .collect::<rusqlite::Result<Vec<_>>>()?;
                Ok(Value::Array(people))
            })
            .await?,
    ))
}
/// `GET /studios`: as `/genres`, for the titles' studios.
async fn studios(
    State(app): State<Arc<App>>,
    Extension(u): Extension<User>,
    Query(q): Query<HashMap<String, String>>,
) -> Result<Json<Value>> {
    facet_list(app, u, q, Facet::Studio).await
}
async fn facet_list(
    app: Arc<App>,
    u: User,
    q: HashMap<String, String>,
    facet: Facet,
) -> Result<Json<Value>> {
    let library = match q.get("library").map(String::as_str) {
        None | Some("") => None,
        Some(v) => Some(
            v.parse::<i64>()
                .map_err(|_| Error::new(400, "invalid library"))?,
        ),
    };
    Ok(Json(
        app.db
            .call(move |c| {
                let (names, _) = facet_names(c, u, library, facet)?;
                let key = match facet {
                    Facet::Genre => "genre",
                    Facet::Studio => "studio",
                };
                Ok(Value::Array(
                    names.into_iter().map(|g| json!({ key: g })).collect(),
                ))
            })
            .await?,
    ))
}
async fn series(State(app): State<Arc<App>>, Extension(u): Extension<User>) -> Result<Json<Value>> {
    Ok(Json(app.db.call(move|c|{let [limit,unknown,unrated,_]=u.rating_args();let mut s=c.prepare(&format!("SELECT f.library_id,i.series,count(*),count(DISTINCT i.season),sum(coalesce(p.watched,0)) FROM items i JOIN media_files f ON f.item_id=i.id LEFT JOIN progress p ON p.item_id=i.id AND p.user_id=? WHERE i.series<>'' AND (? OR EXISTS(SELECT 1 FROM access a WHERE a.library_id=f.library_id AND a.user_id=?)) AND {} GROUP BY f.library_id,i.series ORDER BY i.series,f.library_id LIMIT 1000",crate::ratings::clause("i.id")))?;
        let out=s.query_map(params![u.id,u.admin,u.id,limit,unknown,unrated,limit],|r|Ok(json!({"library_id":r.get::<_,i64>(0)?,"name":r.get::<_,String>(1)?,"episodes":r.get::<_,i64>(2)?,"seasons":r.get::<_,i64>(3)?,"watched":r.get::<_,i64>(4)?})))?.collect::<std::result::Result<Vec<_>,_>>()?;Ok(Value::Array(out))}).await?))
}
async fn scan_status(
    State(app): State<Arc<App>>,
    Extension(u): Extension<User>,
) -> Result<Json<Value>> {
    admin(u)?;
    Ok(Json(json!({"running":app.scans.available_permits()==0})))
}
#[derive(Deserialize)]
#[serde(rename_all = "PascalCase", deny_unknown_fields)]
struct LibrarySchedule {
    scheduled: bool,
}
/// `PUT /libraries/{id}/schedule`: whether interval and daily scans cover
/// the library. A scan of every library, or of this one, still does.
async fn library_schedule(
    State(app): State<Arc<App>>,
    Extension(u): Extension<User>,
    Path(id): Path<i64>,
    body: Bytes,
) -> Result<Json<Value>> {
    admin(u)?;
    let b: LibrarySchedule = parse(&body)?;
    Ok(Json(
        app.db
            .call(move |c| {
                let known: bool = c.query_row("SELECT EXISTS(SELECT 1 FROM libraries WHERE id=?)", [id], |r| r.get(0))?;
                if !known {
                    return Err(Error::new(404, "library not found"));
                }
                c.execute(
                    "INSERT INTO ovl_library_settings(library_id,scheduled) VALUES(?,?) ON CONFLICT(library_id) DO UPDATE SET scheduled=excluded.scheduled",
                    params![id, b.scheduled],
                )?;
                Ok(json!({"scheduled": b.scheduled}))
            })
            .await?,
    ))
}
/// `POST /libraries/{id}/scan`: scans one library now.
async fn library_scan(
    State(app): State<Arc<App>>,
    Extension(u): Extension<User>,
    Path(id): Path<i64>,
) -> Result<impl axum::response::IntoResponse> {
    admin(u)?;
    scan::start_scope(app, scan::Scope::One(id)).await?;
    Ok((
        axum::http::StatusCode::ACCEPTED,
        Json(json!({"status":"started"})),
    ))
}
async fn scan_start(
    State(app): State<Arc<App>>,
    Extension(u): Extension<User>,
) -> Result<impl axum::response::IntoResponse> {
    admin(u)?;
    scan::start(app).await?;
    Ok((
        axum::http::StatusCode::ACCEPTED,
        Json(json!({"status":"started"})),
    ))
}
#[derive(Deserialize)]
#[serde(rename_all = "PascalCase", deny_unknown_fields)]
struct Metadata {
    title: String,
    overview: String,
    /// A rating label to set, or "" to clear the manual rating so the NFO's
    /// applies again at the next scan. Omitted: unchanged.
    official_rating: Option<String>,
}
async fn edit_item(
    State(app): State<Arc<App>>,
    Extension(u): Extension<User>,
    Path(id): Path<i64>,
    body: Bytes,
) -> Result<Json<Value>> {
    admin(u)?;
    media::item(&app, u, id).await?;
    let b: Metadata = parse(&body)?;
    if b.title.is_empty() {
        return Err(Error::new(400, "title required"));
    }
    let rating = b.official_rating.map(|label| label.trim().to_owned());
    if rating
        .as_ref()
        .is_some_and(|label| !label.is_empty() && !crate::ratings::valid_label(label))
    {
        return Err(Error::new(
            400,
            "rating label must be at most 32 characters without control characters",
        ));
    }
    app.db
        .call(move |c| {
            let tx = c.transaction()?;
            tx.execute(
                "UPDATE items SET title=?,overview=? WHERE id=?",
                params![b.title, b.overview, id],
            )?;
            match rating.as_deref() {
                None => {}
                // The NFO's rating, if it has one, applies again at once.
                Some("") => {
                    tx.execute(
                        "DELETE FROM ovl_item_ratings WHERE item_id=? AND source='manual' AND nfo_label IS NULL",
                        [id],
                    )?;
                    tx.execute(
                        "UPDATE ovl_item_ratings SET label=nfo_label,age=nfo_age,source='nfo' WHERE item_id=? AND source='manual'",
                        [id],
                    )?;
                }
                Some(label) => {
                    tx.execute(
                        "INSERT INTO ovl_item_ratings(item_id,label,age,source) VALUES(?,?,?,'manual')
                         ON CONFLICT(item_id) DO UPDATE SET label=excluded.label,age=excluded.age,source='manual'",
                        params![id, label, crate::ratings::age(label)],
                    )?;
                }
            }
            let rating: Option<(String, String)> = tx
                .query_row(
                    "SELECT label,source FROM ovl_item_ratings WHERE item_id=?",
                    [id],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()?;
            tx.commit()?;
            Ok(rating)
        })
        .await
        .map(|rating| {
            let (label, source) = rating.unzip();
            Json(json!({"ok":true,"official_rating":label,"official_rating_source":source}))
        })
}
#[derive(Deserialize)]
#[serde(rename_all = "PascalCase", deny_unknown_fields)]
struct Progress {
    position: f64,
    watched: bool,
    // Optional write ordering: a client numbers its writes, and an older write
    // from the same client that arrives late is ignored instead of applied.
    client: Option<String>,
    sequence: Option<u64>,
}
// The largest integer a JavaScript client can count to exactly.
const MAX_PROGRESS_SEQUENCE: u64 = (1 << 53) - 1;
// How many clients' orderings are kept per user and title.
const PROGRESS_ORDER_CLIENTS: i64 = 8;
async fn progress(
    State(app): State<Arc<App>>,
    Extension(u): Extension<User>,
    Path(id): Path<i64>,
    body: Bytes,
) -> Result<Json<Value>> {
    media::item(&app, u, id).await?;
    let b: Progress = parse(&body)?;
    if !b.position.is_finite() || b.position < 0.0 {
        return Err(Error::new(400, "invalid position"));
    }
    let order = match (b.client, b.sequence) {
        (None, None) => None,
        (Some(client), Some(sequence))
            if (1..=64).contains(&client.len())
                && client
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || c == b'-')
                && sequence <= MAX_PROGRESS_SEQUENCE =>
        {
            Some((client, sequence as i64))
        }
        _ => return Err(Error::new(400, "invalid progress order")),
    };
    let applied = app
        .db
        .call(move |c| {
            let now = auth::now();
            // Immediate: the ordering check and the write must not interleave with another writer.
            let tx = c.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
            if let Some((client, sequence)) = order {
                let stale: bool = tx.query_row(
                    "SELECT EXISTS(SELECT 1 FROM ovl_progress_order WHERE user_id=? AND item_id=? AND client=? AND sequence>=?)",
                    params![u.id, id, client, sequence],
                    |r| r.get(0),
                )?;
                if stale {
                    return Ok(false);
                }
                // REPLACE gives the row a new rowid above all others, so rowid order is write order.
                tx.execute(
                    "INSERT OR REPLACE INTO ovl_progress_order VALUES(?,?,?,?,?)",
                    params![u.id, id, client, sequence, now],
                )?;
                // Clients are chosen by the caller, so keep only the most recent few per title.
                tx.execute(
                    // The client that just wrote is always kept; the others compete for the rest.
                    "DELETE FROM ovl_progress_order WHERE user_id=?1 AND item_id=?2 AND client<>?3 AND rowid NOT IN (SELECT rowid FROM ovl_progress_order WHERE user_id=?1 AND item_id=?2 AND client<>?3 ORDER BY rowid DESC LIMIT ?4)",
                    params![u.id, id, client, PROGRESS_ORDER_CLIENTS - 1],
                )?;
            }
            tx.execute("INSERT INTO progress VALUES(?,?,?,?,?) ON CONFLICT(user_id,item_id) DO UPDATE SET position=excluded.position,watched=excluded.watched,updated=excluded.updated",params![u.id,id,b.position,b.watched,now])?;
            tx.commit()?;
            Ok(true)
        })
        .await?;
    Ok(Json(json!({"ok":true,"applied":applied})))
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase", deny_unknown_fields)]
struct PlaybackTelemetry {
    event: String,
    duration_ms: f64,
    mode: String,
}
async fn telemetry(
    State(app): State<Arc<App>>,
    Extension(u): Extension<User>,
    Path(id): Path<i64>,
    body: Bytes,
) -> Result<Json<Value>> {
    media::item(&app, u, id).await?;
    let b: PlaybackTelemetry = parse(&body)?;
    if !["first_frame", "seek", "stall"].contains(&b.event.as_str())
        || !["direct", "remux", "transcode"].contains(&b.mode.as_str())
        || !b.duration_ms.is_finite()
        || !(0.0..=86_400_000.0).contains(&b.duration_ms)
    {
        return Err(Error::new(400, "invalid playback measurement"));
    }
    tracing::info!(event=%b.event,duration_ms=b.duration_ms,mode=%b.mode,"client playback measurement (untrusted observation)");
    Ok(Json(json!({"ok":true})))
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase", deny_unknown_fields)]
struct UserData {
    /// Absent leaves it unchanged; null is refused.
    #[serde(default, deserialize_with = "not_null")]
    favorite: Option<bool>,
    /// Absent leaves it unchanged; null clears it.
    #[serde(default, deserialize_with = "present")]
    stars: Option<Option<i64>>,
}

/// Distinguishes a field given as null from an absent one.
fn present<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> std::result::Result<Option<Option<i64>>, D::Error> {
    Option::<i64>::deserialize(d).map(Some)
}

/// A present field that must not be null.
fn not_null<'de, D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Option<bool>, D::Error> {
    bool::deserialize(d).map(Some)
}

fn read_user_data(c: &rusqlite::Connection, user: i64, item: i64) -> rusqlite::Result<Value> {
    let row: Option<(bool, Option<i64>)> = c
        .query_row(
            "SELECT favorite,stars FROM ovl_user_items WHERE user_id=? AND item_id=?",
            [user, item],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    let (favorite, stars) = row.unwrap_or((false, None));
    Ok(json!({"favorite": favorite, "stars": stars}))
}

/// The caller's favourite flag and star rating for an item they can see.
async fn user_data(
    State(app): State<Arc<App>>,
    Extension(u): Extension<User>,
    Path(id): Path<i64>,
) -> Result<Json<Value>> {
    media::locate_item(&app, u, id, false).await?;
    Ok(Json(
        app.db
            .call(move |c| Ok(read_user_data(c, u.id, id)?))
            .await?,
    ))
}

async fn set_user_data(
    State(app): State<Arc<App>>,
    Extension(u): Extension<User>,
    Path(id): Path<i64>,
    body: Bytes,
) -> Result<Json<Value>> {
    let b: UserData = parse(&body)?;
    if b.stars.flatten().is_some_and(|s| !(1..=5).contains(&s)) {
        return Err(Error::new(400, "stars must be 1 to 5, or null"));
    }
    media::locate_item(&app, u, id, false).await?;
    Ok(Json(
        app.db
            .call(move |c| {
                let tx = c.transaction()?;
                let current = read_user_data(&tx, u.id, id)?;
                let favorite = b.favorite.unwrap_or(current["favorite"] == true);
                let stars = b.stars.unwrap_or(current["stars"].as_i64());
                if !favorite && stars.is_none() {
                    tx.execute(
                        "DELETE FROM ovl_user_items WHERE user_id=? AND item_id=?",
                        [u.id, id],
                    )?;
                } else {
                    tx.execute(
                        "INSERT INTO ovl_user_items(user_id,item_id,favorite,stars,updated) VALUES(?,?,?,?,?)
                         ON CONFLICT(user_id,item_id) DO UPDATE SET favorite=excluded.favorite,stars=excluded.stars,updated=excluded.updated",
                        params![u.id, id, favorite, stars, auth::now()],
                    )?;
                }
                let state = read_user_data(&tx, u.id, id)?;
                tx.commit()?;
                Ok(state)
            })
            .await?,
    ))
}

/// Largest stored preferences object, in bytes of JSON.
const MAX_PREFERENCES: usize = 8192;

/// The caller's client preferences: a JSON object the server stores but does
/// not interpret, `{}` until set.
async fn preferences(
    State(app): State<Arc<App>>,
    Extension(u): Extension<User>,
) -> Result<Json<Value>> {
    let data: Option<String> = app
        .db
        .call(move |c| {
            Ok(c.query_row(
                "SELECT data FROM ovl_preferences WHERE user_id=?",
                [u.id],
                |r| r.get(0),
            )
            .optional()?)
        })
        .await?;
    Ok(Json(match data {
        Some(data) => serde_json::from_str(&data)
            .map_err(|_| Error::new(500, "stored preferences unreadable"))?,
        None => json!({}),
    }))
}

async fn set_preferences(
    State(app): State<Arc<App>>,
    Extension(u): Extension<User>,
    body: Bytes,
) -> Result<Json<Value>> {
    if body.len() > MAX_PREFERENCES {
        return Err(Error::new(413, "preferences too large"));
    }
    let value: Value =
        serde_json::from_slice(&body).map_err(|_| Error::new(400, "invalid JSON"))?;
    if !value.is_object() {
        return Err(Error::new(400, "preferences must be a JSON object"));
    }
    let data = value.to_string();
    if data.len() > MAX_PREFERENCES {
        return Err(Error::new(413, "preferences too large"));
    }
    app.db
        .call(move |c| {
            c.execute(
                "INSERT INTO ovl_preferences(user_id,data) VALUES(?,?) ON CONFLICT(user_id) DO UPDATE SET data=excluded.data",
                params![u.id, data],
            )?;
            Ok(())
        })
        .await?;
    Ok(Json(value))
}
