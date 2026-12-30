#![allow(clippy::expect_used, clippy::clone_on_ref_ptr)]

//! The player view model over a fake engine and a fake clock: nothing sleeps, nothing is played.

mod common;

use std::pin::Pin;
use std::sync::{Arc, Mutex, OnceLock};
use std::task::Poll;
use std::time::Duration;

use common::*;
use proptest::prelude::*;
use swiftly_music::lyrics::Lyrics;
use swiftly_music::model::{ArtistRef, CollectionKind, CollectionRef, ImageRef, Track};
use swiftly_music::{MockSource, MusicError, MusicSource};
use swiftly_music_vm::{
    AudioEngine, AudioEvent, Connection, EqPreset, FailKind, FailReason, LyricsOrigin, LyricsState,
    MusicAccount, MusicSettingsIntent, OutputTarget, PlayRequest, PlaySink, PlayState,
    PlayerIntent, PlayerVm, Repeat, RowPlace, SleepChoice, Sleeper, StoredMode, carousel_step,
    player_part,
};
use swiftly_net::MockTransport;
use swiftly_queue::pending::PendingListen;
use swiftly_runtime::{Clock, FakeClock};
use swiftly_settings::KeyValueStore;

#[derive(Default)]
struct FakeEngine {
    log: Mutex<Vec<String>>,
    on_load: Mutex<Option<Box<dyn Fn() + Send>>>,
    on_seek: Mutex<Option<Box<dyn Fn() + Send>>>,
}

impl FakeEngine {
    fn push(&self, line: String) {
        self.log.lock().expect("lock").push(line);
    }

    fn log(&self) -> Vec<String> {
        self.log.lock().expect("lock").clone()
    }

    /// The (track id, start) of every `load` so far.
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

    fn preloads(&self) -> Vec<String> {
        self.log()
            .iter()
            .filter_map(|l| l.strip_prefix("preload "))
            .map(|u| u.rsplit('/').next().expect("id").to_owned())
            .collect()
    }

    fn count(&self, line: &str) -> usize {
        self.log().iter().filter(|l| *l == line).count()
    }
}

impl AudioEngine for FakeEngine {
    fn load(&self, url: &str, start_s: f64, _gain: f32) {
        self.push(format!("load {url} {start_s}"));
        if let Some(hook) = &*self.on_load.lock().expect("lock") {
            hook();
        }
    }
    fn preload_next(&self, url: &str, _gain: f32) {
        self.push(format!("preload {url}"));
    }
    fn clear_preload(&self) {
        self.push("clear_preload".into());
    }
    fn play(&self) {
        self.push("play".into());
    }
    fn pause(&self) {
        self.push("pause".into());
    }
    fn seek(&self, seconds: f64) {
        self.push(format!("seek {seconds}"));
        // Taken out first: what the hook does may seek again.
        let hook = self.on_seek.lock().expect("lock").take();
        if let Some(hook) = hook {
            hook();
        }
    }
    fn set_gain(&self, _gain: f32) {}
    fn stop(&self) {
        self.push("stop".into());
    }
    fn set_crossfade(&self, seconds: f32) {
        self.push(format!("crossfade {seconds}"));
    }
    fn set_equalizer(&self, gains_db: [f32; 10]) {
        self.push(format!("eq {gains_db:?}"));
    }
}

/// Completes when the fake clock has moved far enough; the test polls it.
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
    source: Arc<MockSource>,
    engine: Arc<FakeEngine>,
    clock: FakeClock,
    vm: PlayerVm<MockTransport>,
}

fn unix_now(clock: &FakeClock) -> swiftly_music_vm::Now {
    let clock = clock.clone();
    Arc::new(move || NOW + i64::try_from(clock.now().as_millis()).expect("millis"))
}

fn vm_for(rig: &Rig, engine: &Arc<FakeEngine>, clock: &FakeClock) -> PlayerVm<MockTransport> {
    PlayerVm::with_seed(
        rig.core.clone(),
        engine.clone(),
        Arc::new(FakeSleeper(clock.clone())),
        Arc::new(clock.clone()),
        unix_now(clock),
        7,
    )
}

/// The usual world: the radio is switched off (as a user would), so the queue ends where it ends.
fn world() -> World {
    world_with(music())
}

fn world_with(source: MockSource) -> World {
    build_world(source, false)
}

/// A world nobody touched: the radio keeps its default (on).
fn untouched_world() -> World {
    build_world(music(), true)
}

fn build_world(source: MockSource, untouched: bool) -> World {
    let (rig, source) = rig_with(source);
    if !untouched {
        rig.core
            .settings()
            .send(swiftly_music_vm::MusicSettingsIntent::SetAutoplaySimilar(
                false,
            ));
    }
    let engine = Arc::new(FakeEngine::default());
    let clock = FakeClock::new();
    let vm = vm_for(&rig, &engine, &clock);
    World {
        rig,
        source,
        engine,
        clock,
        vm,
    }
}

impl World {
    fn settle(&self) {
        self.rig.spawner.poll_all();
    }

    /// Time passes: the timer tasks that are due wake and tick.
    fn advance(&self, seconds: f64) {
        self.clock.advance(Duration::from_secs_f64(seconds));
        self.settle();
    }

    fn event(&self, event: AudioEvent) {
        self.vm.engine_event(event);
        self.settle();
    }

    fn send(&self, intent: PlayerIntent) {
        self.vm.send(intent);
        self.settle();
    }

    /// Plays `n` songs of 200 s from `start` and brings the first one to sound.
    fn playing(&self, n: usize, start: usize) {
        self.vm.play(request(n, start, false));
        self.settle();
        self.event(AudioEvent::Loaded {
            duration: Some(200.0),
        });
        self.event(AudioEvent::Playing);
    }

    fn now_id(&self) -> Option<String> {
        self.vm.now().track_id.clone()
    }
}

fn track(i: usize) -> Track {
    Track {
        album_id: Some("a1".into()),
        duration_secs: Some(200.0),
        artist: Some("Anna".into()),
        album: Some("Alpha".into()),
        image: Some(ImageRef::new("a1")),
        ..Track::new(format!("s{i}"), format!("Song s{i}"))
    }
}

fn request(n: usize, start: usize, shuffle: bool) -> PlayRequest {
    PlayRequest {
        collection: CollectionRef::new(CollectionKind::Album, "a1", "Alpha"),
        tracks: (0..n).map(track).collect(),
        start,
        shuffle,
    }
}

fn ids(w: &World) -> Vec<String> {
    w.vm.queue()
        .rows
        .iter()
        .map(|r| r.track_id.clone())
        .collect()
}

// ---- artists

#[test]
fn the_player_and_the_queue_name_every_artist_with_its_page() {
    let w = world();
    let both = vec![ArtistRef::new("ar1", "Anna"), ArtistRef::new("ar2", "Ben")];
    let mut request = request(1, 0, false);
    request.tracks[0].artists = vec!["Anna".into(), "Ben".into()];
    request.tracks[0].artist_refs = both.clone();
    w.vm.play(request);
    w.settle();
    assert_eq!(w.vm.now().artists, both);
    assert_eq!(w.vm.queue().rows[0].artists, both);
}

// ---- play, preload, end

#[test]
fn a_play_request_becomes_a_queue_and_the_first_song_loads_then_plays() {
    let w = world();
    w.vm.play(request(3, 0, false));
    // The address is asked for on the spawner, nothing reached the engine yet.
    assert!(w.engine.loads().is_empty());
    assert_eq!(w.vm.now().state, PlayState::Loading { autoplay: true });
    w.settle();
    assert_eq!(w.engine.loads(), vec![("s0".to_owned(), 0.0)]);
    w.event(AudioEvent::Loaded {
        duration: Some(200.0),
    });
    assert_eq!(w.engine.count("play"), 1);
    w.event(AudioEvent::Playing);
    let now = w.vm.now();
    assert_eq!(now.state, PlayState::Playing);
    assert!(now.playing);
    assert_eq!(now.title, "Song s0");
    assert_eq!(now.artist.as_deref(), Some("Anna"));
    assert_eq!(now.duration, Some(200.0));
    assert!(now.cover.as_ref().is_some_and(|c| c.px300.is_some()));
    assert_eq!(now.output, OutputTarget::ThisDevice);
    // The queue part: three rows, the first one running.
    let queue = w.vm.queue();
    assert_eq!(queue.rows.len(), 3);
    assert_eq!(queue.rows[0].place, RowPlace::Current);
    assert_eq!(queue.rows[1].place, RowPlace::Upcoming);
}

#[test]
fn the_position_anchor_runs_at_rate_one_while_playing_and_stands_in_a_pause() {
    let w = world();
    w.playing(3, 0);
    w.advance(1.0);
    w.event(AudioEvent::Position(1.0));
    let a = w.vm.now().anchor;
    assert_eq!(a.rate, 1.0);
    // The anchor is a line, not a stamp: its position now is the song position.
    assert!(
        (a.pos + a.rate * (w.vm.mono_now() - a.mono_at) - 1.0).abs() < 0.01,
        "{a:?}"
    );
    w.send(PlayerIntent::Toggle);
    assert_eq!(w.engine.count("pause"), 1);
    assert_eq!(w.vm.now().anchor.rate, 0.0);
    assert!(!w.vm.now().playing);
}

#[test]
fn the_next_song_is_prepared_and_the_engine_moves_on_by_itself() {
    let w = world();
    w.playing(3, 0);
    assert_eq!(w.engine.preloads(), vec!["s1".to_owned()]);
    w.event(AudioEvent::AdvancedToPreloaded);
    assert_eq!(w.now_id().as_deref(), Some("s1"));
    // No new load: the engine already plays it. The one after is prepared.
    assert_eq!(w.engine.loads().len(), 1);
    assert_eq!(w.engine.preloads(), vec!["s1".to_owned(), "s2".to_owned()]);
    assert_eq!(w.vm.now().step, Some(1));
    assert_eq!(w.vm.queue().current, Some(1));
}

#[test]
fn a_song_that_ends_without_a_prepared_one_goes_on_and_the_last_one_ends_the_queue() {
    let w = world();
    w.playing(2, 0);
    w.event(AudioEvent::ItemEnded);
    assert_eq!(w.now_id().as_deref(), Some("s1"));
    assert_eq!(w.engine.loads().last().map(|l| l.0.as_str()), Some("s1"));
    w.event(AudioEvent::Loaded {
        duration: Some(200.0),
    });
    w.event(AudioEvent::Playing);
    w.event(AudioEvent::ItemEnded);
    assert_eq!(w.vm.now().state, PlayState::Ended);
    assert_eq!(w.engine.count("stop"), 1);
    // The last song waits at the start.
    assert_eq!(w.now_id().as_deref(), Some("s1"));
    assert_eq!(w.vm.now().anchor.pos, 0.0);
}

#[test]
fn three_failures_in_a_row_stop_the_player_and_a_song_in_between_resets_the_count() {
    let w = world();
    w.vm.play(request(5, 0, false));
    w.settle();
    w.event(AudioEvent::Failed(FailKind::Network));
    w.event(AudioEvent::Failed(FailKind::Network));
    // Two songs skipped, the third one is tried.
    assert_eq!(
        w.engine
            .loads()
            .iter()
            .map(|l| l.0.clone())
            .collect::<Vec<_>>(),
        ["s0", "s1", "s2"]
    );
    assert!(matches!(w.vm.now().state, PlayState::Loading { .. }));
    w.event(AudioEvent::Failed(FailKind::Network));
    assert_eq!(
        w.vm.now().state,
        PlayState::Failed(FailReason::Engine(FailKind::Network))
    );
    assert_eq!(w.engine.loads().len(), 3, "no fourth try");

    // A song that really plays in between starts the count again.
    let w = world();
    w.vm.play(request(6, 0, false));
    w.settle();
    w.event(AudioEvent::Failed(FailKind::Decode));
    w.event(AudioEvent::Failed(FailKind::Decode));
    w.event(AudioEvent::Loaded {
        duration: Some(200.0),
    });
    w.event(AudioEvent::Playing);
    w.event(AudioEvent::Failed(FailKind::Decode));
    w.event(AudioEvent::Failed(FailKind::Decode));
    assert!(
        matches!(w.vm.now().state, PlayState::Loading { .. }),
        "{:?}",
        w.vm.now().state
    );
    assert_eq!(w.now_id().as_deref(), Some("s4"));
}

// ---- reports

#[test]
fn reports_start_once_the_song_plays_then_every_ten_seconds_and_one_listen_after_half() {
    let w = world();
    w.vm.play(request(3, 0, false));
    w.settle();
    w.event(AudioEvent::Loaded {
        duration: Some(200.0),
    });
    // Queued and loaded is not playing: no report yet.
    assert!(w.source.reports().is_empty());
    w.event(AudioEvent::Playing);
    let reports = w.source.reports();
    assert_eq!(reports.len(), 1);
    assert!(matches!(
        reports[0],
        swiftly_music::source::PlayReport::Started(_)
    ));
    assert!(w.source.scrobbles().is_empty());

    // 99 seconds of listening: progress every 10 s, no listen yet.
    for i in 1..=198 {
        w.advance(0.5);
        w.event(AudioEvent::Position(f64::from(i) * 0.5));
    }
    let progress = w
        .source
        .reports()
        .iter()
        .filter(|r| matches!(r, swiftly_music::source::PlayReport::Progress(_)))
        .count();
    assert!((8..=10).contains(&progress), "progress reports: {progress}");
    assert!(w.source.scrobbles().is_empty());
    // Half of 200 s: counted once, not again.
    for i in 199..=240 {
        w.advance(0.5);
        w.event(AudioEvent::Position(f64::from(i) * 0.5));
    }
    let scrobbles = w.source.scrobbles();
    assert_eq!(scrobbles.len(), 1);
    assert_eq!(scrobbles[0].0, "s0");
    assert!(!scrobbles[0].2, "not late");
    assert_eq!(scrobbles[0].1, NOW, "the time the run began");
}

/// Puts the songs `s<i>` on the device: the account's directory says they are loaded.
fn on_the_device(w: &World, which: &[usize]) {
    let files = which
        .iter()
        .map(|i| swiftly_music::offline::StoredFile {
            track: track(*i),
            path: format!("s{i}.flac"),
            size: 1_000,
            kind: swiftly_music::source::PlayKind::Direct,
            mime: Some("audio/flac".into()),
            loaded_at: NOW,
        })
        .collect();
    let directory = swiftly_music::offline::Directory::from_parts(files, Vec::new());
    w.rig
        .core
        .active_store()
        .expect("store")
        .save_offline(&directory)
        .expect("saved");
}

fn loaded_urls(w: &World) -> Vec<String> {
    w.engine
        .log()
        .iter()
        .filter_map(|l| l.strip_prefix("load "))
        .map(|l| l.rsplit_once(' ').expect("start").0.to_owned())
        .collect()
}

#[test]
fn a_downloaded_song_plays_from_its_file_without_a_network_and_without_asking_the_server() {
    let w = world();
    on_the_device(&w, &[0, 1, 2]);
    w.send(PlayerIntent::NetworkChanged(Connection::None));
    let before = w.rig.transport.requests().len();
    w.playing(3, 0);
    let urls = loaded_urls(&w);
    assert_eq!(urls.len(), 1, "{urls:?}");
    assert!(urls[0].starts_with("file://"), "{urls:?}");
    assert!(urls[0].ends_with("/s0.flac"), "{urls:?}");
    assert!(
        urls[0].contains(&w.rig.dir.to_string_lossy().to_string()),
        "under the host's data directory: {urls:?}"
    );
    // The next one is prepared from its file as well.
    let log = w.engine.log();
    assert!(
        log.iter()
            .any(|l| l.starts_with("preload file://") && l.ends_with("/s1.flac")),
        "{log:?}"
    );
    assert_eq!(
        w.rig.transport.requests().len(),
        before,
        "{:?}",
        w.rig.urls()
    );
    assert_eq!(w.vm.now().state, PlayState::Playing);
}

