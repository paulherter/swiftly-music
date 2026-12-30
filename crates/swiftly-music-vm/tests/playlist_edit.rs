#![allow(clippy::expect_used, clippy::clone_on_ref_ptr)]

mod common;

use std::sync::Arc;

use common::{RecordingSink, now, rig_with};
use swiftly_l10n::Locale;
use swiftly_music::model::{Album, ImageRef, Playlist, SourceKind, Track};
use swiftly_music::source::PlaylistDetail;
use swiftly_music::{AccountKey, MockSource, MusicError, MusicSource};
use swiftly_music_vm::{
    AddSubject, EditState, PlaylistEditIntent, PlaylistEditScreen, PlaylistEditVm, SongRow,
    TrackListIntent, TrackListScreen, TrackListTarget, TrackListVm,
};
use swiftly_net::{ErrorKind, MockTransport};

type Page = TrackListVm<MockTransport>;
type Sheet = PlaylistEditVm<MockTransport>;

fn track(id: &str) -> Track {
    Track {
        image: Some(ImageRef::new("a1")),
        duration_secs: Some(200.0),
        ..Track::new(id, format!("Song {id}"))
    }
}

fn playlist(
    id: &str,
    name: &str,
    changed: i64,
    owner: Option<&str>,
    tracks: &[&str],
) -> PlaylistDetail {
    let list = Playlist {
        track_count: Some(tracks.len() as u32),
        changed: Some(changed),
        owner: owner.map(str::to_owned),
        ..Playlist::new(id, name)
    };
    PlaylistDetail::with_positions(list, tracks.iter().map(|t| track(t)).collect())
}

fn server(kind: SourceKind) -> MockSource {
    let album = Album::new("a1", "Album one");
    MockSource::new(
        kind,
        AccountKey::new("https://music.example.org", "anna"),
        "anna",
    )
    .with_albums(vec![album.clone()])
    .with_tracks(vec![track("t1"), track("t2"), track("t3"), track("t4")])
    .with_playlists(vec![
        playlist("p1", "Road trip", 100, None, &["t1", "t2", "t3"]),
        playlist("p2", "Newest", 300, None, &["t4"]),
        playlist("p3", "Oldest", 50, None, &[]),
    ])
}

fn ids(vm: &Page) -> Vec<String> {
    match &vm.view().screen {
        TrackListScreen::Loaded { rows, .. } => {
            rows.iter().map(|r: &SongRow| r.id.clone()).collect()
        }
        TrackListScreen::Empty { .. } => Vec::new(),
        other => panic!("expected Loaded, got {other:?}"),
    }
}

fn server_ids(source: &MockSource, id: &str) -> Vec<String> {
    futures_executor::block_on(source.playlist(id))
        .expect("playlist")
        .tracks
        .iter()
        .map(|t| t.id.clone())
        .collect()
}

fn page(rig: &common::Rig, target: TrackListTarget) -> Page {
    let vm = TrackListVm::new(
        rig.core.clone(),
        Locale::parse("de"),
        target,
        Arc::new(RecordingSink::default()),
        now(),
    );
    vm.send(TrackListIntent::Load);
    rig.spawner.run_all();
    vm
}

fn p1() -> TrackListTarget {
    TrackListTarget::Playlist { id: "p1".into() }
}

fn offline_error() -> MusicError {
    MusicError::Net(ErrorKind::Network { code: -1009 })
}

fn edit_calls(source: &MockSource) -> Vec<String> {
    source
        .calls()
        .into_iter()
        .filter(|c| {
            [
                "rename_", "delete_", "remove_", "move_", "append_", "create_",
            ]
            .iter()
            .any(|p| c.starts_with(p))
        })
        .collect()
}

// ---------------------------------------------------------------- the playlist page

#[test]
fn removing_a_song_shows_at_once_and_reaches_the_server() {
    let (rig, source) = rig_with(server(SourceKind::Jellyfin));
    let vm = page(&rig, p1());
    vm.send(TrackListIntent::RemoveSong { index: 1 });
    assert_eq!(ids(&vm), ["t1", "t3"], "before the server answered");
    assert_eq!(vm.view().edit, EditState::Saving);
    rig.spawner.run_all();
    assert_eq!(vm.view().edit, EditState::Idle);
    assert_eq!(server_ids(&source, "p1"), ["t1", "t3"]);
    assert_eq!(ids(&vm), ["t1", "t3"]);
}

#[test]
fn a_refused_remove_puts_the_song_back_at_its_place_and_says_why() {
    let (rig, source) = rig_with(server(SourceKind::Jellyfin));
    let vm = page(&rig, p1());
    source.fail_call(
        "remove_from_playlist",
        Some(MusicError::Http { status: 500 }),
    );
    vm.send(TrackListIntent::RemoveSong { index: 1 });
    rig.spawner.run_all();
    assert_eq!(ids(&vm), ["t1", "t2", "t3"]);
    assert_eq!(vm.view().edit, EditState::Failed);
    assert!(vm.view().notice.is_some());
    assert_eq!(server_ids(&source, "p1"), ["t1", "t2", "t3"]);
    vm.send(TrackListIntent::DismissNotice);
    assert_eq!(vm.view().edit, EditState::Idle);
    assert!(vm.view().notice.is_none());
}

