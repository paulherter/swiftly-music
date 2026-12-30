//! Property and edge-case tests for the small pure modules of the Music core.

use std::collections::HashSet;

use proptest::prelude::*;
use swiftly_music::favourite_pick::{self, FavouriteOffer};
use swiftly_music::frequency::rank_by_frequency;
use swiftly_music::playlist_order as order;
use swiftly_music::recent_cache::RecentCache;
use swiftly_music::time_format;

proptest! {
    // The cache never exceeds its limit, and the last `limit` distinct keys inserted are present.
    #[test]
    fn recent_cache_matches_a_lru_model(limit in 0usize..6, ops in prop::collection::vec((0u8..8, any::<bool>()), 0..60)) {
        let mut cache = RecentCache::new(limit);
        let cap = limit.max(1);
        prop_assert_eq!(cache.limit(), cap);
        let mut model: Vec<(u8, u32)> = Vec::new(); // oldest first
        for (i, (key, is_get)) in ops.into_iter().enumerate() {
            let i = i as u32;
            if is_get {
                let got = cache.get(&key).copied();
                let want = model.iter().position(|(k, _)| *k == key).map(|p| {
                    let e = model.remove(p);
                    model.push(e);
                    e.1
                });
                prop_assert_eq!(got, want);
            } else {
                cache.insert(key, i);
                if let Some(p) = model.iter().position(|(k, _)| *k == key) {
                    model.remove(p);
                }
                model.push((key, i));
                while model.len() > cap {
                    model.remove(0);
                }
            }
            prop_assert_eq!(cache.len(), model.len());
            prop_assert!(cache.len() <= cap);
        }
        cache.clear();
        prop_assert!(cache.is_empty());
    }

    #[test]
    fn moved_is_a_permutation_and_lands_at_the_target(len in 0usize..30, from in 0usize..40, to in 0usize..40) {
        let list: Vec<usize> = (0..len).collect();
        let out = order::moved(&list, from, to);
        let mut sorted = out.clone();
        sorted.sort_unstable();
        prop_assert_eq!(sorted, list.clone());
        if from < len {
            prop_assert_eq!(out[to.min(len - 1)], from);
        } else {
            prop_assert_eq!(out, list);
        }
    }

    // `target_index` turns the "before" slot of a drag into the final index.
    #[test]
    fn target_index_puts_the_entry_before_its_neighbour(len in 2usize..20, from_seed in 0usize..100, before_seed in 0usize..100) {
        let from = from_seed % len;
        let before = before_seed % (len + 1);
        prop_assume!(before != from && before != from + 1);
        let list: Vec<usize> = (0..len).collect();
        let out = order::moved(&list, from, order::target_index(from, before));
        let pos = out.iter().position(|v| *v == from).unwrap();
        let next = out.get(pos + 1).copied();
        prop_assert_eq!(next, if before == len { None } else { Some(before) });
    }

    #[test]
    fn without_removes_exactly_those_positions(len in 0usize..30, cut in prop::collection::hash_set(0usize..40, 0..10)) {
        let list: Vec<usize> = (0..len).collect();
        let out = order::without(&list, &cut);
        let expect: Vec<usize> = list.iter().copied().filter(|i| !cut.contains(i)).collect();
        prop_assert_eq!(out, expect);
    }

    #[test]
    fn bundles_concatenate_back_and_respect_the_size(len in 0usize..300, size in 0usize..60) {
        let list: Vec<usize> = (0..len).collect();
        for chunks in [order::bundles(&list, size), favourite_pick::bundles(&list, size)] {
            let flat: Vec<usize> = chunks.iter().flatten().copied().collect();
            prop_assert_eq!(flat, list.clone());
            if size > 0 {
                prop_assert!(chunks.iter().all(|c| !c.is_empty() && c.len() <= size));
            }
        }
        let std = order::standard_bundles(&list);
        prop_assert!(std.iter().all(|c| c.len() <= order::BUNDLE_SIZE));
    }

    #[test]
    fn favourite_offer_invariants(ids in prop::collection::vec(0u8..6, 0..12), hearts in prop::collection::hash_set(0u8..6, 0..6)) {
        let ids: Vec<String> = ids.iter().map(|i| format!("t{i}")).collect();
        let is_fav = |id: &str| hearts.iter().any(|h| format!("t{h}") == id);
        let unique: HashSet<&String> = ids.iter().collect();
        match favourite_pick::offer(&ids, is_fav) {
            None => prop_assert!(unique.len() <= 1),
            Some(o) => {
                prop_assert!(unique.len() > 1);
                prop_assert!(o.ids().iter().collect::<HashSet<_>>().len() == o.ids().len());
                match &o {
                    FavouriteOffer::Add(v) => {
                        prop_assert!(v.iter().all(|id| !is_fav(id)));
                        prop_assert!(o.on() && !o.needs_confirmation());
                    }
                    FavouriteOffer::Remove(v) => {
                        prop_assert!(v.iter().all(|id| is_fav(id)));
                        prop_assert!(!o.on() && o.needs_confirmation());
                    }
                }
            }
        }
    }

    #[test]
    fn rank_by_frequency_is_sorted_distinct_and_stable(values in prop::collection::vec("[abc]{0,1}", 0..40)) {
        let ranked = rank_by_frequency(&values);
        let count = |s: &String| values.iter().filter(|v| *v == s).count();
        prop_assert!(!ranked.iter().any(String::is_empty));
        prop_assert_eq!(ranked.iter().collect::<HashSet<_>>().len(), ranked.len());
        for w in ranked.windows(2) {
            let (a, b) = (count(&w[0]), count(&w[1]));
            prop_assert!(a >= b);
            if a == b {
                let first = |s: &String| values.iter().position(|v| v == s).unwrap();
                prop_assert!(first(&w[0]) < first(&w[1]));
            }
        }
    }

    #[test]
    fn duration_never_panics_and_round_trips(secs in any::<f64>()) {
        let text = time_format::duration(secs);
        let parts: Vec<u64> = text.split(':').map(|p| p.parse().unwrap()).collect();
        prop_assert!(parts.len() == 2 || parts.len() == 3);
        prop_assert!(parts[1..].iter().all(|p| *p < 60));
        let _ = time_format::remaining(secs);
        let _ = time_format::minutes(secs);
        for locale in ["de", "de_DE", "en-US", "", "zz"] {
            prop_assert!(!time_format::spoken(secs, locale).contains(':'));
        }
    }

    #[test]
    fn duration_is_exact_for_whole_seconds(s in 0u64..10_000_000) {
        let text = time_format::duration(s as f64);
        let mut total = 0u64;
        for p in text.split(':') {
            total = total * 60 + p.parse::<u64>().unwrap();
        }
        prop_assert_eq!(total, s);
    }
}