#[test]
fn in_plane_mode_a_queue_of_mixed_songs_plays_the_downloaded_ones_and_skips_the_rest() {
    let w = world();
    // s0, s2 and s5 are on the device; s1, s3 and s4 are not.
    on_the_device(&w, &[0, 2, 5]);
    w.send(PlayerIntent::NetworkChanged(Connection::None));
    w.playing(6, 0);
    assert_eq!(w.now_id().as_deref(), Some("s0"));
    // s1 is not there: it is not even prepared, the player goes past it on its turn.
    w.event(AudioEvent::ItemEnded);
    assert_eq!(w.now_id().as_deref(), Some("s2"));
    assert!(matches!(w.vm.now().state, PlayState::Loading { .. }));
    w.event(AudioEvent::Loaded {
        duration: Some(200.0),
    });
    w.event(AudioEvent::Playing);
    assert_eq!(w.vm.now().state, PlayState::Playing);
    // s3 and s4 are skipped (two in a row), s5 plays: the count starts over with a sound.
    w.event(AudioEvent::ItemEnded);
    assert_eq!(w.now_id().as_deref(), Some("s5"));
    w.event(AudioEvent::Loaded {
        duration: Some(200.0),
    });
    w.event(AudioEvent::Playing);
    assert_eq!(w.vm.now().state, PlayState::Playing);
    let urls = loaded_urls(&w);
    assert_eq!(urls.len(), 3, "{urls:?}");
    assert!(urls.iter().all(|u| u.starts_with("file://")), "{urls:?}");
    // The end of the queue: nothing more, no network try on the way.
    w.event(AudioEvent::ItemEnded);
    assert_eq!(w.vm.now().state, PlayState::Ended);
}

#[test]
fn in_plane_mode_a_queue_with_nothing_on_the_device_ends_in_the_offline_failure_not_in_a_hang() {
    let w = world();
    on_the_device(&w, &[]);
    w.send(PlayerIntent::NetworkChanged(Connection::None));
    w.vm.play(request(5, 0, false));
    w.settle();
    assert_eq!(w.vm.now().state, PlayState::Failed(FailReason::Offline));
    w.vm.set_locale(swiftly_l10n::Locale::parse("de"));
    assert_eq!(
        w.vm.now().error.as_deref(),
        Some("Ohne Netz gibt es hier nur geladene Musik.")
    );
    assert!(w.engine.loads().is_empty(), "nothing went to the engine");
    // The network is back: one tap plays the song that was wanted, at once.
    w.send(PlayerIntent::NetworkChanged(Connection::Cellular));
    w.send(PlayerIntent::Play);
    assert_eq!(w.engine.loads(), [("s0".to_owned(), 0.0)]);
}

#[test]
fn a_server_that_cannot_be_reached_stops_at_the_song_at_once_and_play_tries_it_again() {
    let w = world();
    w.vm.set_locale(swiftly_l10n::Locale::parse("de"));
    w.vm.play(request(5, 0, false));
    w.settle();
    w.event(AudioEvent::Failed(FailKind::Unreachable));
    assert_eq!(
        w.vm.now().state,
        PlayState::Failed(FailReason::Engine(FailKind::Unreachable))
    );
    assert_eq!(
        w.vm.now().error.as_deref(),
        Some("Die Verbindung zum Server ist abgebrochen.")
    );
    assert_eq!(w.now_id().as_deref(), Some("s0"), "the tapped song stays");
    assert_eq!(w.engine.loads().len(), 1, "no other song of a dead server");
    w.send(PlayerIntent::Play);
    assert_eq!(w.engine.loads().len(), 2);
    assert_eq!(w.now_id().as_deref(), Some("s0"));
}

#[test]
fn music_whose_line_breaks_waits_at_its_place_tries_by_itself_and_says_so_when_it_gives_up() {
    let w = world();
    w.vm.set_locale(swiftly_l10n::Locale::parse("de"));
    w.playing(3, 0);
    w.event(AudioEvent::Position(40.0));
    w.event(AudioEvent::Failed(FailKind::Unreachable));
    // For the listener the song loads: no error, no other song.
    let now = w.vm.now();
    assert_eq!(now.state, PlayState::Loading { autoplay: true });
    assert!(now.playing);
    assert_eq!(now.error, None);
    w.advance(0.5);
    assert!(w.vm.now().loading_visible);
    assert_eq!(w.engine.loads().len(), 1);
    w.advance(0.6);
    assert_eq!(w.engine.loads().last(), Some(&("s0".to_owned(), 40.0)));
    w.event(AudioEvent::Loaded {
        duration: Some(200.0),
    });
    w.event(AudioEvent::Playing);
    assert_eq!(w.vm.now().state, PlayState::Playing);

    // The server stays away.
    let before = w.engine.loads().len();
    w.event(AudioEvent::Failed(FailKind::Unreachable));
    let mut loads = before;
    for _ in 0..200 {
        w.advance(1.0);
        if w.engine.loads().len() > loads {
            loads = w.engine.loads().len();
            w.event(AudioEvent::Failed(FailKind::Unreachable));
        }
    }
    assert!((4..=8).contains(&(loads - before)), "{}", loads - before);
    assert_eq!(w.now_id().as_deref(), Some("s0"));
    assert_eq!(
        w.vm.now().error.as_deref(),
        Some("Die Verbindung zum Server ist abgebrochen.")
    );
    w.send(PlayerIntent::Play);
    assert_eq!(w.engine.loads().last(), Some(&("s0".to_owned(), 40.0)));
}

#[test]
fn a_server_that_stays_silent_is_named_while_the_song_waits_and_goes_with_the_first_sound() {
    let w = world();
    w.vm.set_locale(swiftly_l10n::Locale::parse("de"));
    w.playing(3, 0);
    w.event(AudioEvent::Position(40.0));
    w.event(AudioEvent::Failed(FailKind::Unreachable));
    w.advance(5.0);
    assert_eq!(w.vm.now().notice, None);
    w.advance(3.5);
    let gone = Some("Server ist abgetaucht");
    assert_eq!(w.vm.now().notice.as_deref(), gone);
    // Read or not: it holds as long as the server is silent.
    w.send(PlayerIntent::DismissNotice);
    assert_eq!(w.vm.now().notice.as_deref(), gone);
    assert_eq!(w.vm.now().error, None);
    w.event(AudioEvent::Loaded {
        duration: Some(200.0),
    });
    w.event(AudioEvent::Playing);
    assert_eq!(w.vm.now().notice, None);
}

#[test]
fn the_sleep_timer_ends_the_waiting_for_the_line() {
    let w = world();
    w.playing(3, 0);
    w.send(PlayerIntent::SetSleepTimer(SleepChoice::Minutes {
        minutes: 5,
    }));
    for _ in 0..280 {
        w.advance(1.0);
    }
    w.event(AudioEvent::Position(40.0));
    w.event(AudioEvent::Failed(FailKind::Unreachable));
    for _ in 0..30 {
        w.advance(1.0);
    }
    assert!(!w.vm.now().playing);
    assert_eq!(w.now_id().as_deref(), Some("s0"));
    // The try that was on its way arrives: it stands in a pause.
    let plays = w.engine.count("play");
    w.event(AudioEvent::Loaded {
        duration: Some(200.0),
    });
    assert_eq!(w.vm.now().state, PlayState::Paused);
    assert_eq!(w.engine.count("play"), plays);
}

#[test]
fn a_song_the_server_answers_with_500_is_left_at_once_for_the_next_one() {
    let w = world();
    w.playing(3, 0);
    w.event(AudioEvent::Position(40.0));
    // Its line breaks; the server is back, and cannot give the song any more.
    w.event(AudioEvent::Failed(FailKind::Unreachable));
    w.advance(1.1);
    assert_eq!(w.engine.loads().last(), Some(&("s0".to_owned(), 40.0)));
    w.event(AudioEvent::Failed(FailKind::Network));
    assert_eq!(w.engine.loads().last(), Some(&("s1".to_owned(), 0.0)));
    w.event(AudioEvent::Loaded {
        duration: Some(200.0),
    });
    w.event(AudioEvent::Playing);
    let loads = w.engine.loads().len();
    for _ in 0..150 {
        w.advance(1.0);
    }
    assert_eq!(w.now_id().as_deref(), Some("s1"));
    assert_eq!(w.engine.loads().len(), loads);
}

#[test]
fn without_the_server_the_next_song_on_the_device_plays() {
    let w = world();
    on_the_device(&w, &[3]);
    w.vm.play(request(5, 0, false));
    w.settle();
    w.event(AudioEvent::Failed(FailKind::Unreachable));
    assert_eq!(w.now_id().as_deref(), Some("s3"));
    let urls = loaded_urls(&w);
    assert_eq!(urls.len(), 2, "{urls:?}");
    assert!(urls[1].starts_with("file://"), "{urls:?}");
}

#[test]
fn no_call_to_the_server_sits_before_the_sound() {
    let w = world();
    w.vm.play(request(3, 0, false));
    w.settle();
    w.event(AudioEvent::Loaded {
        duration: Some(200.0),
    });
    // The engine has the song and plays. Before the sound the server heard nothing that sits in the
    // way: not even a lyrics lookup (they start with the first sound), no start report, no
    // listen and no radio question.
    assert_eq!(w.engine.count("play"), 1);
    let before = w.source.calls();
    w.event(AudioEvent::Playing);
    let after = w.source.calls();
    assert!(
        before.is_empty(),
        "before the sound: {before:?} (after: {after:?})"
    );
    assert!(after.iter().any(|c| c.starts_with("lyrics ")), "{after:?}");
    // The start report comes with the sound, not before.
    assert!(after.iter().any(|c| c == "report"), "{after:?}");
}

#[test]
fn with_a_line_a_downloaded_song_still_plays_from_its_file_and_asks_the_server_nothing() {
    let w = world();
    on_the_device(&w, &[0, 1, 2]);
    w.send(PlayerIntent::NetworkChanged(Connection::Wifi));
    let before = w.rig.transport.requests().len();
    w.playing(3, 0);
    let urls = loaded_urls(&w);
    assert_eq!(urls.len(), 1, "{urls:?}");
    assert!(
        urls[0].starts_with("file://"),
        "local first, even online: {urls:?}"
    );
    assert!(urls[0].ends_with("/s0.flac"), "{urls:?}");
    assert!(
        !urls[0].contains("mock://"),
        "the server's stream address is not used: {urls:?}"
    );
    // Online, the player still fetches lyrics; the music server itself hears nothing for the stream.
    let urls_after = w.rig.urls();
    assert!(
        urls_after[before..]
            .iter()
            .all(|u| !u.contains("music.example.org")),
        "{urls_after:?}"
    );
    assert_eq!(w.vm.now().state, PlayState::Playing);
}

#[test]
fn with_a_line_a_song_that_is_not_on_the_device_still_streams() {
    let w = world();
    on_the_device(&w, &[1]);
    w.send(PlayerIntent::NetworkChanged(Connection::Wifi));
    w.playing(3, 0);
    let urls = loaded_urls(&w);
    assert_eq!(urls.len(), 1, "{urls:?}");
    assert!(!urls[0].starts_with("file://"), "{urls:?}");
    // The next one is on the device: it is prepared from the file.
    let log = w.engine.log();
    assert!(
        log.iter().any(|l| l.starts_with("preload file://")),
        "{log:?}"
    );
}

#[test]
fn a_listen_heard_offline_is_kept_and_sent_late_when_the_network_is_back() {
    let w = world();
    on_the_device(&w, &[0, 1, 2]);
    w.send(PlayerIntent::NetworkChanged(Connection::None));
    w.playing(3, 0);
    for i in 1..=205 {
        w.advance(0.5);
        w.event(AudioEvent::Position(f64::from(i) * 0.5));
    }
    assert!(w.source.scrobbles().is_empty());
    let store = w.rig.core.active_store().expect("store");
    assert_eq!(store.load_pending().entries().len(), 1);
    assert_eq!(store.load_pending().entries()[0].track_id, "s0");
    // Back online: the line counts after 5 quiet seconds, then the list is sent as late.
    w.send(PlayerIntent::NetworkChanged(Connection::Wifi));
    w.advance(5.5);
    let scrobbles = w.source.scrobbles();
    assert_eq!(scrobbles.len(), 1, "{scrobbles:?}");
    assert!(scrobbles[0].2, "late");
    assert!(store.load_pending().is_empty());
}

#[test]
fn a_listen_the_server_refuses_goes_to_the_pending_list() {
    let w = world();
    w.source
        .fail_call("scrobble", Some(MusicError::Unsupported));
    w.playing(3, 0);
    for i in 1..=205 {
        w.advance(0.5);
        w.event(AudioEvent::Position(f64::from(i) * 0.5));
    }
    let store = w.rig.core.active_store().expect("store");
    assert_eq!(store.load_pending().entries().len(), 1);
}

fn kept(id: &str, time: f64) -> PendingListen {
    PendingListen {
        track_id: id.to_owned(),
        title: id.to_owned(),
        time,
    }
}

#[test]
fn listens_kept_by_an_earlier_run_are_sent_when_the_app_starts() {
    let w = world();
    let store = w.rig.core.active_store().expect("store");
    store.remember_pending(kept("s7", 1000.0));
    w.send(PlayerIntent::Restore);
    assert_eq!(
        w.source.scrobbles(),
        vec![("s7".to_owned(), 1_000_000, true)]
    );
    assert!(store.load_pending().is_empty());
}

#[test]
fn a_listen_the_server_takes_brings_the_kept_ones_along() {
    let w = world();
    let store = w.rig.core.active_store().expect("store");
    store.remember_pending(kept("s7", 1000.0));
    w.playing(3, 0);
    for i in 1..=205 {
        w.advance(0.5);
        w.event(AudioEvent::Position(f64::from(i) * 0.5));
    }
    let sent: Vec<_> = w
        .source
        .scrobbles()
        .into_iter()
        .map(|(id, _, late)| (id, late))
        .collect();
    assert_eq!(
        sent,
        vec![("s0".to_owned(), false), ("s7".to_owned(), true)]
    );
    assert!(store.load_pending().is_empty());
}

#[test]
fn a_kept_listen_of_a_song_that_is_gone_is_dropped_and_no_network_keeps_all() {
    let w = world();
    let store = w.rig.core.active_store().expect("store");
    store.remember_pending(kept("s7", 1000.0));
    store.remember_pending(kept("s8", 2000.0));
    w.source
        .fail_call("scrobble", Some(MusicError::NotSignedIn));
    w.send(PlayerIntent::Restore);
    assert_eq!(store.load_pending().entries().len(), 2);
    w.source.fail_call("scrobble", Some(MusicError::NotFound));
    w.send(PlayerIntent::Restore);
    assert!(store.load_pending().is_empty());
}

// ---- the saved queue

#[test]
fn the_queue_is_saved_and_comes_back_paused_at_its_place_after_a_restart() {
    let w = world();
    w.playing(3, 1);
    w.advance(0.5);
    w.event(AudioEvent::Position(42.0));
    // The save is debounced: nothing on disk before the timer ran.
    assert!(
        w.rig
            .core
            .active_store()
            .expect("store")
            .load_queue()
            .is_none()
    );
    w.advance(2.5);
    let saved = w
        .rig
        .core
        .active_store()
        .expect("store")
        .load_queue()
        .expect("saved");
    assert_eq!(
        saved.queue.current().map(|e| e.item.id.clone()).as_deref(),
        Some("s1")
    );
    assert_eq!(saved.position_secs, 42.0);

    // A new process over the same data.
    let again = w.rig.restarted();
    let source = sign_in_mock(&again, music());
    let engine = Arc::new(FakeEngine::default());
    let clock = FakeClock::new();
    let vm = vm_for(&again, &engine, &clock);
    assert!(vm.now().track_id.is_none());
    vm.send(PlayerIntent::Restore);
    again.spawner.poll_all();
    assert_eq!(engine.loads(), vec![("s1".to_owned(), 42.0)]);
    vm.engine_event(AudioEvent::Loaded {
        duration: Some(200.0),
    });
    // Nobody presses play: the lyrics of the waiting song come all the same.
    again.spawner.poll_all();
    let calls = source.calls();
    assert!(calls.iter().any(|c| c.starts_with("lyrics ")), "{calls:?}");
    let now = vm.now();
    assert_eq!(now.state, PlayState::Paused);
    assert_eq!(now.title, "Song s1", "drawn from the stored metadata");
    assert_eq!(now.anchor.pos, 42.0);
    assert_eq!(now.anchor.rate, 0.0);
    assert_eq!(engine.count("play"), 0, "restored paused");
    assert_eq!(vm.queue().rows.len(), 3);
    assert_eq!(vm.queue().current, Some(1));
    let context = now.context.clone().expect("what it was started from");
    assert_eq!(context.title, "Alpha");
}

