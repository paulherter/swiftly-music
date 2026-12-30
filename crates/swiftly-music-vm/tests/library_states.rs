#![allow(clippy::expect_used, clippy::clone_on_ref_ptr)]
//! The library view model as a state machine: loading, empty, failed, offline, loaded; paging
//! appends without a duplicate and stops cleanly; the bell rings exactly when the view changed.

mod common;

use std::collections::HashSet;
use std::future::Future;
use std::pin::pin;
use std::sync::Arc;
use std::task::{Context, Poll, Waker};

use common::{RecordingSink, Rig, music, rig_with};
use swiftly_l10n::Locale;
use swiftly_music::model::{Artist, CollectionKind, CollectionRef, SourceKind, Track};
use swiftly_music::offline::{Directory, StoredFile};
use swiftly_music::source::PlayKind;
use swiftly_music::{AccountKey, MockSource, MusicError};
use swiftly_music_vm::{LibraryCapsule, LibraryIntent, LibraryScreen, LibraryVm, ListEnd};
use swiftly_net::{ErrorKind, MockTransport};

type Vm = LibraryVm<MockTransport>;

fn empty_source() -> MockSource {
    MockSource::new(
        SourceKind::Subsonic,
        AccountKey::new("https://music.example.org", "anna"),
        "anna",
    )
}

fn many_songs(n: usize) -> MockSource {
    empty_source().with_tracks(
        (0..n)
            .map(|i| Track::new(format!("t{i:03}"), format!("Song {i:03}")))
            .collect(),
    )
}

fn vm_of(rig: &Rig) -> Vm {
    LibraryVm::new(
        rig.core.clone(),
        Locale::parse("de"),
        Arc::new(RecordingSink::default()),
    )
}

fn loaded(rig: &Rig) -> Vm {
    let vm = vm_of(rig);
    vm.send(LibraryIntent::Load);
    rig.spawner.run_all();
    vm
}

fn songs_open(rig: &Rig) -> Vm {
    let vm = loaded(rig);
    vm.send(LibraryIntent::ToggleCapsule {
        capsule: LibraryCapsule::Songs,
    });
    rig.spawner.run_all();
    vm
}

fn rows(vm: &Vm) -> (Vec<String>, ListEnd) {
    match &vm.view().screen {
        LibraryScreen::Loaded { rows, end, .. } => {
            (rows.iter().map(|r| r.key.clone()).collect(), end.clone())
        }
        other => panic!("expected Loaded, got {other:?}"),
    }
}

fn is_ready(future: impl Future) -> bool {
    let mut cx = Context::from_waker(Waker::noop());
    matches!(pin!(future).poll(&mut cx), Poll::Ready(_))
}

// ------------------------------------------------------------------ paging

#[test]
fn songs_load_more_appends_pages_without_a_duplicate_to_the_end() {
    let (rig, _source) = rig_with(many_songs(250));
    let vm = songs_open(&rig);
    let (first, end) = rows(&vm);
    assert_eq!((first.len(), end), (100, ListEnd::More));
    for expected in [200, 250] {
        vm.send(LibraryIntent::LoadMore);
        rig.spawner.run_all();
        assert_eq!(rows(&vm).0.len(), expected);
    }
    let (all, end) = rows(&vm);
    assert_eq!(end, ListEnd::Complete);
    let distinct: HashSet<&String> = all.iter().collect();
    assert_eq!(distinct.len(), 250, "no row twice");
    assert_eq!(all[..100], first[..], "earlier rows keep their place");
    assert_eq!(vm.view().count, Some(250));
}

