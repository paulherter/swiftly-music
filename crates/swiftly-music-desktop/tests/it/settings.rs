//! The settings: their words, their sliders, the user's own headers, the licences.

use swiftly_music_desktop::desk::put_header;
use swiftly_music_desktop::steps::{KNOB, Pull, Steps};
use swiftly_music_desktop::{licences, links, words};
use swiftly_music_vm::OwnHeader;

const BAND: Steps = Steps {
    least: -12,
    most: 12,
    upright: true,
};

#[test]
fn a_band_says_what_it_is_set_to() {
    assert_eq!(words::signed(0), "0");
    assert_eq!(words::signed(3), "+3");
    assert_eq!(words::signed(-12), "\u{2212}12");
    assert_eq!(words::short_frequency(31.0), "31");
    assert_eq!(words::short_frequency(16_000.0), "16k");
    assert_eq!(words::spoken_frequency(1000.0), "1 kHz");
}

#[test]
fn the_top_of_an_upright_slider_is_its_most() {
    let length = 238.0;
    assert_eq!(BAND.step(BAND.share_at(0.0, length)), 12);
    assert_eq!(BAND.step(BAND.share_at(length / 2.0, length)), 0);
    assert_eq!(BAND.step(BAND.share_at(length + 50.0, length)), -12);
}

#[test]
fn the_knob_stands_where_its_step_is_read() {
    for upright in [false, true] {
        let steps = Steps { upright, ..BAND };
        for step in steps.least..=steps.most {
            let middle = steps.knob_at(steps.share(step), 300.0) + KNOB / 2.0;
            assert_eq!(steps.step(steps.share_at(middle, 300.0)), step);
        }
    }
}

#[test]
fn a_click_moves_no_knob() {
    let mut pull = Pull::new((10.0, 100.0), 100.0, 104.0);
    assert!(!pull.follows((10.0, 100.0), true));
    // To the side is not along an upright slider.
    assert!(!pull.follows((60.0, 103.0), true));
    assert!(pull.follows((10.0, 110.0), true));
    // Once taken it stays taken, and the knob keeps its place under the pointer.
    assert!(pull.follows((10.0, 100.0), true));
    assert!((pull.knob(110.0) - 114.0).abs() < f32::EPSILON);
    // A press far from the knob brings it to the pointer.
    let far = Pull::new((10.0, 100.0), 100.0, 200.0);
    assert!((far.knob(110.0) - 110.0).abs() < f32::EPSILON);
}

fn header(name: &str, value: &str) -> OwnHeader {
    OwnHeader::new(name, value)
}

#[test]
fn a_header_is_replaced_in_its_place() {
    let mut all = vec![header("A", "1"), header("B", "2"), header("C", "3")];
    // The same name again, however it is written.
    put_header(&mut all, None, "b", "9");
    assert_eq!(all, [header("A", "1"), header("b", "9"), header("C", "3")]);
    // Another name with the stored value.
    put_header(&mut all, Some("b"), "D", "");
    assert_eq!(all, [header("A", "1"), header("D", "9"), header("C", "3")]);
    // A new one goes to the end, and one without a value goes nowhere.
    put_header(&mut all, None, "E", "5");
    put_header(&mut all, None, "F", "");
    assert_eq!(all.len(), 4);
    assert_eq!(all[3], header("E", "5"));
}

#[test]
fn every_licence_of_music_is_in_the_inventory() {
    let ids: Vec<_> = licences::parts().iter().map(|p| p.id.as_str()).collect();
    assert_eq!(
        ids,
        [
            "inter",
            "onest",
            "rust-core",
            "symphonia",
            "libopus",
            "lucide",
            "jellyfin-logo",
            "navidrome-logo",
            "noto-emoji"
        ]
    );
    for part in licences::parts() {
        assert!(part.texts().iter().all(Option::is_some), "{}", part.id);
    }
}

#[test]
fn a_report_names_this_app() {
    let address = links::report();
    assert!(address.starts_with("https://github.com/"));
    assert!(address.contains("Swiftly%20Music"));
}
