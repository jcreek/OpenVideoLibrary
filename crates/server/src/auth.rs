use crate::{
    App,
    error::{Error, Result},
};
use axum::{
    Extension, Json,
    body::Bytes,
    extract::{ConnectInfo, Request, State},
    http::{HeaderMap, Method, header},
    middleware::Next,
    response::{IntoResponse, Response},
};
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    net::{IpAddr, Ipv4Addr},
    sync::Arc,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct User {
    #[serde(rename = "ID")]
    pub id: i64,
    pub admin: bool,
    /// Highest item age this viewer may see; see [`crate::ratings`].
    #[serde(skip)]
    pub limit: i64,
    /// The age an unrated item counts as for this viewer.
    #[serde(skip)]
    pub unrated: i64,
    /// The age an item with an unrecognised label counts as.
    #[serde(skip)]
    pub unknown: i64,
}
impl User {
    /// A viewer with the given parental settings. Administrators are never
    /// limited.
    pub fn new(id: i64, admin: bool, max_age: Option<i64>, block_unrated: bool) -> Self {
        use crate::ratings::UNRESTRICTED;
        // An unrecognised label is never assumed safe for a limited viewer.
        let (limit, unrated, unknown) = match (admin, max_age, block_unrated) {
            (true, _, _) | (false, None, false) => (UNRESTRICTED, -1, -1),
            (false, Some(age), block) => (age, if block { UNRESTRICTED } else { -1 }, UNRESTRICTED),
            (false, None, true) => (UNRESTRICTED - 1, UNRESTRICTED, UNRESTRICTED),
        };
        Self {
            id,
            admin,
            limit,
            unrated,
            unknown,
        }
    }
    /// Parameters for [`crate::ratings::clause`].
    pub fn rating_args(&self) -> [i64; 4] {
        [self.limit, self.unknown, self.unrated, self.limit]
    }
}
pub fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
}
pub fn digest(s: &str) -> String {
    format!("{:x}", Sha256::digest(s.as_bytes()))
}
pub fn token() -> Result<String> {
    let mut b = [0u8; 32];
    getrandom::fill(&mut b).map_err(|_| Error::new(500, "randomness unavailable"))?;
    Ok(b.iter().map(|v| format!("{v:02x}")).collect())
}
pub fn parse<T: serde::de::DeserializeOwned>(bytes: &[u8]) -> Result<T> {
    serde_json::from_slice(bytes).map_err(|_| Error::new(400, "invalid request"))
}
pub fn request_header(headers: &HeaderMap) -> Result<()> {
    if headers.get("X-OVL-Request").and_then(|h| h.to_str().ok()) != Some("1") {
        return Err(Error::new(403, "missing request header"));
    }
    Ok(())
}
pub fn session_token(headers: &HeaderMap) -> String {
    if let Some(b) = headers
        .get(header::AUTHORIZATION)
        .and_then(|h| h.to_str().ok())
        .and_then(|h| h.strip_prefix("Bearer "))
    {
        return b.to_owned();
    }
    headers
        .get(header::COOKIE)
        .and_then(|h| h.to_str().ok())
        .unwrap_or("")
        .split(';')
        .find_map(|v| v.trim().strip_prefix("ovl_session="))
        .unwrap_or("")
        .to_owned()
}
pub async fn authenticate(
    State(app): State<Arc<App>>,
    mut req: Request,
    next: Next,
) -> Result<Response> {
    let t = digest(&session_token(req.headers()));
    let user=app.db.call(move|c| Ok(c.query_row("SELECT u.id,u.admin,pc.max_age,coalesce(pc.block_unrated,0) FROM sessions s JOIN users u ON u.id=s.user_id LEFT JOIN ovl_parental pc ON pc.user_id=u.id WHERE s.token=? AND s.expires>?",params![t,now()],|r|Ok(User::new(r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?))).optional()?)).await?.ok_or_else(||Error::new(401,"authentication required"))?;
    if req.method() != Method::GET && req.method() != Method::HEAD {
        let bearer = req
            .headers()
            .get(header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|v| v.starts_with("Bearer "));
        if !bearer {
            request_header(req.headers())?;
        }
    }
    req.extensions_mut().insert(user);
    Ok(next.run(req).await)
}
pub fn admin(u: User) -> Result<()> {
    if !u.admin {
        return Err(Error::new(403, "administrator required"));
    }
    Ok(())
}
pub fn allowed(c: &rusqlite::Connection, u: User, library: i64) -> Result<bool> {
    Ok(c.query_row("SELECT EXISTS(SELECT 1 FROM libraries l WHERE l.id=? AND (? OR EXISTS(SELECT 1 FROM access a WHERE a.library_id=l.id AND a.user_id=?)))",params![library,u.admin,u.id],|r|r.get(0))?)
}
#[derive(Deserialize)]
#[serde(rename_all = "PascalCase", deny_unknown_fields)]
pub struct Credentials {
    pub name: String,
    pub password: String,
    #[serde(default)]
    pub libraries: Vec<i64>,
}
fn validate(name: &str, password: &str) -> Result<()> {
    if name.is_empty() || name.len() > 100 || !(12..=72).contains(&password.len()) {
        return Err(Error::new(
            400,
            "name required; password must be 12–72 bytes",
        ));
    }
    Ok(())
}
pub async fn create(app: Arc<App>, b: Credentials, is_admin: bool) -> Result<Value> {
    validate(&b.name, &b.password)?;
    if b.libraries.len() > 1000 {
        return Err(Error::new(400, "too many libraries"));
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
            if is_admin
                && tx.query_row("SELECT count(*) FROM users", [], |r| r.get::<_, i64>(0))? != 0
            {
                return Err(Error::new(409, "already configured"));
            }
            tx.execute(
                "INSERT INTO users(name,password,admin) VALUES(?,?,?)",
                params![b.name, hash.as_bytes(), is_admin],
            )
            .map_err(|_| Error::new(409, "account could not be created"))?;
            let id = tx.last_insert_rowid();
            for l in b.libraries {
                tx.execute("INSERT INTO access VALUES(?,?)", params![id, l])
                    .map_err(|_| Error::new(400, "invalid or duplicate library"))?;
            }
            tx.commit()?;
            Ok(json!({"id":id}))
        })
        .await
}
pub async fn setup(
    State(app): State<Arc<App>>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<impl IntoResponse> {
    request_header(&headers)?;
    let _guard = app.setup.lock().await;
    // Reject once configured without spending a bcrypt hash; `create` keeps
    // its transactional user-count check as the final guard.
    let configured = app
        .db
        .call(|c| {
            Ok(c.query_row("SELECT EXISTS(SELECT 1 FROM users)", [], |r| {
                r.get::<_, bool>(0)
            })?)
        })
        .await?;
    if configured {
        return Err(Error::new(409, "already configured"));
    }
    let b = parse(&body)?;
    Ok((
        axum::http::StatusCode::CREATED,
        Json(create(app.clone(), b, true).await?),
    ))
}
#[derive(Deserialize)]
#[serde(rename_all = "PascalCase", deny_unknown_fields)]
struct LoginCredentials {
    name: String,
    password: String,
}
pub async fn login(
    State(app): State<Arc<App>>,
    connection: Option<Extension<ConnectInfo<crate::transport::PeerAddress>>>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Response> {
    request_header(&headers)?;
    let ip = connection
        .map(|Extension(ConnectInfo(s))| s.0.ip())
        .unwrap_or(IpAddr::V4(Ipv4Addr::LOCALHOST));
    {
        let mut rates = app.rates.lock().await;
        let now = Instant::now();
        rates.retain(|_, (_, until)| *until > now);
        if !rates.contains_key(&ip) && rates.len() >= 4096 {
            return Err(Error::new(429, "authentication busy"));
        }
        let b = rates
            .entry(ip)
            .or_insert((0, now + Duration::from_secs(60)));
        if b.0 >= 20 {
            return Err(Error::new(429, "too many authentication attempts"));
        }
        b.0 += 1;
    }
    let b: LoginCredentials = parse(&body)?;
    if b.password.len() > 72 {
        return Err(Error::new(401, "invalid credentials"));
    }
    let permit = app
        .hashing
        .clone()
        .try_acquire_owned()
        .map_err(|_| Error::new(429, "authentication busy"))?;
    let account = app
        .db
        .call(move |c| {
            Ok(c.query_row(
                "SELECT id,password FROM users WHERE name=?",
                [b.name],
                |r| Ok((r.get::<_, i64>(0)?, r.get::<_, Vec<u8>>(1)?)),
            )
            .optional()?)
        })
        .await?;
    let (id, hash) = account.ok_or_else(|| Error::new(401, "invalid credentials"))?;
    let hash_used = hash.clone();
    let valid = app
        .tasks
        .spawn_blocking(move || {
            let _permit = permit;
            bcrypt::verify(b.password, &String::from_utf8_lossy(&hash)).unwrap_or(false)
        })
        .await
        .map_err(|_| Error::new(500, "authentication failed"))?;
    if !valid {
        return Err(Error::new(401, "invalid credentials"));
    }
    let token = token()?;
    let hashed = digest(&token);
    let expires = now() + 86400;
    // Atomic with the hash check: a password reset that commits after
    // verification leaves no session for the old password.
    // The browser's own description, kept short; it is only a label.
    let device: String = headers
        .get(header::USER_AGENT)
        .and_then(|h| h.to_str().ok())
        .unwrap_or("")
        .chars()
        .take(200)
        .collect();
    let public = self::token()?[..32].to_owned();
    let created = app
        .db
        .call(move |c| {
            let tx = c.transaction()?;
            let created = tx.execute(
                "INSERT INTO sessions SELECT ?,?,? WHERE EXISTS(SELECT 1 FROM users WHERE id=? AND password=?)",
                params![hashed, id, expires, id, hash_used],
            )?;
            if created == 1 {
                tx.execute(
                    "INSERT INTO ovl_session_info(token,id,created,device) VALUES(?,?,?,?)",
                    params![hashed, public, now(), device],
                )?;
            }
            tx.commit()?;
            Ok(created)
        })
        .await?;
    if created == 0 {
        return Err(Error::new(401, "invalid credentials"));
    }
    let secure = if app.config.secure_cookies {
        "; Secure"
    } else {
        ""
    };
    let cookie =
        format!("ovl_session={token}; Path=/; HttpOnly; SameSite=Strict; Max-Age=86400{secure}");
    Ok(([(header::SET_COOKIE, cookie)], Json(json!({"token":token}))).into_response())
}
pub async fn logout(State(app): State<Arc<App>>, headers: HeaderMap) -> Result<impl IntoResponse> {
    let hashed = digest(&session_token(&headers));
    app.db
        .call(move |c| {
            c.execute("DELETE FROM sessions WHERE token=?", [hashed])?;
            Ok(())
        })
        .await?;
    // The cookie is not cleared: its session is gone, and a logout response that
    // arrives after a new sign-in would otherwise delete the new session's cookie.
    Ok(Json(json!({"ok":true})))
}
