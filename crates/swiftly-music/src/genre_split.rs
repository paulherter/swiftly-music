//! **One genre per name.** Many files carry all their genres in one tag, and the servers hand it on as
//! one name: "Holiday, J-Pop, J-Rock", "Rock; Pop", "Trap / Wave". [`split_genres`] takes such a text
//! apart; a name that merely contains a comma or a slash stays whole ("Folk, World, & Country",
//! "R&B/Soul", "Techno (Raw / Deep / Hypnotic)").
//!
//! Separators: `;` and the zero character of ID3 always; `,` except between two digits; `/` only with a
//! blank on both sides. Nothing inside brackets separates.

use serde::{Deserialize, Deserializer};

use crate::genre_merge::genre_key;

/// Names with a separator that are one genre, whatever stands around them (Discogs and its spellings).
const WHOLE_NAMES: [&str; 5] = [
    "Funk / Soul",
    "Folk, World, & Country",
    "Folk, World & Country",
    "Folk, World, and Country",
    "Folk, World and Country",
];

/// One piece of the text, as byte positions.
struct Piece {
    start: usize,
    end: usize,
    /// A comma stands before it.
    after_comma: bool,
    /// One of [`WHOLE_NAMES`].
    whole: bool,
}

/// The single genres of a server's genre text: trimmed, without blanks and doubles, in their order.
pub fn split_genres(text: &str) -> Vec<String> {
    let mut pieces: Vec<Piece> = Vec::new();
    let mut start = 0;
    let mut after_comma = false;
    loop {
        let whole = whole_name_at(text, start);
        let (end, separator) = next_separator(text, whole.unwrap_or(start));
        push_piece(
            text,
            &mut pieces,
            Piece {
                start,
                end,
                after_comma,
                whole: whole.is_some(),
            },
        );
        let Some(separator) = separator else { break };
        after_comma = separator == ',';
        start = end + separator.len_utf8();
    }
    distinct(pieces.iter().map(|p| text[p.start..p.end].trim()))
}

/// [`split_genres`] over a list, one entry per genre.
pub fn split_all<S: AsRef<str>>(names: &[S]) -> Vec<String> {
    let all: Vec<String> = names
        .iter()
        .flat_map(|n| split_genres(n.as_ref()))
        .collect();
    distinct(all.iter().map(String::as_str))
}

/// Reads a stored genre list: lists kept by an older version still hold the unsplit names.
pub(crate) fn read_split<'de, D: Deserializer<'de>>(from: D) -> Result<Vec<String>, D::Error> {
    Ok(split_all(&Vec::<String>::deserialize(from)?))
}

fn distinct<'a>(names: impl Iterator<Item = &'a str>) -> Vec<String> {
    let mut seen = std::collections::HashSet::new();
    names
        .filter(|n| !n.is_empty() && seen.insert(genre_key(n)))
        .map(str::to_owned)
        .collect()
}

/// A piece that opens with "&" or "and" ends a list that is one name ("Stage, Screen, & Radio"): it
/// takes back the pieces its commas cut off.
fn push_piece(text: &str, pieces: &mut Vec<Piece>, mut piece: Piece) {
    let words = text[piece.start..piece.end].trim_start();
    let joins = words.starts_with("& ")
        || words
            .get(..4)
            .is_some_and(|w| w.eq_ignore_ascii_case("and "));
    while joins && piece.after_comma && pieces.last().is_some_and(|p| !p.whole) {
        if let Some(before) = pieces.pop() {
            piece.start = before.start;
            piece.after_comma = before.after_comma;
        }
    }
    pieces.push(piece);
}

/// Where the whole name that starts at `from` ends, if one does.
fn whole_name_at(text: &str, from: usize) -> Option<usize> {
    let rest = text[from..].trim_start();
    let begin = text.len() - rest.len();
    WHOLE_NAMES.iter().find_map(|name| {
        let head = rest.get(..name.len())?;
        let after = rest[name.len()..].trim_start();
        let ends = after.is_empty() || after.starts_with([',', ';', '/', '\0']);
        (ends && head.eq_ignore_ascii_case(name)).then_some(begin + name.len())
    })
}

