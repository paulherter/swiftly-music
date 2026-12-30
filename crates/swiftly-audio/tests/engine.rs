//! End to end: generated files behind a local range server, the real HTTP transport, the real decoder,
//! a capturing sink. Fixtures are encoded with ffmpeg when the tests run (tests that need it skip
//! with a note when it is missing).

#![allow(clippy::expect_used, clippy::unwrap_used)]

mod common;

use std::sync::Arc;
use std::time::Duration;

use common::*;
use swiftly_audio::{
    AudioEngine, AudioEvent, EngineConfig, FailKind, FetchError, RangeBody, RangeFetcher,
    RangeSource, RustEngine, SourceConfig, TransportFetcher,
};
use swiftly_net::ReqwestTransport;

struct Rig {
    rt: tokio::runtime::Runtime,
    server: Server,
    engine: RustEngine,
    sink: Arc<CaptureSink>,
    rx: std::sync::mpsc::Receiver<AudioEvent>,
    seen: Vec<AudioEvent>,
}

impl Rig {
    fn new(paced: bool, config: EngineConfig) -> Self {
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
        let sink = CaptureSink::new(1024, paced);
        let (events, rx) = event_channel();
        let dyn_sink: Arc<dyn swiftly_audio::PcmSink> = Arc::clone(&sink) as _;
        let engine = RustEngine::new(fetcher, dyn_sink, events, config);
        Self {
            rt,
            server: Server::start(),
            engine,
            sink,
            rx,
            seen: Vec::new(),
        }
    }

    fn wait(&mut self, what: &str, secs: u64, pred: impl Fn(&AudioEvent) -> bool) {
        wait_for(&self.rx, &mut self.seen, what, secs, pred);
    }

