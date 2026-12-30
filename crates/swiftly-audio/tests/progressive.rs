//! A server transcode has no length and no ranges: the first sound must come with the first chunk of the
//! body, a seek must be a new request with the right start (or a decode-and-drop on the same stream),
//! and stopping must end the transfer. The server here sends a slow chunked WAV, the transport is the
//! real one.

#![allow(clippy::expect_used, clippy::unwrap_used)]

mod common;

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use common::*;
use swiftly_audio::{AudioEngine, AudioEvent, EngineConfig, RustEngine, TransportFetcher};
use swiftly_net::ReqwestTransport;
use swiftly_queue::progressive::{SeekMode, mark};

const RATE: u32 = 8000;
const TOTAL_S: usize = 40;

struct SlowServer {
    port: u16,
    requests: Arc<Mutex<Vec<String>>>,
    finished: Arc<AtomicBool>,
    cancelled: Arc<AtomicBool>,
}

impl SlowServer {
    /// `chunk` bytes every `delay`; the first chunk goes out at once.
    fn start(chunk: usize, delay: Duration) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = listener.local_addr().unwrap().port();
        let requests = Arc::new(Mutex::new(Vec::new()));
        let finished = Arc::new(AtomicBool::new(false));
        let cancelled = Arc::new(AtomicBool::new(false));
        let (r, f, c) = (
            Arc::clone(&requests),
            Arc::clone(&finished),
            Arc::clone(&cancelled),
        );
        std::thread::spawn(move || {
            for conn in listener.incoming() {
                let Ok(conn) = conn else { continue };
                let (r, f, c) = (Arc::clone(&r), Arc::clone(&f), Arc::clone(&c));
                std::thread::spawn(move || serve(conn, chunk, delay, &r, &f, &c));
            }
        });
        Self {
            port,
            requests,
            finished,
            cancelled,
        }
    }

    fn url(&self) -> String {
        format!("http://127.0.0.1:{}/rest/stream.view?id=1", self.port)
    }

    fn requests(&self) -> Vec<String> {
        self.requests.lock().unwrap().clone()
    }
}

fn serve(
    mut conn: TcpStream,
    chunk: usize,
    delay: Duration,
    requests: &Mutex<Vec<String>>,
    finished: &AtomicBool,
    cancelled: &AtomicBool,
) {
    let mut head = Vec::new();
    let mut byte = [0u8; 1];
    while !head.ends_with(b"\r\n\r\n") {
        if conn.read(&mut byte).unwrap_or(0) == 0 {
            return;
        }
        head.push(byte[0]);
    }
    let text = String::from_utf8_lossy(&head).to_string();
    let line = text.lines().next().unwrap_or("").to_owned();
    requests.lock().unwrap().push(line.clone());
    let offset: usize = line
        .split("timeOffset=")
        .nth(1)
        .and_then(|t| t.split([' ', '&']).next())
        .and_then(|t| t.parse().ok())
        .unwrap_or(0);
    let from = (offset * RATE as usize).min(TOTAL_S * RATE as usize);
    let samples = sine_ints(RATE, 1, 16, 440.0, from, TOTAL_S * RATE as usize);
    let wav = wav_bytes(RATE, 1, 16, &samples);
    let ok = conn
        .write_all(
            b"HTTP/1.1 200 OK\r\nContent-Type: audio/wav\r\nTransfer-Encoding: chunked\r\n\r\n",
        )
        .is_ok();
    if !ok {
        cancelled.store(true, Ordering::SeqCst);
        return;
    }
    for (i, part) in wav.chunks(chunk).enumerate() {
        if i > 0 {
            std::thread::sleep(delay);
        }
        let mut frame = format!("{:x}\r\n", part.len()).into_bytes();
        frame.extend_from_slice(part);
        frame.extend_from_slice(b"\r\n");
        if conn.write_all(&frame).is_err() {
            cancelled.store(true, Ordering::SeqCst);
            return;
        }
    }
    let _ = conn.write_all(b"0\r\n\r\n");
    finished.store(true, Ordering::SeqCst);
}

struct Rig {
    engine: RustEngine,
    sink: Arc<CaptureSink>,
    rx: std::sync::mpsc::Receiver<AudioEvent>,
    seen: Vec<AudioEvent>,
    /// Last: the runtime outlives the engine's threads.
    _rt: tokio::runtime::Runtime,
}

impl Rig {
    fn new() -> Self {
        let rt = tokio::runtime::Runtime::new().expect("runtime");
        let transport = {
            let _g = rt.enter();
            Arc::new(ReqwestTransport::new().expect("transport"))
        };
        let fetcher = Arc::new(TransportFetcher::new(
            transport,
            rt.handle().clone(),
            vec![],
        ));
        let sink = CaptureSink::new(512, false);
        let (events, rx) = event_channel();
        let engine = RustEngine::new(
            fetcher,
            Arc::clone(&sink) as Arc<dyn swiftly_audio::PcmSink>,
            events,
            EngineConfig::default(),
        );
        Self {
            _rt: rt,
            engine,
            sink,
            rx,
            seen: Vec::new(),
        }
    }

    fn wait(&mut self, what: &str, secs: u64, pred: impl Fn(&AudioEvent) -> bool) {
        wait_for(&self.rx, &mut self.seen, what, secs, pred);
    }

