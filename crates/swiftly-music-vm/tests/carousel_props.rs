//! Properties of the carousel direction, the one pure rule of the player's animation.

use proptest::prelude::*;
use swiftly_music_vm::carousel_step;

proptest! {
    #[test]
    fn without_wrap_the_step_is_the_plain_distance(a in 0usize..1000, b in 0usize..1000, count in 0usize..1000) {
        let step = carousel_step(Some(a), Some(b), count, false);
        if a == b {
            prop_assert_eq!(step, None);
        } else {
            prop_assert_eq!(step, Some(b as i32 - a as i32));
        }
    }

    #[test]
    fn wrap_takes_the_short_way_and_lands_on_the_same_place(count in 2usize..200, a_seed in 0usize..200, b_seed in 0usize..200) {
        let (a, b) = (a_seed % count, b_seed % count);
        let step = carousel_step(Some(a), Some(b), count, true);
        if a == b {
            prop_assert_eq!(step, None);
        } else {
            let d = i64::from(step.unwrap());
            prop_assert!(2 * d.abs() <= count as i64, "not the short way: {d} of {count}");
            prop_assert_eq!((a as i64 + d).rem_euclid(count as i64), b as i64);
        }
    }

    // Going to the other place and back gives opposite steps, except for the exact half of a ring.
    #[test]
    fn the_way_back_is_the_opposite(count in 2usize..200, a_seed in 0usize..200, b_seed in 0usize..200, wrap in any::<bool>()) {
        let (a, b) = (a_seed % count, b_seed % count);
        prop_assume!(a != b && !(wrap && (2 * a.abs_diff(b)) == count));
        let there = carousel_step(Some(a), Some(b), count, wrap).unwrap();
        let back = carousel_step(Some(b), Some(a), count, wrap).unwrap();
        prop_assert_eq!(there, -back);
    }

    #[test]
    fn missing_places_give_no_step(a in any::<usize>(), b in any::<usize>(), count in any::<usize>(), wrap in any::<bool>()) {
        prop_assert_eq!(carousel_step(None, Some(b), count, wrap), None);
        prop_assert_eq!(carousel_step(Some(a), None, count, wrap), None);
    }

    #[test]
    fn absurd_sizes_never_panic(a in any::<usize>(), b in any::<usize>(), count in any::<usize>()) {
        let _ = carousel_step(Some(a), Some(b), count, true);
    }
}

#[test]
fn a_single_entry_ring_does_not_wrap() {
    assert_eq!(carousel_step(Some(0), Some(1), 1, true), Some(1));
    assert_eq!(carousel_step(Some(0), Some(0), 1, true), None);
}