#[test]
fn restoring_a_removed_song_puts_it_back_at_its_old_place_on_both_servers() {
    for kind in [SourceKind::Jellyfin, SourceKind::Subsonic] {
        let (rig, source) = rig_with(server(kind));
        let vm = page(&rig, p1());
        vm.send(TrackListIntent::RemoveSong { index: 1 });
        rig.spawner.run_all();
        assert_eq!(ids(&vm), ["t1", "t3"]);
        vm.send(TrackListIntent::RestoreSong {
            index: 1,
            track_id: "t2".into(),
        });
        assert_eq!(
            ids(&vm),
            ["t1", "t2", "t3"],
            "at once, before the server answered"
        );
        assert_eq!(vm.view().edit, EditState::Saving);
        rig.spawner.run_all();
        assert_eq!(vm.view().edit, EditState::Idle);
        assert_eq!(ids(&vm), ["t1", "t2", "t3"]);
        assert_eq!(server_ids(&source, "p1"), ["t1", "t2", "t3"], "{kind:?}");
        let calls = edit_calls(&source);
        assert!(calls.iter().any(|c| c.starts_with("append_")), "{calls:?}");
        assert!(
            calls
                .iter()
                .any(|c| c.starts_with("move_in_playlist p1 2 1")),
            "{calls:?}"
        );
        // The entries are the server's again: a following edit hits the right song.
        vm.send(TrackListIntent::RemoveSong { index: 1 });
        rig.spawner.run_all();
        assert_eq!(server_ids(&source, "p1"), ["t1", "t3"]);
        // The undo works once only.
        vm.send(TrackListIntent::RestoreSong {
            index: 1,
            track_id: "t2".into(),
        });
        rig.spawner.run_all();
        assert_eq!(server_ids(&source, "p1"), ["t1", "t2", "t3"]);
        vm.send(TrackListIntent::RestoreSong {
            index: 0,
            track_id: "t2".into(),
        });
        rig.spawner.run_all();
        assert_eq!(server_ids(&source, "p1"), ["t1", "t2", "t3"]);
    }
}

#[test]
fn restoring_the_last_song_needs_no_move_and_the_first_goes_to_the_front() {
    let (rig, source) = rig_with(server(SourceKind::Jellyfin));
    let vm = page(&rig, p1());
    vm.send(TrackListIntent::RemoveSong { index: 2 });
    rig.spawner.run_all();
    vm.send(TrackListIntent::RestoreSong {
        index: 2,
        track_id: "t3".into(),
    });
    rig.spawner.run_all();
    assert_eq!(server_ids(&source, "p1"), ["t1", "t2", "t3"]);
    assert!(!edit_calls(&source).iter().any(|c| c.starts_with("move_")));
    vm.send(TrackListIntent::RemoveSong { index: 0 });
    rig.spawner.run_all();
    vm.send(TrackListIntent::RestoreSong {
        index: 0,
        track_id: "t1".into(),
    });
    rig.spawner.run_all();
    assert_eq!(ids(&vm), ["t1", "t2", "t3"]);
    assert_eq!(server_ids(&source, "p1"), ["t1", "t2", "t3"]);
}

#[test]
fn a_refused_restore_takes_the_song_out_again_and_a_refused_move_leaves_it_at_the_end() {
    let (rig, source) = rig_with(server(SourceKind::Jellyfin));
    let vm = page(&rig, p1());
    vm.send(TrackListIntent::RemoveSong { index: 0 });
    rig.spawner.run_all();
    source.fail_call("append_to_playlist", Some(MusicError::Http { status: 500 }));
    vm.send(TrackListIntent::RestoreSong {
        index: 0,
        track_id: "t1".into(),
    });
    rig.spawner.run_all();
    assert_eq!(ids(&vm), ["t2", "t3"]);
    assert_eq!(vm.view().edit, EditState::Failed);
    assert_eq!(server_ids(&source, "p1"), ["t2", "t3"]);
    source.fail_call("append_to_playlist", None);
    vm.send(TrackListIntent::DismissNotice);

    source.fail_call("move_in_playlist", Some(MusicError::Http { status: 500 }));
    vm.send(TrackListIntent::RestoreSong {
        index: 0,
        track_id: "t1".into(),
    });
    rig.spawner.run_all();
    assert_eq!(vm.view().edit, EditState::Failed);
    assert_eq!(server_ids(&source, "p1"), ["t2", "t3", "t1"]);
    assert_eq!(
        ids(&vm),
        ["t2", "t3", "t1"],
        "the page shows what the server holds"
    );
}

/// One undo for several removals: the screen sends one restore per song, the last removed first.
#[test]
fn songs_removed_one_after_another_all_come_back_also_the_same_song_twice() {
    for kind in [SourceKind::Jellyfin, SourceKind::Subsonic] {
        let (rig, source) = rig_with(server(kind));
        let whole = ["t1", "t2", "t1", "t3"];
        source.replace_playlists(vec![playlist("p1", "Road trip", 200, None, &whole)]);
        let vm = page(&rig, p1());
        assert_eq!(ids(&vm), whole);
        // (place, song) as they go: t1 t2 t1 t3 -> t2 t1 t3 -> t2 t3 -> t3
        let gone = [(0, "t1"), (1, "t1"), (0, "t2")];
        for (index, _) in gone {
            vm.send(TrackListIntent::RemoveSong { index });
        }
        rig.spawner.run_all();
        assert_eq!(server_ids(&source, "p1"), ["t3"], "{kind:?}");
        for (index, id) in gone.into_iter().rev() {
            vm.send(TrackListIntent::RestoreSong {
                index,
                track_id: id.into(),
            });
        }
        rig.spawner.run_all();
        assert_eq!(ids(&vm), whole, "{kind:?}");
        assert_eq!(server_ids(&source, "p1"), whole, "{kind:?}");
        // Each removal counts once.
        vm.send(TrackListIntent::RestoreSong {
            index: 0,
            track_id: "t1".into(),
        });
        rig.spawner.run_all();
        assert_eq!(server_ids(&source, "p1"), whole, "{kind:?}");
    }
}

