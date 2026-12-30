#![allow(clippy::expect_used, clippy::clone_on_ref_ptr)]

mod common;

use std::sync::Arc;

use common::{NOW, RecordingSink, music, now, rig_with};
use swiftly_l10n::Locale;
use swiftly_music::model::{Album, ArtistRef, Track};
use swiftly_music::{MockSource, MusicError};
use swiftly_music_vm::{AlbumIntent, AlbumScreen, AlbumVm, Heart, album_part};

type Vm = AlbumVm<swiftly_net::MockTransport>;

fn open(rig: &common::Rig, id: &str, tag: &str) -> (Vm, Arc<RecordingSink>) {
    let sink = Arc::new(RecordingSink::default());
    let vm = AlbumVm::new(
        rig.core.clone(),
        Locale::parse(tag),
        id,
        sink.clone(),
        now(),
    );
    (vm, sink)
}

fn loaded(rig: &common::Rig, id: &str, tag: &str) -> (Vm, Arc<RecordingSink>) {
    let (vm, sink) = open(rig, id, tag);
    vm.send(AlbumIntent::Load);
    rig.spawner.run_all();
    (vm, sink)
}

fn parts(vm: &Vm) -> (swiftly_music_vm::AlbumHead, Vec<swiftly_music_vm::TrackRow>) {
    match &vm.view().screen {
        AlbumScreen::Loaded { head, rows } => (head.clone(), rows.clone()),
        other => panic!("expected Loaded, got {other:?}"),
    }
}

fn rg_album(id: &str) -> Album {
    Album::new(id, "Long one")
}

#[test]
fn loading_then_the_head_and_the_rows() {
    let (rig, _source) = rig_with(music());
    let (vm, _sink) = open(&rig, "a1", "de");
    assert_eq!(vm.view().screen, AlbumScreen::Loading);
    vm.send(AlbumIntent::Load);
    assert_eq!(vm.view().screen, AlbumScreen::Loading, "the load is queued");
    rig.spawner.run_all();

    let (head, rows) = parts(&vm);
    assert_eq!(head.title, "Alpha");
    assert_eq!(head.artist_line.as_deref(), Some("Anna"));
    assert_eq!(head.facts, "Pop \u{b7} 2023 \u{b7} 3 Songs \u{b7} 41 Min.");
    let cover = head.cover.expect("cover");
    assert_eq!(
        cover.px1200.as_deref(),
        Some("mock://https://music.example.org/image/a1?edge=1200")
    );
    assert_eq!(head.tint_key, cover.px300);
    assert!(head.tint.is_none(), "no cover decoded yet");

    assert_eq!(rows.len(), 3);
    assert_eq!((rows[0].number, rows[0].title.as_str()), (1, "Song t1"));
    assert_eq!(rows[0].duration.as_deref(), Some("10:00"));
    assert_eq!(rows[0].extra_artists, None);
    assert!(rows[0].favourite);
    assert_eq!(
        rows[1].extra_artists.as_deref(),
        Some("Dora"),
        "Anna is the album's artist"
    );
    assert_eq!(rows[2].duration.as_deref(), Some("16:00"));
    assert_eq!(vm.view().play_label, "Abspielen");
    assert_eq!(vm.view().shuffle_label, "Zufall");
}

#[test]
fn a_row_carries_its_own_artist_id_not_the_albums() {
    // A compilation: the album is by "ar1", the second track by someone else.
    let on_a1 = |id: &str, artist_id: Option<&str>| Track {
        album_id: Some("a1".into()),
        artist_id: artist_id.map(Into::into),
        ..Track::new(id, format!("Song {id}"))
    };
    let source = music().with_tracks(vec![
        on_a1("t1", Some("ar1")),
        on_a1("t2", Some("ar9")),
        on_a1("t3", None),
    ]);
    let (rig, _source) = rig_with(source);
    let (vm, _sink) = loaded(&rig, "a1", "de");
    let (_head, rows) = parts(&vm);
    let ids: Vec<Option<&str>> = rows.iter().map(|r| r.artist_id.as_deref()).collect();
    assert_eq!(ids, [Some("ar1"), Some("ar9"), None]);
}