#[test]
fn the_mixed_list_goes_on_with_the_artists_after_the_last_album() {
    let artists = (0..250)
        .map(|i| Artist::new(format!("ar{i:03}"), format!("Artist {i:03}")))
        .collect();
    let (rig, _source) = rig_with(music().with_artists(artists));
    let vm = loaded(&rig);
    let (first, end) = rows(&vm);
    assert_eq!(end, ListEnd::More);
    vm.send(LibraryIntent::LoadMore);
    rig.spawner.run_all();
    let (all, end) = rows(&vm);
    // The 50 artists of the second page and the playlist without a time, which belongs behind them.
    assert_eq!((all.len() - first.len(), end), (51, ListEnd::Complete));
    assert_eq!(
        all[..first.len()],
        first[..],
        "earlier rows keep their place"
    );
}

#[test]
fn the_library_is_there_before_the_favourites_are_counted() {
    let (rig, _source) = rig_with(music());
    let vm = vm_of(&rig);
    vm.send(LibraryIntent::Load);
    // The lists answer; the count is only asked for now.
    rig.spawner.poll_once();
    assert!(!rows(&vm).0.is_empty());
    assert_eq!(vm.view().pinned[0].line, None);
    rig.spawner.run_all();
    assert_eq!(vm.view().pinned[0].line.as_deref(), Some("1 Song"));
    // A refresh does not take the number away while it is counted anew.
    vm.send(LibraryIntent::Refresh);
    rig.spawner.poll_once();
    assert_eq!(vm.view().pinned[0].line.as_deref(), Some("1 Song"));
}

#[test]
fn a_page_shows_loading_more_until_it_arrives() {
    let (rig, _source) = rig_with(many_songs(150));
    let vm = songs_open(&rig);
    vm.send(LibraryIntent::LoadMore);
    assert_eq!(
        rows(&vm).1,
        ListEnd::Loading,
        "the spinner row shows while the page is on its way"
    );
    rig.spawner.run_all();
    assert_eq!(rows(&vm).1, ListEnd::Complete);
    assert_eq!(rows(&vm).0.len(), 150);
}

#[test]
fn load_more_twice_at_once_asks_the_server_once() {
    let (rig, source) = rig_with(many_songs(250));
    let vm = songs_open(&rig);
    let before = source
        .calls()
        .iter()
        .filter(|c| c.starts_with("tracks"))
        .count();
    vm.send(LibraryIntent::LoadMore);
    vm.send(LibraryIntent::LoadMore);
    rig.spawner.run_all();
    let after = source
        .calls()
        .iter()
        .filter(|c| c.starts_with("tracks"))
        .count();
    assert_eq!(after - before, 1);
    assert_eq!(rows(&vm).0.len(), 200);
}

#[test]
fn pages_asked_for_from_many_threads_come_once_each_and_in_order() {
    let (rig, source) = rig_with(many_songs(950));
    let vm = songs_open(&rig);
    let done = std::sync::atomic::AtomicBool::new(false);
    std::thread::scope(|s| {
        for _ in 0..6 {
            s.spawn(|| {
                while !done.load(std::sync::atomic::Ordering::SeqCst) {
                    vm.send(LibraryIntent::LoadMore);
                    std::thread::yield_now();
                }
            });
        }
        let until = std::time::Instant::now() + std::time::Duration::from_secs(20);
        while rows(&vm).1 != ListEnd::Complete && std::time::Instant::now() < until {
            rig.spawner.run_all();
        }
        done.store(true, std::sync::atomic::Ordering::SeqCst);
    });
    rig.spawner.run_all();
    let wanted: Vec<String> = (0..950).map(|i| format!("track:t{i:03}")).collect();
    let shown = rows(&vm).0;
    let ids = |keys: &[String]| -> Vec<String> {
        keys.iter()
            .map(|k| k.rsplit(':').next().unwrap_or_default().to_owned())
            .collect()
    };
    assert_eq!(ids(&shown), ids(&wanted), "none twice, none left out");
    let asked = source
        .calls()
        .iter()
        .filter(|c| c.starts_with("tracks"))
        .count();
    assert_eq!(asked, 10, "every page once");
}

