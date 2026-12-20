//! Live TV: channel lists from M3U playlists and programme guides from XMLTV.
//!
//! Both are parsed from bounded input: at most [`MAX_SOURCE_BYTES`], with at
//! most [`MAX_CHANNELS`] channels and [`MAX_PROGRAMMES`] programmes kept.
//! Stream addresses are kept only for `http` and `https`, so a playlist
//! cannot point playback at local files or other FFmpeg protocols.

use std::collections::HashMap;

/// Largest playlist or guide read.
pub const MAX_SOURCE_BYTES: usize = 32 << 20;
/// Channels kept from one playlist.
pub const MAX_CHANNELS: usize = 5000;
/// Programmes kept from one guide.
pub const MAX_PROGRAMMES: usize = 200_000;
/// Longest kept text field, in characters.
const MAX_TEXT: usize = 1000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Channel {
    /// The guide's channel ID (`tvg-id`), or empty.
    pub guide_id: String,
    pub name: String,
    /// Channel number (`tvg-chno`), or empty.
    pub number: String,
    pub logo: String,
    pub group: String,
    pub url: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Programme {
    pub guide_id: String,
    /// Unix seconds.
    pub start: i64,
    pub stop: i64,
    pub title: String,
    pub description: String,
}

fn bounded(text: &str) -> String {
    text.trim().chars().take(MAX_TEXT).collect()
}

/// Whether `url` is an absolute `http` or `https` address.
pub fn allowed_stream(url: &str) -> bool {
    let lower = url.trim().to_ascii_lowercase();
    (lower.starts_with("http://") || lower.starts_with("https://"))
        && url.len() <= 4096
        && !url.chars().any(|c| c.is_control() || c.is_whitespace())
}

/// Reads `key="value"` attributes from an `#EXTINF` line.
fn attributes(line: &str) -> HashMap<String, String> {
    let mut out = HashMap::new();
    let mut rest = line;
    while let Some(eq) = rest.find("=\"") {
        let key = rest[..eq]
            .rsplit(|c: char| c.is_whitespace() || c == ',')
            .next()
            .unwrap_or("")
            .to_ascii_lowercase();
        let after = &rest[eq + 2..];
        let Some(end) = after.find('"') else { break };
        if !key.is_empty() {
            out.entry(key).or_insert_with(|| after[..end].to_owned());
        }
        rest = &after[end + 1..];
    }
    out
}

/// The display name after the last comma that is outside quotes.
fn display_name(line: &str) -> &str {
    let mut quoted = false;
    let mut last = None;
    for (i, c) in line.char_indices() {
        match c {
            '"' => quoted = !quoted,
            ',' if !quoted => last = Some(i),
            _ => {}
        }
    }
    last.map_or("", |i| &line[i + 1..])
}

/// Parses an extended M3U playlist. Entries without an allowed stream address
/// are skipped; parsing stops at [`MAX_CHANNELS`].
pub fn parse_m3u(text: &str) -> Vec<Channel> {
    let mut channels = Vec::new();
    let mut pending: Option<(HashMap<String, String>, String)> = None;
    for line in text.lines().map(str::trim) {
        if channels.len() >= MAX_CHANNELS {
            break;
        }
        if let Some(info) = line.strip_prefix("#EXTINF:") {
            pending = Some((attributes(info), display_name(info).trim().to_owned()));
        } else if line.is_empty() || line.starts_with('#') {
            continue;
        } else if let Some((attrs, name)) = pending.take() {
            if !allowed_stream(line) {
                continue;
            }
            let get = |key: &str| bounded(attrs.get(key).map_or("", String::as_str));
            let name = if name.is_empty() {
                get("tvg-name")
            } else {
                bounded(&name)
            };
            if name.is_empty() {
                continue;
            }
            channels.push(Channel {
                guide_id: get("tvg-id"),
                name,
                number: get("tvg-chno"),
                logo: get("tvg-logo"),
                group: get("group-title"),
                url: line.to_owned(),
            });
        }
    }
    channels
}

/// Parses an XMLTV timestamp such as `20261219183000 +0000` to Unix seconds.
/// A missing offset means UTC.
pub fn xmltv_time(value: &str) -> Option<i64> {
    let value = value.trim();
    let (stamp, offset) = match value.split_once(' ') {
        Some((stamp, offset)) => (stamp, offset.trim()),
        None => (value, "+0000"),
    };
    if stamp.len() < 12 || !stamp.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let num = |range: std::ops::Range<usize>| stamp.get(range)?.parse::<i64>().ok();
    let (year, month, day) = (num(0..4)?, num(4..6)?, num(6..8)?);
    let (hour, minute) = (num(8..10)?, num(10..12)?);
    let second = if stamp.len() >= 14 { num(12..14)? } else { 0 };
    if !(1..=12).contains(&month)
        || !(1..=31).contains(&day)
        || hour > 23
        || minute > 59
        || second > 60
    {
        return None;
    }
    let offset_seconds = {
        let bytes = offset.as_bytes();
        if bytes.len() != 5 || !matches!(bytes[0], b'+' | b'-') {
            return None;
        }
        let hours: i64 = offset[1..3].parse().ok()?;
        let minutes: i64 = offset[3..5].parse().ok()?;
        let total = hours * 3600 + minutes * 60;
        if bytes[0] == b'-' { -total } else { total }
    };
    // Days since the epoch for a proleptic Gregorian date.
    let (y, m) = if month <= 2 {
        (year - 1, month + 9)
    } else {
        (year, month - 3)
    };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * m + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    Some(days * 86_400 + hour * 3600 + minute * 60 + second - offset_seconds)
}

/// Appends text to the field being read, within the text bound.
fn append(current: &mut Option<Programme>, field: Option<&'static str>, text: &str) {
    if let (Some(p), Some(name)) = (current.as_mut(), field) {
        let target = if name == "title" {
            &mut p.title
        } else {
            &mut p.description
        };
        let room = MAX_TEXT.saturating_sub(target.chars().count());
        target.extend(text.chars().take(room));
    }
}

/// Assumed length of a channel's last programme when the guide gives no
/// `stop` and no later programme to end it.
const DEFAULT_PROGRAMME: i64 = 3600;

/// Parses an XMLTV guide. Programmes with no or bad `start`, no channel or no
/// title are skipped. A missing `stop` ends at the channel's next programme,
/// or after [`DEFAULT_PROGRAMME`]. Parsing stops at [`MAX_PROGRAMMES`].
/// External entities are never resolved. Malformed XML is an error, so a
/// broken download never replaces a good guide.
pub fn parse_xmltv(text: &str) -> std::result::Result<Vec<Programme>, String> {
    match parse_xmltv_partial(text) {
        (programmes, None) => Ok(programmes),
        (_, Some(error)) => Err(error),
    }
}

/// Parses as much of a guide as is well formed: the programmes complete
/// before any error, and the error. Feeds with one stray `&` are common, and
/// a new tuner is better off with the programmes before it.
pub fn parse_xmltv_partial(text: &str) -> (Vec<Programme>, Option<String>) {
    use quick_xml::{Reader, events::Event};
    let mut problem = None;
    // Text is trimmed per field at the end of each programme, not per
    // event, so spaces around entity references survive.
    let mut reader = Reader::from_str(text);
    let mut out = Vec::new();
    let mut current: Option<Programme> = None;
    let mut field: Option<&'static str> = None;
    // Unclosed elements at the end mean a truncated download.
    let mut depth = 0usize;
    loop {
        if out.len() >= MAX_PROGRAMMES {
            break;
        }
        let event = reader.read_event();
        match &event {
            Ok(Event::Start(_)) => depth += 1,
            Ok(Event::End(_)) => depth = depth.saturating_sub(1),
            _ => {}
        }
        match event {
            Ok(Event::Start(e)) => match e.name().as_ref() {
                b"programme" => {
                    let mut p = Programme {
                        guide_id: String::new(),
                        start: 0,
                        stop: 0,
                        title: String::new(),
                        description: String::new(),
                    };
                    let mut valid = true;
                    let mut started = false;
                    for attr in e.attributes().flatten() {
                        let value = attr
                            .unescape_value()
                            .map(|v| v.into_owned())
                            .unwrap_or_default();
                        match attr.key.as_ref() {
                            b"channel" => p.guide_id = bounded(&value),
                            b"start" => match xmltv_time(&value) {
                                Some(t) => {
                                    p.start = t;
                                    started = true;
                                }
                                None => valid = false,
                            },
                            b"stop" => match xmltv_time(&value) {
                                Some(t) => p.stop = t,
                                None => valid = false,
                            },
                            _ => {}
                        }
                    }
                    current = (valid && started).then_some(p);
                }
                // The first title or description wins; guides may repeat
                // them per language.
                b"title" if current.as_ref().is_some_and(|p| p.title.is_empty()) => {
                    field = Some("title")
                }
                b"desc" if current.as_ref().is_some_and(|p| p.description.is_empty()) => {
                    field = Some("desc")
                }
                // Markup inside a title or description keeps its text.
                _ => {}
            },
            Ok(Event::Text(t)) => {
                if let Ok(text) = t.decode() {
                    append(&mut current, field, &text);
                }
            }
            Ok(Event::CData(t)) => {
                if let Ok(text) = t.decode() {
                    append(&mut current, field, &text);
                }
            }
            // Only the predefined and numeric references; other entities,
            // including any declared in a DOCTYPE, are dropped.
            Ok(Event::GeneralRef(r)) => {
                let resolved = match r.resolve_char_ref() {
                    Ok(Some(c)) => Some(c),
                    _ => match r.decode().as_deref() {
                        Ok("amp") => Some('&'),
                        Ok("lt") => Some('<'),
                        Ok("gt") => Some('>'),
                        Ok("quot") => Some('"'),
                        Ok("apos") => Some('\''),
                        _ => None,
                    },
                };
                if let Some(c) = resolved {
                    append(&mut current, field, c.encode_utf8(&mut [0; 4]));
                }
            }
            Ok(Event::End(e)) => match e.name().as_ref() {
                b"programme" => {
                    if let Some(mut p) = current.take()
                        && !p.guide_id.is_empty()
                        && {
                            p.title = p.title.trim().to_owned();
                            p.description = p.description.trim().to_owned();
                            !p.title.is_empty()
                        }
                        // A stop of 0 means none was given; it is filled below.
                        && (p.stop == 0 || p.stop > p.start)
                    {
                        out.push(p);
                    }
                    field = None;
                }
                b"title" | b"desc" => field = None,
                _ => {}
            },
            Ok(Event::Eof) if depth > 0 => {
                problem = Some("guide is not valid XML: truncated".to_owned());
                break;
            }
            Ok(Event::Eof) => break,
            Err(error) => {
                problem = Some(format!("guide is not valid XML: {error}"));
                break;
            }
            _ => {}
        }
    }
    out.sort_by(|a, b| (&a.guide_id, a.start).cmp(&(&b.guide_id, b.start)));
    for i in 0..out.len() {
        if out[i].stop == 0 {
            let next = out
                .get(i + 1)
                .filter(|n| n.guide_id == out[i].guide_id && n.start > out[i].start)
                .map(|n| n.start);
            out[i].stop = next.unwrap_or(out[i].start.saturating_add(DEFAULT_PROGRAMME));
        }
    }
    (out, problem)
}

use crate::{
    App,
    auth::{self, User, parse},
    error::{Error, Result},
};
use axum::{
    Extension, Json,
    body::Bytes,
    extract::{Path, Query, State},
    http::StatusCode,
};
use rusqlite::{OptionalExtension, params};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{sync::Arc, time::Duration};

/// Bound for loading one playlist or guide.
const SOURCE_TIMEOUT: Duration = Duration::from_secs(60);
/// How often every tuner's playlist and guide are reloaded.
pub const REFRESH_INTERVAL: Duration = Duration::from_secs(12 * 3600);
/// Programmes older than this are dropped at refresh.
const GUIDE_HISTORY: i64 = 6 * 3600;
/// Longest guide window one request may ask for.
const MAX_GUIDE_WINDOW: i64 = 48 * 3600;
/// Most programmes one guide request returns.
const MAX_GUIDE_ROWS: i64 = 5000;

/// Whether `u` may watch live TV: administrators, and viewers granted it who
/// do not hide unrated titles (live channels carry no ratings).
pub fn allowed(c: &rusqlite::Connection, u: User) -> Result<bool> {
    if u.admin {
        return Ok(true);
    }
    if u.unrated >= crate::ratings::UNRESTRICTED {
        return Ok(false);
    }
    Ok(c.query_row(
        "SELECT EXISTS(SELECT 1 FROM ovl_livetv_access WHERE user_id=?)",
        [u.id],
        |r| r.get(0),
    )?)
}

async fn require(app: &App, u: User) -> Result<()> {
    if app.db.call(move |c| allowed(c, u)).await? {
        Ok(())
    } else {
        Err(Error::new(403, "live TV not allowed"))
    }
}

/// Validates a source: an `http(s)` URL or an absolute local path.
fn valid_source(source: &str) -> bool {
    let source = source.trim();
    !source.is_empty()
        && source.len() <= 4096
        && (allowed_stream(source) || std::path::Path::new(source).is_absolute())
}

/// Loads a playlist or guide, bounded in size and time. A local source must
/// be a regular file outside the data directory.
async fn load(app: &App, source: &str) -> std::result::Result<String, String> {
    let bytes = if allowed_stream(source) {
        let client = reqwest::Client::builder()
            .user_agent(crate::logos::USER_AGENT)
            .timeout(SOURCE_TIMEOUT)
            .redirect(reqwest::redirect::Policy::limited(5))
            .build()
            .map_err(|e| e.to_string())?;
        let mut res = client
            .get(source)
            .send()
            .await
            .map_err(|_| "source unavailable".to_owned())?;
        if !res.status().is_success() {
            return Err(format!("source answered {}", res.status().as_u16()));
        }
        let mut out = Vec::new();
        while let Some(chunk) = res
            .chunk()
            .await
            .map_err(|_| "source download failed".to_owned())?
        {
            if out.len() + chunk.len() > MAX_SOURCE_BYTES {
                return Err("source too large".into());
            }
            out.extend_from_slice(&chunk);
        }
        out
    } else {
        let path = std::path::PathBuf::from(source);
        let data = app.config.data.clone();
        crate::media::bounded_blocking(
            &app.tasks,
            SOURCE_TIMEOUT,
            ("source read timed out", "source read failed"),
            move || {
                use std::io::Read;
                let real = std::fs::canonicalize(&path)?;
                if real.starts_with(&data) {
                    return Err(std::io::Error::other("source is inside the data directory"));
                }
                // Check before opening: opening a FIFO would block.
                if !std::fs::metadata(&real)?.is_file() {
                    return Err(std::io::Error::other("source is not a regular file"));
                }
                let mut options = std::fs::OpenOptions::new();
                options.read(true);
                #[cfg(unix)]
                {
                    use std::os::unix::fs::OpenOptionsExt;
                    options.custom_flags(libc::O_NONBLOCK);
                }
                let file = options.open(&real)?;
                let metadata = file.metadata()?;
                if !metadata.is_file() || metadata.len() > MAX_SOURCE_BYTES as u64 {
                    return Err(std::io::Error::other(
                        "source is not a bounded regular file",
                    ));
                }
                let mut out = Vec::new();
                file.take(MAX_SOURCE_BYTES as u64 + 1)
                    .read_to_end(&mut out)?;
                Ok(out)
            },
        )
        .await
        .map_err(|e| e.1)?
        .map_err(|e| e.to_string())?
    };
    String::from_utf8(bytes).map_err(|_| "source is not UTF-8 text".into())
}

/// Runs a parser on a blocking thread, so a large guide never stalls the
/// request executor.
async fn parse_off_executor<T: Send + 'static>(
    app: &App,
    parse: impl FnOnce() -> T + Send + 'static,
) -> Result<T> {
    crate::media::bounded_blocking(
        &app.tasks,
        SOURCE_TIMEOUT,
        ("source parsing timed out", "source parsing failed"),
        move || Ok::<_, std::io::Error>(parse()),
    )
    .await?
    .map_err(|e| Error::new(502, e.to_string()))
}

