//! A stream that holds its bytes back for ever (a server or a host HTTP client that never answers)
//! never hangs the player: the load fails like one of a server that is gone after a bounded time, and a new
//! `load` is served at once even while the decoder waits for the old stream.

#![allow(clippy::expect_used, clippy::unwrap_used)]

mod common;

use std::sync::Arc;
use std::time::{Duration, Instant};

use common::*;
use swiftly_audio::{
    AudioEngine, AudioEvent, EngineConfig, FailKind, FetchError, RangeBody, RangeFetcher,
    RangeSource, RustEngine, SourceConfig,
};

const RATE: u32 = 44_100;

/// `bad*` addresses stop answering after `answers` requests; every other address is a normal file.
struct Stuck {
    good: Vec<u8>,
    answers: usize,
    calls: std::sync::atomic::AtomicUsize,
    began: Instant,
}

impl Stuck {
    fn new(good: Vec<u8>, answers: usize) -> Self {
        Self {
            good,
            answers,
            calls: std::sync::atomic::AtomicUsize::new(0),
            began: Instant::now(),
        }
    }
}

impl Stuck {
    fn answer(&self, url: &str, start: u64, len: u64) -> Result<RangeBody, FetchError> {
        if url.starts_with("bad")
            && self.calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst) >= self.answers
        {
            eprintln!("{:?} held {url} {start}+{len}", self.began.elapsed());
            // The held-back answer of a dead server: this call does not come back in a test's life.
            std::thread::sleep(Duration::from_secs(3600));
        }
        // Shown only when a test fails: what was asked for, and when.
        eprintln!("{:?} answered {url} {start}+{len}", self.began.elapsed());
        let from = (start as usize).min(self.good.len());
        let to = (from + len as usize).min(self.good.len());
        Ok(RangeBody {
            data: self.good[from..to].to_vec(),
            total: Some(self.good.len() as u64),
        })
    }
}

impl RangeFetcher for Stuck {
    fn fetch(&self, url: &str, start: u64, len: u64) -> Result<RangeBody, FetchError> {
        self.answer(url, start, len)
    }
    fn fetch_suffix(&self, url: &str, len: u64) -> Result<RangeBody, FetchError> {
        let start = (self.good.len() as u64).saturating_sub(len);
        let mut body = self.answer(url, start, len)?;
        body.total = Some(self.good.len() as u64);
        Ok(body)
    }
}

fn noise_wav() -> Vec<u8> {
    let mut x = 7u32;
    let noise: Vec<i32> = (0..RATE as usize * 2 * 4)
        .map(|_| {
            x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            i32::from((x >> 16) as i16 / 8)
        })
        .collect();
    wav_bytes(RATE, 2, 16, &noise)
}

fn config() -> EngineConfig {
    EngineConfig {
        source: SourceConfig {
            chunk: 32 * 1024,
            first_chunk: 32 * 1024,
            tail: 0,
            read_ahead: 64 * 1024,
            attempts: 1,
            stall: Duration::from_millis(400),
            ..SourceConfig::default()
        },
        open_timeout: Duration::from_millis(600),
        ..EngineConfig::default()
    }
}

fn engine(
    fetcher: Stuck,
    cfg: EngineConfig,
) -> (RustEngine, std::sync::mpsc::Receiver<AudioEvent>) {
    let sink = CaptureSink::new(1024, false);
    let (events, rx) = event_channel();
    (RustEngine::new(Arc::new(fetcher), sink, events, cfg), rx)
}

#[test]
fn a_server_that_never_answers_fails_the_load_as_unreachable() {
    let (engine, rx) = engine(Stuck::new(noise_wav(), 0), config());
    let began = Instant::now();
    engine.load("bad.wav", 0.0, 1.0);
    let mut seen = Vec::new();
    wait_for(&rx, &mut seen, "Failed", 5, |e| {
        matches!(e, AudioEvent::Failed(_))
    });
    assert!(
        seen.contains(&AudioEvent::Failed(FailKind::Unreachable)),
        "{seen:?}"
    );
    assert!(
        began.elapsed() < Duration::from_secs(3),
        "{:?}",
        began.elapsed()
    );
}

