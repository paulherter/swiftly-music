//! The exact copy of a streamed FLAC file. Port of `Genaufassung.swift`.
//!
//! Without the precise-timing key the platform decoder seeks in FLAC by an estimated bit rate
//! ([`crate::play_rule::exact_access`]: `seek(58)` sounded like 67.5 s). With the key it loads
//! the whole file over the network before the item is ready, too expensive at the start of a
//! song. So the app loads the file **on Wi-Fi on the side** and swaps unnoticed to an item from
//! the file on the device with the key (+0.07 s there), in the pause or with the next jump
//! ([`swap`]). From then on every seek is exact.
//!
//! On mobile data, on an expensive network (hotspot) and in data saver mode it stays with the
//! stream. The files live in the cache, at most those of the running and the next song, and do
//! not count as downloaded.

use crate::network::Connection;
use crate::play_rule::{PlayKind, PlayPath, is_flac_file};

/// Concerns the play path: a FLAC file, direct from the server (Jellyfin `static=true`, Subsonic
/// `format=raw`). Not what already lies on the device and not what comes converted.
pub fn applies(path: &PlayPath) -> bool {
    path.kind == PlayKind::Direct && !path.is_file_url() && is_flac_file(path)
}

/// Load only on Wi-Fi: no mobile data, no expensive network (both [`Connection::Cellular`]), no
/// data saver (`saver`).
pub fn may_load(connection: Connection, saver: bool) -> bool {
    connection == Connection::Wifi && !saver
}

/// Load on the side for this item? `already_exact`: the item has the key already (it started in
/// the middle and loads the whole file itself for that).
pub fn should_preload(
    path: &PlayPath,
    already_exact: bool,
    connection: Connection,
    saver: bool,
) -> bool {
    !already_exact && applies(path) && may_load(connection, saver)
}

/// When the running item is swapped for the exact copy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Swap {
    /// Now, at the same place.
    Now,
    /// Not yet: a jump is running, the item is not ready, or it plays and sits right; then at
    /// the next jump or in the next pause.
    Later,
    /// Not for this item any more: the end is too near. Seeking is no use there, and the next
    /// song should pass over undisturbed.
    Not,
}

/// So much of the song must be left for the swap to be worth it.
pub const MINIMUM_REST: f64 = 4.0;

/// **Swap where it cannot be heard.**
///
/// Measured on 25.09. (simulator, sound recorded in a tap): a swap in the middle of playing
/// stops the sound for 0.44-0.6 s. Gapless would only work if the new item were prepared behind
/// the running one in the queue player, which the platform does not do behind a stream, not
/// even when fully loaded (after 40 s still `unknown`). A swap together with a jump costs only
/// 30-60 ms more than the jump alone. So:
/// - in the pause (and while the player waits) at once;
/// - at the next jump by hand, which then lands exact right away;
/// - in the middle of playing only if an inexact jump has `slipped` the item: sound and display
///   (lyrics) are apart then, and the swap brings the sound to the displayed place.
pub fn swap(
    position: f64,
    duration: Option<f64>,
    jumping: bool,
    ready: bool,
    playing: bool,
    slipped: bool,
) -> Swap {
    if let Some(duration) = duration
        && duration - position < MINIMUM_REST
    {
        return Swap::Not;
    }
    if jumping || !ready {
        return Swap::Later;
    }
    if playing && !slipped {
        return Swap::Later;
    }
    Swap::Now
}

/// How far ahead the swap happens while playing: the new item loads ahead, the swap happens when
/// the old one arrives at that place. Standing: at once at the same place.
pub fn lead(playing: bool) -> f64 {
    if playing { 0.35 } else { 0.0 }
}

/// **A jump waits for the file when it is there soon**: it then lands right once instead of
/// wrong first and right shortly after. Otherwise it jumps as before (inexact) and the swap
/// brings the place later, as soon as the file is there.
pub const JUMP_WAIT: f64 = 1.0;

pub fn jump_should_wait(remaining: Option<f64>) -> bool {
    remaining.is_some_and(|r| r < JUMP_WAIT)
}