#[test]
fn restoring_offline_or_an_unknown_song_changes_nothing() {
    let (rig, source) = rig_with(server(SourceKind::Jellyfin));
    let vm = page(&rig, p1());
    vm.send(TrackListIntent::RestoreSong {
        index: 0,
        track_id: "t2".into(),
    });
    assert_eq!(
        ids(&vm),
        ["t1", "t2", "t3"],
        "never removed, so nothing to restore"
    );
    vm.send(TrackListIntent::RemoveSong { index: 0 });
    rig.spawner.run_all();
    vm.send(TrackListIntent::SetOnline { online: false });
    vm.send(TrackListIntent::RestoreSong {
        index: 0,
        track_id: "t1".into(),
    });
    rig.spawner.run_all();
    assert_eq!(ids(&vm), ["t2", "t3"]);
    assert_eq!(vm.view().edit, EditState::Offline);
    assert_eq!(server_ids(&source, "p1"), ["t2", "t3"]);
}

/// The server is slow: the undo comes before it answered the removal.
#[test]
fn an_undo_while_the_removal_is_still_saved_follows_it() {
    let (rig, source) = rig_with(server(SourceKind::Jellyfin));
    let vm = page(&rig, p1());
    let undo = || {
        vm.send(TrackListIntent::RestoreSong {
            index: 1,
            track_id: "t2".into(),
        });
    };
    vm.send(TrackListIntent::RemoveSong { index: 1 });
    assert_eq!(vm.view().edit, EditState::Saving);
    undo();
    assert!(vm.view().notice.is_none(), "kept, not refused");
    rig.spawner.run_all();
    assert_eq!(ids(&vm), ["t1", "t2", "t3"]);
    assert_eq!(server_ids(&source, "p1"), ["t1", "t2", "t3"]);
    assert_eq!(vm.view().edit, EditState::Idle);

    // The server refused the removal: the song is back already and does not come twice.
    source.fail_call(
        "remove_from_playlist",
        Some(MusicError::Http { status: 500 }),
    );
    vm.send(TrackListIntent::RemoveSong { index: 1 });
    undo();
    rig.spawner.run_all();
    assert_eq!(ids(&vm), ["t1", "t2", "t3"]);
    assert_eq!(server_ids(&source, "p1"), ["t1", "t2", "t3"]);
}

#[test]
fn moving_a_song_is_optimistic_and_goes_back_when_refused() {
    let (rig, source) = rig_with(server(SourceKind::Jellyfin));
    let vm = page(&rig, p1());
    vm.send(TrackListIntent::MoveSong { from: 0, to: 2 });
    assert_eq!(ids(&vm), ["t2", "t3", "t1"]);
    rig.spawner.run_all();
    assert_eq!(server_ids(&source, "p1"), ["t2", "t3", "t1"]);
    assert_eq!(vm.view().edit, EditState::Idle);

    source.fail_call("move_in_playlist", Some(MusicError::Http { status: 500 }));
    vm.send(TrackListIntent::MoveSong { from: 2, to: 0 });
    assert_eq!(ids(&vm), ["t1", "t2", "t3"]);
    rig.spawner.run_all();
    assert_eq!(ids(&vm), ["t2", "t3", "t1"], "back where it was");
    assert_eq!(vm.view().edit, EditState::Failed);
    assert!(vm.view().notice.is_some());
}

#[test]
fn a_playlist_changed_elsewhere_is_loaded_again_and_the_change_is_refused() {
    for (call, intent) in [
        (
            "move_in_playlist",
            TrackListIntent::MoveSong { from: 0, to: 2 },
        ),
        (
            "remove_from_playlist",
            TrackListIntent::RemoveSong { index: 1 },
        ),
    ] {
        let (rig, source) = rig_with(server(SourceKind::Subsonic));
        let vm = page(&rig, p1());
        // Another device adds t4 meanwhile.
        source.replace_playlists(vec![playlist(
            "p1",
            "Road trip",
            200,
            None,
            &["t1", "t2", "t3", "t4"],
        )]);
        source.fail_call(call, Some(MusicError::playlist_changed()));
        vm.send(intent);
        rig.spawner.run_all();
        assert_eq!(ids(&vm), ["t1", "t2", "t3", "t4"], "{call}");
        assert_eq!(vm.view().edit, EditState::Failed);
        assert_eq!(
            vm.view().notice.as_deref(),
            Some(
                "Die Playlist wurde inzwischen woanders geändert. Mach deine Änderung bitte noch mal."
            )
        );
        // Nothing was removed, so there is nothing to undo.
        vm.send(TrackListIntent::RestoreSong {
            index: 1,
            track_id: "t2".into(),
        });
        rig.spawner.run_all();
        assert_eq!(server_ids(&source, "p1"), ["t1", "t2", "t3", "t4"]);
    }
}