// ---- intents

#[test]
fn previous_restarts_after_three_seconds_and_goes_back_before() {
    let w = world();
    w.playing(3, 1);
    w.advance(1.0);
    w.event(AudioEvent::Position(2.0));
    w.send(PlayerIntent::Previous);
    assert_eq!(w.now_id().as_deref(), Some("s0"));
    assert_eq!(w.vm.now().step, Some(-1));
    w.event(AudioEvent::Loaded {
        duration: Some(200.0),
    });
    w.event(AudioEvent::Playing);
    w.advance(5.0);
    w.event(AudioEvent::Position(5.0));
    w.send(PlayerIntent::Previous);
    assert_eq!(w.now_id().as_deref(), Some("s0"), "restart, not back");
    assert_eq!(w.engine.count("seek 0"), 1);
}

#[test]
fn a_play_request_can_shuffle_or_start_in_the_middle() {
    let w = world();
    w.vm.play(request(8, 0, true));
    w.settle();
    let queue = w.vm.queue();
    assert!(queue.shuffle);
    assert_eq!(queue.rows.len(), 8);
    let mut sorted = ids(&w);
    sorted.sort();
    assert_eq!(sorted, (0..8).map(|i| format!("s{i}")).collect::<Vec<_>>());
    assert_ne!(ids(&w), sorted, "the seeded shuffle moved something");
    w.send(PlayerIntent::SetShuffle(false));
    assert_eq!(ids(&w), (0..8).map(|i| format!("s{i}")).collect::<Vec<_>>());

    let w = world();
    w.vm.play(request(5, 3, false));
    w.settle();
    assert_eq!(w.engine.loads()[0].0, "s3");
    assert_eq!(w.vm.queue().current, Some(3));
}

#[test]
fn the_carousel_step_follows_the_place_with_wrap_round_when_repeat_is_on() {
    let w = world();
    w.playing(3, 0);
    w.send(PlayerIntent::SetRepeat(Repeat::All));
    w.send(PlayerIntent::Next);
    assert_eq!(w.vm.now().step, Some(1));
    w.send(PlayerIntent::Next);
    assert_eq!(w.vm.now().step, Some(1));
    // From the last back to the first: one step forward round the ring.
    w.send(PlayerIntent::Next);
    assert_eq!(w.now_id().as_deref(), Some("s0"));
    assert_eq!(w.vm.now().step, Some(1));
    // From the first back to the last: one step back.
    w.send(PlayerIntent::Previous);
    assert_eq!(w.now_id().as_deref(), Some("s2"));
    assert_eq!(w.vm.now().step, Some(-1));
    // A jump in the queue: the distance, the long way without repeat.
    w.send(PlayerIntent::SetRepeat(Repeat::Off));
    let first = w.vm.queue().rows[0].entry;
    w.send(PlayerIntent::PlayFromQueue(first));
    assert_eq!(w.vm.now().step, Some(-2));
    // A new queue has no step.
    w.vm.play(request(3, 0, false));
    w.settle();
    assert_eq!(w.vm.now().step, None);
}

#[test]
fn carousel_steps_match_the_old_rule() {
    assert_eq!(carousel_step(Some(5), Some(4), 10, false), Some(-1));
    assert_eq!(carousel_step(Some(0), Some(9), 10, true), Some(-1));
    assert_eq!(carousel_step(Some(9), Some(0), 10, true), Some(1));
    assert_eq!(carousel_step(Some(0), Some(9), 10, false), Some(9));
    assert_eq!(carousel_step(Some(3), Some(3), 10, true), None);
    assert_eq!(carousel_step(None, Some(3), 10, true), None);
    assert_eq!(carousel_step(Some(3), None, 10, true), None);
}

proptest! {
    #[test]
    fn the_carousel_step_is_antisymmetric_and_never_longer_than_half_the_ring(
        count in 1usize..60,
        a in 0usize..60,
        b in 0usize..60,
        wrap in any::<bool>(),
    ) {
        let (a, b) = (a % count, b % count);
        let there = carousel_step(Some(a), Some(b), count, wrap);
        let back = carousel_step(Some(b), Some(a), count, wrap);
        prop_assert_eq!(there, back.map(|d| -d));
        if let (Some(d), true) = (there, wrap && count > 1) {
            prop_assert!(2 * usize::try_from(d.unsigned_abs()).expect("small") <= count);
        }
    }
}

#[test]
fn the_heart_flips_at_once_and_goes_back_when_the_server_refuses() {
    let w = world();
    w.playing(3, 0);
    assert!(!w.vm.now().favourite);
    w.vm.send(PlayerIntent::ToggleFavourite);
    assert!(w.vm.now().favourite, "optimistic, before the request ran");
    w.settle();
    assert!(
        w.source
            .calls()
            .iter()
            .any(|c| c == "set_favourite track:s0 true")
    );
    assert!(w.vm.now().favourite);

    w.source
        .fail_call("set_favourite", Some(MusicError::Unsupported));
    w.vm.send(PlayerIntent::ToggleFavourite);
    assert!(!w.vm.now().favourite, "off at once");
    w.settle();
    assert!(
        w.vm.now().favourite,
        "the server said no: back to the heart"
    );
}

#[test]
fn a_heart_kept_without_a_network_goes_out_when_it_is_back() {
    let w = world();
    w.playing(3, 0);
    w.source.fail_call(
        "set_favourite",
        Some(MusicError::Net(swiftly_net::ErrorKind::Transport(
            swiftly_net::TransportReason::NoHttpResponse,
        ))),
    );
    w.send(PlayerIntent::NetworkChanged(Connection::None));
    w.send(PlayerIntent::ToggleFavourite);
    assert!(w.vm.now().favourite);
    assert_eq!(w.vm.now().notice, None);
    w.source.fail_call("set_favourite", None);
    let store = w.rig.core.active_store().expect("store");
    assert_eq!(store.load_hearts().len(), 1);
    w.send(PlayerIntent::NetworkChanged(Connection::Cellular));
    w.advance(5.5);
    assert!(store.load_hearts().is_empty());
    assert!(w.vm.now().favourite);
}

#[test]
fn a_refused_heart_is_told_until_it_is_read_or_the_song_changes() {
    let w = world();
    w.playing(3, 0);
    w.source
        .fail_call("set_favourite", Some(MusicError::Unsupported));
    let refuse = || {
        w.vm.send(PlayerIntent::ToggleFavourite);
        assert_eq!(w.vm.now().notice, None, "nothing to say before the answer");
        w.settle();
        assert!(w.vm.now().notice.as_deref().is_some_and(|t| !t.is_empty()));
    };
    refuse();
    w.vm.send(PlayerIntent::DismissNotice);
    assert_eq!(w.vm.now().notice, None);
    refuse();
    w.send(PlayerIntent::Next);
    assert_eq!(
        w.vm.now().notice,
        None,
        "the notice was about the last song"
    );
}

#[test]
fn a_player_that_gave_up_says_why_in_the_users_language() {
    let w = world();
    w.vm.set_locale(swiftly_l10n::Locale::parse("de"));
    w.vm.play(request(5, 0, false));
    w.settle();
    assert_eq!(w.vm.now().error, None);
    for _ in 0..3 {
        w.event(AudioEvent::Failed(FailKind::Network));
    }
    assert_eq!(
        w.vm.now().error.as_deref(),
        Some("Die Verbindung zum Server ist abgebrochen.")
    );

    let w = world();
    w.vm.set_locale(swiftly_l10n::Locale::parse("de"));
    w.vm.play(request(5, 0, false));
    w.settle();
    for _ in 0..3 {
        w.event(AudioEvent::Failed(FailKind::Decode));
    }
    assert_eq!(
        w.vm.now().error.as_deref(),
        Some("Der Titel lässt sich gerade nicht abspielen.")
    );
    // The next try takes the sentence away.
    w.vm.play(request(2, 0, false));
    w.settle();
    assert_eq!(w.vm.now().error, None);
}

/// One album with one song: when it plays, the queue is at its end.
fn one_song_album(w: &World) {
    w.vm.play(PlayRequest {
        collection: CollectionRef::new(CollectionKind::Album, "a1", "Alpha"),
        tracks: vec![Track {
            album_id: Some("a1".into()),
            ..Track::new("t1", "Song t1")
        }],
        start: 0,
        shuffle: false,
    });
    w.settle();
    w.event(AudioEvent::Loaded { duration: None });
    w.event(AudioEvent::Playing);
}

#[test]
fn by_default_the_queue_end_is_topped_up_with_the_servers_similar_mix() {
    // Similar music is on by default: nobody touched the switch.
    let w = untouched_world();
    assert_eq!(w.rig.store.get("playback.autoplay_similar"), None);
    one_song_album(&w);
    assert!(w.source.calls().iter().any(|c| c == "instant_mix"));
    assert!(w.vm.queue().rows.len() > 1, "{:?}", w.vm.queue().rows);
}

#[test]
fn radio_switched_off_stays_off_and_asks_the_server_nothing() {
    let w = untouched_world();
    w.send(PlayerIntent::SetRadio(false));
    assert_eq!(
        w.rig.store.get("playback.autoplay_similar"),
        Some(swiftly_settings::Value::Bool(false)),
        "the explicit choice is stored"
    );
    assert!(!w.rig.core.settings().part().autoplay_similar);
    one_song_album(&w);
    assert!(!w.source.calls().iter().any(|c| c == "instant_mix"));
    assert_eq!(w.vm.queue().rows.len(), 1);
}

#[test]
fn the_radio_tops_the_queue_up_with_similar_songs() {
    let w = world();
    w.send(PlayerIntent::SetRadio(true));
    w.vm.play(PlayRequest {
        collection: CollectionRef::new(CollectionKind::Album, "a1", "Alpha"),
        tracks: vec![Track {
            album_id: Some("a1".into()),
            ..Track::new("t1", "Song t1")
        }],
        start: 0,
        shuffle: false,
    });
    w.settle();
    w.event(AudioEvent::Loaded { duration: None });
    w.event(AudioEvent::Playing);
    assert!(w.source.calls().iter().any(|c| c == "instant_mix"));
    let rows = w.vm.queue().rows.clone();
    assert!(rows.len() > 1, "{rows:?}");
    assert!(
        rows.iter().skip(1).all(|r| !r.title.is_empty()),
        "metadata of the new rows"
    );
    assert!(!rows[0].by_itself);
    assert!(rows.iter().skip(1).all(|r| r.by_itself), "{rows:?}");
    assert!(w.vm.now().context.is_some());
    w.send(PlayerIntent::Next);
    assert_eq!(w.vm.now().context, None, "nobody chose this song");
}

/// "Shuffle everything" of a library that is larger than one draw.
#[test]
fn a_shuffled_library_draws_more_of_itself_at_the_end_also_without_autoplay() {
    let w = world();
    w.vm.play(PlayRequest {
        collection: CollectionRef::new(CollectionKind::Playlist, "songs-shuffled", "Songs"),
        ..request(1, 0, true)
    });
    w.settle();
    w.event(AudioEvent::Loaded { duration: None });
    w.event(AudioEvent::Playing);
    let calls = w.source.calls();
    assert!(calls.iter().any(|c| c == "tracks"), "{calls:?}");
    assert!(!calls.iter().any(|c| c == "instant_mix"), "{calls:?}");
    let rows = w.vm.queue().rows.clone();
    assert!(rows.len() > 1, "{rows:?}");
    assert!(rows.iter().all(|r| !r.by_itself && !r.title.is_empty()));
    // It is no page the start grid could open.
    assert!(
        w.rig
            .core
            .active_store()
            .expect("store")
            .load_recent()
            .is_empty()
    );
}

fn shuffle_everything(w: &World, songs: usize) {
    w.vm.play(PlayRequest {
        collection: CollectionRef::new(CollectionKind::Playlist, "songs-shuffled", "Songs"),
        ..request(songs, 0, true)
    });
    w.settle();
    w.event(AudioEvent::Loaded {
        duration: Some(200.0),
    });
    w.event(AudioEvent::Playing);
}

fn draws(w: &World) -> usize {
    w.source.calls().iter().filter(|c| *c == "tracks").count()
}

#[test]
fn a_shuffled_library_that_was_played_whole_ends_and_no_song_comes_twice() {
    let w = world_with(music().with_tracks((0..5).map(track).collect()));
    shuffle_everything(&w, 3);
    for _ in 0..10 {
        w.send(PlayerIntent::Next);
        w.event(AudioEvent::Loaded {
            duration: Some(200.0),
        });
        w.event(AudioEvent::Playing);
    }
    let mut played = ids(&w);
    played.sort();
    assert_eq!(played, ["s0", "s1", "s2", "s3", "s4"]);
}

#[test]
fn a_shuffled_library_goes_on_when_the_line_was_away_while_it_drew_more() {
    let w = world_with(music().with_tracks((0..5).map(track).collect()));
    w.source
        .fail_call("tracks", Some(MusicError::Http { status: 502 }));
    shuffle_everything(&w, 1);
    assert_eq!((draws(&w), ids(&w).len()), (1, 1));
    // The same song still plays when the line is back.
    w.source.fail_call("tracks", None);
    w.advance(5.0);
    assert_eq!(draws(&w), 1, "not asked for all the time");
    w.advance(15.0);
    assert_eq!((draws(&w), ids(&w).len()), (2, 5));
}

// ---- timers

#[test]
fn the_loading_indicator_shows_after_0_4_seconds_and_no_timer_runs_while_idle() {
    let w = world();
    assert_eq!(w.rig.spawner.pending(), 0, "idle: nothing sleeps");
    w.vm.play(request(2, 0, false));
    w.settle();
    assert!(!w.vm.now().loading_visible);
    w.advance(0.2);
    assert!(!w.vm.now().loading_visible);
    w.advance(0.3);
    assert!(w.vm.now().loading_visible);
    // Sound: the indicator goes.
    w.event(AudioEvent::Loaded { duration: None });
    w.event(AudioEvent::Playing);
    assert!(!w.vm.now().loading_visible);
}

// ---- seams

#[test]
fn an_engine_that_answers_from_inside_a_call_does_not_dead_lock() {
    let w = world();
    let cell: Arc<OnceLock<PlayerVm<MockTransport>>> = Arc::new(OnceLock::new());
    cell.set(w.vm.clone()).ok();
    let hook_cell = Arc::clone(&cell);
    *w.engine.on_load.lock().expect("lock") = Some(Box::new(move || {
        if let Some(vm) = hook_cell.get() {
            vm.engine_event(AudioEvent::Loaded {
                duration: Some(200.0),
            });
            vm.engine_event(AudioEvent::Playing);
        }
    }));
    w.vm.play(request(2, 0, false));
    w.settle();
    assert_eq!(w.vm.now().state, PlayState::Playing);
    assert_eq!(w.engine.count("play"), 1);
}

#[test]
fn the_output_can_move_to_another_engine_and_a_remote_target() {
    let w = world();
    w.playing(2, 0);
    let remote = Arc::new(FakeEngine::default());
    w.vm.set_output(
        remote.clone(),
        OutputTarget::Remote {
            session: "x1".into(),
            name: "Kitchen".into(),
        },
    );
    assert_eq!(w.engine.count("stop"), 1, "the old output stops");
    assert!(matches!(w.vm.now().output, OutputTarget::Remote { .. }));
    w.send(PlayerIntent::Toggle);
    assert_eq!(remote.count("pause"), 1);
    assert_eq!(w.engine.count("pause"), 0);
}

