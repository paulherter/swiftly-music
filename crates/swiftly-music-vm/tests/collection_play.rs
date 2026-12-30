#![allow(clippy::expect_used)]

//! Playing, queueing and downloading an album, a playlist or an artist straight from its tile.

mod common;

use std::sync::Arc;

use common::*;
use swiftly_l10n::Locale;
use swiftly_music::model::{
    Artist, Audiobook, CollectionKind, CollectionRef, Playlist, SourceKind, Track,
};
use swiftly_music::offline::{Directory, StoredFile};
use swiftly_music::source::{AudiobookDetail, PlayKind, PlaylistDetail};
use swiftly_music::{AccountKey, MockSource, MusicError, MusicSource};
use swiftly_music_vm::{
    ArtistIntent, ArtistVm, CollectionAction as A, CollectionIntent, CollectionVm, Connection,
    DownloadCommand, GenreIntent, GenreVm, MusicAccount, SmartDownloadsIntent, SmartDownloadsVm,
};
use swiftly_net::{ErrorKind, MockTransport};

type Vm = CollectionVm<MockTransport>;

fn tiles(rig: &Rig) -> (Vm, Arc<RecordingSink>) {
    let sink = Arc::new(RecordingSink::default());
    let vm = CollectionVm::new(
        rig.core.clone(),
        Locale::parse("de"),
        Arc::<RecordingSink>::clone(&sink),
    );
    (vm, sink)
}

fn album(id: &str) -> CollectionRef {
    CollectionRef::new(CollectionKind::Album, id, "Alpha")
}

fn playlist(id: &str) -> CollectionRef {
    CollectionRef::new(CollectionKind::Playlist, id, "Road trip")
}

fn run(vm: &Vm, reference: CollectionRef, action: A) {
    vm.send(CollectionIntent::Run { reference, action });
}

fn ids(tracks: &[Track]) -> Vec<&str> {
    tracks.iter().map(|t| t.id.as_str()).collect()
}

fn song(id: &str, artist: &str) -> Track {
    Track {
        artist_id: Some(artist.into()),
        album_id: Some("a1".into()),
        ..Track::new(id, format!("Song {id}"))
    }
}

/// `music()` with songs in the playlist, an artist and an audiobook that was begun.
fn server() -> MockSource {
    let part = |id: &str, resume: Option<f64>| Track {
        is_audiobook_part: true,
        resume_secs: resume,
        ..Track::new(id, id)
    };
    let book = Audiobook {
        id: "b1".into(),
        title: "Book".into(),
        ..Audiobook::default()
    };
    music()
        .with_playlists(vec![
            PlaylistDetail::with_positions(
                Playlist::new("p1", "Road trip"),
                vec![song("t3", "ar1"), song("t1", "ar1")],
            ),
            PlaylistDetail::with_positions(Playlist::new("p2", "Empty"), vec![]),
        ])
        .with_artists(vec![Artist::new("ar1", "Anna")])
        .with_audiobooks(vec![AudiobookDetail {
            audiobook: book,
            parts: vec![part("b1-1", None), part("b1-2", Some(30.0))],
        }])
}

/// Puts these songs of a collection on the device; `files` of them have their file.
fn on_device(rig: &Rig, reference: CollectionRef, tracks: &[Track], files: usize) {
    let mut dir = Directory::new();
    dir.add_collection(reference, tracks.to_vec(), 5);
    for track in &tracks[..files] {
        dir.record(StoredFile {
            path: format!("{}.mp3", track.id),
            track: track.clone(),
            size: 1_000,
            kind: PlayKind::Direct,
            mime: None,
            loaded_at: 7,
        });
    }
    let store = rig.core.active_store().expect("store");
    store.save_offline(&dir).expect("save");
}

fn offline() -> MusicError {
    MusicError::Net(ErrorKind::Network { code: -1009 })
}