#[test]
fn the_server_gets_the_state_before_the_change_even_on_a_second_edit() {
    // Subsonic names entries by place: after a remove the places are counted anew.
    let (rig, source) = rig_with(server(SourceKind::Subsonic));
    let vm = page(&rig, p1());
    vm.send(TrackListIntent::RemoveSong { index: 0 });
    rig.spawner.run_all();
    vm.send(TrackListIntent::MoveSong { from: 0, to: 1 });
    rig.spawner.run_all();
    assert_eq!(server_ids(&source, "p1"), ["t3", "t2"]);
    assert_eq!(ids(&vm), ["t3", "t2"]);
}

#[test]
fn renaming_shows_at_once_and_the_old_name_returns_on_refusal() {
    let (rig, source) = rig_with(server(SourceKind::Jellyfin));
    let vm = page(&rig, p1());
    let name = |vm: &Page| match &vm.view().screen {
        TrackListScreen::Loaded { head, .. } => head.title.clone(),
        other => panic!("{other:?}"),
    };
    vm.send(TrackListIntent::RenamePlaylist {
        name: "Summer".into(),
    });
    assert_eq!(name(&vm), "Summer");
    assert_eq!(vm.view().controls.clone().expect("controls").name, "Summer");
    rig.spawner.run_all();
    assert_eq!(name(&vm), "Summer");

    source.fail_call("rename_playlist", Some(MusicError::Http { status: 500 }));
    vm.send(TrackListIntent::RenamePlaylist {
        name: "Winter".into(),
    });
    assert_eq!(name(&vm), "Winter");
    rig.spawner.run_all();
    assert_eq!(name(&vm), "Summer");
    assert_eq!(vm.view().edit, EditState::Failed);
}

#[test]
fn deleting_ends_in_deleted_and_a_refusal_leaves_the_page_alone() {
    let (rig, source) = rig_with(server(SourceKind::Jellyfin));
    let vm = page(&rig, p1());
    let confirm = vm.view().controls.clone().expect("controls");
    assert_eq!(confirm.delete_title, "„Road trip“ löschen?");

    source.fail_call("delete_playlist", Some(MusicError::Http { status: 500 }));
    vm.send(TrackListIntent::DeletePlaylist);
    assert_eq!(vm.view().edit, EditState::Saving);
    rig.spawner.run_all();
    assert_eq!(vm.view().edit, EditState::Failed);
    assert_eq!(ids(&vm), ["t1", "t2", "t3"]);

    source.fail_call("delete_playlist", None);
    vm.send(TrackListIntent::DismissNotice);
    vm.send(TrackListIntent::DeletePlaylist);
    rig.spawner.run_all();
    assert_eq!(vm.view().edit, EditState::Deleted);
    assert!(futures_executor::block_on(source.playlist("p1")).is_err());
}

#[test]
fn offline_nothing_is_sent_and_nothing_changes() {
    let (rig, source) = rig_with(server(SourceKind::Jellyfin));
    let vm = page(&rig, p1());
    vm.send(TrackListIntent::SetOnline { online: false });
    vm.send(TrackListIntent::RemoveSong { index: 0 });
    vm.send(TrackListIntent::MoveSong { from: 0, to: 1 });
    vm.send(TrackListIntent::RenamePlaylist { name: "x".into() });
    rig.spawner.run_all();
    assert_eq!(ids(&vm), ["t1", "t2", "t3"]);
    assert_eq!(vm.view().edit, EditState::Offline);
    assert!(vm.view().notice.is_some());
    assert!(edit_calls(&source).is_empty());
    vm.send(TrackListIntent::SetOnline { online: true });
    assert_eq!(vm.view().edit, EditState::Idle);
    vm.send(TrackListIntent::RemoveSong { index: 0 });
    rig.spawner.run_all();
    assert_eq!(ids(&vm), ["t2", "t3"]);
}

#[test]
fn a_request_that_fails_for_lack_of_a_connection_is_taken_back_and_says_offline() {
    let (rig, source) = rig_with(server(SourceKind::Jellyfin));
    let vm = page(&rig, p1());
    source.fail_call("remove_from_playlist", Some(offline_error()));
    vm.send(TrackListIntent::RemoveSong { index: 2 });
    rig.spawner.run_all();
    assert_eq!(ids(&vm), ["t1", "t2", "t3"]);
    assert_eq!(vm.view().edit, EditState::Offline);
    let failed = vm.view().notice.clone().expect("notice");
    assert!(failed.contains("nicht gespeichert"), "{failed}");
}

#[test]
fn edits_made_while_one_is_saving_show_at_once_and_follow_in_order() {
    for kind in [SourceKind::Jellyfin, SourceKind::Subsonic] {
        let (rig, source) = rig_with(server(kind));
        let vm = page(&rig, p1());
        vm.send(TrackListIntent::RemoveSong { index: 0 });
        vm.send(TrackListIntent::MoveSong { from: 0, to: 1 });
        vm.send(TrackListIntent::RemoveSong { index: 0 });
        assert_eq!(ids(&vm), ["t2"], "{kind:?}: all shown before any answer");
        assert_eq!(vm.view().edit, EditState::Saving);
        assert!(vm.view().notice.is_none());
        assert_eq!(server_ids(&source, "p1"), ["t1", "t2", "t3"]);
        rig.spawner.run_all();
        assert_eq!(ids(&vm), ["t2"], "{kind:?}");
        assert_eq!(server_ids(&source, "p1"), ["t2"], "{kind:?}");
        assert_eq!(vm.view().edit, EditState::Idle);
        assert_eq!(
            edit_calls(&source),
            [
                "remove_from_playlist p1 [0]",
                "move_in_playlist p1 0 1",
                "remove_from_playlist p1 [0]"
            ],
            "{kind:?}"
        );
    }
}

