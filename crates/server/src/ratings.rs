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

/// The minimum viewer age for a rating label, or `None` for unrecognised
/// labels. Accepts NFO spellings such as `Rated PG-13`, `US:PG-13`,
/// `US:Rated R`, `Rated: R`, `PG13` and `gb:15`. Of several labels separated
/// by `/` (`US:R / GB:18`) the first is used. A bare number from 0 to 21 is
/// read as an age, as many national systems label by age.
pub fn age(label: &str) -> Option<i64> {
    let label = label.split('/').next().unwrap_or("").trim();
    // An MPA reason ("Rated R for violence") does not change the rating.
    let label = match label.to_ascii_lowercase().find(" for ") {
        Some(at) => &label[..at],
        None => label,
    };
    let strip_rated = |label: &str| -> String {
        let lower = label.to_ascii_lowercase();
        match lower.strip_prefix("rated") {
            Some(_) => label[5..].trim_start_matches([':', ' ']).trim().to_owned(),
            None => label.to_owned(),
        }
    };
    let mut label = strip_rated(label);
    if let Some((country, rest)) = label.split_once(':')
        && (2..=3).contains(&country.trim().len())
        && country.trim().chars().all(|c| c.is_ascii_alphabetic())
    {
        label = strip_rated(rest.trim());
    }
    // Spaces, hyphens and a trailing plus do not change a label's meaning.
    let key: String = label
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '-' && *c != '+')
        .collect::<String>()
        .to_ascii_uppercase();
    Some(match key.as_str() {
        // US film (MPA) and TV parental guidelines.
        "G" | "TVY" | "TVG" => 0,
        "TVY7" | "TVY7FV" => 7,
        "PG" | "TVPG" => 10,
        "PG13" => 13,
        "TV14" => 14,
        "R" | "TVMA" => 17,
        "NC17" | "X" => 18,
        // UK (BBFC).
        "U" | "UC" => 0,
        "12A" => 12,
        "R18" => 18,
        // Australia.
        "M" | "MA15" => 15,
        "X18" => 18,
        // Germany (FSK).
        "FSK0" => 0,
        "FSK6" => 6,
        "FSK12" => 12,
        "FSK16" => 16,
        "FSK18" => 18,
        _ => match key.parse::<i64>() {
            Ok(age) if (0..=MAX_AGE).contains(&age) => age,
            _ => return None,
        },
    })
}

/// Whether a label can be stored: within [`MAX_LABEL`] characters with no
/// control characters.
pub fn valid_label(label: &str) -> bool {
    let count = label.chars().count();
    (1..=MAX_LABEL).contains(&count) && !label.chars().any(char::is_control)
}

/// SQL that is true when the viewer may see item `column`. It binds four
/// parameters, in order, from [`crate::auth::User::rating_args`]. `column`
/// must be qualified with its table: a bare `item_id` would bind to the
/// rating subquery's own column and match every item.
///
/// An item with no rating counts as the viewer's unrated age; one whose label
/// is not recognised counts as its unknown age, which blocks it for every
/// limited viewer.
pub fn clause(column: &str) -> String {
    format!(
        "(?>=1000 OR coalesce((SELECT coalesce(r.age,?) FROM ovl_item_ratings r WHERE r.item_id={column}),?)<=?)"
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
            ("US:Rated R", Some(17)),
            ("Rated: R", Some(17)),
            ("US:R / GB:18", Some(17)),
            ("gb:15", Some(15)),
            (" tv-ma ", Some(17)),
            ("TVMA", Some(17)),
            ("PG13", Some(13)),
            ("TV-Y7-FV", Some(7)),
            ("NC-17", Some(18)),
            ("12A", Some(12)),
            ("16", Some(16)),
            ("FSK 18", Some(18)),
            ("MA15+", Some(15)),
            ("R18+", Some(18)),
            ("22", None),
            ("NR", None),
            ("Not Rated", None),
            ("Unrated", None),
            ("", None),
            ("M/12", Some(15)),
            ("US:", None),
            ("Rated R for violence", Some(17)),
            ("Rated PG-13 for intense sequences", Some(13)),
        ] {
            assert_eq!(age(label), expected, "{label}");
        }
        const { assert!(UNRESTRICTED > MAX_AGE) };
        assert!(valid_label("PG-13"));
        assert!(!valid_label("\0R"));
        assert!(!valid_label("R\n"));
        assert!(!valid_label(""));
        assert!(!valid_label(&"x".repeat(MAX_LABEL + 1)));
    }
}