#[test]
fn an_album_plays_from_its_tile_and_says_that_it_waits() {
    let (rig, _source) = rig_with(server());
    let (vm, sink) = tiles(&rig);
    run(&vm, album("a1"), A::Play);
    assert_eq!(vm.view().busy, ["album:a1"]);
    assert!(sink.requests().is_empty());
    rig.spawner.run_all();
    let played = sink.requests();
    assert_eq!(played.len(), 1);
    assert_eq!(ids(&played[0].tracks), ["t1", "t2", "t3"]);
    assert_eq!(played[0].collection.key(), "album:a1");
    assert_eq!((played[0].start, played[0].shuffle), (0, false));
    let view = vm.view();
    assert!(view.busy.is_empty());
    assert_eq!((view.done, &view.notice), (Some(A::Play), &None));

    run(&vm, playlist("p1"), A::Shuffle);
    assert_eq!(vm.view().done, None, "something new is under way");
    rig.spawner.run_all();
    let played = sink.requests();
    assert_eq!(ids(&played[1].tracks), ["t3", "t1"]);
    assert!(played[1].shuffle);
}

#[test]
fn a_tile_joins_the_queue_next_or_at_the_end() {
    let (rig, _source) = rig_with(server());
    let (vm, sink) = tiles(&rig);
    run(&vm, album("a1"), A::PlayNext);
    run(&vm, playlist("p1"), A::AddToQueue);
    assert_eq!(vm.view().busy, ["album:a1", "playlist:p1"]);
    rig.spawner.run_all();
    let own = |list: &[&str]| list.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
    assert_eq!(
        sink.enqueued(),
        [
            (own(&["t1", "t2", "t3"]), true),
            (own(&["t3", "t1"]), false)
        ]
    );
    assert!(sink.requests().is_empty());
}

#[test]
fn every_kind_of_tile_plays_what_its_page_would() {
    let (rig, source) = rig_with(server().with_tracks(vec![Track {
        favourite: true,
        genre: Some("Pop".into()),
        ..song("t1", "ar1")
    }]));
    let (vm, sink) = tiles(&rig);
    run(&vm, playlist("favourites"), A::Play);
    rig.spawner.run_all();
    run(
        &vm,
        CollectionRef::new(CollectionKind::Artist, "ar1", "Anna"),
        A::Play,
    );
    rig.spawner.run_all();
    run(
        &vm,
        CollectionRef::new(CollectionKind::Artist, "ar1", "Anna"),
        A::Shuffle,
    );
    rig.spawner.run_all();
    run(
        &vm,
        CollectionRef::new(CollectionKind::Audiobook, "b1", "Book"),
        A::Play,
    );
    rig.spawner.run_all();
    let played = sink.requests();
    assert_eq!(played[0].collection.title, "Lieblingssongs");
    assert_eq!(ids(&played[0].tracks), ["t1"]);
    assert_eq!(played[1].collection.key(), "artist:ar1");
    let calls = source.calls();
    assert!(calls.iter().any(|c| c.starts_with("top_tracks ar1")));
    assert!(
        calls.iter().any(|c| c.starts_with("all_tracks ar1")),
        "shuffled, an artist plays every song: {calls:?}"
    );
    let book = played.last().expect("book");
    assert_eq!(book.collection.key(), "audiobook:b1");
    assert_eq!(book.start, 1, "goes on in the part that was begun");
}

#[test]
fn a_genre_mix_of_the_recent_grid_plays_the_genre() {
    let (rig, source) = rig_with(server());
    let (vm, _sink) = tiles(&rig);
    let mix = CollectionRef::new(CollectionKind::Playlist, "mix:g:pop", "Pop");
    run(&vm, mix.clone(), A::Play);
    rig.spawner.run_all();
    assert!(
        !source.calls().iter().any(|c| c.starts_with("playlist ")),
        "no playlist of the server: {:?}",
        source.calls()
    );
    let asked = source.calls().len();
    run(&vm, mix, A::Download);
    assert!(vm.view().busy.is_empty(), "a mix is not kept");
    assert_eq!(source.calls().len(), asked);
}