#[test]
fn a_page_asked_for_while_the_library_is_refreshed_comes_after_it() {
    let (rig, _source) = rig_with(many_songs(250));
    let vm = songs_open(&rig);
    vm.send(LibraryIntent::Refresh);
    // The end of the list appears now and not again: this is the only time it is asked for.
    vm.send(LibraryIntent::LoadMore);
    vm.send(LibraryIntent::LoadMore);
    rig.spawner.run_all();
    assert_eq!(rows(&vm).0.len(), 200);
    assert_eq!(rows(&vm).1, ListEnd::More);
}

#[test]
fn a_page_on_its_way_while_a_song_starts_is_not_lost() {
    let (rig, _source) = rig_with(many_songs(250));
    let vm = songs_open(&rig);
    vm.send(LibraryIntent::LoadMore);
    vm.send(LibraryIntent::RecentChanged);
    rig.spawner.run_all();
    assert_eq!(rows(&vm).0.len(), 200);
    assert_eq!(rows(&vm).1, ListEnd::More);
}

#[test]
fn a_page_that_waited_for_a_refresh_and_fails_asks_once_and_offers_the_retry() {
    let (rig, source) = rig_with(many_songs(250));
    let vm = songs_open(&rig);
    source.fail_with(Some(MusicError::Net(ErrorKind::Network { code: -1004 })));
    vm.send(LibraryIntent::Refresh);
    vm.send(LibraryIntent::LoadMore);
    rig.spawner.run_all();
    let (all, end) = rows(&vm);
    assert_eq!(all.len(), 100);
    assert!(matches!(end, ListEnd::Failed { .. }), "{end:?}");
}

#[test]
fn load_more_on_a_complete_list_asks_nobody() {
    let (rig, source) = rig_with(many_songs(20));
    let vm = songs_open(&rig);
    let before = source.calls().len();
    vm.send(LibraryIntent::LoadMore);
    rig.spawner.run_all();
    assert_eq!(source.calls().len(), before);
    assert_eq!(rows(&vm).0.len(), 20);
}

#[test]
fn a_failed_page_keeps_the_rows_and_offers_a_retry_that_asks_for_the_same_page() {
    let (rig, source) = rig_with(many_songs(250));
    let vm = songs_open(&rig);
    source.fail_call(
        "tracks",
        Some(MusicError::Net(ErrorKind::Network { code: -1009 })),
    );
    vm.send(LibraryIntent::LoadMore);
    rig.spawner.run_all();
    let (all, end) = rows(&vm);
    assert_eq!(all.len(), 100, "no error screen over a shown list");
    assert_eq!(
        end,
        ListEnd::Failed {
            message: "Der Rest ließ sich nicht laden.".to_owned(),
            retry_label: "Erneut versuchen".to_owned(),
        }
    );
    // Reaching the end again does not hammer the server: the failed page waits for the button.
    let before = source.calls().len();
    vm.send(LibraryIntent::LoadMore);
    rig.spawner.run_all();
    assert_eq!(source.calls().len(), before);
    // Network back, "Erneut versuchen": the same page, appended in order, the end clears.
    source.fail_call("tracks", None);
    vm.send(LibraryIntent::RetryMore);
    assert_eq!(rows(&vm).1, ListEnd::Loading);
    rig.spawner.run_all();
    let (after, end) = rows(&vm);
    assert_eq!(after.len(), 200);
    assert_eq!(after[..100], all[..]);
    assert_eq!(end, ListEnd::More);
}

#[test]
fn retry_more_without_a_failed_page_asks_nobody() {
    let (rig, source) = rig_with(many_songs(20));
    let vm = songs_open(&rig);
    let before = source.calls().len();
    vm.send(LibraryIntent::RetryMore);
    rig.spawner.run_all();
    assert_eq!(source.calls().len(), before);
    assert_eq!(rows(&vm).1, ListEnd::Complete);
}

// ------------------------------------------------------------------ states

