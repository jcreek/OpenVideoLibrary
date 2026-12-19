//! Official content ratings and per-viewer parental limits.
//!
//! An item's rating label (from an NFO `<mpaa>` tag or an administrator) maps
//! to a minimum viewer age. A viewer with a limit sees only items whose age is
//! at most that limit; a label with no known age counts as unrated. Viewers
//! may also be barred from unrated items. Administrators are never limited.
//!
//! Every query that lists or opens items applies [`clause`], so a limit holds
//! for browse, search, series, music, lists, media files, artwork, subtitles,
//! lyrics, progress and new and existing playback sessions alike.

/// The limit given to viewers without one. Above every known age, and the
/// predicate's short-circuit: an unrestricted viewer's queries skip the
/// rating lookup entirely.
pub const UNRESTRICTED: i64 = 1000;
/// The highest limit an administrator can set.
pub const MAX_AGE: i64 = 21;
/// Longest stored rating label.
pub const MAX_LABEL: usize = 32;

/// The minimum viewer age for a rating label, or `None` for unrated or
/// unrecognised labels. Accepts NFO spellings such as `Rated PG-13`,
/// `US:PG-13` and `gb:15`.
pub fn age(label: &str) -> Option<i64> {
    let mut label = label.trim();
    for prefix in ["Rated ", "rated ", "RATED "] {
        if let Some(rest) = label.strip_prefix(prefix) {
            label = rest.trim();
        }
    }
    if let Some((country, rest)) = label.split_once(':')
        && country.len() <= 3
        && country.chars().all(|c| c.is_ascii_alphabetic())
    {
        label = rest.trim();
    }
    let label: String = label
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect::<String>()
        .to_ascii_uppercase();
    Some(match label.as_str() {
        // US film (MPA) and TV parental guidelines.
        "G" | "TV-Y" | "TV-G" => 0,
        "TV-Y7" | "TV-Y7-FV" => 7,
        "PG" | "TV-PG" => 10,
        "PG-13" => 13,
        "TV-14" => 14,
        "R" | "TV-MA" => 17,
        "NC-17" | "X" => 18,
        // UK (BBFC).
        "U" | "UC" => 0,
        "12" | "12A" => 12,
        "15" => 15,
        "18" | "R18" => 18,
        _ => return None,
    })
}

/// SQL that is true when the viewer may see item `column`. It binds three
/// parameters, in order, from [`crate::auth::User::rating_args`]. `column`
/// must be qualified with its table: a bare `item_id` would bind to the
/// rating subquery's own column and match every item.
pub fn clause(column: &str) -> String {
    format!(
        "(?>=1000 OR coalesce((SELECT r.age FROM ovl_item_ratings r WHERE r.item_id={column}),?)<=?)"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_map_to_ages_and_unknown_labels_are_unrated() {
        for (label, expected) in [
            ("G", Some(0)),
            ("Rated PG-13", Some(13)),
            ("US:PG-13", Some(13)),
            ("gb:15", Some(15)),
            (" tv-ma ", Some(17)),
            ("TV-Y7-FV", Some(7)),
            ("NC-17", Some(18)),
            ("12A", Some(12)),
            ("NR", None),
            ("Not Rated", None),
            ("Unrated", None),
            ("", None),
            ("M/12", None),
            ("US:", None),
        ] {
            assert_eq!(age(label), expected, "{label}");
        }
        const { assert!(UNRESTRICTED > MAX_AGE) };
    }
}
