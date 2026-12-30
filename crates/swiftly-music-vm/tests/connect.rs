#![allow(clippy::expect_used, clippy::clone_on_ref_ptr)]

//! Connect over a fake engine, a fake socket, a scripted server and a fake clock: which sessions are
//! offered, the mirror at launch, the hand-over in both directions, own commands against polls, the
//! socket's back-off, orders from outside, the saved queue of Navidrome.

mod common;

use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::task::Poll;
use std::time::Duration;

use common::*;
use serde_json::{Value, json};
use swiftly_jellyfin::MusicSession;
use swiftly_l10n::Locale;
use swiftly_music::lyrics::Lyrics;
use swiftly_music::model::{CollectionKind, CollectionRef, ImageRef, SourceKind, Track};
use swiftly_music::{AccountKey, MockSource, MusicError, NowPlaying};
use swiftly_music_vm::{
    AudioEngine, AudioEvent, ConnectIntent, ConnectNotice, ConnectSocket, ConnectVm, ControlKind,
    DeviceRole, LibraryCapsule, LibraryIntent, LibraryScreen, LibraryVm, LyricsState, MusicAccount,
    MusicSettingsIntent, OutputState, OutputTarget, PlayRequest, PlaySink, PlayerIntent, PlayerVm,
    RemoteControl, RemotePhase, RowPlace, Sleeper, StoredMode,
};
use swiftly_net::MockTransport;
use swiftly_runtime::{Clock, FakeClock};

#[derive(Default)]
struct FakeEngine {
    log: Mutex<Vec<String>>,
}

impl FakeEngine {
    fn log(&self) -> Vec<String> {
        self.log.lock().expect("lock").clone()
    }
    fn push(&self, line: String) {
        self.log.lock().expect("lock").push(line);
    }
    fn loads(&self) -> Vec<(String, f64)> {
        self.log()
            .iter()
            .filter_map(|l| l.strip_prefix("load "))
            .map(|l| {
                let (url, start) = l.rsplit_once(' ').expect("start");
                (
                    url.rsplit('/').next().expect("id").to_owned(),
                    start.parse().expect("number"),
                )
            })
            .collect()
    }
}

impl AudioEngine for FakeEngine {
    fn load(&self, url: &str, start_s: f64, _gain: f32) {
        self.push(format!("load {url} {start_s}"));
    }
    fn preload_next(&self, _url: &str, _gain: f32) {}
    fn clear_preload(&self) {}
    fn play(&self) {
        self.push("play".into());
    }
    fn pause(&self) {
        self.push("pause".into());
    }
    fn seek(&self, seconds: f64) {
        self.push(format!("seek {seconds}"));
    }
    fn set_gain(&self, _gain: f32) {}
    fn stop(&self) {
        self.push("stop".into());
    }
}

struct FakeSleeper(FakeClock);

impl Sleeper for FakeSleeper {
    fn sleep(&self, seconds: f64) -> Pin<Box<dyn std::future::Future<Output = ()> + Send>> {
        let clock = self.0.clone();
        let until = clock.now() + Duration::from_secs_f64(seconds);
        Box::pin(std::future::poll_fn(move |_| {
            if clock.now() >= until {
                Poll::Ready(())
            } else {
                Poll::Pending
            }
        }))
    }
}

/// The socket of the host: records what the machine asks.
#[derive(Default)]
struct FakeSocket {
    log: Mutex<Vec<String>>,
}

impl FakeSocket {
    fn count(&self, prefix: &str) -> usize {
        self.log
            .lock()
            .expect("lock")
            .iter()
            .filter(|l| l.starts_with(prefix))
            .count()
    }
}

impl ConnectSocket for FakeSocket {
    fn open(&self, url: &str) {
        self.log.lock().expect("lock").push(format!("open {url}"));
    }
    fn close(&self) {
        self.log.lock().expect("lock").push("close".into());
    }
    fn send(&self, text: &str) {
        self.log.lock().expect("lock").push(format!("send {text}"));
    }
}

struct World {
    rig: Rig,
    source: Arc<MockSource>,
    engine: Arc<FakeEngine>,
    socket: Arc<FakeSocket>,
    clock: FakeClock,
    player: PlayerVm<MockTransport>,
    vm: ConnectVm<MockTransport>,
}

fn unix_now(clock: &FakeClock) -> swiftly_music_vm::Now {
    let clock = clock.clone();
    Arc::new(move || NOW + i64::try_from(clock.now().as_millis()).expect("millis"))
}

fn song(id: &str) -> Track {
    Track {
        album_id: Some("a1".into()),
        duration_secs: Some(200.0),
        artist: Some("Anna".into()),
        album: Some("Alpha".into()),
        image: Some(ImageRef::new("a1")),
        ..Track::new(id, format!("Song {id}"))
    }
}

fn source(kind: SourceKind) -> MockSource {
    MockSource::new(
        kind,
        AccountKey::new("https://music.example.org", "anna"),
        "anna",
    )
    .with_tracks(vec![song("t1"), song("t2"), song("t3")])
}

fn world(kind: SourceKind) -> World {
    let (rig, source) = rig_with(source(kind));
    world_of(rig, source)
}

fn world_of(rig: Rig, source: Arc<MockSource>) -> World {
    let engine = Arc::new(FakeEngine::default());
    let clock = FakeClock::new();
    let player = PlayerVm::with_seed(
        rig.core.clone(),
        engine.clone(),
        Arc::new(FakeSleeper(clock.clone())),
        Arc::new(clock.clone()),
        unix_now(&clock),
        7,
    );
    let socket = Arc::new(FakeSocket::default());
    let vm = ConnectVm::new(
        rig.core.clone(),
        player.clone(),
        socket.clone(),
        Arc::new(FakeSleeper(clock.clone())),
        unix_now(&clock),
    );
    World {
        rig,
        source,
        engine,
        socket,
        clock,
        player,
        vm,
    }
}

impl World {
    fn settle(&self) {
        self.rig.spawner.poll_all();
    }

    fn advance(&self, seconds: f64) {
        self.clock.advance(Duration::from_secs_f64(seconds));
        self.settle();
    }

    fn send(&self, intent: ConnectIntent) {
        self.vm.send(intent);
        self.settle();
    }

    fn event(&self, event: AudioEvent) {
        self.player.engine_event(event);
        self.settle();
    }

    /// Plays `n` songs of 200 s from `start` here and brings the song to sound.
    fn play_here(&self, n: usize, start: usize) {
        self.player.play(PlayRequest {
            collection: CollectionRef::new(CollectionKind::Album, "a1", "Alpha"),
            tracks: (0..n).map(|i| song(&format!("s{i}"))).collect(),
            start,
            shuffle: false,
        });
        self.settle();
        self.event(AudioEvent::Loaded {
            duration: Some(200.0),
        });
        self.event(AudioEvent::Playing);
    }

    fn labels(&self) -> Vec<String> {
        self.vm
            .devices()
            .devices
            .iter()
            .map(|d| d.label.clone())
            .collect()
    }
}

