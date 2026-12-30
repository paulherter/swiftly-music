//! Where the songs on this computer may go, and which refusals are final.

use std::path::Path;

use swiftly_music_desktop::downloads::{inside, is_final};

#[test]
fn a_file_stays_in_the_folder_of_the_app() {
    let root = Path::new("data");
    assert_eq!(
        inside(root, "music/a1/song.flac"),
        Some(root.join("music/a1/song.flac"))
    );
    for out in ["", "/etc/passwd", "../song.flac", "music/../../song.flac"] {
        assert_eq!(inside(root, out), None, "{out}");
    }
}

#[test]
fn only_a_real_no_of_the_server_is_final() {
    assert!(is_final(404));
    assert!(is_final(410));
    for later in [200, 401, 403, 408, 429, 500, 503] {
        assert!(!is_final(later), "{later}");
    }
}
