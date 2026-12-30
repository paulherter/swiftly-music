//! Album, EP or single, also without the server saying so (`Veroeffentlichung.swift`).
//!
//! Jellyfin lists every single track that lies in no album as its own "album", so "recently
//! heard" and "recently added" are full of one-track albums. When the server says what it is
//! (Subsonic `releaseTypes`), that wins. Otherwise this rule decides:
//!
//! * "... - Single", "(Single)", "[Single]" in the title is a single; likewise "EP".
//! * One track, or the only track is named like the album, is a single.
//! * Two to six tracks under 30 minutes is an EP.
//! * Otherwise an album.

use std::collections::HashMap;

use crate::model::{Album, AlbumKind, UnixMillis};

/// The kind of `album`; `track_titles` are the titles of its tracks when they are known.
pub fn release_kind(album: &Album, track_titles: &[String]) -> AlbumKind {
    if let Some(kind) = album.kind {
        return kind;
    }
    let title = album.title.to_lowercase();
    let title = title.trim_matches(is_blank);
    if has_suffix_tag(title, "single") {
        return AlbumKind::Single;
    }
    if has_suffix_tag(title, "ep") {
        return AlbumKind::Ep;
    }
    let count = album
        .track_count
        .map(|n| n as usize)
        .or((!track_titles.is_empty()).then_some(track_titles.len()));
    if count == Some(1) {
        return AlbumKind::Single;
    }
    if let Some(first) = track_titles.first()
        && count.unwrap_or(0) <= 3
        && first.to_lowercase().trim_matches(is_blank) == title
    {
        return AlbumKind::Single;
    }
    if let (Some(count), Some(duration)) = (count, album.duration_secs)
        && (2..=6).contains(&count)
        && duration < 30.0 * 60.0
    {
        return AlbumKind::Ep;
    }
    AlbumKind::Album
}

/// Whether an album is really a single.
pub fn is_single(album: &Album) -> bool {
    release_kind(album, &[]) == AlbumKind::Single
}

/// `Foundation`'s `.whitespaces`: space, tab and the Unicode space separators, no line breaks.
fn is_blank(c: char) -> bool {
    c == '\t'
        || (c.is_whitespace()
            && !matches!(
                c,
                '\n' | '\r' | '\u{b}' | '\u{c}' | '\u{85}' | '\u{2028}' | '\u{2029}'
            ))
}

/// "... - single", "... (single)", "... [single]".
fn has_suffix_tag(title: &str, word: &str) -> bool {
    title.ends_with(&format!(" - {word}"))
        || title.ends_with(&format!("({word})"))
        || title.ends_with(&format!("[{word}]"))
        || title.ends_with(&format!(" \u{2013} {word}"))
}

/// Names a server puts in for "no artist": they do not count.
pub fn is_placeholder(name: &str) -> bool {
    // German umlauts are folded so the list stays plain ASCII.
    let name = name.to_lowercase().replace('\u{fc}', "ue");
    [
        "unknown artist",
        "unbekannter kuenstler",
        "unknown",
        "unbekannt",
        "[unknown]",
        "various",
    ]
    .contains(&name.trim_matches(is_blank))
}

/// Something that stands alone or as a group of singles.
#[derive(Debug, Clone, PartialEq)]
pub enum Bundle<T> {
    /// A post on its own.
    Single(T),
    /// Singles of one artist from one day, one tile ("3 singles") at the place of the first.
    Singles {
        /// The artist's name.
        artist: String,
        /// The artist's id, if known.
        artist_id: Option<String>,
        /// The grouped posts in their order.
        items: Vec<T>,
    },
}

