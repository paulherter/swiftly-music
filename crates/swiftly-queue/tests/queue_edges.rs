//! Edge cases of the queue: moves at the first/last row, with shuffle, removing the running
//! entry, repeat at the ends, bounds, an empty queue, stale ids after a refill, and the window
//! cut for the server queue after the running song shifted.

use swiftly_queue::item::QueueItem;
use swiftly_queue::queue::{EntryId, Queue, Repeat, SplitMix64};
use swiftly_queue::server_queue::{HANDOVER_AT_MOST, save_arguments, window};

fn songs(n: usize) -> Vec<QueueItem> {
    (0..n)
        .map(|i| QueueItem::new("s", format!("t{i}")).with_duration(100.0))
        .collect()
}

fn filled(n: usize, start: usize) -> Queue {
    let mut q = Queue::new();
    q.set(&songs(n), Some(start), false, &mut SplitMix64::new(1));
    q
}

fn ids(q: &Queue) -> Vec<String> {
    q.entries().iter().map(|e| e.item.id.clone()).collect()
}

fn cur(q: &Queue) -> Option<String> {
    q.current().map(|e| e.item.id.clone())
}

// ---- move at the edges

#[test]
fn moving_the_first_upcoming_row_up_or_the_last_row_down_changes_nothing() {
    let mut q = filled(5, 1);
    let first_upcoming = q.entries()[2].id;
    q.move_entry(first_upcoming, 0);
    assert_eq!(ids(&q), ["t0", "t1", "t2", "t3", "t4"]);
    q.move_entry(first_upcoming, -1);
    assert_eq!(ids(&q), ["t0", "t1", "t2", "t3", "t4"]);
    let last = q.entries()[4].id;
    q.move_entry(last, 99);
    assert_eq!(ids(&q), ["t0", "t1", "t2", "t3", "t4"]);
    assert_eq!(q.position(), Some(1));
}

#[test]
fn moving_the_last_row_to_the_front_and_the_first_upcoming_to_the_end() {
    let mut q = filled(4, 0);
    let last = q.entries()[3].id;
    q.move_entry(last, 0);
    assert_eq!(ids(&q), ["t0", "t3", "t1", "t2"]);
    let first = q.entries()[1].id;
    q.move_entry(first, i64::MAX);
    assert_eq!(ids(&q), ["t0", "t1", "t2", "t3"]);
    q.move_entry(first, i64::MIN);
    assert_eq!(ids(&q), ["t0", "t3", "t1", "t2"]);
    assert_eq!(cur(&q).as_deref(), Some("t0"));
}

#[test]
fn moving_the_running_entry_or_an_unknown_id_is_ignored() {
    let mut q = filled(4, 2);
    let running = q.current().map(|e| e.id).expect("running");
    q.move_entry(running, 0);
    q.move_entry(EntryId(9999), 0);
    assert_eq!(ids(&q), ["t0", "t1", "t2", "t3"]);
    assert_eq!(q.position(), Some(2));
}

#[test]
fn moving_the_last_row_with_shuffle_on_keeps_every_song_and_the_running_one() {
    let mut q = filled(6, 2);
    q.set_shuffle(true, &mut SplitMix64::new(11));
    let before = ids(&q);
    let last = q.entries()[5].id;
    q.move_entry(last, 0);
    assert_eq!(q.entries()[3].id, last);
    assert_eq!(cur(&q).as_deref(), Some("t2"));
    let mut a = ids(&q);
    let mut b = before;
    a.sort();
    b.sort();
    assert_eq!(a, b);
    // The move is not part of the original order.
    q.set_shuffle(false, &mut SplitMix64::new(11));
    assert_eq!(ids(&q), ["t0", "t1", "t2", "t3", "t4", "t5"]);
    assert_eq!(cur(&q).as_deref(), Some("t2"));
}

// ---- remove

#[test]
fn the_running_entry_is_never_removed_not_even_the_only_one() {
    let mut q = filled(1, 0);
    let only = q.entries()[0].id;
    assert!(q.removal_of(only).is_none());
    assert!(q.remove(only).is_none());
    assert_eq!(ids(&q), ["t0"]);
    assert_eq!(q.position(), Some(0));
    assert!(q.remove(EntryId(777)).is_none());
}

