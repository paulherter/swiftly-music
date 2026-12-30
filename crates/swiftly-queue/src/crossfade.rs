//! When a song fades into the next one. New in Rust (no Swift source).
//!
//! The setting is a length in seconds (0 = off, the default: exact gapless). Songs that belong
//! together on one album never fade: a live or concept album stays seamless when the next song is
//! the next track of the same album.

/// Longest fade the settings offer, in seconds.
pub const CROSSFADE_MAX_S: u32 = 12;

/// Where a song sits on its album, as far as the server says.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct AlbumSlot<'a> {
    /// The album's id.
    pub album_id: Option<&'a str>,
    /// Disc number (a missing one counts as disc 1).
    pub disc: Option<u32>,
    /// Track number on the disc.
    pub track: Option<u32>,
}

/// The fade length the settings allow: a whole number of seconds from 0 to [`CROSSFADE_MAX_S`].
pub fn clamp_seconds(seconds: i64) -> u32 {
    u32::try_from(seconds.clamp(0, i64::from(CROSSFADE_MAX_S))).unwrap_or(0)
}

/// Whether `next` is the track that follows `now` on the same album: the same album id and the
/// next track number on the same disc, or track 1 of the next disc. Unknown numbers never match
/// (then the songs may fade).
pub fn follows_on_album(now: &AlbumSlot<'_>, next: &AlbumSlot<'_>) -> bool {
    let (Some(a), Some(b)) = (now.album_id, next.album_id) else {
        return false;
    };
    if a != b {
        return false;
    }
    let (Some(ta), Some(tb)) = (now.track, next.track) else {
        return false;
    };
    let (da, db) = (now.disc.unwrap_or(1), next.disc.unwrap_or(1));
    (da == db && ta.checked_add(1) == Some(tb)) || (da.checked_add(1) == Some(db) && tb == 1)
}

/// The fade (seconds) for the change from `now` to `next`; 0 where it must stay gapless: the setting is
/// off, the same track repeats, or the next track follows on the album.
pub fn seconds_between(
    setting_s: u32,
    now: &AlbumSlot<'_>,
    next: &AlbumSlot<'_>,
    same_track: bool,
) -> u32 {
    if setting_s == 0 || same_track || follows_on_album(now, next) {
        0
    } else {
        setting_s.min(CROSSFADE_MAX_S)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn slot(album: &str, disc: Option<u32>, track: Option<u32>) -> AlbumSlot<'_> {
        AlbumSlot {
            album_id: Some(album),
            disc,
            track,
        }
    }

    #[test]
    fn consecutive_tracks_of_one_album_stay_gapless() {
        assert!(follows_on_album(
            &slot("a", None, Some(3)),
            &slot("a", None, Some(4))
        ));
        assert!(follows_on_album(
            &slot("a", Some(1), Some(12)),
            &slot("a", Some(2), Some(1))
        ));
        assert!(follows_on_album(
            &slot("a", Some(2), Some(5)),
            &slot("a", Some(2), Some(6))
        ));
    }

    #[test]
    fn other_albums_gaps_in_numbering_and_unknowns_fade() {
        assert!(!follows_on_album(
            &slot("a", None, Some(3)),
            &slot("b", None, Some(4))
        ));
        assert!(!follows_on_album(
            &slot("a", None, Some(3)),
            &slot("a", None, Some(5))
        ));
        assert!(!follows_on_album(
            &slot("a", None, Some(4)),
            &slot("a", None, Some(3))
        ));
        assert!(!follows_on_album(
            &slot("a", None, None),
            &slot("a", None, Some(1))
        ));
        assert!(!follows_on_album(
            &AlbumSlot::default(),
            &AlbumSlot::default()
        ));
        assert!(!follows_on_album(
            &slot("a", Some(1), Some(3)),
            &slot("a", Some(2), Some(4))
        ));
    }

    #[test]
    fn the_setting_decides_unless_the_album_rule_or_a_repeat_says_gapless() {
        let (a, b) = (slot("a", None, Some(1)), slot("a", None, Some(2)));
        let other = slot("x", None, Some(7));
        assert_eq!(seconds_between(0, &a, &other, false), 0);
        assert_eq!(seconds_between(6, &a, &other, false), 6);
        assert_eq!(seconds_between(6, &a, &b, false), 0);
        assert_eq!(seconds_between(6, &a, &other, true), 0);
        assert_eq!(seconds_between(99, &a, &other, false), CROSSFADE_MAX_S);
        assert_eq!(clamp_seconds(-3), 0);
        assert_eq!(clamp_seconds(40), CROSSFADE_MAX_S);
    }
}
