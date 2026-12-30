//! Which sessions stand in the device list, which one is offered as "plays elsewhere", and what a
//! tap on a device means (`Geraeteliste`, `Uebergabe`).
//!
//! The traps are the video player's: `controllableByUserId` hands an administrator the whole
//! household, so only the own account counts; and without the own device id the device shows
//! itself.

use super::session::Session;

/// Only Swiftly devices stand in "Play on": other Jellyfin programs (Jellyfin Web, Finamp) are
/// not offered, since how far they really carry out commands cannot be known beforehand.
pub const SWIFTLY_PROGRAMS: [&str; 1] = ["Swiftly Music"];

/// At most 200 songs go along. The ids stand in the address, and in front of it often sits a
/// proxy that refuses lines over 8 KB (nginx, Kestrel); 200 ids of 33 characters are 6.6 KB.
pub const MAX_QUEUE: usize = 200;

/// How much of what already played goes along, so "back" works over there.
pub const LOOKBACK: usize = 20;

/// For this long after a pause (seconds) a song over there still counts as what somebody is at.
pub const PAUSE_TIMEOUT: f64 = 600.0;

/// After this much silence (seconds) a session counts as forgotten. Jellyfin cleans up late: an app
/// that crashed stays "playing" there for minutes. The same 90 s as the video takeover.
pub const QUIET_PERIOD: f64 = 90.0;

/// The devices music can be sent to: what plays first, then by last activity. `programs`: only
/// sessions of these programs; `None` means any.
pub fn choose(
    sessions: &[Session],
    own_device_id: &str,
    own_user_id: &str,
    programs: Option<&[&str]>,
) -> Vec<Session> {
    let mut list: Vec<Session> = sessions
        .iter()
        .filter(|s| fits(s, own_device_id, own_user_id))
        .filter(|s| {
            programs.is_none_or(|p| s.program.as_deref().is_some_and(|name| p.contains(&name)))
        })
        .cloned()
        .collect();
    list.sort_by(|a, b| {
        if a.playing() != b.playing() {
            return b.playing().cmp(&a.playing());
        }
        let (a, b) = (
            a.last_activity.unwrap_or(f64::NEG_INFINITY),
            b.last_activity.unwrap_or(f64::NEG_INFINITY),
        );
        b.total_cmp(&a)
    });
    list
}

/// Whether a session is offered as a place to play music: it plays a **song** (not a film), or it
/// is a Swiftly Music client. Never another Swiftly program (the Player), whatever it plays.
pub fn offered(s: &Session) -> bool {
    let program = s.program.as_deref();
    // l10n:keep (client program name)
    if program.is_some_and(|p| p.starts_with("Swiftly") && p != "Swiftly Music") {
        return false;
    }
    if s.plays_other {
        return false;
    }
    program.is_some_and(|p| SWIFTLY_PROGRAMS.contains(&p)) || s.song.is_some()
}

/// The devices of the account music can go to: the own other sessions that [`offered`] accepts,
/// what plays first, then by last activity. Swiftly Music clients and browsers or other music
/// apps that play a song.
pub fn choose_music(sessions: &[Session], own_device_id: &str, own_user_id: &str) -> Vec<Session> {
    let mut list = choose(sessions, own_device_id, own_user_id, None);
    list.retain(offered);
    list
}

impl Session {
    /// How the list names the device: the device name for a Swiftly Music client, else
    /// "‹program› · ‹device›" ("Jellyfin Web · Firefox"), the program alone when the device name
    /// adds nothing.
    pub fn label(&self) -> String {
        let program = self.program.as_deref().unwrap_or("");
        if program == SWIFTLY_PROGRAMS[0] || program.is_empty() {
            return self.device_name.clone();
        }
        if self.device_name.is_empty() || self.device_name == program {
            return program.to_owned();
        }
        format!("{program} \u{b7} {}", self.device_name)
    }
}

fn fits(s: &Session, own_device_id: &str, own_user_id: &str) -> bool {
    // 1. Not ourselves.
    if s.device_id.as_deref() == Some(own_device_id) {
        return false;
    }
    // 2. Only the own account: taking over somebody else's playback would be an intrusion.
    if s.user_id.as_deref() != Some(own_user_id) {
        return false;
    }
    // 3. Commands must arrive, and it must be able to play music.
    s.takes_commands && s.plays_music
}