/// The next separator from `from` on: its position and itself, or the end of the text.
fn next_separator(text: &str, from: usize) -> (usize, Option<char>) {
    let mut open: Vec<char> = Vec::new();
    for (at, c) in text[from..].char_indices().map(|(i, c)| (from + i, c)) {
        let before = text[..at].chars().next_back();
        let after = &text[at + c.len_utf8()..];
        let next = after.chars().next();
        match c {
            // A bracket that never closes protects nothing.
            '(' if after.contains(')') => open.push(')'),
            '[' if after.contains(']') => open.push(']'),
            _ if open.last() == Some(&c) => {
                open.pop();
            }
            _ if !open.is_empty() => {}
            ';' | '\0' => return (at, Some(c)),
            ',' => {
                let digit = |c: Option<char>| c.is_some_and(|c| c.is_ascii_digit());
                if !(digit(before) && digit(next)) {
                    return (at, Some(c));
                }
            }
            '/' => {
                let blank = |c: Option<char>| c.is_some_and(char::is_whitespace);
                if blank(before) && blank(next) {
                    return (at, Some(c));
                }
            }
            _ => {}
        }
    }
    (text.len(), None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_text_with_several_genres_comes_apart() {
        for (text, genres) in [
            (
                "Holiday, J-Pop, J-Rock",
                &["Holiday", "J-Pop", "J-Rock"][..],
            ),
            ("Rock,Pop", &["Rock", "Pop"][..]),
            ("Rock; Pop;Jazz", &["Rock", "Pop", "Jazz"][..]),
            ("Trap / Wave", &["Trap", "Wave"][..]),
            ("Rock\0Pop", &["Rock", "Pop"][..]),
            (
                "Pop, Hip-Hop/Rap; R&B / Soul",
                &["Pop", "Hip-Hop/Rap", "R&B", "Soul"][..],
            ),
            ("Pop, Drum & Bass", &["Pop", "Drum & Bass"][..]),
            ("Funk / Soul / Jazz", &["Funk / Soul", "Jazz"][..]),
            ("Élégie, Été", &["Élégie", "Été"][..]),
        ] {
            assert_eq!(split_genres(text), genres, "{text:?}");
        }
    }

    #[test]
    fn a_real_name_stays_whole() {
        for name in [
            "Folk, World, & Country",
            "folk, world & country",
            "Folk, World and Country",
            "Stage, Screen, & Radio",
            "Funk / Soul",
            "R&B/Soul",
            "Hip-Hop/Rap",
            "Singer/Songwriter",
            "AC/DC",
            "Drum & Bass",
            "Techno (Raw / Deep / Hypnotic)",
            "Electronic [House, Techno]",
            "Top 1,000",
            "Pop",
        ] {
            assert_eq!(split_genres(name), [name], "{name:?}");
        }
    }

    #[test]
    fn a_real_name_with_commas_stands_between_others() {
        for text in [
            "Holiday, Folk, World, & Country, Pop",
            "Holiday; Folk, World, & Country / Pop",
        ] {
            assert_eq!(
                split_genres(text),
                ["Holiday", "Folk, World, & Country", "Pop"],
                "{text:?}"
            );
        }
        // Only the whole name counts: the beginning of it alone is a list.
        assert_eq!(split_genres("Folk, World"), ["Folk", "World"]);
        assert_eq!(
            split_genres("Folk, World & Countrypolitan"),
            ["Folk", "World & Countrypolitan"]
        );
    }

    #[test]
    fn blanks_doubles_and_open_brackets() {
        assert!(split_genres("").is_empty());
        assert!(split_genres(" , ; / ").is_empty());
        assert_eq!(split_genres("Rock, , rock,ROCK,"), ["Rock"]);
        assert_eq!(split_genres("Rock (live, Pop"), ["Rock (live", "Pop"]);
        assert_eq!(split_genres("& Co, Pop"), ["& Co", "Pop"]);
        assert_eq!(
            split_all(&["Pop, Rock", "rock", "Jazz"]),
            ["Pop", "Rock", "Jazz"]
        );
    }

    #[test]
    fn splitting_twice_changes_nothing() {
        for text in [
            "Holiday, J-Pop, J-Rock",
            "A; B, C, & D / E",
            "x, Folk, World & Country; (a, b), c",
            "ä,ö;ü / ß\0ñ",
        ] {
            let once = split_genres(text);
            assert_eq!(split_all(&once), once, "{text:?}");
        }
    }
}
