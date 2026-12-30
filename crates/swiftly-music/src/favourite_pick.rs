//! **"Add to playlist" offers the favourite songs at the top** (`Lieblingsauswahl.swift`), for an
//! album, a playlist, an artist or several tracks.
//!
//! One tap gives a heart to all tracks that have none yet. If all have one already, the row reads
//! "Remove from favourite songs" and takes it from all, for more than one track only after a
//! question, because something is lost that one set singly. For a single track the row is not
//! there: the heart is on the track itself.

use std::collections::HashSet;

/// What the row offers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FavouriteOffer {
    /// The tracks that have no heart yet: only those go to the server.
    Add(Vec<String>),
    /// All of them; each has a heart already.
    Remove(Vec<String>),
}

impl FavouriteOffer {
    /// The ids the call concerns.
    pub fn ids(&self) -> &[String] {
        match self {
            Self::Add(ids) | Self::Remove(ids) => ids,
        }
    }

    /// Whether the call sets (`true`) or clears hearts.
    pub fn on(&self) -> bool {
        matches!(self, Self::Add(_))
    }

    /// Removing asks first as soon as it hits more than one track.
    pub fn needs_confirmation(&self) -> bool {
        matches!(self, Self::Remove(ids) if ids.len() > 1)
    }
}

/// What the row offers; `None` for a single track (double entries of a playlist count once).
pub fn offer(ids: &[String], is_favourite: impl Fn(&str) -> bool) -> Option<FavouriteOffer> {
    let mut seen: HashSet<&str> = HashSet::new();
    let unique: Vec<String> = ids
        .iter()
        .filter(|id| seen.insert(id.as_str()))
        .cloned()
        .collect();
    if unique.len() <= 1 {
        return None;
    }
    let without_heart: Vec<String> = unique
        .iter()
        .filter(|id| !is_favourite(id))
        .cloned()
        .collect();
    Some(if without_heart.is_empty() {
        FavouriteOffer::Remove(unique)
    } else {
        FavouriteOffer::Add(without_heart)
    })
}

/// **Jellyfin knows only one track per call**: so many run at once. An album of 20 tracks then
/// needs three rounds instead of twenty, and the server does not get twenty at once.
pub const CONCURRENT: usize = 8;

/// **Subsonic takes many `id` in one call**: so many per call, to keep the address short enough.
pub const PER_CALL: usize = 50;

/// `values` in bundles of at most `n`, in their order. `n == 0` gives one bundle with everything.
pub fn bundles<T: Clone>(values: &[T], n: usize) -> Vec<Vec<T>> {
    if n == 0 {
        return vec![values.to_vec()];
    }
    values.chunks(n).map(<[T]>::to_vec).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| (*s).to_string()).collect()
    }

    // "Ein einzelnes Lied: keine Zeile, auch nicht doppelt in der Playlist"
    #[test]
    fn a_single_track_has_no_row_also_not_twice_in_a_playlist() {
        assert_eq!(offer(&ids(&["l1"]), |_| false), None);
        assert_eq!(offer(&ids(&["l1", "l1"]), |_| true), None);
        assert_eq!(offer(&[], |_| false), None);
    }

    // "Hinzufügen schickt nur die ohne Herz, in ihrer Reihenfolge"
    #[test]
    fn add_sends_only_those_without_a_heart_in_their_order() {
        let hearts = ["l2"];
        let a = offer(&ids(&["l1", "l2", "l3", "l1"]), |id| hearts.contains(&id));
        assert_eq!(a, Some(FavouriteOffer::Add(ids(&["l1", "l3"]))));
        let a = a.expect("offer");
        assert!(a.on());
        assert!(!a.needs_confirmation());
    }

    // "Haben alle ein Herz: Entfernen für alle, ab zwei mit Rückfrage"
    #[test]
    fn all_with_a_heart_remove_for_all_with_a_question_from_two() {
        let a = offer(&ids(&["l1", "l2", "l2"]), |_| true).expect("offer");
        assert_eq!(a, FavouriteOffer::Remove(ids(&["l1", "l2"])));
        assert!(!a.on());
        assert!(a.needs_confirmation());
    }

    // "Bündel: Reihenfolge bleibt, das letzte ist kürzer"
    #[test]
    fn bundles_keep_the_order_the_last_is_shorter() {
        let all: Vec<u32> = (1..=20).collect();
        let b = bundles(&all, CONCURRENT);
        assert_eq!(b.iter().map(Vec::len).collect::<Vec<_>>(), [8, 8, 4]);
        assert_eq!(b.concat(), all);
        assert!(bundles::<u32>(&[], CONCURRENT).is_empty());
        // Subsonic: 120 tracks are three calls of `star`.
        let many: Vec<u32> = (1..=120).collect();
        assert_eq!(bundles(&many, PER_CALL).len(), 3);
    }
}

