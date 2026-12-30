//! Property test for the queue: whatever mix of edits runs, no song is lost or duplicated, the
//! running entry stays valid, and switching shuffle off restores the original order.
//! (New test; the Swift suite had only the fixed cases, ported in `src/queue.rs`.)

use std::collections::BTreeSet;

use proptest::prelude::*;
use swiftly_queue::item::QueueItem;
use swiftly_queue::queue::{EntryId, Queue, SplitMix64};

#[derive(Debug, Clone)]
enum Op {
    Shuffle(bool, u64),
    PlayNext(usize),
    AddToEnd(usize),
    AddByItself(usize),
    Remove(usize),
    Move(usize, i64),
    Advance,
    GoBack,
    Jump(usize),
    CycleRepeat,
    ClearUpcoming,
    SkipPlayable(usize),
}

fn op() -> impl Strategy<Value = Op> {
    prop_oneof![
        (any::<bool>(), any::<u64>()).prop_map(|(on, s)| Op::Shuffle(on, s)),
        (1usize..4).prop_map(Op::PlayNext),
        (1usize..4).prop_map(Op::AddToEnd),
        (1usize..4).prop_map(Op::AddByItself),
        any::<usize>().prop_map(Op::Remove),
        (any::<usize>(), -3i64..12).prop_map(|(i, t)| Op::Move(i, t)),
        Just(Op::Advance),
        Just(Op::GoBack),
        any::<usize>().prop_map(Op::Jump),
        Just(Op::CycleRepeat),
        Just(Op::ClearUpcoming),
        (2usize..5).prop_map(Op::SkipPlayable),
    ]
}

fn fresh(counter: &mut usize, n: usize) -> Vec<QueueItem> {
    (0..n)
        .map(|_| {
            *counter += 1;
            QueueItem::new("s", format!("n{counter}"))
        })
        .collect()
}

fn item_ids(q: &Queue) -> Vec<String> {
    q.entries().iter().map(|e| e.item.id.clone()).collect()
}

fn entry_ids(q: &Queue) -> Vec<EntryId> {
    q.entries().iter().map(|e| e.id).collect()
}

fn current_id(q: &Queue) -> Option<EntryId> {
    q.current().map(|e| e.id)
}

