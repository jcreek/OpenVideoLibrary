use crate::{
    App,
    auth::User,
    error::{Error, Result},
    media,
};
use axum::{
    Extension, Json,
    extract::{Path, State},
};
use serde::Serialize;
use std::io::Read;
use std::{
    sync::{Arc, LazyLock},
    time::Duration,
};

const MAX_BYTES: usize = 128 * 1024;
const MAX_LINES: usize = 4096;
static STAMP: LazyLock<regex::Regex> = LazyLock::new(|| {
    regex::Regex::new(r"^\[([0-9]{1,3}):([0-5][0-9])(?:\.([0-9]{1,3}))?\]").unwrap()
});

/// A word stamp of enhanced LRC, `<mm:ss.xx>`, anywhere in a line.
static WORD_STAMP: LazyLock<regex::Regex> =
    LazyLock::new(|| regex::Regex::new(r"<([0-9]{1,3}):([0-5][0-9])(?:\.([0-9]{1,3}))?>").unwrap());

#[derive(Serialize)]
pub struct LyricLine {
    time_ms: Option<u64>,
    text: String,
    /// Enhanced LRC: each word from its own stamp, in order; their texts
    /// joined are `text`. Empty, and left out, for plain lines.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    words: Vec<LyricWord>,
}

#[derive(Serialize, Clone)]
pub struct LyricWord {
    time_ms: u64,
    text: String,
}

fn stamp_ms(c: &regex::Captures) -> u64 {
    let min: u64 = c[1].parse().unwrap();
    let sec: u64 = c[2].parse().unwrap();
    let fraction = c.get(3).map_or(0, |n| {
        n.as_str().parse::<u64>().unwrap() * 10_u64.pow(3 - n.len() as u32)
    });
    min * 60_000 + sec * 1000 + fraction
}

/// Word stamps read from one line at most; the rest of the line is cut.
const MAX_WORD_STAMPS: usize = 1024;

/// Splits an enhanced LRC line into its words and plain text, at most 512
/// characters of text; `None` when it has no word stamps. Text before the
/// first stamp belongs to the first word. A stamp followed only by spaces
/// (a word's end, as many tools write it) gives those spaces to the word
/// before it, and adds no word of its own.
fn words(text: &str) -> Option<(Vec<LyricWord>, String)> {
    let mut stamps = WORD_STAMP
        .captures_iter(text)
        // One more than the limit: it only marks where the last word ends.
        .take(MAX_WORD_STAMPS + 1)
        .peekable();
    let lead_end = stamps.peek()?.get(0).unwrap().start();
    let mut words: Vec<LyricWord> = Vec::new();
    let mut chars = 0;
    let mut first = true;
    let mut read = 0;
    while let Some(c) = stamps.next() {
        read += 1;
        if chars >= 512 || read > MAX_WORD_STAMPS {
            break;
        }
        let end = stamps
            .peek()
            .map_or(text.len(), |n| n.get(0).unwrap().start());
        let mut word = String::new();
        if first {
            word.push_str(&text[..lead_end]);
            first = false;
        }
        word.push_str(&text[c.get(0).unwrap().end()..end]);
        let word: String = word.chars().take(512 - chars).collect();
        chars += word.chars().count();
        if !word.trim().is_empty() {
            words.push(LyricWord {
                time_ms: stamp_ms(&c),
                text: word,
            });
        } else if let Some(last) = words.last_mut() {
            last.text.push_str(&word);
        }
    }
    if let Some(last) = words.last_mut() {
        last.text = last.text.trim_end().to_owned();
    }
    if let Some(first) = words.first_mut() {
        first.text = first.text.trim_start().to_owned();
    }
    let plain = words.iter().map(|w| w.text.as_str()).collect::<String>();
    Some((words, plain))
}

#[derive(Serialize)]
pub struct Lyrics {
    lines: Vec<LyricLine>,
}