#[test]
fn the_head_and_the_rows_name_every_artist_with_its_page() {
    let refs = |ids: &[(&str, &str)]| -> Vec<ArtistRef> {
        ids.iter().map(|(i, n)| ArtistRef::new(*i, *n)).collect()
    };
    let duo = refs(&[("ar1", "Anna"), ("ar2", "Ben")]);
    let guests = refs(&[("ar1", "Anna"), ("ar7", "Gast")]);
    let names = |r: &[ArtistRef]| r.iter().map(|a| a.name.clone()).collect::<Vec<_>>();
    let source = music()
        .with_albums(vec![Album {
            artists: names(&duo),
            artist_refs: duo.clone(),
            ..rg_album("a1")
        }])
        .with_tracks(vec![Track {
            album_id: Some("a1".into()),
            artists: names(&guests),
            artist_refs: guests.clone(),
            ..Track::new("t1", "Song t1")
        }]);
    let (rig, _source) = rig_with(source);
    let (vm, _sink) = loaded(&rig, "a1", "de");
    let (head, rows) = parts(&vm);
    assert_eq!(head.artists, duo);
    assert_eq!(rows[0].artists, guests);
    assert_eq!(rows[0].extra_artists.as_deref(), Some("Gast"));
}

#[test]
fn the_artist_line_joins_several_artists_and_long_albums_say_hours() {
    let long = Album {
        artists: vec!["Anna".into(), "Ben".into()],
        year: None,
        duration_secs: Some(3900.0),
        track_count: Some(1),
        ..rg_album("a9")
    };
    let source = music().with_albums(vec![long]);
    let (rig, _source) = rig_with(source);
    let (vm, _sink) = loaded(&rig, "a9", "de");
    // No tracks on the mock for a9: the album is empty, but the head is there.
    let AlbumScreen::Empty { head, title } = &vm.view().screen else {
        panic!("expected Empty, got {:?}", vm.view().screen);
    };
    assert_eq!(title, "Hier ist noch nichts");
    assert_eq!(head.artist_line.as_deref(), Some("Anna und Ben"));
    assert_eq!(head.facts, "1 Song \u{b7} 1 Std. 5 Min.");
}

#[test]
fn an_error_says_why_and_retry_loads_again() {
    let (rig, source) = rig_with(music());
    source.fail_call("album", Some(MusicError::NotFound));
    let (vm, _sink) = loaded(&rig, "a1", "de");
    let AlbumScreen::Error {
        message,
        retry_label,
    } = &vm.view().screen
    else {
        panic!("expected Error, got {:?}", vm.view().screen);
    };
    assert_eq!(message, "Das gibt es auf dem Server nicht.");
    assert_eq!(retry_label, "Erneut versuchen");

    source.fail_call("album", None);
    vm.send(AlbumIntent::Retry);
    assert_eq!(vm.view().screen, AlbumScreen::Loading);
    rig.spawner.run_all();
    assert!(matches!(vm.view().screen, AlbumScreen::Loaded { .. }));
}

#[test]
fn the_tint_bumps_the_version_once_when_the_cover_is_seen() {
    let (rig, _source) = rig_with(music());
    let (vm, _sink) = loaded(&rig, "a1", "de");
    let red = [200u8, 30, 30, 255].repeat(4);

    let before = vm.version();
    let tint = vm.cover_seen(&red, 2, 2).expect("tint");
    assert!(vm.version() > before, "the head changed");
    let change = futures_executor::block_on(vm.changed(before));
    assert_eq!(change.parts, album_part::VIEW);
    assert_eq!(parts(&vm).0.tint, Some(tint));

    // The same cover again costs nothing and rings nothing.
    let after = vm.version();
    vm.cover_seen(&red, 2, 2).expect("known");
    assert_eq!(vm.version(), after);

    // A tint computed earlier under the same key (the start page's tile) is there at once.
    let (second, _sink) = loaded(&rig, "a1", "de");
    assert_eq!(parts(&second).0.tint, Some(tint));
}

#[test]
fn a_heart_flips_at_once_and_stays_when_the_server_agrees() {
    let (rig, source) = rig_with(music());
    let (vm, _sink) = loaded(&rig, "a1", "de");
    vm.send(AlbumIntent::ToggleFavourite(Heart::Track(1)));
    assert!(parts(&vm).1[1].favourite, "optimistic");
    assert!(
        !source
            .calls()
            .iter()
            .any(|c| c.starts_with("set_favourite")),
        "not sent yet"
    );
    // A second tap while the request is in flight changes nothing.
    vm.send(AlbumIntent::ToggleFavourite(Heart::Track(1)));
    assert_eq!(rig.spawner.pending(), 1);
    rig.spawner.run_all();
    assert!(parts(&vm).1[1].favourite);
    assert_eq!(
        source
            .calls()
            .iter()
            .filter(|c| *c == "set_favourite track:t2 true")
            .count(),
        1
    );
    assert_eq!(vm.view().notice, None);

    // The album's own heart, and off again.
    vm.send(AlbumIntent::ToggleFavourite(Heart::Album));
    assert!(parts(&vm).0.favourite);
    rig.spawner.run_all();
    vm.send(AlbumIntent::ToggleFavourite(Heart::Track(0)));
    assert!(!parts(&vm).1[0].favourite);
    rig.spawner.run_all();
    assert!(
        source
            .calls()
            .contains(&"set_favourite album:a1 true".to_owned())
    );
    assert!(
        source
            .calls()
            .contains(&"set_favourite track:t1 false".to_owned())
    );
}