    /// Items 1 and 2 in a row (the second one preloaded), until the stream ends.
    fn play_all(&mut self, urls: &[&str]) {
        self.engine.load(urls[0], 0.0, 1.0);
        for u in &urls[1..] {
            self.engine.preload_next(u, 1.0);
        }
        self.engine.play();
        for _ in 1..urls.len() {
            self.wait("AdvancedToPreloaded", 30, |e| {
                *e == AudioEvent::AdvancedToPreloaded
            });
        }
        self.wait("ItemEnded", 30, |e| *e == AudioEvent::ItemEnded);
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn skip_without_ffmpeg() -> bool {
    if ffmpeg_available() {
        return false;
    }
    eprintln!("SKIP: ffmpeg not found");
    true
}

const RATE: u32 = 44_100;
const HALF: usize = 88_200; // 2 s

fn halves(bits: u16, rate: u32, ch: u16) -> (Vec<i32>, Vec<i32>) {
    let half = rate as usize * 2;
    (
        sine_ints(rate, ch, bits, 440.0, 0, half),
        sine_ints(rate, ch, bits, 440.0, half, 2 * half),
    )
}

fn max_abs_diff(a: &[f32], b: &[f32]) -> f32 {
    assert_eq!(a.len(), b.len(), "length differs");
    a.iter()
        .zip(b)
        .map(|(x, y)| (x - y).abs())
        .fold(0.0, f32::max)
}

#[test]
fn wav_gapless_is_exact() {
    let mut rig = Rig::new(false, EngineConfig::default());
    let (a, b) = halves(16, RATE, 2);
    let ua = rig.server.put("a.wav", wav_bytes(RATE, 2, 16, &a));
    let ub = rig.server.put("b.wav", wav_bytes(RATE, 2, 16, &b));
    rig.play_all(&[&ua, &ub]);
    let cap = rig.sink.cap.lock().expect("lock");
    let all = ints_to_f32(16, &[a.clone(), b.clone()].concat());
    assert_eq!(cap.samples.len(), all.len(), "sample count");
    assert!(max_abs_diff(&cap.samples, &all) < 1e-6);
    // The two items arrive as separate chunks of the one stream; none straddles the boundary.
    assert_eq!(cap.chunks.iter().map(|c| c.item).max(), Some(2));
    assert!(
        cap.chunks
            .iter()
            .all(|c| c.start_frame as usize + c.frames <= HALF)
    );
    drop(cap);
    assert!(rig.seen.contains(&AudioEvent::Playing));
    assert!(
        rig.seen.iter().any(
            |e| matches!(e, AudioEvent::Loaded { duration: Some(d) } if (*d - 2.0).abs() < 0.01)
        )
    );
}

#[test]
fn flac_16_and_24_bit_gapless_with_format_change() {
    if skip_without_ffmpeg() {
        return;
    }
    let dir = tmpdir("flac");
    let mut rig = Rig::new(false, EngineConfig::default());
    let (a, _) = halves(16, RATE, 2);
    let b = sine_ints(96_000, 2, 24, 1000.0, 0, 192_000);
    let fa = encode(
        &dir,
        &wav_bytes(RATE, 2, 16, &a),
        "a.flac",
        &["-c:a", "flac"],
    );
    let fb = encode(
        &dir,
        &wav_bytes(96_000, 2, 24, &b),
        "b.flac",
        &["-c:a", "flac", "-sample_fmt", "s32"],
    );
    let ua = rig.server.put("a.flac", fa);
    let ub = rig.server.put("b.flac", fb);
    rig.play_all(&[&ua, &ub]);
    let cap = rig.sink.cap.lock().expect("lock");
    let sa = cap.item_samples(1);
    let sb = cap.item_samples(2);
    assert!(
        max_abs_diff(&sa, &ints_to_f32(16, &a)) < 1e-6,
        "item 1 bit exact"
    );
    assert!(
        max_abs_diff(&sb, &ints_to_f32(24, &b)) < 1e-6,
        "item 2 bit exact"
    );
    let f1 = cap.chunks.iter().find(|c| c.item == 1).map(|c| c.format);
    let f2 = cap.chunks.iter().find(|c| c.item == 2).map(|c| c.format);
    assert_eq!(
        f1.map(|f| (f.rate, f.channels, f.bits)),
        Some((44_100, 2, 16))
    );
    assert_eq!(
        f2.map(|f| (f.rate, f.channels, f.bits)),
        Some((96_000, 2, 24))
    );
}

#[test]
fn flac_gapless_two_files_exact() {
    if skip_without_ffmpeg() {
        return;
    }
    let dir = tmpdir("flacgap");
    let mut rig = Rig::new(false, EngineConfig::default());
    let (a, b) = halves(16, RATE, 2);
    let ua = rig.server.put(
        "a.flac",
        encode(
            &dir,
            &wav_bytes(RATE, 2, 16, &a),
            "a.flac",
            &["-c:a", "flac"],
        ),
    );
    let ub = rig.server.put(
        "b.flac",
        encode(
            &dir,
            &wav_bytes(RATE, 2, 16, &b),
            "b.flac",
            &["-c:a", "flac"],
        ),
    );
    rig.play_all(&[&ua, &ub]);
    let cap = rig.sink.cap.lock().expect("lock");
    let all = ints_to_f32(16, &[a, b].concat());
    assert_eq!(cap.samples.len(), all.len());
    assert!(max_abs_diff(&cap.samples, &all) < 1e-6);
}

/// Per codec: (file name, ffmpeg output options, rate, max frames off from the exact length per item).
const LOSSY: &[(&str, &[&str], u32, usize)] = &[
    ("t.mp3", &["-c:a", "libmp3lame", "-b:a", "192k"], 44_100, 0),
    ("t.m4a", &["-c:a", "aac", "-b:a", "192k"], 44_100, 0),
    ("t-alac.m4a", &["-c:a", "alac"], 44_100, 0),
    ("t.ogg", &["-c:a", "libvorbis", "-q:a", "6"], 44_100, 0),
    ("t.opus", &["-c:a", "libopus", "-b:a", "128k"], 48_000, 0),
];

#[test]
fn every_codec_decodes_and_joins_without_a_gap() {
    if skip_without_ffmpeg() {
        return;
    }
    let dir = tmpdir("lossy");
    let mut report = Vec::new();
    let mut problems: Vec<String> = Vec::new();
    for (name, args, rate, _tol) in LOSSY {
        let mut rig = Rig::new(false, EngineConfig::default());
        let half = *rate as usize * 2;
        let (a, b) = halves(16, *rate, 2);
        let ea = encode(
            &dir,
            &wav_bytes(*rate, 2, 16, &a),
            &format!("a-{name}"),
            args,
        );
        let eb = encode(
            &dir,
            &wav_bytes(*rate, 2, 16, &b),
            &format!("b-{name}"),
            args,
        );
        let ua = rig.server.put(&format!("a-{name}"), ea);
        let ub = rig.server.put(&format!("b-{name}"), eb);
        rig.play_all(&[&ua, &ub]);
        let cap = rig.sink.cap.lock().expect("lock");
        let (n1, n2) = (cap.item_samples(1).len() / 2, cap.item_samples(2).len() / 2);
        let joined = &cap.samples;
        // Boundary: no jump larger than the tone's own slope (amplitude 0.5, 440 Hz).
        let edge = n1 * 2;
        let jump = (joined[edge] - joined[edge - 2]).abs();
        // Level of the tone in the middle of each item (a silent or missing item would show here).
        let peak = |s: &[f32]| {
            s.iter()
                .step_by(2)
                .skip(5000)
                .take(20_000)
                .fold(0.0f32, |m, v| m.max(v.abs()))
        };
        let (p1, p2) = (peak(&cap.item_samples(1)), peak(&cap.item_samples(2)));
        report.push(format!("{name}: frames {n1}+{n2} (exact {half}+{half}), boundary jump {jump:.4}, peaks {p1:.2}/{p2:.2}"));
        problems.extend(
            [
                (!rig.seen.contains(&AudioEvent::AdvancedToPreloaded))
                    .then(|| format!("{name}: no advance")),
                (!(p1 > 0.4 && p2 > 0.4)).then(|| format!("{name}: level {p1} {p2}")),
                (jump >= 0.06).then(|| format!("{name}: discontinuity {jump}")),
                (n1 != half || n2 != half)
                    .then(|| format!("{name}: lengths {n1}/{n2} instead of {half}")),
            ]
            .into_iter()
            .flatten(),
        );
    }
    eprintln!("{}", report.join("\n"));
    assert!(problems.is_empty(), "{problems:#?}");
}

#[test]
fn seek_is_exact_for_flac_and_drops_old_audio() {
    if skip_without_ffmpeg() {
        return;
    }
    let dir = tmpdir("seek");
    let mut rig = Rig::new(true, EngineConfig::default());
    // A ramp that encodes the frame number in the sample value (mono, 16 bit, wraps every 32768).
    let frames = RATE as usize * 20;
    let ramp: Vec<i32> = (0..frames).map(|n| (n % 32_768) as i32).collect();
    let url = rig.server.put(
        "ramp.flac",
        encode(
            &dir,
            &wav_bytes(RATE, 1, 16, &ramp),
            "ramp.flac",
            &["-c:a", "flac"],
        ),
    );
    rig.engine.load(&url, 0.0, 1.0);
    rig.wait("Loaded", 10, |e| matches!(e, AudioEvent::Loaded { .. }));
    rig.engine.play();
    rig.wait("Playing", 10, |e| *e == AudioEvent::Playing);
    std::thread::sleep(Duration::from_millis(300));
    for target in [12.345_f64, 3.0, 17.9] {
        let want = (target * f64::from(RATE)).round() as i64;
        rig.engine.seek(target);
        std::thread::sleep(Duration::from_millis(400));
        let cap = rig.sink.cap.lock().expect("lock");
        let last_epoch = cap.chunks.last().map(|c| c.epoch).unwrap_or(0);
        let first = cap
            .chunks
            .iter()
            .find(|c| c.epoch == last_epoch)
            .expect("chunk after seek");
        let value = (cap.samples[first.offset] * 32_768.0).round() as i64;
        let frame = first.start_frame as i64;
        // The sample value is (frame mod 32768): the stream really is where it says.
        assert_eq!(value, frame % 32_768, "content at {target}");
        assert!(
            (frame - want).abs() <= 441,
            "seek {target}: landed {frame}, wanted {want}"
        );
        // Nothing of an older epoch after the first chunk of the new one.
        let pos = cap
            .chunks
            .iter()
            .position(|c| c.epoch == last_epoch)
            .expect("pos");
        assert!(
            cap.chunks[pos..].iter().all(|c| c.epoch == last_epoch),
            "stale audio after seek"
        );
        eprintln!("seek {target}: landed at frame {frame}, wanted {want}");
    }
    // Position events carry the new position (never one from before the jump).
    std::thread::sleep(Duration::from_millis(700));
    while let Ok(e) = rig.rx.try_recv() {
        rig.seen.push(e);
    }
    let last_pos = rig.seen.iter().rev().find_map(|e| {
        if let AudioEvent::Position(p) = e {
            Some(*p)
        } else {
            None
        }
    });
    assert!(
        last_pos.is_some_and(|p| (17.8..18.9).contains(&p)),
        "last position {last_pos:?}"
    );
}

#[test]
fn pause_takes_nothing_and_gain_applies() {
    let mut rig = Rig::new(true, EngineConfig::default());
    let ints = sine_ints(RATE, 2, 16, 440.0, 0, RATE as usize * 3);
    let url = rig.server.put("s.wav", wav_bytes(RATE, 2, 16, &ints));
    rig.engine.load(&url, 0.0, 0.5);
    rig.wait("Loaded", 10, |e| matches!(e, AudioEvent::Loaded { .. }));
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(
        rig.sink.cap.lock().expect("lock").samples.len(),
        0,
        "starts paused"
    );
    rig.engine.play();
    rig.wait("Playing", 10, |e| *e == AudioEvent::Playing);
    std::thread::sleep(Duration::from_millis(300));
    rig.engine.pause();
    rig.wait("Paused", 10, |e| *e == AudioEvent::Paused);
    std::thread::sleep(Duration::from_millis(100));
    let held = rig.sink.cap.lock().expect("lock").samples.len();
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(
        rig.sink.cap.lock().expect("lock").samples.len(),
        held,
        "paused"
    );
    rig.engine.play();
    rig.wait("ItemEnded", 20, |e| *e == AudioEvent::ItemEnded);
    let cap = rig.sink.cap.lock().expect("lock");
    assert_eq!(cap.samples.len(), ints.len());
    let want: Vec<f32> = ints_to_f32(16, &ints).iter().map(|v| v * 0.5).collect();
    // Gain 0.5 everywhere (the first 10 ms have no ramp because the item started with it).
    assert!(max_abs_diff(&cap.samples, &want) < 1e-5);
}

#[test]
fn a_boosted_gain_never_leaves_full_scale() {
    let mut rig = Rig::new(true, EngineConfig::default());
    let ints = sine_ints(RATE, 2, 16, 440.0, 0, RATE as usize);
    let url = rig.server.put("b.wav", wav_bytes(RATE, 2, 16, &ints));
    rig.engine.load(&url, 0.0, 3.0);
    rig.wait("Loaded", 10, |e| matches!(e, AudioEvent::Loaded { .. }));
    rig.engine.play();
    rig.wait("ItemEnded", 20, |e| *e == AudioEvent::ItemEnded);
    let cap = rig.sink.cap.lock().expect("lock");
    assert_eq!(cap.samples.len(), ints.len());
    let want: Vec<f32> = ints_to_f32(16, &ints)
        .iter()
        .map(|v| (v * 3.0).clamp(-1.0, 1.0))
        .collect();
    assert!(max_abs_diff(&cap.samples, &want) < 1e-5);
    assert!(cap.samples.iter().all(|s| s.abs() <= 1.0));
}

#[test]
fn dropped_connections_are_retried() {
    if skip_without_ffmpeg() {
        return;
    }
    let dir = tmpdir("cut");
    let config = EngineConfig {
        source: SourceConfig {
            chunk: 32 * 1024,
            // Every request is one chunk here (the cuts below count requests).
            first_chunk: 32 * 1024,
            tail: 0,
            backoff: Duration::from_millis(20),
            ..SourceConfig::default()
        },
        ..EngineConfig::default()
    };
    let mut rig = Rig::new(false, config);
    // Noise does not compress: the file is several chunks long.
    let mut x = 12345u32;
    let noise: Vec<i32> = (0..RATE as usize * 2 * 2)
        .map(|_| {
            x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            i32::from((x >> 16) as i16)
        })
        .collect();
    let bytes = encode(
        &dir,
        &wav_bytes(RATE, 2, 16, &noise),
        "n.flac",
        &["-c:a", "flac"],
    );
    let chunks = bytes.len().div_ceil(32 * 1024);
    assert!(chunks > 8, "fixture too small: {} bytes", bytes.len());
    let url = rig.server.put("n.flac", bytes);
    {
        let mut cut = rig.server.state.cut.lock().expect("lock");
        cut.extend([1, 3, 4]);
    }
    rig.engine.load(&url, 0.0, 1.0);
    rig.engine.play();
    rig.wait("ItemEnded", 30, |e| *e == AudioEvent::ItemEnded);
    let cap = rig.sink.cap.lock().expect("lock");
    assert!(
        max_abs_diff(&cap.samples, &ints_to_f32(16, &noise)) < 1e-6,
        "all samples, in order"
    );
    assert!(
        rig.server.requests() >= chunks + 3,
        "requests {} for {} chunks",
        rig.server.requests(),
        chunks
    );
}

struct MemFetcher {
    data: Vec<u8>,
    fail_first: std::sync::atomic::AtomicUsize,
}

impl RangeFetcher for MemFetcher {
    fn fetch(&self, _url: &str, start: u64, len: u64) -> Result<RangeBody, FetchError> {
        use std::sync::atomic::Ordering::SeqCst;
        if self.fail_first.load(SeqCst) > 0 && start > 0 {
            self.fail_first.fetch_sub(1, SeqCst);
            return Err(FetchError::network());
        }
        let from = (start as usize).min(self.data.len());
        let to = (from + len as usize).min(self.data.len());
        Ok(RangeBody {
            data: self.data[from..to].to_vec(),
            total: Some(self.data.len() as u64),
        })
    }
}

#[test]
fn range_source_reads_and_seeks_like_a_file() {
    use std::io::{Read, Seek, SeekFrom};
    let data: Vec<u8> = (0..1_000_000u32)
        .map(|i| (i.wrapping_mul(2_654_435_761) >> 24) as u8)
        .collect();
    let fetcher = Arc::new(MemFetcher {
        data: data.clone(),
        fail_first: 2.into(),
    });
    let config = SourceConfig {
        chunk: 4096,
        read_ahead: 64 * 1024,
        back_keep: 8192,
        backoff: Duration::from_millis(5),
        ..SourceConfig::default()
    };
    let (mut src, _status) = RangeSource::open(fetcher, "mem://x", config).expect("open");
    let mut x = 7u64;
    let mut buf = vec![0u8; 10_000];
    for _ in 0..200 {
        x = x
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        let pos = (x >> 33) as usize % (data.len() + 100);
        let got = src.seek(SeekFrom::Start(pos as u64)).expect("seek");
        assert_eq!(got as usize, pos);
        let n = src.read(&mut buf).expect("read");
        let end = (pos + n).min(data.len());
        assert_eq!(&buf[..n], &data[pos.min(data.len())..end]);
        if pos >= data.len() {
            assert_eq!(n, 0);
        }
    }
    assert_eq!(
        src.seek(SeekFrom::End(-10)).expect("end"),
        data.len() as u64 - 10
    );
    let mut tail = Vec::new();
    src.read_to_end(&mut tail).expect("tail");
    assert_eq!(tail, &data[data.len() - 10..]);
}

#[test]
fn failures_are_classified() {
    let mut rig = Rig::new(false, EngineConfig::default());
    rig.engine
        .load(&format!("{}/missing.flac", rig.server.base), 0.0, 1.0);
    rig.wait("Failed", 10, |e| matches!(e, AudioEvent::Failed(_)));
    assert!(rig.seen.contains(&AudioEvent::Failed(FailKind::NotFound)));
    let junk = rig.server.put("junk.flac", vec![7u8; 5000]);
    rig.engine.load(&junk, 0.0, 1.0);
    rig.wait("Failed", 10, |e| {
        matches!(e, AudioEvent::Failed(FailKind::Decode))
    });
    let _ = &rig.rt;
}

#[test]
fn a_refused_connection_is_told_within_two_and_a_half_seconds() {
    // With the app's own tuning over the real transport: a port nobody listens on.
    let url = {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
        format!("http://{}/a.flac", listener.local_addr().expect("addr"))
    };
    let mut rig = Rig::new(false, EngineConfig::default());
    let began = std::time::Instant::now();
    rig.engine.load(&url, 0.0, 1.0);
    rig.wait("Failed", 20, |e| matches!(e, AudioEvent::Failed(_)));
    let took = began.elapsed();
    assert!(took < Duration::from_millis(2_500), "{took:?}");
    assert!(
        rig.seen
            .contains(&AudioEvent::Failed(FailKind::Unreachable))
    );
}

#[test]
fn a_server_that_drops_every_connection_is_unreachable_too() {
    let dropping = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
    let url = format!("http://{}/a.flac", dropping.local_addr().expect("addr"));
    std::thread::spawn(move || {
        for mut line in dropping.incoming().flatten() {
            let _ = std::io::Read::read(&mut line, &mut [0; 4096]);
        }
    });
    let mut rig = Rig::new(false, EngineConfig::default());
    rig.engine.load(&url, 0.0, 1.0);
    rig.wait("Failed", 8, |e| matches!(e, AudioEvent::Failed(_)));
    assert!(
        rig.seen
            .contains(&AudioEvent::Failed(FailKind::Unreachable)),
        "{:?}",
        rig.seen
    );
}

#[test]
fn a_connection_that_takes_four_seconds_still_plays_the_song() {
    let mut rig = Rig::new(false, EngineConfig::default());
    let ints = sine_ints(RATE, 1, 16, 440.0, 0, RATE as usize);
    let url = rig.server.put("slow.wav", wav_bytes(RATE, 1, 16, &ints));
    // A line in front of the server that lets nothing through for the first four seconds.
    let server = rig.server.base.trim_start_matches("http://").to_owned();
    let line = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
    let slow = url.replace(&server, &line.local_addr().expect("addr").to_string());
    let began = std::time::Instant::now();
    std::thread::spawn(move || {
        for near in line.incoming().flatten() {
            let server = server.clone();
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_secs(4).saturating_sub(began.elapsed()));
                let far = std::net::TcpStream::connect(server).expect("server");
                let (mut a, mut b) = (near.try_clone().expect("a"), far.try_clone().expect("b"));
                std::thread::spawn(move || std::io::copy(&mut a, &mut b));
                let (mut near, mut far) = (near, far);
                let _ = std::io::copy(&mut far, &mut near);
                let _ = near.shutdown(std::net::Shutdown::Both);
            });
        }
    });
    rig.engine.load(&slow, 0.0, 1.0);
    rig.engine.play();
    rig.wait("ItemEnded", 20, |e| *e == AudioEvent::ItemEnded);
    assert!(began.elapsed() >= Duration::from_secs(4));
    assert!(
        !rig.seen.iter().any(|e| matches!(e, AudioEvent::Failed(_))),
        "{:?}",
        rig.seen
    );
    assert_eq!(rig.sink.cap.lock().expect("lock").samples.len(), ints.len());
}

