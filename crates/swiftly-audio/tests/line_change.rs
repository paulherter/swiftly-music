//! The network changes while a converted song plays (no ranges, no length): the song goes on at the very
//! sample where its line broke, every sample is heard once, and only a server that stays away ends it.

#![allow(clippy::expect_used, clippy::unwrap_used)]

mod common;

use std::collections::VecDeque;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use common::*;
use swiftly_audio::{
    AudioEngine, AudioEvent, ByteStream, Chunk, EngineConfig, FailKind, FetchError, RangeBody,
    RangeFetcher, RustEngine, TransportFetcher,
};
use swiftly_net::ReqwestTransport;
use swiftly_queue::progressive::{SeekMode, mark_with_length};

const RATE: usize = 8000;
/// Seconds of a song.
const SONG: usize = 4;

/// What becomes of one request. The numbers are frames that arrive before.
#[derive(Clone, Copy)]
enum Line {
    Whole,
    Breaks(usize),
    /// The body ends as if it were complete.
    Ends(usize),
    /// Nothing more comes, and nobody says so.
    Silent(usize),
    /// No network at all.
    Away,
}

struct Server {
    song: Vec<i32>,
    lines: Mutex<VecDeque<Line>>,
    /// Every request after `lines`.
    then: Mutex<Line>,
    asked: Mutex<Vec<String>>,
}

impl Server {
    fn asked(&self) -> Vec<String> {
        self.asked.lock().unwrap().clone()
    }
    fn then(&self, line: Line) {
        *self.then.lock().unwrap() = line;
    }
}

struct Body {
    data: VecDeque<Vec<u8>>,
    line: Line,
}

impl ByteStream for Body {
    fn next_chunk(&mut self, wait: Duration) -> Result<Chunk, FetchError> {
        if let Some(data) = self.data.pop_front() {
            return Ok(Chunk::Data(data));
        }
        match self.line {
            Line::Breaks(_) => Err(FetchError::dropped()),
            Line::Silent(_) => {
                std::thread::sleep(wait);
                Ok(Chunk::Pending)
            }
            _ => Ok(Chunk::End),
        }
    }
}

/// The seconds a request asks to start at.
fn offset(url: &str) -> usize {
    url.split("timeOffset=")
        .nth(1)
        .and_then(|t| t.split([' ', '&']).next())
        .and_then(|t| t.parse().ok())
        .unwrap_or(0)
}

fn wav_from(song: &[i32], seconds: usize) -> Vec<u8> {
    let from = (seconds * RATE).min(song.len());
    wav_bytes(RATE as u32, 1, 16, &song[from..])
}

impl RangeFetcher for Server {
    /// The song as a plain file.
    fn fetch(&self, _url: &str, start: u64, len: u64) -> Result<RangeBody, FetchError> {
        let file = wav_from(&self.song, 0);
        let from = (start as usize).min(file.len());
        let to = (from + len as usize).min(file.len());
        Ok(RangeBody {
            data: file[from..to].to_vec(),
            total: Some(file.len() as u64),
        })
    }

    fn open_stream(&self, url: &str) -> Result<Box<dyn ByteStream>, FetchError> {
        self.asked.lock().unwrap().push(url.to_owned());
        let next = self.lines.lock().unwrap().pop_front();
        let line = next.unwrap_or(*self.then.lock().unwrap());
        let mut bytes = wav_from(&self.song, offset(url));
        match line {
            Line::Whole => {}
            Line::Breaks(n) | Line::Ends(n) | Line::Silent(n) => bytes.truncate(44 + n * 2),
            Line::Away => return Err(FetchError::unreachable()),
        }
        Ok(Box::new(Body {
            data: bytes.chunks(1000).map(<[u8]>::to_vec).collect(),
            line,
        }))
    }
}

/// No two places of the song sound the same.
fn noise(frames: usize) -> Vec<i32> {
    let mut x = 7u32;
    (0..frames)
        .map(|_| {
            x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            i32::from((x >> 16) as i16 / 8)
        })
        .collect()
}