/// Reloads a tuner's channels and guide. Channels are replaced only when the
/// playlist loads, and programmes only when the guide loads, so an unreachable
/// source keeps the last good copy. Returns the channel and programme counts.
pub async fn refresh(app: &Arc<App>, id: i64) -> Result<(usize, usize)> {
    // One refresh at a time bounds the memory and blocking threads that
    // large sources take.
    let _slot = app
        .livetv_refresh
        .acquire()
        .await
        .map_err(|_| Error::new(503, "server stopping"))?;
    refresh_locked(app, id).await
}

/// Refreshes unless another refresh is running, for administrator requests.
async fn refresh_now(app: &Arc<App>, id: i64) -> Result<(usize, usize)> {
    let _slot = app
        .livetv_refresh
        .try_acquire()
        .map_err(|_| Error::new(429, "a tuner refresh is already running"))?;
    refresh_locked(app, id).await
}

/// A channel's identity across refreshes: its guide ID, or else its name,
/// with the occurrence number among channels sharing it. Reordering a
/// playlist, or a provider rotating tokens in addresses, keeps channel IDs and
/// so keeps open sessions.
fn channel_keys<'a>(channels: impl Iterator<Item = (&'a str, &'a str)>) -> Vec<(String, usize)> {
    let mut seen: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    channels
        .map(|(guide_id, name)| {
            let key = if guide_id.is_empty() {
                format!("name:{name}")
            } else {
                format!("id:{guide_id}")
            };
            let n = seen.entry(key.clone()).or_default();
            *n += 1;
            (key, *n)
        })
        .collect()
}

