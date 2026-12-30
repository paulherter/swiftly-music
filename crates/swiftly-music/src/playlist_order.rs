//! What a change to a playlist does to its order (`Playlistfolge.swift`), so the page stands right
//! at once before the server answers and an error can be undone exactly.

use std::collections::HashSet;

use crate::model::Track;

/// At most 50 ids per call: they stand in the address, and that has a length (Feishin's
/// `MAX_ITEMS_PER_PLAYLIST_ADD`).
pub const BUNDLE_SIZE: usize = 50;

/// One entry moves from `from` to the place `to` of the new order. An unknown `from` changes
/// nothing.
pub fn moved<T: Clone>(list: &[T], from: usize, to: usize) -> Vec<T> {
    if from >= list.len() {
        return list.to_vec();
    }
    let mut result = list.to_vec();
    let entry = result.remove(from);
    result.insert(to.min(result.len()), entry);
    result
}

/// Without the entries at these places.
pub fn without<T: Clone>(list: &[T], positions: &HashSet<usize>) -> Vec<T> {
    list.iter()
        .enumerate()
        .filter(|(i, _)| !positions.contains(i))
        .map(|(_, e)| e.clone())
        .collect()
}

/// Which of the new tracks are already in: then the app asks before it adds a second time.
pub fn already_in(new: &[Track], existing: &[Track]) -> Vec<Track> {
    let there: HashSet<&str> = existing.iter().map(|t| t.id.as_str()).collect();
    new.iter()
        .filter(|t| there.contains(t.id.as_str()))
        .cloned()
        .collect()
}

/// `list` in bundles of at most `size`, in their order.
pub fn bundles<T: Clone>(list: &[T], size: usize) -> Vec<Vec<T>> {
    list.chunks(size.max(1)).map(<[T]>::to_vec).collect()
}

/// `list` in bundles of at most [`BUNDLE_SIZE`].
pub fn standard_bundles<T: Clone>(list: &[T]) -> Vec<Vec<T>> {
    bundles(list, BUNDLE_SIZE)
}

/// A list `onMove` gives the target **before** taking out; the servers want the place in the new
/// order.
pub fn target_index(from: usize, before_index: usize) -> usize {
    if before_index > from {
        before_index - 1
    } else {
        before_index
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // "Verschieben und Entfernen ändern die Folge wie erwartet"
    #[test]
    fn move_and_remove_change_the_order_as_expected() {
        let l = ["a", "b", "c", "d"];
        assert_eq!(moved(&l, 0, 2), ["b", "c", "a", "d"]);
        assert_eq!(moved(&l, 3, 0), ["d", "a", "b", "c"]);
        assert_eq!(moved(&l, 9, 0), l);
        assert_eq!(without(&l, &HashSet::from([1, 3])), ["a", "c"]);
    }

    // "SwiftUI zählt das Ziel vor dem Herausnehmen"
    #[test]
    fn the_target_is_counted_before_taking_out() {
        assert_eq!(target_index(0, 3), 2);
        assert_eq!(target_index(3, 0), 0);
    }

    // "Bündel zu höchstens 50"
    #[test]
    fn bundles_of_at_most_fifty() {
        let all: Vec<u32> = (0..120).collect();
        let parts = standard_bundles(&all);
        assert_eq!(parts.iter().map(Vec::len).collect::<Vec<_>>(), [50, 50, 20]);
        assert!(standard_bundles::<u32>(&[]).is_empty());
    }

    // "Schon darin: nur die, die es gibt"
    #[test]
    fn already_in_only_those_that_are() {
        let t = |id: &str| Track::new(id, id);
        let there = [t("a"), t("b")];
        let found = already_in(&[t("b"), t("c")], &there);
        assert_eq!(
            found.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(),
            ["b"]
        );
    }
}

#[cfg(test)]
mod edge_tests {
    use super::*;

    #[test]
    fn move_edge_cases() {
        let empty: [u8; 0] = [];
        assert!(moved(&empty, 0, 0).is_empty());
        let l = ["a", "b", "c"];
        assert_eq!(moved(&l, 0, 99), ["b", "c", "a"]);
        assert_eq!(moved(&l, 1, 1), l);
        assert_eq!(moved(&l, 2, 0), ["c", "a", "b"]);
    }

    #[test]
    fn property_move_keeps_the_entries_and_is_undone_by_moving_back() {
        let l: Vec<u32> = (0..6).collect();
        for from in 0..6 {
            for to in 0..6 {
                let m = moved(&l, from, to);
                let mut sorted = m.clone();
                sorted.sort_unstable();
                assert_eq!(sorted, l);
                assert_eq!(m[to], l[from]);
                assert_eq!(moved(&m, to, from), l, "{from}->{to}");
            }
        }
    }

    #[test]
    fn property_swiftui_target_puts_the_entry_right_before_the_named_one() {
        let l: Vec<u32> = (0..6).collect();
        for from in 0..6usize {
            for before in 0..=6usize {
                if before == from || before == from + 1 {
                    // Dropped onto itself: nothing changes.
                    assert_eq!(moved(&l, from, target_index(from, before)), l);
                    continue;
                }
                let got = moved(&l, from, target_index(from, before));
                let mut want: Vec<u32> = l.iter().copied().filter(|x| *x != from as u32).collect();
                let at = if before == 6 {
                    want.len()
                } else {
                    want.iter().position(|x| *x == before as u32).unwrap()
                };
                want.insert(at, from as u32);
                assert_eq!(got, want, "from {from} before {before}");
            }
        }
    }

    #[test]
    fn without_ignores_unknown_positions_and_empty_sets() {
        let l = ["a", "b", "c"];
        assert_eq!(without(&l, &HashSet::new()), l);
        assert_eq!(without(&l, &HashSet::from([7])), l);
        assert!(without(&l, &HashSet::from([0, 1, 2])).is_empty());
    }

    #[test]
    fn bundles_of_size_zero_do_not_loop_or_panic() {
        assert_eq!(bundles(&[1, 2, 3], 0), vec![vec![1], vec![2], vec![3]]);
        assert_eq!(bundles(&[1, 2, 3], 10), vec![vec![1, 2, 3]]);
        assert_eq!(standard_bundles(&(0..50).collect::<Vec<u32>>()).len(), 1);
        assert_eq!(standard_bundles(&(0..51).collect::<Vec<u32>>()).len(), 2);
    }

    #[test]
    fn already_in_keeps_duplicates_of_the_new_list_and_handles_empty() {
        let t = |id: &str| Track::new(id, id);
        let there = [t("a")];
        assert_eq!(already_in(&[t("a"), t("a")], &there).len(), 2);
        assert!(already_in(&[], &there).is_empty());
        assert!(already_in(&[t("a")], &[]).is_empty());
    }
}
