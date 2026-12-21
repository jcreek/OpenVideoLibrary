use crate::{
    App, auth,
    error::{Error, Result},
};
use rusqlite::{OptionalExtension, params};
use std::io::Read;
use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant, UNIX_EPOCH},
};
use tokio::sync::mpsc;
use walkdir::WalkDir;
struct Found {
    path: String,
    title: String,
    series: String,
    season: i64,
    episode: i64,
    overview: String,
    mtime: i64,
    size: i64,
    rating: NfoRating,
    details: Details,
}
/// Most genres (and, the same, studios) kept for a title, and the longest
/// genre or studio name.
pub(crate) const MAX_GENRES: usize = 20;
pub(crate) const GENRE_CHARS: usize = 64;
/// A title's year and genres as the scan found them.
#[derive(Debug, PartialEq)]
enum Details {
    /// The NFO could not be read or parsed: what is stored stays, but a new
    /// title still gets the file name's year.
    Keep(Option<i64>),
    /// From the NFO (or the file name, for the year): an empty list clears,
    /// and `None` keeps what is stored (an episode that would take the
    /// list from its series' `tvshow.nfo`, when that cannot be read).
    Set {
        year: Option<i64>,
        genres: Option<Vec<String>>,
        studios: Option<Vec<String>>,
        /// Cast and crew in the NFO's order; not taken from a series.
        people: Option<Vec<Person>>,
    },
}
/// Most people kept for a title, and the longest name or role.
pub(crate) const MAX_PEOPLE: usize = 50;
pub(crate) const PERSON_CHARS: usize = 128;
/// One of a title's cast or crew, from its NFO.
#[derive(Debug, PartialEq, Clone)]
pub(crate) struct Person {
    /// "actor", "director" or "writer".
    pub kind: &'static str,
    pub name: String,
    /// An actor's part; empty if none or unusable.
    pub role: String,
}
/// Adds a person unless the list is full, the name is empty, too long or
/// holds hidden characters, or the same kind and name (ignoring ASCII case)
/// is there. A role that is too long or hidden is dropped, not the person.
fn add_person(people: &mut Vec<Person>, kind: &'static str, name: &str, role: &str) {
    let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
    let role = role.split_whitespace().collect::<Vec<_>>().join(" ");
    if name.is_empty()
        || name.chars().count() > PERSON_CHARS
        || name.chars().any(hidden)
        // Artists and cast and crew are kept apart, each to its own bound.
        || people
            .iter()
            .filter(|p| (p.kind == "artist") == (kind == "artist"))
            .count()
            >= MAX_PEOPLE
        || people
            .iter()
            .any(|p| p.kind == kind && p.name.eq_ignore_ascii_case(&name))
    {
        return;
    }
    let role = if role.chars().count() > PERSON_CHARS || role.chars().any(hidden) {
        String::new()
    } else {
        role
    };
    people.push(Person { kind, name, role });
}
/// Adds names from one NFO element's text: split at `/`, `|` or `;` (a
/// studio only at ` / `, as names such as `AC/DC` hold a slash), spaces
/// collapsed, at most [`GENRE_CHARS`] each and [`MAX_GENRES`] in all, with
/// no hidden characters and no repeats (ignoring ASCII case).
fn add_names(names: &mut Vec<String>, text: &str, slash: bool) {
    let parts: Vec<&str> = if slash {
        text.split(['/', '|', ';']).collect()
    } else {
        text.split(['|', ';'])
            .flat_map(|p| p.split(" / "))
            .collect()
    };
    for name in parts {
        let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
        if !name.is_empty()
            && name.chars().count() <= GENRE_CHARS
            && !name.chars().any(hidden)
            && names.len() < MAX_GENRES
            && !names.iter().any(|g| g.eq_ignore_ascii_case(&name))
        {
            names.push(name);
        }
    }
}
/// A year a title may have.
fn plausible_year(year: i64) -> Option<i64> {
    (1800..=2200).contains(&year).then_some(year)
}
/// The last "(YYYY)" in a file name, as in "Name (2001)".
fn file_year(stem: &str) -> Option<i64> {
    let bytes = stem.as_bytes();
    (0..bytes.len().saturating_sub(5)).rev().find_map(|i| {
        (bytes[i] == b'('
            && bytes[i + 5] == b')'
            && bytes[i + 1..i + 5].iter().all(u8::is_ascii_digit))
        .then(|| stem[i + 1..i + 5].parse().ok())
        .flatten()
        .and_then(plausible_year)
    })
}
/// `<year>` (or the year of `<premiered>`) and `<genre>` elements directly
/// under the NFO's root, read separately from the title and plot like the
/// rating. Broken or truncated XML keeps what is stored.
/// Characters a genre name may not hold: control characters and invisible
/// formatting (zero-width, direction overrides, byte-order marks).
fn hidden(c: char) -> bool {
    c.is_control()
        || matches!(c, '\u{ad}' | '\u{34f}' | '\u{115f}' | '\u{1160}' | '\u{17b4}' | '\u{17b5}' | '\u{180b}'..='\u{180f}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2064}' | '\u{2066}'..='\u{206f}' | '\u{3164}' | '\u{fe00}'..='\u{fe0f}' | '\u{feff}' | '\u{ffa0}' | '\u{fff9}'..='\u{fffb}' | '\u{e0000}'..='\u{e007f}')
}
fn nfo_details(data: &str, name_year: Option<i64>) -> Details {
    use quick_xml::{Reader, events::Event};
    let keep = Details::Keep(name_year);
    if data.trim().is_empty() {
        return keep;
    }
    let mut reader = Reader::from_str(data);
    let mut depth = 0usize;
    // The field being read (a child of the root, or of an `<actor>`), its
    // text so far, and its depth.
    let mut field: Option<(Vec<u8>, String)> = None;
    let mut field_depth = 2;
    // An `<actor>` being read: its name and role so far.
    let mut actor: Option<(String, String)> = None;
    let (mut year, mut premiered) = (None, None);
    let (mut genres, mut studios) = (Vec::<String>::new(), Vec::<String>::new());
    let mut people = Vec::<Person>::new();
    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) => {
                depth += 1;
                let name = e.name().as_ref().to_vec();
                if depth == 2
                    && matches!(
                        name.as_slice(),
                        b"year"
                            | b"premiered"
                            | b"genre"
                            | b"studio"
                            | b"director"
                            | b"credits"
                            | b"artist"
                    )
                {
                    field = Some((name, String::new()));
                    field_depth = 2;
                } else if depth == 2 && name.as_slice() == b"actor" {
                    actor = Some((String::new(), String::new()));
                } else if depth == 3
                    && actor.is_some()
                    && matches!(name.as_slice(), b"name" | b"role")
                {
                    field = Some((name, String::new()));
                    field_depth = 3;
                } else if depth > field_depth && field.is_some() {
                    // Markup inside a field: not a plain value.
                    field = None;
                }
            }
            Ok(Event::Empty(_)) if depth >= 2 => field = None,
            Ok(Event::Text(t)) => {
                if let Some((_, text)) = field.as_mut() {
                    match t.decode() {
                        Ok(value) => text.push_str(&value),
                        Err(_) => return keep,
                    }
                }
            }
            Ok(Event::CData(t)) => {
                if let Some((_, text)) = field.as_mut() {
                    match t.decode() {
                        Ok(value) => text.push_str(&value),
                        Err(_) => return keep,
                    }
                }
            }
            Ok(Event::GeneralRef(r)) => {
                if let Some((_, text)) = field.as_mut() {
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
                    match resolved {
                        Some(c) => text.push(c),
                        None => return keep,
                    }
                }
            }
            Ok(Event::End(_)) => {
                if depth == 3
                    && field_depth == 3
                    && let Some((name, text)) = field.take()
                    && let Some((actor_name, actor_role)) = actor.as_mut()
                {
                    // The first of each, as plain text.
                    let slot = if name.as_slice() == b"name" {
                        actor_name
                    } else {
                        actor_role
                    };
                    if slot.is_empty() {
                        *slot = text;
                    }
                } else if depth == 2
                    && let Some((name, role)) = actor.take()
                {
                    add_person(&mut people, "actor", &name, &role);
                } else if depth == 2
                    && let Some((name, text)) = field.take()
                {
                    let text = text.trim();
                    match name.as_slice() {
                        b"year" if year.is_none() => {
                            year = text.parse().ok().and_then(plausible_year);
                        }
                        b"premiered" if premiered.is_none() => {
                            premiered = text
                                .get(..4)
                                .and_then(|y| y.parse().ok())
                                .and_then(plausible_year);
                        }
                        b"genre" => add_names(&mut genres, text, true),
                        b"studio" => add_names(&mut studios, text, false),
                        b"director" | b"credits" | b"artist" => {
                            let kind = match name.as_slice() {
                                b"director" => "director",
                                b"artist" => "artist",
                                _ => "writer",
                            };
                            for person in text.split(['|', ';']).flat_map(|p| p.split(" / ")) {
                                add_person(&mut people, kind, person, "");
                            }
                        }
                        _ => {}
                    }
                }
                depth = depth.saturating_sub(1);
            }
            Ok(Event::Eof) if depth > 0 => return keep,
            Ok(Event::Eof) => break,
            Err(_) => return keep,
            _ => {}
        }
    }
    Details::Set {
        year: year.or(premiered).or(name_year),
        genres: Some(genres),
        studios: Some(studios),
        people: Some(people),
    }
}
/// Video file extensions a library indexes.
pub(crate) const VIDEO_EXTENSIONS: &[&str] = &["mkv", "mp4", "m4v", "avi", "mov", "ts", "webm"];
/// Stored for an NFO whose rating cannot be read. It has no age, so every
/// limited viewer is denied the title rather than it counting as unrated.
const UNREADABLE_RATING: &str = "Unrecognised";
/// What a sidecar NFO says about the official rating.
#[derive(Debug, PartialEq, Eq)]
enum NfoRating {
    /// No NFO, or one with no or an empty `<mpaa>`: an NFO rating is removed.
    Absent,
    /// A label to store, with its age read from the full text (a label over
    /// [`crate::ratings::MAX_LABEL`] characters is stored truncated).
    Label(String, Option<i64>),
    /// The NFO could not be read or parsed, or its label has control
    /// characters: an existing rating is kept, and an item with none gets
    /// [`UNREADABLE_RATING`] rather than failing open.
    Unknown,
}
/// The first `<mpaa>` element's text. Read separately from the title and
/// plot so that a repeated `<mpaa>` cannot break their import.
fn nfo_rating(data: &str) -> NfoRating {
    use quick_xml::{Reader, events::Event};
    let mut reader = Reader::from_str(data);
    if data.trim().is_empty() {
        // Empty, perhaps caught mid-write.
        return NfoRating::Unknown;
    }
    let mut inside = false;
    let mut depth = 0usize;
    let mut label = String::new();
    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) => {
                depth += 1;
                if e.name().as_ref() == b"mpaa" {
                    inside = true;
                }
            }
            Ok(Event::End(e)) if !(inside && e.name().as_ref() == b"mpaa") => {
                depth = depth.saturating_sub(1)
            }
            Ok(Event::Text(t)) if inside => match t.decode() {
                Ok(text) => label.push_str(&text),
                Err(_) => return NfoRating::Unknown,
            },
            Ok(Event::CData(t)) if inside => match t.decode() {
                Ok(text) => label.push_str(&text),
                Err(_) => return NfoRating::Unknown,
            },
            Ok(Event::GeneralRef(r)) if inside => {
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
                match resolved {
                    Some(c) => label.push(c),
                    None => return NfoRating::Unknown,
                }
            }
            Ok(Event::End(e)) if inside && e.name().as_ref() == b"mpaa" => {
                let label = label.trim();
                return if label.is_empty() {
                    NfoRating::Absent
                } else if label.chars().any(char::is_control) {
                    NfoRating::Unknown
                } else {
                    let stored: String = label.chars().take(crate::ratings::MAX_LABEL).collect();
                    NfoRating::Label(stored.trim_end().to_owned(), crate::ratings::age(label))
                };
            }
            // Elements left open: the file was cut short.
            Ok(Event::Eof) if depth > 0 || inside => return NfoRating::Unknown,
            Ok(Event::Eof) => return NfoRating::Absent,
            Err(_) => return NfoRating::Unknown,
            _ => {}
        }
    }
}
#[derive(Default, serde::Deserialize)]
#[serde(default)]
struct Nfo {
    title: String,
    plot: String,
}
/// What a series folder's `tvshow.nfo` says about genres and studios.
#[derive(Clone)]
enum Show {
    Lists {
        genres: Vec<String>,
        studios: Vec<String>,
    },
    Missing,
    /// Unreadable or broken: what is stored stays.
    Unreadable,
}
/// The genres and studios of the nearest `tvshow.nfo` among an episode's folder and its
/// two parents (a season folder, the series folder), inside the root.
fn show_lists(
    root: &Path,
    episode: &Path,
    shows: &mut std::collections::HashMap<PathBuf, Show>,
) -> Show {
    let mut dir = episode.parent();
    for _ in 0..3 {
        let Some(folder) = dir.filter(|d| d.starts_with(root)) else {
            break;
        };
        let show = shows
            .entry(folder.to_path_buf())
            .or_insert_with(|| {
                let nfo = folder.join("tvshow.nfo");
                match std::fs::symlink_metadata(&nfo).and_then(|_| read_nfo(&nfo)) {
                    Ok(data) => match nfo_details(&data, None) {
                        Details::Set {
                            genres: Some(genres),
                            studios: Some(studios),
                            ..
                        } => Show::Lists { genres, studios },
                        _ => Show::Unreadable,
                    },
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => Show::Missing,
                    Err(_) => Show::Unreadable,
                }
            })
            .clone();
        if !matches!(show, Show::Missing) {
            return show;
        }
        if folder == root {
            break;
        }
        dir = folder.parent();
    }
    Show::Missing
}
/// Reads a sidecar NFO through an anchored open that refuses every symlink, so
/// the handle stays inside the canonical library root even if the tree changes
/// after discovery. Only a regular file within the size limit is read.
fn read_nfo(path: &Path) -> std::io::Result<String> {
    let file = crate::media::open_registered_file(path)?;
    let metadata = file.metadata()?;
    if !metadata.is_file() || metadata.len() > 1 << 20 {
        return Err(std::io::Error::other("NFO is not a bounded regular file"));
    }
    let mut out = String::new();
    file.take((1 << 20) + 1).read_to_string(&mut out)?;
    if out.len() > 1 << 20 {
        return Err(std::io::Error::other("NFO exceeds limit"));
    }
    Ok(out)
}
/// Walks `start` (the whole root when `None`) for media under the canonical
/// library `root`. A start path that is gone, outside the root or reached
/// through a symlink yields nothing: a partial scan only adds and updates.
/// Work limits for one scan. A full scan gets its own; every path of one
/// watched reconcile shares one, so many changed paths cannot add up to more
/// work than a full scan may do.
pub(crate) struct Budget {
    /// Directory entries the walks may still visit.
    visits: usize,
    /// When walking must stop.
    deadline: Instant,
    /// Music tag probes still allowed.
    probes: usize,
    /// Picture EXIF reads still allowed.
    exif_reads: usize,
    /// When music tag probing must stop.
    metadata_deadline: Instant,
}
impl Budget {
    /// Whether no walking work is left.
    pub(crate) fn exhausted(&self) -> bool {
        self.visits == 0 || Instant::now() > self.deadline
    }
    pub(crate) fn new() -> Self {
        let now = Instant::now();
        Self {
            visits: 1_000_000,
            deadline: now + Duration::from_secs(1800),
            probes: 256,
            exif_reads: 4096,
            metadata_deadline: now + Duration::from_secs(60),
        }
    }
}
/// What a library holds, which decides the files a scan indexes and how
/// their names are read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Films and series.
    Video,
    /// Music tracks, with tags probed from the files.
    Music,
    /// Still pictures, titled by file name.
    Photo,
    /// Music videos: videos read like films, with their NFO's artists.
    MusicVideo,
}