#[test]
fn seek_after_the_decoder_reached_the_end_still_works() {
    let mut rig = Rig::new(true, EngineConfig::default());
    let ints = sine_ints(RATE, 1, 16, 440.0, 0, RATE as usize * 3);
    let url = rig.server.put("s.wav", wav_bytes(RATE, 1, 16, &ints));
    rig.engine.load(&url, 0.0, 1.0);
    rig.engine.play();
    rig.wait("Playing", 10, |e| *e == AudioEvent::Playing);
    // The whole file sits in the ring by now; the end of the stream is already marked.
    std::thread::sleep(Duration::from_millis(500));
    rig.engine.seek(1.0);
    rig.wait("ItemEnded", 20, |e| *e == AudioEvent::ItemEnded);
    let cap = rig.sink.cap.lock().expect("lock");
    let last = cap.chunks.last().map(|c| c.epoch).unwrap_or(0);
    let after: usize = cap
        .chunks
        .iter()
        .filter(|c| c.epoch == last)
        .map(|c| c.frames)
        .sum();
    assert_eq!(
        after,
        RATE as usize * 2,
        "plays the rest from 1.0 s to the end"
    );
}

#[test]
fn load_of_the_preloaded_url_reuses_the_open_item() {
    let mut rig = Rig::new(false, EngineConfig::default());
    let ints = sine_ints(RATE, 2, 16, 440.0, 0, RATE as usize);
    let a = rig.server.put("a.wav", wav_bytes(RATE, 2, 16, &ints));
    let b = rig.server.put("b.wav", wav_bytes(RATE, 2, 16, &ints));
    rig.engine.load(&a, 0.0, 1.0);
    rig.wait("Loaded", 10, |e| matches!(e, AudioEvent::Loaded { .. }));
    rig.engine.preload_next(&b, 1.0);
    std::thread::sleep(Duration::from_millis(500));
    let before = rig.server.requests();
    rig.engine.load(&b, 0.0, 1.0); // a manual "next"
    rig.wait("Loaded", 10, |e| matches!(e, AudioEvent::Loaded { .. }));
    rig.engine.play();
    rig.wait("ItemEnded", 10, |e| *e == AudioEvent::ItemEnded);
    assert_eq!(
        rig.server.requests(),
        before,
        "no new request for the preloaded item"
    );
    let cap = rig.sink.cap.lock().expect("lock");
    assert_eq!(cap.samples.len(), ints.len());
}