#[cfg(test)]
mod edge_tests {
    use super::*;
    use std::cell::RefCell;
    use std::collections::HashSet;

    fn ids(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| (*s).to_string()).collect()
    }

    #[test]
    fn none_hearted_offers_add_for_all_without_confirmation() {
        let a = offer(&ids(&["a", "b"]), |_| false).expect("offer");
        assert_eq!(a, FavouriteOffer::Add(ids(&["a", "b"])));
        assert_eq!(a.ids(), ids(&["a", "b"]).as_slice());
        assert!(a.on() && !a.needs_confirmation());
    }

    #[test]
    fn two_distinct_tracks_with_hearts_ask_before_removing_but_dupes_of_one_do_not_offer() {
        assert!(
            offer(&ids(&["a", "b"]), |_| true)
                .unwrap()
                .needs_confirmation()
        );
        assert_eq!(offer(&ids(&["a", "a", "a"]), |_| true), None);
    }

    #[test]
    fn toggling_twice_returns_to_the_start_state_also_when_the_server_call_is_applied_late() {
        // The local set stands for the hearts the app shows (queued offline, applied at once).
        let hearts = RefCell::new(HashSet::from(["b".to_string()]));
        let list = ids(&["a", "b", "c", "a"]);
        let is_fav = |id: &str| hearts.borrow().contains(id);

        let first = offer(&list, is_fav).expect("offer");
        assert_eq!(first, FavouriteOffer::Add(ids(&["a", "c"])));
        hearts.borrow_mut().extend(first.ids().iter().cloned());

        let second = offer(&list, |id| hearts.borrow().contains(id)).expect("offer");
        assert_eq!(second, FavouriteOffer::Remove(ids(&["a", "b", "c"])));
        assert!(second.needs_confirmation());
        for id in second.ids() {
            hearts.borrow_mut().remove(id);
        }

        let third = offer(&list, |id| hearts.borrow().contains(id)).expect("offer");
        assert_eq!(third, FavouriteOffer::Add(ids(&["a", "b", "c"])));
    }

    #[test]
    fn property_offer_ids_are_unique_in_first_seen_order() {
        let list = ids(&["c", "a", "c", "b", "a"]);
        for mask in 0..8u8 {
            let hearts: Vec<&str> = ["a", "b", "c"]
                .iter()
                .enumerate()
                .filter(|(i, _)| mask & (1 << i) != 0)
                .map(|(_, s)| *s)
                .collect();
            let o = offer(&list, |id| hearts.contains(&id)).expect("offer");
            let got = o.ids().to_vec();
            let mut seen = HashSet::new();
            assert!(got.iter().all(|x| seen.insert(x.clone())));
            match &o {
                FavouriteOffer::Add(v) => assert!(v.iter().all(|x| !hearts.contains(&x.as_str()))),
                FavouriteOffer::Remove(v) => assert_eq!(v, &ids(&["c", "a", "b"])),
            }
        }
    }

    #[test]
    fn bundles_edge_cases() {
        assert_eq!(bundles(&[1, 2, 3], 0), vec![vec![1, 2, 3]]);
        assert_eq!(bundles::<u8>(&[], 0), vec![Vec::<u8>::new()]);
        assert_eq!(bundles(&[1, 2, 3], 3), vec![vec![1, 2, 3]]);
        assert_eq!(bundles(&[1, 2, 3], 99).len(), 1);
    }
}