/// Whether `path`, beneath `root`, passes through a folder or file a photo
/// library does not show: a hidden one, or a NAS system folder.
pub fn hidden_photo_path(root: &Path, path: &Path) -> bool {
    path.strip_prefix(root).is_ok_and(|relative| {
        relative.components().any(|c| {
            let name = c.as_os_str().to_string_lossy();
            name.starts_with('.')
                || [
                    "@eadir",
                    "#recycle",
                    "#snapshot",
                    "@recycle",
                    "$recycle.bin",
                    "system volume information",
                    "lost+found",
                ]
                .contains(&name.to_ascii_lowercase().as_str())
        })
    })
}

/// Picture files a photo library indexes.
pub const PHOTO_EXTENSIONS: &[&str] = &["jpg", "jpeg", "png", "webp", "gif"];

fn discover(
    root: &Path,
    start: Option<&Path>,
    kind: Kind,
    cancel: &tokio_util::sync::CancellationToken,
    tx: mpsc::Sender<Found>,
    visits: usize,
    deadline: Instant,
) -> Result<(usize, usize)> {
    if std::fs::canonicalize(root)? != root {
        return Err(Error::new(
            503,
            "registered library root is no longer canonical",
        ));
    }
    let start = match start {
        None => root,
        Some(start) => match std::fs::canonicalize(start) {
            Ok(real) if real == start && real.starts_with(root) => start,
            Ok(_) => return Ok((0, 0)),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok((0, 0)),
            Err(_) => return Err(Error::new(503, "library directory unavailable")),
        },
    };
    let episode = regex::Regex::new(r"(?i)^(.*?)s(\d{1,3})e(\d{1,4})").expect("episode expression");
    let mut visited = 0;
    let mut seen = 0;
    // Each folder's tvshow.nfo genres, read once a scan.
    let mut shows: std::collections::HashMap<PathBuf, Show> = std::collections::HashMap::new();
    for entry in WalkDir::new(start)
        .follow_links(false)
        .follow_root_links(false)
        .max_open(16)
    {
        if cancel.is_cancelled() {
            return Err(Error::new(499, "scan cancelled"));
        }
        visited += 1;
        if visited > visits || Instant::now() > deadline {
            return Err(Error::new(503, "scan work budget exceeded"));
        }
        let entry = match entry {
            Ok(entry) => entry,
            // A file removed between listing and inspection in a partial
            // scan is simply gone; a full scan treats any error as offline.
            Err(error)
                if start != root
                    && error
                        .io_error()
                        .is_some_and(|e| e.kind() == std::io::ErrorKind::NotFound) =>
            {
                continue;
            }
            Err(_) => return Err(Error::new(503, "library directory unavailable")),
        };
        if !entry.file_type().is_file() {
            continue;
        }
        let p = entry.path();
        let ext = p
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_lowercase();
        let extensions: &[&str] = match kind {
            Kind::Music => &["mp3", "m4a", "flac", "ogg", "opus", "wav"],
            Kind::Photo => PHOTO_EXTENSIONS,
            Kind::Video | Kind::MusicVideo => VIDEO_EXTENSIONS,
        };
        if !extensions.contains(&ext.as_str()) {
            continue;
        }
        // Photo folders hold hidden copies and caches: macOS `._` resource
        // files, `.thumbnails`, NAS folders such as Synology's `@eaDir`
        // thumbnails and `#recycle`, and Windows and disk system folders. None of them is a picture to show.
        if kind == Kind::Photo && hidden_photo_path(root, p) {
            continue;
        }
        let real = match std::fs::canonicalize(p) {
            Ok(real) => real,
            // Gone since it was listed: nothing to add in a partial scan.
            Err(error) if start != root && error.kind() == std::io::ErrorKind::NotFound => {
                continue;
            }
            Err(error) => return Err(error.into()),
        };
        if !real.starts_with(root) {
            continue;
        }
        let m = entry
            .metadata()
            .map_err(|_| Error::new(503, "media unavailable"))?;
        let stem = p.file_stem().unwrap_or_default().to_string_lossy();
        let mut title = stem.replace('.', " ");
        let mut series = String::new();
        let mut season = 0;
        let mut episode_num = 0;
        if kind == Kind::Video
            && let Some(c) = episode.captures(&stem)
        {
            series = c[1]
                .replace('.', " ")
                .trim_matches([' ', '-', '_'])
                .to_owned();
            season = c[2].parse().unwrap_or(0);
            episode_num = c[3].parse().unwrap_or(0);
        }
        let nfo = p.with_extension("nfo");
        let mut overview = String::new();
        let name_year = matches!(kind, Kind::Video | Kind::MusicVideo)
            .then(|| file_year(&stem))
            .flatten();
        // Pictures have no NFO: nothing is read beside them.
        let sidecar = if kind == Kind::Photo {
            Err(std::io::Error::from(std::io::ErrorKind::NotFound))
        } else {
            std::fs::symlink_metadata(&nfo).and_then(|_| read_nfo(&nfo))
        };
        let (rating, details) = match sidecar {
            Ok(data) => {
                if let Ok(n) = quick_xml::de::from_str::<Nfo>(&data) {
                    if !n.title.is_empty() {
                        title = n.title;
                    }
                    overview = n.plot;
                }
                (nfo_rating(&data), nfo_details(&data, name_year))
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => (
                NfoRating::Absent,
                Details::Set {
                    year: name_year,
                    genres: Some(Vec::new()),
                    studios: Some(Vec::new()),
                    people: Some(Vec::new()),
                },
            ),
            // Unreadable, a symlink, oversized or not a regular file.
            Err(_) => (NfoRating::Unknown, Details::Keep(name_year)),
        };
        // An episode whose own NFO names no genres, or no studios, takes
        // its series' for each; under an unreadable `tvshow.nfo`, each such
        // list keeps what is stored.
        let details = match details {
            Details::Set {
                year,
                genres: Some(genres),
                studios: Some(studios),
                people,
            } if (genres.is_empty() || studios.is_empty()) && !series.is_empty() => {
                let (from_genres, from_studios) = match show_lists(root, p, &mut shows) {
                    Show::Lists { genres, studios } => (Some(genres), Some(studios)),
                    Show::Missing => (Some(Vec::new()), Some(Vec::new())),
                    Show::Unreadable => (None, None),
                };
                let take = |own: Vec<String>, show: Option<Vec<String>>| {
                    if own.is_empty() { show } else { Some(own) }
                };
                Details::Set {
                    year,
                    genres: take(genres, from_genres),
                    studios: take(studios, from_studios),
                    people,
                }
            }
            other => other,
        };
        let mtime = m
            .modified()?
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
            .min(i64::MAX as u128) as i64;
        if tx
            .blocking_send(Found {
                path: p.to_string_lossy().into_owned(),
                title,
                series,
                season,
                episode: episode_num,
                overview,
                mtime,
                size: m.len().min(i64::MAX as u64) as i64,
                rating,
                details,
            })
            .is_err()
        {
            return Err(Error::new(499, "scan cancelled"));
        }
        seen += 1;
    }
    Ok((seen, visited))
}
/// Reconciles library `id`: all of `root`, or only `start` beneath it. Records
/// are added and updated, never removed. Only a full scan treats finding no
/// media as an unavailable root.
pub(crate) async fn library(
    app: &Arc<App>,
    id: i64,
    root: PathBuf,
    start: Option<PathBuf>,
    kind: Kind,
    budget: &mut Budget,
) -> Result<()> {
    let full = start.is_none();
    let (visits, deadline) = (budget.visits, budget.deadline);
    let (tx, mut rx) = mpsc::channel(16);
    let cancel = app.cancel.child_token();
    let producer_cancel = cancel.clone();
    let _guard = cancel.clone().drop_guard();
    let producer = tokio::task::spawn_blocking(move || {
        discover(
            &root,
            start.as_deref(),
            kind,
            &producer_cancel,
            tx,
            visits,
            deadline,
        )
    });
    let result:Result<()>=async{
        let metadata_deadline = budget.metadata_deadline;
        loop{let found=tokio::select!{_=cancel.cancelled()=>return Err(Error::new(499,"scan cancelled")),next=rx.recv()=>next};
            let Some(f)=found else{break;};
            let probe = if kind == Kind::Music && budget.probes > 0 && Instant::now() < metadata_deadline {
                let (path, mtime, size) = (f.path.clone(), f.mtime, f.size);
                let now = auth::now();
                // Skip current tags and recent failures of this file version.
                let indexed = app.db.call(move |c| Ok(c.query_row(
                    "SELECT EXISTS(SELECT 1 FROM media_files f JOIN ovl_music_tags t ON t.file_id=f.id
                      WHERE f.path=?1 AND t.mtime=?2 AND t.size=?3)
                     OR EXISTS(SELECT 1 FROM media_files f JOIN ovl_music_probe_failures p ON p.file_id=f.id
                      WHERE f.path=?1 AND p.mtime=?2 AND p.size=?3 AND p.retry_at>?4)",
                    rusqlite::params![path, mtime, size, now], |r| r.get::<_, bool>(0))?)).await?;
                if indexed { None } else {
                    let probe = crate::music::inspect(app, Path::new(&f.path)).await;
                    if !matches!(probe, crate::music::Probe::Busy) { budget.probes -= 1; }
                    // A cancelled scan's probe failure says nothing about the track.
                    if cancel.is_cancelled() { return Err(Error::new(499, "scan cancelled")); }
                    Some(probe)
                }
            } else { None };
            // A picture's year from its EXIF block, read once per version of
            // the file; otherwise what is stored stays.
            let mut f = f;
            // The year read from this version, when it was read.
            let mut exif_read: Option<Option<i64>> = None;
            if kind == Kind::Photo {
                f.details = Details::Keep(None);
                if budget.exif_reads > 0 && Instant::now() < metadata_deadline {
                    let (path, mtime, size) = (f.path.clone(), f.mtime, f.size);
                    // This version's year, if it was read: put back where an
                    // older build's scan removed it.
                    let read = app.db.call(move |c| Ok(c.query_row(
                        "SELECT e.year FROM media_files f JOIN ovl_photo_exif e ON e.file_id=f.id
                          WHERE f.path=?1 AND e.mtime=?2 AND e.size=?3",
                        rusqlite::params![path, mtime, size], |r| r.get::<_, Option<i64>>(0)).optional()?)).await?;
                    if let Some(year) = read {
                        f.details = Details::Keep(year);
                    } else {
                        budget.exif_reads -= 1;
                        let path = std::path::PathBuf::from(&f.path);
                        match crate::media::bounded_blocking(&app.tasks, Duration::from_secs(5), ("picture read timed out", "picture read failed"), move || crate::exif::read_year(&path)).await {
                            Ok(Ok(year)) => {
                                f.details = Details::Set { year, genres: Some(Vec::new()), studios: Some(Vec::new()), people: Some(Vec::new()) };
                                exif_read = Some(year);
                            }
                            // Lastingly unreadable (no permission, gone, or a
                            // symlink): this version is not read again.
                            Ok(Err(e)) if matches!(e.kind(), std::io::ErrorKind::PermissionDenied | std::io::ErrorKind::NotFound)
                                || e.raw_os_error() == Some(libc::ELOOP) => exif_read = Some(None),
                            // Anything else may pass (a NAS hiccup): no more
                            // reads this scan, and this picture is read later.
                            Ok(Err(_)) => budget.exif_reads = 0,
                            // A disk this slow gets no more reads this scan.
                            Err(_) => budget.exif_reads = 0,
                        }
                        if cancel.is_cancelled() { return Err(Error::new(499, "scan cancelled")); }
                    }
                }
            }
            let now = auth::now();
            app.db.call(move|c|{
                let tx=c.transaction()?;
                let known=tx.query_row("SELECT item_id,mtime,size FROM media_files WHERE path=?",[&f.path],|r|Ok((r.get::<_,i64>(0)?,r.get::<_,i64>(1)?,r.get::<_,i64>(2)?))).optional()?;
                let item=if let Some((item,mtime,size))=known{if mtime!=f.mtime||size!=f.size{tx.execute("UPDATE media_files SET mtime=?,size=? WHERE path=?",params![f.mtime,f.size,f.path])?;}item}
                else {tx.execute("INSERT INTO items(title,series,season,episode,overview) VALUES(?,?,?,?,?)",params![f.title,f.series,f.season,f.episode,f.overview])?;let item=tx.last_insert_rowid();tx.execute("INSERT INTO media_files(item_id,library_id,path,mtime,size) VALUES(?,?,?,?,?)",params![item,id,f.path,f.mtime,f.size])?;item};
                // The NFO's rating follows the NFO; a manual rating is kept.
                // A rating a constraint refuses is logged, never a reason to
                // stop the scan: SQLite undoes just that statement. Any other
                // error can end the transaction, so it still fails the file.
                let written=match &f.rating {
                    NfoRating::Label(label,age) => tx.execute("INSERT INTO ovl_item_ratings(item_id,label,age,source,nfo_label,nfo_age) VALUES(?1,?2,?3,'nfo',?2,?3) ON CONFLICT(item_id) DO UPDATE SET nfo_label=excluded.nfo_label,nfo_age=excluded.nfo_age,label=CASE WHEN source='nfo' THEN excluded.label ELSE label END,age=CASE WHEN source='nfo' THEN excluded.age ELSE age END WHERE nfo_label IS NOT excluded.nfo_label OR nfo_age IS NOT excluded.nfo_age OR (source='nfo' AND (label<>excluded.label OR age IS NOT excluded.age))",params![item,label,age]).map(|_|()),
                    NfoRating::Absent => tx.execute("DELETE FROM ovl_item_ratings WHERE item_id=? AND source='nfo'",[item]).and_then(|_|tx.execute("UPDATE ovl_item_ratings SET nfo_label=NULL,nfo_age=NULL WHERE item_id=? AND nfo_label IS NOT NULL",[item])).map(|_|()),
                    NfoRating::Unknown => tx.execute("INSERT INTO ovl_item_ratings(item_id,label,age,source,nfo_label,nfo_age) VALUES(?1,?2,NULL,'nfo',?2,NULL) ON CONFLICT(item_id) DO NOTHING",params![item,UNREADABLE_RATING]).map(|_|()),
                };
                match written {
                    Ok(()) => {}
                    Err(rusqlite::Error::SqliteFailure(e,_)) if e.code==rusqlite::ErrorCode::ConstraintViolation => tracing::warn!(path=%f.path,"NFO rating not stored; existing rating kept"),
                    Err(error) => return Err(error.into()),
                }
                // Year and genres follow the NFO (or the file name), written
                // only when they change: genres are compared as exact sets,
                // since the stored order folds only ASCII case.
                let year=match &f.details { Details::Set { year, .. } => Some(*year), Details::Keep(_) => None };
                if let Some(year)=year {
                    match year {
                        Some(year) => tx.execute("INSERT INTO ovl_item_details(item_id,year) VALUES(?,?) ON CONFLICT(item_id) DO UPDATE SET year=excluded.year WHERE year IS NOT excluded.year",params![item,year])?,
                        None => tx.execute("DELETE FROM ovl_item_details WHERE item_id=?",[item])?,
                    };
                }
                match &f.details {
                    Details::Set { genres, studios, people, .. } => {
                        if let Some(people) = people {
                            // Artists are kept in their own table.
                            let stored:Vec<String>=tx.prepare_cached("SELECT name FROM ovl_item_artists WHERE item_id=? ORDER BY position")?.query_map([item],|r|r.get(0))?.collect::<rusqlite::Result<_>>()?;
                            let artists:Vec<String>=people.iter().filter(|p|p.kind=="artist").map(|p|p.name.clone()).collect();
                            if stored!=artists {
                                tx.execute("DELETE FROM ovl_item_artists WHERE item_id=?",[item])?;
                                for (position,name) in artists.iter().enumerate() {
                                    tx.execute("INSERT INTO ovl_item_artists(item_id,position,name) VALUES(?,?,?)",params![item,position as i64,name])?;
                                }
                            }
                            let stored:Vec<(String,String,String)>=tx.prepare_cached("SELECT kind,name,role FROM ovl_item_people WHERE item_id=? ORDER BY position")?.query_map([item],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?)))?.collect::<rusqlite::Result<_>>()?;
                            let wanted:Vec<(String,String,String)>=people.iter().filter(|p|p.kind!="artist").map(|p|(p.kind.to_owned(),p.name.clone(),p.role.clone())).collect();
                            if stored!=wanted {
                                tx.execute("DELETE FROM ovl_item_people WHERE item_id=?",[item])?;
                                for (position,(kind,name,role)) in wanted.iter().enumerate() {
                                    tx.execute("INSERT INTO ovl_item_people(item_id,position,kind,name,role) VALUES(?,?,?,?,?)",params![item,position as i64,kind,name,role])?;
                                }
                            }
                        }
                        for (names, select, delete, insert) in [
                            (genres, "SELECT genre FROM ovl_item_genres WHERE item_id=?", "DELETE FROM ovl_item_genres WHERE item_id=?", "INSERT OR IGNORE INTO ovl_item_genres(item_id,genre) VALUES(?,?)"),
                            (studios, "SELECT studio FROM ovl_item_studios WHERE item_id=?", "DELETE FROM ovl_item_studios WHERE item_id=?", "INSERT OR IGNORE INTO ovl_item_studios(item_id,studio) VALUES(?,?)"),
                        ] {
                            let Some(names) = names else { continue };
                            let stored:std::collections::BTreeSet<String>=tx.prepare_cached(select)?.query_map([item],|r|r.get(0))?.collect::<rusqlite::Result<_>>()?;
                            let wanted:std::collections::BTreeSet<String>=names.iter().cloned().collect();
                            if stored!=wanted {
                                tx.execute(delete,[item])?;
                                for name in names { tx.execute(insert,params![item,name])?; }
                            }
                        }
                    }
                    // A title with no stored year and an unreadable NFO still
                    // gets its name's year.
                    Details::Keep(Some(year)) => { tx.execute("INSERT OR IGNORE INTO ovl_item_details(item_id,year) VALUES(?,?)",params![item,year])?; }
                    Details::Keep(_) => {}
                }
                if let Some(year) = exif_read {
                    tx.execute("INSERT INTO ovl_photo_exif(file_id,mtime,size,year) SELECT id,?2,?3,?4 FROM media_files WHERE path=?1
                                ON CONFLICT(file_id) DO UPDATE SET mtime=excluded.mtime,size=excluded.size,year=excluded.year",params![f.path,f.mtime,f.size,year])?;
                }
                match probe {
                    Some(crate::music::Probe::Tags(tags)) => crate::music::save(&tx, &f.path, f.mtime, f.size, tags)?,
                    Some(crate::music::Probe::Failed(delay)) => crate::music::save_failure(&tx, &f.path, f.mtime, f.size, now.saturating_add(delay.as_secs() as i64))?,
                    Some(crate::music::Probe::Busy | crate::music::Probe::Transient) | None => {}
                }
                tx.commit()?;Ok(())
            }).await?;
        }Ok(())
    }.await;
    if result.is_err() {
        cancel.cancel();
    }
    drop(rx);
    let walked = producer
        .await
        .map_err(|_| Error::new(500, "scan worker failed"))?;
    if walked
        .as_ref()
        .is_err_and(|error| error.1 == "scan work budget exceeded")
    {
        budget.visits = 0;
    }
    // A finished walk is charged to the budget whatever the consumer did.
    if let Ok((_, visited)) = &walked {
        budget.visits = budget.visits.saturating_sub(*visited);
    }
    // A failed consumer cancels the walk, which then reports "scan
    // cancelled": the consumer's own error is the cause.
    result?;
    let (seen, _) = walked?;
    if full && seen == 0 {
        let count = app
            .db
            .call(move |c| {
                Ok(c.query_row(
                    "SELECT count(*) FROM media_files WHERE library_id=?",
                    [id],
                    |r| r.get::<_, i64>(0),
                )?)
            })
            .await?;
        if count > 0 {
            return Err(Error::new(
                503,
                "empty library root; existing records preserved",
            ));
        }
    }
    Ok(())
}
/// Scans a whole library and records whether it was reachable. Returns
/// whether the scan completed.
pub(crate) async fn full_library(app: &Arc<App>, id: i64, root: PathBuf, kind: Kind) -> bool {
    let result = library(app, id, root, None, kind, &mut Budget::new()).await;
    let offline = result.is_err();
    // A scan stopped by shutdown says nothing about the root: keep the
    // stored state rather than showing the library offline.
    let cancelled = result.is_err() && app.cancel.is_cancelled();
    if let Err(e) = result {
        tracing::warn!(library=id,error=%e,"scan incomplete; records preserved");
    }
    if cancelled {
        return false;
    }
    let _ = app
        .db
        .call(move |c| {
            c.execute(
                "UPDATE libraries SET offline=? WHERE id=?",
                params![offline, id],
            )?;
            Ok(())
        })
        .await;
    !offline
}