fn config() -> EngineConfig {
    let mut cfg = EngineConfig::default();
    cfg.source.backoff = Duration::from_millis(20);
    cfg.source.start_patience = Duration::from_millis(50);
    cfg.source.drop_patience = Duration::from_millis(300);
    cfg.source.stall = Duration::from_millis(400);
    cfg
}

struct Rig {
    engine: RustEngine,
    server: Arc<Server>,
    sink: Arc<CaptureSink>,
    rx: std::sync::mpsc::Receiver<AudioEvent>,
    seen: Vec<AudioEvent>,
}

impl Rig {
    /// The first requests get `lines`, all others `then`. The output plays in real time.
    fn new(lines: &[Line], then: Line, cfg: EngineConfig) -> Self {
        let server = Arc::new(Server {
            song: noise(SONG * RATE),
            lines: Mutex::new(lines.iter().copied().collect()),
            then: Mutex::new(then),
            asked: Mutex::default(),
        });
        let sink = CaptureSink::new(256, true);
        let (events, rx) = event_channel();
        let engine = RustEngine::new(
            Arc::clone(&server) as Arc<dyn RangeFetcher>,
            Arc::clone(&sink) as Arc<dyn swiftly_audio::PcmSink>,
            events,
            cfg,
        );
        Self {
            engine,
            server,
            sink,
            rx,
            seen: Vec::new(),
        }
    }

    fn wait(&mut self, event: AudioEvent) {
        wait_for(&self.rx, &mut self.seen, "the event", 20, |e| *e == event);
    }

    /// Everything that was told so far.
    fn told(&mut self) -> &[AudioEvent] {
        self.seen.extend(self.rx.try_iter());
        &self.seen
    }

    fn failed(&mut self) -> bool {
        self.told()
            .iter()
            .any(|e| matches!(e, AudioEvent::Failed(_)))
    }

    /// The samples since the last load or seek.
    fn heard(&self) -> Vec<f32> {
        let cap = self.sink.cap.lock().unwrap();
        let newest = cap.chunks.iter().map(|c| c.epoch).max().unwrap_or(0);
        let mut out = Vec::new();
        for c in cap.chunks.iter().filter(|c| c.epoch == newest) {
            out.extend_from_slice(&cap.samples[c.offset..c.offset + c.frames]);
        }
        out
    }

    /// Exactly the song from `from` to `to` (frames) was heard, once and in order.
    fn assert_heard(&self, from: usize, to: usize) {
        let want = ints_to_f32(16, &self.server.song[from..to]);
        let heard = self.heard();
        assert_eq!(heard.len(), want.len(), "{:?}", self.server.asked());
        let first = heard
            .iter()
            .zip(&want)
            .position(|(a, b)| (a - b).abs() > 1e-6);
        assert_eq!(first, None, "first wrong frame");
    }
}

fn url(mode: SeekMode, seconds: usize) -> String {
    mark_with_length(
        "http://made.up/stream?id=1",
        mode,
        Some(seconds as u64 * 1000),
    )
}

fn song() -> String {
    url(SeekMode::TimeOffset, SONG)
}

#[test]
fn a_song_whose_line_breaks_goes_on_at_the_very_sample() {
    let mut r = Rig::new(&[Line::Breaks(10_500)], Line::Whole, config());
    r.engine.load(&song(), 0.0, 1.0);
    r.engine.play();
    r.wait(AudioEvent::ItemEnded);
    r.assert_heard(0, SONG * RATE);
    let asked = r.server.asked();
    assert_eq!(asked.len(), 2, "{asked:?}");
    assert_eq!(offset(&asked[1]), 1, "{asked:?}");
    // For the player it is one song without a stop.
    assert!(!r.failed());
    let loaded = |e: &&AudioEvent| matches!(e, AudioEvent::Loaded { .. });
    assert_eq!(r.seen.iter().filter(loaded).count(), 1, "{:?}", r.seen);
    let playing = r.seen.iter().position(|e| *e == AudioEvent::Playing);
    assert!(
        !r.seen[playing.unwrap()..].contains(&AudioEvent::Buffering),
        "{:?}",
        r.seen
    );
}

