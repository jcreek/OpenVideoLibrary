//! Live TV channel logos, fetched by the server so browsers never contact a
//! playlist's image hosts (the page's content policy only allows images from
//! this server). Logos are bounded in size, time and type, and kept in a
//! small in-memory cache.
use crate::{
    App,
    auth::User,
    error::{Error, Result},
};
use axum::{
    Extension,
    body::Bytes,
    extract::{Path, State},
    http::header,
    response::{IntoResponse, Response},
};
use rusqlite::OptionalExtension;
use std::{
    collections::HashMap,
    sync::Arc,
    time::{Duration, Instant},
};

/// The largest logo fetched.
pub const MAX_LOGO_BYTES: usize = 512 << 10;
/// Total bytes of logos kept in memory.
const CACHE_BYTES: usize = 16 << 20;
/// Logos (and failures) kept at most.
const CACHE_ENTRIES: usize = 2000;
/// How long a fetched logo is reused.
const KEEP: Duration = Duration::from_secs(24 * 3600);
/// How long a failed fetch is remembered, so a broken URL is not refetched
/// for every guide view.
const KEEP_FAILURE: Duration = Duration::from_secs(600);
/// Time allowed for one fetch, including redirects.
const FETCH_TIMEOUT: Duration = Duration::from_secs(10);
/// How long a request waits for one of the fetch slots.
const SLOT_WAIT: Duration = Duration::from_secs(10);

#[derive(Clone)]
struct Logo {
    body: Bytes,
    kind: &'static str,
}

struct Entry {
    at: Instant,
    logo: Option<Logo>,
}

/// Cached logos by URL, within [`CACHE_BYTES`] and [`CACHE_ENTRIES`], and
/// the fetch slots.
pub struct Logos {
    entries: std::sync::Mutex<(HashMap<String, Entry>, usize)>,
    fetches: tokio::sync::Semaphore,
    /// One client, so connections to a logo host are reused.
    client: Option<reqwest::Client>,
}

/// How the server names itself to logo, playlist and guide hosts; many
/// refuse requests without a User-Agent.
pub const USER_AGENT: &str = concat!("OpenVideoLibrary/", env!("CARGO_PKG_VERSION"));

impl Default for Logos {
    fn default() -> Self {
        Self {
            entries: std::sync::Mutex::new((HashMap::new(), 0)),
            fetches: tokio::sync::Semaphore::new(4),
            client: reqwest::Client::builder()
                .user_agent(USER_AGENT)
                .timeout(FETCH_TIMEOUT)
                .redirect(reqwest::redirect::Policy::limited(3))
                // A redirect target never learns the logo's address.
                .referer(false)
                .build()
                .inspect_err(
                    |error| tracing::warn!(%error, "logo client unavailable; logos will not load"),
                )
                .ok(),
        }
    }
}

impl Logos {
    /// A cached answer still fresh: `Some(None)` is a remembered failure.
    fn cached(&self, url: &str) -> Option<Option<Logo>> {
        let entries = self.entries.lock().expect("logo cache");
        let entry = entries.0.get(url)?;
        let keep = if entry.logo.is_some() {
            KEEP
        } else {
            KEEP_FAILURE
        };
        (entry.at.elapsed() < keep).then(|| entry.logo.clone())
    }
    fn store(&self, url: String, logo: Option<Logo>) {
        let mut guard = self.entries.lock().expect("logo cache");
        let (entries, bytes) = &mut *guard;
        // The address counts as well as the image.
        let size = |url: &str, e: &Entry| url.len() + e.logo.as_ref().map_or(0, |l| l.body.len());
        if let Some(old) = entries.remove(&url) {
            *bytes -= size(&url, &old);
        }
        let added = url.len() + logo.as_ref().map_or(0, |l| l.body.len());
        // Oldest first until the new entry fits.
        while !entries.is_empty()
            && (*bytes + added > CACHE_BYTES || entries.len() >= CACHE_ENTRIES)
        {
            let oldest = entries
                .iter()
                .min_by_key(|(_, e)| e.at)
                .map(|(k, _)| k.clone())
                .expect("non-empty");
            if let Some(old) = entries.remove(&oldest) {
                *bytes -= size(&oldest, &old);
            }
        }
        *bytes += added;
        entries.insert(
            url,
            Entry {
                at: Instant::now(),
                logo,
            },
        );
    }
}