#[test]
fn before_load_the_screen_waits_then_loading_leads_to_loaded() {
    let (rig, _source) =
        rig_with(many_songs(3).with_albums(vec![swiftly_music::model::Album::new("a1", "Eins")]));
    let vm = vm_of(&rig);
    assert!(matches!(vm.view().screen, LibraryScreen::Loading));
    vm.send(LibraryIntent::Load);
    assert!(
        matches!(vm.view().screen, LibraryScreen::Loading),
        "until the server answered"
    );
    rig.spawner.run_all();
    assert!(matches!(vm.view().screen, LibraryScreen::Loaded { .. }));
}

#[test]
fn a_server_error_is_failed_and_a_dead_network_is_offline_and_retry_recovers_both() {
    for (error, offline) in [
        (MusicError::Http { status: 500 }, false),
        (MusicError::Net(ErrorKind::Network { code: -1009 }), true),
    ] {
        let (rig, source) = rig_with(
            many_songs(5).with_albums(vec![swiftly_music::model::Album::new("a1", "Eins")]),
        );
        source.fail_with(Some(error));
        let vm = loaded(&rig);
        let screen = vm.view().screen.clone();
        if offline {
            assert!(
                matches!(screen, LibraryScreen::Offline { .. }),
                "{screen:?}"
            );
        } else {
            assert!(matches!(screen, LibraryScreen::Failed { .. }), "{screen:?}");
        }
        source.fail_with(None);
        vm.send(LibraryIntent::Retry);
        rig.spawner.run_all();
        assert!(
            matches!(vm.view().screen, LibraryScreen::Loaded { .. }),
            "{:?}",
            vm.view().screen
        );
    }
}

#[test]
fn a_failed_refresh_keeps_what_is_shown() {
    let (rig, source) =
        rig_with(many_songs(5).with_albums(vec![swiftly_music::model::Album::new("a1", "Eins")]));
    let vm = loaded(&rig);
    let before = rows(&vm).0;
    source.fail_with(Some(MusicError::Http { status: 500 }));
    vm.send(LibraryIntent::Refresh);
    rig.spawner.run_all();
    assert_eq!(rows(&vm).0, before, "cached content beats an error");
}

#[test]
fn an_empty_server_is_empty_and_a_later_item_fills_it_on_refresh() {
    let (rig, source) = rig_with(empty_source());
    let vm = loaded(&rig);
    assert!(
        matches!(vm.view().screen, LibraryScreen::Empty { .. }),
        "{:?}",
        vm.view().screen
    );
    source.replace_artists(vec![swiftly_music::model::Artist::new("k1", "Neu")]);
    vm.send(LibraryIntent::Refresh);
    rig.spawner.run_all();
    assert_eq!(rows(&vm).0, ["artist:k1"]);
}

#[test]
fn going_offline_and_back_online_returns_to_the_same_rows() {
    let (rig, _source) =
        rig_with(many_songs(5).with_albums(vec![swiftly_music::model::Album::new("a1", "Eins")]));
    let vm = loaded(&rig);
    let before = rows(&vm).0;
    vm.send(LibraryIntent::SetOnline { online: false });
    rig.spawner.run_all();
    assert!(vm.view().device_only);
    vm.send(LibraryIntent::SetOnline { online: true });
    rig.spawner.run_all();
    assert!(!vm.view().device_only);
    assert_eq!(rows(&vm).0, before);
}

// ------------------------------------------------------------------ the bell

#[test]
fn the_bell_moves_with_the_view_and_an_old_observer_resolves_at_once() {
    let (rig, _source) =
        rig_with(many_songs(5).with_albums(vec![swiftly_music::model::Album::new("a1", "Eins")]));
    let vm = vm_of(&rig);
    let v0 = vm.version();
    assert!(!is_ready(vm.changed(v0)), "nothing changed yet");
    vm.send(LibraryIntent::Load);
    rig.spawner.run_all();
    let v1 = vm.version();
    assert!(v1 > v0);
    assert!(
        is_ready(vm.changed(v0)),
        "an observer that is behind is answered at once"
    );
    assert!(!is_ready(vm.changed(v1)), "one that is up to date waits");
}

