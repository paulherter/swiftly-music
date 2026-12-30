#![allow(clippy::expect_used, clippy::clone_on_ref_ptr)]

//! The sleep timer in the player view model, over a fake engine and a fake clock: the fade is
//! read off the volumes the engine was told, nothing sleeps for real.

mod common;

use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::task::Poll;
use std::time::Duration;

use common::*;
use swiftly_music::model::{CollectionKind, CollectionRef, ImageRef, Track};
use swiftly_music_vm::{
    AudioEngine, AudioEvent, PlayRequest, PlaySink, PlayerIntent, PlayerVm, SleepChoice, Sleeper,
    player_part,
};
use swiftly_net::MockTransport;
use swiftly_runtime::{Clock, FakeClock};

#[derive(Default)]
struct FakeEngine {
    log: Mutex<Vec<String>>,
}

impl FakeEngine {
    fn push(&self, line: String) {
        self.log.lock().expect("lock").push(line);
    }
    fn count(&self, line: &str) -> usize {
        self.log
            .lock()
            .expect("lock")
            .iter()
            .filter(|l| *l == line)
            .count()
    }
    /// The volume of the last `set_gain` or `load` call.
    fn last_gain(&self) -> f32 {
        self.log
            .lock()
            .expect("lock")
            .iter()
            .rev()
            .find_map(|l| l.strip_prefix("gain "))
            .map(|g| g.parse().expect("number"))
            .expect("a volume was set")
    }
}

impl AudioEngine for FakeEngine {
    fn load(&self, url: &str, start_s: f64, gain: f32) {
        self.push(format!("load {url} {start_s}"));
        self.push(format!("gain {gain}"));
    }
    fn preload_next(&self, url: &str, _gain: f32) {
        self.push(format!("preload {url}"));
    }
    fn clear_preload(&self) {}
    fn set_crossfade(&self, seconds: f32) {
        self.push(format!("fade {seconds}"));
    }
    fn play(&self) {
        self.push("play".into());
    }
    fn pause(&self) {
        self.push("pause".into());
    }
    fn seek(&self, seconds: f64) {
        self.push(format!("seek {seconds}"));
    }
    fn set_gain(&self, gain: f32) {
        self.push(format!("gain {gain}"));
    }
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

struct World {
    rig: Rig,
    engine: Arc<FakeEngine>,
    clock: FakeClock,
    vm: PlayerVm<MockTransport>,
}

fn world() -> World {
    let (rig, _source) = rig_with(music());
    let engine = Arc::new(FakeEngine::default());
    let clock = FakeClock::new();
    let now_clock = clock.clone();
    let vm = PlayerVm::with_seed(
        rig.core.clone(),
        engine.clone(),
        Arc::new(FakeSleeper(clock.clone())),
        Arc::new(clock.clone()),
        Arc::new(move || NOW + i64::try_from(now_clock.now().as_millis()).expect("millis")),
        7,
    );
    World {
        rig,
        engine,
        clock,
        vm,
    }
}

impl World {
    fn settle(&self) {
        self.rig.spawner.poll_all();
    }

    /// Time passes in steps of a quarter second, the way a running timer looks.
    fn pass(&self, seconds: f64) {
        let steps = (seconds / 0.25).round() as u32;
        for _ in 0..steps {
            self.clock.advance(Duration::from_millis(250));
            self.settle();
        }
    }

    fn event(&self, event: AudioEvent) {
        self.vm.engine_event(event);
        self.settle();
    }

    fn send(&self, intent: PlayerIntent) {
        self.vm.send(intent);
        self.settle();
    }