#[test]
fn seek_in_the_tail_after_the_decoder_took_over_the_next_item_stays_in_the_running_item() {
    let mut rig = Rig::new(true, EngineConfig::default());
    let ints = sine_ints(RATE, 1, 16, 440.0, 0, RATE as usize * 3);
    let a = rig.server.put("a.wav", wav_bytes(RATE, 1, 16, &ints));
    let b = rig.server.put("b.wav", wav_bytes(RATE, 1, 16, &ints));
    rig.engine.load(&a, 0.0, 1.0);
    rig.engine.preload_next(&b, 1.0);
    rig.engine.play();
    rig.wait("Playing", 10, |e| *e == AudioEvent::Playing);
    // Both files fit in the ring: the decoder is long in the second one while the reader is still early in the first.
    std::thread::sleep(Duration::from_millis(800));
    rig.engine.seek(2.5);
    rig.wait("AdvancedToPreloaded", 20, |e| {
        *e == AudioEvent::AdvancedToPreloaded
    });
    rig.wait("ItemEnded", 20, |e| *e == AudioEvent::ItemEnded);
    let cap = rig.sink.cap.lock().expect("lock");
    let last = cap.chunks.last().map(|c| c.epoch).unwrap_or(0);
    let mut per_item: Vec<(u64, usize)> = Vec::new();
    for c in cap.chunks.iter().filter(|c| c.epoch == last) {
        match per_item.last_mut() {
            Some((i, n)) if *i == c.item => *n += c.frames,
            _ => per_item.push((c.item, c.frames)),
        }
    }
    assert_eq!(per_item.len(), 2, "two items after the seek: {per_item:?}");
    assert_eq!(
        per_item[0].1,
        RATE as usize / 2,
        "the rest of the first item from 2.5 s"
    );
    assert_eq!(
        per_item[1].1,
        RATE as usize * 3,
        "then the whole second item"
    );
}

