//! What the player bar leaves out as it gets narrower.

use swiftly_music_desktop::metric::{BarRules, EDGE, Layout};
use swiftly_music_desktop::steps::Raised;

/// Shuffle and repeat, the name of a device, the slider, the heart, the capsule.
fn rules(width: f32) -> [bool; 5] {
    let r = BarRules::of(width);
    [r.extras, r.named, r.slider, r.heart, r.capsule]
}

#[test]
fn shuffle_goes_first_then_the_slider_and_the_heart_last() {
    for (width, expected) in [
        (1120.0, [true, true, true, true, false]),
        (880.0, [true, true, true, true, false]),
        (879.0, [false, false, true, true, false]),
        (860.0, [false, false, true, true, false]),
        (859.0, [false, false, false, true, false]),
        (680.0, [false, false, false, true, false]),
        (679.0, [false, false, false, false, false]),
        (600.0, [false, false, false, false, false]),
        (599.0, [false, false, false, false, true]),
        (300.0, [false, false, false, false, true]),
    ] {
        assert_eq!(rules(width), expected, "{width}");
    }
}

#[test]
fn the_bar_lies_under_the_whole_window_with_and_without_a_column() {
    let factor = swiftly_desktop::desk::BASE_FACTOR;
    let window = 1280.0 / factor;
    let (closed, open) = (
        Layout::of(window, 800.0, false),
        Layout::of(window, 800.0, true),
    );
    assert!(open.column_beside && !closed.column_beside);
    assert!(open.page < closed.page);
    for lay in [closed, open] {
        assert_eq!(lay.bar_width, window - 2.0 * EDGE);
        assert_eq!(lay.bar, BarRules::of(lay.bar_width * factor));
    }
}

#[test]
fn a_narrow_window_folds_the_sidebar_and_lays_the_column_over_the_page() {
    let at = |seen: f32| Layout::of(seen / swiftly_desktop::desk::BASE_FACTOR, 800.0, true);
    assert!(at(1041.0).column_beside);
    assert!(!at(1039.0).column_beside);
    assert!(!at(761.0).folded);
    assert!(at(759.0).folded);
}

#[test]
fn the_slider_waits_for_the_pointer_on_its_way() {
    let mut raised = Raised::default();
    assert!(!raised.up(0.0));
    raised.pointer(false, true, 1000.0);
    assert!(raised.up(9000.0));
    raised.pointer(false, false, 9000.0);
    assert!(raised.up(9200.0));
    assert_eq!(raised.next(9200.0), Some(9250.0));
    // It has arrived on the slider.
    raised.pointer(true, true, 9200.0);
    assert!(raised.up(20_000.0));
    assert_eq!(raised.next(20_000.0), None);
    raised.pointer(true, false, 20_000.0);
    assert!(!raised.up(20_250.0));
}