#[test]
fn removing_the_last_row_and_everything_but_the_running_one() {
    let mut q = filled(4, 3);
    let first = q.entries()[0].id;
    let second = q.entries()[1].id;
    let third = q.entries()[2].id;
    for id in [first, second, third] {
        assert!(q.remove(id).is_some());
    }
    assert_eq!(ids(&q), ["t3"]);
    assert_eq!(q.position(), Some(0));
    assert!(q.next_entry().is_none());
    assert!(q.previous_entry().is_none());
    // Removing the last row of a queue that runs at its start.
    let mut q = filled(3, 0);
    let last = q.entries()[2].id;
    q.remove(last);
    assert_eq!(ids(&q), ["t0", "t1"]);
    assert_eq!(q.position(), Some(0));
}

#[test]
fn removing_while_shuffled_then_shuffle_off_keeps_the_rest_in_original_order() {
    let mut q = filled(6, 0);
    q.set_shuffle(true, &mut SplitMix64::new(4));
    let victim = q.entries()[3].id;
    let name = q.entries()[3].item.id.clone();
    q.remove(victim);
    q.set_shuffle(false, &mut SplitMix64::new(4));
    let expected: Vec<String> = (0..6)
        .map(|i| format!("t{i}"))
        .filter(|i| *i != name)
        .collect();
    assert_eq!(ids(&q), expected);
}

// ---- bounds and repeat at the end

#[test]
fn next_at_the_last_and_previous_at_the_first_entry_stay_put_without_repeat() {
    let mut q = filled(3, 2);
    assert!(q.advance().is_none());
    assert_eq!(q.position(), Some(2));
    assert!(!q.repeats_current());
    let mut q = filled(3, 0);
    assert!(q.go_back().is_none());
    assert_eq!(q.position(), Some(0));
}

#[test]
fn repeat_all_wraps_both_ways_and_repeat_one_wraps_by_hand_but_replays_by_itself() {
    let mut q = filled(3, 2);
    q.set_repeat(Repeat::All);
    assert_eq!(
        q.advance().map(|e| e.item.id.clone()).as_deref(),
        Some("t0")
    );
    assert_eq!(
        q.go_back().map(|e| e.item.id.clone()).as_deref(),
        Some("t2")
    );
    assert!(!q.repeats_current());

    let mut q = filled(3, 2);
    q.set_repeat(Repeat::One);
    assert!(q.repeats_current());
    // By hand "next" still goes on, round the end.
    assert_eq!(
        q.advance().map(|e| e.item.id.clone()).as_deref(),
        Some("t0")
    );
    assert!(q.repeats_current());
    assert_eq!(
        q.go_back().map(|e| e.item.id.clone()).as_deref(),
        Some("t2")
    );
}

#[test]
fn repeat_with_one_song_never_points_at_itself_but_repeats_it() {
    for mode in [Repeat::All, Repeat::One] {
        let mut q = filled(1, 0);
        q.set_repeat(mode);
        assert!(q.next_entry().is_none());
        assert!(q.previous_entry().is_none());
        assert!(q.advance().is_none());
        assert!(q.go_back().is_none());
        assert!(q.repeats_current());
    }
    let mut q = filled(1, 0);
    q.set_repeat(Repeat::Off);
    assert!(!q.repeats_current());
}

#[test]
fn advance_to_playable_at_the_end_wraps_only_with_repeat_and_never_loops() {
    let mut items = songs(3);
    items[1].playable = false;
    items[2].playable = false;
    let mut q = Queue::new();
    q.set(&items, Some(0), false, &mut SplitMix64::new(1));
    assert!(q.advance_to_flagged().is_none());
    assert_eq!(q.position(), Some(0));
    q.set_repeat(Repeat::All);
    assert!(q.advance_to_flagged().is_none());
    assert_eq!(q.position(), Some(0));

    let mut items = songs(3);
    items[1].playable = false;
    let mut q = Queue::new();
    q.set(&items, Some(2), false, &mut SplitMix64::new(1));
    assert!(q.advance_to_flagged().is_none());
    q.set_repeat(Repeat::All);
    assert_eq!(
        q.advance_to_flagged().map(|e| e.item.id.clone()).as_deref(),
        Some("t0")
    );
}

// ---- empty queue

