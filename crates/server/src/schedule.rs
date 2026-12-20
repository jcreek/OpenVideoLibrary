//! Administrator-set intervals for scheduled work. An override is stored in
//! `ovl_schedules`, held in memory and applied without a restart; without one
//! a task uses its default. A task may instead run daily at a time of day in
//! the server's local time zone (`ovl_schedule_times`), which takes
//! precedence over its interval while set.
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
        atomic::{AtomicBool, AtomicI64, AtomicU64, Ordering},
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
    /// Whether each interval is an administrator's override, even one equal
    /// to the default.
    scan_set: AtomicBool,
    livetv_set: AtomicBool,
    /// Minute of the day each task runs at, or -1 for its interval.
    scan_at: AtomicI64,
    livetv_at: AtomicI64,
    changed: tokio::sync::watch::Sender<()>,
}

/// Minutes in a day: a daily time is a minute in `0..DAY_MINUTES`.
const DAY_MINUTES: i64 = 1440;

/// The latest run time at or before `now` and the first after it for a task
/// run daily at `minute` past local midnight, as Unix times. Local time is
/// the system's (`TZ`), through SQLite. A time a clock change skips or
/// repeats runs once, at about that time.
pub fn slots(c: &rusqlite::Connection, minute: i64, now: i64) -> rusqlite::Result<(i64, i64)> {
    let time = format!("{:02}:{:02}", minute / 60, minute % 60);
    let (mut previous, mut next) = (i64::MIN, i64::MAX);
    for day in -2..=2 {
        let at: i64 = c.query_row(
            "SELECT unixepoch(date(?1,'unixepoch','localtime',?2)||' '||?3,'utc')",
            params![now, format!("{day:+} days"), time],
            |r| r.get(0),
        )?;
        if at <= now {
            previous = previous.max(at);
        } else {
            next = next.min(at);
        }
    }
    Ok((previous, next))
}

/// Which daily slots a task has run, so each passed slot runs once: a wake
/// that comes late (a busy tick, a resumed suspend) still runs it, and a
/// clock stepping back does not repeat it. Slots that passed before the time
/// was set, or before the server started, are not run late.
#[derive(Default)]
pub struct DailyRuns {
    minute: Option<i64>,
    ran: i64,
}

impl DailyRuns {
    /// With the task set to `minute` and `previous` the latest slot at or
    /// before now: whether to run now.
    pub fn due(&mut self, minute: i64, previous: i64) -> bool {
        if self.minute != Some(minute) {
            self.minute = Some(minute);
            self.ran = previous;
            return false;
        }
        if previous > self.ran {
            self.ran = previous;
            return true;
        }
        false
    }
    /// The task went back to its interval.
    pub fn clear(&mut self) {
        self.minute = None;
    }
}

/// "HH:MM" as a minute of the day.
fn parse_time(text: &str) -> Option<i64> {
    let (hours, minutes) = text.split_once(':')?;
    if hours.len() != 2
        || minutes.len() != 2
        || !text.bytes().all(|b| b.is_ascii_digit() || b == b':')
    {
        return None;
    }
    let (hours, minutes) = (hours.parse::<i64>().ok()?, minutes.parse::<i64>().ok()?);
    (hours < 24 && minutes < 60).then_some(hours * 60 + minutes)
}