/// One session as `GET Sessions` writes it. `song`: id and type of what plays; `paused`.
fn session(
    id: &str,
    client: &str,
    device: &str,
    song: Option<(&str, &str)>,
    paused: bool,
    seconds: f64,
) -> MusicSession {
    let mut v = json!({
        "Id": id,
        "UserId": "anna",
        "DeviceId": format!("dev-{id}"),
        "DeviceName": device,
        "Client": client,
        "SupportsRemoteControl": true,
        "PlayableMediaTypes": ["Audio"],
        "SupportedCommands": ["PlayState", "SetVolume"],
        "LastActivityDate": "2023-11-14T22:13:20Z",
        "PlayState": {"IsPaused": paused, "PositionTicks": (seconds * 10_000_000.0) as i64, "VolumeLevel": 40},
    });
    if let Some((item, kind)) = song {
        v["NowPlayingItem"] = json!({
            "Id": item, "Name": format!("Song {item}"), "Type": kind,
            "MediaType": if kind == "Audio" { "Audio" } else { "Video" },
            "RunTimeTicks": 2_000_000_000_i64,
        });
        v["LastPlaybackCheckIn"] = Value::from("2023-11-14T22:13:20Z");
        v["NowPlayingQueue"] = json!([
            {"Id": "t1", "PlaylistItemId": "p0"},
            {"Id": "t2", "PlaylistItemId": "p1"},
            {"Id": "t3", "PlaylistItemId": "p2"},
        ]);
        v["PlaylistItemId"] = Value::from(match item {
            "t1" => "p0",
            "t2" => "p1",
            _ => "p2",
        });
    }
    MusicSession::from_value(&v).expect("session")
}

fn web_plays(id: &str, item: &str, seconds: f64) -> MusicSession {
    session(
        id,
        "Jellyfin Web",
        "Firefox",
        Some((item, "Audio")),
        false,
        seconds,
    )
}

// ---------------------------------------------------------------- what is offered

#[test]
fn only_music_sessions_are_offered_never_video_or_the_player() {
    let w = world(SourceKind::Jellyfin);
    w.source.set_sessions(vec![
        session(
            "web",
            "Jellyfin Web",
            "Firefox",
            Some(("t1", "Audio")),
            true,
            12.0,
        ),
        session(
            "film",
            "Jellyfin Web",
            "Chrome",
            Some(("m1", "Movie")),
            false,
            99.0,
        ),
        session("player", "Swiftly Player", "Apple TV", None, false, 0.0),
        session(
            "playerm",
            "Swiftly Player",
            "iPad",
            Some(("t2", "Audio")),
            true,
            5.0,
        ),
        session("tv", "Jellyfin Android TV", "Shield", None, false, 0.0),
        session(
            "ipad",
            "Swiftly Music",
            "Paul\u{2019}s iPad",
            None,
            false,
            0.0,
        ),
    ]);
    w.send(ConnectIntent::Start);
    let devices = w.vm.devices();
    assert_eq!(devices.control, ControlKind::Full);
    assert_eq!(
        w.labels(),
        vec![
            "Paul\u{2019}s Ger\u{e4}t",
            "Jellyfin Web \u{b7} Firefox",
            "Paul\u{2019}s iPad"
        ]
    );
    assert_eq!(devices.devices[0].role, DeviceRole::ThisDevice);
    assert_eq!(devices.devices[1].role, DeviceRole::Other);
    assert_eq!(devices.devices[1].song.as_deref(), Some("Song t1"));
    assert_eq!(devices.devices[2].role, DeviceRole::SwiftlyMusic);
    // Nothing plays over there: nothing is mirrored.
    assert_eq!(w.vm.output().state, OutputState::ThisDevice);
}

#[test]
fn a_device_row_shows_artist_and_cover_of_what_runs_there() {
    let w = world(SourceKind::Jellyfin);
    let mut playing = web_plays("web", "t9", 12.0);
    let item = json!({
        "Id": "t9", "Name": "Song t9", "Type": "Audio", "MediaType": "Audio",
        "Artists": ["Anna", "Ben"], "AlbumId": "a9", "AlbumPrimaryImageTag": "tag9",
    });
    playing.running = Some(serde_json::from_value(item).expect("item"));
    w.source
        .set_sessions(vec![playing, web_plays("bare", "t8", 12.0)]);
    w.send(ConnectIntent::Start);
    let devices = w.vm.devices();
    let row = |id: &str| devices.devices.iter().find(|d| d.session == id);
    let web = row("web").expect("the browser");
    assert_eq!(web.artist.as_deref(), Some("Anna, Ben"));
    let cover = web.cover.as_ref().expect("a cover");
    let small = cover.px300.as_deref().expect("an address");
    assert!(small.contains("/a9?"), "{small}");
    let bare = row("bare").expect("the other browser");
    assert_eq!((bare.artist.as_deref(), &bare.cover), (None, &None));
    let here = &devices.devices[0];
    assert_eq!((here.artist.as_deref(), &here.cover), (None, &None));
}

#[test]
fn this_device_announces_itself_and_opens_the_socket() {
    let w = world(SourceKind::Jellyfin);
    w.send(ConnectIntent::Start);
    assert_eq!(w.source.capabilities_reported(), 1);
    assert_eq!(w.socket.count("open "), 1);
    assert!(
        w.socket.log.lock().expect("lock")[0].contains("swiftly-music-install1"),
        "the device id of the music app, not the player's"
    );
    // A second start changes nothing.
    w.send(ConnectIntent::Start);
    assert_eq!(w.source.capabilities_reported(), 1);
    assert_eq!(w.socket.count("open "), 1);
}

// ---------------------------------------------------------------- mirror at launch

#[test]
fn music_in_the_browser_is_mirrored_at_launch() {
    let w = world(SourceKind::Jellyfin);
    w.source.set_sessions(vec![web_plays("web", "t2", 30.0)]);
    w.send(ConnectIntent::Start);
    let output = w.vm.output();
    assert!(
        matches!(&output.state, OutputState::Remote { name, .. } if name == "Jellyfin Web \u{b7} Firefox"),
        "{:?}",
        output.state
    );
    let remote = w.vm.remote().expect("remote");
    assert_eq!(remote.phase, RemotePhase::Playing);
    assert_eq!(
        remote.song.as_ref().map(|s| s.track_id.as_str()),
        Some("t2")
    );
    assert_eq!(remote.queue.len(), 3);
    assert_eq!(remote.current, Some(1));
    assert!(
        (remote.anchor.pos - 30.0).abs() < 2.0,
        "{}",
        remote.anchor.pos
    );
    assert!((remote.anchor.rate - 1.0).abs() < f64::EPSILON);
    assert_eq!(remote.volume, Some(0.4));
    // Titles of the queue are loaded for the screen.
    assert_eq!(remote.queue[0].title, "Song t1");
    assert!(remote.song.as_ref().expect("song").cover.is_some());
    // The player here says it too, and nothing sounds here.
    assert!(matches!(w.player.now().output, OutputTarget::Remote { .. }));
    assert!(w.engine.loads().is_empty());
    assert!(w.source.sent().is_empty());
}