/// The image type of `body` by its signature: PNG, JPEG, GIF or WebP. SVG
/// and anything else is refused, so a logo can never carry script.
pub fn image_kind(body: &[u8]) -> Option<&'static str> {
    if body.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else if body.starts_with(&[0xff, 0xd8, 0xff]) {
        Some("image/jpeg")
    } else if body.starts_with(b"GIF87a") || body.starts_with(b"GIF89a") {
        Some("image/gif")
    } else if body.len() >= 12 && &body[..4] == b"RIFF" && &body[8..12] == b"WEBP" {
        Some("image/webp")
    } else {
        None
    }
}

async fn fetch(client: Option<&reqwest::Client>, url: &str) -> Option<Logo> {
    let mut response = client?.get(url).send().await.ok()?;
    if !response.status().is_success() {
        return None;
    }
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.ok()? {
        if body.len() + chunk.len() > MAX_LOGO_BYTES {
            return None;
        }
        body.extend_from_slice(&chunk);
    }
    let kind = image_kind(&body)?;
    Some(Logo {
        // Copied, so the cache holds exactly the image and no spare capacity.
        body: Bytes::copy_from_slice(&body),
        kind,
    })
}

/// A channel's logo, for accounts that may watch Live TV.
pub async fn logo(
    State(app): State<Arc<App>>,
    Extension(u): Extension<User>,
    Path(id): Path<i64>,
) -> Result<Response> {
    let url = app
        .db
        .call(move |c| {
            if !crate::livetv::allowed(c, u)? {
                return Err(Error::new(403, "live TV not allowed"));
            }
            Ok(
                c.query_row("SELECT logo FROM ovl_channels WHERE id=?", [id], |r| {
                    r.get::<_, String>(0)
                })
                .optional()?,
            )
        })
        .await?
        .ok_or_else(|| Error::new(404, "channel not found"))?;
    // Only web addresses: a logo naming a local file is never read.
    if !crate::livetv::allowed_stream(&url) {
        return Err(Error::new(404, "channel has no logo"));
    }
    let logo = match app.logos.cached(&url) {
        Some(logo) => logo,
        None => {
            let _slot = tokio::time::timeout(SLOT_WAIT, app.logos.fetches.acquire())
                .await
                .map_err(|_| Error::new(503, "logo fetches busy"))?
                .map_err(|_| Error::new(503, "logo fetches busy"))?;
            // Another request may have fetched it while this one waited.
            match app.logos.cached(&url) {
                Some(logo) => logo,
                None => {
                    let logo = tokio::select! {
                        _ = app.cancel.cancelled() => return Err(Error::new(503, "server stopping")),
                        logo = fetch(app.logos.client.as_ref(), &url) => logo,
                    };
                    app.logos.store(url, logo.clone());
                    logo
                }
            }
        }
    };
    let logo = logo.ok_or_else(|| Error::new(502, "logo unavailable"))?;
    Ok(([(header::CONTENT_TYPE, logo.kind)], logo.body).into_response())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cache_stays_within_its_byte_and_entry_budgets() {
        let logos = Logos::default();
        let logo = |n: usize| {
            Some(Logo {
                body: Bytes::from(vec![0u8; n]),
                kind: "image/png",
            })
        };
        // 40 logos of 512 KiB is 20 MiB: the oldest go first.
        for n in 0..40 {
            logos.store(format!("u{n}"), logo(MAX_LOGO_BYTES));
        }
        {
            let guard = logos.entries.lock().unwrap();
            let (entries, bytes) = &*guard;
            assert!(
                *bytes <= CACHE_BYTES
                    && *bytes
                        == entries
                            .iter()
                            .map(|(k, e)| k.len() + e.logo.as_ref().map_or(0, |l| l.body.len()))
                            .sum::<usize>()
            );
            assert!(entries.contains_key("u39") && !entries.contains_key("u0"));
        }
        // Failures count their address and an entry.
        for n in 0..CACHE_ENTRIES + 10 {
            logos.store(format!("f{n}"), None);
        }
        assert_eq!(logos.entries.lock().unwrap().0.len(), CACHE_ENTRIES);
        // Replacing an entry does not double-count it.
        let logos = Logos::default();
        logos.store("same".into(), logo(1000));
        logos.store("same".into(), logo(10));
        assert_eq!(logos.entries.lock().unwrap().1, 10 + "same".len());
        assert!(logos.cached("same").unwrap().is_some());
        assert!(logos.cached("other").is_none());
    }
}