#[test]
fn a_pending_observer_wakes_on_the_next_change_and_sees_the_new_version() {
    let (rig, _source) =
        rig_with(many_songs(5).with_albums(vec![swiftly_music::model::Album::new("a1", "Eins")]));
    let vm = loaded(&rig);
    let seen = vm.version();
    let mut cx = Context::from_waker(Waker::noop());
    let mut first = Box::pin(vm.changed(seen));
    let mut second = Box::pin(vm.changed(seen));
    assert!(first.as_mut().poll(&mut cx).is_pending());
    assert!(second.as_mut().poll(&mut cx).is_pending());
    vm.send(LibraryIntent::ToggleCapsule {
        capsule: LibraryCapsule::Albums,
    });
    for observer in [&mut first, &mut second] {
        match observer.as_mut().poll(&mut cx) {
            Poll::Ready(change) => assert_eq!(change.version, vm.version()),
            Poll::Pending => panic!("both observers wake"),
        }
    }
}

#[test]
fn a_rebuild_to_the_same_view_does_not_ring() {
    let (rig, _source) =
        rig_with(many_songs(5).with_albums(vec![swiftly_music::model::Album::new("a1", "Eins")]));
    let vm = loaded(&rig);
    let before = vm.version();
    vm.send(LibraryIntent::RecentChanged);
    vm.send(LibraryIntent::DownloadsChanged);
    assert_eq!(vm.version(), before, "equal views are not stored twice");
    assert!(!is_ready(vm.changed(before)));
}

#[test]
fn setting_the_sort_that_is_already_set_does_not_ring_or_ask_again() {
    let (rig, source) =
        rig_with(many_songs(5).with_albums(vec![swiftly_music::model::Album::new("a1", "Eins")]));
    let vm = loaded(&rig);
    let (version, calls) = (vm.version(), source.calls().len());
    vm.send(LibraryIntent::SetSort {
        sort: vm.view().sort,
    });
    rig.spawner.run_all();
    assert_eq!((vm.version(), source.calls().len()), (version, calls));
}

#[test]
fn a_dropped_observer_leaves_the_view_model_usable() {
    let (rig, _source) =
        rig_with(many_songs(5).with_albums(vec![swiftly_music::model::Album::new("a1", "Eins")]));
    let vm = loaded(&rig);
    for _ in 0..50 {
        let mut cx = Context::from_waker(Waker::noop());
        let mut observer = Box::pin(vm.changed(vm.version()));
        assert!(observer.as_mut().poll(&mut cx).is_pending());
    }
    let seen = vm.version();
    vm.send(LibraryIntent::ToggleCapsule {
        capsule: LibraryCapsule::Artists,
    });
    assert!(vm.version() > seen);
    assert!(is_ready(vm.changed(seen)));
}

// ---------------------------------------------------------------- everything in random order

/// A loaded library tab and what it asks the player to play.
fn with_sink(rig: &Rig) -> (Vm, Arc<RecordingSink>) {
    let sink = Arc::new(RecordingSink::default());
    let vm = LibraryVm::new(rig.core.clone(), Locale::parse("de"), sink.clone());
    vm.send(LibraryIntent::Load);
    rig.spawner.run_all();
    (vm, sink)
}

/// Puts these songs on the device of the active account.
fn put_on_device(rig: &Rig, ids: &[&str]) {
    let mut directory = Directory::new();
    let tracks: Vec<Track> = ids.iter().map(|id| Track::new(*id, *id)).collect();
    directory.add_collection(
        CollectionRef::new(CollectionKind::Album, "a1", "Alpha"),
        tracks.clone(),
        1,
    );
    for track in tracks {
        directory.record(StoredFile {
            path: format!("{}.mp3", track.id),
            track,
            size: 1,
            kind: PlayKind::Direct,
            mime: None,
            loaded_at: 1,
        });
    }
    rig.core
        .active_store()
        .expect("store")
        .save_offline(&directory)
        .expect("save");
}