#[test]
fn a_failed_edit_takes_the_waiting_ones_with_it_back_to_the_confirmed_state() {
    let (rig, source) = rig_with(server(SourceKind::Jellyfin));
    let vm = page(&rig, p1());
    source.fail_call("move_in_playlist", Some(MusicError::Http { status: 500 }));
    vm.send(TrackListIntent::RemoveSong { index: 0 });
    vm.send(TrackListIntent::MoveSong { from: 0, to: 1 });
    vm.send(TrackListIntent::RemoveSong { index: 0 });
    assert_eq!(ids(&vm), ["t2"]);
    rig.spawner.run_all();
    assert_eq!(ids(&vm), ["t2", "t3"], "the removal before it was saved");
    assert_eq!(server_ids(&source, "p1"), ["t2", "t3"]);
    assert_eq!(vm.view().edit, EditState::Failed);
    assert!(vm.view().notice.is_some());
    // The song whose removal never left is in the list: nothing to undo.
    let calls = edit_calls(&source).len();
    vm.send(TrackListIntent::RestoreSong {
        index: 0,
        track_id: "t3".into(),
    });
    rig.spawner.run_all();
    assert_eq!(edit_calls(&source).len(), calls);
    // The one that was saved can still come back.
    source.fail_call("move_in_playlist", None);
    vm.send(TrackListIntent::RestoreSong {
        index: 0,
        track_id: "t1".into(),
    });
    rig.spawner.run_all();
    assert_eq!(server_ids(&source, "p1"), ["t1", "t2", "t3"]);
}

/// Jellyfin names the entry of a restored song only when it holds it: what waits behind the undo
/// has to reach the server with the new names.
#[test]
fn an_edit_right_behind_an_undo_hits_the_right_song() {
    for kind in [SourceKind::Jellyfin, SourceKind::Subsonic] {
        let (rig, source) = rig_with(server(kind));
        let vm = page(&rig, p1());
        let undo = || {
            vm.send(TrackListIntent::RestoreSong {
                index: 1,
                track_id: "t2".into(),
            });
        };
        vm.send(TrackListIntent::RemoveSong { index: 1 });
        undo();
        undo();
        vm.send(TrackListIntent::RemoveSong { index: 0 });
        assert_eq!(
            ids(&vm),
            ["t2", "t3"],
            "{kind:?}: the second tap adds nothing"
        );
        rig.spawner.run_all();
        assert_eq!(ids(&vm), ["t2", "t3"], "{kind:?}");
        assert_eq!(server_ids(&source, "p1"), ["t2", "t3"], "{kind:?}");
        assert_eq!(vm.view().edit, EditState::Idle);
    }
}

#[test]
fn nothing_follows_a_deletion_and_a_deletion_does_not_overtake_an_edit() {
    let (rig, source) = rig_with(server(SourceKind::Jellyfin));
    let vm = page(&rig, p1());
    vm.send(TrackListIntent::RemoveSong { index: 0 });
    vm.send(TrackListIntent::DeletePlaylist);
    assert!(vm.view().notice.is_some(), "refused, not lost in silence");
    rig.spawner.run_all();
    assert_eq!(server_ids(&source, "p1"), ["t2", "t3"]);
    vm.send(TrackListIntent::DeletePlaylist);
    vm.send(TrackListIntent::RemoveSong { index: 0 });
    assert_eq!(ids(&vm), ["t2", "t3"]);
    assert!(vm.view().notice.is_some());
    rig.spawner.run_all();
    assert_eq!(vm.view().edit, EditState::Deleted);
}

/// Going offline while an edit is saved must not let a second one leave beside it.
#[test]
fn an_edit_refused_offline_leaves_the_one_on_its_way_alone() {
    let (rig, source) = rig_with(server(SourceKind::Jellyfin));
    let vm = page(&rig, p1());
    vm.send(TrackListIntent::RemoveSong { index: 0 });
    vm.send(TrackListIntent::SetOnline { online: false });
    vm.send(TrackListIntent::RemoveSong { index: 0 });
    assert_eq!(ids(&vm), ["t2", "t3"]);
    assert_eq!(vm.view().edit, EditState::Saving);
    assert!(vm.view().notice.is_some());
    rig.spawner.run_all();
    assert_eq!(server_ids(&source, "p1"), ["t2", "t3"]);
}