/// **Singles of the same artist from the same day, bundled** for "recently heard" and "recently
/// added". `day_offset_secs` is the UTC offset of the calendar that decides where a day starts.
pub fn bundle_singles<T: Clone>(
    posts: &[T],
    is_single: impl Fn(&T) -> bool,
    artist: impl Fn(&T) -> Option<(String, Option<String>)>,
    time: impl Fn(&T) -> Option<UnixMillis>,
    day_offset_secs: i64,
) -> Vec<Bundle<T>> {
    let group_key = |post: &T| -> Option<String> {
        let (name, _) = artist(post)?;
        let at = time(post)?;
        let day = (at.div_euclid(1000) + day_offset_secs).div_euclid(86_400);
        Some(format!("{}|{day}", name.to_lowercase()))
    };
    let mut groups: HashMap<String, Vec<usize>> = HashMap::new();
    for (i, post) in posts.iter().enumerate() {
        if is_single(post)
            && let Some(key) = group_key(post)
        {
            groups.entry(key).or_default().push(i);
        }
    }
    let mut used = vec![false; posts.len()];
    let mut result = Vec::new();
    for (i, post) in posts.iter().enumerate() {
        if used[i] {
            continue;
        }
        if is_single(post)
            && let Some(key) = group_key(post)
            && let Some(group) = groups.get(&key)
            && group.len() > 1
            && let Some((name, id)) = artist(post)
        {
            for &j in group {
                used[j] = true;
            }
            result.push(Bundle::Singles {
                artist: name,
                artist_id: id,
                items: group.iter().map(|&j| posts[j].clone()).collect(),
            });
        } else {
            result.push(Bundle::Single(post.clone()));
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn album(
        title: &str,
        tracks: Option<u32>,
        minutes: Option<f64>,
        kind: Option<AlbumKind>,
    ) -> Album {
        Album {
            track_count: tracks,
            duration_secs: minutes.map(|m| m * 60.0),
            kind,
            ..Album::new(title, title)
        }
    }

    // Veroeffentlichung: "Ein Lied, oder der Titel sagt es: Single"
    #[test]
    fn one_track_or_the_title_says_single() {
        assert_eq!(
            release_kind(&album("A", Some(1), None, None), &[]),
            AlbumKind::Single
        );
        assert_eq!(
            release_kind(&album("A - Single", Some(3), Some(9.0), None), &[]),
            AlbumKind::Single
        );
        assert_eq!(
            release_kind(&album("A (Single)", Some(2), None, None), &[]),
            AlbumKind::Single
        );
        let titles = vec!["Heimweh".to_string(), "Heimweh (Remix)".to_string()];
        assert_eq!(
            release_kind(&album("Heimweh", Some(2), None, None), &titles),
            AlbumKind::Single
        );
    }

    // "Zwei bis sechs Lieder unter 30 Minuten: EP; sonst Album"
    #[test]
    fn two_to_six_tracks_under_thirty_minutes_is_an_ep() {
        assert_eq!(
            release_kind(&album("B", Some(4), Some(15.0), None), &[]),
            AlbumKind::Ep
        );
        assert_eq!(
            release_kind(&album("B", Some(6), Some(31.0), None), &[]),
            AlbumKind::Album
        );
        assert_eq!(
            release_kind(&album("B", Some(12), Some(45.0), None), &[]),
            AlbumKind::Album
        );
        assert_eq!(
            release_kind(&album("B [EP]", Some(8), Some(40.0), None), &[]),
            AlbumKind::Ep
        );
        assert_eq!(
            release_kind(&album("B", None, None, None), &[]),
            AlbumKind::Album
        );
    }

    // "Sagt der Server die Art, gilt sie"
    #[test]
    fn the_server_kind_wins() {
        assert_eq!(
            release_kind(&album("C", Some(1), None, Some(AlbumKind::Album)), &[]),
            AlbumKind::Album
        );
        assert_eq!(
            release_kind(&album("C", Some(12), None, Some(AlbumKind::Single)), &[]),
            AlbumKind::Single
        );
    }

    #[test]
    fn placeholder_artist_names() {
        assert!(is_placeholder(" Unknown Artist "));
        assert!(is_placeholder("Unbekannter K\u{fc}nstler"));
        assert!(!is_placeholder("Lina Brenner"));
    }

    // "Singles desselben Künstlers vom selben Tag werden eine Kachel"
    #[test]
    fn singles_of_one_artist_and_day_become_one_tile() {
        struct Post {
            id: &'static str,
            single: bool,
            artist: &'static str,
            at: UnixMillis,
        }
        let day = 1_758_000_000_000;
        let posts = [
            Post {
                id: "a",
                single: true,
                artist: "Ikkimel",
                at: day,
            },
            Post {
                id: "b",
                single: false,
                artist: "Ikkimel",
                at: day,
            },
            Post {
                id: "c",
                single: true,
                artist: "ikkimel",
                at: day + 3_600_000,
            },
            Post {
                id: "d",
                single: true,
                artist: "Ikkimel",
                at: day + 86_400_000 * 2,
            },
            Post {
                id: "e",
                single: true,
                artist: "Andere",
                at: day,
            },
        ];
        let bundles = bundle_singles(
            &posts
                .iter()
                .map(|p| (p.id, p.single, p.artist, p.at))
                .collect::<Vec<_>>(),
            |p| p.1,
            |p| Some((p.2.to_string(), None)),
            |p| Some(p.3),
            0,
        );
        assert_eq!(bundles.len(), 4);
        match &bundles[0] {
            Bundle::Singles { artist, items, .. } => {
                assert_eq!(artist, "Ikkimel");
                assert_eq!(items.iter().map(|p| p.0).collect::<Vec<_>>(), ["a", "c"]);
            }
            other => panic!("no group: {other:?}"),
        }
        assert!(matches!(&bundles[1], Bundle::Single(p) if p.0 == "b"));
    }
}
