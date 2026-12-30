//! A tunnel under a song: the song that plays is fetched whole (up to a cap) once it has been heard for a while,
//! a prepared one is not; what is there is heard to its end before the engine tells that the line is gone, and
//! the output stays open for the next try.

#![allow(clippy::expect_used, clippy::unwrap_used)]

mod common;

use std::collections::HashMap;
use std::io::{Read, Seek, SeekFrom};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use common::*;
use swiftly_audio::{
    AudioEngine, AudioEvent, EngineConfig, FailKind, FetchError, RangeBody, RangeFetcher,
    RangeSource, RustEngine, SourceConfig,
};

const RATE: usize = 44_100;
const KB: usize = 1024;
const TAIL: u64 = 64 * 1024;

/// One file under every address.
struct Line {
    data: Vec<u8>,
    /// No bytes from this offset on, by address; the last `TAIL` bytes of the file still come (opening a
    /// file looks for tags there).
    ends: Mutex<HashMap<String, u64>>,
    /// Where the bytes end the answer is held back, instead of a failure at once.
    silent: bool,
    /// Nothing at all any more.
    dead: AtomicBool,
    /// Address, start and number of the bytes that were sent.
    sent: Mutex<Vec<(String, u64, usize)>>,
}

impl Line {
    fn new(data: Vec<u8>) -> Self {
        Self {
            data,
            ends: Mutex::default(),
            silent: false,
            dead: AtomicBool::new(false),
            sent: Mutex::default(),
        }
    }
    fn end(self, url: &str, at: usize) -> Self {
        self.ends.lock().unwrap().insert(url.to_owned(), at as u64);
        self
    }
    fn sent(&self, url: &str) -> usize {
        let sent = self.sent.lock().unwrap();
        sent.iter().filter(|s| s.0 == url).map(|s| s.2).sum()
    }
    /// How many different bytes were sent (the end of a file may come twice).
    fn covered(&self, url: &str) -> usize {
        let sent = self.sent.lock().unwrap();
        let mut runs: Vec<(usize, usize)> = sent
            .iter()
            .filter(|s| s.0 == url)
            .map(|s| (s.1 as usize, s.1 as usize + s.2))
            .collect();
        runs.sort_unstable();
        let (mut end, mut sum) = (0, 0);
        for (a, b) in runs {
            sum += b.saturating_sub(a.max(end));
            end = end.max(b);
        }
        sum
    }
    fn requests(&self) -> usize {
        self.sent.lock().unwrap().len()
    }
}

impl RangeFetcher for Line {
    fn fetch(&self, url: &str, start: u64, len: u64) -> Result<RangeBody, FetchError> {
        let ended = || {
            self.ends
                .lock()
                .unwrap()
                .get(url)
                .is_some_and(|e| (*e..self.data.len() as u64 - TAIL).contains(&start))
        };
        while self.silent && ended() {
            std::thread::sleep(Duration::from_millis(10));
        }
        if self.dead.load(Ordering::SeqCst) || ended() {
            return Err(FetchError::unreachable());
        }
        let from = (start as usize).min(self.data.len());
        let to = (from + len as usize).min(self.data.len());
        let mut sent = self.sent.lock().unwrap();
        sent.push((url.to_owned(), start, to - from));
        Ok(RangeBody {
            data: self.data[from..to].to_vec(),
            total: Some(self.data.len() as u64),
        })
    }
}

fn song(seconds: usize) -> Vec<u8> {
    let mut x = 7u32;
    let noise: Vec<i32> = (0..RATE * 2 * seconds)
        .map(|_| {
            x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            i32::from((x >> 16) as i16 / 8)
        })
        .collect();
    wav_bytes(RATE as u32, 2, 16, &noise)
}

fn source() -> SourceConfig {
    SourceConfig {
        chunk: 32 * KB,
        first_chunk: 32 * KB,
        tail: 0,
        read_ahead: 64 * KB,
        attempts: 1,
        ..SourceConfig::default()
    }
}

