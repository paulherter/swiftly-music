#![allow(clippy::expect_used, clippy::clone_on_ref_ptr)]

//! A heart set while the server is out of reach: it stays, waits with its account, and is sent once; the newest wins.

mod common;

use std::sync::Arc;

use common::{RecordingSink, Rig, music, now, rig_with};
use swiftly_l10n::Locale;
use swiftly_music::model::SourceKind;
use swiftly_music::source::FavouriteTarget;
use swiftly_music::{AccountKey, MockSource, MusicError, MusicSource};
use swiftly_music_vm::{AlbumIntent, AlbumScreen, AlbumVm, Heart, MusicAccount, StoredMode};
use swiftly_net::{ErrorKind, MockTransport, TransportReason};

fn away() -> Option<MusicError> {
    Some(MusicError::Net(ErrorKind::Transport(
        TransportReason::NoHttpResponse,
    )))
}

fn page(rig: &Rig) -> AlbumVm<MockTransport> {
    let vm = AlbumVm::new(
        rig.core.clone(),
        Locale::parse("de"),
        "a1",
        Arc::new(RecordingSink::default()),
        now(),
    );
    vm.send(AlbumIntent::Load);
    rig.spawner.run_all();
    vm
}

/// The album's heart, and the second song's.
fn hearts(vm: &AlbumVm<MockTransport>) -> (bool, bool) {
    match &vm.view().screen {
        AlbumScreen::Loaded { head, rows } => (head.favourite, rows[1].favourite),
        other => panic!("expected Loaded, got {other:?}"),
    }
}

fn tap(rig: &Rig, vm: &AlbumVm<MockTransport>, heart: Heart) {
    vm.send(AlbumIntent::ToggleFavourite(heart));
    rig.spawner.run_all();
}

fn sent(source: &MockSource) -> Vec<String> {
    source
        .calls()
        .into_iter()
        .filter(|c| c.starts_with("set_favourite"))
        .collect()
}

#[test]
fn a_heart_without_a_network_stays_and_is_sent_once_later() {
    let (rig, source) = rig_with(music());
    let vm = page(&rig);
    source.fail_call("set_favourite", away());
    tap(&rig, &vm, Heart::Track(1));
    tap(&rig, &vm, Heart::Album);
    assert_eq!(hearts(&vm), (true, true), "they do not jump back");
    assert_eq!(vm.view().notice, None);
    // The server does not know them yet: a page read now shows them all the same.
    assert_eq!(hearts(&page(&rig)), (true, true));

    source.fail_call("set_favourite", None);
    let before = sent(&source).len();
    tap(&rig, &vm, Heart::Track(0));
    assert_eq!(
        sent(&source)[before..],
        [
            "set_favourite track:t1 false",
            "set_favourite track:t2 true",
            "set_favourite album:a1 true"
        ]
    );
    let store = rig.core.active_store().expect("store");
    assert!(store.load_hearts().is_empty());
    tap(&rig, &vm, Heart::Track(0));
    assert_eq!(sent(&source).len(), before + 4, "only once");
}

#[test]
fn a_page_the_server_answers_sends_what_waited_and_one_it_does_not_answer_sends_nothing() {
    let (rig, source) = rig_with(music());
    let vm = page(&rig);
    source.fail_call("set_favourite", away());
    tap(&rig, &vm, Heart::Track(1));
    let before = sent(&source).len();

    // Only the server was away, the device's network never changed. Still away: no attempt.
    source.fail_call("album", away());
    page(&rig);
    assert_eq!(sent(&source).len(), before);

    source.fail_call("album", None);
    source.fail_call("set_favourite", None);
    page(&rig);
    assert_eq!(sent(&source)[before..], ["set_favourite track:t2 true"]);
    let store = rig.core.active_store().expect("store");
    assert!(store.load_hearts().is_empty());
    page(&rig);
    assert_eq!(sent(&source).len(), before + 1, "only once");
}

