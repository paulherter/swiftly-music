//! What a proof run takes from the environment.

use swiftly_music_desktop::nav::Route;
use swiftly_music_desktop::proof::{Step, Wish, is_local};

fn wish(server: &str, steps: &str) -> Result<Wish, String> {
    let steps = steps.to_owned();
    Wish::read(server.to_owned(), move |name| match name {
        "PNG" => Some("out.png".to_owned()),
        "STEPS" => Some(steps.clone()),
        _ => None,
    })
}

#[test]
fn only_this_computer_is_a_proof_server() {
    assert!(is_local("http://127.0.0.1:47533"));
    assert!(is_local("http://localhost:4533/"));
    for other in [
        "http://music.example.org",
        "https://127.0.0.1",
        "http://127.0.0.1.example.org:80",
        "http://127.0.0.1:80@example.org",
        "127.0.0.1",
    ] {
        assert!(!is_local(other), "{other}");
        assert!(wish(other, "").is_err());
    }
}

#[test]
fn steps_are_read_in_order() {
    let w = wish(
        "http://127.0.0.1:1",
        "album:al1 play menu:song:2:menu last scroll:300",
    );
    assert_eq!(
        w.map(|w| w.steps),
        Ok(vec![
            Step::Open(Route::Album("al1".to_owned())),
            Step::Play,
            Step::Menu("song:2:menu".to_owned()),
            Step::Last,
            Step::Scroll(300.0),
        ])
    );
    let asks = wish("http://127.0.0.1:1", "asks outside:album=frei requests");
    assert_eq!(
        asks.map(|w| w.steps),
        Ok(vec![
            Step::Asks(false),
            Step::Open(Route::Outside("album:frei".to_owned())),
            Step::Open(Route::Requests),
        ])
    );
    assert!(wish("http://127.0.0.1:1", "dance").is_err());
}

/// An invented support is for debug builds, the way to the support window for the feature that has the window.
#[test]
fn a_support_can_be_invented_for_a_picture_only() {
    let read = |step| wish("http://127.0.0.1:1", step).is_ok();
    assert_eq!(read("supporter"), cfg!(debug_assertions));
    let sells = cfg!(all(debug_assertions, feature = "share"));
    assert_eq!(read("support"), sells);
    assert_eq!(read("supportcomes"), sells);
}