/// Registered libraries: id, canonical root and kind.
pub(crate) async fn libraries(app: &App) -> Result<Vec<(i64, PathBuf, Kind)>> {
    app.db
        .call(|c| {
            let mut s = c.prepare("SELECT id,path,EXISTS(SELECT 1 FROM ovl_music_libraries m WHERE m.library_id=l.id),EXISTS(SELECT 1 FROM ovl_photo_libraries p WHERE p.library_id=l.id),EXISTS(SELECT 1 FROM ovl_musicvideo_libraries v WHERE v.library_id=l.id) FROM libraries l ORDER BY id")?;
            Ok(s.query_map([], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    PathBuf::from(r.get::<_, String>(1)?),
                    if r.get::<_, bool>(2)? {
                        Kind::Music
                    } else if r.get::<_, bool>(3)? {
                        Kind::Photo
                    } else if r.get::<_, bool>(4)? {
                        Kind::MusicVideo
                    } else {
                        Kind::Video
                    },
                ))
            })?
            .collect::<std::result::Result<Vec<_>, _>>()?)
        })
        .await
}

/// Which libraries a scan covers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    /// Every library: a scan an administrator asked for.
    All,
    /// The libraries in scheduled scans: an interval or daily scan.
    Scheduled,
    /// One library, which must exist.
    One(i64),
}