#[test]
fn the_newest_choice_is_the_one_that_is_sent() {
    let (rig, source) = rig_with(music());
    let vm = page(&rig);
    source.fail_call("set_favourite", away());
    tap(&rig, &vm, Heart::Track(1));
    tap(&rig, &vm, Heart::Track(1));
    let store = rig.core.active_store().expect("store");
    assert_eq!(
        store.load_hearts(),
        [(FavouriteTarget::Track("t2".into()), false)]
    );
    // Set again with the server there: nothing old may follow.
    source.fail_call("set_favourite", None);
    let before = sent(&source).len();
    tap(&rig, &vm, Heart::Track(1));
    assert_eq!(sent(&source)[before..], ["set_favourite track:t2 true"]);
    assert!(store.load_hearts().is_empty());
}

#[test]
fn hearts_wait_for_their_own_account() {
    let (rig, first) = rig_with(music());
    let vm = page(&rig);
    first.fail_call("set_favourite", away());
    tap(&rig, &vm, Heart::Track(1));
    first.fail_call("set_favourite", None);
    let before = sent(&first).len();

    let second = Arc::new(MockSource::new(
        SourceKind::Subsonic,
        AccountKey::new("https://music.example.org", "ben"),
        "ben",
    ));
    let other = MusicAccount::Subsonic {
        server: "https://music.example.org".into(),
        user: "ben".into(),
        password: "pw".into(),
        api_key: None,
        mode: StoredMode::Token,
        server_name: "Navidrome".into(),
        server_description: "Navidrome 0.64.0".into(),
    };
    let dynamic: Arc<dyn MusicSource> = second.clone();
    rig.core.adopt(other, dynamic);
    rig.spawner.run_all();
    assert!(sent(&second).is_empty(), "not the other account's heart");
    assert_eq!(sent(&first).len(), before, "nor while it is not active");

    let dynamic: Arc<dyn MusicSource> = first.clone();
    rig.core.adopt(common::account(), dynamic);
    rig.spawner.run_all();
    assert_eq!(sent(&first)[before..], ["set_favourite track:t2 true"]);
}

#[test]
fn a_kept_heart_the_server_refuses_for_good_is_dropped_and_trouble_keeps_it() {
    let (rig, source) = rig_with(music());
    let vm = page(&rig);
    source.fail_call("set_favourite", away());
    tap(&rig, &vm, Heart::Track(1));
    let store = rig.core.active_store().expect("store");
    let again = || {
        let dynamic: Arc<dyn MusicSource> = source.clone();
        rig.core.adopt(common::account(), dynamic);
        rig.spawner.run_all();
        store.load_hearts().len()
    };
    source.fail_call("set_favourite", Some(MusicError::Http { status: 503 }));
    assert_eq!(again(), 1);
    source.fail_call("set_favourite", Some(MusicError::Http { status: 401 }));
    assert_eq!(again(), 1);
    source.fail_call("set_favourite", Some(MusicError::NotFound));
    assert_eq!(again(), 0);
    assert!(!hearts(&vm).1, "the heart tells the truth again");
}

#[test]
fn a_heart_on_its_way_for_one_account_does_not_block_the_next_accounts() {
    let (rig, first) = rig_with(music());
    let mine = page(&rig);
    let second =
        Arc::new(music().with_account(AccountKey::new("https://music.example.org", "ben")));
    let other = MusicAccount::Subsonic {
        server: "https://music.example.org".into(),
        user: "ben".into(),
        password: "pw".into(),
        api_key: None,
        mode: StoredMode::Token,
        server_name: "Navidrome".into(),
        server_description: "Navidrome 0.64.0".into(),
    };
    let adopt = |account: MusicAccount, source: &Arc<MockSource>| {
        let dynamic: Arc<dyn MusicSource> = source.clone();
        rig.core.adopt(account, dynamic);
    };
    adopt(other.clone(), &second);
    let theirs = page(&rig);
    adopt(common::account(), &first);
    rig.spawner.run_all();

    // Same server, same song id: the first request has not been answered when the account changes.
    mine.send(AlbumIntent::ToggleFavourite(Heart::Track(1)));
    adopt(other, &second);
    tap(&rig, &theirs, Heart::Track(1));
    assert_eq!(sent(&first).len(), 1);
    assert_eq!(sent(&second).len(), 1, "the second account's tap went out");
}