/// Position events seen after `from` in `seen`, in order.
fn positions_after(seen: &[AudioEvent], from: usize) -> Vec<f64> {
    seen[from..]
        .iter()
        .filter_map(|e| match e {
            AudioEvent::Position(p) => Some(*p),
            _ => None,
        })
        .collect()
}

/// Drains events for `ms` milliseconds into `seen`.
fn collect_for(rig: &mut Rig, ms: u64) {
    let end = std::time::Instant::now() + Duration::from_millis(ms);
    while let Some(left) = end.checked_duration_since(std::time::Instant::now()) {
        if let Ok(e) = rig.rx.recv_timeout(left) {
            rig.seen.push(e);
        }
    }
}

#[test]
fn position_events_follow_the_new_item_after_an_automatic_change() {
    let mut rig = Rig::new(true, EngineConfig::default());
    let ints = sine_ints(RATE, 1, 16, 440.0, 0, RATE as usize * 3);
    let a = rig.server.put("a.wav", wav_bytes(RATE, 1, 16, &ints));
    let b = rig.server.put("b.wav", wav_bytes(RATE, 1, 16, &ints));
    rig.engine.load(&a, 0.0, 1.0);
    rig.engine.preload_next(&b, 1.0);
    rig.engine.play();
    rig.wait("AdvancedToPreloaded", 20, |e| {
        *e == AudioEvent::AdvancedToPreloaded
    });
    let from = rig.seen.len();
    collect_for(&mut rig, 1000);
    let after = positions_after(&rig.seen, from);
    assert!(
        !after.is_empty(),
        "a Position event for the new item within 1 s (interval 500 ms): {after:?}"
    );
    assert!(
        after.iter().all(|p| *p < 1.5),
        "positions belong to the new item (near 0), not to the old one: {after:?}"
    );
}