fn check_basics(q: &Queue, present: &BTreeSet<String>) {
    // No item lost or duplicated.
    let ids = item_ids(q);
    let as_set: BTreeSet<String> = ids.iter().cloned().collect();
    assert_eq!(ids.len(), as_set.len(), "duplicated item: {ids:?}");
    assert_eq!(&as_set, present, "lost or invented items");
    // Entry ids unique.
    let eids: BTreeSet<EntryId> = entry_ids(q).into_iter().collect();
    assert_eq!(eids.len(), q.entries().len());
    // The position is valid exactly when there is something to play.
    match q.position() {
        None => assert!(q.is_empty()),
        Some(p) => assert!(p < q.entries().len(), "position {p} out of range"),
    }
    assert_eq!(q.current().is_some(), !q.is_empty());
    assert_eq!(
        q.played().len() + q.upcoming().len() + usize::from(!q.is_empty()),
        q.entries().len()
    );
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(300))]

    #[test]
    fn edits_keep_every_song_exactly_once(
        initial in 0usize..8,
        start in proptest::option::of(0usize..10),
        shuffle_first in any::<bool>(),
        seed in any::<u64>(),
        ops in proptest::collection::vec(op(), 0..40),
    ) {
        let mut counter = 0;
        let items = fresh(&mut counter, initial);
        let mut rng = SplitMix64::new(seed);
        let mut q = Queue::new();
        q.set(&items, start, shuffle_first, &mut rng);

        // The oracle: which items are there, and their order without shuffling.
        let mut present: BTreeSet<String> = items.iter().map(|i| i.id.clone()).collect();
        let mut origin: Vec<String> = items.iter().map(|i| i.id.clone()).collect();
        check_basics(&q, &present);

        for op in ops {
            let before_current = current_id(&q);
            let before_ids = item_ids(&q);
            match op {
                Op::Shuffle(on, s) => {
                    let was = q.is_shuffled();
                    let prefix: Vec<EntryId> = match q.position() {
                        Some(p) => entry_ids(&q)[..=p].to_vec(),
                        None => Vec::new(),
                    };
                    q.set_shuffle(on, &mut SplitMix64::new(s));
                    prop_assert_eq!(q.is_shuffled(), on);
                    prop_assert_eq!(current_id(&q), before_current);
                    if !was && on {
                        // What played, and the running one, stay put.
                        prop_assert_eq!(&entry_ids(&q)[..prefix.len()], &prefix[..]);
                    }
                    if was && !on {
                        // Back to the original order, with every edit applied.
                        prop_assert_eq!(item_ids(&q), origin.clone());
                    }
                }
                Op::PlayNext(n) => {
                    let new = fresh(&mut counter, n);
                    let new_ids: Vec<String> = new.iter().map(|i| i.id.clone()).collect();
                    let running = q.current().map(|e| e.item.id.clone());
                    q.play_next(&new);
                    present.extend(new_ids.iter().cloned());
                    match running.and_then(|r| origin.iter().position(|o| *o == r)) {
                        Some(i) => { origin.splice(i + 1..i + 1, new_ids.clone()); }
                        None => { origin = if before_ids.is_empty() { new_ids.clone() } else { [origin.clone(), new_ids.clone()].concat() }; }
                    }
                    if before_current.is_some() {
                        prop_assert_eq!(current_id(&q), before_current);
                        // Right behind the running one, in the given order.
                        let p = q.position().unwrap();
                        let got: Vec<String> = q.entries()[p + 1..p + 1 + n].iter().map(|e| e.item.id.clone()).collect();
                        prop_assert_eq!(got, new_ids);
                    }
                }
                Op::AddToEnd(n) => {
                    let new = fresh(&mut counter, n);
                    let running = q.current().map(|e| e.item.id.clone());
                    let chosen: BTreeSet<String> = q.entries().iter().filter(|e| !e.by_itself).map(|e| e.item.id.clone()).collect();
                    q.add_to_end(&new);
                    let new_ids: Vec<String> = new.iter().map(|i| i.id.clone()).collect();
                    present.extend(new_ids.iter().cloned());
                    let place = origin.iter().rposition(|o| chosen.contains(o) || Some(o) == running.as_ref()).map_or(0, |i| i + 1);
                    origin.splice(place..place, new_ids.clone());
                    if before_current.is_some() {
                        prop_assert_eq!(current_id(&q), before_current);
                    }
                    // Together, in the given order, still to come; what follows is only what nobody chose.
                    let ids = item_ids(&q);
                    let first = ids.iter().position(|i| *i == new_ids[0]).unwrap();
                    prop_assert_eq!(&ids[first..first + n], &new_ids[..]);
                    prop_assert!(before_current.is_none() || first > q.position().unwrap());
                    prop_assert!(q.entries()[first + n..].iter().all(|e| e.by_itself));
                    // Nothing else changed its place.
                    let rest: Vec<String> = ids.into_iter().filter(|i| !new_ids.contains(i)).collect();
                    prop_assert_eq!(rest, before_ids);
                }
                Op::AddByItself(n) => {
                    let new = fresh(&mut counter, n);
                    q.add_by_itself(&new);
                    for i in &new {
                        present.insert(i.id.clone());
                        origin.push(i.id.clone());
                    }
                    let mut want = before_ids.clone();
                    want.extend(new.iter().map(|i| i.id.clone()));
                    prop_assert_eq!(item_ids(&q), want);
                }
                Op::Remove(i) => {
                    if !q.is_empty() {
                        let entry = q.entries()[i % q.entries().len()].clone();
                        let is_running = Some(entry.id) == before_current;
                        q.remove(entry.id);
                        if !is_running {
                            present.remove(&entry.item.id);
                            origin.retain(|o| *o != entry.item.id);
                        }
                        prop_assert_eq!(current_id(&q), before_current);
                    }
                }
                Op::Move(i, to) => {
                    if !q.is_empty() {
                        let id = q.entries()[i % q.entries().len()].id;
                        q.move_entry(id, to);
                        prop_assert_eq!(current_id(&q), before_current);
                        // Only upcoming entries move: what played stays in place.
                        let p = q.position().unwrap();
                        prop_assert_eq!(&item_ids(&q)[..=p], &before_ids[..=p]);
                        // Unshuffled, the play order is the original order: the move stays
                        // when shuffle goes on and off again. Shuffled, the original is untouched.
                        if !q.is_shuffled() {
                            origin = item_ids(&q);
                        }
                    }
                }
                Op::Advance => {
                    let expected = q.next_entry().map(|e| e.id);
                    let got = q.advance().map(|e| e.id);
                    prop_assert_eq!(got, expected);
                    if expected.is_none() {
                        prop_assert_eq!(current_id(&q), before_current);
                    }
                }
                Op::GoBack => {
                    let expected = q.previous_entry().map(|e| e.id);
                    let got = q.go_back().map(|e| e.id);
                    prop_assert_eq!(got, expected);
                    if expected.is_none() {
                        prop_assert_eq!(current_id(&q), before_current);
                    }
                }
                Op::Jump(i) => {
                    if !q.is_empty() {
                        let id = q.entries()[i % q.entries().len()].id;
                        prop_assert_eq!(q.jump_to(id).map(|e| e.id), Some(id));
                    }
                }
                Op::CycleRepeat => {
                    let r = q.repeat();
                    q.cycle_repeat();
                    prop_assert_eq!(q.repeat(), r.next());
                    prop_assert_eq!(current_id(&q), before_current);
                }
                Op::ClearUpcoming => {
                    for e in q.upcoming() {
                        present.remove(&e.item.id);
                        origin.retain(|o| *o != e.item.id);
                    }
                    q.clear_upcoming();
                    prop_assert!(q.upcoming().is_empty());
                    prop_assert_eq!(current_id(&q), before_current);
                }
                Op::SkipPlayable(k) => {
                    let playable = |i: &QueueItem| i.id[1..].parse::<usize>().unwrap_or(0) % k == 0;
                    let start = q.position();
                    match q.advance_to_playable(playable).map(|e| (e.id, e.item.clone())) {
                        Some((id, item)) => {
                            prop_assert!(playable(&item));
                            prop_assert_eq!(current_id(&q), Some(id));
                            prop_assert_ne!(Some(id), before_current);
                        }
                        None => {
                            // Nothing playable: the place stays.
                            prop_assert_eq!(q.position(), start);
                            prop_assert_eq!(current_id(&q), before_current);
                        }
                    }
                }
            }
            check_basics(&q, &present);
        }

        // Finally: shuffle off restores the original order from any state.
        if q.is_shuffled() {
            let running = current_id(&q);
            q.set_shuffle(false, &mut SplitMix64::new(0));
            prop_assert_eq!(item_ids(&q), origin);
            prop_assert_eq!(current_id(&q), running);
        }
    }
}