#[test]
fn a_line_that_breaks_again_and_again_loses_nothing() {
    let lines = [
        Line::Breaks(6000),
        Line::Breaks(9000),
        Line::Away,
        Line::Breaks(10_000),
    ];
    let mut r = Rig::new(&lines, Line::Whole, config());
    r.engine.load(&song(), 0.0, 1.0);
    r.engine.play();
    r.wait(AudioEvent::ItemEnded);
    r.assert_heard(0, SONG * RATE);
    assert_eq!(r.server.asked().len(), 5, "{:?}", r.server.asked());
    assert!(!r.failed());
}

#[test]
fn a_server_that_takes_no_time_sends_the_song_again_and_only_the_rest_is_heard() {
    let lines = [Line::Breaks(20_000), Line::Breaks(9000)];
    let mut r = Rig::new(&lines, Line::Whole, config());
    r.engine.load(&url(SeekMode::Discard, SONG), 0.0, 1.0);
    r.engine.play();
    r.wait(AudioEvent::ItemEnded);
    r.assert_heard(0, SONG * RATE);
    let asked = r.server.asked();
    assert_eq!(asked.len(), 3, "{asked:?}");
    assert!(asked.iter().all(|u| offset(u) == 0), "{asked:?}");
}

#[test]
fn a_body_that_ends_too_early_is_not_the_end_of_the_song() {
    let mut r = Rig::new(&[Line::Ends(10_500)], Line::Whole, config());
    r.engine.load(&song(), 0.0, 1.0);
    r.engine.play();
    r.wait(AudioEvent::ItemEnded);
    r.assert_heard(0, SONG * RATE);
}

#[test]
fn a_song_that_is_shorter_than_its_length_says_ends_where_it_ends() {
    let mut r = Rig::new(&[], Line::Whole, config());
    r.engine
        .load(&url(SeekMode::TimeOffset, SONG * 2), 0.0, 1.0);
    r.engine.play();
    r.wait(AudioEvent::ItemEnded);
    r.assert_heard(0, SONG * RATE);
    assert!(r.server.asked().len() <= 3, "{:?}", r.server.asked());
    assert!(!r.failed());
}

#[test]
fn a_line_that_falls_silent_is_replaced() {
    let mut r = Rig::new(&[Line::Silent(10_500)], Line::Whole, config());
    r.engine.load(&song(), 0.0, 1.0);
    r.engine.play();
    r.wait(AudioEvent::ItemEnded);
    r.assert_heard(0, SONG * RATE);
}

#[test]
fn a_server_that_stays_away_is_told_once_what_was_there_is_heard() {
    let mut r = Rig::new(&[Line::Breaks(10_500)], Line::Away, config());
    r.engine.load(&song(), 0.0, 1.0);
    r.engine.play();
    let began = Instant::now();
    r.wait(AudioEvent::Failed(FailKind::Unreachable));
    assert!(began.elapsed() < Duration::from_secs(6));
    let frames = r.heard().len();
    assert!((9000..=10_500).contains(&frames), "{frames} frames");
    r.assert_heard(0, frames);
    assert!(!r.told().contains(&AudioEvent::ItemEnded));
}

#[test]
fn a_song_that_stands_in_a_pause_stays_there_and_goes_on_later() {
    let mut r = Rig::new(&[Line::Breaks(10_500)], Line::Away, config());
    r.engine.load(&song(), 0.0, 1.0);
    r.wait(AudioEvent::Loaded { duration: None });
    std::thread::sleep(Duration::from_millis(1000));
    let asked = r.server.asked().len();
    assert!(asked > 1, "the line broke and nobody was there");
    std::thread::sleep(Duration::from_millis(2500));
    assert_eq!(r.server.asked().len(), asked, "nobody asks in a pause");
    assert!(!r.failed());
    assert!(!r.seen.contains(&AudioEvent::Playing), "{:?}", r.seen);
    assert!(r.heard().is_empty());
    r.server.then(Line::Whole);
    r.engine.play();
    r.wait(AudioEvent::ItemEnded);
    r.assert_heard(0, SONG * RATE);
    assert!(!r.failed());
}