#[test]
fn lieblingssongs_and_other_peoples_playlists_are_read_only() {
    let (rig, source) = rig_with(server(SourceKind::Subsonic));
    let hearts = page(&rig, TrackListTarget::Favourites);
    assert!(hearts.view().controls.is_none());
    hearts.send(TrackListIntent::RemoveSong { index: 0 });
    hearts.send(TrackListIntent::DeletePlaylist);
    rig.spawner.run_all();
    assert_eq!(hearts.view().edit, EditState::Idle);
    assert!(hearts.view().notice.is_some());
    assert!(edit_calls(&source).is_empty());

    // Navidrome names the owner: a playlist of Ben is not Anna's to change.
    let (rig, source) = rig_with(server(SourceKind::Subsonic).with_playlists(vec![
        playlist("p1", "Mine", 1, Some("Anna"), &["t1"]),
        playlist("p9", "Bens", 2, Some("ben"), &["t2"]),
    ]));
    let own = page(&rig, p1());
    assert!(own.view().controls.is_some());
    let other = page(&rig, TrackListTarget::Playlist { id: "p9".into() });
    assert!(other.view().controls.is_none());
    other.send(TrackListIntent::RemoveSong { index: 0 });
    rig.spawner.run_all();
    assert_eq!(ids(&other), ["t2"]);
    assert!(other.view().notice.is_some());
    assert!(edit_calls(&source).is_empty());
}

// ---------------------------------------------------------------- the sheet

fn sheet(rig: &common::Rig) -> Sheet {
    PlaylistEditVm::new(rig.core.clone(), Locale::parse("de"))
}

fn picker(vm: &Sheet) -> Vec<(String, Option<String>)> {
    match &vm.view().screen {
        PlaylistEditScreen::Picker { rows, .. } => rows
            .iter()
            .map(|r| (r.name.clone(), r.line.clone()))
            .collect(),
        other => panic!("expected Picker, got {other:?}"),
    }
}

fn songs(ids: &[&str]) -> AddSubject {
    AddSubject::Songs {
        ids: ids.iter().map(|s| (*s).to_owned()).collect(),
    }
}

#[test]
fn the_picker_lists_own_playlists_newest_change_first() {
    let (rig, _source) = rig_with(server(SourceKind::Subsonic).with_playlists(vec![
        playlist("p1", "Old", 100, Some("anna"), &["t1"]),
        playlist("p2", "Bens", 900, Some("ben"), &[]),
        playlist("p3", "New", 300, Some("ANNA"), &["t1", "t2"]),
    ]));
    let vm = sheet(&rig);
    vm.send(PlaylistEditIntent::OpenAdd {
        subject: songs(&["t4"]),
    });
    assert_eq!(vm.view().screen, PlaylistEditScreen::Loading);
    rig.spawner.run_all();
    let rows = picker(&vm);
    assert_eq!(
        rows.iter().map(|r| r.0.as_str()).collect::<Vec<_>>(),
        ["New", "Old"],
        "Bens is not Anna's"
    );
    assert!(rows[0].1.as_deref().is_some_and(|l| l.contains('2')));
}

#[test]
fn adding_songs_appends_and_a_song_already_in_asks_first() {
    let (rig, source) = rig_with(server(SourceKind::Jellyfin));
    let vm = sheet(&rig);
    vm.send(PlaylistEditIntent::OpenAdd {
        subject: songs(&["t4"]),
    });
    rig.spawner.run_all();
    vm.send(PlaylistEditIntent::AddTo {
        playlist_id: "p1".into(),
    });
    assert_eq!(vm.view().screen, PlaylistEditScreen::Saving);
    rig.spawner.run_all();
    assert_eq!(
        vm.view().screen,
        PlaylistEditScreen::Done {
            message: "In „Road trip“ gelegt.".into()
        }
    );
    assert_eq!(server_ids(&source, "p1"), ["t1", "t2", "t3", "t4"]);

    vm.send(PlaylistEditIntent::Close);
    vm.send(PlaylistEditIntent::OpenAdd {
        subject: songs(&["t2"]),
    });
    rig.spawner.run_all();
    vm.send(PlaylistEditIntent::AddTo {
        playlist_id: "p1".into(),
    });
    rig.spawner.run_all();
    let PlaylistEditScreen::AlreadyIn { message, .. } = vm.view().screen.clone() else {
        panic!("expected AlreadyIn, got {:?}", vm.view().screen);
    };
    assert_eq!(message, "Der Song steht schon in „Road trip“.");
    assert_eq!(server_ids(&source, "p1").len(), 4, "nothing added yet");
    vm.send(PlaylistEditIntent::AddAnyway {
        playlist_id: "p1".into(),
    });
    rig.spawner.run_all();
    assert!(matches!(vm.view().screen, PlaylistEditScreen::Done { .. }));
    assert_eq!(server_ids(&source, "p1"), ["t1", "t2", "t3", "t4", "t2"]);
}

/// 70 songs go in two bundles; the server goes away before the second.
#[test]
fn a_second_try_adds_only_what_is_missing() {
    let ids: Vec<String> = (0..70).map(|i| format!("s{i}")).collect();
    let many: Vec<&str> = ids.iter().map(String::as_str).collect();
    let (rig, source) = rig_with(server(SourceKind::Subsonic));
    let vm = sheet(&rig);
    let add = |vm: &Sheet| {
        vm.send(PlaylistEditIntent::OpenAdd {
            subject: songs(&many),
        });
        rig.spawner.run_all();
        vm.send(PlaylistEditIntent::AddTo {
            playlist_id: "p2".into(),
        });
        rig.spawner.run_all();
    };
    source.fail_call("append_to_playlist p2 20", Some(offline_error()));
    add(&vm);
    assert!(matches!(
        vm.view().screen,
        PlaylistEditScreen::Offline { .. }
    ));
    assert_eq!(server_ids(&source, "p2").len(), 51);
    source.fail_call("append_to_playlist p2 20", None);
    add(&vm);
    assert!(matches!(vm.view().screen, PlaylistEditScreen::Done { .. }));
    assert_eq!(server_ids(&source, "p2").len(), 71, "nothing twice");
    // Once it is whole, the same songs again are a question as always.
    add(&vm);
    assert!(matches!(
        vm.view().screen,
        PlaylistEditScreen::AlreadyIn { .. }
    ));
}