#[test]
fn a_refused_heart_goes_back_with_a_notice() {
    let (rig, source) = rig_with(music());
    let (vm, _sink) = loaded(&rig, "a1", "de");
    source.fail_call("set_favourite", Some(MusicError::Http { status: 500 }));
    vm.send(AlbumIntent::ToggleFavourite(Heart::Track(1)));
    assert!(parts(&vm).1[1].favourite);
    assert_eq!(vm.view().notice, None);
    rig.spawner.run_all();
    assert!(!parts(&vm).1[1].favourite, "rolled back");
    assert!(vm.view().notice.as_ref().is_some_and(|n| !n.is_empty()));

    vm.send(AlbumIntent::DismissNotice);
    assert_eq!(vm.view().notice, None);

    // The same on the album's heart; a later success clears the notice.
    vm.send(AlbumIntent::ToggleFavourite(Heart::Album));
    rig.spawner.run_all();
    assert!(!parts(&vm).0.favourite);
    source.fail_call("set_favourite", None);
    vm.send(AlbumIntent::ToggleFavourite(Heart::Album));
    assert_eq!(vm.view().notice, None, "a new try clears the old notice");
    rig.spawner.run_all();
    assert!(parts(&vm).0.favourite);
}

#[test]
fn the_playing_row_follows_the_player() {
    let (rig, _source) = rig_with(music());
    let (vm, _sink) = loaded(&rig, "a1", "de");
    vm.send(AlbumIntent::SetPlaying(Some("t2".into())));
    let playing: Vec<bool> = parts(&vm).1.iter().map(|r| r.playing).collect();
    assert_eq!(playing, [false, true, false]);
    vm.send(AlbumIntent::SetPlaying(None));
    assert!(parts(&vm).1.iter().all(|r| !r.playing));
}

#[test]
fn play_requests_go_to_the_sink_and_the_album_is_remembered_as_recent() {
    let (rig, _source) = rig_with(music());
    let (vm, sink) = loaded(&rig, "a1", "de");

    vm.send(AlbumIntent::PlayAll);
    vm.send(AlbumIntent::Shuffle);
    vm.send(AlbumIntent::PlayFrom(2));
    vm.send(AlbumIntent::PlayFrom(3)); // no such row
    let requests = sink.requests();
    assert_eq!(requests.len(), 3);
    assert_eq!((requests[0].start, requests[0].shuffle), (0, false));
    assert_eq!((requests[1].start, requests[1].shuffle), (0, true));
    assert_eq!((requests[2].start, requests[2].shuffle), (2, false));
    assert_eq!(requests[0].collection.key(), "album:a1");
    let ids: Vec<&str> = requests[0].tracks.iter().map(|t| t.id.as_str()).collect();
    assert_eq!(ids, ["t1", "t2", "t3"]);

    let recent = rig.core.active_store().expect("store").load_recent();
    assert_eq!(recent.len(), 1);
    assert_eq!(recent[0].id, "a1");
    assert_eq!(recent[0].time, Some(NOW));
}

#[test]
fn play_next_and_add_to_queue_hand_the_whole_album_to_the_sink() {
    let (rig, _source) = rig_with(music());
    let (vm, sink) = loaded(&rig, "a1", "de");
    vm.send(AlbumIntent::PlayNext);
    vm.send(AlbumIntent::AddToQueue);
    let all: Vec<String> = ["t1", "t2", "t3"].map(String::from).to_vec();
    assert_eq!(sink.enqueued(), vec![(all.clone(), true), (all, false)]);
    assert!(sink.requests().is_empty(), "nothing is replaced");
    assert!(parts(&vm).0.artist_id.is_some() || parts(&vm).0.artist_line.is_none());
}