fn until(what: &str, done: impl Fn() -> bool) {
    let end = Instant::now() + Duration::from_secs(10);
    while !done() {
        assert!(Instant::now() < end, "{what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

struct Rig {
    engine: RustEngine,
    line: Arc<Line>,
    sink: Arc<CaptureSink>,
    rx: Receiver<AudioEvent>,
    seen: Vec<AudioEvent>,
}

impl Rig {
    fn new(line: Line, config: EngineConfig, paced: bool) -> Self {
        let line = Arc::new(line);
        let sink = CaptureSink::new(512, paced);
        let (events, rx) = event_channel();
        let engine = RustEngine::new(
            Arc::clone(&line) as _,
            Arc::clone(&sink) as _,
            events,
            config,
        );
        Self {
            engine,
            line,
            sink,
            rx,
            seen: Vec::new(),
        }
    }
    fn wait(&mut self, event: AudioEvent) {
        wait_for(&self.rx, &mut self.seen, "the event", 20, |e| *e == event);
    }
    fn heard_frames(&self) -> usize {
        self.sink.cap.lock().unwrap().samples.len() / 2
    }
    fn failed(&self) -> bool {
        self.seen.iter().any(|e| matches!(e, AudioEvent::Failed(_)))
    }
}

#[test]
fn the_far_window_holds_the_cap_refills_in_bursts_and_gives_back_what_is_played() {
    let data: Vec<u8> = (0..4_000_000u32).map(|i| (i >> 5) as u8).collect();
    let line = Arc::new(Line::new(data.clone()));
    let config = SourceConfig {
        far_ahead: 1024 * KB,
        far_back: 128 * KB,
        ..source()
    };
    let (mut src, status) = RangeSource::open(Arc::clone(&line) as _, "x", config).expect("open");
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(line.sent("x"), 64 * KB, "nobody asked for more yet");
    status.fetch_far(true);
    until("the far window", || line.sent("x") >= 1024 * KB);
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(line.sent("x"), 1024 * KB, "not beyond the cap");
    // A little of it is played: the radio stays asleep.
    let mut got = vec![0; 128 * KB];
    src.read_exact(&mut got).expect("read");
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(line.sent("x"), 1024 * KB);
    // More than a quarter: full again.
    let mut more = vec![0; 160 * KB];
    src.read_exact(&mut more).expect("read");
    until("the refill", || line.sent("x") >= (1024 + 288) * KB);
    got.extend(more);
    src.read_to_end(&mut got).expect("all");
    assert!(got == data, "every byte once and in order");
    assert_eq!(line.sent("x"), data.len());
    // The start is not in memory any more.
    src.seek(SeekFrom::Start(0)).expect("seek");
    src.read_exact(&mut [0; 16]).expect("read");
    assert!(line.sent("x") > data.len());
}

#[test]
fn a_seek_goes_back_to_the_near_window_and_keeps_what_is_there() {
    let data: Vec<u8> = (0..4_000_000u32).map(|i| (i >> 5) as u8).collect();
    let line = Arc::new(Line::new(data.clone()));
    let config = SourceConfig {
        far_ahead: 1024 * KB,
        back_keep: 16 * KB,
        far_back: 256 * KB,
        ..source()
    };
    let (mut src, status) = RangeSource::open(Arc::clone(&line) as _, "x", config).expect("open");
    status.fetch_far(true);
    until("the far window", || line.sent("x") >= 1024 * KB);
    let mut played = vec![0; 200 * KB];
    src.read_exact(&mut played).expect("read");
    let before = line.requests();
    status.fetch_far(false);
    // Back and on inside what is there: no request.
    for place in [10 * KB, 150 * KB, 900 * KB] {
        src.seek(SeekFrom::Start(place as u64)).expect("seek");
        let mut got = vec![0; 8 * KB];
        src.read_exact(&mut got).expect("read");
        assert!(got == data[place..place + 8 * KB], "{place}");
    }
    assert_eq!(line.requests(), before);
}

#[test]
fn the_song_that_is_heard_comes_whole_and_outlives_the_line_the_prepared_one_stays_small() {
    let data = song(6);
    let whole = data.len();
    let config = EngineConfig {
        source: SourceConfig {
            far_after: 0.5,
            ..source()
        },
        ring_samples: RATE / 2,
        ..EngineConfig::default()
    };
    let mut r = Rig::new(Line::new(data), config, true);
    r.engine.load("a.wav", 0.0, 1.0);
    r.engine.preload_next("b.wav", 1.0);
    r.engine.play();
    until("a quarter second", || r.heard_frames() > RATE / 4);
    // Heard for a moment only: a skip now has cost little.
    assert!(
        r.line.covered("a.wav") < whole / 2,
        "{}",
        r.line.covered("a.wav")
    );
    until("the whole song", || r.line.covered("a.wav") == whole);
    assert!(r.heard_frames() < 3 * RATE, "{} frames", r.heard_frames());
    assert!(
        r.line.covered("b.wav") < whole / 4,
        "{}",
        r.line.covered("b.wav")
    );
    r.line.dead.store(true, Ordering::SeqCst);
    r.wait(AudioEvent::AdvancedToPreloaded);
    assert!(!r.failed(), "{:?}", r.seen);
    let first = r.sink.cap.lock().unwrap().item_samples(1).len();
    assert_eq!(first, 6 * RATE * 2);
}

#[test]
fn what_was_fetched_is_heard_before_the_failure_and_the_next_try_finds_the_output_open() {
    let config = EngineConfig {
        source: source(),
        ..EngineConfig::default()
    };
    // Bytes for a little more than two seconds; the ring takes all of them at once.
    let line = Line::new(song(4)).end("a.wav", 384 * KB);
    let mut r = Rig::new(line, config, true);
    r.engine.load("a.wav", 0.0, 1.0);
    r.engine.play();
    r.wait(AudioEvent::Failed(FailKind::Unreachable));
    let heard = r.heard_frames();
    assert!(heard > 2 * RATE, "{heard} frames");
    let place = r.seen.iter().rev().find_map(|e| match e {
        AudioEvent::Position(p) => Some(*p),
        _ => None,
    });
    let place = place.expect("the place it stopped at");
    assert!((place - heard as f64 / RATE as f64).abs() < 0.01, "{place}");
    assert_eq!(r.sink.cap.lock().unwrap().stops, 0);
    // The line is back: the player loads the place again.
    r.line.ends.lock().unwrap().clear();
    r.engine.load("a.wav", place, 1.0);
    r.engine.play();
    r.wait(AudioEvent::ItemEnded);
    assert_eq!(r.sink.cap.lock().unwrap().starts, 1);
    let missing = (4 * RATE).abs_diff(r.heard_frames());
    assert!(missing <= 100, "{missing} frames too many or too few");
}

#[test]
fn a_prepared_song_without_a_sound_fails_as_itself_not_as_the_song_before() {
    let config = EngineConfig {
        source: SourceConfig {
            first_chunk: 4 * KB,
            ..source()
        },
        ..EngineConfig::default()
    };
    // The sound begins at 4 KB, behind a filler: `b` opens, and not one byte of its sound comes.
    let mut data = song(1);
    let sound = data.split_off(36);
    data.extend(b"JUNK");
    data.extend((4096u32 - 52).to_le_bytes());
    data.resize(4 * KB - 8, 0);
    data.extend(sound);
    let size = data.len() as u32 - 8;
    data[4..8].copy_from_slice(&size.to_le_bytes());
    let line = Line::new(data).end("b.wav", 4 * KB);
    let mut r = Rig::new(line, config, false);
    r.engine.load("a.wav", 0.0, 1.0);
    r.engine.preload_next("b.wav", 1.0);
    // It is open before the first song is over.
    std::thread::sleep(Duration::from_millis(300));
    r.engine.play();
    r.wait(AudioEvent::Failed(FailKind::Unreachable));
    let change = r
        .seen
        .iter()
        .position(|e| *e == AudioEvent::AdvancedToPreloaded);
    let change = change.expect("the player has to know which song it was");
    assert!(
        r.seen[change..].contains(&AudioEvent::Position(0.0)),
        "{:?}",
        r.seen
    );
}

#[test]
fn a_seek_does_not_wait_for_the_bytes_of_the_old_place() {
    let mut config = EngineConfig {
        source: source(),
        ..EngineConfig::default()
    };
    // Only the seek can end the wait.
    config.source.stall = Duration::from_secs(60);
    let mut line = Line::new(song(4)).end("a.wav", 256 * KB);
    line.silent = true;
    let r = Rig::new(line, config, false);
    r.engine.load("a.wav", 0.0, 1.0);
    r.engine.play();
    until("the end of the bytes", || r.heard_frames() > 48 * KB);
    std::thread::sleep(Duration::from_millis(300));
    let before = r
        .sink
        .cap
        .lock()
        .unwrap()
        .chunks
        .last()
        .expect("sound")
        .epoch;
    let began = Instant::now();
    // Dragged: only the last place counts, the ones before lie behind the silence.
    r.engine.seek(3.0);
    r.engine.seek(2.5);
    r.engine.seek(0.5);
    until("the new place", || {
        let cap = r.sink.cap.lock().unwrap();
        cap.chunks
            .iter()
            .any(|c| c.epoch > before && c.start_frame == RATE as u64 / 2)
    });
    assert!(
        began.elapsed() < Duration::from_secs(1),
        "{:?}",
        began.elapsed()
    );
    // The held requests end with the test.
    r.line.ends.lock().unwrap().clear();
}

#[test]
fn a_file_that_is_cut_off_is_a_broken_file_not_a_lost_line() {
    // The mark of a FLAC file and the head of a block that is not there.
    let config = EngineConfig {
        source: source(),
        ..EngineConfig::default()
    };
    let mut r = Rig::new(
        Line::new(b"fLaC\x80\x00\x00\x22\x10\x00".to_vec()),
        config,
        false,
    );
    r.engine.load("a.flac", 0.0, 1.0);
    wait_for(&r.rx, &mut r.seen, "Failed", 10, |e| {
        matches!(e, AudioEvent::Failed(_))
    });
    assert!(
        r.seen.contains(&AudioEvent::Failed(FailKind::Decode)),
        "{:?}",
        r.seen
    );
}
