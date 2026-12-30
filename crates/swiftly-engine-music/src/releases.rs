//! Pure rules over the catalogue's releases.

use crate::models::AlbumHit;

/// A discography in the sections an artist's page shows. The order within a section stays.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ReleaseGroups {
    /// Plain albums of the artist.
    pub albums: Vec<AlbumHit>,
    /// Plain singles and EPs of the artist.
    pub singles: Vec<AlbumHit>,
    /// The artist's other releases: live, compilations, remixes, soundtracks, unknown types.
    pub others: Vec<AlbumHit>,
    /// Releases of other artists the artist appears on.
    pub appearances: Vec<AlbumHit>,
}

/// Sorts the releases of the artist `artist_mbid` into sections. A release whose artist is not named
/// counts as the artist's own.
pub fn split_releases(artist_mbid: &str, albums: Vec<AlbumHit>) -> ReleaseGroups {
    let mut out = ReleaseGroups::default();
    for album in albums {
        let own = album
            .artist_mbid
            .as_deref()
            .is_none_or(|a| a.eq_ignore_ascii_case(artist_mbid));
        let section = if !own {
            &mut out.appearances
        } else if !album.secondary_types.is_empty() {
            &mut out.others
        } else {
            match album.primary_type.as_deref() {
                Some("Album") => &mut out.albums,
                Some("Single" | "EP") => &mut out.singles,
                _ => &mut out.others,
            }
        };
        section.push(album);
    }
    out
}

/// Whether two titles or names mean the same thing: equal after dropping case, punctuation, anything
/// in brackets and a " - ..." tail.
pub fn names_match(a: &str, b: &str) -> bool {
    fn norm(s: &str) -> String {
        let mut out = String::new();
        let mut depth = 0u32;
        let head = s.split(" - ").next().unwrap_or(s);
        for c in head.chars() {
            match c {
                '(' | '[' => depth += 1,
                ')' | ']' => depth = depth.saturating_sub(1),
                c if depth == 0 && c.is_alphanumeric() => out.extend(c.to_lowercase()),
                _ => {}
            }
        }
        out
    }
    let (a, b) = (norm(a), norm(b));
    !a.is_empty() && a == b
}