/// Starts a scan of every library.
pub async fn start(app: Arc<App>) -> Result<()> {
    start_scope(app, Scope::All).await
}

/// Starts a scan of the libraries in `scope`, unless one is running (409).
pub async fn start_scope(app: Arc<App>, scope: Scope) -> Result<()> {
    if let Scope::One(id) = scope {
        let known: bool = app
            .db
            .call(move |c| {
                Ok(c.query_row(
                    "SELECT EXISTS(SELECT 1 FROM libraries WHERE id=?)",
                    [id],
                    |r| r.get(0),
                )?)
            })
            .await?;
        if !known {
            return Err(Error::new(404, "library not found"));
        }
    }
    // Libraries out of scheduled scans. Each is still scanned if the
    // watcher has left work to it (`scan_owed`, read as the scan reaches it).
    let skipped: std::collections::HashSet<i64> = if scope == Scope::Scheduled {
        app.db
            .call(|c| {
                Ok(
                    c.prepare("SELECT library_id FROM ovl_library_settings WHERE scheduled=0")?
                        .query_map([], |r| r.get(0))?
                        .collect::<rusqlite::Result<_>>()?,
                )
            })
            .await?
    } else {
        Default::default()
    };
    let permit = app
        .scans
        .clone()
        .try_acquire_owned()
        .map_err(|_| Error::new(409, "scan already running"))?;
    let task_app = app.clone();
    app.tasks.spawn(async move {
        let app = task_app;
        let _permit = permit;
        let started = Instant::now();
        let mut scanned = 0usize;
        let libs = libraries(&app).await;
        if let Ok(libs) = libs {
            for (id, root, kind) in libs {
                if app.cancel.is_cancelled() {
                    break;
                }
                let owed = app.scan_owed.lock().unwrap().contains(&id);
                let wanted = match scope {
                    Scope::All => true,
                    Scope::Scheduled => owed || !skipped.contains(&id),
                    Scope::One(one) => id == one,
                };
                if wanted {
                    app.scan_owed.lock().unwrap().remove(&id);
                    scanned += 1;
                    // A scan that did not finish, of any scope, still owes
                    // the work: the library keeps its mark.
                    if !full_library(&app, id, root, kind).await && owed {
                        app.scan_owed.lock().unwrap().insert(id);
                    }
                }
            }
        }
        // The library scan task's last run: a one-library scan is not it.
        if !matches!(scope, Scope::One(_)) {
            app.last_scan
                .store(auth::now(), std::sync::atomic::Ordering::Relaxed);
        }
        tracing::info!(
            ?scope,
            libraries = scanned,
            elapsed_ms = started.elapsed().as_millis() as u64,
            finished_at = auth::now(),
            "scan finished"
        );
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{Details, NfoRating, file_year, nfo_details, nfo_rating};

    #[tokio::test]
    async fn a_scan_stopped_by_shutdown_leaves_the_library_online() {
        let root = tempfile::TempDir::new().unwrap();
        let media = std::fs::canonicalize(root.path()).unwrap().join("media");
        std::fs::create_dir_all(&media).unwrap();
        std::fs::write(media.join("Alpha.mkv"), b"film").unwrap();
        let app = crate::App::open(crate::Config {
            data: root.path().join("data"),
            listen: "127.0.0.1:0".into(),
            web: root.path().join("web"),
            secure_cookies: false,
            max_streams: 2,
            transcode_bytes: 16 << 20,
            min_free_bytes: 1 << 20,
            scan_interval: std::time::Duration::from_secs(3600),
            stream_idle: std::time::Duration::from_secs(5),
            watch: None,
            recordings: None,
            max_recordings: 2,
            recording_keep: None,
        })
        .unwrap();
        let path = media.to_string_lossy().into_owned();
        let id = app
            .db
            .call(move |c| {
                c.execute(
                    "INSERT INTO libraries(name,path,kind,offline) VALUES('A',?,'movie',0)",
                    [path],
                )?;
                Ok(c.last_insert_rowid())
            })
            .await
            .unwrap();
        let offline = async || {
            app.db
                .call(move |c| {
                    Ok(
                        c.query_row("SELECT offline FROM libraries WHERE id=?", [id], |r| {
                            r.get::<_, bool>(0)
                        })?,
                    )
                })
                .await
                .unwrap()
        };
        // A root that is really gone is recorded as offline, and back, online.
        let away = root.path().join("away");
        std::fs::rename(&media, &away).unwrap();
        assert!(!super::full_library(&app, id, media.clone(), super::Kind::Video).await);
        assert!(offline().await);
        std::fs::rename(&away, &media).unwrap();
        assert!(super::full_library(&app, id, media.clone(), super::Kind::Video).await);
        assert!(!offline().await);
        // A scan stopped by shutdown leaves that state alone, even with the
        // root gone.
        std::fs::rename(&media, &away).unwrap();
        app.cancel.cancel();
        assert!(!super::full_library(&app, id, media, super::Kind::Video).await);
        assert!(
            !offline().await,
            "a cancelled scan marked the library offline"
        );
    }

    #[test]
    fn artists_and_cast_each_keep_their_own_bound() {
        let actors: String = (0..60)
            .map(|n| format!("<actor><name>Actor {n}</name></actor>"))
            .collect();
        let artists: String = (0..60)
            .map(|n| format!("<artist>Band {n}</artist>"))
            .collect();
        let nfo = format!("<musicvideo>{artists}{actors}</musicvideo>");
        let Details::Set {
            people: Some(people),
            ..
        } = nfo_details(&nfo, None)
        else {
            panic!("not read");
        };
        let count = |kind: &str| people.iter().filter(|p| p.kind == kind).count();
        assert_eq!(
            (count("artist"), count("actor")),
            (super::MAX_PEOPLE, super::MAX_PEOPLE)
        );
        assert_eq!(people[0].name, "Band 0");
        assert!(people.iter().any(|p| p.name == "Actor 49"));
    }

    #[test]
    fn nfo_cast_and_crew_keep_order_and_are_bounded() {
        let people = |nfo: &str| match nfo_details(nfo, None) {
            Details::Set {
                people: Some(people),
                ..
            } => people
                .into_iter()
                .map(|p| format!("{}:{}:{}", p.kind, p.name, p.role))
                .collect::<Vec<_>>(),
            other => panic!("{other:?}"),
        };
        assert_eq!(
            people(
                "<movie><actor><name>Ann  Lee</name><role>Hero</role><thumb>x.jpg</thumb><order>0</order></actor>\
                 <director>Dee Rector / Co Director</director><actor><role>Only a role</role></actor>\
                 <credits>Wri Ter</credits><actor><name>ann lee</name><role>Twin</role></actor>\
                 <actor><name>Bo</name></actor><director>Ann Lee</director></movie>"
            ),
            [
                "actor:Ann Lee:Hero",
                "director:Dee Rector:",
                "director:Co Director:",
                "writer:Wri Ter:",
                "actor:Bo:",
                "director:Ann Lee:",
            ]
        );
        // Not below the root's children; no markup in a name; hidden or
        // overlong names dropped, an overlong role dropped alone.
        assert!(people("<movie><set><actor><name>X</name></actor></set></movie>").is_empty());
        assert!(people("<movie><actor><name>A<b>B</b></name></actor></movie>").is_empty());
        assert!(people("<movie><actor><name>A\u{202e}B</name></actor></movie>").is_empty());
        let long = "x".repeat(129);
        assert!(people(&format!("<movie><director>{long}</director></movie>")).is_empty());
        assert_eq!(
            people(&format!(
                "<movie><actor><name>Cy</name><role>{long}</role></actor></movie>"
            )),
            ["actor:Cy:"]
        );
        let many: String = (0..80)
            .map(|i| format!("<actor><name>P{i}</name></actor>"))
            .collect();
        assert_eq!(
            people(&format!("<movie>{many}</movie>")).len(),
            super::MAX_PEOPLE
        );
        // Broken XML keeps what is stored.
        assert_eq!(
            nfo_details("<movie><actor><name>Ann</name>", None),
            Details::Keep(None)
        );
    }

    #[test]
    fn nfo_studios_split_only_at_spaced_slashes_and_are_bounded() {
        let studios = |nfo: &str| match nfo_details(nfo, None) {
            Details::Set {
                studios: Some(studios),
                ..
            } => studios,
            other => panic!("{other:?}"),
        };
        assert_eq!(
            studios(
                "<movie><studio>Studio A / Studio B</studio><studio>AC/DC Films|Other;studio a</studio></movie>"
            ),
            ["Studio A", "Studio B", "AC/DC Films", "Other"]
        );
        // Only direct children of the root; no markup, hidden characters or
        // overlong names; at most twenty.
        assert!(studios("<movie><set><studio>Nope</studio></set></movie>").is_empty());
        assert!(studios("<movie><studio>A<b/>B</studio></movie>").is_empty());
        assert!(studios("<movie><studio>A\u{200b}B</studio></movie>").is_empty());
        assert!(
            studios(&format!(
                "<movie><studio>{}</studio></movie>",
                "x".repeat(65)
            ))
            .is_empty()
        );
        let many: String = (0..30).map(|i| format!("<studio>S{i}</studio>")).collect();
        assert_eq!(
            studios(&format!("<movie>{many}</movie>")).len(),
            super::MAX_GENRES
        );
        // Genres still split at any slash.
        match nfo_details("<movie><genre>Sci/Fi</genre></movie>", None) {
            Details::Set {
                genres: Some(genres),
                ..
            } => assert_eq!(genres, ["Sci", "Fi"]),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn nfo_years_and_genres_are_bounded_and_fail_closed() {
        let set = |year: Option<i64>, genres: &[&str]| Details::Set {
            year,
            genres: Some(genres.iter().map(|g| (*g).to_owned()).collect()),
            studios: Some(Vec::new()),
            people: Some(Vec::new()),
        };
        assert_eq!(
            nfo_details(
                "<movie><year>1999</year><genre>Science Fiction</genre><genre>Action / Thriller</genre><genre>action</genre></movie>",
                None
            ),
            set(Some(1999), &["Science Fiction", "Action", "Thriller"])
        );
        // Premiered gives the year when <year> is missing or implausible; the
        // file name's year is last.
        assert_eq!(
            nfo_details(
                "<movie><premiered>2004-05-06</premiered></movie>",
                Some(2001)
            ),
            set(Some(2004), &[])
        );
        assert_eq!(
            nfo_details("<movie><year>12</year></movie>", Some(2001)),
            set(Some(2001), &[])
        );
        assert_eq!(
            nfo_details("<movie><title>x</title></movie>", None),
            set(None, &[])
        );
        // Only direct children of the root count.
        assert_eq!(
            nfo_details(
                "<movie><actor><genre>Nope</genre><year>1950</year></actor><genre>Drama &amp; Crime</genre></movie>",
                None
            ),
            set(None, &["Drama & Crime"])
        );
        // Markup inside a field, control characters, overlong names.
        assert_eq!(
            nfo_details("<movie><genre>A<b>B</b></genre></movie>", None),
            set(None, &[])
        );
        assert_eq!(
            nfo_details("<movie><genre>Bad\u{7}</genre></movie>", None),
            set(None, &[])
        );
        let long = format!("<movie><genre>{}</genre></movie>", "x".repeat(65));
        assert_eq!(nfo_details(&long, None), set(None, &[]));
        let many: String = (0..30).map(|i| format!("<genre>G{i}</genre>")).collect();
        match nfo_details(&format!("<movie>{many}</movie>"), None) {
            Details::Set {
                genres: Some(genres),
                ..
            } => assert_eq!(genres.len(), super::MAX_GENRES),
            other => panic!("{other:?}"),
        }
        // Broken or cut-short XML keeps what is stored.
        assert_eq!(
            nfo_details("<movie><genre>Drama</genre>", Some(1995)),
            Details::Keep(Some(1995))
        );
        assert_eq!(
            nfo_details("<movie><genre>&bogus;</genre></movie>", None),
            Details::Keep(None)
        );
        assert_eq!(nfo_details("  ", None), Details::Keep(None));
        // Empty elements inside a field, and invisible formatting, are not
        // names.
        assert_eq!(
            nfo_details(
                "<movie><genre>A<br/>B</genre><genre>C</genre></movie>",
                None
            ),
            set(None, &["C"])
        );
        assert_eq!(
            nfo_details(
                "<movie><genre>Dr\u{200b}ama</genre><genre>\u{202e}x</genre></movie>",
                None
            ),
            set(None, &[])
        );
        // De-duplication folds ASCII case only, as the stored column does.
        assert_eq!(
            nfo_details(
                "<movie><genre>Éb</genre><genre>éb</genre><genre>DRAMA</genre><genre>drama</genre></movie>",
                None
            ),
            set(None, &["Éb", "éb", "DRAMA"])
        );
    }

    #[test]
    fn file_names_give_a_year_in_brackets() {
        assert_eq!(file_year("Heat (1995)"), Some(1995));
        assert_eq!(file_year("Heat (1995) - Director's Cut (2017)"), Some(2017));
        assert_eq!(file_year("Heat 1995"), None);
        assert_eq!(file_year("(12345)"), None);
        assert_eq!(file_year("Old (1066)"), None);
        assert_eq!(file_year("(1995)"), Some(1995));
    }

    #[test]
    fn nfo_ratings_fail_closed_on_bad_input() {
        let label = |l: &str| NfoRating::Label(l.into(), crate::ratings::age(l));
        assert_eq!(
            nfo_rating("<movie><mpaa>Rated R</mpaa></movie>"),
            label("Rated R")
        );
        assert_eq!(
            nfo_rating("<movie><mpaa>R &amp; up</mpaa></movie>"),
            label("R & up")
        );
        assert_eq!(
            nfo_rating("<movie><mpaa><![CDATA[PG-13]]></mpaa></movie>"),
            label("PG-13")
        );
        // The first of several wins.
        assert_eq!(
            nfo_rating("<movie><mpaa>G</mpaa><mpaa>R</mpaa></movie>"),
            label("G")
        );
        assert_eq!(
            nfo_rating("<movie><title>x</title></movie>"),
            NfoRating::Absent
        );
        assert_eq!(
            nfo_rating("<movie><mpaa> </mpaa></movie>"),
            NfoRating::Absent
        );
        // Labels that cannot be stored, and broken XML, keep what is there.
        assert_eq!(
            nfo_rating("<movie><mpaa>\0R</mpaa></movie>"),
            NfoRating::Unknown
        );
        // A long label is stored truncated, with its age read from the whole.
        assert_eq!(
            nfo_rating(
                "<movie><mpaa>Rated PG-13 for intense sequences of action violence</mpaa></movie>"
            ),
            NfoRating::Label("Rated PG-13 for intense sequence".into(), Some(13))
        );
        // Cut short, or empty: not a removal.
        for cut in ["<movie><mpaa>R", "<movie><title>x", "", "  \n"] {
            assert_eq!(nfo_rating(cut), NfoRating::Unknown, "{cut:?}");
        }
        assert_eq!(
            nfo_rating("https://example.invalid/movie/1"),
            NfoRating::Absent
        );
        assert_eq!(
            nfo_rating(&format!("<movie><mpaa>{}</mpaa></movie>", "x".repeat(33))),
            NfoRating::Label("x".repeat(32), None)
        );
        assert_eq!(
            nfo_rating("<movie><mpaa>&unknown;</mpaa></movie>"),
            NfoRating::Unknown
        );
        assert_eq!(nfo_rating("<movie><mpaa>R</movie>"), NfoRating::Unknown);
    }
}
