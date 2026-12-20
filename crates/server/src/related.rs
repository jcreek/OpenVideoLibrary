//! Versions and extras of a film, found from its folder as Jellyfin names
//! them, without grouping files into one item: each stays an ordinary item
//! with its own progress, access and rating checks.
//!
//! In a movie library, a film in its own folder `Name (Year)/`:
//! - **versions** are files in that folder whose name is the folder's name,
//!   or the folder's name, `" - "` and a label (`Name (Year) - Director's
//!   Cut.mkv`). Flat folders of many films never group.
//! - **extras** are files directly inside one of the folder's extras
//!   subfolders, such as `Trailers/` or `Behind The Scenes/`, and files in
//!   the folder named with an extra's ending (`Name (Year)-trailer.mkv`) or
//!   named `trailer` or `sample`. A file that is a version by name stays one.
use crate::{App, auth::User, error::Result};
use axum::{
    Extension, Json,
    extract::{Path, State},
};
use rusqlite::params;
use serde_json::{Value, json};
use std::sync::Arc;

/// Extras subfolders, compared without case.
pub const EXTRAS_FOLDERS: &[&str] = &[
    "behind the scenes",
    "deleted scenes",
    "interviews",
    "scenes",
    "samples",
    "shorts",
    "featurettes",
    "clips",
    "other",
    "extras",
    "trailers",
];
/// Name endings that make a file in a film's folder an extra, compared
/// without case, with the extras folder each stands for and whether `.`,
/// `_` and a space may join it as well as `-`. As recalled from Jellyfin's
/// naming rules, not checked against its source: only trailers and samples
/// take the other separators.
const EXTRAS_SUFFIXES: &[(&str, &str, bool)] = &[
    ("trailer", "Trailers", true),
    ("sample", "Samples", true),
    ("scene", "Scenes", false),
    ("clip", "Clips", false),
    ("interview", "Interviews", false),
    ("behindthescenes", "Behind The Scenes", false),
    ("deleted", "Deleted Scenes", false),
    ("deletedscene", "Deleted Scenes", false),
    ("featurette", "Featurettes", false),
    ("short", "Shorts", false),
    ("other", "Other", false),
    ("extra", "Extras", false),
];
/// The extras folder a file name stands for, if any: a separator then one
/// of [`EXTRAS_SUFFIXES`] after something else, or exactly `trailer` or
/// `sample`.
fn suffix_extra(stem: &str) -> Option<&'static str> {
    let lower = stem.to_lowercase();
    match lower.as_str() {
        "trailer" => return Some("Trailers"),
        "sample" => return Some("Samples"),
        _ => {}
    }
    EXTRAS_SUFFIXES.iter().find_map(|(suffix, kind, any)| {
        let head = lower.strip_suffix(suffix)?;
        let before = if *any {
            head.strip_suffix(['-', '.', '_', ' '])?
        } else {
            head.strip_suffix('-')?
        };
        (!before.trim().is_empty()).then_some(*kind)
    })
}
/// Files read from one film's folder at most.
pub const FOLDER_FILES: i64 = 2000;

/// How a file in a film's folder relates to the film.
#[derive(Debug, PartialEq, Eq)]
pub enum Relation {
    /// A version, with its label ("" for the one named exactly as the folder).
    Version(String),
    /// An extra, with its folder's name as written.
    Extra(String),
}

/// Classifies `rest`, a file's path below the film's folder `folder`
/// (written with `/`), or `None` when it is neither a version nor an extra.
pub fn classify(folder: &str, rest: &str) -> Option<Relation> {
    let stem = |name: &str| -> String {
        match name.rsplit_once('.') {
            Some((stem, _)) if !stem.is_empty() => stem.to_owned(),
            _ => name.to_owned(),
        }
    };
    match rest.split_once('/') {
        None => {
            let stem = stem(rest);
            // A version by name stays one, whatever its name ends in.
            if stem == folder {
                Some(Relation::Version(String::new()))
            } else if let Some(label) = stem
                .strip_prefix(folder)
                .and_then(|label| label.strip_prefix(" - "))
                .map(str::trim)
                .filter(|label| !label.is_empty())
            {
                Some(Relation::Version(label.to_owned()))
            } else {
                suffix_extra(&stem).map(|kind| Relation::Extra(kind.to_owned()))
            }
        }
        Some((sub, name)) if !name.contains('/') && !name.is_empty() => EXTRAS_FOLDERS
            .contains(&sub.to_lowercase().as_str())
            .then(|| Relation::Extra(sub.to_owned())),
        Some(_) => None,
    }
}