#[test]
fn a_switch_of_account_stops_the_player_and_drops_late_answers() {
    let w = world();
    w.vm.play(request(2, 0, false));
    // The address of the first song is still being asked for ...
    let other = MockSource::new(
        swiftly_music::model::SourceKind::Subsonic,
        swiftly_music::AccountKey::new("https://music.example.org", "ben"),
        "ben",
    );
    let other = Arc::new(other);
    let dynamic: Arc<dyn swiftly_music::MusicSource> = other.clone();
    w.rig.core.adopt(
        MusicAccount::Subsonic {
            server: "https://music.example.org".into(),
            user: "ben".into(),
            password: "pw".into(),
            api_key: None,
            mode: StoredMode::Token,
            server_name: "Navidrome".into(),
            server_description: "Navidrome".into(),
        },
        dynamic,
    );
    w.send(PlayerIntent::AccountChanged);
    // ... and its answer is not used.
    assert!(w.engine.loads().is_empty());
    assert_eq!(w.vm.now().state, PlayState::Idle);
    assert!(w.vm.queue().rows.is_empty());
}
// ---- review fixes

fn ben_account() -> MusicAccount {
    MusicAccount::Subsonic {
        server: "https://music.example.org".into(),
        user: "ben".into(),
        password: "pw".into(),
        api_key: None,
        mode: StoredMode::Token,
        server_name: "Navidrome".into(),
        server_description: "Navidrome".into(),
    }
}

fn ben_source() -> Arc<MockSource> {
    Arc::new(MockSource::new(
        swiftly_music::model::SourceKind::Subsonic,
        swiftly_music::AccountKey::new("https://music.example.org", "ben"),
        "ben",
    ))
}