#[test]
fn a_song_row_plays_next_or_joins_the_queue_alone() {
    let (rig, _source) = rig_with(music());
    let (vm, sink) = loaded(&rig, "a1", "de");
    vm.send(AlbumIntent::SongPlayNext(1));
    vm.send(AlbumIntent::SongAddToQueue(2));
    vm.send(AlbumIntent::SongPlayNext(3)); // no such row
    assert_eq!(
        sink.enqueued(),
        vec![
            (vec!["t2".to_owned()], true),
            (vec!["t3".to_owned()], false)
        ]
    );
    assert!(sink.requests().is_empty(), "nothing is replaced");
}

#[test]
fn a_song_mix_plays_the_song_first_then_songs_like_it_as_one_request() {
    let (rig, _source) = rig_with(music());
    let (vm, sink) = loaded(&rig, "a1", "de");
    vm.send(AlbumIntent::SongMix(1));
    vm.send(AlbumIntent::SongMix(99)); // no such row
    rig.spawner.run_all();
    let requests = sink.requests();
    assert_eq!(requests.len(), 1, "a row that is not there starts nothing");
    let request = &requests[0];
    assert_eq!(request.tracks[0].id, "t2");
    assert_eq!((request.start, request.shuffle), (0, false));
    assert!(
        request.collection.title.starts_with("Mix zu "),
        "{:?}",
        request.collection
    );
    assert!(sink.enqueued().is_empty());
}

#[test]
fn a_song_mix_that_does_not_come_says_so_until_the_notice_is_read() {
    let (rig, source) = rig_with(music().without_song_mix());
    let (vm, sink) = loaded(&rig, "a1", "de");
    vm.send(AlbumIntent::SongMix(1));
    rig.spawner.run_all();
    assert!(sink.requests().is_empty());
    assert_eq!(
        vm.view().notice.as_deref(),
        Some("Zu diesem Song gibt es keinen Mix.")
    );
    vm.send(AlbumIntent::DismissNotice);
    assert_eq!(vm.view().notice, None);

    source.fail_call("similar_songs", Some(MusicError::Http { status: 500 }));
    vm.send(AlbumIntent::SongMix(1));
    rig.spawner.run_all();
    assert!(vm.view().notice.is_some(), "a failure is told too");
    assert!(sink.requests().is_empty());
}

#[test]
fn the_rows_name_the_disc_only_on_an_album_with_several() {
    let on = |id: &str, disc: Option<u32>, number: u32| Track {
        album_id: Some("a1".into()),
        disc_number: disc,
        track_number: Some(number),
        ..Track::new(id, id)
    };
    let discs = |tracks: Vec<Track>| {
        let (rig, _source) = rig_with(music().with_tracks(tracks));
        let (vm, _sink) = loaded(&rig, "a1", "de");
        parts(&vm)
            .1
            .into_iter()
            .map(|r| (r.disc, r.disc_title))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        discs(vec![
            on("t1", Some(1), 1),
            on("t2", Some(1), 2),
            on("t3", Some(2), 1),
            on("t4", Some(2), 2),
        ]),
        [
            (Some(1), Some("CD 1".to_owned())),
            (Some(1), None),
            (Some(2), Some("CD 2".to_owned())),
            (Some(2), None),
        ]
    );
    assert_eq!(
        discs(vec![on("t1", Some(1), 1), on("t2", Some(1), 2)]),
        vec![(None::<u32>, None::<String>); 2]
    );
    assert_eq!(
        discs(vec![on("t1", None, 1)]),
        vec![(None::<u32>, None::<String>)]
    );
}

#[test]
fn nothing_plays_before_the_album_is_loaded_or_when_it_has_no_tracks() {
    let (rig, _source) = rig_with(music());
    let (vm, sink) = open(&rig, "a1", "de");
    vm.send(AlbumIntent::PlayAll);
    assert!(sink.requests().is_empty());

    let empty = MockSource::new(
        swiftly_music::SourceKind::Subsonic,
        swiftly_music::AccountKey::new("https://music.example.org", "anna"),
        "anna",
    )
    .with_albums(vec![rg_album("e1")]);
    let (rig, _source) = rig_with(empty);
    let (vm, sink) = loaded(&rig, "e1", "de");
    vm.send(AlbumIntent::Shuffle);
    assert!(sink.requests().is_empty());
    assert!(
        rig.core
            .active_store()
            .expect("store")
            .load_recent()
            .is_empty()
    );
}

