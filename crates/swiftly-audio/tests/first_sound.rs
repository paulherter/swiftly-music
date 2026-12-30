//! Time to the first sound is the number of serial round trips before the probe is done. A fetcher with a
//! fixed latency counts what the source asks for: the probe's jumps (end of file for tags, back to the
//! start) must cost no second trip, and a song on the device needs no network at all.

#![allow(clippy::expect_used, clippy::unwrap_used)]

mod common;

use std::io::{Read, Seek, SeekFrom};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use common::*;
use swiftly_audio::{
    AudioEngine, AudioEvent, EngineConfig, FailKind, FetchError, FileFetcher, RangeBody,
    RangeFetcher, RangeSource, RustEngine, SchemeFetcher, SourceConfig,
};

const RATE: u32 = 44_100;

/// A file in memory behind a fixed latency; every call is written down.
struct Slow {
    data: Vec<u8>,
    latency: Duration,
    calls: Mutex<Vec<String>>,
}

impl Slow {
    fn new(data: Vec<u8>, latency: Duration) -> Arc<Self> {
        Arc::new(Self {
            data,
            latency,
            calls: Mutex::default(),
        })
    }
    fn note(&self, line: String) {
        self.calls.lock().unwrap().push(line);
    }
    fn starts(&self) -> Vec<u64> {
        self.calls
            .lock()
            .unwrap()
            .iter()
            .filter_map(|c| c.strip_prefix("range ")?.parse().ok())
            .collect()
    }
}

impl RangeFetcher for Slow {
    fn fetch(&self, _url: &str, start: u64, len: u64) -> Result<RangeBody, FetchError> {
        self.note(format!("range {start}"));
        std::thread::sleep(self.latency);
        let from = (start as usize).min(self.data.len());
        let to = (from + len as usize).min(self.data.len());
        Ok(RangeBody {
            data: self.data[from..to].to_vec(),
            total: Some(self.data.len() as u64),
        })
    }
    fn fetch_suffix(&self, _url: &str, len: u64) -> Result<RangeBody, FetchError> {
        self.note("suffix".to_owned());
        std::thread::sleep(self.latency);
        let from = self.data.len().saturating_sub(len as usize);
        Ok(RangeBody {
            data: self.data[from..].to_vec(),
            total: Some(self.data.len() as u64),
        })
    }
}

fn noise_wav() -> Vec<u8> {
    let mut x = 99u32;
    let noise: Vec<i32> = (0..RATE as usize * 2 * 3)
        .map(|_| {
            x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            i32::from((x >> 16) as i16 / 8)
        })
        .collect();
    wav_bytes(RATE, 2, 16, &noise)
}

/// Opens `data` as the engine does and returns the time until `Loaded`.
fn time_to_loaded(fetcher: Arc<dyn RangeFetcher>, url: &str) -> Duration {
    let sink = CaptureSink::new(1024, false);
    let (events, rx) = event_channel();
    let engine = RustEngine::new(fetcher, sink, events, EngineConfig::default());
    let began = Instant::now();
    engine.load(url, 0.0, 1.0);
    engine.play();
    let mut seen = Vec::new();
    wait_for(&rx, &mut seen, "Loaded", 20, |e| {
        matches!(e, AudioEvent::Loaded { .. })
    });
    let took = began.elapsed();
    wait_for(&rx, &mut seen, "Playing", 20, |e| *e == AudioEvent::Playing);
    took
}

#[test]
fn every_container_opens_in_one_round_trip() {
    if !ffmpeg_available() {
        eprintln!("SKIP: ffmpeg not found");
        return;
    }
    let dir = tmpdir("first-sound");
    let wav = noise_wav();
    let latency = Duration::from_millis(80);
    let cases: [(&str, &[&str]); 3] = [
        // ID3v1 at the end: the probe jumps to the last 128 bytes and back.
        (
            "a.mp3",
            &[
                "-c:a",
                "libmp3lame",
                "-b:a",
                "128k",
                "-write_id3v1",
                "1",
                "-id3v2_version",
                "0",
            ],
        ),
        // `moov` at the end of the file (ffmpeg's default): the probe walks to it and back.
        ("a.m4a", &["-c:a", "aac", "-b:a", "128k"]),
        // The length is asked with `SeekFrom::End(0)`.
        ("a.flac", &["-c:a", "flac"]),
    ];
    for (name, args) in cases {
        let bytes = encode(&dir, &wav, name, args);
        let slow = Slow::new(bytes, latency);
        let took = time_to_loaded(Arc::clone(&slow) as Arc<dyn RangeFetcher>, name);
        let starts = slow.starts();
        // A round trip is 80 ms; before the fix the probe took four to eight of them.
        assert!(
            took < latency * 3,
            "{name}: {took:?}, calls {:?}",
            slow.calls.lock().unwrap()
        );
        let mut seen = std::collections::HashSet::new();
        for s in starts.iter().filter(|s| **s < 2_000_000) {
            assert!(
                seen.insert(*s),
                "{name}: offset {s} fetched twice: {starts:?}"
            );
        }
    }
}