/// The lookup of one film folder's files: those at most one folder deep below
/// the folder, in path order, that the caller may see. `+f.library_id` keeps
/// SQLite on the path index (a range) rather than the library index, which
/// would read every file of the library.
pub fn sql() -> String {
    format!(
        "SELECT i.id,f.library_id,i.title,i.series,i.season,i.episode,i.overview,coalesce(p.position,0),coalesce(p.watched,0),{},f.path AS file_path
         FROM media_files f JOIN items i ON i.id=f.item_id JOIN libraries l ON l.id=f.library_id
         LEFT JOIN progress p ON p.item_id=i.id AND p.user_id=?
         WHERE +f.library_id=? AND f.path>=? AND f.path<?||char(1114111)
         AND instr(substr(substr(f.path,?),instr(substr(f.path,?),?)+1),?)=0
         AND (? OR EXISTS(SELECT 1 FROM access a WHERE a.library_id=l.id AND a.user_id=?)) AND {}
         ORDER BY f.path LIMIT ?",
        crate::api::RATING_COLUMN,
        crate::ratings::clause("f.item_id")
    )
}

/// The versions and extras of an item the caller can see, each limited to
/// items the caller can see.
pub async fn related(
    State(app): State<Arc<App>>,
    Extension(u): Extension<User>,
    Path(id): Path<i64>,
) -> Result<Json<Value>> {
    let (path, root, library, kind) = crate::media::locate_item(&app, u, id, true).await?;
    let empty = || Json(json!({"versions": [], "extras": []}));
    if kind != "movie" {
        return Ok(empty());
    }
    let file = std::path::Path::new(&path);
    let (Some(dir), Some(folder)) = (
        file.parent(),
        file.parent()
            .and_then(|d| d.file_name())
            .map(|n| n.to_string_lossy().into_owned()),
    ) else {
        return Ok(empty());
    };
    // A loose file in the library's own folder is not in a film's folder.
    if dir == std::path::Path::new(&root) {
        return Ok(empty());
    }
    let separator = std::path::MAIN_SEPARATOR.to_string();
    let prefix = format!("{}{separator}", dir.to_string_lossy());
    // The film itself may be an extra or a file outside its own folder; only
    // a film that is a version of its folder has versions and extras.
    let own = path
        .get(prefix.len()..)
        .unwrap_or_default()
        .replace(&separator, "/");
    if !matches!(classify(&folder, &own), Some(Relation::Version(_))) {
        return Ok(empty());
    }
    let sep = separator.clone();
    let rows = app
        .db
        .call(move |c| {
            let [limit, unknown, unrated, _] = u.rating_args();
            let start = prefix.chars().count() as i64 + 1;
            let mut statement = c.prepare(&sql())?;
            let path_column = statement.column_index("file_path")?;
            Ok(statement
                .query_map(
                    params![
                        u.id,
                        library,
                        prefix,
                        prefix,
                        start,
                        start,
                        sep.clone(),
                        sep,
                        u.admin,
                        u.id,
                        limit,
                        unknown,
                        unrated,
                        limit,
                        FOLDER_FILES
                    ],
                    |r| Ok((crate::api::item_row(r)?, r.get::<_, String>(path_column)?)),
                )?
                .collect::<rusqlite::Result<Vec<_>>>()?)
        })
        .await?;
    let prefix_len = dir.to_string_lossy().len() + separator.len();
    let mut versions = Vec::new();
    let mut extras = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for (row, path) in rows {
        let item = row["id"].as_i64().unwrap_or_default();
        let Some(rest) = path.get(prefix_len..) else {
            continue;
        };
        match classify(&folder, &rest.replace(&separator, "/")) {
            Some(Relation::Version(label)) if seen.insert(item) => versions
                .push(json!({"id": item, "label": label, "current": item == id, "item": row})),
            Some(Relation::Extra(kind)) if seen.insert(item) => {
                extras.push(json!({"id": item, "kind": kind, "item": row}))
            }
            _ => {}
        }
    }
    if versions.len() < 2 {
        versions.clear();
    }
    // The version named as its folder first, then labels in order.
    versions.sort_by_key(|v| {
        let label = v["label"].as_str().unwrap_or_default().to_owned();
        (!label.is_empty(), label.to_lowercase(), label)
    });
    Ok(Json(json!({"versions": versions, "extras": extras})))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_and_extras_follow_the_folder() {
        let film = "Film (2020)";
        let v = |l: &str| Some(Relation::Version(l.into()));
        assert_eq!(classify(film, "Film (2020).mkv"), v(""));
        assert_eq!(
            classify(film, "Film (2020) - Director's Cut.mkv"),
            v("Director's Cut")
        );
        assert_eq!(classify(film, "Film (2020) - 4K HDR.mp4"), v("4K HDR"));
        // Not a version: another name, an empty label, or no separator.
        assert_eq!(classify(film, "Other.mkv"), None);
        assert_eq!(classify(film, "Film (2020) - .mkv"), None);
        assert_eq!(classify(film, "Film (2020) Extended.mkv"), None);
        assert_eq!(classify(film, "film (2020).mkv"), None);
        // Extras: one level inside a known folder, any case.
        assert_eq!(
            classify(film, "Trailers/Teaser.mp4"),
            Some(Relation::Extra("Trailers".into()))
        );
        assert_eq!(
            classify(film, "behind the scenes/Making of.mkv"),
            Some(Relation::Extra("behind the scenes".into()))
        );
        assert_eq!(classify(film, "Trailers/Deeper/Teaser.mp4"), None);
        assert_eq!(classify(film, "Posters/Teaser.mp4"), None);
        assert_eq!(classify(film, "Trailers/"), None);
        // Extras by name ending, beside the film.
        let e = |k: &str| Some(Relation::Extra(k.into()));
        assert_eq!(classify(film, "Film (2020)-trailer.mkv"), e("Trailers"));
        assert_eq!(classify(film, "Teaser.TRAILER.mp4"), e("Trailers"));
        assert_eq!(
            classify(film, "Making of-behindthescenes.mkv"),
            e("Behind The Scenes")
        );
        assert_eq!(
            classify(film, "Film (2020)-deletedscene.mkv"),
            e("Deleted Scenes")
        );
        assert_eq!(classify(film, "Film (2020) trailer.mkv"), e("Trailers"));
        assert_eq!(classify(film, "Film (2020)_sample.mkv"), e("Samples"));
        assert_eq!(classify(film, "trailer.mkv"), e("Trailers"));
        assert_eq!(classify(film, "Été-trailer.mkv"), e("Trailers"));
        // Other kinds take only "-".
        assert_eq!(classify(film, "Film.Other.mkv"), None);
        assert_eq!(classify(film, "Movie_Short.mkv"), None);
        assert_eq!(classify(film, "Title.Scene.mkv"), None);
        // Not an extra: nothing before the separator.
        assert_eq!(classify(film, "-trailer.mkv"), None);
        // A version by name stays one: the folder's own name, or a label.
        assert_eq!(classify(film, "Film (2020) - Trailer.mkv"), v("Trailer"));
        assert_eq!(
            classify(film, "Film (2020) - Theatrical-Short.mkv"),
            v("Theatrical-Short")
        );
        assert_eq!(classify("Pre-Clip", "Pre-Clip.mkv"), v(""));
        assert_eq!(classify("Pre-Clip", "Pre-Clip - 4K.mkv"), v("4K"));
        assert_eq!(classify("Pre-Clip", "Pre-Clip-trailer.mkv"), e("Trailers"));
    }
}
