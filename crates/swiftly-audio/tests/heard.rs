//! What the listener hears, over an output that holds sound in front of its clock as the iPhone's does: changes are told
//! when they are heard, and a next song that changed at the last moment is the one that plays.

#![allow(clippy::expect_used, clippy::unwrap_used)]

mod common;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use common::*;
use swiftly_audio::{
    AudioEngine, AudioEvent, EngineConfig, PcmFormat, PcmReader, PcmSink, PullStatus, RustEngine,
    TransportFetcher,
};
use swiftly_net::ReqwestTransport;

const RATE: u32 = 44_100;
/// What the output holds in front of its clock.
const LEAD: f64 = 0.6;

#[derive(Debug, Clone, Copy)]
struct Block {
    epoch: u64,
    item: u64,
    start: u64,
    frames: usize,
    /// When its first sample is heard, if nothing stops the clock.
    at: Instant,
}

struct Clock {
    queued: f64,
    seen: Instant,
    playing: bool,
    epoch: u64,
}

impl Clock {
    fn run(&mut self) -> f64 {
        if self.playing {
            self.queued = (self.queued - self.seen.elapsed().as_secs_f64()).max(0.0);
        }
        self.seen = Instant::now();
        self.queued
    }
}

struct Speaker {
    clock: Arc<Mutex<Clock>>,
    blocks: Arc<Mutex<Vec<Block>>>,
    stop: Arc<AtomicBool>,
}

impl PcmSink for Speaker {
    fn start(&self, _format: PcmFormat, reader: PcmReader) {
        self.stop.store(false, Ordering::SeqCst);
        let (clock, blocks, stop) = (
            Arc::clone(&self.clock),
            Arc::clone(&self.blocks),
            Arc::clone(&self.stop),
        );
        std::thread::spawn(move || {
            while !stop.load(Ordering::SeqCst) {
                let mut c = clock.lock().unwrap();
                if c.run() < LEAD {
                    let block = reader.pull(1024);
                    if block.status == PullStatus::Data {
                        if block.track_epoch > c.epoch {
                            c.epoch = block.track_epoch;
                            c.queued = 0.0;
                        }
                        blocks.lock().unwrap().push(Block {
                            epoch: block.track_epoch,
                            item: block.item,
                            start: block.start_frame,
                            frames: block.frames(),
                            at: Instant::now() + Duration::from_secs_f64(c.queued),
                        });
                        c.queued += block.frames() as f64 / f64::from(block.format.rate);
                        continue;
                    }
                }
                drop(c);
                std::thread::sleep(Duration::from_millis(3));
            }
        });
    }
    fn stop(&self) {
        self.stop.store(true, Ordering::SeqCst);
        self.clock.lock().unwrap().queued = 0.0;
    }
    fn set_playing(&self, playing: bool) {
        let mut c = self.clock.lock().unwrap();
        c.run();
        c.playing = playing;
    }
    fn flush(&self) {
        self.clock.lock().unwrap().queued = 0.0;
    }
    fn buffered_seconds(&self) -> f64 {
        self.clock.lock().unwrap().run()
    }
}

struct Rig {
    _rt: tokio::runtime::Runtime,
    server: Server,
    engine: RustEngine,
    blocks: Arc<Mutex<Vec<Block>>>,
    rx: std::sync::mpsc::Receiver<AudioEvent>,
    seen: Vec<AudioEvent>,
}

impl Rig {
    fn new() -> Self {
        let rt = tokio::runtime::Runtime::new().expect("runtime");
        let transport = {
            let _g = rt.enter();
            Arc::new(ReqwestTransport::new().expect("transport"))
        };
        let fetcher = TransportFetcher::new(transport, rt.handle().clone(), vec![]);
        let blocks: Arc<Mutex<Vec<Block>>> = Arc::default();
        let sink = Speaker {
            clock: Arc::new(Mutex::new(Clock {
                queued: 0.0,
                seen: Instant::now(),
                playing: false,
                epoch: 0,
            })),
            blocks: Arc::clone(&blocks),
            stop: Arc::default(),
        };
        let (events, rx) = event_channel();
        let config = EngineConfig {
            position_interval: Duration::from_millis(100),
            ..EngineConfig::default()
        };
        Self {
            _rt: rt,
            server: Server::start(),
            engine: RustEngine::new(Arc::new(fetcher), Arc::new(sink), events, config),
            blocks,
            rx,
            seen: Vec::new(),
        }
    }

