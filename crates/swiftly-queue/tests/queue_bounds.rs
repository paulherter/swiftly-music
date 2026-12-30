//! The edges of the queue the music player stands on: a full lap with repeat, the bounds of
//! next/previous, the running item that cannot be removed, shuffle that keeps every track once.

use std::collections::BTreeSet;

use proptest::prelude::*;
use swiftly_queue::item::QueueItem;
use swiftly_queue::queue::{Queue, Repeat, SplitMix64};

fn items(n: usize) -> Vec<QueueItem> {
    (0..n)
        .map(|i| QueueItem::new("s", format!("t{i}")))
        .collect()
}

fn queue(n: usize, start: usize, shuffle: bool, seed: u64) -> Queue {
    let mut q = Queue::new();
    q.set(&items(n), Some(start), shuffle, &mut SplitMix64::new(seed));
    q
}

fn ids(q: &Queue) -> Vec<String> {
    q.entries().iter().map(|e| e.item.id.clone()).collect()
}

fn current(q: &Queue) -> Option<String> {
    q.current().map(|e| e.item.id.clone())
}

proptest! {
    #[test]
    fn shuffle_keeps_every_track_exactly_once(n in 0usize..40, start in 0usize..45, seed in any::<u64>()) {
        let q = queue(n, start, true, seed);
        let mut got = ids(&q);
        got.sort();
        let mut want: Vec<String> = items(n).into_iter().map(|i| i.id).collect();
        want.sort();
        prop_assert_eq!(got, want);
        if n > 0 {
            // The tapped track plays first, whatever the shuffle does.
            prop_assert_eq!(current(&q), Some(format!("t{}", start.min(n - 1))));
            prop_assert_eq!(q.position(), Some(0));
        }
    }

    #[test]
    fn a_lap_with_repeat_all_visits_every_track_once_and_comes_home(
        n in 2usize..25, start in 0usize..25, shuffle in any::<bool>(), seed in any::<u64>(),
    ) {
        let mut q = queue(n, start, shuffle, seed);
        q.set_repeat(Repeat::All);
        let home = current(&q);
        let mut seen = BTreeSet::new();
        seen.insert(current(&q).unwrap_or_default());
        for _ in 1..n {
            prop_assert!(q.advance().is_some());
            prop_assert!(seen.insert(current(&q).unwrap_or_default()), "visited twice");
        }
        prop_assert_eq!(seen.len(), n);
        prop_assert!(q.advance().is_some(), "repeat all wraps");
        prop_assert_eq!(current(&q), home);
    }

    #[test]
    fn without_repeat_the_end_stays_and_the_walk_back_is_the_walk_forward(
        n in 1usize..25, seed in any::<u64>(), shuffle in any::<bool>(),
    ) {
        let mut q = queue(n, 0, shuffle, seed);
        let mut trail = vec![current(&q)];
        while q.advance().is_some() {
            trail.push(current(&q));
        }
        prop_assert_eq!(trail.len(), n);
        let last = current(&q);
        prop_assert!(q.advance().is_none());
        prop_assert_eq!(current(&q), last, "the position stays at the end");
        trail.pop();
        while let Some(expected) = trail.pop() {
            prop_assert!(q.go_back().is_some());
            prop_assert_eq!(current(&q), expected);
        }
        prop_assert!(q.go_back().is_none());
        prop_assert_eq!(q.position(), Some(0));
    }

    #[test]
    fn removing_a_neighbour_never_moves_the_running_track(
        n in 2usize..20, start in 0usize..20, victim in 0usize..20, shuffle in any::<bool>(), seed in any::<u64>(),
    ) {
        let mut q = queue(n, start, shuffle, seed);
        let playing = current(&q);
        let victim = q.entries()[victim % n].id;
        let victim_is_running = q.current().map(|e| e.id) == Some(victim);
        let before = ids(&q);
        let removed = q.remove(victim);
        if victim_is_running {
            prop_assert!(removed.is_none());
            prop_assert_eq!(ids(&q), before);
        } else {
            prop_assert!(removed.is_some());
            prop_assert_eq!(ids(&q).len(), n - 1);
        }
        prop_assert_eq!(current(&q), playing);
        prop_assert!(q.position().is_some_and(|p| p < q.entries().len()));
    }

    #[test]
    fn shuffling_twice_in_a_row_changes_nothing_the_second_time(n in 0usize..20, seed in any::<u64>()) {
        let mut q = queue(n, 0, false, seed);
        q.set_shuffle(true, &mut SplitMix64::new(seed));
        let once = ids(&q);
        q.set_shuffle(true, &mut SplitMix64::new(seed ^ 1));
        prop_assert_eq!(ids(&q), once);
    }
}