#[test]
fn a_stream_that_stops_midway_fails_as_unreachable() {
    let (engine, rx) = engine(Stuck::new(noise_wav(), 6), config());
    engine.load("bad.wav", 0.0, 1.0);
    engine.play();
    let mut seen = Vec::new();
    wait_for(&rx, &mut seen, "Loaded", 5, |e| {
        matches!(e, AudioEvent::Loaded { .. })
    });
    wait_for(&rx, &mut seen, "Failed", 5, |e| {
        matches!(e, AudioEvent::Failed(_))
    });
    assert!(
        seen.contains(&AudioEvent::Failed(FailKind::Unreachable)),
        "{seen:?}"
    );
}

#[test]
fn a_new_load_is_served_while_the_decoder_waits_for_a_stuck_stream() {
    // The stall time is long: only the new `load` can end the wait.
    let mut cfg = config();
    cfg.source.stall = Duration::from_secs(60);
    cfg.open_timeout = Duration::from_secs(60);
    let (engine, rx) = engine(Stuck::new(noise_wav(), 6), cfg);
    engine.load("bad.wav", 0.0, 1.0);
    engine.play();
    let mut seen = Vec::new();
    wait_for(&rx, &mut seen, "Loaded", 5, |e| {
        matches!(e, AudioEvent::Loaded { .. })
    });
    // Let the decoder run into the held-back bytes.
    std::thread::sleep(Duration::from_millis(1500));
    let began = Instant::now();
    engine.load("good.wav", 0.0, 1.0);
    engine.play();
    wait_for(&rx, &mut seen, "Loaded", 5, |e| {
        matches!(e, AudioEvent::Loaded { .. })
    });
    assert!(
        began.elapsed() < Duration::from_secs(1),
        "the new song took {:?}",
        began.elapsed()
    );
}

/// The request for the end of the file hangs, every other one is answered.
struct StuckEnd(Stuck);

impl RangeFetcher for StuckEnd {
    fn fetch(&self, url: &str, start: u64, len: u64) -> Result<RangeBody, FetchError> {
        self.0.answer(url, start, len)
    }
    fn fetch_suffix(&self, _url: &str, _len: u64) -> Result<RangeBody, FetchError> {
        std::thread::sleep(Duration::from_secs(3600));
        Err(FetchError::slow())
    }
}

#[test]
fn a_song_whose_end_hangs_starts_after_a_moment() {
    let mut cfg = config();
    cfg.source.tail = 64 * 1024;
    cfg.source.stall = Duration::from_secs(60);
    cfg.open_timeout = Duration::from_secs(60);
    let sink = CaptureSink::new(1024, false);
    let (events, rx) = event_channel();
    let server = StuckEnd(Stuck::new(noise_wav(), usize::MAX));
    let engine = RustEngine::new(Arc::new(server), sink, events, cfg);
    engine.load("bad.wav", 0.0, 1.0);
    let mut seen = Vec::new();
    wait_for(&rx, &mut seen, "Loaded", 10, |e| {
        matches!(e, AudioEvent::Loaded { .. })
    });
}

/// A server that vanishes: the requests number `from .. from + count` get no answer at all.
struct Gone {
    good: Vec<u8>,
    from: usize,
    count: usize,
    error: FetchError,
    calls: std::sync::atomic::AtomicUsize,
}

impl RangeFetcher for Gone {
    fn fetch(&self, _url: &str, start: u64, len: u64) -> Result<RangeBody, FetchError> {
        let call = self.calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        if call >= self.from && call - self.from < self.count {
            return Err(self.error);
        }
        let from = (start as usize).min(self.good.len());
        let to = (from + len as usize).min(self.good.len());
        Ok(RangeBody {
            data: self.good[from..to].to_vec(),
            total: Some(self.good.len() as u64),
        })
    }
}

fn gone(
    from: usize,
    count: usize,
    error: FetchError,
    patience: Duration,
) -> (
    RustEngine,
    std::sync::mpsc::Receiver<AudioEvent>,
    Arc<Gone>,
    Arc<CaptureSink>,
) {
    let fetcher = Arc::new(Gone {
        good: noise_wav(),
        from,
        count,
        error,
        calls: std::sync::atomic::AtomicUsize::new(0),
    });
    let mut cfg = config();
    cfg.source.attempts = SourceConfig::default().attempts;
    cfg.source.backoff = Duration::from_millis(20);
    cfg.source.start_patience = patience;
    cfg.source.stall = Duration::from_secs(20);
    cfg.open_timeout = Duration::from_secs(25);
    let sink = CaptureSink::new(1024, false);
    let (events, rx) = event_channel();
    let engine = RustEngine::new(
        Arc::clone(&fetcher) as _,
        Arc::clone(&sink) as _,
        events,
        cfg,
    );
    (engine, rx, fetcher, sink)
}