fn parse(input: &str, timed: bool) -> Result<Lyrics> {
    let mut lines = Vec::new();
    let mut expanded_bytes = 0;
    let mut offset_ms = 0_i32;
    let input = input.trim_start_matches('\u{feff}');
    for line in input.lines().map(str::trim).filter(|l| !l.is_empty()) {
        let mut rest = line;
        let mut stamps = Vec::new();
        if timed {
            if let Some(value) = line
                .strip_prefix("[offset:")
                .and_then(|s| s.strip_suffix(']'))
            {
                if let Ok(value) = value.trim().parse::<i32>()
                    && value.unsigned_abs() <= 86_400_000
                {
                    offset_ms = value;
                }
                continue;
            }
            while let Some(c) = STAMP.captures(rest) {
                if stamps.len() + lines.len() >= MAX_LINES {
                    return Err(Error::new(422, "too many lyric lines"));
                }
                stamps.push(stamp_ms(&c));
                rest = &rest[c.get(0).unwrap().end()..];
            }
            if stamps.is_empty()
                && ["[ar:", "[ti:", "[al:", "[by:", "[offset:", "[length:"]
                    .iter()
                    .any(|prefix| line.starts_with(prefix))
            {
                continue;
            }
        }
        let text = rest.trim();
        if text.is_empty() {
            continue;
        }
        if lines.len() + stamps.len().max(1) > MAX_LINES {
            return Err(Error::new(422, "too many lyric lines"));
        }
        // Enhanced LRC: word stamps come out of the text. A line repeated
        // at several times keeps its text but not word times, which belong
        // to one of them.
        let (mut line_words, text) = match timed.then(|| words(text)).flatten() {
            Some((w, plain)) => {
                if stamps.is_empty()
                    && let Some(first) = w.first()
                {
                    stamps.push(first.time_ms);
                }
                (if stamps.len() == 1 { w } else { Vec::new() }, plain)
            }
            None => (Vec::new(), text.to_owned()),
        };
        if text.is_empty() {
            continue;
        }
        // Cap expanded text: one input line can have many timestamps.
        let text: String = text.chars().take(512).collect();
        expanded_bytes += line_words.iter().map(|w| w.text.len() + 16).sum::<usize>();
        expanded_bytes += text.len() * stamps.len().max(1);
        if expanded_bytes > MAX_BYTES {
            return Err(Error::new(422, "expanded lyrics exceed size limit"));
        }
        if stamps.is_empty() {
            lines.push(LyricLine {
                time_ms: None,
                text,
                words: Vec::new(),
            });
        } else {
            let words = std::mem::take(&mut line_words);
            lines.extend(stamps.into_iter().map(|time_ms| LyricLine {
                time_ms: Some(time_ms),
                text: text.clone(),
                words: words.clone(),
            }));
        }
    }
    // Apply the last valid global offset even when it follows the cues. A
    // positive LRC offset shows lyrics sooner, so it is subtracted.
    for line in &mut lines {
        if let Some(time) = &mut line.time_ms {
            *time = time.saturating_add_signed(-i64::from(offset_ms));
        }
        for word in &mut line.words {
            word.time_ms = word.time_ms.saturating_add_signed(-i64::from(offset_ms));
        }
    }
    lines.sort_by_key(|l| l.time_ms.unwrap_or(u64::MAX));
    Ok(Lyrics { lines })
}

fn read_lyrics(path: &std::path::Path) -> Result<Option<Lyrics>> {
    for extension in ["lrc", "txt"] {
        let Ok(file) = media::open_registered_file(&path.with_extension(extension)) else {
            continue;
        };
        let metadata = file.metadata()?;
        if !metadata.is_file() {
            continue;
        }
        if metadata.len() > MAX_BYTES as u64 {
            return Err(Error::new(422, "lyrics exceed size limit"));
        }
        let mut bytes = Vec::new();
        file.take((MAX_BYTES + 1) as u64).read_to_end(&mut bytes)?;
        if bytes.len() > MAX_BYTES {
            return Err(Error::new(422, "lyrics exceed size limit"));
        }
        let text =
            std::str::from_utf8(&bytes).map_err(|_| Error::new(422, "lyrics must be UTF-8"))?;
        return parse(text, extension == "lrc").map(Some);
    }
    Ok(None)
}

/// Vorbis/FLAC `LYRICS` or `UNSYNCEDLYRICS`, and FFmpeg's names for ID3 USLT
/// frames: `lyrics-<lang>` or `lyrics-<descriptor>-<lang>`.
fn lyrics_tag(key: &str) -> bool {
    key.eq_ignore_ascii_case("lyrics")
        || key.eq_ignore_ascii_case("unsyncedlyrics")
        || (key.len() > 7
            && key
                .get(..7)
                .is_some_and(|prefix| prefix.eq_ignore_ascii_case("lyrics-")))
}