async fn refresh_locked(app: &Arc<App>, id: i64) -> Result<(usize, usize)> {
    let (playlist, guide, had_channels, had_programmes, others): (String, Option<String>, i64, i64, i64) = app
        .db
        .call(move |c| {
            c.query_row(
                "SELECT playlist,guide,(SELECT count(*) FROM ovl_channels WHERE tuner_id=t.id),(SELECT count(*) FROM ovl_programmes WHERE tuner_id=t.id AND stop>?2),(SELECT count(*) FROM ovl_channels WHERE tuner_id<>t.id) FROM ovl_tuners t WHERE id=?1",
                params![id, auth::now() - GUIDE_HISTORY],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
            )
            .optional()?
            .ok_or_else(|| Error::new(404, "tuner not found"))
        })
        .await?;
    let mut problems = Vec::new();
    let channels = match load(app, &playlist).await {
        Ok(text) => {
            let mut parsed = parse_off_executor(app, move || parse_m3u(&text)).await?;
            let room = MAX_CHANNELS.saturating_sub(others.max(0) as usize);
            if parsed.len() > room {
                parsed.truncate(room);
                problems.push(format!("playlist: channel limit of {MAX_CHANNELS} reached"));
            }
            // A source that answers with something else (a sign-in page, an
            // expiry notice) must not wipe a working tuner.
            if parsed.is_empty() && had_channels > 0 {
                problems.push("playlist: no channels found; kept the last copy".into());
                None
            } else {
                Some(parsed)
            }
        }
        Err(error) => {
            problems.push(format!("playlist: {error}"));
            None
        }
    };
    let programmes = match &guide {
        Some(guide) => match load(app, guide).await {
            Ok(text) => {
                let horizon = auth::now() - GUIDE_HISTORY;
                let (parsed, error, total) = parse_off_executor(app, move || {
                    let (all, error) = parse_xmltv_partial(&text);
                    let total = all.len();
                    let current = all
                        .into_iter()
                        .filter(|p| p.stop > horizon)
                        .collect::<Vec<_>>();
                    (current, error, total)
                })
                .await?;
                match error {
                    // A guide with current programmes keeps its last copy.
                    Some(error) if had_programmes > 0 => {
                        problems.push(format!("guide: {error}; kept the last copy"));
                        None
                    }
                    Some(error) if parsed.is_empty() => {
                        problems.push(format!("guide: {error}; no programmes found"));
                        Some(parsed)
                    }
                    // A new or expired guide keeps what parsed before the error.
                    Some(error) => {
                        problems.push(format!(
                            "guide: {error}; kept {} programmes before it",
                            parsed.len()
                        ));
                        Some(parsed)
                    }
                    // Junk with no programmes at all keeps the last copy; a
                    // valid guide that is merely all in the past replaces it.
                    None if total == 0 && had_programmes > 0 => {
                        problems.push("guide: no programmes found; kept the last copy".into());
                        None
                    }
                    None => Some(parsed),
                }
            }
            Err(error) => {
                problems.push(format!("guide: {error}"));
                None
            }
        },
        None => Some(Vec::new()),
    };
    let error = (!problems.is_empty()).then(|| problems.join("; "));
    app.db
        .call(move |c| {
            let tx = c.transaction()?;
            // Deleted while this refresh loaded its sources.
            if !tx.query_row("SELECT EXISTS(SELECT 1 FROM ovl_tuners WHERE id=?)", [id], |r| r.get::<_, bool>(0))? {
                return Err(Error::new(404, "tuner not found"));
            }
            if let Some(channels) = &channels {
                let mut keep = tx.prepare("SELECT id,guide_id,name FROM ovl_channels WHERE tuner_id=? ORDER BY position")?;
                let existing: Vec<(i64, String, String)> = keep
                    .query_map([id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
                    .collect::<rusqlite::Result<_>>()?;
                drop(keep);
                let mut by_key: std::collections::HashMap<(String, usize), i64> = channel_keys(
                    existing.iter().map(|(_, g, n)| (g.as_str(), n.as_str())),
                )
                .into_iter()
                .zip(existing.iter().map(|(channel, _, _)| *channel))
                .collect();
                // Free every position first, so reordering cannot collide.
                tx.execute("UPDATE ovl_channels SET position=-id WHERE tuner_id=?", [id])?;
                let keys = channel_keys(channels.iter().map(|c| (c.guide_id.as_str(), c.name.as_str())));
                for (position, (ch, key)) in channels.iter().zip(keys).enumerate() {
                    match by_key.remove(&key) {
                        Some(channel) => tx.execute(
                            "UPDATE ovl_channels SET position=?,guide_id=?,name=?,number=?,logo=?,grp=?,url=? WHERE id=?",
                            params![position as i64, ch.guide_id, ch.name, ch.number, ch.logo, ch.group, ch.url, channel],
                        )?,
                        None => tx.execute(
                            "INSERT INTO ovl_channels(tuner_id,position,guide_id,name,number,logo,grp,url) VALUES(?,?,?,?,?,?,?,?)",
                            params![id, position as i64, ch.guide_id, ch.name, ch.number, ch.logo, ch.group, ch.url],
                        )?,
                    };
                }
                for channel in by_key.into_values() {
                    tx.execute("DELETE FROM ovl_channels WHERE id=?", [channel])?;
                }
            }
            if programmes.is_some() {
                tx.execute("DELETE FROM ovl_programmes WHERE tuner_id=?", [id])?;
            } else {
                // A kept copy still loses programmes that have ended.
                tx.execute(
                    "DELETE FROM ovl_programmes WHERE tuner_id=? AND stop<=?",
                    params![id, auth::now() - GUIDE_HISTORY],
                )?;
            }
            if let Some(programmes) = &programmes {
                let mut insert = tx.prepare("INSERT INTO ovl_programmes(tuner_id,guide_id,start,stop,title,description) VALUES(?,?,?,?,?,?)")?;
                for p in programmes {
                    insert.execute(params![id, p.guide_id, p.start, p.stop, p.title, p.description])?;
                }
            }
            tx.execute(
                "UPDATE ovl_tuners SET refreshed=?,error=? WHERE id=?",
                params![auth::now(), error, id],
            )?;
            tx.commit()?;
            let count = |sql: &str| -> rusqlite::Result<i64> { c.query_row(sql, [id], |r| r.get(0)) };
            Ok((
                count("SELECT count(*) FROM ovl_channels WHERE tuner_id=?")? as usize,
                count("SELECT count(*) FROM ovl_programmes WHERE tuner_id=?")? as usize,
            ))
        })
        .await
}

/// How often tuners are checked for a due refresh.
const REFRESH_CHECK: Duration = Duration::from_secs(3600);

/// Refreshes every tuner not loaded within the refresh interval (by default
/// [`REFRESH_INTERVAL`]), checked shortly after startup, hourly, and when the
/// interval changes, so restarts never postpone it.
pub fn start(app: Arc<App>) {
    let task = app.clone();
    app.tasks.spawn(async move {
        let app = task;
        let mut wait = Duration::from_secs(30);
        let mut changed = app.schedules.subscribe();
        loop {
            tokio::select! {
                _ = app.cancel.cancelled() => break,
                _ = tokio::time::sleep(wait) => {}
                _ = changed.changed() => {}
            }
            wait = REFRESH_CHECK;
            // Daily: tuners not refreshed since the latest slot are due, and
            // the loop wakes at the next one.
            let due = match app.schedules.livetv_daily() {
                Some(minute) => {
                    let now = auth::now();
                    let Ok((previous, next)) = app
                        .db
                        .call(move |c| Ok(crate::schedule::slots(c, minute, now)?))
                        .await
                    else {
                        continue;
                    };
                    wait = wait.min(Duration::from_secs((next - now).max(1) as u64));
                    previous
                }
                None => auth::now() - app.schedules.livetv().as_secs() as i64,
            };
            let Ok(ids) = app
                .db
                .call(move |c| {
                    Ok(c.prepare("SELECT id FROM ovl_tuners WHERE refreshed IS NULL OR refreshed<? ORDER BY id")?
                        .query_map([due], |r| r.get::<_, i64>(0))?
                        .collect::<rusqlite::Result<Vec<_>>>()?)
                })
                .await
            else {
                continue;
            };
            for id in ids {
                let result = tokio::select! {
                    _ = app.cancel.cancelled() => return,
                    result = refresh(&app, id) => result,
                };
                if let Err(error) = result {
                    tracing::warn!(tuner = id, reason = %error.1, "live TV refresh failed");
                }
            }
        }
    });
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase", deny_unknown_fields)]
struct TunerBody {
    name: String,
    playlist: String,
    guide: Option<String>,
}

pub async fn tuners(
    State(app): State<Arc<App>>,
    Extension(u): Extension<User>,
) -> Result<Json<Value>> {
    auth::admin(u)?;
    Ok(Json(app.db.call(|c| {
        let mut s = c.prepare("SELECT t.id,t.name,t.playlist,t.guide,t.refreshed,t.error,
            (SELECT count(*) FROM ovl_channels WHERE tuner_id=t.id),(SELECT count(*) FROM ovl_programmes WHERE tuner_id=t.id)
            FROM ovl_tuners t ORDER BY t.id")?;
        let rows = s.query_map([], |r| Ok(json!({
            "id": r.get::<_, i64>(0)?, "name": r.get::<_, String>(1)?, "playlist": r.get::<_, String>(2)?,
            "guide": r.get::<_, Option<String>>(3)?, "refreshed": r.get::<_, Option<i64>>(4)?,
            "error": r.get::<_, Option<String>>(5)?, "channels": r.get::<_, i64>(6)?, "programmes": r.get::<_, i64>(7)?,
        })))?.collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(Value::Array(rows))
    }).await?))
}

pub async fn add_tuner(
    State(app): State<Arc<App>>,
    Extension(u): Extension<User>,
    body: Bytes,
) -> Result<(StatusCode, Json<Value>)> {
    auth::admin(u)?;
    let b: TunerBody = parse(&body)?;
    let name = b.name.trim().to_owned();
    let guide = b
        .guide
        .map(|g| g.trim().to_owned())
        .filter(|g| !g.is_empty());
    if name.is_empty()
        || name.chars().count() > 200
        || !valid_source(&b.playlist)
        || guide.as_deref().is_some_and(|g| !valid_source(g))
    {
        return Err(Error::new(
            400,
            "name, and an http(s) URL or absolute path for each source, required",
        ));
    }
    let playlist = b.playlist.trim().to_owned();
    let id = app
        .db
        .call(move |c| {
            if c.query_row("SELECT count(*) FROM ovl_tuners", [], |r| {
                r.get::<_, i64>(0)
            })? >= 50
            {
                return Err(Error::new(409, "tuner limit reached"));
            }
            c.execute(
                "INSERT INTO ovl_tuners(name,playlist,guide) VALUES(?,?,?)",
                params![name, playlist, guide],
            )?;
            Ok(c.last_insert_rowid())
        })
        .await?;
    // A tuner whose first load fails outright is not kept.
    let (channels, programmes) = match refresh(&app, id).await {
        Ok(counts) => counts,
        Err(error) => {
            let _ = app
                .db
                .call(move |c| Ok(c.execute("DELETE FROM ovl_tuners WHERE id=?", [id])?))
                .await;
            return Err(error);
        }
    };
    Ok((
        StatusCode::CREATED,
        Json(json!({"id": id, "channels": channels, "programmes": programmes})),
    ))
}

pub async fn refresh_tuner(
    State(app): State<Arc<App>>,
    Extension(u): Extension<User>,
    Path(id): Path<i64>,
) -> Result<Json<Value>> {
    auth::admin(u)?;
    let (channels, programmes) = refresh_now(&app, id).await?;
    let error: Option<String> = app
        .db
        .call(move |c| {
            Ok(
                c.query_row("SELECT error FROM ovl_tuners WHERE id=?", [id], |r| {
                    r.get(0)
                })?,
            )
        })
        .await?;
    Ok(Json(
        json!({"channels": channels, "programmes": programmes, "error": error}),
    ))
}

pub async fn delete_tuner(
    State(app): State<Arc<App>>,
    Extension(u): Extension<User>,
    Path(id): Path<i64>,
) -> Result<Json<Value>> {
    auth::admin(u)?;
    let removed = app
        .db
        .call(move |c| Ok(c.execute("DELETE FROM ovl_tuners WHERE id=?", [id])?))
        .await?;
    if removed == 0 {
        return Err(Error::new(404, "tuner not found"));
    }
    Ok(Json(json!({"ok": true})))
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase", deny_unknown_fields)]
struct AccessBody {
    allowed: bool,
}

pub async fn set_access(
    State(app): State<Arc<App>>,
    Extension(u): Extension<User>,
    Path(id): Path<i64>,
    body: Bytes,
) -> Result<Json<Value>> {
    auth::admin(u)?;
    let b: AccessBody = parse(&body)?;
    app.db
        .call(move |c| {
            let is_admin: bool = c
                .query_row("SELECT admin FROM users WHERE id=?", [id], |r| r.get(0))
                .optional()?
                .ok_or_else(|| Error::new(404, "account not found"))?;
            if is_admin {
                return Err(Error::new(400, "administrators always have live TV"));
            }
            if b.allowed {
                c.execute(
                    "INSERT OR IGNORE INTO ovl_livetv_access(user_id) VALUES(?)",
                    [id],
                )?;
            } else {
                c.execute("DELETE FROM ovl_livetv_access WHERE user_id=?", [id])?;
            }
            Ok(())
        })
        .await?;
    Ok(Json(json!({"ok": true})))
}

/// Channels with the programme on air now, if the guide has one.
pub async fn channels(
    State(app): State<Arc<App>>,
    Extension(u): Extension<User>,
) -> Result<Json<Value>> {
    require(&app, u).await?;
    let now = auth::now();
    Ok(Json(app.db.call(move |c| {
        let mut s = c.prepare("SELECT ch.id,ch.tuner_id,ch.name,ch.number,ch.logo,ch.grp,ch.guide_id,
            p.title,p.start,p.stop
            FROM ovl_channels ch
            LEFT JOIN ovl_programmes p ON p.rowid=(SELECT p2.rowid FROM ovl_programmes p2 WHERE p2.tuner_id=ch.tuner_id AND p2.guide_id=ch.guide_id AND ch.guide_id<>'' AND p2.stop>?1 AND p2.start<=?1 ORDER BY p2.start DESC LIMIT 1)
            ORDER BY ch.tuner_id,ch.position LIMIT 5000")?;
        let rows = s.query_map([now], |r| {
            let title: Option<String> = r.get(7)?;
            Ok(json!({
                "id": r.get::<_, i64>(0)?, "tuner_id": r.get::<_, i64>(1)?, "name": r.get::<_, String>(2)?,
                "number": r.get::<_, String>(3)?, "logo": r.get::<_, String>(4)?, "group": r.get::<_, String>(5)?,
                "guide_id": r.get::<_, String>(6)?,
                "now": match title { Some(title) => json!({"title": title, "start": r.get::<_, i64>(8)?, "stop": r.get::<_, i64>(9)?}), None => Value::Null },
            }))
        })?.collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(Value::Array(rows))
    }).await?))
}

#[derive(Deserialize)]
pub struct GuideQuery {
    channel: i64,
    start: Option<i64>,
    end: Option<i64>,
}

/// One channel's programmes overlapping `[start, end)`; by default the next
/// 24 hours.
pub async fn guide(
    State(app): State<Arc<App>>,
    Extension(u): Extension<User>,
    Query(q): Query<GuideQuery>,
) -> Result<Json<Value>> {
    require(&app, u).await?;
    let start = q.start.unwrap_or_else(auth::now);
    let end = match q.end {
        Some(end) => Some(end),
        None => start.checked_add(24 * 3600),
    };
    let window = end.and_then(|end| end.checked_sub(start));
    let Some(end) = end.filter(|_| window.is_some_and(|w| w > 0 && w <= MAX_GUIDE_WINDOW)) else {
        return Err(Error::new(
            400,
            "guide window must be positive and at most 48 hours",
        ));
    };
    Ok(Json(app.db.call(move |c| {
        let channel: Option<(i64, String)> = c
            .query_row("SELECT tuner_id,guide_id FROM ovl_channels WHERE id=?", [q.channel], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()?;
        let Some((tuner, guide_id)) = channel else { return Err(Error::new(404, "channel not found")) };
        if guide_id.is_empty() {
            return Ok(json!([]));
        }
        let mut s = c.prepare("SELECT start,stop,title,description FROM ovl_programmes
            WHERE tuner_id=? AND guide_id=? AND stop>? AND start<? ORDER BY start LIMIT ?")?;
        let rows = s.query_map(params![tuner, guide_id, start, end, MAX_GUIDE_ROWS], |r| Ok(json!({
            "start": r.get::<_, i64>(0)?, "stop": r.get::<_, i64>(1)?, "title": r.get::<_, String>(2)?, "description": r.get::<_, String>(3)?,
        })))?.collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(Value::Array(rows))
    }).await?))
}

/// A channel's stream address, for a viewer allowed live TV.
pub(crate) async fn stream_url(app: &App, u: User, channel: i64) -> Result<String> {
    app.db
        .call(move |c| {
            if !allowed(c, u)? {
                return Err(Error::new(404, "channel not found"));
            }
            c.query_row("SELECT url FROM ovl_channels WHERE id=?", [channel], |r| {
                r.get(0)
            })
            .optional()?
            .ok_or_else(|| Error::new(404, "channel not found"))
        })
        .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn m3u_keeps_named_http_channels_only() {
        let text = r#"#EXTM3U x-tvg-url="guide.xml"
#EXTINF:-1 tvg-id="one.example" tvg-chno="1" tvg-logo="http://logo/1.png" group-title="News, Weather",Channel One
http://streams.example/one.ts
#EXTINF:-1 tvg-id="file",Local File
file:///etc/passwd
#EXTINF:-1,Concat
concat:http://a|http://b
#EXTINF:-1 tvg-name="Fallback Name",
https://streams.example/two.m3u8
#EXTINF:-1,
https://streams.example/nameless
http://streams.example/orphan-without-extinf
"#;
        let channels = parse_m3u(text);
        assert_eq!(channels.len(), 2, "{channels:?}");
        assert_eq!(
            channels[0],
            Channel {
                guide_id: "one.example".into(),
                name: "Channel One".into(),
                number: "1".into(),
                logo: "http://logo/1.png".into(),
                group: "News, Weather".into(),
                url: "http://streams.example/one.ts".into(),
            }
        );
        assert_eq!(channels[1].name, "Fallback Name");
        assert!(!allowed_stream("http://a b"));
        assert!(!allowed_stream("rtmp://x"));
    }

    #[test]
    fn m3u_stops_at_the_channel_limit() {
        let mut text = String::from("#EXTM3U\n");
        for i in 0..MAX_CHANNELS + 10 {
            text.push_str(&format!("#EXTINF:-1,C{i}\nhttp://s/{i}\n"));
        }
        assert_eq!(parse_m3u(&text).len(), MAX_CHANNELS);
    }

    #[test]
    fn xmltv_times_respect_offsets() {
        assert_eq!(xmltv_time("19700101000000 +0000"), Some(0));
        assert_eq!(xmltv_time("20261219183000 +0000"), Some(1_797_705_000));
        assert_eq!(xmltv_time("20261219193000 +0100"), Some(1_797_705_000));
        assert_eq!(xmltv_time("20261219133000 -0500"), Some(1_797_705_000));
        assert_eq!(xmltv_time("202612191830"), Some(1_797_705_000));
        assert_eq!(xmltv_time("20240229120000"), Some(1_709_208_000));
        for bad in [
            "",
            "2026",
            "20261319183000",
            "20261219183000 0000",
            "2026121918x000",
        ] {
            assert_eq!(xmltv_time(bad), None, "{bad}");
        }
    }

    #[test]
    fn xmltv_keeps_valid_programmes_and_ignores_entities() {
        let text = r#"<?xml version="1.0"?>
<!DOCTYPE tv [<!ENTITY xxe SYSTEM "file:///etc/passwd">]>
<tv>
 <channel id="one.example"><display-name>One</display-name></channel>
 <programme channel="one.example" start="20261219180000 +0000" stop="20261219190000 +0000">
  <title lang="en">News &amp; Weather</title><title lang="fr">Infos</title>
  <desc>Evening bulletin</desc>
 </programme>
 <programme channel="one.example" start="bad" stop="20261219190000 +0000"><title>Bad</title></programme>
 <programme channel="one.example" start="20261219190000 +0000" stop="20261219180000 +0000"><title>Backwards</title></programme>
 <programme channel="" start="20261219190000 +0000" stop="20261219200000 +0000"><title>No channel</title></programme>
 <programme channel="one.example" start="20261219200000 +0000" stop="20261219210000 +0000"><title>&xxe;</title></programme>
</tv>"#;
        let programmes = parse_xmltv(text).unwrap();
        assert_eq!(programmes.len(), 1, "{programmes:?}");
        assert_eq!(programmes[0].title, "News & Weather");
        assert_eq!(programmes[0].description, "Evening bulletin");
        assert_eq!(programmes[0].stop - programmes[0].start, 3600);
    }

    #[test]
    fn xmltv_infers_missing_stops_and_keeps_marked_up_text() {
        let text = r#"<tv>
 <programme channel="a" start="20261219190000 +0000"><title>Second</title></programme>
 <programme channel="a" start="20261219180000 +0000"><title><![CDATA[First & best]]></title><desc>Part <i>one</i> only</desc></programme>
 <programme channel="b" start="20261219180000 +0000"><title>Last on b</title></programme>
 <programme channel="a" stop="20261219180000 +0000"><title>No start</title></programme>
</tv>"#;
        let programmes = parse_xmltv(text).unwrap();
        let summary: Vec<(&str, &str, i64)> = programmes
            .iter()
            .map(|p| (p.guide_id.as_str(), p.title.as_str(), p.stop - p.start))
            .collect();
        assert_eq!(
            summary,
            [
                ("a", "First & best", 3600),
                ("a", "Second", 3600),
                ("b", "Last on b", 3600)
            ]
        );
        assert_eq!(programmes[0].description, "Part one only");
        assert!(
            parse_xmltv("<tv><programme channel=\"a\" start=\"20261219180000\"><title>x</tv>")
                .is_err()
        );
        assert!(
            parse_xmltv("<html><body>Account expired</body></html>")
                .unwrap()
                .is_empty()
        );
    }
    #[test]
    fn a_stray_ampersand_keeps_the_programmes_before_it() {
        let text = "<tv><programme channel=\"a\" start=\"20261219180000 +0000\" stop=\"20261219190000 +0000\"><title>One</title></programme>\
                    <programme channel=\"a\" start=\"20261219190000 +0000\"><title>Fish & Chips</title></programme></tv>";
        let (programmes, error) = super::parse_xmltv_partial(text);
        assert_eq!(programmes.len(), 1);
        assert_eq!(programmes[0].title, "One");
        assert!(error.unwrap().contains("not valid XML"));
        assert!(super::parse_xmltv(text).is_err());
    }
}