#[test]
fn a_short_outage_in_the_middle_of_a_song_loses_nothing() {
    // The song has begun; then four requests in a row get no answer. No patience at all for the
    // start of a song: it must not count here.
    let (engine, rx, fetcher, sink) = gone(3, 4, FetchError::unreachable(), Duration::ZERO);
    engine.load("song.wav", 0.0, 1.0);
    engine.play();
    let mut seen = Vec::new();
    wait_for(&rx, &mut seen, "ItemEnded", 20, |e| {
        *e == AudioEvent::ItemEnded
    });
    assert!(
        !seen.iter().any(|e| matches!(e, AudioEvent::Failed(_))),
        "{seen:?}"
    );
    assert!(fetcher.calls.load(std::sync::atomic::Ordering::SeqCst) > 7);
    let samples = sink.cap.lock().expect("lock").samples.len();
    assert_eq!(samples, RATE as usize * 2 * 4, "every sample was played");
}

#[test]
fn a_blip_at_the_start_of_a_song_is_bridged() {
    let (engine, rx, _fetcher, _sink) =
        gone(0, 2, FetchError::unreachable(), Duration::from_secs(2));
    engine.load("song.wav", 0.0, 1.0);
    let mut seen = Vec::new();
    wait_for(&rx, &mut seen, "Loaded", 5, |e| {
        matches!(e, AudioEvent::Loaded { .. })
    });
}

#[test]
fn a_server_that_is_gone_when_a_song_starts_is_given_up_when_the_patience_is_over() {
    let (engine, rx, fetcher, _sink) = gone(
        0,
        usize::MAX,
        FetchError::unreachable(),
        Duration::from_millis(50),
    );
    engine.load("song.wav", 0.0, 1.0);
    let mut seen = Vec::new();
    wait_for(&rx, &mut seen, "Failed", 5, |e| {
        matches!(e, AudioEvent::Failed(_))
    });
    assert!(
        seen.contains(&AudioEvent::Failed(FailKind::Unreachable)),
        "{seen:?}"
    );
    let calls = fetcher.calls.load(std::sync::atomic::Ordering::SeqCst);
    assert!(calls < 5, "{calls} tries");
}

#[test]
fn a_line_that_breaks_at_the_start_gets_longer_than_a_server_that_is_plainly_not_there() {
    // From Wi-Fi to mobile data: two requests break, with no patience for a refused connection.
    let (engine, rx, _fetcher, _sink) = gone(0, 2, FetchError::dropped(), Duration::ZERO);
    engine.load("song.wav", 0.0, 1.0);
    let mut seen = Vec::new();
    wait_for(&rx, &mut seen, "Loaded", 5, |e| {
        matches!(e, AudioEvent::Loaded { .. })
    });
}

#[test]
fn a_longer_outage_is_bridged_while_the_song_still_has_bytes() {
    use std::io::Read;
    // Every try of the second request fails, then the server is back.
    let good = noise_wav();
    let fetcher = Arc::new(Gone {
        good: good.clone(),
        from: 1,
        count: 3,
        error: FetchError::unreachable(),
        calls: std::sync::atomic::AtomicUsize::new(0),
    });
    let source = SourceConfig {
        attempts: 3,
        backoff: Duration::from_millis(10),
        stall: Duration::from_secs(20),
        ..config().source
    };
    let (mut song, status) =
        RangeSource::open(Arc::clone(&fetcher) as _, "song.wav", source).expect("open");
    std::thread::sleep(Duration::from_millis(500));
    let calls = || fetcher.calls.load(std::sync::atomic::Ordering::SeqCst);
    assert_eq!(calls(), 4, "nobody reads: the dead server is left alone");
    assert!(status.error().is_none());
    let mut all = Vec::new();
    song.read_to_end(&mut all).expect("the whole song");
    assert!(all == good, "every byte");
}