    fn song(&self, name: &str, tenths: u32) -> String {
        let ints = sine_ints(RATE, 1, 16, 440.0, 0, (RATE / 10 * tenths) as usize);
        self.server.put(name, wav_bytes(RATE, 1, 16, &ints))
    }

    fn wait(&mut self, event: AudioEvent) {
        wait_for(&self.rx, &mut self.seen, "the event", 20, |e| *e == event);
    }

    /// (item, frames) in the order they came out, of the newest epoch.
    fn items(&self) -> Vec<(u64, usize)> {
        let blocks = self.blocks.lock().unwrap();
        let newest = blocks.iter().map(|b| b.epoch).max().unwrap_or(0);
        let mut items: Vec<(u64, usize)> = Vec::new();
        for b in blocks.iter().filter(|b| b.epoch == newest) {
            match items.last_mut() {
                Some((item, frames)) if *item == b.item => *frames += b.frames,
                _ => items.push((b.item, b.frames)),
            }
        }
        items
    }

    fn changes(&self) -> usize {
        let told = |e: &&AudioEvent| **e == AudioEvent::AdvancedToPreloaded;
        self.seen.iter().filter(told).count()
    }
}

#[test]
fn the_same_song_again_after_its_end_sounds() {
    let mut r = Rig::new();
    let a = r.song("a.wav", 10);
    r.engine.load(&a, 0.0, 1.0);
    r.engine.play();
    let began = Instant::now();
    r.wait(AudioEvent::ItemEnded);
    assert!(
        began.elapsed() > Duration::from_millis(950),
        "the end is told once it is heard: {:?}",
        began.elapsed()
    );
    // What the player does for "repeat one", several rounds.
    for _ in 0..3 {
        r.engine.seek(0.0);
        r.engine.play();
        let began = Instant::now();
        r.wait(AudioEvent::ItemEnded);
        assert!(began.elapsed() > Duration::from_millis(950));
        assert_eq!(r.items(), [(1, RATE as usize)]);
    }
    let all: usize = r.blocks.lock().unwrap().iter().map(|b| b.frames).sum();
    assert_eq!(all, 4 * RATE as usize);
}

#[test]
fn a_change_by_itself_is_told_when_it_is_heard() {
    let mut r = Rig::new();
    let (a, b) = (r.song("a.wav", 20), r.song("b.wav", 20));
    r.engine.load(&a, 0.0, 1.0);
    r.engine.preload_next(&b, 1.0);
    r.engine.play();
    r.wait(AudioEvent::AdvancedToPreloaded);
    let now = Instant::now();
    let first = r
        .blocks
        .lock()
        .unwrap()
        .iter()
        .find(|b| b.item == 2)
        .copied()
        .unwrap();
    let off = now.saturating_duration_since(first.at) + first.at.saturating_duration_since(now);
    assert!(off < Duration::from_millis(200), "off by {off:?}");
    let places: Vec<f64> = r
        .seen
        .iter()
        .filter_map(|e| match e {
            AudioEvent::Position(p) => Some(*p),
            _ => None,
        })
        .collect();
    assert!(places.is_sorted(), "{places:?}");
    assert!(places.last().is_some_and(|p| *p > 1.7), "{places:?}");
}

#[test]
fn a_next_song_that_changes_in_the_last_seconds_is_the_one_that_plays() {
    let mut r = Rig::new();
    let (a, b, c) = (
        r.song("a.wav", 25),
        r.song("b.wav", 20),
        r.song("c.wav", 10),
    );
    r.engine.load(&a, 0.0, 1.0);
    r.engine.preload_next(&b, 1.0);
    r.engine.play();
    r.wait(AudioEvent::Playing);
    // Both lie in the ring by now.
    std::thread::sleep(Duration::from_millis(700));
    r.engine.clear_preload();
    r.engine.preload_next(&c, 1.0);
    r.wait(AudioEvent::ItemEnded);
    assert_eq!(
        r.items(),
        [(1, RATE as usize / 10 * 25), (3, RATE as usize)],
        "the whole first song, nothing of the old next one, then the new one"
    );
    assert_eq!(r.changes(), 1);
}