#[test]
fn a_probe_that_jumps_to_the_end_and_back_fetches_the_start_once() {
    let data: Vec<u8> = (0..2_000_000u32).map(|i| (i >> 3) as u8).collect();
    let slow = Slow::new(data.clone(), Duration::from_millis(5));
    let (mut src, _s) = RangeSource::open(
        Arc::clone(&slow) as Arc<dyn RangeFetcher>,
        "x",
        SourceConfig::default(),
    )
    .expect("open");
    let mut head = vec![0u8; 3000];
    src.read_exact(&mut head).expect("head");
    // The length (`End(0)`), the tag at the end, the start again, the end again.
    assert_eq!(src.seek(SeekFrom::End(0)).unwrap(), data.len() as u64);
    assert_eq!(
        src.seek(SeekFrom::End(-128)).unwrap(),
        data.len() as u64 - 128
    );
    let mut tag = vec![0u8; 128];
    src.read_exact(&mut tag).expect("tag");
    assert_eq!(tag, data[data.len() - 128..]);
    src.seek(SeekFrom::Start(0)).unwrap();
    let mut again = vec![0u8; 3000];
    src.read_exact(&mut again).expect("again");
    assert_eq!(again, head);
    assert_eq!(head, data[..3000]);
    let calls = slow.calls.lock().unwrap().clone();
    assert_eq!(
        calls.iter().filter(|c| *c == "range 0").count(),
        1,
        "the start is fetched once: {calls:?}"
    );
    assert_eq!(
        calls.iter().filter(|c| *c == "suffix").count(),
        1,
        "the end is fetched once: {calls:?}"
    );
    assert!(
        !calls.iter().any(|c| c.starts_with("range 19")),
        "no range request for the tag, the suffix answered it: {calls:?}"
    );
}

#[test]
fn a_source_without_suffix_support_still_reads_the_end() {
    struct NoSuffix(Arc<Slow>);
    impl RangeFetcher for NoSuffix {
        fn fetch(&self, u: &str, s: u64, l: u64) -> Result<RangeBody, FetchError> {
            self.0.fetch(u, s, l)
        }
    }
    let data: Vec<u8> = (0..900_000u32).map(|i| (i % 251) as u8).collect();
    let fetcher = Arc::new(NoSuffix(Slow::new(data.clone(), Duration::from_millis(1))));
    let (mut src, _s) = RangeSource::open(fetcher, "x", SourceConfig::default()).expect("open");
    src.seek(SeekFrom::End(-1000)).unwrap();
    let mut tail = Vec::new();
    src.read_to_end(&mut tail).expect("tail");
    assert_eq!(tail, data[data.len() - 1000..]);
    src.seek(SeekFrom::Start(10)).unwrap();
    let mut head = vec![0u8; 100];
    src.read_exact(&mut head).expect("head");
    assert_eq!(head, data[10..110]);
}

#[test]
fn a_song_on_the_device_plays_from_the_disk_without_a_network() {
    let dir = tmpdir("first-sound-file");
    let path = dir.join("one two.wav");
    std::fs::write(&path, noise_wav()).expect("write");
    let url = format!("file://{}", path.to_string_lossy().replace(' ', "%20"));
    assert_eq!(FileFetcher::path_of(&url).as_deref(), Some(path.as_path()));
    // The network side must never be asked.
    struct Never;
    impl RangeFetcher for Never {
        fn fetch(&self, _: &str, _: u64, _: u64) -> Result<RangeBody, FetchError> {
            Err(FetchError::permanent(FailKind::Other))
        }
    }
    let took = time_to_loaded(Arc::new(SchemeFetcher::new(Arc::new(Never))), &url);
    assert!(took < Duration::from_millis(300), "{took:?}");
}