#[test]
fn another_device_that_plays_on_rings_no_screen() {
    let w = world(SourceKind::Jellyfin);
    w.source.set_sessions(vec![web_plays("web", "t2", 30.0)]);
    w.send(ConnectIntent::Start);
    let before = w.vm.remote().expect("remote");
    w.advance(0.5);
    // Anything that reaches the machine without news about the song.
    w.send(ConnectIntent::SheetOpen(true));
    w.send(ConnectIntent::SheetOpen(false));
    let after = w.vm.remote().expect("remote");
    assert_eq!(after.anchor, before.anchor, "the same line");
}

#[test]
fn nothing_is_mirrored_while_this_device_plays() {
    let w = world(SourceKind::Jellyfin);
    w.play_here(3, 0);
    w.source.set_sessions(vec![web_plays("web", "t2", 30.0)]);
    w.send(ConnectIntent::Start);
    assert_eq!(w.vm.output().state, OutputState::ThisDevice);
    assert!(w.vm.remote().is_none());
    assert_eq!(w.engine.loads().len(), 1);
}

// ---------------------------------------------------------------- hand over, both ways

#[test]
fn play_here_takes_queue_and_position_and_stops_the_other_device() {
    let w = world(SourceKind::Jellyfin);
    w.source.set_sessions(vec![web_plays("web", "t2", 30.0)]);
    w.send(ConnectIntent::Start);
    assert!(w.engine.loads().is_empty(), "mirrored, not playing here");

    w.advance(5.0);
    w.send(ConnectIntent::PlayHere);
    let sent = w.source.sent();
    let stops: Vec<_> = sent
        .iter()
        .filter(|r| r.path == "Sessions/web/Playing/Stop")
        .collect();
    assert_eq!(stops.len(), 1, "{sent:?}");
    // The queue and the place came along; exactly one song was loaded here.
    let queue = w.player.queue();
    let ids: Vec<&str> = queue.rows.iter().map(|r| r.track_id.as_str()).collect();
    assert_eq!(ids, vec!["t1", "t2", "t3"]);
    assert_eq!(queue.current, Some(1));
    let loads = w.engine.loads();
    assert_eq!(loads.len(), 1, "{loads:?}");
    assert_eq!(loads[0].0, "t2");
    assert!(
        (loads[0].1 - 35.0).abs() < 3.0,
        "position carried on: {}",
        loads[0].1
    );
    assert_eq!(w.vm.output().state, OutputState::ThisDevice);
    assert!(w.vm.remote().is_none());
}

#[test]
fn play_on_sends_the_queue_around_the_song_then_stops_here() {
    let w = world(SourceKind::Jellyfin);
    w.source.set_sessions(vec![session(
        "ipad",
        "Swiftly Music",
        "Paul\u{2019}s iPad",
        None,
        false,
        0.0,
    )]);
    w.send(ConnectIntent::Start);
    w.play_here(300, 150);
    w.advance(10.0);
    w.send(ConnectIntent::SheetOpen(true));
    w.send(ConnectIntent::PlayOn {
        session: "ipad".into(),
    });
    let sent = w.source.sent();
    let play = sent
        .iter()
        .find(|r| r.path == "Sessions/ipad/Playing")
        .expect("queue sent");
    let query = |name: &str| {
        play.query
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.clone())
            .expect("query")
    };
    assert_eq!(query("playCommand"), "PlayNow");
    let ids = query("itemIds");
    assert_eq!(ids.split(',').count(), 200, "at most 200");
    assert!(ids.split(',').any(|i| i == "s150"));
    let start: usize = query("startIndex").parse().expect("index");
    assert_eq!(ids.split(',').nth(start), Some("s150"));
    assert!(query("startPositionTicks").parse::<i64>().expect("ticks") > 0);
    // Here it stands now.
    assert!(w.engine.log().contains(&"pause".to_owned()));
    assert!(matches!(w.vm.output().state, OutputState::Remote { .. }));
    assert!(matches!(w.player.now().output, OutputTarget::Remote { .. }));
}

#[test]
fn a_refused_hand_over_leaves_the_music_here_and_says_so() {
    let w = world(SourceKind::Jellyfin);
    w.source.set_sessions(vec![session(
        "ipad",
        "Swiftly Music",
        "iPad",
        None,
        false,
        0.0,
    )]);
    w.send(ConnectIntent::Start);
    w.play_here(3, 0);
    w.source.set_send_ok(false);
    w.send(ConnectIntent::SheetOpen(true));
    w.send(ConnectIntent::PlayOn {
        session: "ipad".into(),
    });
    assert_eq!(w.vm.output().state, OutputState::ThisDevice);
    assert_eq!(
        w.vm.notice(),
        Some(ConnectNotice::NotResponding("iPad".into()))
    );
    assert!(!w.engine.log().contains(&"pause".to_owned()));
}

/// The queues sent to `id` as (ids, start index, command).
fn queues_sent(w: &World, id: &str) -> Vec<(Vec<String>, usize, String)> {
    let path = format!("Sessions/{id}/Playing");
    w.source
        .sent()
        .iter()
        .filter(|r| r.path == path)
        .map(|r| {
            let query = |name: &str| {
                r.query
                    .iter()
                    .find(|(k, _)| k == name)
                    .map(|(_, v)| v.clone())
                    .unwrap_or_default()
            };
            (
                query("itemIds").split(',').map(str::to_owned).collect(),
                query("startIndex").parse().unwrap_or(0),
                query("playCommand"),
            )
        })
        .collect()
}

fn ask(w: &World, kind: CollectionKind, n: usize, start: usize, shuffle: bool) {
    w.player.play(PlayRequest {
        collection: CollectionRef::new(kind, "a1", "Alpha"),
        tracks: (0..n).map(|i| song(&format!("s{i}"))).collect(),
        start,
        shuffle,
    });
    w.settle();
}

/// The Mac plays, another album is started on the iPhone, and it played on the iPhone.
#[test]
fn whatever_is_started_here_plays_on_the_device_that_is_shown() {
    for kind in [
        CollectionKind::Album,
        CollectionKind::Playlist,
        CollectionKind::Artist,
        CollectionKind::Audiobook,
    ] {
        let w = world(SourceKind::Jellyfin);
        w.source.set_sessions(vec![web_plays("mac", "t2", 30.0)]);
        w.send(ConnectIntent::Start);
        assert!(w.vm.remote().is_some());
        ask(&w, kind, 4, 2, false);
        assert_eq!(
            queues_sent(&w, "mac"),
            [(
                vec!["s0".into(), "s1".into(), "s2".into(), "s3".into()],
                2,
                "PlayNow".into()
            )]
        );
        assert!(w.engine.loads().is_empty(), "nothing plays here");
        assert_eq!(stops(&w, "mac"), 0);
        // It is shown at once, with the title, the album and the artists that open their pages.
        let remote = w.vm.remote().expect("still over there");
        let shown = remote.song.as_ref().expect("song");
        assert_eq!(shown.track_id, "s2");
        assert_eq!(shown.title, "Song s2");
        assert_eq!(shown.album_id.as_deref(), Some("a1"));
        assert_eq!(remote.queue.len(), 4);
        assert_eq!(remote.current, Some(2));
    }
}