#[test]
fn position_events_follow_a_seek_and_a_load_at_an_offset() {
    let mut rig = Rig::new(true, EngineConfig::default());
    let ints = sine_ints(RATE, 1, 16, 440.0, 0, RATE as usize * 6);
    let a = rig.server.put("a.wav", wav_bytes(RATE, 1, 16, &ints));
    rig.engine.load(&a, 0.0, 1.0);
    rig.engine.play();
    rig.wait("Playing", 10, |e| *e == AudioEvent::Playing);
    collect_for(&mut rig, 300);
    let from = rig.seen.len();
    rig.engine.seek(4.0);
    collect_for(&mut rig, 1000);
    let after = positions_after(&rig.seen, from);
    assert!(
        after.iter().any(|p| (3.9..5.2).contains(p)),
        "Position events near the seek target: {after:?}"
    );
    // A restore: load at an offset, then play.
    let mut rig = Rig::new(true, EngineConfig::default());
    let a = rig.server.put("a.wav", wav_bytes(RATE, 1, 16, &ints));
    rig.engine.load(&a, 2.0, 1.0);
    rig.wait("Loaded", 10, |e| matches!(e, AudioEvent::Loaded { .. }));
    rig.engine.play();
    rig.wait("Playing", 10, |e| *e == AudioEvent::Playing);
    let from = rig.seen.len();
    collect_for(&mut rig, 1000);
    let after = positions_after(&rig.seen, from);
    assert!(
        !after.is_empty() && after.iter().all(|p| (1.9..3.5).contains(p)),
        "Position events from the restored offset: {after:?}"
    );
}