pub async fn get(
    State(app): State<Arc<App>>,
    Extension(user): Extension<User>,
    Path(id): Path<i64>,
) -> Result<Json<Lyrics>> {
    let (path, root, _, kind) = media::locate_item(&app, user, id, true).await?;
    if kind != "music" {
        return Err(Error::new(404, "lyrics unavailable"));
    }
    let slot = app
        .inspection
        .clone()
        .try_acquire_owned()
        .map_err(|_| Error::new(429, "media inspection busy"))?;
    // Timeout or disconnect stops waiting, not the underlying filesystem I/O.
    let work = app.tasks.spawn_blocking(move || {
        let unavailable = |_| Error::new(404, "media unavailable");
        let real = std::path::PathBuf::from(path);
        if !real.starts_with(root) {
            return Err(Error::new(404, "media unavailable"));
        }
        let file = media::open_registered_file(&real).map_err(unavailable)?;
        if !file.metadata().map_err(unavailable)?.is_file() {
            return Err(Error::new(404, "media unavailable"));
        }
        let embedded = match real
            .extension()
            .and_then(|v| v.to_str())
            .map(str::to_ascii_lowercase)
            .as_deref()
        {
            Some("mp3") => Some("mp3"),
            Some("flac") => Some("flac"),
            Some("ogg" | "opus") => Some("ogg"),
            Some("m4a") => Some("mov"),
            _ => None,
        };
        let sidecar = read_lyrics(&real)?;
        Ok((sidecar, embedded, file, slot))
    });
    let (sidecar, embedded, file, slot) = tokio::time::timeout(Duration::from_secs(5), work)
        .await
        .map_err(|_| Error::new(504, "lyrics read timed out"))?
        .map_err(|_| Error::new(500, "lyrics worker failed"))??;
    let lyrics = if let Some(sidecar) = sidecar {
        sidecar
    } else if let Some(format) = embedded {
        // Content its extension's demuxer refuses (a mislabelled or damaged
        // file) has no lyrics to show, rather than an error.
        let data = match media::probe_lyrics(&app, file, slot, format).await {
            Err(e) if e.0 == axum::http::StatusCode::UNPROCESSABLE_ENTITY => {
                return Ok(Json(Lyrics { lines: Vec::new() }));
            }
            other => other?,
        };
        let info: serde_json::Value = serde_json::from_slice(&data)
            .map_err(|_| Error::new(503, "invalid lyrics probe response"))?;
        let tags = std::iter::once(&info["format"]["tags"]).chain(
            info["streams"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|s| s["codec_type"] == "audio")
                .map(|s| &s["tags"]),
        );
        let mut text = None;
        for group in tags.filter_map(serde_json::Value::as_object) {
            if let Some(value) = group.iter().find_map(|(key, value)| {
                lyrics_tag(key)
                    .then(|| value.as_str())
                    .flatten()
                    .filter(|s| !s.trim().is_empty())
            }) {
                text = Some(value);
                break;
            }
        }
        if let Some(text) = text {
            if text.len() > MAX_BYTES {
                return Err(Error::new(422, "lyrics exceed size limit"));
            }
            parse(text, true)?
        } else {
            Lyrics { lines: Vec::new() }
        }
    } else {
        Lyrics { lines: Vec::new() }
    };
    Ok(Json(lyrics))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_lyrics_keys_include_id3_uslt_names() {
        for key in [
            "lyrics",
            "LYRICS",
            "UnsyncedLyrics",
            "lyrics-eng",
            "LYRICS-ENG",
            "lyrics-Verse-eng",
        ] {
            assert!(lyrics_tag(key), "{key}");
        }
        for key in ["lyric", "lyrics-", "lyricist", "synced-lyrics", "title"] {
            assert!(!lyrics_tag(key), "{key}");
        }
    }

    #[test]
    fn lrc_offset_moves_all_cues_and_clamps_at_zero() {
        for (tag, first, second) in [("+500", 0, 1500), ("-500", 600, 2500)] {
            let input = format!(
                "[00:02]Second\n[00:00.10]First\n[offset:{tag}]\n[offset:999999999999]\nPlain"
            );
            let lyrics = parse(&input, true).unwrap();
            assert_eq!(
                lyrics
                    .lines
                    .iter()
                    .map(|line| line.time_ms)
                    .collect::<Vec<_>>(),
                vec![Some(first), Some(second), None]
            );
            assert_eq!(lyrics.lines[0].text, "First");
            assert_eq!(lyrics.lines[2].text, "Plain");
        }
        let plain = parse("[offset:+500]", false).unwrap();
        assert_eq!(plain.lines[0].time_ms, None);
        assert_eq!(plain.lines[0].text, "[offset:+500]");
    }

    #[test]
    fn enhanced_lrc_words_are_timed_and_left_out_of_the_text() {
        let input = "[00:01.00]<00:01.00>Hello <00:01.50>bright <00:02.00>world<00:02.40>\n\
                     <00:03.00>Only <00:03.20>words\n\
                     [00:05.00][00:09.00]<00:05.00>Twice <00:05.50>sung\n\
                     [00:07.00]Lead <00:07.30>in\n\
                     [offset:+100]";
        let lyrics = parse(input, true).unwrap();
        let summary: Vec<_> = lyrics
            .lines
            .iter()
            .map(|l| {
                (
                    l.time_ms,
                    l.text.as_str(),
                    l.words
                        .iter()
                        .map(|w| (w.time_ms, w.text.as_str()))
                        .collect::<Vec<_>>(),
                )
            })
            .collect();
        assert_eq!(
            summary,
            vec![
                (
                    Some(900),
                    "Hello bright world",
                    vec![(900, "Hello "), (1400, "bright "), (1900, "world")]
                ),
                (
                    Some(2900),
                    "Only words",
                    vec![(2900, "Only "), (3100, "words")]
                ),
                (Some(4900), "Twice sung", vec![]),
                (Some(6900), "Lead in", vec![(7200, "Lead in")]),
                (Some(8900), "Twice sung", vec![]),
            ]
        );
        // Plain text keeps angle brackets, and untimed text is untouched.
        let plain = parse("<00:01.00>Kept", false).unwrap();
        assert_eq!(plain.lines[0].text, "<00:01.00>Kept");
        assert!(plain.lines[0].words.is_empty());
        // Text is capped at 512 characters across words.
        let long = format!(
            "[00:01]<00:01>{}<00:02>{}",
            "a".repeat(400),
            "b".repeat(400)
        );
        let line = &parse(&long, true).unwrap().lines[0];
        assert_eq!(line.text.chars().count(), 512);
        assert_eq!(
            line.words
                .iter()
                .map(|w| w.text.chars().count())
                .sum::<usize>(),
            512
        );
        // A stamp at each word's end leaves the space with the word before.
        let ends = parse(
            "[00:01]<00:01.00>Hello<00:01.40> <00:01.50>world<00:02.00>",
            true,
        )
        .unwrap();
        assert_eq!(ends.lines[0].text, "Hello world");
        assert_eq!(
            ends.lines[0]
                .words
                .iter()
                .map(|w| (w.time_ms, w.text.as_str()))
                .collect::<Vec<_>>(),
            vec![(1000, "Hello "), (1500, "world")]
        );
        // At most 1024 word stamps are read from a line, and the rest of
        // the line is cut, stamps and all.
        let many = format!("[00:01]{}late", "<00:01>".repeat(1100));
        assert!(parse(&many, true).unwrap().lines.is_empty());
        let many = format!("[00:01]a{}late", "<00:01>".repeat(1100));
        let line = &parse(&many, true).unwrap().lines[0];
        assert_eq!((line.text.as_str(), line.words.len()), ("a", 1));
        let edge = format!("[00:01]{}<00:02>b<00:03>c", "<00:01>".repeat(1023));
        let line = &parse(&edge, true).unwrap().lines[0];
        assert_eq!(line.text, "b", "the 1024th stamp's word ends at the 1025th");
        // Stamps alone are no line.
        assert!(
            parse("[00:01]<00:01><00:02>", true)
                .unwrap()
                .lines
                .is_empty()
        );
    }
}
