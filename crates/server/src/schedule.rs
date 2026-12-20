//! Administrator-set intervals for scheduled work. An override is stored in
//! `ovl_schedules`, held in memory and applied without a restart; without one
//! a task uses its default.
use crate::{
    App,
    auth::{self, User},
    error::{Error, Result},
};
use axum::{
    Extension, Json,
    extract::{Path, State},
};
use rusqlite::params;
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    path::Path as FsPath,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

/// The library scan, at most once a minute (as `OVL_SCAN_INTERVAL`) and at
/// least every 30 days.
pub const LIBRARY_SCAN: &str = "library-scan";
/// The Live TV guide refresh, at most hourly (tuners are checked hourly) and
/// at least every 30 days.
pub const LIVE_TV_REFRESH: &str = "live-tv-refresh";
const MONTH: u64 = 30 * 86400;

/// The intervals in effect, and a signal for schedulers to re-read them.
pub struct Schedules {
    scan: AtomicU64,
    scan_default: u64,
    livetv: AtomicU64,
    changed: tokio::sync::watch::Sender<()>,
}

impl Schedules {
    /// Defaults with any stored overrides applied. A database that cannot be
    /// read, or a value out of range, leaves the default in place.
    pub fn load(database: &FsPath, scan_default: Duration) -> Self {
        let schedules = Self {
            scan: AtomicU64::new(scan_default.as_secs()),
            scan_default: scan_default.as_secs(),
            livetv: AtomicU64::new(crate::livetv::REFRESH_INTERVAL.as_secs()),
            changed: tokio::sync::watch::Sender::new(()),
        };
        let stored = rusqlite::Connection::open_with_flags(
            database,
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )
        .and_then(|c| {
            c.prepare("SELECT name,interval_seconds FROM ovl_schedules")?
                .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))?
                .collect::<rusqlite::Result<Vec<_>>>()
        });
        match stored {
            Ok(stored) => {
                for (name, seconds) in stored {
                    if let Some(seconds) = u64::try_from(seconds).ok().filter(|s| {
                        schedules
                            .bounds(&name)
                            .is_some_and(|(min, max)| (min..=max).contains(s))
                    }) {
                        schedules.slot(&name).store(seconds, Ordering::Relaxed);
                    }
                }
            }
            Err(error) => tracing::warn!(%error, "stored schedules not read; using defaults"),
        }
        schedules
    }
    pub fn scan(&self) -> Duration {
        Duration::from_secs(self.scan.load(Ordering::Relaxed))
    }
    pub fn livetv(&self) -> Duration {
        Duration::from_secs(self.livetv.load(Ordering::Relaxed))
    }
    /// Wakes when an interval changes.
    pub fn subscribe(&self) -> tokio::sync::watch::Receiver<()> {
        self.changed.subscribe()
    }
    fn bounds(&self, name: &str) -> Option<(u64, u64)> {
        match name {
            LIBRARY_SCAN => Some((60, MONTH)),
            LIVE_TV_REFRESH => Some((3600, MONTH)),
            _ => None,
        }
    }
    fn default(&self, name: &str) -> u64 {
        match name {
            LIBRARY_SCAN => self.scan_default,
            _ => crate::livetv::REFRESH_INTERVAL.as_secs(),
        }
    }
    fn slot(&self, name: &str) -> &AtomicU64 {
        match name {
            LIBRARY_SCAN => &self.scan,
            _ => &self.livetv,
        }
    }
    /// A configurable task as the API reports it.
    pub fn describe(&self, name: &str) -> Value {
        let (min, max) = self.bounds(name).unwrap_or_default();
        json!({
            "name": name,
            "interval_seconds": self.slot(name).load(Ordering::Relaxed),
            "default_seconds": self.default(name),
            "min_seconds": min,
            "max_seconds": max,
        })
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Change {
    /// Seconds between runs; null returns to the default.
    interval_seconds: Option<u64>,
}

/// Sets or clears a task's interval, as an administrator.
pub async fn set(
    State(app): State<Arc<App>>,
    Extension(u): Extension<User>,
    Path(name): Path<String>,
    Json(change): Json<Change>,
) -> Result<Json<Value>> {
    auth::admin(u)?;
    let (min, max) = app
        .schedules
        .bounds(&name)
        .ok_or_else(|| Error::new(404, "no such scheduled task"))?;
    if let Some(seconds) = change.interval_seconds
        && !(min..=max).contains(&seconds)
    {
        return Err(Error::new(
            400,
            format!("interval must be between {min} and {max} seconds"),
        ));
    }
    let task = app.clone();
    let described = app
        .db
        .call(move |c| {
            let name = name.as_str();
            match change.interval_seconds {
                Some(seconds) => c.execute(
                    "INSERT INTO ovl_schedules(name,interval_seconds) VALUES(?,?) ON CONFLICT(name) DO UPDATE SET interval_seconds=excluded.interval_seconds",
                    params![name, seconds as i64],
                )?,
                None => c.execute("DELETE FROM ovl_schedules WHERE name=?", [name])?,
            };
            // Applied on the database thread, so concurrent changes take
            // effect in the order they were stored.
            let schedules = &task.schedules;
            schedules.slot(name).store(
                change.interval_seconds.unwrap_or(schedules.default(name)),
                Ordering::Relaxed,
            );
            schedules.changed.send_replace(());
            Ok(schedules.describe(name))
        })
        .await?;
    tracing::info!(task = %described["name"], interval = %described["interval_seconds"], by = u.id, "schedule changed");
    Ok(Json(described))
}