#[test]
fn a_playlist_that_was_made_and_not_filled_is_filled_by_the_second_try() {
    let ids: Vec<String> = (0..70).map(|i| format!("s{i}")).collect();
    let many: Vec<&str> = ids.iter().map(String::as_str).collect();
    let (rig, source) = rig_with(server(SourceKind::Subsonic));
    let vm = sheet(&rig);
    let create = |vm: &Sheet| {
        vm.send(PlaylistEditIntent::OpenAdd {
            subject: songs(&many),
        });
        rig.spawner.run_all();
        vm.send(PlaylistEditIntent::Create {
            name: "Fresh".into(),
        });
        rig.spawner.run_all();
    };
    // The mock counts new playlists from p1 on.
    futures_executor::block_on(source.delete_playlist("p1")).expect("gone");
    source.fail_call("append_to_playlist", Some(offline_error()));
    create(&vm);
    assert!(matches!(
        vm.view().screen,
        PlaylistEditScreen::Offline { .. }
    ));
    source.fail_call("append_to_playlist", None);
    create(&vm);
    assert!(matches!(vm.view().screen, PlaylistEditScreen::Done { .. }));
    let lists = futures_executor::block_on(source.playlists()).expect("lists");
    let fresh: Vec<_> = lists.iter().filter(|p| p.name == "Fresh").collect();
    assert_eq!(fresh.len(), 1, "no second one of that name");
    assert_eq!(server_ids(&source, &fresh[0].id).len(), 70);
}

#[test]
fn an_album_is_added_with_all_its_songs() {
    let on_album = |id: &str| Track {
        album_id: Some("a1".into()),
        ..track(id)
    };
    let (rig, source) = rig_with(server(SourceKind::Jellyfin).with_tracks(vec![
        track("t1"),
        track("t2"),
        on_album("t3"),
        on_album("t4"),
    ]));
    let vm = sheet(&rig);
    vm.send(PlaylistEditIntent::OpenAdd {
        subject: AddSubject::Album { id: "a1".into() },
    });
    rig.spawner.run_all();
    vm.send(PlaylistEditIntent::AddTo {
        playlist_id: "p3".into(),
    });
    rig.spawner.run_all();
    assert_eq!(server_ids(&source, "p3"), ["t3", "t4"]);
}

#[test]
fn a_new_playlist_takes_the_songs_or_none_and_needs_a_name() {
    let (rig, source) = rig_with(server(SourceKind::Jellyfin));
    let vm = sheet(&rig);
    vm.send(PlaylistEditIntent::OpenAdd {
        subject: songs(&["t1", "t2"]),
    });
    rig.spawner.run_all();
    vm.send(PlaylistEditIntent::Create { name: "   ".into() });
    assert!(matches!(
        vm.view().screen,
        PlaylistEditScreen::Failed { .. }
    ));
    assert!(edit_calls(&source).is_empty());

    vm.send(PlaylistEditIntent::OpenAdd {
        subject: songs(&["t1", "t2"]),
    });
    rig.spawner.run_all();
    vm.send(PlaylistEditIntent::Create {
        name: "Fresh".into(),
    });
    rig.spawner.run_all();
    assert_eq!(
        vm.view().screen,
        PlaylistEditScreen::Done {
            message: "In „Fresh“ gelegt.".into()
        }
    );
    assert_eq!(
        server_ids(&source, "p1"),
        ["t1", "t2", "t3"],
        "the others are untouched"
    );
    let lists = futures_executor::block_on(source.playlists()).expect("lists");
    let fresh = lists.iter().find(|p| p.name == "Fresh").expect("created");
    assert_eq!(fresh.track_count, Some(2), "created with the two songs");

    vm.send(PlaylistEditIntent::Close);
    vm.send(PlaylistEditIntent::Create {
        name: "Empty".into(),
    });
    rig.spawner.run_all();
    assert_eq!(
        vm.view().screen,
        PlaylistEditScreen::Done {
            message: "Playlist angelegt.".into()
        }
    );
}

#[test]
fn rename_and_delete_from_the_library_ask_and_report() {
    let (rig, source) = rig_with(server(SourceKind::Jellyfin));
    let vm = sheet(&rig);
    vm.send(PlaylistEditIntent::Rename {
        playlist_id: "p3".into(),
        name: "Renamed".into(),
    });
    rig.spawner.run_all();
    assert_eq!(vm.view().screen, PlaylistEditScreen::Closed);
    let lists = futures_executor::block_on(source.playlists()).expect("lists");
    assert!(lists.iter().any(|p| p.name == "Renamed"));

    vm.send(PlaylistEditIntent::AskDelete {
        playlist_id: "p3".into(),
        name: "Renamed".into(),
    });
    let PlaylistEditScreen::ConfirmDelete { title, .. } = vm.view().screen.clone() else {
        panic!("{:?}", vm.view().screen);
    };
    assert_eq!(title, "„Renamed“ löschen?");
    assert!(
        !edit_calls(&source).iter().any(|c| c.starts_with("delete_")),
        "asked, not done"
    );
    vm.send(PlaylistEditIntent::ConfirmDelete);
    rig.spawner.run_all();
    assert_eq!(
        vm.view().screen,
        PlaylistEditScreen::Done {
            message: "Playlist gelöscht.".into()
        }
    );
}

