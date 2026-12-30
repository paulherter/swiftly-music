//! Carry on listening through the queue the server holds: the path for Navidrome and every
//! other Subsonic server. Port of the decision logic of `Serverschlange.swift`
//! (`Gespeicherteschlange`, `Schlangenvergleich`) and of `Uebergabe.fenster` from
//! `Fernbedienung.swift`, which the saving uses.
//!
//! **No live control, and that is no gap in Swiftly Music.** Subsonic has no channel from the
//! server to the apps: no device learns that another wants something, so nobody can stop, skip
//! or see a running playback elsewhere. What the interface offers is a stored queue per account
//! (`savePlayQueue`, `getPlayQueue`). The app saves it on pause, on song change, on going to the
//! background and every 30 seconds, and at start offers to go on where another device stopped.
//!
//! Not ported (shell, needs the Subsonic client): the `Serverschlange` protocol and its
//! `SubsonicQuelle` implementation, which only call the two endpoints.

use crate::item::QueueItem;

/// What lies on the server, in our terms.
#[derive(Debug, Clone, PartialEq)]
pub struct SavedServerQueue {
    pub items: Vec<QueueItem>,
    pub current: usize,
    /// Seconds.
    pub position_secs: f64,
    /// When it was changed on the server, Unix seconds.
    pub changed: Option<f64>,
    /// The program name of whoever stored it.
    pub by: Option<String>,
}

impl SavedServerQueue {
    /// The running song of the saved queue.
    pub fn item(&self) -> Option<&QueueItem> {
        self.items.get(self.current)
    }

    /// What `getPlayQueue` gives, in our terms: the index of the current song by its id (0 when
    /// it is missing), the position from milliseconds to seconds.
    pub fn from_server(
        items: Vec<QueueItem>,
        current_id: Option<&str>,
        position_ms: i64,
        changed: Option<f64>,
        by: Option<String>,
    ) -> SavedServerQueue {
        let current = current_id
            .and_then(|id| items.iter().position(|i| i.id == id))
            .unwrap_or(0);
        SavedServerQueue {
            items,
            current,
            position_secs: position_ms as f64 / 1000.0,
            changed,
            by,
        }
    }
}

/// At most this many songs go along. The ids stand in the address, and in front sits often an
/// outpost that rejects address lines over 8 KB (nginx, Kestrel). 200 ids of 33 characters are
/// 6.6 KB.
pub const HANDOVER_AT_MOST: usize = 200;
/// How much of what already played goes along, for "back" over there.
const LOOKBACK: usize = 20;

/// The cut-out of a long queue around the running song, and where it stands in it. What comes
/// has priority over what played.
pub fn window(ids: &[String], from: usize, at_most: usize) -> (Vec<String>, usize) {
    if ids.is_empty() || at_most == 0 {
        return (Vec::new(), 0);
    }
    let from = from.min(ids.len() - 1);
    if ids.len() <= at_most {
        return (ids.to_vec(), from);
    }
    let start = from.saturating_sub(LOOKBACK).min(ids.len() - at_most);
    let end = ids.len().min(start + at_most);
    (ids[start..end].to_vec(), from - start)
}

/// What `savePlayQueue` is given: at most [`HANDOVER_AT_MOST`] ids around the running song, and
/// the position in whole milliseconds (negative becomes 0).
pub fn save_arguments(
    ids: &[String],
    current: Option<&str>,
    position_secs: f64,
) -> (Vec<String>, i64) {
    let from = current
        .and_then(|c| ids.iter().position(|i| i == c))
        .unwrap_or(0);
    let (part, _) = window(ids, from, HANDOVER_AT_MOST);
    (part, (position_secs.max(0.0) * 1000.0).round() as i64)
}

/// How far the server's clock may deviate from the own one without the own backup counting as
/// foreign.
pub const CLOCK_ALLOWANCE: f64 = 10.0;
/// Same song within this many seconds of the position here: nothing to fetch.
pub const SAME_SPOT: f64 = 15.0;