/// How long the loading takes still, from the share and the time since the start, continued
/// steadily. `None` while the number is worth nothing (too early, nothing arrived yet).
pub fn remaining_time(share: f64, since: f64) -> Option<f64> {
    if since < 0.25 || share <= 0.01 {
        return None;
    }
    if share >= 1.0 {
        return Some(0.0);
    }
    Some(since * (1.0 - share) / share)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::play_rule::AudioFormat;

    fn flac() -> Option<AudioFormat> {
        Some(AudioFormat::new(Some("flac"), Some("flac")))
    }

    fn path(
        url: &str,
        kind: PlayKind,
        format: Option<AudioFormat>,
        mime: Option<&str>,
    ) -> PlayPath {
        let mut p = PlayPath::new(url, kind);
        p.format = format;
        p.mime = mime.map(str::to_owned);
        p
    }

    #[test]
    fn jellyfin_and_subsonic_flac_direct_from_the_server() {
        assert!(applies(&path(
            "https://s/Audio/1/stream.flac?static=true",
            PlayKind::Direct,
            flac(),
            None
        )));
        assert!(applies(&path(
            "https://s/rest/stream.view?id=1&format=raw",
            PlayKind::Direct,
            flac(),
            None
        )));
        assert!(applies(&path(
            "https://s/rest/stream.view?id=1&format=raw",
            PlayKind::Direct,
            None,
            Some("audio/flac")
        )));
    }

    #[test]
    fn not_on_the_device_converted_or_another_format() {
        assert!(!applies(&path(
            "file:///ablage/1.flac",
            PlayKind::Direct,
            flac(),
            None
        )));
        assert!(!applies(&path(
            "https://s/Audio/1/stream.mp3",
            PlayKind::Converted,
            flac(),
            None
        )));
        assert!(!applies(&path(
            "https://s/Audio/1/stream.m4a",
            PlayKind::Direct,
            Some(AudioFormat::new(Some("flac"), Some("m4a"))),
            None
        )));
        assert!(!applies(&path(
            "https://s/Audio/1/stream.mp3",
            PlayKind::Direct,
            Some(AudioFormat::new(Some("mp3"), Some("mp3"))),
            None
        )));
    }

    #[test]
    fn loading_only_on_wifi_not_in_data_saver() {
        assert!(may_load(Connection::Wifi, false));
        assert!(!may_load(Connection::Wifi, true));
        assert!(!may_load(Connection::Cellular, false));
        assert!(!may_load(Connection::None, false));
    }

    #[test]
    fn do_not_preload_what_already_has_the_exact_access() {
        let w = path(
            "https://s/Audio/1/stream.flac?static=true",
            PlayKind::Direct,
            flac(),
            None,
        );
        assert!(should_preload(&w, false, Connection::Wifi, false));
        assert!(!should_preload(&w, true, Connection::Wifi, false));
        assert!(!should_preload(&w, false, Connection::Cellular, false));
    }

    #[test]
    fn swap_in_the_pause_not_during_a_jump_not_near_the_end() {
        let e = |position, duration, jumping, ready, playing, slipped| {
            swap(position, duration, jumping, ready, playing, slipped)
        };
        assert_eq!(e(30.0, Some(200.0), false, true, false, false), Swap::Now);
        assert_eq!(e(30.0, None, false, true, false, false), Swap::Now);
        assert_eq!(e(30.0, Some(200.0), true, true, false, false), Swap::Later);
        assert_eq!(
            e(30.0, Some(200.0), false, false, false, false),
            Swap::Later
        );
        assert_eq!(e(197.0, Some(200.0), false, true, false, false), Swap::Not);
        assert_eq!(e(197.0, Some(200.0), false, true, true, true), Swap::Not);
    }

    #[test]
    fn while_playing_only_when_an_inexact_jump_split_sound_and_display() {
        assert_eq!(
            swap(30.0, Some(200.0), false, true, true, false),
            Swap::Later
        );
        assert_eq!(swap(30.0, Some(200.0), false, true, true, true), Swap::Now);
    }

    #[test]
    fn lead_only_while_it_runs() {
        assert_eq!(lead(false), 0.0);
        assert!(lead(true) > 0.0);
        assert!(lead(true) < 1.0);
    }

    #[test]
    fn a_jump_waits_only_when_the_file_is_there_in_under_a_second() {
        assert!(jump_should_wait(Some(0.4)));
        assert!(!jump_should_wait(Some(1.5)));
        assert!(!jump_should_wait(Some(1.0)));
        assert!(!jump_should_wait(None));
    }

    #[test]
    fn remaining_time_continued_steadily_only_when_it_is_worth_something() {
        assert_eq!(remaining_time(0.5, 4.0), Some(4.0));
        assert!((remaining_time(0.9, 9.0).unwrap() - 1.0).abs() < 1e-9);
        assert_eq!(remaining_time(1.0, 3.0), Some(0.0));
        assert_eq!(remaining_time(0.0, 3.0), None);
        assert_eq!(remaining_time(0.5, 0.1), None);
    }
}