#[test]
fn time_format_edges() {
    assert_eq!(time_format::duration(59.999), "0:59");
    assert_eq!(time_format::duration(3600.0), "1:00:00");
    assert_eq!(time_format::duration(f64::INFINITY), "0:00");
    assert_eq!(time_format::duration(1e300), time_format::duration(1e300));
    assert_eq!(time_format::remaining(0.0), "\u{2212}0:00");
    assert_eq!(time_format::minutes(f64::NAN), 0);
    assert_eq!(time_format::minutes(29.0), 1);
    assert_eq!(time_format::minutes(90.0), 2);
    assert_eq!(time_format::spoken(0.0, "de"), "0 Sekunden");
    assert_eq!(time_format::spoken(1.0, "de"), "1 Sekunde");
    assert_eq!(time_format::spoken(60.0, "en"), "1 minute, 0 seconds");
    assert_eq!(time_format::spoken(3600.0, "en"), "1 hour, 0 minutes");
    assert_eq!(time_format::spoken(7200.0, "DE-at"), "2 Stunden, 0 Minuten");
}

#[test]
fn frequency_handles_unicode_and_case() {
    let v: Vec<String> = ["Ärzte", "ärzte", "Ärzte", "日本", "日本", "😀"]
        .iter()
        .map(|s| (*s).to_string())
        .collect();
    assert_eq!(rank_by_frequency(&v), ["Ärzte", "日本", "ärzte", "😀"]);
}
