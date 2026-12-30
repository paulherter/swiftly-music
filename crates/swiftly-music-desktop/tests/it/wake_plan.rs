//! The window wakes for the moments it planned.

use swiftly_music_desktop::wake_plan::WakePlan;

const RETRY: f64 = 1000.0;

/// The player's clock says "in a quarter of a second" whenever it is asked.
fn clock(now: f64) -> Option<f64> {
    Some(now + 250.0)
}

#[test]
fn a_moment_that_moves_on_when_asked_still_comes() {
    let mut wake = WakePlan::default();
    let (due, at) = wake.plan(0.0, clock(0.0), RETRY);
    assert_eq!((due, at), (false, Some(250.0)));
    // The event loop wakes there and asks again.
    assert!(wake.plan(250.1, clock(250.1), RETRY).0);
    wake.drawn();
    assert_eq!(wake.plan(251.0, clock(251.0), RETRY), (false, Some(501.0)));
}

#[test]
fn events_in_between_do_not_push_it_away() {
    let mut wake = WakePlan::default();
    let frames = (0..100)
        .map(|i| f64::from(i) * 100.0)
        .filter(|&now| {
            let due = wake.plan(now, clock(now), RETRY).0;
            if due {
                wake.drawn();
            }
            due
        })
        .count();
    assert!((25..=40).contains(&frames), "{frames}");
}

#[test]
fn a_frame_that_never_came_is_asked_for_again_and_nothing_planned_sleeps() {
    let mut wake = WakePlan::default();
    assert_eq!(wake.plan(5.0, None, RETRY), (false, None));
    assert_eq!(wake.plan(10.0, Some(10.0), RETRY), (true, Some(1010.0)));
    assert!(!wake.plan(500.0, None, RETRY).0);
    assert!(wake.plan(1010.0, None, RETRY).0);
    wake.drawn();
    assert_eq!(wake.plan(1011.0, None, RETRY), (false, None));
}