#[test]
fn concurrent_heart_and_notice_changes_leave_the_view_in_step_with_the_data() {
    let (rig, source) = rig_with(music());
    let (vm, _sink) = loaded(&rig, "a1", "de");
    source.fail_call("set_favourite", Some(MusicError::Unsupported));
    let spawner = Arc::clone(&rig.spawner);
    let a = {
        let vm = vm.clone();
        let spawner = Arc::clone(&spawner);
        std::thread::spawn(move || {
            for _ in 0..300 {
                vm.send(AlbumIntent::ToggleFavourite(Heart::Track(1)));
                spawner.run_all();
            }
        })
    };
    let b = {
        let vm = vm.clone();
        std::thread::spawn(move || {
            for _ in 0..300 {
                vm.send(AlbumIntent::DismissNotice);
            }
        })
    };
    a.join().expect("hearts");
    b.join().expect("notices");
    rig.spawner.run_all();
    let settled = vm.view();
    // Any rebuild from the data gives the same view: the stored one is not a stale build.
    vm.send(AlbumIntent::DismissNotice);
    assert_eq!(vm.view().screen, settled.screen);
}

#[test]
fn the_first_genre_leads_the_facts_line() {
    let album = Album {
        genres: vec![" ".into(), "Rock".into(), "Blues".into()],
        year: Some(2014),
        duration_secs: Some(2400.0),
        track_count: Some(3),
        ..rg_album("a9")
    };
    let source = music().with_albums(vec![album]);
    let (rig, _source) = rig_with(source);
    let (vm, _sink) = loaded(&rig, "a9", "de");
    let AlbumScreen::Empty { head, .. } = &vm.view().screen else {
        panic!("expected Empty, got {:?}", vm.view().screen);
    };
    assert_eq!(head.facts, "Rock \u{b7} 2014 \u{b7} 3 Songs \u{b7} 40 Min.");
}

#[test]
fn the_end_of_the_page_has_date_summary_label_and_more_by_in_german() {
    let album = Album {
        release_date: Some("2024-03-12".into()),
        label: Some(" Sony Music ".into()),
        duration_secs: Some(2_880.0),
        track_count: Some(14),
        artist_id: Some("ar1".into()),
        ..rg_album("a9")
    };
    let other = |id: &str, year: i32| Album {
        year: Some(year),
        artist_id: Some("ar1".into()),
        ..Album::new(id, format!("Other {id}"))
    };
    let source = music()
        .with_albums(vec![album, other("b1", 2021), other("b2", 2019)])
        .with_artists(vec![swiftly_music::model::Artist::new("ar1", "Anna")]);
    let (rig, _source) = rig_with(source);
    let (vm, _sink) = loaded(&rig, "a9", "de");
    let AlbumScreen::Empty { head, .. } = &vm.view().screen else {
        panic!("expected Empty, got {:?}", vm.view().screen);
    };
    assert_eq!(head.release_date.as_deref(), Some("12. M\u{e4}rz 2024"));
    assert_eq!(head.summary.as_deref(), Some("14 Songs, 48 Minuten"));
    assert_eq!(head.track_count, Some(14));
    assert_eq!(head.duration_secs, Some(2_880.0));
    assert_eq!(head.label.as_deref(), Some("Sony Music"));
    let more = head.more_by.as_ref().expect("more by the artist");
    assert_eq!(more.title, "Mehr von Anna");
    let ids: Vec<&str> = more.albums.iter().map(|a| a.id.as_str()).collect();
    assert!(!ids.contains(&"a9"), "not the album itself: {ids:?}");
    assert!(ids.contains(&"b1") && ids.contains(&"b2"), "{ids:?}");
}

#[test]
fn a_line_without_a_value_is_left_out_and_long_albums_say_hours() {
    let album = Album {
        duration_secs: Some(4_320.0),
        track_count: Some(1),
        ..rg_album("a9")
    };
    let (rig, _source) = rig_with(music().with_albums(vec![album]));
    let (vm, _sink) = loaded(&rig, "a9", "de");
    let AlbumScreen::Empty { head, .. } = &vm.view().screen else {
        panic!("expected Empty, got {:?}", vm.view().screen);
    };
    assert_eq!(head.release_date, None);
    assert_eq!(head.label, None);
    assert_eq!(head.more_by, None);
    assert_eq!(
        head.summary.as_deref(),
        Some("1 Song, 1 Stunde, 12 Minuten")
    );

    let hour = Album {
        duration_secs: Some(3_600.0),
        track_count: Some(12),
        release_date: Some("kaputt".into()),
        ..rg_album("a8")
    };
    let (rig, _source) = rig_with(music().with_albums(vec![hour]));
    let (vm, _sink) = loaded(&rig, "a8", "de");
    let AlbumScreen::Empty { head, .. } = &vm.view().screen else {
        panic!("expected Empty");
    };
    assert_eq!(head.summary.as_deref(), Some("12 Songs, 1 Stunde"));
    assert_eq!(head.release_date, None, "not a date: no line");
}