fn stopped(source: &MockSource) -> Vec<String> {
    source
        .reports()
        .iter()
        .filter_map(|r| match r {
            swiftly_music::source::PlayReport::Stopped(s) => Some(s.track.id.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn signing_out_another_account_leaves_the_music_playing() {
    let w = world();
    let anna = w.rig.core.account_list().expect("list").active().clone();
    let ben = ben_source();
    let dynamic: Arc<dyn swiftly_music::MusicSource> = ben.clone();
    w.rig.core.adopt(ben_account(), dynamic);
    // Anna is the active account again (same sign-in, same source object).
    let anna_source: Arc<dyn swiftly_music::MusicSource> = w.source.clone();
    w.rig.core.adopt(anna, anna_source);
    w.send(PlayerIntent::AccountChanged);
    w.playing(3, 0);
    let ben_key = swiftly_music::AccountKey::new("https://music.example.org", "ben").key();
    w.rig.core.sign_out(&ben_key);
    w.send(PlayerIntent::AccountChanged);
    assert_eq!(w.vm.now().state, PlayState::Playing);
    assert_eq!(w.vm.queue().rows.len(), 3);
    assert!(stopped(&w.source).is_empty());
}

#[test]
fn a_decoded_cover_is_remembered_under_the_key_the_host_loaded_it_for() {
    let w = world();
    w.playing(3, 0);
    let before =
        w.vm.now()
            .tint_key
            .clone()
            .expect("key of the running song");
    // The host decoded the cover of an earlier song; it arrives after the song changed.
    let red = [200u8, 40, 40, 255].repeat(4);
    let tint =
        w.vm.cover_seen("https://x/earlier-song", &red, 2, 2)
            .expect("tint");
    assert_eq!(w.rig.core.tint("https://x/earlier-song"), Some(tint));
    assert!(
        w.rig.core.tint(&before).is_none(),
        "the running song is not touched"
    );
    assert!(w.vm.now().tint.is_none());
    // Its own key does colour it.
    w.vm.cover_seen(&before, &red, 2, 2).expect("tint");
    assert_eq!(w.vm.now().tint, Some(tint));
}

#[test]
fn replacing_the_queue_while_a_song_plays_still_reports_that_song_stopped() {
    let w = world();
    w.playing(3, 0);
    w.advance(3.0);
    // Another album: its tracks replace the metadata before the machine ends the old run.
    let other: Vec<Track> = (0..2)
        .map(|i| Track::new(format!("b{i}"), format!("Other b{i}")))
        .collect();
    w.vm.play(PlayRequest {
        collection: CollectionRef::new(CollectionKind::Album, "a2", "Beta"),
        tracks: other,
        start: 0,
        shuffle: false,
    });
    w.settle();
    assert_eq!(stopped(&w.source), vec!["s0".to_owned()]);
}

#[test]
fn a_switch_of_account_reports_the_stop_to_the_account_the_song_played_on() {
    let w = world();
    w.playing(3, 0);
    let ben = ben_source();
    let dynamic: Arc<dyn swiftly_music::MusicSource> = ben.clone();
    w.rig.core.adopt(ben_account(), dynamic);
    w.send(PlayerIntent::AccountChanged);
    assert_eq!(stopped(&w.source), vec!["s0".to_owned()]);
    assert!(ben.reports().is_empty(), "nothing of anna's goes to ben");
}

/// The switch arrives while another thread is inside the player (a seek is on its way to the engine): the player finishes that
/// first, and what belongs to anna still goes to anna, what ben kept is still there.
#[test]
fn a_switch_of_account_in_the_middle_of_another_input_mixes_nothing_up() {
    let w = world();
    // ben listened here before: his queue is stored.
    let ben = ben_source();
    let dynamic: Arc<dyn swiftly_music::MusicSource> = ben.clone();
    w.rig.core.adopt(ben_account(), Arc::clone(&dynamic));
    w.send(PlayerIntent::AccountChanged);
    w.playing(2, 1);
    w.advance(2.5);
    let anna: Arc<dyn swiftly_music::MusicSource> = w.source.clone();
    w.rig.core.adopt(account(), anna);
    w.send(PlayerIntent::AccountChanged);
    w.playing(3, 0);
    w.advance(2.5);
    let before = ben.reports().len();

    let (core, vm) = (w.rig.core.clone(), w.vm.clone());
    *w.engine.on_seek.lock().expect("lock") = Some(Box::new(move || {
        core.adopt(ben_account(), Arc::clone(&dynamic));
        vm.send(PlayerIntent::AccountChanged);
    }));
    w.send(PlayerIntent::Seek(60.0));
    w.settle();
    assert_eq!(
        ben.reports()[before..].len(),
        0,
        "anna's song was reported to ben: {:?}",
        &ben.reports()[before..]
    );
    assert_eq!(
        w.vm.queue().rows.len(),
        2,
        "ben's stored queue did not come back"
    );
    assert_eq!(w.now_id().as_deref(), Some("s1"));
}

/// Pause and play in quick succession: the engine's word about the pause arrives after the second tap.
#[test]
fn a_late_word_about_a_pause_does_not_leave_the_player_showing_a_pause_over_music() {
    let w = world();
    w.playing(3, 0);
    w.vm.send(PlayerIntent::Toggle);
    w.vm.send(PlayerIntent::Toggle);
    w.event(AudioEvent::Paused);
    w.event(AudioEvent::Playing);
    w.event(AudioEvent::Position(3.0));
    assert_eq!(w.engine.log().last().map(String::as_str), Some("play"));
    assert_eq!(w.vm.now().state, PlayState::Playing);
}

#[test]
fn a_late_restore_does_not_replace_the_metadata_of_the_running_queue() {
    let w = world();
    w.playing(3, 0);
    w.advance(2.5); // the saved queue (of the first album) is on disk now
    let other: Vec<Track> = (0..2)
        .map(|i| Track::new(format!("b{i}"), format!("Other b{i}")))
        .collect();
    w.vm.play(PlayRequest {
        collection: CollectionRef::new(CollectionKind::Album, "a2", "Beta"),
        tracks: other,
        start: 0,
        shuffle: false,
    });
    w.settle();
    w.send(PlayerIntent::Restore);
    assert_eq!(w.vm.now().title, "Other b0");
    assert_eq!(
        w.vm.queue()
            .rows
            .iter()
            .map(|r| r.title.clone())
            .collect::<Vec<_>>(),
        ["Other b0", "Other b1"]
    );
}

#[test]
fn a_running_position_clock_does_not_ring_now_on_unrelated_input() {
    let w = world();
    w.playing(3, 0);
    w.advance(1.0);
    w.event(AudioEvent::Position(1.0));
    let first = w.vm.now().anchor;
    let seen = w.vm.version();
    // Time passes on the running clock; inputs that do not touch the song change nothing.
    w.advance(0.7);
    w.send(PlayerIntent::NetworkChanged(Connection::Cellular));
    w.send(PlayerIntent::SetVolume(0.4));
    w.advance(0.7);
    w.send(PlayerIntent::NetworkChanged(Connection::Wifi));
    let change = futures_executor::block_on(w.vm.changed(seen));
    assert_eq!(change.parts, player_part::VOLUME, "now did not ring");
    let seen = change.version;
    assert_eq!(w.vm.now().anchor, first, "the line is kept");
    // A real jump (a seek) is a new line and rings.
    w.event(AudioEvent::Position(60.0));
    assert!(w.vm.version() > seen);
    assert!((w.vm.now().anchor.pos - 60.0).abs() < 0.01);
}

#[test]
fn a_heart_on_the_album_page_and_one_in_the_player_are_the_same_heart() {
    use swiftly_l10n::Locale;
    use swiftly_music_vm::{AlbumIntent, AlbumScreen, AlbumVm, Heart};
    let w = world();
    let page = AlbumVm::new(
        w.rig.core.clone(),
        Locale::parse("de"),
        "a1",
        Arc::new(w.vm.clone()),
        Arc::new(|| NOW),
    );
    page.send(AlbumIntent::Load);
    w.settle();
    page.send(AlbumIntent::PlayFrom(1));
    w.settle();
    w.event(AudioEvent::Loaded {
        duration: Some(200.0),
    });
    w.event(AudioEvent::Playing);
    let hearted = |page: &AlbumVm<MockTransport>| match &page.view().screen {
        AlbumScreen::Loaded { rows, .. } => rows[1].favourite,
        other => panic!("{other:?}"),
    };
    assert_eq!(w.now_id().as_deref(), Some("t2"));
    assert!(!w.vm.now().favourite && !hearted(&page));
    // Heart on the page: the player's heart follows.
    page.send(AlbumIntent::ToggleFavourite(Heart::Track(1)));
    w.settle();
    assert!(hearted(&page));
    assert!(w.vm.now().favourite, "the player shows the heart too");
    // Tap in the player: it takes the heart OFF, and the page follows.
    w.send(PlayerIntent::ToggleFavourite);
    assert!(!w.vm.now().favourite);
    assert!(!hearted(&page), "the page follows the player");
}

#[test]
fn a_track_the_server_marks_as_favourite_shows_its_heart_in_the_player() {
    let w = world();
    let mut request = request(3, 1, false);
    request.tracks[1].favourite = true;
    w.vm.play(request);
    w.settle();
    w.event(AudioEvent::Loaded {
        duration: Some(200.0),
    });
    w.event(AudioEvent::Playing);
    assert_eq!(w.now_id().as_deref(), Some("s1"));
    assert!(w.vm.now().favourite, "starred in the list, so starred here");
    // A song that is not a favourite shows none.
    w.send(PlayerIntent::Next);
    w.settle();
    assert!(!w.vm.now().favourite);
}

#[test]
fn starting_a_queue_remembers_its_context_for_the_start_grid_except_song_lists() {
    let w = world();
    let store = w.rig.core.active_store().expect("store");
    let from = |kind, id: &str, title: &str| PlayRequest {
        collection: CollectionRef::new(kind, id, title),
        ..request(2, 0, false)
    };
    w.vm.play(from(
        CollectionKind::Playlist,
        "favourites",
        "Lieblingssongs",
    ));
    w.vm.play(from(CollectionKind::Playlist, "mix:g:rock", "Rock"));
    w.vm.play(from(CollectionKind::Artist, "ar1", "Anna"));
    w.vm.play(from(CollectionKind::Playlist, "songs", "Songs"));
    w.vm.play(from(CollectionKind::Playlist, "search", "alpha"));
    let keys: Vec<String> = store.load_recent().iter().map(CollectionRef::key).collect();
    assert_eq!(
        keys,
        ["artist:ar1", "playlist:mix:g:rock", "playlist:favourites"]
    );
}

// ---- lyrics

const LRC: &str = "[00:02.00]one\n[00:05.00]two\n[00:09.00]three";

fn lyric_world() -> World {
    world_with(
        music()
            .with_lyrics("s0", Lyrics::parse_lrc(LRC))
            .with_lyrics("s1", Lyrics::parse_lrc("just words\n\nno times")),
    )
}

fn lyric_calls(w: &World, id: &str) -> usize {
    let line = format!("lyrics {id}");
    w.source.calls().iter().filter(|c| **c == line).count()
}

#[test]
fn synced_lyrics_load_for_the_running_song_and_the_line_moves_only_when_it_begins() {
    let w = lyric_world();
    assert_eq!(w.vm.lyrics().state, LyricsState::Missing);
    w.playing(3, 0);
    let part = w.vm.lyrics();
    assert_eq!(part.state, LyricsState::Synced);
    assert_eq!(part.track_id.as_deref(), Some("s0"));
    assert_eq!(part.current, None);
    let starts: Vec<u64> = part.lines.iter().map(|l| l.start_ms).collect();
    assert_eq!(starts, [2000, 5000, 9000]);
    // Nothing moves before 1.8 s (line start minus the 0.2 s lead): the very same part.
    w.advance(1.0);
    assert!(Arc::ptr_eq(&part, &w.vm.lyrics()));
    w.advance(0.7);
    assert!(Arc::ptr_eq(&part, &w.vm.lyrics()), "no churn between lines");
    let seen = w.vm.version();
    w.advance(0.2);
    assert_eq!(w.vm.lyrics().current, Some(0));
    assert!(w.vm.version() > seen, "the bell rang for the new line");
    // The timer goes on to the next line without any engine input.
    w.advance(3.0);
    assert_eq!(w.vm.lyrics().current, Some(1));
    w.advance(4.0);
    assert_eq!(w.vm.lyrics().current, Some(2));
    // A line later there is nothing left to wait for.
    let part = w.vm.lyrics();
    w.advance(30.0);
    assert!(Arc::ptr_eq(&part, &w.vm.lyrics()));
}

#[test]
fn the_current_line_follows_a_seek_and_a_tap_on_a_line_seeks_there() {
    let w = lyric_world();
    w.playing(3, 0);
    w.send(PlayerIntent::SeekToLyric(1));
    assert_eq!(w.engine.count("seek 5"), 1);
    w.event(AudioEvent::Position(5.0));
    assert_eq!(w.vm.lyrics().current, Some(1));
    // A seek back moves the line back.
    w.send(PlayerIntent::Seek(0.0));
    w.event(AudioEvent::Position(0.0));
    assert_eq!(w.vm.lyrics().current, None);
    // A line that is not there does nothing.
    w.send(PlayerIntent::SeekToLyric(9));
    assert_eq!(w.engine.count("seek 9"), 0);
}

#[test]
fn unsynced_text_is_plain_and_a_song_without_lyrics_is_missing() {
    let w = lyric_world();
    w.playing(3, 1);
    let part = w.vm.lyrics();
    assert_eq!(part.state, LyricsState::Plain);
    assert_eq!(part.current, None);
    assert_eq!(part.lines.len(), 3);
    assert!(part.lines.iter().all(|l| l.start_ms == 0));
    w.send(PlayerIntent::SeekToLyric(0));
    assert_eq!(
        w.engine.count("seek 0"),
        0,
        "a plain text has no times to seek to"
    );
    w.send(PlayerIntent::Next);
    w.event(AudioEvent::Loaded {
        duration: Some(200.0),
    });
    w.event(AudioEvent::Playing);
    assert_eq!(w.now_id().as_deref(), Some("s2"));
    assert_eq!(w.vm.lyrics().state, LyricsState::Missing);
}

#[test]
fn lyrics_are_fetched_once_per_song_and_come_from_the_cache_when_it_returns() {
    let w = lyric_world();
    w.playing(3, 0);
    assert_eq!(lyric_calls(&w, "s0"), 1);
    w.send(PlayerIntent::Next);
    w.event(AudioEvent::Loaded {
        duration: Some(200.0),
    });
    w.event(AudioEvent::Playing);
    assert_eq!(w.vm.lyrics().track_id.as_deref(), Some("s1"));
    // Back to the first song at once (position < 3 s): no second fetch.
    w.send(PlayerIntent::Previous);
    w.event(AudioEvent::Loaded {
        duration: Some(200.0),
    });
    w.event(AudioEvent::Playing);
    assert_eq!(w.now_id().as_deref(), Some("s0"));
    assert_eq!(w.vm.lyrics().state, LyricsState::Synced);
    assert_eq!(lyric_calls(&w, "s0"), 1);
}

#[test]
fn the_lyrics_of_the_next_song_are_fetched_while_this_one_plays_and_are_there_when_it_starts() {
    let w = lyric_world();
    w.playing(3, 0);
    // The running song and the next one were asked for, the one after that not yet.
    assert_eq!(lyric_calls(&w, "s0"), 1);
    assert_eq!(lyric_calls(&w, "s1"), 1);
    assert_eq!(lyric_calls(&w, "s2"), 0);
    w.send(PlayerIntent::Next);
    // At the very moment the song changes (before the audio engine reports anything) the text
    // is there, from the list, and no second call went out for it.
    assert_eq!(w.vm.lyrics().track_id.as_deref(), Some("s1"));
    assert_eq!(w.vm.lyrics().state, LyricsState::Plain);
    assert_eq!(lyric_calls(&w, "s1"), 1);
    // And the next one after it is fetched in turn, once the engine plays the new song.
    assert_eq!(lyric_calls(&w, "s2"), 0, "not before the sound");
    w.event(AudioEvent::Loaded {
        duration: Some(200.0),
    });
    w.event(AudioEvent::Playing);
    assert_eq!(lyric_calls(&w, "s2"), 1);
}

#[test]
fn nothing_is_fetched_ahead_with_the_lyrics_setting_off_or_for_the_last_song() {
    let w = lyric_world();
    w.rig
        .core
        .settings()
        .send(MusicSettingsIntent::SetLyrics(false));
    w.playing(3, 0);
    assert_eq!(lyric_calls(&w, "s0"), 0);
    assert_eq!(lyric_calls(&w, "s1"), 0);
    let w = lyric_world();
    w.playing(2, 1);
    assert_eq!(lyric_calls(&w, "s1"), 1);
    assert_eq!(lyric_calls(&w, "s2"), 0);
}

#[test]
fn the_lyrics_setting_switches_the_part_off_and_on() {
    let w = lyric_world();
    w.rig
        .core
        .settings()
        .send(MusicSettingsIntent::SetLyrics(false));
    w.playing(3, 0);
    assert_eq!(w.vm.lyrics().state, LyricsState::Disabled);
    assert!(w.vm.lyrics().lines.is_empty());
    assert_eq!(
        lyric_calls(&w, "s0"),
        0,
        "nothing is fetched while it is off"
    );
    w.rig
        .core
        .settings()
        .send(MusicSettingsIntent::SetLyrics(true));
    w.settle();
    assert_eq!(w.vm.lyrics().state, LyricsState::Synced);
    assert_eq!(lyric_calls(&w, "s0"), 1);
    w.rig
        .core
        .settings()
        .send(MusicSettingsIntent::SetLyrics(false));
    assert_eq!(w.vm.lyrics().state, LyricsState::Disabled);
}

#[test]
fn a_failed_fetch_shows_failed_and_a_retry_loads_again() {
    let w = lyric_world();
    w.source
        .fail_call("lyrics", Some(MusicError::Http { status: 500 }));
    w.playing(3, 0);
    assert_eq!(w.vm.lyrics().state, LyricsState::Failed);
    w.source.fail_call("lyrics", None);
    w.send(PlayerIntent::RetryLyrics);
    assert_eq!(w.vm.lyrics().state, LyricsState::Synced);
    assert_eq!(lyric_calls(&w, "s0"), 2);
    // Retry when nothing failed does nothing.
    w.send(PlayerIntent::RetryLyrics);
    assert_eq!(lyric_calls(&w, "s0"), 2);
}

#[test]
fn opening_the_lyrics_of_a_song_without_any_keeps_the_answer_for_a_moment() {
    let w = lyric_world();
    // The server alone decides: LrcLib cannot be reached here, and a "none" without it is never kept.
    w.rig
        .core
        .settings()
        .send(MusicSettingsIntent::SetLyricsOnline(false));
    w.playing(3, 2);
    assert_eq!(w.vm.lyrics().state, LyricsState::Missing);
    assert_eq!(lyric_calls(&w, "s2"), 1);
    // Opened at once: the answer is seconds old, the server is left alone, nothing flickers.
    let version = w.vm.version();
    w.send(PlayerIntent::RetryLyrics);
    assert_eq!(w.vm.lyrics().state, LyricsState::Missing);
    assert_eq!(lyric_calls(&w, "s2"), 1);
    assert_eq!(w.vm.version(), version);
}

const LRCLIB_ANSWER: &str = r#"{"id":1,"trackName":"Song","artistName":"Artist","albumName":"Album","duration":200.0,"instrumental":false,"plainLyrics":"eins\nzwei","syncedLyrics":"[00:02.00]eins\n[00:05.00]zwei"}"#;

fn lrclib_world(source: MockSource) -> World {
    let rig = Rig::new(MockTransport::new().route("/api/get", 200, LRCLIB_ANSWER));
    let source = sign_in_mock(&rig, source);
    let engine = Arc::new(FakeEngine::default());
    let clock = FakeClock::new();
    let vm = vm_for(&rig, &engine, &clock);
    World {
        rig,
        source,
        engine,
        clock,
        vm,
    }
}

fn lrclib_requests(w: &World) -> usize {
    w.rig
        .transport
        .requests()
        .iter()
        .filter(|r| r.url.host_str() == Some("lrclib.net"))
        .count()
}

#[test]
fn lrclib_gives_the_text_when_the_server_has_none_and_the_setting_decides() {
    // s2 has no lyrics on the server.
    let w = lrclib_world(music().with_lyrics("s0", Lyrics::parse_lrc(LRC)));
    w.playing(3, 2);
    let part = w.vm.lyrics();
    assert_eq!(part.state, LyricsState::Synced);
    assert_eq!(part.source, Some(LyricsOrigin::LrcLib));
    assert_eq!(lrclib_requests(&w), 1);
    assert_eq!(w.vm.lyrics_line_at(0), None);
    assert_eq!(w.vm.lyrics_line_at(1_800), Some(0));
    assert_eq!(w.vm.lyrics_line_at(5_000), Some(1));

    w.rig
        .core
        .settings()
        .send(MusicSettingsIntent::SetLyricsOnline(false));
    w.settle();
    assert_eq!(w.vm.lyrics().state, LyricsState::Missing);
    assert_eq!(w.vm.lyrics_line_at(5_000), None);
    assert_eq!(lrclib_requests(&w), 1);
    w.rig
        .core
        .settings()
        .send(MusicSettingsIntent::SetLyricsOnline(true));
    w.settle();
    assert_eq!(w.vm.lyrics().state, LyricsState::Synced);
    assert_eq!(lrclib_requests(&w), 2);
}

#[test]
fn text_from_the_server_never_asks_lrclib() {
    // Every song of the queue has server text: the next ones are fetched ahead of time too.
    let w = lrclib_world(
        music()
            .with_lyrics("s0", Lyrics::parse_lrc(LRC))
            .with_lyrics("s1", Lyrics::parse_lrc(LRC))
            .with_lyrics("s2", Lyrics::parse_lrc(LRC)),
    );
    w.playing(3, 0);
    let part = w.vm.lyrics();
    assert_eq!(part.state, LyricsState::Synced);
    assert_eq!(part.source, Some(LyricsOrigin::Server));
    assert_eq!(lrclib_requests(&w), 0);
}

// ---- queue edits

fn row_entries(w: &World) -> Vec<u64> {
    w.vm.queue().rows.iter().map(|r| r.entry).collect()
}

fn row_ids(w: &World) -> Vec<String> {
    ids(w)
}

#[test]
fn a_row_moves_among_the_upcoming_ones_and_the_running_song_stays() {
    let w = world();
    w.playing(6, 1);
    assert_eq!(row_ids(&w), ["s0", "s1", "s2", "s3", "s4", "s5"]);
    let before = w.vm.queue().rows[1].entry;
    w.send(PlayerIntent::MoveInQueue { from: 4, to: 2 });
    assert_eq!(row_ids(&w), ["s0", "s1", "s4", "s2", "s3", "s5"]);
    assert_eq!(w.vm.queue().current, Some(1));
    assert_eq!(w.vm.queue().rows[1].entry, before);
    assert_eq!(w.now_id().as_deref(), Some("s1"));
    // To the end, and an index beyond the end holds at the end.
    w.send(PlayerIntent::MoveInQueue { from: 2, to: 5 });
    assert_eq!(row_ids(&w), ["s0", "s1", "s2", "s3", "s5", "s4"]);
    w.send(PlayerIntent::MoveInQueue { from: 2, to: 99 });
    assert_eq!(row_ids(&w), ["s0", "s1", "s3", "s5", "s4", "s2"]);
    // Before the running row is held right behind it.
    w.send(PlayerIntent::MoveInQueue { from: 5, to: 0 });
    assert_eq!(row_ids(&w), ["s0", "s1", "s2", "s3", "s5", "s4"]);
    // The running row and played rows do not move, and no row moves out of range.
    w.send(PlayerIntent::MoveInQueue { from: 1, to: 4 });
    w.send(PlayerIntent::MoveInQueue { from: 0, to: 4 });
    w.send(PlayerIntent::MoveInQueue { from: 40, to: 2 });
    assert_eq!(row_ids(&w), ["s0", "s1", "s2", "s3", "s5", "s4"]);
    // The next song is the one that now stands next.
    assert_eq!(w.vm.queue().rows[2].place, RowPlace::Upcoming);
    assert_eq!(w.engine.preloads().last().map(String::as_str), Some("s2"));
}

#[test]
fn a_move_keeps_the_running_song_and_the_shuffle_order() {
    let w = world();
    w.playing(8, 2);
    w.send(PlayerIntent::SetShuffle(true));
    let shuffled = row_ids(&w);
    assert_eq!(shuffled[2], "s2");
    assert_eq!(&shuffled[..3], ["s0", "s1", "s2"]);
    w.send(PlayerIntent::MoveInQueue { from: 6, to: 3 });
    let moved = row_ids(&w);
    let mut expected = shuffled.clone();
    let row = expected.remove(6);
    expected.insert(3, row);
    assert_eq!(moved, expected);
    assert_eq!(w.now_id().as_deref(), Some("s2"));
    assert_eq!(w.vm.queue().current, Some(2));
    assert!(w.vm.queue().shuffle);
    // Shuffle off: the running song plays on and the original order is back.
    w.send(PlayerIntent::SetShuffle(false));
    assert_eq!(
        row_ids(&w),
        ["s0", "s1", "s2", "s3", "s4", "s5", "s6", "s7"]
    );
    assert_eq!(w.now_id().as_deref(), Some("s2"));
}

#[test]
fn a_move_without_shuffle_survives_shuffle_on_and_off() {
    let w = world();
    w.playing(5, 0);
    w.send(PlayerIntent::MoveInQueue { from: 4, to: 1 });
    assert_eq!(row_ids(&w), ["s0", "s4", "s1", "s2", "s3"]);
    w.send(PlayerIntent::SetShuffle(true));
    w.send(PlayerIntent::SetShuffle(false));
    assert_eq!(row_ids(&w), ["s0", "s4", "s1", "s2", "s3"]);
}

#[test]
fn a_removed_song_comes_back_where_it_stood_with_its_entry() {
    let w = world();
    w.playing(5, 2);
    assert_eq!(w.vm.queue().undo_title, None);
    let entries: Vec<u64> = w.vm.queue().rows.iter().map(|r| r.entry).collect();
    // An upcoming one.
    w.send(PlayerIntent::RemoveFromQueue(entries[3]));
    assert_eq!(row_ids(&w), ["s0", "s1", "s2", "s4"]);
    assert_eq!(w.vm.queue().undo_title.as_deref(), Some("Song s3"));
    w.send(PlayerIntent::RestoreRemoved);
    assert_eq!(row_ids(&w), ["s0", "s1", "s2", "s3", "s4"]);
    assert_eq!(w.vm.queue().rows[3].entry, entries[3]);
    assert_eq!(w.vm.queue().undo_title, None);
    // A played one: the running song keeps its place in the list.
    w.send(PlayerIntent::RemoveFromQueue(entries[0]));
    assert_eq!(w.vm.queue().current, Some(1));
    w.send(PlayerIntent::RestoreRemoved);
    assert_eq!(row_ids(&w), ["s0", "s1", "s2", "s3", "s4"]);
    assert_eq!(w.vm.queue().current, Some(2));
    assert_eq!(w.now_id().as_deref(), Some("s2"));
    // The running row is not removable: nothing to undo.
    w.send(PlayerIntent::RemoveFromQueue(entries[2]));
    assert_eq!(w.vm.queue().undo_title, None);
    assert_eq!(row_ids(&w).len(), 5);
    // A restore without a removal does nothing; a dismiss ends the offer.
    w.send(PlayerIntent::RestoreRemoved);
    assert_eq!(row_ids(&w).len(), 5);
    w.send(PlayerIntent::RemoveFromQueue(entries[4]));
    assert!(w.vm.queue().undo_title.is_some());
    w.send(PlayerIntent::DismissUndo);
    assert_eq!(w.vm.queue().undo_title, None);
    w.send(PlayerIntent::RestoreRemoved);
    assert_eq!(row_ids(&w).len(), 4);
}

#[test]
fn a_cleared_queue_comes_back_whole_with_one_undo() {
    let w = world();
    w.playing(5, 1);
    let entries: Vec<u64> = w.vm.queue().rows.iter().map(|r| r.entry).collect();
    // An older removal is no longer what the undo brings back.
    w.send(PlayerIntent::RemoveFromQueue(entries[4]));
    assert_eq!(w.vm.queue().undo_count, 1);
    w.send(PlayerIntent::RestoreRemoved);
    assert_eq!(w.vm.queue().undo_count, 0);

    w.send(PlayerIntent::ClearUpcoming);
    assert_eq!(row_ids(&w), ["s0", "s1"]);
    assert_eq!(w.vm.queue().undo_count, 3);
    assert_eq!(w.vm.queue().undo_title.as_deref(), Some("Song s2"));
    w.send(PlayerIntent::RestoreRemoved);
    assert_eq!(row_ids(&w), ["s0", "s1", "s2", "s3", "s4"]);
    let back: Vec<u64> = w.vm.queue().rows.iter().map(|r| r.entry).collect();
    assert_eq!(back, entries);
    assert_eq!(w.vm.queue().rows[3].title, "Song s3");
    assert_eq!(w.now_id().as_deref(), Some("s1"));
    assert_eq!(w.vm.queue().undo_count, 0);
    assert_eq!(w.vm.queue().undo_title, None);

    // Dismissed: it stays empty. Nothing upcoming: nothing to undo.
    w.send(PlayerIntent::ClearUpcoming);
    w.send(PlayerIntent::DismissUndo);
    w.send(PlayerIntent::RestoreRemoved);
    assert_eq!(row_ids(&w), ["s0", "s1"]);
    w.send(PlayerIntent::ClearUpcoming);
    assert_eq!(w.vm.queue().undo_count, 0);
}

#[test]
fn songs_removed_one_after_another_come_back_together() {
    let w = world();
    w.playing(7, 1);
    let entries = row_entries(&w);
    // Two neighbours from the front, one further down, one that has played.
    for i in [2, 3, 5, 0] {
        w.send(PlayerIntent::RemoveFromQueue(entries[i]));
    }
    assert_eq!(row_ids(&w), ["s1", "s4", "s6"]);
    assert_eq!(w.vm.queue().undo_title.as_deref(), Some("Song s2"));
    assert_eq!(w.vm.queue().undo_count, 4);
    let version = w.vm.queue().version;
    w.send(PlayerIntent::RestoreRemoved);
    assert_eq!(row_entries(&w), entries);
    assert_eq!(w.vm.queue().version, version + 1, "in one go");
    assert_eq!(w.vm.queue().current, Some(1));
    assert_eq!(w.now_id().as_deref(), Some("s1"));
    assert_eq!(w.vm.queue().undo_title, None);
    assert_eq!(w.vm.queue().undo_count, 0);

    // The same from the back to the front.
    for i in [6, 5, 4, 3] {
        w.send(PlayerIntent::RemoveFromQueue(entries[i]));
    }
    w.send(PlayerIntent::RestoreRemoved);
    assert_eq!(row_entries(&w), entries);

    // Once the offer is over it begins anew.
    w.send(PlayerIntent::RemoveFromQueue(entries[2]));
    w.send(PlayerIntent::DismissUndo);
    w.send(PlayerIntent::RemoveFromQueue(entries[4]));
    assert_eq!(w.vm.queue().undo_title.as_deref(), Some("Song s4"));
    assert_eq!(w.vm.queue().undo_count, 1);
    w.send(PlayerIntent::RestoreRemoved);
    assert_eq!(row_ids(&w), ["s0", "s1", "s3", "s4", "s5", "s6"]);
}

#[test]
fn removed_songs_come_back_after_a_move_and_after_the_song_changed() {
    let w = world();
    w.playing(6, 0);
    let entries = row_entries(&w);
    w.send(PlayerIntent::RemoveFromQueue(entries[2]));
    // s1 s3 s4 s5 -> s1 s5 s3 s4
    w.send(PlayerIntent::MoveInQueue { from: 4, to: 2 });
    w.send(PlayerIntent::RemoveFromQueue(entries[3]));
    assert_eq!(row_ids(&w), ["s0", "s1", "s5", "s4"]);
    assert_eq!(w.vm.queue().undo_count, 2);
    w.send(PlayerIntent::Next);
    w.send(PlayerIntent::Next);
    assert_eq!(w.now_id().as_deref(), Some("s5"));
    assert_eq!(w.vm.queue().undo_count, 2, "the next song keeps the offer");
    w.send(PlayerIntent::RestoreRemoved);
    // Each behind the song it stood behind, the running one plays on.
    assert_eq!(row_ids(&w), ["s0", "s1", "s2", "s5", "s3", "s4"]);
    assert_eq!(w.now_id().as_deref(), Some("s5"));
    assert_eq!(w.vm.queue().current, Some(3));
}

#[test]
fn single_removals_and_an_emptied_queue_come_back_together() {
    let w = world();
    w.playing(6, 1);
    let entries = row_entries(&w);
    w.send(PlayerIntent::RemoveFromQueue(entries[3]));
    w.send(PlayerIntent::ClearUpcoming);
    w.send(PlayerIntent::RemoveFromQueue(entries[0]));
    assert_eq!(row_ids(&w), ["s1"]);
    assert_eq!(w.vm.queue().undo_title.as_deref(), Some("Song s3"));
    assert_eq!(w.vm.queue().undo_count, 5);
    // Nothing comes any more: emptying again takes nothing from the offer.
    w.send(PlayerIntent::ClearUpcoming);
    assert_eq!(w.vm.queue().undo_count, 5);
    w.send(PlayerIntent::RestoreRemoved);
    assert_eq!(row_entries(&w), entries);
    assert_eq!(w.now_id().as_deref(), Some("s1"));
    assert_eq!(w.vm.queue().undo_count, 0);
}

#[test]
fn the_undo_ends_with_a_new_queue() {
    let w = world();
    w.playing(5, 0);
    let entries = row_entries(&w);
    w.send(PlayerIntent::RemoveFromQueue(entries[1]));
    w.send(PlayerIntent::RemoveFromQueue(entries[4]));
    w.vm.play(request(2, 0, false));
    w.settle();
    assert_eq!(w.vm.queue().undo_title, None);
    assert_eq!(w.vm.queue().undo_count, 0);
    w.send(PlayerIntent::RestoreRemoved);
    assert_eq!(row_ids(&w), ["s0", "s1"]);
}

#[test]
fn play_next_and_add_to_queue_put_songs_behind_the_running_one_or_at_the_end() {
    let w = world();
    w.playing(3, 0);
    w.vm.enqueue(vec![track(7)], true);
    w.vm.enqueue(vec![track(8), track(9)], false);
    w.settle();
    assert_eq!(row_ids(&w), ["s0", "s7", "s1", "s2", "s8", "s9"]);
    assert_eq!(w.vm.queue().rows[1].title, "Song s7");
    assert_eq!(w.vm.queue().current, Some(0));
}

// ---- crossfade and equalizer reach the engine

fn numbered(i: usize, album: &str, number: u32) -> Track {
    Track {
        album_id: Some(album.into()),
        track_number: Some(number),
        ..track(i)
    }
}

fn request_of(tracks: Vec<Track>) -> PlayRequest {
    PlayRequest {
        collection: CollectionRef::new(CollectionKind::Album, "a1", "Alpha"),
        tracks,
        start: 0,
        shuffle: false,
    }
}

/// The lines of the engine log that are about the fade or a preload, in order.
fn fade_log(w: &World) -> Vec<String> {
    w.engine
        .log()
        .into_iter()
        .filter(|l| l.starts_with("crossfade ") || l.starts_with("preload "))
        .map(|l| match l.strip_prefix("preload ") {
            Some(u) => format!("preload {}", u.rsplit('/').next().expect("id")),
            None => l,
        })
        .collect()
}

#[test]
fn the_engine_hears_the_fade_before_each_preload_and_the_next_album_track_stays_gapless() {
    let w = world();
    w.rig
        .core
        .settings()
        .send(MusicSettingsIntent::SetCrossfade(6));
    // s0 -> s1 are tracks 1 and 2 of one album; s1 -> s2 jumps to another album.
    w.vm.play(request_of(vec![
        numbered(0, "a1", 1),
        numbered(1, "a1", 2),
        numbered(2, "a2", 1),
    ]));
    w.settle();
    w.event(AudioEvent::Loaded {
        duration: Some(200.0),
    });
    w.event(AudioEvent::Playing);
    w.event(AudioEvent::AdvancedToPreloaded);
    let log = fade_log(&w);
    let last_two = &log[log.len() - 4..];
    assert_eq!(
        last_two,
        ["crossfade 0", "preload s1", "crossfade 6", "preload s2"],
        "the next track of the same album is gapless, another album fades: {log:?}"
    );
}

#[test]
fn without_track_numbers_a_fade_is_allowed_and_off_means_gapless() {
    let w = world();
    w.playing(2, 0);
    assert_eq!(
        fade_log(&w),
        ["crossfade 0", "preload s1"],
        "off by default"
    );
    w.rig
        .core
        .settings()
        .send(MusicSettingsIntent::SetCrossfade(4));
    // The change that is prepared gets the new length at once (no new preload needed).
    assert_eq!(fade_log(&w).last().map(String::as_str), Some("crossfade 4"));
    w.rig
        .core
        .settings()
        .send(MusicSettingsIntent::SetCrossfade(40));
    assert_eq!(
        fade_log(&w).last().map(String::as_str),
        Some("crossfade 12"),
        "at most 12 s"
    );
}

#[test]
fn the_equalizer_curve_reaches_the_engine_and_a_band_edit_makes_a_custom_curve() {
    let w = world();
    let eq_lines = |w: &World| -> Vec<String> {
        w.engine
            .log()
            .into_iter()
            .filter(|l| l.starts_with("eq "))
            .collect()
    };
    let settings = w.rig.core.settings();
    assert!(eq_lines(&w).is_empty(), "off needs no call");
    settings.send(MusicSettingsIntent::SetEqPreset(EqPreset::Bass));
    assert_eq!(
        eq_lines(&w),
        ["eq [6.0, 5.0, 4.0, 2.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0]"]
    );
    // Editing a band while a preset is on copies the preset into the custom curve.
    settings.send(MusicSettingsIntent::SetEqBand { band: 9, db: 3 });
    assert_eq!(settings.part().eq_preset, EqPreset::Custom);
    assert_eq!(
        eq_lines(&w).last().map(String::as_str),
        Some("eq [6.0, 5.0, 4.0, 2.0, 1.0, 0.0, 0.0, 0.0, 0.0, 3.0]")
    );
    settings.send(MusicSettingsIntent::SetEqPreset(EqPreset::Off));
    assert_eq!(
        eq_lines(&w).last().map(String::as_str),
        Some("eq [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]"),
        "off sends a flat curve, which the engine bypasses bit-exactly"
    );
    // The custom curve is kept for later.
    settings.send(MusicSettingsIntent::SetEqPreset(EqPreset::Custom));
    assert_eq!(settings.part().eq_gains()[9], 3.0);
    // A band out of range or a value out of range is held in range.
    settings.send(MusicSettingsIntent::SetEqBand { band: 2, db: 99 });
    settings.send(MusicSettingsIntent::SetEqBand { band: 10, db: 5 });
    assert_eq!(settings.part().eq_custom[2], 12);
}

#[test]
fn a_new_output_gets_the_sound_settings() {
    let w = world();
    let settings = w.rig.core.settings();
    settings.send(MusicSettingsIntent::SetEqPreset(EqPreset::Treble));
    settings.send(MusicSettingsIntent::SetCrossfade(5));
    let other = Arc::new(FakeEngine::default());
    w.vm.set_output(other.clone(), OutputTarget::ThisDevice);
    let log = other.log();
    assert!(
        log.iter()
            .any(|l| l == "eq [0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 2.0, 4.0, 5.0, 6.0]"),
        "{log:?}"
    );
    assert!(log.iter().any(|l| l == "crossfade 5"), "{log:?}");
}

// ---- queue and player edges

fn loaded(w: &World) {
    w.event(AudioEvent::Loaded {
        duration: Some(200.0),
    });
    w.event(AudioEvent::Playing);
}

#[test]
fn queue_intents_on_an_empty_player_change_nothing_and_do_not_panic() {
    let w = world();
    for intent in [
        PlayerIntent::Next,
        PlayerIntent::Previous,
        PlayerIntent::RemoveFromQueue(3),
        PlayerIntent::MoveInQueue { from: 0, to: 1 },
        PlayerIntent::PlayFromQueue(9),
        PlayerIntent::ClearUpcoming,
        PlayerIntent::RestoreRemoved,
        PlayerIntent::SetShuffle(true),
        PlayerIntent::CycleRepeat,
    ] {
        w.send(intent);
    }
    let queue = w.vm.queue();
    assert!(queue.rows.is_empty());
    assert_eq!(queue.current, None);
    assert_eq!(queue.undo_title, None);
    assert_eq!(w.now_id(), None);
    assert_eq!(w.engine.loads().len(), 0);
}

#[test]
fn next_on_the_last_song_without_repeat_and_previous_on_the_first_keep_the_place() {
    let w = world();
    w.playing(3, 2);
    w.send(PlayerIntent::Next);
    assert_eq!(w.vm.queue().current, Some(2));
    assert_eq!(w.now_id().as_deref(), Some("s2"));
    let w = world();
    w.playing(3, 0);
    w.send(PlayerIntent::Previous);
    assert_eq!(w.vm.queue().current, Some(0));
    assert_eq!(w.now_id().as_deref(), Some("s0"));
}

#[test]
fn repeat_one_replays_the_song_that_ended_and_repeat_all_wraps_to_the_first() {
    let w = world();
    w.playing(3, 2);
    w.send(PlayerIntent::SetRepeat(Repeat::One));
    w.event(AudioEvent::ItemEnded);
    assert_eq!(w.now_id().as_deref(), Some("s2"));
    assert_eq!(w.vm.queue().current, Some(2));
    assert_ne!(w.vm.now().state, PlayState::Ended);

    let w = world();
    w.playing(3, 2);
    w.send(PlayerIntent::SetRepeat(Repeat::All));
    w.event(AudioEvent::ItemEnded);
    assert_eq!(w.now_id().as_deref(), Some("s0"));
    assert_eq!(w.vm.queue().current, Some(0));
}

#[test]
fn removing_the_running_row_is_refused_and_the_song_plays_on() {
    let w = world();
    w.playing(3, 1);
    let running = w.vm.queue().rows[1].entry;
    w.send(PlayerIntent::RemoveFromQueue(running));
    assert_eq!(row_ids(&w), ["s0", "s1", "s2"]);
    assert_eq!(w.now_id().as_deref(), Some("s1"));
    assert_eq!(w.vm.queue().undo_title, None);
    // The only song of a queue: same.
    let w = world();
    w.playing(1, 0);
    let only = w.vm.queue().rows[0].entry;
    w.send(PlayerIntent::RemoveFromQueue(only));
    assert_eq!(row_ids(&w), ["s0"]);
}

#[test]
fn moving_the_last_row_to_the_end_and_the_first_upcoming_to_the_front_are_no_ops() {
    let w = world();
    w.playing(4, 0);
    w.send(PlayerIntent::MoveInQueue { from: 3, to: 3 });
    w.send(PlayerIntent::MoveInQueue { from: 1, to: 1 });
    w.send(PlayerIntent::MoveInQueue { from: 1, to: 0 });
    assert_eq!(row_ids(&w), ["s0", "s1", "s2", "s3"]);
    assert_eq!(w.vm.queue().current, Some(0));
    w.send(PlayerIntent::MoveInQueue { from: 3, to: 1 });
    assert_eq!(row_ids(&w), ["s0", "s3", "s1", "s2"]);
}

#[test]
fn a_move_with_shuffle_on_at_the_last_row_keeps_the_running_song_and_all_songs() {
    let w = world();
    w.playing(5, 0);
    w.send(PlayerIntent::SetShuffle(true));
    let before = row_ids(&w);
    let last = before[4].clone();
    w.send(PlayerIntent::MoveInQueue { from: 4, to: 1 });
    let after = row_ids(&w);
    assert_eq!(after[1], last);
    assert_eq!(after[0], "s0");
    let mut a = after.clone();
    let mut b = before;
    a.sort();
    b.sort();
    assert_eq!(a, b);
    assert_eq!(w.now_id().as_deref(), Some("s0"));
}

#[test]
fn the_queue_after_a_new_play_request_ignores_the_entries_of_the_old_one() {
    let w = world();
    w.playing(4, 0);
    let old: Vec<u64> = w.vm.queue().rows.iter().map(|r| r.entry).collect();
    w.vm.play(request(3, 1, false));
    w.settle();
    loaded(&w);
    for e in &old {
        w.send(PlayerIntent::RemoveFromQueue(*e));
        w.send(PlayerIntent::PlayFromQueue(*e));
    }
    assert_eq!(row_ids(&w), ["s0", "s1", "s2"]);
    assert_eq!(w.now_id().as_deref(), Some("s1"));
}

#[test]
fn clearing_the_upcoming_on_the_last_song_leaves_it_and_next_does_nothing() {
    let w = world();
    w.playing(3, 2);
    w.send(PlayerIntent::ClearUpcoming);
    assert_eq!(row_ids(&w), ["s0", "s1", "s2"]);
    w.send(PlayerIntent::Next);
    assert_eq!(w.now_id().as_deref(), Some("s2"));
    let w = world();
    w.playing(3, 0);
    w.send(PlayerIntent::ClearUpcoming);
    assert_eq!(row_ids(&w), ["s0"]);
    w.send(PlayerIntent::Next);
    assert_eq!(w.now_id().as_deref(), Some("s0"));
}

// ---- quality

#[test]
fn the_next_song_comes_in_the_quality_of_the_network_of_now() {
    let w = world();
    let settings = w.rig.core.settings();
    settings.send(MusicSettingsIntent::SetQualityCellular(128));
    w.playing(3, 0);
    let next = |w: &World| w.engine.preloads().last().cloned();
    assert_eq!(w.engine.loads(), vec![("s0".to_owned(), 0.0)]);
    assert_eq!(next(&w).as_deref(), Some("s1"), "Wi-Fi: the original");
    w.send(PlayerIntent::NetworkChanged(Connection::Cellular));
    for _ in 0..6 {
        w.advance(1.0);
    }
    assert_eq!(next(&w).as_deref(), Some("s1?kbps=128"));
    // A new choice holds for the prepared song already.
    settings.send(MusicSettingsIntent::SetQualityCellular(320));
    w.settle();
    assert_eq!(next(&w).as_deref(), Some("s1?kbps=320"));
    w.send(PlayerIntent::NetworkChanged(Connection::Wifi));
    for _ in 0..6 {
        w.advance(1.0);
    }
    assert_eq!(next(&w).as_deref(), Some("s1"));
}

#[test]
fn a_song_asked_for_on_wifi_that_starts_on_a_mobile_network_comes_in_its_quality() {
    let w = world();
    w.rig
        .core
        .settings()
        .send(MusicSettingsIntent::SetQualityCellular(192));
    w.vm.play(request(1, 0, false));
    // The address is not there yet when the line changes.
    w.vm.send(PlayerIntent::NetworkChanged(Connection::Cellular));
    w.settle();
    assert_eq!(w.engine.loads(), vec![("s0?kbps=192".to_owned(), 0.0)]);
}

// ---- the menu of the running song

/// A server with six songs of one genre, so each has songs like it.
fn mixable() -> MockSource {
    music().with_tracks((0..6).map(genre_track).collect())
}

fn genre_track(i: usize) -> Track {
    Track {
        genre: Some("Pop".into()),
        ..track(i)
    }
}

/// Plays s0 to s2 from `start` and brings the first one to sound.
fn play_mixable(w: &World, start: usize) {
    w.vm.play(PlayRequest {
        tracks: (0..3).map(genre_track).collect(),
        ..request(3, start, false)
    });
    w.settle();
    w.event(AudioEvent::Loaded {
        duration: Some(200.0),
    });
    w.event(AudioEvent::Playing);
}

#[test]
fn a_mix_of_the_running_song_replaces_what_comes_after_it_and_does_not_restart_it() {
    let w = world_with(mixable());
    play_mixable(&w, 1);
    let loads = loaded_urls(&w).len();
    w.vm.send(PlayerIntent::SongMix);
    assert_eq!(
        ids(&w),
        ["s0", "s1", "s2"],
        "nothing moves before the answer"
    );
    w.settle();
    assert_eq!(w.now_id().as_deref(), Some("s1"));
    assert!(w.vm.now().playing);
    assert_eq!(
        loaded_urls(&w).len(),
        loads,
        "the song was not loaded again"
    );
    assert_eq!(ids(&w), ["s0", "s1", "s0", "s2", "s3", "s4", "s5"]);
    let context = w.vm.now().context.clone().expect("the mix");
    assert_eq!((context.caption, context.reference), (None, None));
    assert!(context.title.ends_with("s1"), "{}", context.title);
}

#[test]
fn a_mix_goes_on_with_a_paused_song() {
    let w = world_with(mixable());
    play_mixable(&w, 0);
    w.send(PlayerIntent::Pause);
    w.send(PlayerIntent::SongMix);
    assert!(w.vm.now().playing);
    assert_eq!(w.now_id().as_deref(), Some("s0"));
}

#[test]
fn a_mix_that_does_not_come_says_so_and_a_late_one_is_dropped() {
    let w = world_with(mixable().without_song_mix());
    w.vm.set_locale(swiftly_l10n::Locale::parse("de"));
    play_mixable(&w, 0);
    w.send(PlayerIntent::SongMix);
    assert_eq!(ids(&w), ["s0", "s1", "s2"]);
    assert_eq!(
        w.vm.now().notice.as_deref(),
        Some("Zu diesem Song gibt es keinen Mix.")
    );

    let w = world_with(mixable());
    play_mixable(&w, 0);
    w.vm.send(PlayerIntent::SongMix);
    w.vm.send(PlayerIntent::Next);
    w.settle();
    assert_eq!(ids(&w), ["s0", "s1", "s2"], "the song it was for has ended");
}

#[test]
fn the_running_song_downloads_from_the_player_which_shows_where_that_stands() {
    use swiftly_music_vm::{
        DownloadCommand, DownloadState, SmartDownloadsIntent as I, SmartDownloadsVm,
    };
    let w = world();
    let host =
        SmartDownloadsVm::with_clock(w.rig.core.clone(), swiftly_l10n::Locale::parse("de"), now());
    host.send(I::SetFreeSpace(Some(1_000_000_000)));
    host.send(I::NetworkChanged {
        connection: Connection::Wifi,
        now: 0.0,
    });
    host.send(I::Refresh);
    host.send(I::FolderListed { files: Vec::new() });
    assert_eq!(w.vm.now().download, None, "nothing plays");
    w.playing(2, 0);
    assert_eq!(w.vm.now().download, Some(DownloadState::NotLoaded));
    w.send(PlayerIntent::Download);
    let transfer = host
        .take_commands()
        .iter()
        .find_map(|c| match c {
            DownloadCommand::Download { transfer, .. } => Some(*transfer),
            _ => None,
        })
        .expect("the song loads");
    assert!(matches!(
        w.vm.now().download,
        Some(DownloadState::Loading { .. })
    ));
    host.send(I::TransferFinished {
        transfer,
        size: 1_000,
    });
    assert_eq!(w.vm.now().download, Some(DownloadState::Loaded));
    w.send(PlayerIntent::RemoveDownload);
    assert_eq!(w.vm.now().download, Some(DownloadState::NotLoaded));
}

/// The library marks the song that plays, and the recent grid and list follow a play by themselves.
#[test]
fn the_library_and_the_start_page_follow_the_player() {
    use swiftly_music_vm::{
        LibraryCapsule, LibraryIntent, LibraryScreen, LibraryVm, StartIntent, StartVm,
    };
    let w = world();
    let sink: Arc<dyn PlaySink> = Arc::new(RecordingSink::default());
    let locale = || swiftly_l10n::Locale::parse("de");
    let library = LibraryVm::new(w.rig.core.clone(), locale(), Arc::clone(&sink));
    library.send(LibraryIntent::Load);
    w.settle();
    library.send(LibraryIntent::ToggleCapsule {
        capsule: LibraryCapsule::Songs,
    });
    w.settle();
    let start = StartVm::new(w.rig.core.clone(), locale(), now());
    start.send(StartIntent::Load);
    w.settle();
    let marked = || match &library.view().screen {
        LibraryScreen::Loaded { rows, .. } => rows
            .iter()
            .filter(|r| r.playing)
            .map(|r| r.id.clone())
            .collect::<Vec<_>>(),
        other => panic!("expected Loaded, got {other:?}"),
    };
    assert!(marked().is_empty());

    let song = |id: &str| Track {
        duration_secs: Some(200.0),
        ..Track::new(id, id)
    };
    w.vm.play(PlayRequest {
        collection: CollectionRef::new(CollectionKind::Album, "a3", "Gamma"),
        tracks: vec![song("t2"), song("t3")],
        start: 0,
        shuffle: false,
    });
    w.settle();
    assert_eq!(marked(), ["t2"]);
    assert_eq!(start.rails().grid[0].id, "album:a3");
    w.send(PlayerIntent::Next);
    assert_eq!(marked(), ["t3"]);
}

/// The server was slow and the user started something else: the tile does not take over.
#[test]
fn a_tile_that_still_waits_never_interrupts_a_newer_play() {
    use swiftly_music_vm::{CollectionAction, CollectionIntent, CollectionVm};
    let w = world();
    let tiles = CollectionVm::new(
        w.rig.core.clone(),
        swiftly_l10n::Locale::parse("de"),
        Arc::new(w.vm.clone()),
    );
    let tap = || {
        tiles.send(CollectionIntent::Run {
            reference: CollectionRef::new(CollectionKind::Album, "a1", "Alpha"),
            action: CollectionAction::Play,
        });
    };
    tap();
    w.playing(2, 0);
    assert_eq!(w.now_id().as_deref(), Some("s0"));
    assert!(tiles.view().busy.is_empty());
    // A song that ends meanwhile is no newer play.
    tap();
    w.event(AudioEvent::ItemEnded);
    assert_eq!(w.now_id().as_deref(), Some("t1"));
}

/// "Du hörst: Playlist Road trip": the kind, the name and what a tap opens.
#[test]
fn the_player_says_what_the_queue_was_started_from() {
    let w = world();
    w.vm.set_locale(swiftly_l10n::Locale::parse("de"));
    let from = |kind: CollectionKind, id: &str, title: &str| {
        w.vm.play(PlayRequest {
            collection: CollectionRef::new(kind, id, title),
            ..request(2, 0, false)
        });
        w.settle();
        w.vm.now().context.clone()
    };
    assert_eq!(w.vm.now().context, None);
    let context = from(CollectionKind::Playlist, "p1", "Road trip").expect("a playlist");
    assert_eq!(context.caption.as_deref(), Some("Playlist"));
    assert_eq!(context.title, "Road trip");
    assert_eq!(context.reference.expect("a page").key(), "playlist:p1");
    let context = from(CollectionKind::Playlist, "mix:g:pop", "Pop").expect("a genre mix");
    assert_eq!(context.caption.as_deref(), Some("Genre-Mix"));
    assert_eq!(from(CollectionKind::Playlist, "search", "Suche"), None);
    // A mix to one song has no page, so the recent grid does not offer one.
    let context = from(CollectionKind::Playlist, "mix:t:s1", "Mix zu Song s1").expect("a mix");
    assert_eq!((context.caption, context.reference), (None, None));
    let store = w.rig.core.active_store().expect("store");
    assert!(
        store
            .load_recent()
            .iter()
            .all(|r| !r.id.starts_with("mix:t:"))
    );
}

/// The badge names the file, or what the server makes of it on this line.
#[test]
fn the_player_names_the_quality_it_plays() {
    use swiftly_music::model::AudioFormat;
    let w = world();
    w.vm.set_locale(swiftly_l10n::Locale::parse("de"));
    let song = |id: &str, format: Option<AudioFormat>| Track {
        format,
        duration_secs: Some(200.0),
        ..Track::new(id, id)
    };
    let flac = AudioFormat {
        codec: Some("flac".into()),
        bit_depth: Some(24),
        sample_rate_hz: Some(44_100),
        ..AudioFormat::default()
    };
    w.vm.play(PlayRequest {
        tracks: vec![song("s0", Some(flac)), song("s1", None)],
        ..request(2, 0, false)
    });
    w.settle();
    assert_eq!(w.vm.now().quality.as_deref(), Some("FLAC 24/44,1"));
    w.vm.set_locale(swiftly_l10n::Locale::parse("en"));
    w.send(PlayerIntent::Pause);
    assert_eq!(w.vm.now().quality.as_deref(), Some("FLAC 24/44.1"));
    w.send(PlayerIntent::Next);
    assert_eq!(w.vm.now().quality, None, "the server names no format");
}

// ---- how often the player speaks

/// Which parts rang since `seen`: `[now, queue, lyrics, sleep]` as 0 or 1, and the new version.
fn rung(w: &World, seen: &mut u64) -> [u32; 4] {
    if w.vm.version() == *seen {
        return [0; 4];
    }
    let change = futures_executor::block_on(w.vm.changed(*seen));
    *seen = change.version;
    [1, 2, 4, 8].map(|bit| u32::from(change.parts & bit != 0))
}

fn add(sum: &mut [u32; 4], more: [u32; 4]) {
    for (s, m) in sum.iter_mut().zip(more) {
        *s += m;
    }
}

/// The reports of a real engine waver by some milliseconds around the clock.
const WAVER: [f64; 8] = [0.004, -0.011, 0.017, -0.006, 0.013, -0.019, 0.002, 0.009];

/// Plays on for `seconds` from `from`, a report every half second.
fn plays_on(w: &World, from: f64, seconds: u32, seen: &mut u64) -> [u32; 4] {
    let mut sum = [0; 4];
    for i in 1..=seconds * 2 {
        w.advance(0.5);
        add(&mut sum, rung(w, seen));
        let waver = WAVER[i as usize % WAVER.len()];
        w.event(AudioEvent::Position(from + f64::from(i) * 0.5 + waver));
        add(&mut sum, rung(w, seen));
    }
    sum
}

#[test]
fn a_minute_of_music_rings_no_screen() {
    let w = world();
    w.playing(3, 0);
    let mut seen = w.vm.version();
    let sum = plays_on(&w, 0.0, 60, &mut seen);
    println!("MEASURE a minute of music: now, queue, lyrics, sleep = {sum:?}");
    assert_eq!(sum, [0; 4]);
    // The bar still tells the truth.
    let a = w.vm.now().anchor;
    let shown = a.pos + a.rate * (w.vm.mono_now() - a.mono_at);
    assert!((shown - 60.0).abs() < 0.05, "{shown}");
}

#[test]
fn a_clock_that_drifts_away_is_put_right_before_anyone_sees_it() {
    let w = world();
    w.playing(3, 0);
    let seen = w.vm.version();
    // The sound runs one percent slow: after a minute it is 0.6 s behind.
    for i in 1..=120 {
        w.advance(0.5);
        let at = f64::from(i) * 0.5 * 0.99;
        w.event(AudioEvent::Position(at));
        let a = w.vm.now().anchor;
        let shown = a.pos + a.rate * (w.vm.mono_now() - a.mono_at);
        assert!((shown - at).abs() < 0.07, "{shown} instead of {at}");
    }
    assert!(w.vm.version() > seen, "the line was drawn anew");
}

#[test]
fn a_sung_line_moves_one_number_and_not_the_text() {
    let w = lyric_world();
    w.playing(3, 0);
    let part = w.vm.lyrics();
    let mut seen = w.vm.version();
    let sum = plays_on(&w, 0.0, 12, &mut seen);
    println!("MEASURE three lines: now, queue, lyrics, sleep = {sum:?}");
    assert_eq!(sum, [0, 0, 3, 0]);
    let later = w.vm.lyrics();
    assert_eq!(later.current, Some(2));
    assert_eq!(later.text, part.text, "the screen keeps its lines");
    // Another song is another text.
    w.send(PlayerIntent::Next);
    assert_ne!(w.vm.lyrics().text, part.text);
}

#[test]
fn a_song_change_moves_the_place_and_keeps_the_rows() {
    let w = world();
    w.playing(200, 0);
    let before = w.vm.queue();
    let mut seen = w.vm.version();
    let mut sum = [0; 4];
    w.event(AudioEvent::AdvancedToPreloaded);
    add(&mut sum, rung(&w, &mut seen));
    w.event(AudioEvent::Playing);
    add(&mut sum, rung(&w, &mut seen));
    println!("MEASURE the next song: now, queue, lyrics, sleep = {sum:?}");
    let after = w.vm.queue();
    assert_eq!(after.current, Some(1));
    assert_eq!(after.version, before.version, "the rows still hold");
    let taken_over = after
        .rows
        .iter()
        .zip(&before.rows)
        .filter(|(a, b)| Arc::ptr_eq(a, b))
        .count();
    assert_eq!(taken_over, 198, "two rows changed their place");
    assert_eq!(after.rows[0].place, RowPlace::Played);
    assert_eq!(after.rows[1].place, RowPlace::Current);
    // A heart is no news for the queue.
    w.send(PlayerIntent::ToggleFavourite);
    assert!(Arc::ptr_eq(&after, &w.vm.queue()));
    // A row that goes is.
    let entry = after.rows[5].entry;
    w.send(PlayerIntent::RemoveFromQueue(entry));
    assert_ne!(w.vm.queue().version, after.version);
    assert_eq!(w.vm.queue().rows.len(), 199);
}

#[test]
fn a_running_song_that_loads_rings_by_steps_and_not_by_packets() {
    use swiftly_music_vm::{DownloadCommand, SmartDownloadsIntent as I, SmartDownloadsVm};
    let w = world();
    let host =
        SmartDownloadsVm::with_clock(w.rig.core.clone(), swiftly_l10n::Locale::parse("de"), now());
    host.send(I::SetFreeSpace(Some(1_000_000_000)));
    host.send(I::NetworkChanged {
        connection: Connection::Wifi,
        now: 0.0,
    });
    host.send(I::Refresh);
    host.send(I::FolderListed { files: Vec::new() });
    w.playing(2, 0);
    w.send(PlayerIntent::Download);
    let transfer = host
        .take_commands()
        .iter()
        .find_map(|c| match c {
            DownloadCommand::Download { transfer, .. } => Some(*transfer),
            _ => None,
        })
        .expect("the song loads");
    let mut seen = w.vm.version();
    let mut sum = [0; 4];
    for packet in 1..=1_000 {
        host.send(I::TransferProgress {
            transfer,
            done: packet * 1_000,
            total: Some(1_000_000),
        });
        add(&mut sum, rung(&w, &mut seen));
    }
    println!("MEASURE 1000 packets: now, queue, lyrics, sleep = {sum:?}");
    // The first step also says how many there are.
    assert!((20..=21).contains(&sum[0]), "{sum:?}");
    assert_eq!(sum[1..], [0; 3]);
}

#[test]
fn the_song_details_are_stored_when_they_change_and_not_every_half_minute() {
    let w = world();
    w.playing(3, 0);
    w.advance(2.5);
    let account = w.source.account();
    let key = format!("musik.player.tracks.{}", account.key());
    assert!(w.rig.store.get_string(&key).is_some(), "stored once");
    w.rig.store.remove(&key).expect("remove");
    // The place is saved again and again; the details are the same.
    for i in 1..=80 {
        w.advance(0.5);
        w.event(AudioEvent::Position(2.5 + f64::from(i) * 0.5));
    }
    assert!(
        w.rig.store.get_string(&key).is_none(),
        "written for nothing"
    );
    let saved = w.rig.core.active_store().expect("store").load_queue();
    assert!(saved.expect("saved").position_secs > 25.0);
    // A heart belongs to the details.
    w.send(PlayerIntent::ToggleFavourite);
    w.advance(31.0);
    w.event(AudioEvent::Position(73.5));
    let stored = w.rig.store.get_string(&key).expect("stored again");
    assert!(stored.contains("true"), "{stored}");
}

/// About what one row weighs on its way to the app.
fn row_bytes(row: &swiftly_music_vm::QueueRow) -> usize {
    let text = |s: &Option<String>| s.as_ref().map_or(0, String::len) + 5;
    let cover = row
        .cover
        .as_ref()
        .map_or(0, |c| text(&c.px300) + text(&c.px600) + text(&c.px1000));
    row.track_id.len() + row.title.len() + text(&row.artist) + text(&row.album) + cover + 40
}

/// Not a check but a yardstick: what a tap costs the thread it comes from, with a long queue.
#[test]
#[ignore = "a measurement, run by hand in release"]
fn measure_the_cost_of_a_tap() {
    use std::time::Instant;
    for n in [20, 200, 1_000, 5_000] {
        let w = world();
        let request = request(n, 0, false);
        let t = Instant::now();
        w.vm.play(request);
        let play = t.elapsed();
        w.settle();
        w.event(AudioEvent::Loaded {
            duration: Some(200.0),
        });
        w.event(AudioEvent::Playing);
        let time = |f: &dyn Fn()| {
            let t = Instant::now();
            f();
            t.elapsed()
        };
        let next = time(&|| w.vm.send(PlayerIntent::Next));
        let pause = time(&|| w.vm.send(PlayerIntent::Pause));
        let shuffle = time(&|| w.vm.send(PlayerIntent::SetShuffle(true)));
        w.settle();
        w.event(AudioEvent::Playing);
        let report = time(&|| w.vm.engine_event(AudioEvent::Position(1.0)));
        w.clock.advance(Duration::from_secs(3));
        let save = time(&|| w.settle());
        let queue = w.vm.queue();
        let bytes: usize = queue.rows.iter().map(|r| row_bytes(r)).sum();
        let copy = time(&|| {
            std::hint::black_box(
                queue
                    .rows
                    .iter()
                    .map(|r| swiftly_music_vm::QueueRow::clone(r))
                    .collect::<Vec<_>>(),
            );
        });
        println!("MEASURE queue {n}: {bytes} bytes of text and numbers, copied out in {copy:?}");
        println!(
            "MEASURE queue {n}: play {play:?}, next {next:?}, pause {pause:?}, shuffle {shuffle:?}, report {report:?}, save {save:?}"
        );
    }
}

/// A file this device cannot decode is asked for once more, converted by the server.
#[test]
fn a_song_that_cannot_be_decoded_plays_converted_before_it_is_skipped() {
    let ids = |w: &World| -> Vec<String> { w.engine.loads().into_iter().map(|l| l.0).collect() };
    let w = world_with(music().with_conversion());
    w.vm.play(request(3, 0, false));
    w.settle();
    w.event(AudioEvent::Failed(FailKind::Decode));
    assert_eq!(ids(&w), ["s0", "s0?kbps=320"]);
    assert_eq!(w.now_id().as_deref(), Some("s0"));
    w.event(AudioEvent::Failed(FailKind::Decode));
    assert_eq!(ids(&w).last().map(String::as_str), Some("s1"));

    // Any other failure is not about the format.
    let w = world_with(music().with_conversion());
    w.vm.play(request(3, 0, false));
    w.settle();
    w.event(AudioEvent::Failed(FailKind::NotFound));
    assert_eq!(ids(&w), ["s0", "s1"]);
}

/// A downloaded original this device cannot decode: with a line the server converts it, without one
/// the next song on the device plays.
#[test]
fn a_downloaded_song_that_cannot_be_decoded_plays_converted_with_a_line_only() {
    let w = world_with(music().with_conversion());
    on_the_device(&w, &[0, 2]);
    w.send(PlayerIntent::NetworkChanged(Connection::Wifi));
    w.vm.play(request(3, 0, false));
    w.settle();
    w.event(AudioEvent::Failed(FailKind::Decode));
    let urls = loaded_urls(&w);
    assert_eq!(urls.len(), 2, "{urls:?}");
    assert!(urls[0].starts_with("file://"), "{urls:?}");
    assert!(!urls[1].starts_with("file://"), "{urls:?}");
    assert!(urls[1].ends_with("s0?kbps=320"), "{urls:?}");
    assert_eq!(w.now_id().as_deref(), Some("s0"));

    let w = world_with(music().with_conversion());
    on_the_device(&w, &[0, 2]);
    w.send(PlayerIntent::NetworkChanged(Connection::None));
    w.vm.play(request(3, 0, false));
    w.settle();
    w.event(AudioEvent::Failed(FailKind::Decode));
    w.settle();
    assert_eq!(w.now_id().as_deref(), Some("s2"));
    let urls = loaded_urls(&w);
    assert!(urls.iter().all(|u| u.starts_with("file://")), "{urls:?}");
}

/// The player is made at launch, the first sign-in comes later: the first tap plays, also before the
/// host has told the player about the account, and the late word does not stop the song.
#[test]
fn the_first_song_after_the_first_sign_in_plays_before_the_host_tells_the_player() {
    for add_to_queue in [false, true] {
        let rig = Rig::new(MockTransport::new());
        let engine = Arc::new(FakeEngine::default());
        let clock = FakeClock::new();
        let vm = vm_for(&rig, &engine, &clock);
        let ask = request(3, 0, false);

        // Signed out there is nobody to ask for the song.
        vm.play(ask.clone());
        rig.spawner.poll_all();
        assert!(vm.queue().rows.is_empty());

        sign_in_mock(&rig, music());
        if add_to_queue {
            vm.enqueue(ask.tracks, false);
        } else {
            vm.play(ask);
        }
        rig.spawner.poll_all();
        assert_eq!(vm.queue().rows.len(), 3);
        assert_eq!(engine.loads(), [("s0".to_owned(), 0.0)]);

        vm.send(PlayerIntent::AccountChanged);
        rig.spawner.poll_all();
        assert_eq!(vm.queue().rows.len(), 3);
        assert_eq!(vm.now().track_id.as_deref(), Some("s0"));
    }
}

/// Opening the big player only reads what is there: no part is made again, no screen rings.
#[test]
fn opening_the_big_player_rings_no_screen() {
    let w = world();
    w.playing(200, 0);
    let (seen, asked) = (w.vm.version(), w.source.calls().len());
    let first = (w.vm.now(), w.vm.queue(), w.vm.lyrics(), w.vm.sleep());
    w.settle();
    let again = (w.vm.now(), w.vm.queue(), w.vm.lyrics(), w.vm.sleep());
    assert_eq!(w.vm.version(), seen);
    assert_eq!(w.source.calls().len(), asked, "nothing is asked for");
    assert!(Arc::ptr_eq(&first.0, &again.0));
    assert!(Arc::ptr_eq(&first.1, &again.1));
    assert!(Arc::ptr_eq(&first.2, &again.2));
    assert!(Arc::ptr_eq(&first.3, &again.3));
}

#[test]
fn a_listen_that_could_not_be_sent_stays_with_its_account_after_a_switch() {
    let w = world();
    let anna = w.rig.core.active_store().expect("store");
    w.source
        .fail_call("scrobble", Some(MusicError::Http { status: 502 }));
    w.playing(3, 0);
    for i in 1..=199 {
        w.advance(0.5);
        w.event(AudioEvent::Position(f64::from(i) * 0.5));
    }
    // The listen is on its way when the account changes.
    w.clock.advance(Duration::from_secs(1));
    w.vm.engine_event(AudioEvent::Position(100.5));
    let dynamic: Arc<dyn MusicSource> = ben_source();
    w.rig.core.adopt(ben_account(), dynamic);
    w.send(PlayerIntent::AccountChanged);
    let ben = w.rig.core.active_store().expect("store");
    assert!(
        ben.load_pending().is_empty(),
        "nothing of anna's goes to ben"
    );
    assert_eq!(anna.load_pending().entries().len(), 1);
}

#[test]
fn a_listen_heard_offline_is_not_kept_when_plays_are_not_reported() {
    let w = world();
    w.rig
        .core
        .settings()
        .send(MusicSettingsIntent::SetScrobble(false));
    on_the_device(&w, &[0, 1, 2]);
    w.send(PlayerIntent::NetworkChanged(Connection::None));
    w.playing(3, 0);
    for i in 1..=205 {
        w.advance(0.5);
        w.event(AudioEvent::Position(f64::from(i) * 0.5));
    }
    let store = w.rig.core.active_store().expect("store");
    assert!(store.load_pending().is_empty());
    w.send(PlayerIntent::NetworkChanged(Connection::Wifi));
    w.advance(5.5);
    assert!(w.source.scrobbles().is_empty());
}

#[test]
fn turning_the_reports_off_throws_away_what_still_waited_for_every_account() {
    let w = world();
    let anna = w.rig.core.active_store().expect("store");
    let dynamic: Arc<dyn MusicSource> = ben_source();
    w.rig.core.adopt(ben_account(), dynamic);
    w.send(PlayerIntent::AccountChanged);
    let ben = w.rig.core.active_store().expect("store");
    w.send(PlayerIntent::NetworkChanged(Connection::None));
    anna.remember_pending(kept("s7", 1000.0));
    ben.remember_pending(kept("s8", 1000.0));
    let settings = w.rig.core.settings();
    settings.send(MusicSettingsIntent::SetScrobble(false));
    w.settle();
    assert!(anna.load_pending().is_empty());
    assert!(ben.load_pending().is_empty());
}

// ---- volume, recent list

#[test]
fn the_volume_is_a_part_of_its_own_and_stays_while_muted() {
    use swiftly_music_vm::VolumePart;
    let w = world();
    w.playing(2, 0);
    assert_eq!(
        w.vm.volume(),
        VolumePart {
            volume: 1.0,
            muted: false
        }
    );
    let seen = w.vm.version();
    w.send(PlayerIntent::SetVolume(0.4));
    w.send(PlayerIntent::SetMuted(true));
    assert_eq!(
        w.vm.volume(),
        VolumePart {
            volume: 0.4,
            muted: true
        }
    );
    let change = futures_executor::block_on(w.vm.changed(seen));
    assert_eq!(change.parts, player_part::VOLUME, "and nothing else");
    // Over the end of the slider, and the same again, which rings nothing.
    w.send(PlayerIntent::SetVolume(7.0));
    let seen = w.vm.version();
    w.send(PlayerIntent::SetVolume(1.0));
    assert_eq!(w.vm.version(), seen);
    assert!((w.vm.volume().volume - 1.0).abs() < 1e-9);
}

/// The top songs and the mix of an artist start with the name alone.
#[test]
fn an_artist_played_without_a_picture_gets_one_in_the_recent_list() {
    use swiftly_music::model::Artist;
    let w = world_with(music().with_artists(vec![Artist {
        image: Some(ImageRef::new("photo")),
        ..Artist::new("ar1", "Anna")
    }]));
    let store = w.rig.core.active_store().expect("store");
    let kept = |id: &str| {
        let list = store.load_recent();
        let entry = list.into_iter().find(|r| r.id == id).expect("remembered");
        entry.image.map(|i| i.id)
    };
    let play = |id: &str| {
        w.vm.play(PlayRequest {
            collection: CollectionRef::new(CollectionKind::Artist, id, "Anna"),
            ..request(2, 0, false)
        });
        w.settle();
    };
    play("ar1");
    assert_eq!(kept("ar1").as_deref(), Some("photo"));
    // Known now: the next play keeps it without the server.
    w.source.fail_with(Some(MusicError::Http { status: 503 }));
    play("ar1");
    assert_eq!(kept("ar1").as_deref(), Some("photo"));
    // Without an answer the artist is remembered all the same.
    play("ar2");
    assert_eq!(kept("ar2"), None);
}

/// "Alles zufällig" draws more of the library at its end. Emptying what comes ends that, the undo
/// takes it up again.
#[test]
fn the_undo_of_a_cleared_library_queue_draws_from_the_library_again() {
    let w = world_with(music().with_tracks((0..8).map(track).collect()));
    w.source
        .fail_call("tracks", Some(MusicError::Http { status: 502 }));
    shuffle_everything(&w, 3);
    w.send(PlayerIntent::ClearUpcoming);
    w.source.fail_call("tracks", None);
    w.advance(20.0);
    assert_eq!(ids(&w).len(), 1, "whoever empties it wants no more");
    w.send(PlayerIntent::RestoreRemoved);
    for _ in 0..2 {
        w.send(PlayerIntent::Next);
        w.event(AudioEvent::Loaded {
            duration: Some(200.0),
        });
        w.event(AudioEvent::Playing);
        w.advance(20.0);
    }
    let mut all = ids(&w);
    all.sort();
    assert_eq!(all, ["s0", "s1", "s2", "s3", "s4", "s5", "s6", "s7"]);
}

#[test]
fn a_song_mix_leaves_nothing_to_undo() {
    let w = world_with(mixable());
    play_mixable(&w, 1);
    w.send(PlayerIntent::SongMix);
    let mixed = ids(&w);
    assert_eq!(mixed, ["s0", "s1", "s0", "s2", "s3", "s4", "s5"]);
    assert_eq!(w.vm.queue().undo_count, 0);
    assert_eq!(w.vm.queue().undo_title, None);
    w.send(PlayerIntent::RestoreRemoved);
    assert_eq!(ids(&w), mixed, "the old rest does not come between");
}

/// A play that knows only the name keeps the artists of the album, the line under its tile.
#[test]
fn an_album_played_again_by_name_keeps_its_artists_in_the_recent_list() {
    let w = world();
    let store = w.rig.core.active_store().expect("store");
    let known = CollectionRef {
        artists: vec!["Anna".into(), "Ben".into()],
        ..CollectionRef::new(CollectionKind::Album, "a1", "Alpha")
    };
    store.remember_recent(known.clone(), NOW - 1_000);
    w.vm.play(request(2, 0, false));
    w.settle();
    let list = store.load_recent();
    assert_eq!(list.len(), 1);
    assert!(list[0].time > Some(NOW - 1_000), "played again");
    assert_eq!(list[0].artists, known.artists);
}