/// **Only what another device stored after us.**
///
/// The program name is not enough: two iPhones with Swiftly Music are both called "Swiftly
/// Music". The time decides: if the change on the server lies clearly after the last own backup,
/// it was somebody else.
///
/// - `own_backup`: when this device last stored (Unix seconds); `None` if never.
/// - `here`: the song id and position that wait here.
/// - `here_plays`: if something plays here, nothing is offered.
pub fn offer_worthwhile(
    server: &SavedServerQueue,
    own_backup: Option<f64>,
    here: Option<(&str, f64)>,
    here_plays: bool,
) -> bool {
    if here_plays {
        return false;
    }
    let (Some(item), Some(changed)) = (server.item(), server.changed) else {
        return false;
    };
    if let Some(own) = own_backup
        && changed <= own + CLOCK_ALLOWANCE
    {
        return false;
    }
    // The same already here at almost the same place: nothing to fetch.
    if let Some((id, position)) = here
        && id == item.id
        && (position - server.position_secs).abs() < SAME_SPOT
    {
        return false;
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    const T0: f64 = 1_000_000.0;

    fn server(
        by: Option<&str>,
        changed: Option<f64>,
        current_id: &str,
        position: f64,
    ) -> SavedServerQueue {
        SavedServerQueue {
            items: vec![QueueItem::new("s", "a"), QueueItem::new("s", current_id)],
            current: 1,
            position_secs: position,
            changed,
            by: by.map(str::to_owned),
        }
    }

    fn strings(range: std::ops::Range<usize>) -> Vec<String> {
        range.map(|i| i.to_string()).collect()
    }

    #[test]
    fn server_queue_only_what_came_after_the_own_backup() {
        let s = |by: Option<&str>, changed| server(by, changed, "b", 40.0);
        assert!(offer_worthwhile(
            &s(Some("Feishin"), Some(T0 + 60.0)),
            Some(T0),
            None,
            false
        ));
        // The own backup, read back: no offer, even with some clock skew.
        assert!(!offer_worthwhile(
            &s(Some("Swiftly Music"), Some(T0 + 4.0)),
            Some(T0),
            None,
            false
        ));
        // A second phone with Swiftly Music has the same name: the time decides.
        assert!(offer_worthwhile(
            &s(Some("Swiftly Music"), Some(T0 + 300.0)),
            Some(T0),
            None,
            false
        ));
        // Never stored by itself: everything is newer.
        assert!(offer_worthwhile(
            &s(Some("Feishin"), Some(T0)),
            None,
            None,
            false
        ));
    }

    #[test]
    fn the_clock_allowance_boundary_is_ten_seconds_inclusive() {
        let s = server(None, Some(T0 + 10.0), "b", 40.0);
        assert!(!offer_worthwhile(&s, Some(T0), None, false));
        let s = server(None, Some(T0 + 10.5), "b", 40.0);
        assert!(offer_worthwhile(&s, Some(T0), None, false));
    }

    #[test]
    fn no_offer_when_something_plays_here_or_the_same_is_ready() {
        let new = server(Some("Feishin"), Some(T0 + 60.0), "b", 40.0);
        assert!(!offer_worthwhile(&new, Some(T0), None, true));
        assert!(!offer_worthwhile(&new, Some(T0), Some(("b", 45.0)), false));
        assert!(offer_worthwhile(&new, Some(T0), Some(("b", 120.0)), false));
        assert!(!offer_worthwhile(
            &server(Some("Feishin"), None, "b", 40.0),
            Some(T0),
            None,
            false
        ));
    }

    #[test]
    fn another_song_at_the_same_place_is_still_offered() {
        let new = server(Some("Feishin"), Some(T0 + 60.0), "b", 40.0);
        assert!(offer_worthwhile(&new, Some(T0), Some(("z", 40.0)), false));
    }

    #[test]
    fn a_queue_without_a_running_song_offers_nothing() {
        let mut s = server(Some("Feishin"), Some(T0 + 60.0), "b", 40.0);
        s.current = 7;
        assert!(!offer_worthwhile(&s, Some(T0), None, false));
    }

    #[test]
    fn from_server_finds_the_current_song_by_id_and_converts_milliseconds() {
        let items = vec![
            QueueItem::new("s", "a"),
            QueueItem::new("s", "b"),
            QueueItem::new("s", "c"),
        ];
        let q = SavedServerQueue::from_server(
            items.clone(),
            Some("c"),
            12_500,
            Some(5.0),
            Some("X".into()),
        );
        assert_eq!(q.current, 2);
        assert_eq!(q.position_secs, 12.5);
        let q = SavedServerQueue::from_server(items, Some("zz"), 0, None, None);
        assert_eq!(q.current, 0);
    }

    // Window: short queues whole, long ones around the running song (Swift: ConnectTests.fenster).

    #[test]
    fn window_short_queues_whole_long_ones_around_the_running_song() {
        let short = vec!["a".to_owned(), "b".to_owned(), "c".to_owned()];
        assert_eq!(window(&short, 1, HANDOVER_AT_MOST).0, short);
        assert_eq!(window(&short, 7, HANDOVER_AT_MOST).1, 2);
        assert!(window(&[], 0, HANDOVER_AT_MOST).0.is_empty());
        let long = strings(0..500);
        let (ids, at) = window(&long, 250, HANDOVER_AT_MOST);
        assert_eq!(ids.len(), 200);
        assert_eq!(ids[at], "250");
        assert_eq!(at, 20); // 20 songs of lookback
        let (ids, at) = window(&long, 490, HANDOVER_AT_MOST);
        assert_eq!(ids.last().map(String::as_str), Some("499"));
        assert_eq!(ids[at], "490");
        let (ids, at) = window(&long, 3, HANDOVER_AT_MOST);
        assert_eq!(ids.first().map(String::as_str), Some("0"));
        assert_eq!(at, 3);
    }

    #[test]
    fn save_arguments_cut_the_window_and_round_milliseconds() {
        let long = strings(0..500);
        let (part, ms) = save_arguments(&long, Some("300"), 12.3456);
        assert_eq!(part.len(), HANDOVER_AT_MOST);
        assert!(part.contains(&"300".to_owned()));
        assert_eq!(ms, 12346);
        let (part, ms) = save_arguments(&long, None, -5.0);
        assert_eq!(part.first().map(String::as_str), Some("0"));
        assert_eq!(ms, 0);
    }
}
