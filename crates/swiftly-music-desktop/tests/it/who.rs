//! When "Wer hört?" comes.

use swiftly_music::SourceKind;
use swiftly_music_desktop::desk::asks;
use swiftly_music_vm::{AccountRow, MusicService};

fn row(server: &str, name: &str, active: bool) -> AccountRow {
    AccountRow {
        key: format!("{server}|{name}"),
        user_name: name.to_owned(),
        server_name: server.to_owned(),
        server_description: String::new(),
        kind: SourceKind::Jellyfin,
        service: MusicService::Jellyfin,
        active,
        image_url: None,
        expired: false,
    }
}

#[test]
fn it_needs_two_people_and_somebody_signed_in() {
    let mara = row("a", "Mara", true);
    let jonas = row("a", "Jonas", false);
    assert!(asks(&[mara.clone(), jonas.clone()], true));
    assert!(!asks(&[mara.clone(), jonas.clone()], false));
    assert!(!asks(std::slice::from_ref(&mara), true));
    assert!(!asks(&[jonas, row("a", "Mara", false)], true));
    // The same name on two servers is one person.
    assert!(!asks(&[mara, row("b", " mara ", false)], true));
}