fn played(sink: &RecordingSink) -> Vec<(Vec<String>, bool)> {
    sink.requests()
        .into_iter()
        .map(|r| (r.tracks.into_iter().map(|t| t.id).collect(), r.shuffle))
        .collect()
}

#[test]
fn shuffle_all_draws_from_a_big_library_with_one_short_question() {
    let (rig, source) = rig_with(many_songs(5_000));
    let (vm, sink) = with_sink(&rig);
    assert_eq!(vm.view().shuffle_label, "Zufällig abspielen");
    let asked = source.calls().len();
    vm.send(LibraryIntent::ShuffleAll);
    assert!(vm.view().shuffling);
    // A second tap meanwhile does not ask twice.
    vm.send(LibraryIntent::ShuffleAll);
    rig.spawner.run_all();
    assert!(!vm.view().shuffling);
    assert_eq!(source.calls().len(), asked + 1);
    let requests = played(&sink);
    assert_eq!(requests.len(), 1);
    assert_eq!((requests[0].0.len(), requests[0].1), (200, true));
    // The player draws more by this name.
    let from = sink.requests()[0].collection.key();
    assert_eq!(from, swiftly_queue::radio::WHOLE_LIBRARY);
}

#[test]
fn shuffle_all_without_a_network_plays_only_what_is_on_the_device() {
    let (rig, source) = rig_with(many_songs(300));
    put_on_device(&rig, &["d1", "d2"]);
    let (vm, sink) = with_sink(&rig);
    vm.send(LibraryIntent::SetOnline { online: false });
    rig.spawner.run_all();
    let asked = source.calls().len();
    vm.send(LibraryIntent::ShuffleAll);
    rig.spawner.run_all();
    assert_eq!(source.calls().len(), asked, "the server is not asked");
    let device = (vec!["d1".to_owned(), "d2".to_owned()], true);
    assert_eq!(played(&sink), std::slice::from_ref(&device));
    // The app does not know yet that the line is gone: the same.
    vm.send(LibraryIntent::SetOnline { online: true });
    rig.spawner.run_all();
    source.fail_with(Some(MusicError::Net(ErrorKind::Network { code: -1009 })));
    vm.send(LibraryIntent::ShuffleAll);
    rig.spawner.run_all();
    assert_eq!(played(&sink), [device.clone(), device]);
}

#[test]
fn shuffle_all_says_why_nothing_plays() {
    let (rig, source) = rig_with(many_songs(3));
    let (vm, sink) = with_sink(&rig);
    source.fail_call("tracks", Some(MusicError::Http { status: 500 }));
    vm.send(LibraryIntent::ShuffleAll);
    rig.spawner.run_all();
    assert!(vm.view().notice.is_some() && !vm.view().shuffling);
    vm.send(LibraryIntent::DismissNotice);
    assert_eq!(vm.view().notice, None);
    vm.send(LibraryIntent::SetOnline { online: false });
    rig.spawner.run_all();
    vm.send(LibraryIntent::ShuffleAll);
    assert_eq!(vm.view().notice.as_deref(), Some("Hier ist noch nichts"));
    assert!(played(&sink).is_empty());
}

#[test]
fn shuffle_all_plays_nothing_of_the_library_that_was_left_meanwhile() {
    let (rig, _source) = rig_with(many_songs(3));
    let (vm, sink) = with_sink(&rig);
    vm.send(LibraryIntent::ShuffleAll);
    rig.core.select_library(Some("m2".into()));
    assert!(!vm.view().shuffling);
    rig.spawner.run_all();
    assert!(played(&sink).is_empty());
    vm.send(LibraryIntent::ShuffleAll);
    rig.spawner.run_all();
    assert_eq!(played(&sink).len(), 1);
}