#[test]
fn an_open_page_follows_a_rename_and_a_delete_made_next_to_it() {
    let (rig, _source) = rig_with(server(SourceKind::Jellyfin));
    let open = page(&rig, p1());
    let other = page(&rig, TrackListTarget::Playlist { id: "p3".into() });
    let name = |vm: &Page| match &vm.view().screen {
        TrackListScreen::Loaded { head, .. } | TrackListScreen::Empty { head, .. } => {
            head.title.clone()
        }
        other => panic!("{other:?}"),
    };
    let kept = name(&other);
    let vm = sheet(&rig);
    vm.send(PlaylistEditIntent::Rename {
        playlist_id: "p1".into(),
        name: "Renamed".into(),
    });
    rig.spawner.run_all();
    assert_eq!(name(&open), "Renamed");
    assert_eq!(
        open.view().controls.clone().expect("controls").name,
        "Renamed"
    );
    assert_eq!(name(&other), kept, "another playlist keeps its name");

    vm.send(PlaylistEditIntent::AskDelete {
        playlist_id: "p1".into(),
        name: "Renamed".into(),
    });
    vm.send(PlaylistEditIntent::ConfirmDelete);
    rig.spawner.run_all();
    assert_eq!(open.view().edit, EditState::Deleted, "the page closes");
    assert_eq!(other.view().edit, EditState::Idle);
}

#[test]
fn the_sheet_refuses_offline_and_reports_a_refusal_without_losing_anything() {
    let (rig, source) = rig_with(server(SourceKind::Jellyfin));
    let vm = sheet(&rig);
    vm.send(PlaylistEditIntent::SetOnline { online: false });
    vm.send(PlaylistEditIntent::OpenAdd {
        subject: songs(&["t4"]),
    });
    assert!(matches!(
        vm.view().screen,
        PlaylistEditScreen::Offline { .. }
    ));
    assert!(source.calls().is_empty());
    vm.send(PlaylistEditIntent::Close);
    vm.send(PlaylistEditIntent::SetOnline { online: true });

    vm.send(PlaylistEditIntent::OpenAdd {
        subject: songs(&["t4"]),
    });
    rig.spawner.run_all();
    source.fail_call("append_to_playlist", Some(offline_error()));
    vm.send(PlaylistEditIntent::AddTo {
        playlist_id: "p3".into(),
    });
    rig.spawner.run_all();
    assert!(matches!(
        vm.view().screen,
        PlaylistEditScreen::Offline { .. }
    ));
    source.fail_call("append_to_playlist", Some(MusicError::Http { status: 500 }));
    vm.send(PlaylistEditIntent::AddTo {
        playlist_id: "p3".into(),
    });
    rig.spawner.run_all();
    assert!(matches!(
        vm.view().screen,
        PlaylistEditScreen::Failed { .. }
    ));
    assert!(server_ids(&source, "p3").is_empty());
    // The songs are still held: when the server is back, the same tap works.
    source.fail_call("append_to_playlist", None);
    vm.send(PlaylistEditIntent::AddTo {
        playlist_id: "p3".into(),
    });
    rig.spawner.run_all();
    assert_eq!(server_ids(&source, "p3"), ["t4"]);
}

/// An undo reads the playlist anew. When it is not the list the page showed, the places of the edits
/// that wait behind the undo name other songs: they are refused, not made on the wrong one.
#[test]
fn an_edit_waiting_behind_an_undo_does_not_hit_a_song_added_elsewhere() {
    for kind in [SourceKind::Jellyfin, SourceKind::Subsonic] {
        let (rig, source) = rig_with(server(kind));
        let vm = page(&rig, p1());
        vm.send(TrackListIntent::RemoveSong { index: 0 });
        rig.spawner.run_all();
        // Another device puts t4 in front.
        let elsewhere = playlist("p1", "Road trip", 200, None, &["t4", "t2", "t3"]);
        source.replace_playlists(vec![elsewhere]);
        vm.send(TrackListIntent::RestoreSong {
            index: 0,
            track_id: "t1".into(),
        });
        vm.send(TrackListIntent::RemoveSong { index: 1 });
        assert_eq!(ids(&vm), ["t1", "t3"], "{kind:?}: t2 is to go");
        rig.spawner.run_all();
        let whole = ["t1", "t4", "t2", "t3"];
        assert_eq!(server_ids(&source, "p1"), whole, "{kind:?}: t4 stays");
        assert_eq!(
            ids(&vm),
            whole,
            "{kind:?}: the page shows the server's list"
        );
        assert_eq!(vm.view().edit, EditState::Failed);
        assert_eq!(
            vm.view().notice.as_deref(),
            Some(
                "Die Playlist wurde inzwischen woanders geändert. Mach deine Änderung bitte noch mal."
            )
        );
    }
}