#[test]
fn without_a_next_song_any_more_the_running_one_plays_to_its_end_alone() {
    let mut r = Rig::new();
    let (a, b) = (r.song("a.wav", 25), r.song("b.wav", 20));
    r.engine.load(&a, 0.0, 1.0);
    r.engine.preload_next(&b, 1.0);
    r.engine.play();
    r.wait(AudioEvent::Playing);
    std::thread::sleep(Duration::from_millis(700));
    r.engine.clear_preload();
    r.wait(AudioEvent::ItemEnded);
    assert_eq!(r.items(), [(1, RATE as usize / 10 * 25)]);
    assert_eq!(r.changes(), 0);
}

#[test]
fn a_next_song_that_changes_in_the_last_moment_is_not_told_as_the_old_one() {
    let mut r = Rig::new();
    let (a, b, c) = (
        r.song("a.wav", 20),
        r.song("b.wav", 30),
        r.song("c.wav", 10),
    );
    r.engine.load(&a, 0.0, 1.0);
    r.engine.preload_next(&b, 1.0);
    r.engine.play();
    // The output has taken the first blocks of the old next song, nobody hears them yet.
    while !r.blocks.lock().unwrap().iter().any(|b| b.item == 2) {
        std::thread::sleep(Duration::from_millis(2));
    }
    r.engine.clear_preload();
    r.engine.preload_next(&c, 1.0);
    r.wait(AudioEvent::ItemEnded);
    let items = r.items();
    assert_eq!(items[0], (1, 2 * RATE as usize));
    assert_eq!(items.last(), Some(&(3, RATE as usize)));
    let old: usize = items.iter().filter(|(i, _)| *i == 2).map(|(_, n)| *n).sum();
    assert!(old < RATE as usize * 6 / 10, "{items:?}");
    assert_eq!(r.changes(), 1);
}

#[test]
fn a_fade_into_a_song_that_is_not_next_any_more_is_taken_back() {
    let mut r = Rig::new();
    let (a, b) = (r.song("a.wav", 40), r.song("b.wav", 40));
    r.engine.set_crossfade(1.0);
    r.engine.load(&a, 0.0, 1.0);
    r.engine.preload_next(&b, 1.0);
    r.engine.play();
    r.wait(AudioEvent::Playing);
    // The whole fade lies in the ring by now.
    std::thread::sleep(Duration::from_millis(1000));
    r.engine.clear_preload();
    r.wait(AudioEvent::ItemEnded);
    let items = r.items();
    assert_eq!(items.len(), 1, "{items:?}");
    let blocks = r.blocks.lock().unwrap();
    let last = blocks.last().unwrap();
    assert_eq!(last.item, 1);
    assert_eq!(
        last.start + last.frames as u64,
        4 * u64::from(RATE),
        "to its end"
    );
    assert!(
        items[0].1 > 5 * RATE as usize / 2,
        "from the place that was heard: {items:?}"
    );
    drop(blocks);
    assert_eq!(r.changes(), 0);
}

#[test]
fn a_crossfade_turned_off_in_the_last_seconds_lets_the_song_play_to_its_end() {
    let mut r = Rig::new();
    let (a, b) = (r.song("a.wav", 40), r.song("b.wav", 20));
    r.engine.set_crossfade(1.0);
    r.engine.load(&a, 0.0, 1.0);
    r.engine.preload_next(&b, 1.0);
    r.engine.play();
    r.wait(AudioEvent::Playing);
    // The whole fade lies in the ring by now.
    std::thread::sleep(Duration::from_millis(1000));
    r.engine.set_crossfade(0.0);
    r.wait(AudioEvent::ItemEnded);
    let items = r.items();
    assert_eq!(items.len(), 2, "{items:?}");
    let blocks = r.blocks.lock().unwrap();
    let last = blocks.iter().rfind(|b| b.item == 1).unwrap();
    assert_eq!(
        last.start + last.frames as u64,
        4 * u64::from(RATE),
        "to its end"
    );
    drop(blocks);
    assert_eq!(items[1].1, 2 * RATE as usize, "then the whole next one");
    assert_eq!(r.changes(), 1);
}
