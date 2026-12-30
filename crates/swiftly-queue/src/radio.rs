//! Carry on with similar songs when the queue runs out. Port of `Radioregel.swift`.
//!
//! When only one song is left, the player fetches an instant mix for the running one and
//! appends what is not in the queue yet (like Finamp's radio and Feishin's "Auto DJ").

use std::collections::HashSet;

use crate::item::QueueItem;
use crate::queue::{Queue, Repeat};

/// How many suggestions at most are appended.
pub const DEFAULT_COUNT: usize = 25;

/// The origin of a queue drawn at random from the whole library. It is topped up with more of the library instead of with
/// similar songs, and also when the radio is switched off: whoever shuffles everything did not ask for a number.
pub const WHOLE_LIBRARY: &str = "playlist:songs-shuffled";

/// More is needed when at most one song comes: not with repeat (it goes on anyway) and not for
/// audiobooks.
pub fn needs_refill(queue: &Queue, on: bool) -> bool {
    if !on || queue.repeat() != Repeat::Off {
        return false;
    }
    let Some(current) = queue.current() else {
        return false;
    };
    if current.item.audiobook {
        return false;
    }
    queue.upcoming().len() <= 1
}

/// From the suggestions, what is not in the queue yet, each only once, at most `count`
/// (audiobook parts are never suggested).
pub fn selection(suggestions: &[QueueItem], queue: &Queue, count: usize) -> Vec<QueueItem> {
    let mut seen: HashSet<(&str, &str)> = queue
        .entries()
        .iter()
        .map(|e| (e.item.source.as_str(), e.item.id.as_str()))
        .collect();
    let mut new = Vec::new();
    for item in suggestions {
        if !item.audiobook && seen.insert((item.source.as_str(), item.id.as_str())) {
            new.push(item.clone());
            if new.len() == count {
                break;
            }
        }
    }
    new
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::queue::SplitMix64;

    fn song(id: &str) -> QueueItem {
        QueueItem::new("s", id).with_duration(200.0)
    }

    fn three() -> Vec<QueueItem> {
        ["a", "b", "c"].iter().map(|i| song(i)).collect()
    }

    fn fill(items: &[QueueItem], start: usize) -> Queue {
        let mut q = Queue::new();
        q.set(items, Some(start), false, &mut SplitMix64::new(1));
        q
    }

    #[test]
    fn refill_only_at_the_second_to_last_song_not_with_repeat_not_switched_off() {
        let mut q = fill(&three(), 0);
        assert!(!needs_refill(&q, true));
        q.advance();
        assert!(needs_refill(&q, true));
        assert!(!needs_refill(&q, false));
        q.set_repeat(Repeat::All);
        assert!(!needs_refill(&q, true));
        assert!(!needs_refill(&Queue::new(), true));
    }

    #[test]
    fn audiobooks_get_no_radio() {
        let mut part = song("h");
        part.audiobook = true;
        let q = fill(&[part], 0);
        assert!(!needs_refill(&q, true));
    }

    #[test]
    fn only_what_is_not_in_the_queue_yet_each_once() {
        let q = fill(&three(), 2);
        let suggestions: Vec<_> = ["c", "d", "a", "e", "d", "f"]
            .iter()
            .map(|i| song(i))
            .collect();
        let ids = |v: Vec<QueueItem>| v.into_iter().map(|i| i.id).collect::<Vec<_>>();
        assert_eq!(
            ids(selection(&suggestions, &q, DEFAULT_COUNT)),
            ["d", "e", "f"]
        );
        assert_eq!(ids(selection(&suggestions, &q, 2)), ["d", "e"]);
    }

    #[test]
    fn audiobook_parts_are_not_suggested() {
        let q = fill(&three(), 0);
        let mut part = song("h");
        part.audiobook = true;
        assert!(selection(&[part], &q, DEFAULT_COUNT).is_empty());
    }
}
