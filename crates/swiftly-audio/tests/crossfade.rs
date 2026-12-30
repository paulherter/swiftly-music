//! Crossfade end to end: generated WAV files behind the local range server, the real decoder and
//! pipeline, a capturing sink. Sine tones of different frequencies stand for two songs (they are
//! uncorrelated, which is what an equal-power fade keeps level).

#![allow(clippy::expect_used, clippy::unwrap_used)]

mod common;

use std::sync::Arc;
use std::time::Duration;

use common::*;
use swiftly_audio::{AudioEngine, AudioEvent, EngineConfig, RustEngine, TransportFetcher};
use swiftly_net::ReqwestTransport;

const RATE: u32 = 44_100;

struct Rig {
    _rt: tokio::runtime::Runtime,
    server: Server,
    engine: RustEngine,
    sink: Arc<CaptureSink>,
    rx: std::sync::mpsc::Receiver<AudioEvent>,
    seen: Vec<AudioEvent>,
}

impl Rig {
    fn new(paced: bool) -> Self {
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
        let engine = RustEngine::new(fetcher, dyn_sink, events, EngineConfig::default());
        Self {
            _rt: rt,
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

    /// A tone as a stereo 16-bit WAV on the server; `amp` is a fraction of full scale.
    fn tone(&self, name: &str, rate: u32, freq: f64, amp: f64, seconds: f64) -> String {
        let frames = (f64::from(rate) * seconds) as usize;
        let full = 32768.0;
        let mut ints = Vec::with_capacity(frames * 2);
        for n in 0..frames {
            let v = (amp
                * full
                * (2.0 * std::f64::consts::PI * freq * n as f64 / f64::from(rate)).sin())
            .round() as i32;
            ints.push(v);
            ints.push(v);
        }
        self.server.put(name, wav_bytes(rate, 2, 16, &ints))
    }

    /// Plays `a` into `b` with a fade of `fade_s` seconds, until the end.
    fn play_pair(&mut self, a: &str, ga: f32, b: &str, gb: f32, fade_s: f32) {
        self.engine.set_crossfade(fade_s);
        self.engine.load(a, 0.0, ga);
        self.engine.preload_next(b, gb);
        // Paused, the decoder fills the ring (about 9 s) and waits there: the prepared song is open
        // long before the first one reaches the fade zone.
        std::thread::sleep(Duration::from_millis(300));
        self.engine.play();
        self.wait("AdvancedToPreloaded", 30, |e| {
            *e == AudioEvent::AdvancedToPreloaded
        });
        self.wait("ItemEnded", 30, |e| *e == AudioEvent::ItemEnded);
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn level_db(rms: f64, reference: f64) -> f64 {
    20.0 * (rms / reference).log10()
}

/// RMS of channel 0 per window of `win` frames.
fn window_rms(samples: &[f32], win: usize) -> Vec<f64> {
    samples
        .chunks_exact(win * 2)
        .map(|w| {
            let sum: f64 = w
                .as_chunks::<2>()
                .0
                .iter()
                .map(|f| f64::from(f[0]).powi(2))
                .sum();
            (sum / win as f64).sqrt()
        })
        .collect()
}

/// Energy of `samples` (channel 0) at `freq` (Goertzel).
fn tone_energy(samples: &[f32], rate: u32, freq: f64) -> f64 {
    let w = 2.0 * std::f64::consts::PI * freq / f64::from(rate);
    let c = 2.0 * w.cos();
    let (mut s1, mut s2) = (0.0f64, 0.0f64);
    for f in samples.as_chunks::<2>().0 {
        let s = f64::from(f[0]) + c * s1 - s2;
        s2 = s1;
        s1 = s;
    }
    let n = (samples.len() / 2) as f64;
    (s1 * s1 + s2 * s2 - c * s1 * s2) / (n * n)
}

#[test]
fn a_fade_keeps_the_level_and_shortens_the_stream_by_the_fade() {
    let mut rig = Rig::new(false);
    let a = rig.tone("a.wav", RATE, 440.0, 0.5, 14.0);
    let b = rig.tone("b.wav", RATE, 660.0, 0.5, 14.0);
    rig.play_pair(&a, 1.0, &b, 1.0, 2.0);
    let cap = rig.sink.cap.lock().expect("lock");
    let all = RATE as usize;
    assert_eq!(
        cap.samples.len(),
        (14 + 14 - 2) * all * 2,
        "A + B - fade, nothing dropped, no gap"
    );
    // The second item starts where the fade starts (12 s into the first one).
    let first: usize = cap
        .chunks
        .iter()
        .filter(|c| c.item == 1)
        .map(|c| c.frames)
        .sum();
    let second: usize = cap
        .chunks
        .iter()
        .filter(|c| c.item == 2)
        .map(|c| c.frames)
        .sum();
    assert_eq!((first, second), (12 * all, 14 * all));
    let reference = 0.5 / 2f64.sqrt();
    for (i, r) in window_rms(&cap.samples, all / 10).iter().enumerate() {
        let db = level_db(*r, reference);
        assert!(
            db.abs() < 0.5,
            "window {i} ({:.1} s): {db:.2} dB off the song level",
            i as f64 / 10.0
        );
    }
    // The tones really cross: the start is only A, the end only B.
    let head = &cap.samples[..all * 2];
    let tail = &cap.samples[cap.samples.len() - all * 2..];
    assert!(tone_energy(head, RATE, 660.0) < tone_energy(head, RATE, 440.0) * 1e-3);
    assert!(tone_energy(tail, RATE, 440.0) < tone_energy(tail, RATE, 660.0) * 1e-3);
    let from = 12 * all * 2 + all;
    let mid = &cap.samples[from..from + all * 2 / 5];
    assert!(
        tone_energy(mid, RATE, 440.0) > 0.0 && tone_energy(mid, RATE, 660.0) > 0.0,
        "both songs are heard in the middle of the fade"
    );
}

#[test]
fn replaygain_of_each_song_is_applied_before_the_mix() {
    let mut rig = Rig::new(false);
    // Both files 0.5 of full scale; the first is levelled down to 0.5x, the second stays.
    let a = rig.tone("a.wav", RATE, 440.0, 0.5, 14.0);
    let b = rig.tone("b.wav", RATE, 660.0, 0.5, 14.0);
    rig.play_pair(&a, 0.5, &b, 1.0, 2.0);
    let cap = rig.sink.cap.lock().expect("lock");
    let all = RATE as usize;
    let (ra, rb) = (0.25 / 2f64.sqrt(), 0.5 / 2f64.sqrt());
    let rms = window_rms(&cap.samples, all / 10);
    for (i, r) in rms.iter().enumerate() {
        let (lo, hi) = (level_db(*r, ra), level_db(*r, rb));
        match i {
            0..=119 => assert!(
                level_db(*r, ra).abs() < 0.3,
                "A alone, window {i}: {:.2} dB",
                level_db(*r, ra)
            ),
            140.. => assert!(
                level_db(*r, rb).abs() < 0.3,
                "B alone, window {i}: {:.2} dB",
                level_db(*r, rb)
            ),
            _ => assert!(
                lo > -0.7 && hi < 0.7,
                "fade window {i} stays between the two song levels: {lo:.2} / {hi:.2} dB"
            ),
        }
    }
    // The first fade window is still A's level (not A at the other song's gain), the last one B's.
    assert!(
        level_db(rms[120], ra).abs() < 0.7,
        "{}",
        level_db(rms[120], ra)
    );
    assert!(
        level_db(rms[139], rb).abs() < 0.7,
        "{}",
        level_db(rms[139], rb)
    );
}

#[test]
fn without_a_fade_and_with_other_formats_the_change_stays_gapless() {
    let mut rig = Rig::new(false);
    let a = rig.tone("a.wav", RATE, 440.0, 0.5, 3.0);
    let b = rig.tone("b.wav", 48_000, 660.0, 0.5, 3.0);
    // A fade is wanted, but the rates differ: the change is gapless instead.
    rig.play_pair(&a, 1.0, &b, 1.0, 2.0);
    let cap = rig.sink.cap.lock().expect("lock");
    let frames = |item: u64| {
        cap.chunks
            .iter()
            .filter(|c| c.item == item)
            .map(|c| c.frames)
            .sum::<usize>()
    };
    assert_eq!(frames(1), 3 * RATE as usize);
    assert_eq!(frames(2), 3 * 48_000);
    drop(cap);
    // Fade length 0: exact gapless, the whole of both files.
    let mut rig = Rig::new(false);
    let a = rig.tone("a.wav", RATE, 440.0, 0.5, 3.0);
    let b = rig.tone("b.wav", RATE, 660.0, 0.5, 3.0);
    rig.play_pair(&a, 1.0, &b, 1.0, 0.0);
    let cap = rig.sink.cap.lock().expect("lock");
    assert_eq!(cap.samples.len(), 6 * RATE as usize * 2);
}

#[test]
fn a_seek_in_the_incoming_song_ends_the_fade_cleanly() {
    let mut rig = Rig::new(true);
    let a = rig.tone("a.wav", RATE, 440.0, 0.5, 14.0);
    let b = rig.tone("b.wav", RATE, 660.0, 0.5, 8.0);
    rig.engine.set_crossfade(3.0);
    rig.engine.load(&a, 0.0, 1.0);
    rig.engine.preload_next(&b, 1.0);
    std::thread::sleep(Duration::from_millis(300));
    rig.engine.play();
    // The fade starts at 11 s; the reader is in it half a second later.
    rig.wait("AdvancedToPreloaded", 30, |e| {
        *e == AudioEvent::AdvancedToPreloaded
    });
    std::thread::sleep(Duration::from_millis(500));
    rig.engine.seek(4.0);
    rig.wait("ItemEnded", 30, |e| *e == AudioEvent::ItemEnded);
    std::thread::sleep(Duration::from_millis(50));
    let cap = rig.sink.cap.lock().expect("lock");
    let last = cap.chunks.last().map(|c| c.epoch).unwrap();
    let after: Vec<_> = cap.chunks.iter().filter(|c| c.epoch == last).collect();
    assert!(
        after.iter().all(|c| c.item == 2),
        "only the incoming song after the seek"
    );
    let frames: usize = after.iter().map(|c| c.frames).sum();
    assert_eq!(
        frames,
        4 * RATE as usize,
        "from 4 s to the end of the 8 s song"
    );
    let samples: Vec<f32> = after
        .iter()
        .flat_map(|c| {
            cap.samples[c.offset..c.offset + c.frames * 2]
                .iter()
                .copied()
        })
        .collect();
    assert!(
        tone_energy(&samples, RATE, 440.0) < tone_energy(&samples, RATE, 660.0) * 1e-4,
        "nothing of the outgoing song is left"
    );
    let rms = window_rms(&samples, RATE as usize / 10);
    assert!(
        rms.iter()
            .all(|r| level_db(*r, 0.5 / 2f64.sqrt()).abs() < 0.3)
    );
}

#[test]
fn a_seek_in_the_outgoing_song_before_the_fade_is_heard_cancels_it_and_it_comes_again() {
    let mut rig = Rig::new(true);
    // The ring holds ~9 s: after 1.5 s the decoder is inside the fade zone (10 s on) while the reader is early.
    let a = rig.tone("a.wav", RATE, 440.0, 0.5, 14.0);
    let b = rig.tone("b.wav", RATE, 660.0, 0.5, 8.0);
    rig.engine.set_crossfade(4.0);
    rig.engine.load(&a, 0.0, 1.0);
    rig.engine.preload_next(&b, 1.0);
    std::thread::sleep(Duration::from_millis(300));
    rig.engine.play();
    rig.wait("Playing", 10, |e| *e == AudioEvent::Playing);
    std::thread::sleep(Duration::from_millis(1500));
    rig.engine.seek(3.0);
    rig.wait("AdvancedToPreloaded", 40, |e| {
        *e == AudioEvent::AdvancedToPreloaded
    });
    rig.wait("ItemEnded", 40, |e| *e == AudioEvent::ItemEnded);
    std::thread::sleep(Duration::from_millis(50));
    let cap = rig.sink.cap.lock().expect("lock");
    let last = cap.chunks.last().map(|c| c.epoch).unwrap();
    // The incoming song is rewound and starts again as a new item (number 3).
    let frames = |item: u64| {
        cap.chunks
            .iter()
            .filter(|c| c.epoch == last && (c.item == item || (item > 1 && c.item > 1)))
            .map(|c| c.frames)
            .sum::<usize>()
    };
    // From 3 s: 7 s of the first song on its own (until the fade at 10 s), then the second song whole.
    assert_eq!(frames(1), 7 * RATE as usize);
    assert_eq!(frames(2), 8 * RATE as usize);
    assert!(
        cap.chunks
            .iter()
            .filter(|c| c.epoch == last)
            .all(|c| c.item <= 3)
    );
}

/// CPU per second of audio of the fade (decode of both songs and the mix): the same two songs once
/// without and once with a 12 s fade. Run with
/// `cargo test -p swiftly-audio --release --test crossfade cpu_of_a_fade -- --ignored --nocapture`.
#[test]
#[ignore = "benchmark"]
fn cpu_of_a_fade() {
    for rate in [44_100u32, 96_000] {
        let mut times = Vec::new();
        for fade in [0.0f32, 12.0] {
            let mut rig = Rig::new(false);
            let a = rig.tone("a.wav", rate, 440.0, 0.5, 30.0);
            let b = rig.tone("b.wav", rate, 660.0, 0.5, 30.0);
            let start = std::time::Instant::now();
            rig.play_pair(&a, 1.0, &b, 1.0, fade);
            times.push(start.elapsed().as_secs_f64() - 0.05);
        }
        let mixed = 12.0;
        println!(
            "crossfade {rate} Hz stereo: gapless {:.1} ms, with a 12 s fade {:.1} ms for 60 s / 48 s of audio; extra {:.2} ms per second of mixed audio",
            times[0] * 1000.0,
            times[1] * 1000.0,
            (times[1] - times[0]).max(0.0) * 1000.0 / mixed
        );
    }
}