#[test]
fn a_second_tap_asks_nothing_more_and_a_newer_play_wins() {
    let (rig, source) = rig_with(server());
    let (vm, sink) = tiles(&rig);
    run(&vm, album("a1"), A::Play);
    run(&vm, album("a1"), A::Play);
    assert_eq!(rig.spawner.pending(), 1);
    run(&vm, playlist("p1"), A::Play);
    assert_eq!(vm.view().busy, ["playlist:p1"]);
    rig.spawner.run_all();
    let played = sink.requests();
    assert_eq!(played.len(), 1);
    assert_eq!(played[0].collection.key(), "playlist:p1");
    assert_eq!(
        source
            .calls()
            .iter()
            .filter(|c| c.starts_with("album "))
            .count(),
        1
    );

    // The newer play does not take the songs away that join the queue.
    run(&vm, album("a1"), A::PlayNext);
    run(&vm, playlist("p1"), A::Play);
    rig.spawner.run_all();
    assert_eq!(sink.enqueued().len(), 1);
}

/// The pages of an artist and a genre, the shuffle of the library and the tiles ask the server first:
/// whatever was tapped last plays, however the answers come.
#[test]
fn of_two_wishes_on_different_pages_only_the_newer_one_plays() {
    let pop = |id: &str| Track {
        genre: Some("Pop".into()),
        ..song(id, "ar1")
    };
    let (rig, _source) = rig_with(server().with_tracks(vec![pop("t1"), pop("t2"), pop("t3")]));
    let (tile, sink) = tiles(&rig);
    let sinks = || Arc::<RecordingSink>::clone(&sink);
    let de = || Locale::parse("de");
    let artist = ArtistVm::new(rig.core.clone(), de(), "ar1", sinks(), now());
    let genre = GenreVm::new(rig.core.clone(), de(), "Pop", sinks());
    artist.send(ArtistIntent::Load);
    genre.send(GenreIntent::Load);
    rig.spawner.run_all();

    let artist_shuffle = || artist.send(ArtistIntent::Shuffle);
    let genre_mix = || genre.send(GenreIntent::PlayMix);
    let tap = || run(&tile, playlist("p1"), A::Play);
    let wishes: [(&str, &dyn Fn()); 3] = [
        ("artist:ar1", &artist_shuffle),
        ("playlist:mix:g:pop", &genre_mix),
        ("playlist:p1", &tap),
    ];
    for (_, older) in &wishes {
        for (key, newer) in &wishes {
            let before = sink.requests().len();
            older();
            newer();
            rig.spawner.run_all();
            let played = sink.requests();
            let new: Vec<String> = played[before..]
                .iter()
                .map(|r| r.collection.key())
                .collect();
            assert_eq!(new, [*key]);
        }
    }
    assert!(tile.view().busy.is_empty());
}

#[test]
fn cancelled_or_after_a_change_of_account_nothing_starts() {
    let (rig, _source) = rig_with(server());
    let (vm, sink) = tiles(&rig);
    run(&vm, album("a1"), A::Play);
    vm.send(CollectionIntent::Cancel);
    assert!(vm.view().busy.is_empty());
    rig.spawner.run_all();
    assert!(sink.requests().is_empty());

    run(&vm, album("a1"), A::Play);
    let other = MockSource::new(
        SourceKind::Subsonic,
        AccountKey::new("https://music.example.org", "ben"),
        "ben",
    );
    let mut account = account();
    if let MusicAccount::Subsonic { user, .. } = &mut account {
        *user = "ben".into();
    }
    let dynamic: Arc<dyn MusicSource> = Arc::new(other);
    rig.core.adopt(account, dynamic);
    rig.spawner.run_all();
    assert!(sink.requests().is_empty());
    assert!(vm.view().busy.is_empty());
}

#[test]
fn a_failure_names_the_reason_and_the_collection() {
    let (rig, source) = rig_with(server());
    let (vm, sink) = tiles(&rig);
    source.fail_with(Some(offline()));
    run(&vm, album("a1"), A::Play);
    rig.spawner.run_all();
    let view = vm.view();
    assert!(view.notice.is_some());
    assert_eq!(view.failed, Some(album("a1")));
    assert_eq!(view.done, None);
    assert!(view.busy.is_empty());
    vm.send(CollectionIntent::DismissNotice);
    assert_eq!(
        (vm.view().notice.clone(), vm.view().failed.clone()),
        (None, None)
    );

    source.fail_with(None);
    run(&vm, playlist("p2"), A::Play);
    rig.spawner.run_all();
    assert_eq!(vm.view().notice.as_deref(), Some("Hier ist noch nichts"));
    assert!(sink.requests().is_empty());
}