#[test]
fn the_running_track_cannot_be_removed_but_the_one_after_it_can() {
    let mut q = queue(3, 1, false, 1);
    let running = q.current().map(|e| e.id).expect("running");
    assert!(
        q.remove(running).is_none(),
        "the player would have nothing to play"
    );
    assert_eq!(current(&q).as_deref(), Some("t1"));
    assert_eq!(ids(&q), ["t0", "t1", "t2"]);
    let next = q.next_entry().map(|e| e.id).expect("next");
    assert!(q.remove(next).is_some());
    assert_eq!(ids(&q), ["t0", "t1"]);
    assert!(
        q.next_entry().is_none(),
        "nothing after the running one now"
    );
}

#[test]
fn an_unknown_entry_removes_nothing() {
    let mut q = queue(3, 0, false, 1);
    let gone = q.entries()[2].id;
    assert!(q.remove(gone).is_some());
    assert!(
        q.remove(gone).is_none(),
        "a second remove of the same entry"
    );
    assert_eq!(q.entries().len(), 2);
}

#[test]
fn skipping_past_the_running_track_then_removing_it_works() {
    let mut q = queue(3, 0, false, 1);
    let first = q.current().map(|e| e.id).expect("running");
    q.advance();
    assert!(q.remove(first).is_some(), "once it is behind, it can go");
    assert_eq!(current(&q).as_deref(), Some("t1"));
    assert_eq!(q.position(), Some(0));
}

#[test]
fn repeat_one_holds_the_track_but_a_manual_next_still_moves_on() {
    let mut q = queue(3, 0, false, 1);
    q.set_repeat(Repeat::One);
    assert!(q.repeats_current());
    assert_eq!(current(&q).as_deref(), Some("t0"));
    q.advance();
    assert_eq!(current(&q).as_deref(), Some("t1"));
    q.advance();
    // At the end with one: by hand next goes back to the start.
    q.advance();
    assert_eq!(current(&q).as_deref(), Some("t0"));
    assert!(q.repeats_current());
}

#[test]
fn repeat_all_at_the_ends_and_a_single_track_never_points_at_itself() {
    let mut q = queue(3, 2, false, 1);
    q.set_repeat(Repeat::All);
    assert_eq!(q.next_entry().map(|e| e.item.id.as_str()), Some("t0"));
    q.jump_to(q.entries()[0].id);
    assert_eq!(q.previous_entry().map(|e| e.item.id.as_str()), Some("t2"));

    let mut one = queue(1, 0, false, 1);
    one.set_repeat(Repeat::All);
    assert!(one.next_entry().is_none());
    assert!(one.previous_entry().is_none());
    assert!(one.repeats_current());
    assert!(one.advance().is_none());
    assert_eq!(current(&one).as_deref(), Some("t0"));
}

#[test]
fn next_and_previous_on_an_empty_queue_do_nothing() {
    let mut q = Queue::new();
    for repeat in [Repeat::Off, Repeat::All, Repeat::One] {
        q.set_repeat(repeat);
        assert!(q.advance().is_none());
        assert!(q.go_back().is_none());
        assert!(q.current().is_none());
        assert!(!q.repeats_current());
    }
}

#[test]
fn the_repeat_button_cycles_through_three_states() {
    let mut q = Queue::new();
    let mut seen = vec![q.repeat()];
    for _ in 0..3 {
        q.cycle_repeat();
        seen.push(q.repeat());
    }
    assert_eq!(seen, [Repeat::Off, Repeat::All, Repeat::One, Repeat::Off]);
}

#[test]
fn clearing_the_upcoming_leaves_only_what_played_and_the_running_track() {
    let mut q = queue(5, 2, false, 1);
    q.clear_upcoming();
    assert_eq!(ids(&q), ["t0", "t1", "t2"]);
    assert_eq!(current(&q).as_deref(), Some("t2"));
    assert!(q.advance().is_none());
    q.set_repeat(Repeat::All);
    assert_eq!(
        q.advance().map(|e| e.item.id.clone()).as_deref(),
        Some("t0")
    );
}
