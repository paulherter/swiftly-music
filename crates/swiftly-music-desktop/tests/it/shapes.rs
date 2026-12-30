//! The quiet shapes of a loading page, and the clock of the player.

use swiftly_music_desktop::desk::{ClockPace, Shapes, next_clock, seen_clock};

#[test]
fn a_quick_page_shows_no_shapes() {
    let mut s = Shapes::default();
    assert!(!s.at(true, 0.0));
    assert_eq!(s.next(), Some(300.0));
    assert!(!s.at(true, 299.0));
    assert!(!s.at(false, 299.5));
    assert_eq!(s.next(), None);
}

#[test]
fn shapes_that_came_stay_a_moment() {
    let mut s = Shapes::default();
    s.at(true, 0.0);
    assert!(s.at(true, 300.0));
    assert!(s.at(false, 320.0));
    assert_eq!(s.next(), Some(800.0));
    assert!(!s.at(false, 800.0));
}

#[test]
fn the_clock_stays_inside_the_song() {
    assert_eq!(seen_clock(-3.0, Some(200.0)), (0, Some(200), 0));
    assert_eq!(seen_clock(50.9, Some(200.0)), (50, Some(200), 255));
    assert_eq!(seen_clock(900.0, Some(200.0)), (200, Some(200), 1000));
    assert_eq!(seen_clock(12.0, None), (12, None, 0));
}

#[test]
fn the_clock_is_looked_at_when_a_digit_turns() {
    let sparing =
        |position, total, rate, width| next_clock(position, total, rate, width, ClockPace::SPARING);
    // Three minutes on a line of 360 pixels: a pixel is half a second, so the digits set the pace.
    let at = |position| sparing(position, Some(180.0), 1.0, 360.0);
    assert_eq!(at(12.0), 1005.0);
    assert_eq!(at(12.75), 255.0);
    // A short song on a long line moves in between, but never more often than four times a second.
    assert_eq!(sparing(12.0, Some(40.0), 1.0, 800.0), 250.0);
    assert_eq!(sparing(12.0, Some(150.0), 1.0, 600.0), 500.0);
    // Nothing known of the song, or it stands: once a second does.
    assert_eq!(sparing(3.5, None, 1.0, 0.0), 505.0);
    assert_eq!(sparing(3.5, Some(40.0), 0.0, 360.0), 1000.0);
}

#[test]
fn a_graphics_card_moves_the_time_line_as_smoothly_as_the_mac() {
    let at = |total, width| next_clock(12.0, Some(total), 1.0, width, ClockPace::SMOOTH);
    // Half a pixel at a time, ten times a second at most.
    assert_eq!(at(180.0, 360.0), 250.0);
    assert_eq!(at(40.0, 800.0), 100.0);
}