#[test]
fn an_album_that_is_on_the_device_whole_starts_at_once_without_the_server() {
    let (rig, source) = rig_with(server());
    let (vm, sink) = tiles(&rig);
    let tracks = [song("t1", "ar1"), song("t2", "ar1")];
    on_device(&rig, album("a1"), &tracks, 2);
    let asked = source.calls().len();
    run(&vm, album("a1"), A::Play);
    assert_eq!(ids(&sink.requests()[0].tracks), ["t1", "t2"]);
    assert!(vm.view().busy.is_empty());
    assert_eq!(source.calls().len(), asked);
}

#[test]
fn without_the_server_what_is_loaded_plays_and_only_that() {
    let (rig, source) = rig_with(server());
    let (vm, sink) = tiles(&rig);
    let tracks = [song("t1", "ar1"), song("t2", "ar1")];
    on_device(&rig, album("a1"), &tracks, 1);
    run(&vm, album("a1"), A::Play);
    rig.spawner.run_all();
    assert_eq!(
        sink.requests()[0].tracks.len(),
        3,
        "half loaded, the server is asked for the whole album"
    );
    source.fail_with(Some(offline()));
    run(&vm, album("a1"), A::Play);
    rig.spawner.run_all();
    assert_eq!(ids(&sink.requests()[1].tracks), ["t1"]);
    assert_eq!(vm.view().notice, None);
}

#[test]
fn a_tile_downloads_its_collection_once_and_takes_it_off() {
    let (rig, source) = rig_with(server());
    let (vm, _sink) = tiles(&rig);
    let host = SmartDownloadsVm::with_clock(rig.core.clone(), Locale::parse("de"), now());
    host.send(SmartDownloadsIntent::SetFreeSpace(Some(50_000_000_000)));
    host.send(SmartDownloadsIntent::NetworkChanged {
        connection: Connection::Wifi,
        now: 0.0,
    });
    host.send(SmartDownloadsIntent::Refresh);
    host.send(SmartDownloadsIntent::FolderListed { files: vec![] });
    host.take_commands();

    run(&vm, album("a1"), A::Download);
    rig.spawner.run_all();
    assert!(
        host.take_commands()
            .iter()
            .any(|c| matches!(c, DownloadCommand::Download { .. }))
    );
    assert_eq!(vm.view().done, Some(A::Download));
    let asked = source.calls().len();
    run(&vm, album("a1"), A::Download);
    assert_eq!(source.calls().len(), asked, "it is loading already");
    assert!(vm.view().busy.is_empty());

    run(&vm, album("a1"), A::RemoveDownload);
    let store = rig.core.active_store().expect("store");
    assert!(store.load_offline(None).collection("album:a1").is_none());

    // An artist is not kept as one.
    run(
        &vm,
        CollectionRef::new(CollectionKind::Artist, "ar1", "Anna"),
        A::Download,
    );
    assert!(vm.view().busy.is_empty());
}

#[test]
fn a_mix_to_an_album_plays_songs_like_it_under_its_own_name() {
    let (rig, source) = rig_with(server());
    let (vm, sink) = tiles(&rig);
    let tracks = [song("t1", "ar1")];
    on_device(&rig, album("a1"), &tracks, 1);
    run(&vm, album("a1"), A::Mix);
    rig.spawner.run_all();
    let played = sink.requests();
    assert_eq!(
        played.len(),
        1,
        "the server's songs, not the ones on the device"
    );
    assert_eq!(played[0].collection.key(), "playlist:mix:a:a1");
    assert_eq!(played[0].collection.title, "Mix zu Alpha");
    assert!(source.calls().iter().any(|c| c == "instant_mix"));

    let asked = source.calls().len();
    for none in [
        playlist("favourites"),
        playlist("mix:g:pop"),
        CollectionRef::new(CollectionKind::Audiobook, "b1", "Book"),
    ] {
        run(&vm, none, A::Mix);
        assert!(vm.view().busy.is_empty());
    }
    assert_eq!(source.calls().len(), asked);
}