#[test]
fn an_empty_queue_answers_nothing_and_survives_every_command() {
    let mut q = Queue::new();
    assert!(q.is_empty());
    assert!(q.current().is_none());
    assert!(q.next_entry().is_none());
    assert!(q.previous_entry().is_none());
    assert!(q.upcoming().is_empty());
    assert!(q.played().is_empty());
    assert!(q.advance().is_none());
    assert!(q.go_back().is_none());
    assert!(q.advance_to_flagged().is_none());
    assert!(q.jump_to(EntryId(0)).is_none());
    assert!(q.remove(EntryId(0)).is_none());
    q.move_entry(EntryId(0), 3);
    q.clear_upcoming();
    q.set_shuffle(true, &mut SplitMix64::new(2));
    q.set_shuffle(false, &mut SplitMix64::new(2));
    for repeat in [Repeat::All, Repeat::One, Repeat::Off] {
        q.set_repeat(repeat);
        assert!(!q.repeats_current());
        assert!(q.next_entry().is_none());
    }
    assert_eq!(q.position(), None);
    assert!(q.unshuffled_order().is_empty());
}

#[test]
fn setting_an_empty_list_empties_a_running_queue_and_a_start_beyond_the_end_is_clamped() {
    let mut q = filled(3, 1);
    q.set(&[], Some(5), true, &mut SplitMix64::new(1));
    assert!(q.is_empty());
    assert_eq!(q.position(), None);
    q.set(&songs(3), Some(50), false, &mut SplitMix64::new(1));
    assert_eq!(q.position(), Some(2));
    q.add_to_end(&[]);
    q.play_next(&[]);
    assert_eq!(ids(&q).len(), 3);
}

#[test]
fn add_to_end_and_play_next_into_an_empty_queue_start_it() {
    let mut q = Queue::new();
    q.play_next(&songs(2));
    assert_eq!(q.position(), Some(0));
    assert_eq!(cur(&q).as_deref(), Some("t0"));
    let mut q = Queue::new();
    q.add_to_end(&songs(2));
    assert_eq!(q.position(), Some(0));
}

// ---- stale ids after a refill

#[test]
fn ids_of_an_old_fill_do_nothing_in_the_new_one() {
    let mut q = filled(4, 1);
    let old: Vec<EntryId> = q.entries().iter().map(|e| e.id).collect();
    q.set(&songs(4), Some(0), false, &mut SplitMix64::new(1));
    for id in &old {
        assert!(q.jump_to(*id).is_none());
        assert!(q.remove(*id).is_none());
        q.move_entry(*id, 0);
    }
    assert_eq!(ids(&q), ["t0", "t1", "t2", "t3"]);
    assert_eq!(q.position(), Some(0));
    assert!(q.entries().iter().all(|e| !old.contains(&e.id)));
}

#[test]
fn a_removed_entry_cannot_be_jumped_to_and_its_undo_after_a_refill_does_not_double() {
    let mut q = filled(4, 0);
    let victim = q.entries()[2].id;
    let removed = q.remove(victim).expect("removed");
    assert!(q.jump_to(victim).is_none());
    q.reinsert(removed.clone());
    q.reinsert(removed);
    assert_eq!(ids(&q), ["t0", "t1", "t2", "t3"]);
}

// ---- the window of the server queue after a shift

#[test]
fn the_window_follows_the_running_song_as_it_shifts_and_always_contains_it() {
    let all: Vec<String> = (0..500).map(|i| format!("t{i}")).collect();
    for from in [0, 19, 20, 21, 299, 300, 301, 480, 499, 10_000] {
        let (part, at) = window(&all, from, HANDOVER_AT_MOST);
        assert_eq!(part.len(), HANDOVER_AT_MOST);
        let want = from.min(499);
        assert_eq!(part[at], all[want], "from {from}");
    }
    // A shift by one moves the cut by at most one.
    let (a, ia) = window(&all, 250, 200);
    let (b, ib) = window(&all, 251, 200);
    assert_eq!(ia, ib);
    assert_eq!(a[1], b[0]);
}

#[test]
fn the_window_edges_exactly_at_the_limit_and_with_nothing() {
    let exact: Vec<String> = (0..200).map(|i| format!("t{i}")).collect();
    assert_eq!(window(&exact, 199, 200), (exact.clone(), 199));
    let one_more: Vec<String> = (0..201).map(|i| format!("t{i}")).collect();
    let (part, at) = window(&one_more, 200, 200);
    assert_eq!(part.len(), 200);
    assert_eq!(part[at], "t200");
    assert_eq!(window(&exact, 5, 0), (Vec::new(), 0));
    assert_eq!(window(&[], 5, 10), (Vec::new(), 0));
    let (ids_out, ms) = save_arguments(&one_more, Some("gone"), -3.0);
    assert_eq!(ids_out.len(), 200);
    assert_eq!(ids_out[0], "t0");
    assert_eq!(ms, 0);
}