/// A converted MP3 stream has no gapless tag: the encoder and decoder delay (1105 frames) must not play as
/// silence in front of the song, and the padded last frame must not play after it. Two songs in a row
/// join without a gap.
#[test]
fn converted_mp3_stream_has_no_silence_at_head_or_tail() {
    if skip_without_ffmpeg() {
        return;
    }
    let dir = tmpdir("mp3conv");
    let mut rig = Rig::new(false, EngineConfig::default());
    let len = RATE as usize * 3;
    let ints = sine_ints(RATE, 2, 16, 440.0, 0, len);
    let mp3 = encode(
        &dir,
        &wav_bytes(RATE, 2, 16, &ints),
        "c.mp3",
        &["-c:a", "libmp3lame", "-b:a", "192k", "-write_xing", "0"],
    );
    // As Jellyfin sends it: read from the file while it is still written. Its header already names the encoder delay, the
    // number of frames, the size and the padding come in at the end and are 0 until then.
    let mut growing = encode(
        &dir,
        &wav_bytes(RATE, 2, 16, &ints),
        "d.mp3",
        &["-c:a", "libmp3lame", "-b:a", "192k"],
    );
    let tag = growing
        .windows(4)
        .position(|w| w == b"Info" || w == b"Xing")
        .expect("a header");
    growing[tag + 8..tag + 16].fill(0);
    growing[tag + 142] &= 0xf0;
    growing[tag + 143] = 0;
    let ua = rig.server.put("c1.mp3", mp3);
    let ub = rig.server.put("c2.mp3", growing);
    let mark = |u: &str| {
        swiftly_queue::progressive::mark_with_length(
            u,
            swiftly_queue::progressive::SeekMode::Discard,
            Some(3000),
        )
    };
    rig.play_all(&[&mark(&ua), &mark(&ub)]);
    // Copied, so that nothing holds the lock when a check fails and the rig is taken down.
    let items = [1, 2].map(|item| (item, rig.sink.cap.lock().expect("lock").item_samples(item)));
    for (item, s) in items {
        assert_eq!(s.len() / 2, len, "item {item} has exactly the song length");
        let first = (0..len).find(|i| s[2 * i].abs() > 0.05).expect("sound");
        assert!(
            first < 100,
            "item {item}: sound starts at once, not after {first} frames"
        );
        // Cut too much at the start, and the padding of the last frame would be heard here.
        let last = (0..len).rfind(|i| s[2 * i].abs() > 0.05).expect("sound");
        assert!(
            last > len - 100,
            "item {item}: sound up to the end, not only up to frame {last} of {len}"
        );
    }
}