    /// Plays `n` songs of 200 s and brings the first one to sound.
    fn playing(&self, n: usize) {
        self.vm.play(PlayRequest {
            collection: CollectionRef::new(CollectionKind::Album, "a1", "Alpha"),
            tracks: (0..n)
                .map(|i| Track {
                    album_id: Some("a1".into()),
                    duration_secs: Some(200.0),
                    image: Some(ImageRef::new("a1")),
                    ..Track::new(format!("s{i}"), format!("Song s{i}"))
                })
                .collect(),
            start: 0,
            shuffle: false,
        });
        self.settle();
        self.event(AudioEvent::Loaded {
            duration: Some(200.0),
        });
        self.event(AudioEvent::Playing);
    }
}

#[test]
fn nothing_sleeps_while_no_timer_is_set() {
    let w = world();
    w.playing(2);
    w.pass(5.0);
    assert_eq!(w.engine.last_gain(), 1.0);
    assert_eq!(w.vm.sleep().choice, SleepChoice::Off);
    assert!(!w.vm.sleep().fading);
}

#[test]
fn a_five_minute_timer_fades_the_last_ten_seconds_then_pauses() {
    let w = world();
    w.playing(3);
    w.send(PlayerIntent::SetSleepTimer(SleepChoice::Minutes {
        minutes: 5,
    }));
    let part = w.vm.sleep();
    assert_eq!(part.choice, SleepChoice::Minutes { minutes: 5 });
    let ends = part.ends_at.expect("the end moment");
    assert!((ends - w.vm.mono_now() - 300.0).abs() < 0.01);
    assert!(!part.fading);

    // Far from the end the sound is left alone.
    w.pass(280.0);
    assert_eq!(w.engine.last_gain(), 1.0);
    assert!(!w.vm.sleep().fading);

    // Five seconds before the end: half the volume.
    w.pass(15.0);
    assert!(
        (w.engine.last_gain() - 0.5).abs() < 0.03,
        "{}",
        w.engine.last_gain()
    );
    assert!(w.vm.sleep().fading);
    assert_eq!(w.engine.count("pause"), 0);

    // The volume only goes down.
    let mut last = w.engine.last_gain();
    for _ in 0..16 {
        w.pass(0.25);
        let now = w.engine.last_gain();
        assert!(now <= last + 1e-6, "{now} after {last}");
        last = now;
    }
    // At the end: paused, timer over, the fade is no longer reported.
    w.pass(1.0);
    assert_eq!(w.engine.count("pause"), 1);
    assert_eq!(w.vm.sleep().choice, SleepChoice::Off);
    assert!(!w.vm.now().playing);
}

#[test]
fn playing_again_after_the_timer_brings_the_volume_back() {
    let w = world();
    w.playing(3);
    w.send(PlayerIntent::SetSleepTimer(SleepChoice::Minutes {
        minutes: 5,
    }));
    w.pass(301.0);
    assert_eq!(w.engine.count("pause"), 1);
    assert!(w.engine.last_gain() < 0.1, "silent when it paused");

    w.send(PlayerIntent::Toggle);
    assert_eq!(w.engine.last_gain(), 1.0);
    assert!(w.vm.now().playing);
    assert_eq!(w.engine.count("play"), 2);
}

#[test]
fn choosing_off_during_the_fade_restores_the_volume_and_stops_the_timer() {
    let w = world();
    w.playing(3);
    w.send(PlayerIntent::SetSleepTimer(SleepChoice::Minutes {
        minutes: 5,
    }));
    w.pass(297.0);
    assert!(w.engine.last_gain() < 0.4);
    w.send(PlayerIntent::SetSleepTimer(SleepChoice::Off));
    assert_eq!(w.engine.last_gain(), 1.0);
    assert!(!w.vm.sleep().fading);
    w.pass(10.0);
    assert_eq!(w.engine.count("pause"), 0, "cancelled");
}

#[test]
fn a_song_that_changes_in_the_fade_keeps_the_fade_on_the_new_volume() {
    let w = world();
    w.playing(3);
    w.send(PlayerIntent::SetSleepTimer(SleepChoice::Minutes {
        minutes: 5,
    }));
    w.pass(295.0);
    let before = w.engine.last_gain();
    assert!((before - 0.5).abs() < 0.03);
    // The engine moves on to the prepared song; the machine sets the song's own volume (1.0),
    // the fade still scales it.
    w.event(AudioEvent::AdvancedToPreloaded);
    assert!(
        w.engine.last_gain() <= before + 0.02,
        "{}",
        w.engine.last_gain()
    );
    assert!(w.engine.last_gain() > 0.3);
}

#[test]
fn end_of_song_fades_the_last_ten_seconds_and_pauses_before_the_next_song() {
    let w = world();
    w.playing(3);
    w.pass(100.0);
    w.send(PlayerIntent::SetSleepTimer(SleepChoice::EndOfSong));
    assert_eq!(w.vm.sleep().choice, SleepChoice::EndOfSong);
    let ends = w.vm.sleep().ends_at.expect("the song's end");
    assert!((ends - w.vm.mono_now() - 100.0).abs() < 0.5, "{ends}");

    w.pass(85.0);
    assert_eq!(w.engine.last_gain(), 1.0, "15 s before the end: untouched");
    w.pass(10.0);
    // 5 s left: about half.
    assert!(
        (w.engine.last_gain() - 0.5).abs() < 0.06,
        "{}",
        w.engine.last_gain()
    );
    assert_eq!(w.engine.count("pause"), 0);

    w.pass(5.0);
    assert_eq!(w.engine.count("pause"), 1);
    assert_eq!(w.vm.sleep().choice, SleepChoice::Off);
    // The next song never started: still the first one, paused just before its end.
    assert_eq!(w.vm.now().track_id.as_deref(), Some("s0"));
    assert!(!w.vm.now().playing);
}

#[test]
fn end_of_song_follows_a_seek_and_waits_in_a_pause() {
    let w = world();
    w.playing(3);
    w.send(PlayerIntent::SetSleepTimer(SleepChoice::EndOfSong));
    // A seek to 20 s before the end: no fade yet, the timer looks again at the right moment.
    w.send(PlayerIntent::Seek(180.0));
    w.event(AudioEvent::Position(180.0));
    assert_eq!(w.engine.last_gain(), 1.0);
    w.pass(15.0);
    assert!(
        w.engine.last_gain() < 1.0,
        "the fade started 10 s before the end"
    );

    // Pausing holds the end moment: it is unknown while the sound stands still.
    w.send(PlayerIntent::Pause);
    assert_eq!(w.vm.sleep().ends_at, None);
    assert_eq!(w.vm.sleep().choice, SleepChoice::EndOfSong);
    assert_eq!(w.engine.count("pause"), 1);
    w.pass(30.0);
    assert_eq!(
        w.engine.count("pause"),
        1,
        "a paused song is not paused again"
    );
}

#[test]
fn the_sleep_part_rings_its_own_bit_and_the_menu_follows_the_choice() {
    let w = world();
    let seen = w.vm.version();
    w.send(PlayerIntent::SetSleepTimer(SleepChoice::Minutes {
        minutes: 15,
    }));
    let changed = futures_executor::block_on(w.vm.changed(seen));
    assert!(changed.parts & player_part::SLEEP != 0, "{changed:?}");
    let menu = w.vm.sleep_menu(swiftly_l10n::Locale::parse("de"));
    assert_eq!(menu.options.len(), 7);
    let selected: Vec<_> = menu.options.iter().filter(|o| o.selected).collect();
    assert_eq!(selected.len(), 1);
    assert_eq!(selected[0].choice, SleepChoice::Minutes { minutes: 15 });
}

/// The server's length can be too long: the song is over before the timer's moment comes, and it is still the last one.
#[test]
fn end_of_song_holds_when_the_song_ends_earlier_than_the_server_said() {
    for end in [AudioEvent::AdvancedToPreloaded, AudioEvent::ItemEnded] {
        let w = world();
        w.playing(3);
        w.send(PlayerIntent::SetSleepTimer(SleepChoice::EndOfSong));
        w.pass(150.0);
        w.event(end);
        assert_eq!(w.vm.sleep().choice, SleepChoice::Off, "{end:?}");
        assert!(!w.vm.now().playing, "{end:?}");
        w.event(AudioEvent::Loaded { duration: None });
        w.pass(1.0);
        assert!(!w.vm.now().playing, "{end:?}");
        assert_eq!(w.engine.count("play"), 1, "{end:?}");
    }
}

/// The last song does not fade into another one.
#[test]
fn end_of_song_switches_the_crossfade_off() {
    let w = world();
    w.rig
        .core
        .settings()
        .send(swiftly_music_vm::MusicSettingsIntent::SetCrossfade(6));
    w.playing(3);
    assert!(w.engine.count("fade 6") > 0, "it would fade");
    let before = w.engine.count("fade 0");
    w.send(PlayerIntent::SetSleepTimer(SleepChoice::EndOfSong));
    assert_eq!(w.engine.count("fade 0"), before + 1);
    // Switched off again, the songs fade as before.
    let before = w.engine.count("fade 6");
    w.send(PlayerIntent::SetSleepTimer(SleepChoice::Off));
    assert_eq!(w.engine.count("fade 6"), before + 1);
}

#[test]
fn a_timer_that_runs_out_while_the_music_waits_for_data_still_stops_it() {
    let w = world();
    w.playing(3);
    w.send(PlayerIntent::SetSleepTimer(SleepChoice::Minutes {
        minutes: 5,
    }));
    w.pass(100.0);
    w.event(AudioEvent::Buffering);
    w.pass(201.0);
    assert_eq!(w.vm.sleep().choice, SleepChoice::Off);
    assert_eq!(w.engine.count("pause"), 1, "it must not go on by itself");
}

#[test]
fn a_timer_that_runs_out_while_the_next_song_loads_keeps_it_from_starting() {
    let w = world();
    w.playing(3);
    w.send(PlayerIntent::SetSleepTimer(SleepChoice::Minutes {
        minutes: 5,
    }));
    w.pass(299.0);
    w.send(PlayerIntent::Next);
    w.pass(2.0);
    assert_eq!(w.vm.sleep().choice, SleepChoice::Off);
    let before = w.engine.count("play");
    w.event(AudioEvent::Loaded {
        duration: Some(200.0),
    });
    assert_eq!(w.engine.count("play"), before, "loaded, but silent");
    // The next morning it plays again, at full volume.
    w.send(PlayerIntent::Play);
    assert_eq!(w.engine.count("play"), before + 1);
    assert_eq!(w.engine.last_gain(), 1.0);
}