#[test]
fn a_song_started_after_choosing_the_other_device_plays_there() {
    let w = world(SourceKind::Jellyfin);
    let iphone = |song| session("iphone", "Swiftly Music", "iPhone", song, false, 0.0);
    w.source.set_sessions(vec![iphone(None)]);
    w.send(ConnectIntent::Start);
    w.play_here(3, 0);
    w.send(ConnectIntent::SheetOpen(true));
    w.send(ConnectIntent::PlayOn {
        session: "iphone".into(),
    });
    let here = w.engine.loads().len();
    // Songs the server knows, so that they can be fetched back.
    w.player.play(PlayRequest {
        collection: CollectionRef::new(CollectionKind::Playlist, "p1", "Alpha"),
        tracks: ["t1", "t2", "t3"].map(song).to_vec(),
        start: 1,
        shuffle: false,
    });
    w.settle();
    let sent = queues_sent(&w, "iphone");
    assert_eq!(sent.len(), 2, "the queue, then the new start: {sent:?}");
    assert_eq!(sent[1].1, 1);
    assert_eq!(w.engine.loads().len(), here);
    // Chosen itself, this device plays again.
    w.source.set_sessions(vec![iphone(Some(("t2", "Audio")))]);
    w.advance(3.0);
    w.send(ConnectIntent::PlayHere);
    w.advance(1.0);
    assert!(w.vm.remote().is_none());
    ask(&w, CollectionKind::Album, 3, 1, false);
    assert_eq!(w.player.now().track_id.as_deref(), Some("s1"));
    assert_eq!(queues_sent(&w, "iphone").len(), 2);
}

#[test]
fn a_shuffled_start_goes_over_and_is_shuffled_there_once_it_runs() {
    let w = world(SourceKind::Jellyfin);
    w.source.set_sessions(vec![web_plays("mac", "t2", 30.0)]);
    w.send(ConnectIntent::Start);
    ask(&w, CollectionKind::Playlist, 500, 0, true);
    let sent = queues_sent(&w, "mac");
    assert_eq!(sent.len(), 1);
    let (ids, at, command) = &sent[0];
    assert_eq!((ids.len(), *at, command.as_str()), (200, 0, "PlayNow"));
    let mut once = ids.clone();
    once.sort();
    once.dedup();
    assert_eq!(once.len(), 200, "no song twice");
    let commands = |w: &World| {
        w.source
            .sent()
            .iter()
            .filter(|r| r.path == "Sessions/mac/Command")
            .count()
    };
    assert_eq!(commands(&w), 0, "it would meet the old queue");
    w.source.set_sessions(vec![web_plays("mac", &ids[0], 1.0)]);
    w.advance(3.0);
    assert_eq!(commands(&w), 1);
    assert!(w.vm.remote().expect("remote").shuffle);
}

#[test]
fn a_chosen_device_that_refuses_is_named_and_the_song_plays_here() {
    let w = world(SourceKind::Jellyfin);
    w.source.set_sessions(vec![web_plays("mac", "t2", 30.0)]);
    w.send(ConnectIntent::Start);
    let name = w.vm.remote().expect("remote").device.clone();
    w.source.set_send_ok(false);
    ask(&w, CollectionKind::Album, 3, 1, false);
    assert!(w.vm.remote().is_none());
    assert_eq!(w.player.now().track_id.as_deref(), Some("s1"));
    assert_eq!(w.vm.notice(), Some(ConnectNotice::PlaysHere(name)));
}

#[test]
fn a_chosen_device_that_never_reports_the_song_is_stopped_and_it_plays_here() {
    let w = world(SourceKind::Jellyfin);
    w.source.set_sessions(vec![web_plays("mac", "t2", 30.0)]);
    w.send(ConnectIntent::Start);
    ask(&w, CollectionKind::Album, 3, 1, false);
    for _ in 0..3 {
        w.advance(2.1);
    }
    assert!(w.engine.loads().is_empty(), "it still has time");
    for _ in 0..3 {
        w.advance(2.1);
    }
    assert_eq!(w.player.now().track_id.as_deref(), Some("s1"));
    assert_eq!(stops(&w, "mac"), 1, "not twice, should it wake up");
    assert!(matches!(w.vm.notice(), Some(ConnectNotice::PlaysHere(_))));
}

#[test]
fn the_lyrics_are_those_of_the_song_over_there_and_a_line_seeks_there() {
    let (rig, source) = rig_with(source(SourceKind::Jellyfin).with_lyrics(
        "t2",
        Lyrics::parse_lrc("[00:01.00]Eins\n[00:40.00]Zwei\n[01:20.00]Drei"),
    ));
    let w = world_of(rig, source);
    w.source.set_sessions(vec![web_plays("web", "t2", 45.0)]);
    w.send(ConnectIntent::Start);
    w.advance(0.5);
    let lyrics = w.player.lyrics();
    assert_eq!(lyrics.track_id.as_deref(), Some("t2"));
    assert_eq!(lyrics.state, LyricsState::Synced);
    assert_eq!(lyrics.current, Some(1));
    w.player.send(PlayerIntent::SeekToLyric(2));
    w.settle();
    let seeks: Vec<String> = w
        .source
        .sent()
        .iter()
        .filter(|r| r.path == "Sessions/web/Playing/Seek")
        .flat_map(|r| r.query.iter().map(|(_, v)| v.clone()))
        .collect();
    assert_eq!(seeks, ["800000000"]);
    assert_eq!(w.player.lyrics().current, Some(2));
    // Let go: the song here has its own again (none runs).
    w.send(ConnectIntent::Release);
    assert_eq!(w.player.lyrics().track_id, None);
}

// ---------------------------------------------------------------- remote control

#[test]
fn buttons_reach_the_other_device() {
    let w = world(SourceKind::Jellyfin);
    w.source.set_sessions(vec![web_plays("web", "t2", 30.0)]);
    w.send(ConnectIntent::Start);
    w.send(ConnectIntent::Remote(RemoteControl::Next));
    w.send(ConnectIntent::Remote(RemoteControl::SetVolume(0.25)));
    w.send(ConnectIntent::Remote(RemoteControl::Seek(60.0)));
    let paths: Vec<String> = w.source.sent().iter().map(|r| r.path.clone()).collect();
    assert!(
        paths.contains(&"Sessions/web/Playing/NextTrack".to_owned()),
        "{paths:?}"
    );
    assert!(paths.contains(&"Sessions/web/Command".to_owned()));
    assert!(paths.contains(&"Sessions/web/Playing/Seek".to_owned()));
    let volume = w
        .source
        .sent()
        .into_iter()
        .find(|r| r.path == "Sessions/web/Command")
        .expect("volume");
    assert_eq!(
        volume.body,
        Some(json!({"Name": "SetVolume", "Arguments": {"Volume": "25"}}))
    );
}