impl Schedules {
    /// Defaults with any stored overrides applied. A database that cannot be
    /// read, or a value out of range, leaves the default in place.
    pub fn load(database: &FsPath, scan_default: Duration) -> Self {
        let schedules = Self {
            scan: AtomicU64::new(scan_default.as_secs()),
            scan_default: scan_default.as_secs(),
            livetv: AtomicU64::new(crate::livetv::REFRESH_INTERVAL.as_secs()),
            scan_set: AtomicBool::new(false),
            livetv_set: AtomicBool::new(false),
            scan_at: AtomicI64::new(-1),
            livetv_at: AtomicI64::new(-1),
            changed: tokio::sync::watch::Sender::new(()),
        };
        let stored = rusqlite::Connection::open_with_flags(
            database,
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )
        .and_then(|c| {
            // The database thread may be finishing startup writes.
            c.busy_timeout(Duration::from_secs(5))?;
            let intervals = c
                .prepare("SELECT name,interval_seconds FROM ovl_schedules")?
                .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            let times = c
                .prepare("SELECT name,minute FROM ovl_schedule_times")?
                .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            Ok((intervals, times))
        });
        match stored {
            Ok((stored, times)) => {
                for (name, minute) in times {
                    if schedules.bounds(&name).is_some() && (0..DAY_MINUTES).contains(&minute) {
                        schedules.at(&name).store(minute, Ordering::Relaxed);
                    } else {
                        tracing::warn!(task = %name, minute, "stored time of day ignored: unknown task or out of range");
                    }
                }
                for (name, seconds) in stored {
                    if let Some(seconds) = u64::try_from(seconds).ok().filter(|s| {
                        schedules
                            .bounds(&name)
                            .is_some_and(|(min, max)| (min..=max).contains(s))
                    }) {
                        schedules.slot(&name).store(seconds, Ordering::Relaxed);
                        schedules.set_flag(&name).store(true, Ordering::Relaxed);
                    } else {
                        tracing::warn!(task = %name, seconds, "stored schedule ignored: unknown task or out of range");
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
    /// The minute of the day the library scan runs at, if set.
    pub fn scan_daily(&self) -> Option<i64> {
        Some(self.scan_at.load(Ordering::Relaxed)).filter(|m| *m >= 0)
    }
    /// The minute of the day the Live TV refresh runs at, if set.
    pub fn livetv_daily(&self) -> Option<i64> {
        Some(self.livetv_at.load(Ordering::Relaxed)).filter(|m| *m >= 0)
    }
    fn at(&self, name: &str) -> &AtomicI64 {
        match name {
            LIBRARY_SCAN => &self.scan_at,
            _ => &self.livetv_at,
        }
    }
    /// The task's daily time, if set, as minutes past local midnight.
    pub fn daily(&self, name: &str) -> Option<i64> {
        self.bounds(name)?;
        Some(self.at(name).load(Ordering::Relaxed)).filter(|m| *m >= 0)
    }
    /// Wakes when an interval changes.
    pub fn subscribe(&self) -> tokio::sync::watch::Receiver<()> {
        self.changed.subscribe()
    }
    fn bounds(&self, name: &str) -> Option<(u64, u64)> {
        match name {
            // A configured default beyond a month stays allowed.
            LIBRARY_SCAN => Some((60, MONTH.max(self.scan_default.min(i64::MAX as u64)))),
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
    fn set_flag(&self, name: &str) -> &AtomicBool {
        match name {
            LIBRARY_SCAN => &self.scan_set,
            _ => &self.livetv_set,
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
            "overridden": self.set_flag(name).load(Ordering::Relaxed),
            "daily_at": self
                .daily(name)
                .map(|m| format!("{:02}:{:02}", m / 60, m % 60)),
        })
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Change {
    /// Seconds between runs; null returns to the default. Absent: unchanged.
    #[serde(default, deserialize_with = "present")]
    interval_seconds: Option<Option<u64>>,
    /// "HH:MM" in the server's local time to run daily instead; null returns
    /// to the interval. Absent: unchanged. At least one key is required, so
    /// an empty body never clears anything by accident.
    #[serde(default, deserialize_with = "present")]
    daily_at: Option<Option<String>>,
}
fn present<'de, D: serde::Deserializer<'de>, T: Deserialize<'de>>(
    d: D,
) -> std::result::Result<Option<Option<T>>, D::Error> {
    Option::<T>::deserialize(d).map(Some)
}

/// Sets or clears a task's interval, as an administrator.
pub async fn set(
    State(app): State<Arc<App>>,
    Extension(u): Extension<User>,
    Path(name): Path<String>,
    body: axum::body::Bytes,
) -> Result<Json<Value>> {
    auth::admin(u)?;
    let change: Change = auth::parse(&body)?;
    let (min, max) = app
        .schedules
        .bounds(&name)
        .ok_or_else(|| Error::new(404, "no such scheduled task"))?;
    if change.interval_seconds.is_none() && change.daily_at.is_none() {
        return Err(Error::new(400, "give interval_seconds or daily_at"));
    }
    let daily = match &change.daily_at {
        Some(Some(text)) => {
            Some(Some(parse_time(text).ok_or_else(|| {
                Error::new(400, "daily_at must be HH:MM, 00:00 to 23:59")
            })?))
        }
        Some(None) => Some(None),
        None => None,
    };
    if let Some(Some(seconds)) = change.interval_seconds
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
            let tx = c.transaction()?;
            match change.interval_seconds {
                Some(Some(seconds)) => tx.execute(
                    "INSERT INTO ovl_schedules(name,interval_seconds) VALUES(?,?) ON CONFLICT(name) DO UPDATE SET interval_seconds=excluded.interval_seconds",
                    params![name, seconds as i64],
                )?,
                Some(None) => tx.execute("DELETE FROM ovl_schedules WHERE name=?", [name])?,
                None => 0,
            };
            match daily {
                Some(Some(minute)) => tx.execute(
                    "INSERT INTO ovl_schedule_times(name,minute) VALUES(?,?) ON CONFLICT(name) DO UPDATE SET minute=excluded.minute",
                    params![name, minute],
                )?,
                Some(None) => tx.execute("DELETE FROM ovl_schedule_times WHERE name=?", [name])?,
                None => 0,
            };
            tx.commit()?;
            // Applied on the database thread, so concurrent changes take
            // effect in the order they were stored.
            let schedules = &task.schedules;
            if let Some(interval) = change.interval_seconds {
                schedules.slot(name).store(
                    interval.unwrap_or(schedules.default(name)),
                    Ordering::Relaxed,
                );
                schedules
                    .set_flag(name)
                    .store(interval.is_some(), Ordering::Relaxed);
            }
            if let Some(minute) = daily {
                schedules.at(name).store(minute.unwrap_or(-1), Ordering::Relaxed);
            }
            schedules.changed.send_replace(());
            Ok(schedules.describe(name))
        })
        .await?;
    tracing::info!(task = %described["name"], interval = %described["interval_seconds"], daily_at = %described["daily_at"], by = u.id, "schedule changed");
    Ok(Json(described))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Holds in any time zone: the slots are at the asked local time, the
    /// latest at or before now and the next after it, about a day apart.
    #[test]
    fn daily_slots_fall_at_the_local_time_around_now() {
        let c = rusqlite::Connection::open_in_memory().unwrap();
        let local = |at: i64| -> String {
            c.query_row(
                "SELECT strftime('%H:%M',?,'unixepoch','localtime')",
                [at],
                |r| r.get(0),
            )
            .unwrap()
        };
        let now = 1_797_000_000;
        for minute in [0, 1, 59, 60, 179, 750, 1380, 1439] {
            for now in [now, now + 1, now + 3600 * 7, now + 86_400 * 183] {
                let (previous, next) = slots(&c, minute, now).unwrap();
                let time = format!("{:02}:{:02}", minute / 60, minute % 60);
                assert!(previous <= now && now < next, "{minute} {now}");
                // A day apart, give or take a clock change.
                assert!(
                    (82_800..=90_000).contains(&(next - previous)),
                    "{minute} {now}"
                );
                assert_eq!(local(next), time, "{minute} {now}");
                assert_eq!(local(previous), time, "{minute} {now}");
            }
        }
        // Exactly at a slot, that slot is the latest and the next is a day on.
        let (at, _) = slots(&c, 750, now).unwrap();
        let (previous, next) = slots(&c, 750, at).unwrap();
        assert_eq!(previous, at);
        assert!(next > at);
    }

    #[test]
    fn each_passed_daily_slot_runs_once() {
        let day = 86_400;
        let mut runs = DailyRuns::default();
        // Set (or started) after today's slot: not run late.
        assert!(!runs.due(180, 1000));
        assert!(!runs.due(180, 1000));
        // The next slot passes; noticed late (a later wake): runs once.
        assert!(runs.due(180, 1000 + day));
        assert!(!runs.due(180, 1000 + day));
        // The clock steps back a day: nothing repeats; then the next day runs.
        assert!(!runs.due(180, 1000));
        assert!(!runs.due(180, 1000 + day));
        assert!(runs.due(180, 1000 + 2 * day));
        // Two slots missed (a long suspend): one run, not two.
        assert!(runs.due(180, 1000 + 4 * day));
        assert!(!runs.due(180, 1000 + 4 * day));
        // A new time starts afresh, without running at once.
        assert!(!runs.due(240, 4600 + 4 * day));
        assert!(runs.due(240, 4600 + 5 * day));
        // Back to the interval and then a time again: afresh.
        runs.clear();
        assert!(!runs.due(240, 4600 + 6 * day));
    }

    #[test]
    fn times_of_day_are_strict() {
        assert_eq!(parse_time("00:00"), Some(0));
        assert_eq!(parse_time("03:30"), Some(210));
        assert_eq!(parse_time("23:59"), Some(1439));
        for bad in [
            "24:00",
            "3:00",
            "03:60",
            "0300",
            "03:0",
            "+3:00",
            "03:-1",
            "",
            "03:00 ",
            "٠٣:٠٠",
        ] {
            assert_eq!(parse_time(bad), None, "{bad}");
        }
    }
}