#[test]
fn a_new_line_that_comes_in_a_pause_does_not_play() {
    let mut r = Rig::new(&[Line::Breaks(10_500)], Line::Whole, config());
    r.engine.load(&song(), 0.0, 1.0);
    r.wait(AudioEvent::Loaded { duration: None });
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(r.server.asked().len(), 2, "{:?}", r.server.asked());
    assert!(!r.told().contains(&AudioEvent::Playing));
    assert!(r.heard().is_empty());
    r.engine.play();
    r.wait(AudioEvent::ItemEnded);
    r.assert_heard(0, SONG * RATE);
}

#[test]
fn a_seek_wins_over_the_new_line_for_the_old_place() {
    let mut r = Rig::new(&[Line::Breaks(10_500)], Line::Away, config());
    r.engine.load(&song(), 0.0, 1.0);
    r.engine.play();
    r.wait(AudioEvent::Playing);
    std::thread::sleep(Duration::from_millis(400));
    r.server.then(Line::Whole);
    r.engine.seek(3.0);
    r.wait(AudioEvent::ItemEnded);
    r.assert_heard(3 * RATE, SONG * RATE);
    assert_eq!(offset(r.server.asked().last().unwrap()), 3);
    assert!(!r.failed());
}

#[test]
fn a_skip_wins_over_the_new_line_for_the_song_before() {
    let mut r = Rig::new(&[Line::Breaks(10_500)], Line::Away, config());
    r.engine.load(&song(), 0.0, 1.0);
    r.engine.play();
    r.wait(AudioEvent::Playing);
    std::thread::sleep(Duration::from_millis(400));
    r.server.then(Line::Whole);
    r.engine.load(&song().replace("id=1", "id=2"), 0.0, 1.0);
    r.engine.play();
    r.wait(AudioEvent::ItemEnded);
    r.assert_heard(0, SONG * RATE);
    assert!(!r.failed());
}

#[test]
fn a_line_that_breaks_inside_a_fade_loses_nothing() {
    let cfg = EngineConfig {
        ring_samples: RATE,
        ..config()
    };
    let mut r = Rig::new(&[Line::Breaks(4000)], Line::Whole, cfg);
    r.engine.set_crossfade(1.0);
    r.engine.load("http://made.up/file.wav", 0.0, 1.0);
    r.engine.preload_next(&song(), 1.0);
    // The ring holds a second: the fade is still ahead when the next song is open.
    std::thread::sleep(Duration::from_millis(400));
    r.engine.play();
    r.wait(AudioEvent::AdvancedToPreloaded);
    r.wait(AudioEvent::ItemEnded);
    assert!(!r.failed());
    let heard = r.heard();
    assert_eq!(heard.len(), (2 * SONG - 1) * RATE);
    let rest = ints_to_f32(16, &r.server.song[RATE..]);
    let after = &heard[SONG * RATE..];
    assert!(after.iter().zip(&rest).all(|(a, b)| (a - b).abs() < 1e-6));
    assert_eq!(r.server.asked().len(), 2, "{:?}", r.server.asked());
}

/// Plays the converted song `a` into a plain file with a fade of one second and returns what was heard.
fn faded_out(lines: &[Line], a: &str) -> (Rig, Vec<f32>) {
    let cfg = EngineConfig {
        ring_samples: RATE,
        ..config()
    };
    let mut r = Rig::new(lines, Line::Whole, cfg);
    r.engine.set_crossfade(1.0);
    r.engine.load(a, 0.0, 1.0);
    r.engine.preload_next("http://made.up/file.wav", 1.0);
    // The ring holds a second: the fade is still ahead when the next song is open.
    std::thread::sleep(Duration::from_millis(400));
    r.engine.play();
    r.wait(AudioEvent::AdvancedToPreloaded);
    r.wait(AudioEvent::ItemEnded);
    assert!(!r.failed());
    let heard = r.heard();
    (r, heard)
}

#[test]
fn a_converted_song_fades_into_the_next_one() {
    for mode in [SeekMode::TimeOffset, SeekMode::Discard] {
        let (r, heard) = faded_out(&[], &url(mode, SONG));
        assert_eq!(heard.len(), (2 * SONG - 1) * RATE);
        let song = ints_to_f32(16, &r.server.song);
        let same = |a: &[f32], b: &[f32]| a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-6);
        // Alone up to the fade, both inside it, then the next one alone.
        let (start, end) = ((SONG - 1) * RATE, SONG * RATE);
        assert!(same(&heard[..start], &song[..start]));
        assert!(!same(&heard[start..end], &song[start..end]));
        assert!(same(&heard[end..], &song[RATE..]));
        assert_eq!(r.server.asked().len(), 1, "{:?}", r.server.asked());
    }
}