/// **"Plays on ‹device›"**: an own other session that plays a song right now and reported
/// recently, the most recent first. Paused does not count: whoever pressed pause over there
/// stopped, and an offer on opening would only be in the way.
pub fn runs_elsewhere(
    sessions: &[Session],
    own_device_id: &str,
    own_user_id: &str,
    programs: Option<&[&str]>,
    now: f64,
) -> Option<Session> {
    let mut best: Option<Session> = None;
    for s in choose(sessions, own_device_id, own_user_id, programs) {
        if !s.playing() {
            continue;
        }
        let last = [s.last_check_in, s.last_activity]
            .into_iter()
            .flatten()
            .max_by(f64::total_cmp);
        if let Some(last) = last
            && now - last > QUIET_PERIOD
        {
            continue;
        }
        let key = |x: &Session| x.last_activity.unwrap_or(f64::NEG_INFINITY);
        // Strictly newer replaces: on a tie the first stays (Swift's `max(by:)`).
        if best.as_ref().is_none_or(|b| key(b) < key(&s)) {
            best = Some(s);
        }
    }
    best
}

/// **The other devices of the profile that play music now**: when music starts here they are paused.
/// Only Swiftly programs (Music, the Engine's page in the browser) belong to it; a foreign app that
/// plays is left alone, and so is a device that takes no commands (its Swiftly Connect is off).
pub fn others_playing<'a>(
    sessions: &'a [Session],
    own_device_id: &str,
    own_user_id: &str,
) -> Vec<&'a Session> {
    sessions
        .iter()
        .filter(|s| s.takes_commands && s.playing())
        .filter(|s| s.device_id.as_deref() != Some(own_device_id))
        .filter(|s| s.user_id.as_deref() == Some(own_user_id))
        // l10n:keep (client program name)
        .filter(|s| {
            s.program
                .as_deref()
                .is_some_and(|p| p.starts_with("Swiftly"))
        })
        .collect()
}

/// The part of a long queue around the running song, and where it stands in it. What comes has
/// priority over what played.
pub fn window(ids: &[String], at: usize, max: usize) -> (Vec<String>, usize) {
    if ids.is_empty() || max == 0 {
        return (Vec::new(), 0);
    }
    let at = at.min(ids.len() - 1);
    if ids.len() <= max {
        return (ids.to_vec(), at);
    }
    let start = at.saturating_sub(LOOKBACK).min(ids.len() - max);
    let end = ids.len().min(start + max);
    (ids[start..end].to_vec(), at - start)
}

/// **Where song `at` stands when not every id gave a song** (deleted, no rights). If the song
/// itself is missing, it goes on with the next one that exists.
pub fn index_after_gap(at: usize, ids: &[String], found: &[String]) -> usize {
    if found.is_empty() {
        return 0;
    }
    let before = ids.iter().take(at).filter(|id| found.contains(id)).count();
    before.min(found.len() - 1)
}

/// What a tap on a device means.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HandoverKind {
    /// Send the queue from here over there and stop here.
    Handover,
    /// Only control what already plays over there.
    Control,
}

/// **If something plays here, it goes along.** Otherwise: if something plays there, it is
/// controlled; if nothing plays anywhere, the paused queue from here goes over, as with Spotify.
pub fn handover_kind(here_plays: bool, here_has_queue: bool, there_plays: bool) -> HandoverKind {
    if here_plays {
        return HandoverKind::Handover;
    }
    if there_plays {
        return HandoverKind::Control;
    }
    if here_has_queue {
        HandoverKind::Handover
    } else {
        HandoverKind::Control
    }
}

/// **Is there something over there one wants to control rather than overwrite?** A song that
/// plays or was paused a short while ago. The session must be freshly asked: between two songs
/// Jellyfin Web briefly reports none, and then the paused queue from here replaced what played.
pub fn active_there(s: &Session, now: f64) -> bool {
    if s.song.is_none() {
        return false;
    }
    if !s.paused {
        return true;
    }
    let Some(since) = s.paused_since else {
        return true;
    };
    s.polled_at.unwrap_or(now) - since <= PAUSE_TIMEOUT
}
