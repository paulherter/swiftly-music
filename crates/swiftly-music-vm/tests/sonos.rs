#![allow(clippy::expect_used, clippy::clone_on_ref_ptr, dead_code)]

//! Sonos in Connect over the fake household of the Sonos module: groups in the device list, taking
//! the queue over, the player's buttons on the speaker, the volume, going back, and somebody else
//! taking the speaker.

mod common;

use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::task::Poll;
use std::time::Duration;

use common::*;
use swiftly_music::model::{CollectionKind, CollectionRef, ImageRef, SourceKind, Track};
use swiftly_music::sonos::fake::Fake;
use swiftly_music::{AccountKey, MockSource};
use swiftly_music_vm::{
    AudioEngine, AudioEvent, ConnectIntent, ConnectNotice, ConnectSocket, ConnectVm, DeviceRole,
    OutputState, OutputTarget, PlayRequest, PlaySink, PlayerIntent, PlayerVm, Sleeper,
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

const KITCHEN: &str = "sonos:RINCON_KITCHEN";

fn household(w: &World) -> Arc<Fake> {
    let fake = Arc::new(Fake::new(&["Kitchen", "Office"]));
    w.vm.use_sonos_line(fake.clone());
    w.vm.send(ConnectIntent::Start);
    w.vm.sonos_found("127.0.0.1", fake.state("Kitchen").port, "Kitchen");
    w.settle();
    fake
}

fn on_kitchen() -> (World, Arc<Fake>) {
    let w = world(SourceKind::Jellyfin);
    let fake = household(&w);
    w.play_here(3, 0);
    w.send(ConnectIntent::PlayOn {
        session: KITCHEN.into(),
    });
    w.settle();
    (w, fake)
}

#[test]
fn every_group_is_one_device_of_the_role_sonos() {
    let w = world(SourceKind::Jellyfin);
    let _fake = household(&w);
    let rows: Vec<(String, String, bool)> =
        w.vm.devices()
            .devices
            .iter()
            .filter(|d| d.role == DeviceRole::Sonos)
            .map(|d| (d.session.clone(), d.label.clone(), d.active))
            .collect();
    assert_eq!(
        rows,
        vec![
            (KITCHEN.to_owned(), "Kitchen".to_owned(), false),
            ("sonos:RINCON_OFFICE".to_owned(), "Office".to_owned(), false),
        ]
    );
}

#[test]
fn losing_every_speaker_empties_the_list_while_nothing_plays_there() {
    let w = world(SourceKind::Jellyfin);
    let fake = household(&w);
    w.vm.sonos_lost("127.0.0.1", fake.state("Kitchen").port);
    // The other speaker was learned from the household: it goes too.
    w.vm.sonos_lost("127.0.0.1", fake.state("Office").port);
    assert!(
        w.vm.devices()
            .devices
            .iter()
            .all(|d| d.role != DeviceRole::Sonos)
    );
}

#[test]
fn selecting_a_group_puts_the_queue_on_it_and_silences_this_device() {
    let (w, fake) = on_kitchen();
    let spk = fake.state("Kitchen");
    assert_eq!(spk.queue.len(), 3);
    assert_eq!(spk.state, "PLAYING");
    assert!(matches!(w.vm.output().state, OutputState::Sonos { .. }));
    assert!(matches!(w.player.output(), OutputTarget::Remote { .. }));
    assert!(w.engine.log().iter().any(|l| l.starts_with("stop")));
    let row =
        w.vm.devices()
            .devices
            .iter()
            .find(|d| d.session == KITCHEN)
            .cloned()
            .expect("row");
    assert!(row.active);
}

#[test]
fn the_buttons_of_the_player_go_to_the_speaker() {
    let (w, fake) = on_kitchen();
    w.player.send(PlayerIntent::Pause);
    w.settle();
    assert_eq!(fake.state("Kitchen").state, "PAUSED_PLAYBACK");
    w.player.send(PlayerIntent::Play);
    w.settle();
    assert_eq!(fake.state("Kitchen").state, "PLAYING");
    w.player.send(PlayerIntent::Seek(30.0));
    w.settle();
    assert!((fake.state("Kitchen").pos - 30.0).abs() < 1.0);
    w.player.send(PlayerIntent::Next);
    w.settle();
    assert_eq!(fake.state("Kitchen").number, 2);
}

#[test]
fn the_speaker_going_on_by_itself_moves_the_queue_here() {
    let (w, fake) = on_kitchen();
    fake.song_ends("Kitchen");
    w.advance(1.0);
    w.advance(1.0);
    assert_eq!(w.player.now().track_id.as_deref(), Some("s1"));
}

#[test]
fn volume_keys_step_by_four_and_the_slider_sets_a_value() {
    let (w, fake) = on_kitchen();
    w.send(ConnectIntent::SheetOpen(true));
    assert_eq!(w.vm.output().volume, Some(20));
    w.send(ConnectIntent::SonosVolumeStep(1));
    assert_eq!(fake.state("Kitchen").volume, 24);
    w.send(ConnectIntent::SonosVolume(55));
    assert_eq!(fake.state("Kitchen").volume, 55);
    assert_eq!(w.vm.output().volume, Some(55));
}

#[test]
fn this_iphone_takes_queue_and_position_back_and_the_speaker_pauses() {
    let (w, fake) = on_kitchen();
    fake.run_on("Kitchen", 42.0);
    w.send(ConnectIntent::PlayHere);
    w.settle();
    assert_eq!(fake.state("Kitchen").state, "PAUSED_PLAYBACK");
    assert_eq!(w.vm.output().state, OutputState::ThisDevice);
    assert_eq!(w.player.output(), OutputTarget::ThisDevice);
    assert!(w.engine.log().iter().any(|l| l.starts_with("load")));
}

#[test]
fn somebody_else_taking_the_speaker_ends_the_session_cleanly() {
    let (w, fake) = on_kitchen();
    fake.foreign_play("Kitchen");
    for _ in 0..4 {
        w.advance(1.0);
    }
    assert_eq!(w.vm.output().state, OutputState::ThisDevice);
    assert_eq!(w.player.output(), OutputTarget::ThisDevice);
    assert_eq!(
        w.vm.notice(),
        Some(ConnectNotice::TakenOver("Kitchen".into()))
    );
    // The foreign music goes on: nothing paused it.
    assert_eq!(fake.state("Kitchen").state, "PLAYING");
}

#[test]
fn without_a_queue_there_is_nothing_to_send() {
    let w = world(SourceKind::Jellyfin);
    let fake = household(&w);
    w.send(ConnectIntent::PlayOn {
        session: KITCHEN.into(),
    });
    assert_eq!(
        w.vm.notice(),
        Some(ConnectNotice::NothingToPlay("Kitchen".into()))
    );
    assert_eq!(fake.state("Kitchen").queue.len(), 0);
}

#[test]
fn coming_back_from_the_speaker_keeps_the_shuffle_and_the_order_behind_it() {
    let w = world(SourceKind::Jellyfin);
    let fake = household(&w);
    w.play_here(6, 0);
    w.player.send(PlayerIntent::SetShuffle(true));
    w.settle();
    let ids = || -> Vec<String> {
        w.player
            .queue()
            .rows
            .iter()
            .map(|r| r.track_id.clone())
            .collect()
    };
    let shuffled = ids();
    w.send(ConnectIntent::PlayOn {
        session: KITCHEN.into(),
    });
    w.settle();
    fake.run_on("Kitchen", 42.0);
    w.advance(1.0);
    w.send(ConnectIntent::PlayHere);
    w.settle();
    assert_eq!(w.player.output(), OutputTarget::ThisDevice);
    let loads = w.engine.loads();
    let back = loads.last().expect("loaded here again");
    assert_eq!(back.0, "s0");
    assert!((back.1 - 42.0).abs() < 3.0, "position: {}", back.1);
    assert_eq!(ids(), shuffled);
    assert!(w.player.queue().shuffle);
    w.player.send(PlayerIntent::SetShuffle(false));
    w.settle();
    assert_eq!(ids(), ["s0", "s1", "s2", "s3", "s4", "s5"]);
}

#[test]
fn coming_back_from_a_paused_speaker_stays_paused() {
    let (w, _fake) = on_kitchen();
    w.player.send(PlayerIntent::Pause);
    w.settle();
    w.advance(1.0);
    let plays = |w: &World| w.engine.log().iter().filter(|l| *l == "play").count();
    let before = plays(&w);
    w.send(ConnectIntent::PlayHere);
    w.settle();
    w.event(AudioEvent::Loaded {
        duration: Some(200.0),
    });
    assert_eq!(plays(&w), before);
    w.player.send(PlayerIntent::Play);
    w.settle();
    assert_eq!(plays(&w), before + 1);
}
