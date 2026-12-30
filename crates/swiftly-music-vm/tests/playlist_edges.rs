//! Playlist page edges the edit tests leave open: a song twice in one playlist, taps past the end,
//! a move onto its own place, and removing the last song.

#![allow(clippy::expect_used, clippy::clone_on_ref_ptr)]

mod common;

use std::sync::Arc;

use common::{RecordingSink, now, rig_with};
use swiftly_l10n::Locale;
use swiftly_music::model::{Playlist, SourceKind, Track};
use swiftly_music::source::PlaylistDetail;
use swiftly_music::{AccountKey, MockSource, MusicSource};
use swiftly_music_vm::{EditState, TrackListIntent, TrackListScreen, TrackListTarget, TrackListVm};
use swiftly_net::MockTransport;

type Page = TrackListVm<MockTransport>;

fn server(kind: SourceKind) -> MockSource {
    let list = |id: &str, tracks: &[&str]| {
        PlaylistDetail::with_positions(
            Playlist {
                track_count: Some(tracks.len() as u32),
                ..Playlist::new(id, id)
            },
            tracks
                .iter()
                .map(|t| Track::new(*t, format!("Song {t}")))
                .collect(),
        )
    };
    MockSource::new(
        kind,
        AccountKey::new("https://music.example.org", "anna"),
        "anna",
    )
    .with_tracks(vec![
        Track::new("t1", "Song t1"),
        Track::new("t2", "Song t2"),
    ])
    .with_playlists(vec![
        list("twice", &["t1", "t2", "t1"]),
        list("one", &["t2"]),
    ])
}

fn page(rig: &common::Rig, id: &str) -> Page {
    let vm = TrackListVm::new(
        rig.core.clone(),
        Locale::parse("de"),
        TrackListTarget::Playlist { id: id.into() },
        Arc::new(RecordingSink::default()),
        now(),
    );
    vm.send(TrackListIntent::Load);
    rig.spawner.run_all();
    vm
}

fn ids(vm: &Page) -> Vec<String> {
    match &vm.view().screen {
        TrackListScreen::Loaded { rows, .. } => rows.iter().map(|r| r.id.clone()).collect(),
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

fn edits(source: &MockSource) -> usize {
    source
        .calls()
        .iter()
        .filter(|c| c.starts_with("remove_") || c.starts_with("move_"))
        .count()
}

#[test]
fn removing_the_second_copy_of_a_song_keeps_the_first_on_both_servers() {
    for kind in [SourceKind::Jellyfin, SourceKind::Subsonic] {
        let (rig, source) = rig_with(server(kind));
        let vm = page(&rig, "twice");
        assert_eq!(ids(&vm), ["t1", "t2", "t1"]);
        vm.send(TrackListIntent::RemoveSong { index: 2 });
        rig.spawner.run_all();
        assert_eq!(ids(&vm), ["t1", "t2"], "{kind:?}");
        assert_eq!(server_ids(&source, "twice"), ["t1", "t2"], "{kind:?}");
        // Then the first copy: the song is gone.
        vm.send(TrackListIntent::RemoveSong { index: 0 });
        rig.spawner.run_all();
        assert_eq!(server_ids(&source, "twice"), ["t2"], "{kind:?}");
    }
}

#[test]
fn moving_a_copy_of_a_twice_listed_song_moves_that_copy_only() {
    for kind in [SourceKind::Jellyfin, SourceKind::Subsonic] {
        let (rig, source) = rig_with(server(kind));
        let vm = page(&rig, "twice");
        vm.send(TrackListIntent::MoveSong { from: 2, to: 1 });
        rig.spawner.run_all();
        assert_eq!(ids(&vm), ["t1", "t1", "t2"], "{kind:?}");
        assert_eq!(server_ids(&source, "twice"), ["t1", "t1", "t2"], "{kind:?}");
        assert_eq!(vm.view().edit, EditState::Idle);
    }
}

#[test]
fn taps_past_the_end_and_a_move_onto_its_own_place_change_nothing() {
    let (rig, source) = rig_with(server(SourceKind::Jellyfin));
    let vm = page(&rig, "twice");
    let version = vm.version();
    vm.send(TrackListIntent::RemoveSong { index: 3 });
    vm.send(TrackListIntent::RemoveSong { index: u32::MAX });
    vm.send(TrackListIntent::MoveSong { from: 1, to: 1 });
    vm.send(TrackListIntent::MoveSong { from: 0, to: 3 });
    vm.send(TrackListIntent::MoveSong { from: 9, to: 0 });
    rig.spawner.run_all();
    assert_eq!(edits(&source), 0, "{:?}", source.calls());
    assert_eq!(ids(&vm), ["t1", "t2", "t1"]);
    assert_eq!(vm.view().edit, EditState::Idle);
    assert!(vm.view().notice.is_none());
    assert_eq!(vm.version(), version, "nothing to show, nothing rings");
}

#[test]
fn removing_the_last_song_leaves_an_empty_playlist_with_its_head() {
    let (rig, source) = rig_with(server(SourceKind::Subsonic));
    let vm = page(&rig, "one");
    vm.send(TrackListIntent::RemoveSong { index: 0 });
    rig.spawner.run_all();
    assert!(
        matches!(vm.view().screen, TrackListScreen::Empty { .. }),
        "{:?}",
        vm.view().screen
    );
    assert!(server_ids(&source, "one").is_empty());
    assert_eq!(vm.view().edit, EditState::Idle);
    // Undo brings it back.
    vm.send(TrackListIntent::RestoreSong {
        index: 0,
        track_id: "t2".into(),
    });
    rig.spawner.run_all();
    assert_eq!(ids(&vm), ["t2"]);
    assert_eq!(server_ids(&source, "one"), ["t2"]);
}

#[test]
fn the_owner_is_matched_without_regard_to_case_also_for_umlauts() {
    let list = PlaylistDetail::with_positions(
        Playlist {
            owner: Some("Jörg".into()),
            track_count: Some(1),
            ..Playlist::new("mine", "Meine")
        },
        vec![Track::new("t1", "Song t1")],
    );
    let source = MockSource::new(
        SourceKind::Subsonic,
        AccountKey::new("https://music.example.org", "jörg"),
        "jörg",
    )
    .with_tracks(vec![Track::new("t1", "Song t1")])
    .with_playlists(vec![list]);
    let (rig, source) = rig_with(source);
    let vm = page(&rig, "mine");
    vm.send(TrackListIntent::RemoveSong { index: 0 });
    rig.spawner.run_all();
    assert!(vm.view().notice.is_none(), "{:?}", vm.view().notice);
    assert!(
        server_ids(&source, "mine").is_empty(),
        "own playlist is editable"
    );
}