#[test]
fn the_queue_over_there_shows_its_rows_and_a_row_tap_plays_from_there() {
    let w = world(SourceKind::Jellyfin);
    w.source.set_sessions(vec![web_plays("web", "t2", 30.0)]);
    w.send(ConnectIntent::Start);
    let remote = w.vm.remote().expect("remote");
    // Every row carries what a queue row shows here.
    let row = &remote.queue[2];
    assert_eq!(row.track_id, "t3");
    assert_eq!(row.title, "Song t3");
    assert_eq!(row.album.as_deref(), Some("Alpha"));
    assert_eq!(row.duration, Some(200.0));
    assert!(row.cover.is_some());
    assert_eq!(row.place, RowPlace::Upcoming);
    assert_eq!(remote.queue[0].place, RowPlace::Played);

    w.send(ConnectIntent::PlayRemoteRow {
        index: 2,
        track_id: "t3".into(),
    });
    let play = w
        .source
        .sent()
        .into_iter()
        .find(|r| r.path == "Sessions/web/Playing")
        .expect("play sent");
    let query = |k: &str| {
        play.query
            .iter()
            .find(|(key, _)| key == k)
            .map(|(_, v)| v.clone())
    };
    assert_eq!(query("playCommand").as_deref(), Some("PlayNow"));
    assert_eq!(query("itemIds").as_deref(), Some("t1,t2,t3"));
    assert_eq!(query("startIndex").as_deref(), Some("2"));
    // The mirror follows at once, with the loaded song's details.
    let remote = w.vm.remote().expect("remote");
    assert_eq!(remote.current, Some(2));
    assert_eq!(remote.queue[2].place, RowPlace::Current);
    assert_eq!(remote.phase, RemotePhase::Playing);
    let song = remote.song.clone().expect("song");
    assert_eq!(song.track_id, "t3");
    assert_eq!(song.title, "Song t3");
    assert_eq!(song.album.as_deref(), Some("Alpha"));
    assert!(remote.anchor.pos < 1.0, "{}", remote.anchor.pos);
    // A poll that still reports the old song does not take it back.
    w.send(ConnectIntent::SheetOpen(true));
    assert_eq!(w.vm.remote().expect("remote").current, Some(2));
    // A row whose song is gone sends nothing.
    let before = w.source.sent().len();
    w.send(ConnectIntent::PlayRemoteRow {
        index: 0,
        track_id: "gone".into(),
    });
    assert_eq!(w.source.sent().len(), before);
}

#[test]
fn a_row_tap_without_a_mirrored_device_does_nothing() {
    let w = world(SourceKind::Jellyfin);
    w.play_here(3, 0);
    w.send(ConnectIntent::Start);
    w.send(ConnectIntent::PlayRemoteRow {
        index: 1,
        track_id: "t2".into(),
    });
    assert!(
        w.source
            .sent()
            .iter()
            .all(|r| r.path != "Sessions/web/Playing")
    );
    assert!(w.vm.remote().is_none());
}

#[test]
fn a_failed_title_lookup_of_the_mirrored_queue_is_tried_again() {
    let w = world(SourceKind::Jellyfin);
    w.source
        .fail_call("tracks_by_ids", Some(MusicError::Http { status: 503 }));
    w.source.set_sessions(vec![web_plays("web", "t2", 30.0)]);
    w.send(ConnectIntent::Start);
    assert_eq!(w.vm.remote().expect("remote").queue[0].title, "");
    // The server answers again; the next look at the mirror loads the titles.
    w.source.fail_call("tracks_by_ids", None);
    w.send(ConnectIntent::Remote(RemoteControl::Pause));
    assert_eq!(w.vm.remote().expect("remote").queue[0].title, "Song t1");
}

#[test]
fn a_late_instant_mix_does_not_replace_what_started_after_it() {
    let w = world(SourceKind::Jellyfin);
    w.send(ConnectIntent::Start);
    w.vm.socket_message(
        r#"{"MessageType":"Play","Data":{"PlayCommand":"PlayInstantMix","ItemIds":["t1"]}}"#,
    );
    // The seed is loaded; the mix itself is still on its way.
    w.rig.spawner.poll_once();
    // Meanwhile a screen here plays an album.
    w.play_here(3, 0);
    w.settle();
    let ids: Vec<String> = w
        .player
        .queue()
        .rows
        .iter()
        .map(|r| r.track_id.clone())
        .collect();
    assert_eq!(ids, vec!["s0", "s1", "s2"]);
    // Without anything newer the mix plays.
    w.vm.socket_message(
        r#"{"MessageType":"Play","Data":{"PlayCommand":"PlayInstantMix","ItemIds":["t1"]}}"#,
    );
    w.settle();
    assert_eq!(
        w.player.queue().rows.first().map(|r| r.track_id.as_str()),
        Some("t1")
    );
}

#[test]
fn a_poll_does_not_overwrite_an_unconfirmed_command() {
    let w = world(SourceKind::Jellyfin);
    w.source.set_sessions(vec![web_plays("web", "t2", 30.0)]);
    w.send(ConnectIntent::Start);
    assert_eq!(w.vm.remote().expect("remote").phase, RemotePhase::Playing);
    // The command went out, but the server still reports "playing" (it has not caught up); a poll
    // that comes right now must not take the button back.
    w.send(ConnectIntent::Remote(RemoteControl::Pause));
    assert_eq!(w.vm.remote().expect("remote").phase, RemotePhase::Paused);
    w.send(ConnectIntent::SheetOpen(true));
    assert_eq!(
        w.vm.remote().expect("remote").phase,
        RemotePhase::Paused,
        "the old answer of a poll does not take the button back"
    );
    // Long after, the server's word counts again.
    w.advance(20.0);
    assert_eq!(w.vm.remote().expect("remote").phase, RemotePhase::Playing);
}

// ---------------------------------------------------------------- being controlled