    /// Number of PCM blocks the sink has taken so far.
    fn blocks(&self) -> usize {
        self.sink.cap.lock().unwrap().chunks.len()
    }

    /// Polls until a PCM block that came after the first `skip` blocks starts within `from..to` frames
    /// of the item.
    fn wait_block(&self, skip: usize, from: u64, to: u64, secs: u64) -> Instant {
        let end = Instant::now() + Duration::from_secs(secs);
        loop {
            let hit = self
                .sink
                .cap
                .lock()
                .unwrap()
                .chunks
                .iter()
                .skip(skip)
                .any(|c| c.start_frame >= from && c.start_frame < to);
            if hit {
                return Instant::now();
            }
            assert!(
                Instant::now() < end,
                "no block in {from}..{to} after {skip} blocks"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn first_block(&self, secs: u64) -> Instant {
        self.wait_block(0, 0, u64::MAX, secs)
    }
}

#[test]
fn first_sound_comes_with_the_first_chunk_not_with_the_whole_body() {
    // 16 KiB every 200 ms: the 640 KB body takes about 8 s.
    let server = SlowServer::start(16 * 1024, Duration::from_millis(200));
    let mut rig = Rig::new();
    let began = Instant::now();
    rig.engine
        .load(&mark(&server.url(), SeekMode::TimeOffset), 0.0, 1.0);
    rig.engine.play();
    rig.wait("Loaded", 10, |e| matches!(e, AudioEvent::Loaded { .. }));
    let heard = rig.first_block(10);
    let took = heard.duration_since(began);
    assert!(
        !server.finished.load(Ordering::SeqCst),
        "the body was complete before the first sound"
    );
    assert!(
        took < Duration::from_millis(1500),
        "first sound after {took:?}"
    );
    // A progressive item has no duration of its own (the metadata has it).
    assert!(
        rig.seen
            .iter()
            .any(|e| matches!(e, AudioEvent::Loaded { duration: None })),
        "{:?}",
        rig.seen
    );
    assert_eq!(server.requests().len(), 1, "{:?}", server.requests());
}

#[test]
fn seek_asks_the_server_for_the_time_and_goes_back_the_same_way() {
    let server = SlowServer::start(16 * 1024, Duration::from_millis(20));
    let mut rig = Rig::new();
    rig.engine
        .load(&mark(&server.url(), SeekMode::TimeOffset), 0.0, 1.0);
    rig.engine.play();
    rig.wait("Loaded", 10, |e| matches!(e, AudioEvent::Loaded { .. }));
    rig.first_block(10);
    let n = rig.blocks();
    rig.engine.seek(30.0);
    rig.wait_block(n, 30 * u64::from(RATE), 31 * u64::from(RATE), 10);
    let asked = server.requests();
    assert_eq!(asked.len(), 2, "{asked:?}");
    assert!(asked[1].contains("timeOffset=30"), "{asked:?}");
    let n = rig.blocks();
    rig.engine.seek(5.0);
    rig.wait_block(n, 5 * u64::from(RATE), 6 * u64::from(RATE), 10);
    // The blocks after the seek back start near 5 s, not at 30 s.
    let asked = server.requests();
    assert_eq!(asked.len(), 3, "{asked:?}");
    assert!(asked[2].contains("timeOffset=5"), "{asked:?}");
}

#[test]
fn a_server_that_cannot_be_asked_is_decoded_and_dropped_ahead_and_restarted_back() {
    let server = SlowServer::start(16 * 1024, Duration::from_millis(10));
    let mut rig = Rig::new();
    rig.engine
        .load(&mark(&server.url(), SeekMode::Discard), 0.0, 1.0);
    rig.engine.play();
    rig.wait("Loaded", 10, |e| matches!(e, AudioEvent::Loaded { .. }));
    rig.first_block(10);
    let n = rig.blocks();
    rig.engine.seek(20.0);
    rig.wait_block(n, 20 * u64::from(RATE), 21 * u64::from(RATE), 15);
    assert_eq!(server.requests().len(), 1, "{:?}", server.requests());
    let n = rig.blocks();
    rig.engine.seek(2.0);
    rig.wait_block(n, 2 * u64::from(RATE), 3 * u64::from(RATE), 15);
    let asked = server.requests();
    assert_eq!(asked.len(), 2, "{asked:?}");
    assert!(!asked[1].contains("timeOffset"), "{asked:?}");
}

#[test]
fn stop_ends_the_transfer() {
    let server = SlowServer::start(16 * 1024, Duration::from_millis(100));
    let mut rig = Rig::new();
    rig.engine
        .load(&mark(&server.url(), SeekMode::TimeOffset), 0.0, 1.0);
    rig.engine.play();
    rig.wait("Loaded", 10, |e| matches!(e, AudioEvent::Loaded { .. }));
    rig.first_block(10);
    rig.engine.stop();
    let end = Instant::now() + Duration::from_secs(4);
    while !server.cancelled.load(Ordering::SeqCst) && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(
        server.cancelled.load(Ordering::SeqCst),
        "the server kept sending after stop"
    );
    assert!(!server.finished.load(Ordering::SeqCst));
}