#[test]
fn a_converted_song_without_a_told_length_goes_over_without_a_gap() {
    let address = swiftly_queue::progressive::mark("http://made.up/stream?id=1", SeekMode::Discard);
    let (r, heard) = faded_out(&[], &address);
    let song = ints_to_f32(16, &r.server.song);
    let want = [song.as_slice(), song.as_slice()].concat();
    assert_eq!(heard.len(), want.len());
    assert!(heard.iter().zip(&want).all(|(a, b)| (a - b).abs() < 1e-6));
}

#[test]
fn a_converted_song_whose_line_breaks_where_the_fade_would_be_is_not_cut_off() {
    // The line breaks half a second before the end, inside the last second.
    let at = SONG * RATE - RATE / 2;
    let (r, heard) = faded_out(&[Line::Breaks(at)], &song());
    assert_eq!(r.server.asked().len(), 2, "{:?}", r.server.asked());
    // The song alone up to the break (less the block that broke off); the fade starts only with the new stream.
    let alone = at - 1200;
    let song = ints_to_f32(16, &r.server.song);
    assert!(
        heard[..alone]
            .iter()
            .zip(&song[..alone])
            .all(|(a, b)| (a - b).abs() < 1e-6)
    );
    assert!(heard.len() >= SONG * RATE + alone);
}

/// The same over a real connection that is torn off in the middle of the body.
#[test]
fn a_torn_connection_is_replaced_by_a_new_one() {
    let song = noise(SONG * RATE);
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let asked: Arc<Mutex<Vec<String>>> = Arc::default();
    let (log, served) = (Arc::clone(&asked), song.clone());
    std::thread::spawn(move || {
        for conn in listener.incoming() {
            let Ok(mut conn) = conn else { continue };
            let mut head = Vec::new();
            let mut byte = [0u8; 1];
            while !head.ends_with(b"\r\n\r\n") {
                if conn.read(&mut byte).unwrap_or(0) == 0 {
                    break;
                }
                head.push(byte[0]);
            }
            let head = String::from_utf8_lossy(&head).to_string();
            let line = head.lines().next().unwrap_or("").to_owned();
            let body = wav_from(&served, offset(&line));
            let first = {
                let mut log = log.lock().unwrap();
                log.push(line);
                log.len() == 1
            };
            let answer = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let _ = conn.write_all(answer.as_bytes());
            let sent = if first { 21_001 } else { body.len() };
            let _ = conn.write_all(&body[..sent]);
        }
    });
    let rt = tokio::runtime::Runtime::new().unwrap();
    let transport = {
        let _g = rt.enter();
        Arc::new(ReqwestTransport::new().unwrap())
    };
    let fetcher = TransportFetcher::new(transport, rt.handle().clone(), vec![]);
    let sink = CaptureSink::new(256, false);
    let (events, rx) = event_channel();
    let engine = RustEngine::new(
        Arc::new(fetcher),
        Arc::clone(&sink) as Arc<dyn swiftly_audio::PcmSink>,
        events,
        EngineConfig::default(),
    );
    let address = format!("http://127.0.0.1:{port}/stream?id=1");
    engine.load(
        &mark_with_length(&address, SeekMode::TimeOffset, Some(SONG as u64 * 1000)),
        0.0,
        1.0,
    );
    engine.play();
    let mut seen = Vec::new();
    wait_for(&rx, &mut seen, "ItemEnded", 20, |e| {
        *e == AudioEvent::ItemEnded
    });
    assert!(!seen.iter().any(|e| matches!(e, AudioEvent::Failed(_))));
    assert_eq!(asked.lock().unwrap().len(), 2);
    let heard = sink.cap.lock().unwrap().samples.clone();
    let want = ints_to_f32(16, &song);
    assert_eq!(heard.len(), want.len());
    assert!(heard.iter().zip(&want).all(|(a, b)| (a - b).abs() < 1e-6));
}