#[test]
fn other_devices_play_and_pause_this_one_through_the_socket() {
    let w = world(SourceKind::Jellyfin);
    w.send(ConnectIntent::Start);
    w.vm.socket_message(
        r#"{"MessageType":"Play","Data":{"PlayCommand":"PlayNow","ItemIds":["t1","t2","t3"],"StartIndex":1,"StartPositionTicks":400000000}}"#,
    );
    w.settle();
    let ids: Vec<String> = w
        .player
        .queue()
        .rows
        .iter()
        .map(|r| r.track_id.clone())
        .collect();
    assert_eq!(ids, vec!["t1", "t2", "t3"]);
    assert_eq!(w.engine.loads(), vec![("t2".to_owned(), 40.0)]);
    w.event(AudioEvent::Loaded {
        duration: Some(200.0),
    });
    w.event(AudioEvent::Playing);
    w.vm.socket_message(r#"{"MessageType":"Playstate","Data":{"Command":"Pause"}}"#);
    w.settle();
    assert!(w.engine.log().contains(&"pause".to_owned()));
    w.vm.socket_message(
        r#"{"MessageType":"GeneralCommand","Data":{"Name":"SetRepeatMode","Arguments":{"RepeatMode":"RepeatAll"}}}"#,
    );
    w.settle();
    assert_eq!(w.player.queue().repeat, swiftly_music_vm::Repeat::All);
    for muted in [true, false] {
        w.vm.socket_message(
            r#"{"MessageType":"GeneralCommand","Data":{"Name":"ToggleMute","Arguments":{}}}"#,
        );
        w.settle();
        assert_eq!(
            w.player.volume().muted,
            muted,
            "the second time it is heard"
        );
    }
}

#[test]
fn the_socket_comes_back_with_growing_pauses() {
    let w = world(SourceKind::Jellyfin);
    w.send(ConnectIntent::Start);
    assert_eq!(w.socket.count("open "), 1);
    w.vm.socket_lost();
    w.settle();
    w.advance(1.9);
    assert_eq!(w.socket.count("open "), 1, "2 s after the first break");
    w.advance(0.3);
    assert_eq!(w.socket.count("open "), 2);
    w.vm.socket_lost();
    w.settle();
    w.advance(3.8);
    assert_eq!(w.socket.count("open "), 2, "4 s after the second");
    w.advance(0.4);
    assert_eq!(w.socket.count("open "), 3);
    // A message means the line stands: the count starts again.
    w.vm.socket_message(r#"{"MessageType":"KeepAlive"}"#);
    w.vm.socket_lost();
    w.settle();
    w.advance(2.1);
    assert_eq!(w.socket.count("open "), 4);
    // Stopping closes it and nothing knocks any more.
    w.send(ConnectIntent::Stop);
    assert!(w.socket.count("close") >= 1);
    w.advance(120.0);
    assert_eq!(w.socket.count("open "), 4);
}

#[test]
fn the_socket_keeps_alive_every_thirty_seconds() {
    let w = world(SourceKind::Jellyfin);
    w.send(ConnectIntent::Start);
    w.vm.socket_message(r#"{"MessageType":"KeepAlive"}"#);
    w.advance(31.0);
    assert!(w.socket.count("send ") >= 1);
}

// ---------------------------------------------------------------- Navidrome

#[test]
fn navidrome_has_no_remote_control_only_the_saved_queue() {
    let w = world(SourceKind::Subsonic);
    // Another device saved its queue.
    futures_executor::block_on(async {
        use swiftly_music::MusicSource;
        w.source
            .save_server_queue(
                &["t1".to_owned(), "t2".to_owned(), "t3".to_owned()],
                Some("t2"),
                61_000,
            )
            .await
            .expect("saved");
    });
    w.send(ConnectIntent::Start);
    let devices = w.vm.devices();
    assert_eq!(devices.control, ControlKind::SharedQueue);
    assert_eq!(devices.devices.len(), 1, "only this device");
    assert_eq!(w.socket.count("open "), 0);
    assert_eq!(w.source.capabilities_reported(), 0);
    let offer = devices.saved_queue.clone().expect("offer");
    assert_eq!(offer.song, "Song t2");
    assert_eq!(offer.count, 3);
    w.send(ConnectIntent::TakeOverSavedQueue);
    let queue = w.player.queue();
    assert_eq!(queue.rows.len(), 3);
    assert_eq!(queue.current, Some(1));
    assert_eq!(w.engine.loads(), vec![("t2".to_owned(), 61.0)]);
    assert!(w.vm.devices().saved_queue.is_none());
}

#[test]
fn navidrome_saves_the_queue_for_the_next_device() {
    let w = world(SourceKind::Subsonic);
    w.play_here(3, 1);
    w.send(ConnectIntent::SaveQueue);
    assert!(w.source.calls().iter().any(|c| c == "save_server_queue"));
    // Its own backup is not offered back to this device.
    w.send(ConnectIntent::Start);
    w.send(ConnectIntent::RefreshSavedQueue);
    assert!(w.vm.devices().saved_queue.is_none());
}

#[test]
fn the_player_intent_still_pauses_locally() {
    let w = world(SourceKind::Jellyfin);
    w.play_here(2, 0);
    w.player.send(PlayerIntent::Pause);
    assert!(w.engine.log().contains(&"pause".to_owned()));
}

// ---------------------------------------------------------------- server unreachable

#[test]
fn jellyfin_says_unreachable_after_three_failed_polls_and_retry_clears_it() {
    let w = world(SourceKind::Jellyfin);
    w.source.set_sessions(vec![]);
    w.send(ConnectIntent::Start);
    assert!(!w.vm.devices().unreachable);
    w.source
        .fail_call("connect_sessions", Some(MusicError::Http { status: 503 }));
    w.send(ConnectIntent::SheetOpen(true));
    w.advance(3.1);
    assert!(!w.vm.devices().unreachable, "two failures are not enough");
    w.advance(3.1);
    w.advance(3.1);
    assert!(w.vm.devices().unreachable);
    // The server is back; "try again" looks once more and the flag goes.
    w.source.fail_call("connect_sessions", None);
    w.source.set_sessions(vec![web_plays("web", "t2", 5.0)]);
    w.send(ConnectIntent::RetryDevices);
    let devices = w.vm.devices();
    assert!(!devices.unreachable);
    assert_eq!(devices.devices.len(), 2);
}

#[test]
fn navidrome_says_unreachable_when_the_queue_cannot_be_read() {
    let w = world(SourceKind::Subsonic);
    w.source
        .fail_call("server_queue", Some(MusicError::Http { status: 500 }));
    w.send(ConnectIntent::Start);
    assert!(w.vm.devices().unreachable);
    w.source.fail_call("server_queue", None);
    w.send(ConnectIntent::RefreshSavedQueue);
    assert!(!w.vm.devices().unreachable);
}

// ---------------------------------------------------------------- Navidrome: who plays elsewhere

fn now_playing(user: &str, client: &str, song_id: &str, minutes_ago: u32) -> NowPlaying {
    NowPlaying {
        track: song(song_id),
        user: Some(user.to_owned()),
        client: Some(client.to_owned()),
        client_id: None,
        minutes_ago,
    }
}

#[test]
fn navidrome_lists_the_other_clients_of_the_account_that_play() {
    let w = world(SourceKind::Subsonic);
    w.source.set_now_playing(vec![
        now_playing("anna", "Feishin", "t2", 1),
        now_playing("bob", "Symfonium", "t3", 0),
    ]);
    w.send(ConnectIntent::Start);
    let elsewhere = w.vm.devices().playing_elsewhere.clone();
    assert_eq!(elsewhere.len(), 1, "another user's playback is not ours");
    assert_eq!(
        (elsewhere[0].client.as_str(), elsewhere[0].song.as_str()),
        ("Feishin", "Song t2")
    );
    assert_eq!(elsewhere[0].minutes_ago, 1);
    // Nobody plays any more: the sheet poll notices.
    w.send(ConnectIntent::SheetOpen(true));
    w.source.set_now_playing(vec![]);
    w.advance(5.1);
    assert!(w.vm.devices().playing_elsewhere.is_empty());
    // Closing the sheet ends the poll: no more reads.
    w.send(ConnectIntent::SheetOpen(false));
    let reads = w
        .source
        .calls()
        .iter()
        .filter(|c| *c == "now_playing")
        .count();
    w.advance(20.0);
    let after = w
        .source
        .calls()
        .iter()
        .filter(|c| *c == "now_playing")
        .count();
    assert_eq!(reads, after);
}

// ---------------------------------------------------------------- Navidrome: saving by itself

fn saves(w: &World) -> usize {
    w.source
        .calls()
        .iter()
        .filter(|c| *c == "save_server_queue")
        .count()
}

#[test]
fn the_queue_is_saved_on_pause_on_a_new_song_and_every_thirty_seconds_while_playing() {
    let w = world(SourceKind::Subsonic);
    w.play_here(3, 0);
    w.send(ConnectIntent::Start);
    assert_eq!(saves(&w), 0, "starting saves nothing");
    w.advance(29.0);
    assert_eq!(saves(&w), 0);
    w.advance(2.0);
    assert_eq!(saves(&w), 1, "after 30 s of playing");
    w.advance(31.0);
    assert_eq!(saves(&w), 2);
    // Another song while playing.
    w.player.send(PlayerIntent::Next);
    w.settle();
    w.event(AudioEvent::Loaded {
        duration: Some(200.0),
    });
    w.event(AudioEvent::Playing);
    assert_eq!(saves(&w), 3);
    // Pause saves once; time standing still saves nothing.
    w.player.send(PlayerIntent::Pause);
    w.settle();
    assert_eq!(saves(&w), 4);
    w.advance(120.0);
    assert_eq!(saves(&w), 4);
    // Stop ends the watcher.
    w.send(ConnectIntent::Stop);
    w.player.send(PlayerIntent::Play);
    w.settle();
    w.advance(120.0);
    assert_eq!(saves(&w), 4);
}

#[test]
fn a_queue_that_only_stands_here_does_not_replace_the_one_of_another_device() {
    let w = world(SourceKind::Subsonic);
    futures_executor::block_on(async {
        use swiftly_music::MusicSource;
        w.source
            .save_server_queue(&["t1".to_owned(), "t2".to_owned()], Some("t2"), 9_000)
            .await
            .expect("saved");
    });
    let before = saves(&w);
    w.send(ConnectIntent::Start);
    w.send(ConnectIntent::TakeOverSavedQueue);
    w.advance(120.0);
    assert_eq!(
        saves(&w),
        before,
        "taken over, paused: nothing written back"
    );
}

// ---------------------------------------------------------------- the heart of the mirrored song

fn mirror_heart(w: &World) -> bool {
    let remote = w.vm.remote().expect("remote");
    remote.song.as_ref().expect("song").favourite
}

#[test]
fn the_heart_of_the_mirrored_song_goes_to_the_server_and_back_on_a_refusal() {
    let w = world(SourceKind::Jellyfin);
    w.source.set_sessions(vec![web_plays("web", "t2", 30.0)]);
    w.send(ConnectIntent::Start);
    assert!(!mirror_heart(&w));
    let song = w.vm.remote().and_then(|r| r.song.clone()).expect("song");
    assert_eq!(song.album_id.as_deref(), Some("a1"), "\"Zum Album\"");
    w.send(ConnectIntent::ToggleRemoteFavourite);
    assert!(
        w.source
            .calls()
            .iter()
            .any(|c| c == "set_favourite track:t2 true"),
        "{:?}",
        w.source.calls()
    );
    assert!(mirror_heart(&w));
    w.send(ConnectIntent::ToggleRemoteFavourite);
    assert!(!mirror_heart(&w));
    // A refusal puts the old value back.
    w.source
        .fail_call("set_favourite", Some(MusicError::Http { status: 500 }));
    w.send(ConnectIntent::ToggleRemoteFavourite);
    assert!(!mirror_heart(&w));
}

// ---------------------------------------------------------------- the last tap wins

fn stops(w: &World, id: &str) -> usize {
    let path = format!("Sessions/{id}/Playing/Stop");
    w.source.sent().iter().filter(|r| r.path == path).count()
}

#[test]
fn a_song_started_while_the_other_queue_is_fetched_is_the_one_that_plays() {
    let w = world(SourceKind::Jellyfin);
    w.source.set_sessions(vec![web_plays("web", "t2", 30.0)]);
    w.send(ConnectIntent::Start);
    // Unanswered yet when the next tap comes.
    w.vm.send(ConnectIntent::PlayHere);
    w.play_here(2, 0);
    w.advance(1.0);
    assert_eq!(w.player.now().track_id.as_deref(), Some("s0"));
    assert!(w.vm.remote().is_none());
    assert_eq!(stops(&w, "web"), 1, "one device plays at a time");
}

#[test]
fn a_song_started_during_a_handover_follows_the_queue_to_that_device() {
    let w = world(SourceKind::Jellyfin);
    let ipad = || session("ipad", "Swiftly Music", "iPad", None, false, 0.0);
    w.source.set_sessions(vec![ipad()]);
    w.send(ConnectIntent::Start);
    w.play_here(3, 0);
    w.send(ConnectIntent::SheetOpen(true));
    w.vm.send(ConnectIntent::PlayOn {
        session: "ipad".into(),
    });
    let here = w.engine.loads().len();
    ask(&w, CollectionKind::Album, 3, 1, false);
    w.advance(1.0);
    assert_eq!(w.engine.loads().len(), here, "nothing new plays here");
    let sent = queues_sent(&w, "ipad");
    assert_eq!(sent.last().map(|q| q.1), Some(1), "{sent:?}");
    assert_eq!(
        w.vm.remote()
            .and_then(|r| r.song.clone())
            .map(|s| s.track_id),
        Some("s1".into())
    );
    assert_eq!(stops(&w, "ipad"), 0);
}

#[test]
fn a_song_added_while_another_device_plays_goes_to_its_queue() {
    let w = world(SourceKind::Jellyfin);
    w.source.set_sessions(vec![web_plays("web", "t2", 30.0)]);
    w.send(ConnectIntent::Start);
    w.player.enqueue(vec![song("t9")], true);
    w.settle();
    w.player.enqueue(vec![song("t8")], false);
    w.settle();
    assert!(w.engine.loads().is_empty(), "nothing starts here");
    assert!(w.player.queue().rows.is_empty());
    let orders: Vec<_> = w
        .source
        .sent()
        .into_iter()
        .filter(|r| r.path == "Sessions/web/Playing")
        .map(|r| r.query)
        .collect();
    let has = |i: usize, value: &str| {
        orders
            .get(i)
            .is_some_and(|q| q.iter().any(|(_, v)| v == value))
    };
    assert_eq!(orders.len(), 2, "{orders:?}");
    assert!(has(0, "PlayNext") && has(0, "t9"), "{orders:?}");
    assert!(has(1, "PlayLast") && has(1, "t8"), "{orders:?}");
}

// ---------------------------------------------------------------- one player per account

fn play_t1(player: &PlayerVm<MockTransport>, rig: &Rig) {
    player.play(PlayRequest {
        collection: CollectionRef::new(CollectionKind::Album, "a1", "Alpha"),
        tracks: vec![song("t1"), song("t2")],
        start: 0,
        shuffle: false,
    });
    rig.spawner.poll_all();
    player.engine_event(AudioEvent::Loaded {
        duration: Some(200.0),
    });
    player.engine_event(AudioEvent::Playing);
    rig.spawner.poll_all();
}

/// Another account takes over; its server has the same songs.
fn next_account(rig: &Rig) {
    let ben = MockSource::new(
        SourceKind::Subsonic,
        AccountKey::new("https://music.example.org", "ben"),
        "ben",
    )
    .with_tracks(vec![song("t1"), song("t2"), song("t3")]);
    rig.core.adopt(
        MusicAccount::Subsonic {
            server: "https://music.example.org".into(),
            user: "ben".into(),
            password: "pw".into(),
            api_key: None,
            mode: StoredMode::Token,
            server_name: "Navidrome".into(),
            server_description: "Navidrome".into(),
        },
        Arc::new(ben),
    );
}

#[test]
fn the_player_of_the_account_that_went_stops_and_nothing_holds_it() {
    for kind in [SourceKind::Subsonic, SourceKind::Jellyfin] {
        for paused in [false, true] {
            let w = world(kind);
            w.send(ConnectIntent::Start);
            play_t1(&w.player, &w.rig);
            if paused {
                w.player.send(PlayerIntent::Pause);
                w.settle();
            }
            next_account(&w.rig);
            w.send(ConnectIntent::Stop);
            w.player.retire();
            w.settle();
            assert_eq!(w.engine.log().last().map(String::as_str), Some("stop"));
            let World {
                rig,
                engine,
                clock,
                player,
                vm,
                ..
            } = w;
            drop((player, vm));
            clock.advance(Duration::from_secs(600));
            rig.spawner.poll_all();
            assert_eq!(Arc::strong_count(&engine), 1, "{kind:?} paused {paused}");
        }
    }
}

#[test]
fn a_player_stays_as_it_is_while_its_account_does() {
    let w = world(SourceKind::Jellyfin);
    play_t1(&w.player, &w.rig);
    w.player.retire();
    w.settle();
    assert!(w.player.now().playing);
}

#[test]
fn a_player_that_ends_late_does_not_take_the_mark_from_the_new_one() {
    let w = world(SourceKind::Subsonic);
    play_t1(&w.player, &w.rig);
    next_account(&w.rig);
    let clock = w.clock.clone();
    let new = PlayerVm::with_seed(
        w.rig.core.clone(),
        Arc::new(FakeEngine::default()),
        Arc::new(FakeSleeper(clock.clone())),
        Arc::new(clock.clone()),
        unix_now(&clock),
        7,
    );
    let songs = LibraryVm::new(
        w.rig.core.clone(),
        Locale::parse("de"),
        Arc::new(RecordingSink::default()),
    );
    songs.send(LibraryIntent::ToggleCapsule {
        capsule: LibraryCapsule::Songs,
    });
    songs.send(LibraryIntent::Load);
    w.settle();
    let marked = || match &songs.view().screen {
        LibraryScreen::Loaded { rows, .. } => rows
            .iter()
            .filter(|r| r.playing)
            .map(|r| r.id.clone())
            .collect::<Vec<_>>(),
        other => panic!("{other:?}"),
    };
    play_t1(&new, &w.rig);
    assert_eq!(marked(), ["t1"]);
    w.player.retire();
    w.settle();
    assert_eq!(
        marked(),
        ["t1"],
        "the old player's end says nothing about the new one"
    );
}

// ---------------------------------------------------------------- one device per profile

fn music_plays(id: &str, item: &str, seconds: f64) -> MusicSession {
    session(
        id,
        "Swiftly Music",
        "Mac",
        Some((item, "Audio")),
        false,
        seconds,
    )
}

fn sent_to(w: &World, path: &str) -> usize {
    w.source.sent().iter().filter(|r| r.path == path).count()
}

#[test]
fn a_song_started_here_pauses_the_other_swiftly_music_and_no_other_app() {
    let w = world(SourceKind::Jellyfin);
    w.send(ConnectIntent::Start);
    w.source.set_sessions(vec![
        music_plays("mac", "t2", 30.0),
        web_plays("web", "t1", 3.0),
    ]);
    w.play_here(3, 0);
    assert_eq!(sent_to(&w, "Sessions/mac/Playing/Pause"), 1);
    assert_eq!(w.source.sent().len(), 1, "{:?}", w.source.sent());
    // The next song is not a new start.
    w.player.send(PlayerIntent::Next);
    w.settle();
    assert_eq!(w.source.sent().len(), 1);
    // Paused and continued here: it wins again.
    w.player.send(PlayerIntent::Pause);
    w.settle();
    w.player.send(PlayerIntent::Play);
    w.settle();
    assert_eq!(sent_to(&w, "Sessions/mac/Playing/Pause"), 2);
}

#[test]
fn paused_from_the_other_device_this_one_shows_what_plays_there() {
    let w = world(SourceKind::Jellyfin);
    w.send(ConnectIntent::Start);
    w.play_here(3, 0);
    w.source.set_sessions(vec![music_plays("mac", "t2", 30.0)]);
    w.vm.socket_message(r#"{"MessageType":"Playstate","Data":{"Command":"Pause"}}"#);
    w.settle();
    assert!(w.vm.remote().is_none());
    w.advance(1.6);
    let remote = w.vm.remote().expect("the other device is shown");
    assert_eq!(remote.session, "mac");
    assert_eq!(w.player.queue().rows.len(), 3, "the queue here rests");
    assert!(
        !w.source
            .sent()
            .iter()
            .any(|r| r.path == "Sessions/mac/Playing"),
        "nothing was sent there"
    );
}

#[test]
fn swiftly_connect_switched_off_plays_for_itself() {
    let w = world(SourceKind::Jellyfin);
    w.source.set_sessions(vec![music_plays("mac", "t2", 30.0)]);
    w.send(ConnectIntent::Start);
    assert!(w.source.connected() && w.vm.remote().is_some());
    let settings = w.rig.core.settings();
    settings.send(MusicSettingsIntent::SetSwiftlyConnect(false));
    w.settle();
    assert!(!w.source.connected(), "nobody may control it");
    assert_eq!(w.socket.count("close"), 1);
    assert!(w.vm.remote().is_none());
    assert_eq!(w.vm.devices().devices.len(), 1, "only this device");
    assert_eq!(w.vm.devices().control, ControlKind::None);
    let asked = w.source.sent().len();
    w.play_here(3, 0);
    w.send(ConnectIntent::SheetOpen(true));
    w.advance(30.0);
    assert_eq!(w.source.sent().len(), asked, "the other device plays on");
    assert_eq!(w.vm.devices().devices.len(), 1);
    // Switched on again while music plays: it plays on, and the profile has one device again.
    settings.send(MusicSettingsIntent::SetSwiftlyConnect(true));
    w.settle();
    assert!(w.source.connected() && w.player.now().playing);
    assert_eq!(sent_to(&w, "Sessions/mac/Playing/Pause"), 1);
}

#[test]
fn a_start_with_swiftly_connect_off_tells_the_server_so() {
    let w = world(SourceKind::Jellyfin);
    w.rig
        .core
        .settings()
        .send(MusicSettingsIntent::SetSwiftlyConnect(false));
    w.source.set_sessions(vec![music_plays("mac", "t2", 30.0)]);
    w.send(ConnectIntent::Start);
    assert_eq!(w.source.capabilities_reported(), 1);
    assert!(!w.source.connected());
    assert_eq!(w.socket.count("open"), 0);
    assert!(w.vm.remote().is_none());
}
