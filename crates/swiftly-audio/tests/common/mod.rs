#![allow(dead_code, clippy::expect_used, clippy::unwrap_used)]
//! Test support: a tiny HTTP range server, a capturing PCM sink and fixture generation.

use std::collections::{HashMap, HashSet};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use swiftly_audio::{AudioEvent, PcmFormat, PcmReader, PcmSink};

// ---------------------------------------------------------------- HTTP range server

#[derive(Default)]
pub struct ServerState {
    pub files: Mutex<HashMap<String, Arc<Vec<u8>>>>,
    pub requests: AtomicUsize,
    /// Request numbers (0-based, over all files) whose body is cut in half.
    pub cut: Mutex<HashSet<usize>>,
    /// Answer 200 with the whole body and ignore ranges.
    pub ignore_ranges: AtomicBool,
}

pub struct Server {
    pub base: String,
    pub state: Arc<ServerState>,
}

impl Server {
    pub fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let base = format!("http://{}", listener.local_addr().expect("addr"));
        let state = Arc::new(ServerState::default());
        let st = Arc::clone(&state);
        std::thread::spawn(move || {
            for conn in listener.incoming().flatten() {
                let st = Arc::clone(&st);
                std::thread::spawn(move || serve(conn, &st));
            }
        });
        Self { base, state }
    }

    pub fn put(&self, name: &str, data: Vec<u8>) -> String {
        self.state
            .files
            .lock()
            .expect("lock")
            .insert(format!("/{name}"), Arc::new(data));
        format!("{}/{name}", self.base)
    }

    pub fn requests(&self) -> usize {
        self.state.requests.load(Ordering::SeqCst)
    }
}

fn serve(mut conn: TcpStream, st: &ServerState) {
    let mut buf = Vec::new();
    let mut tmp = [0u8; 2048];
    while !buf.windows(4).any(|w| w == b"\r\n\r\n") {
        match conn.read(&mut tmp) {
            Ok(0) | Err(_) => return,
            Ok(n) => buf.extend_from_slice(&tmp[..n]),
        }
    }
    let head = String::from_utf8_lossy(&buf).to_string();
    let path = head
        .lines()
        .next()
        .and_then(|l| l.split(' ').nth(1))
        .unwrap_or("/")
        .to_string();
    let range = head.lines().find_map(|l| {
        let (n, v) = l.split_once(':')?;
        n.eq_ignore_ascii_case("range")
            .then(|| v.trim().to_string())
    });
    let n = st.requests.fetch_add(1, Ordering::SeqCst);
    let file = st.files.lock().expect("lock").get(&path).cloned();
    let Some(file) = file else {
        let _ = conn
            .write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
        return;
    };
    let total = file.len() as u64;
    let cut = st.cut.lock().expect("lock").contains(&n);
    let (status, from, to) = match range.as_deref().and_then(|r| r.strip_prefix("bytes=")) {
        Some(r) if !st.ignore_ranges.load(Ordering::SeqCst) => {
            let (a, b) = r.split_once('-').unwrap_or((r, ""));
            // `bytes=-N`: the last N bytes.
            let (a, b): (u64, u64) = if a.is_empty() {
                let n: u64 = b.parse().unwrap_or(0);
                (total.saturating_sub(n), total - 1)
            } else {
                (a.parse().unwrap_or(0), b.parse().unwrap_or(total - 1))
            };
            if a >= total {
                let _ = conn.write_all(
                    format!("HTTP/1.1 416 Range Not Satisfiable\r\nContent-Range: bytes */{total}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").as_bytes(),
                );
                return;
            }
            ("206 Partial Content", a, b.min(total - 1))
        }
        _ => ("200 OK", 0, total - 1),
    };
    let body = &file[from as usize..=to as usize];
    let mut head = format!(
        "HTTP/1.1 {status}\r\nContent-Type: application/octet-stream\r\nAccept-Ranges: bytes\r\nContent-Length: {}\r\nConnection: close\r\n",
        body.len()
    );
    if status.starts_with("206") {
        head.push_str(&format!("Content-Range: bytes {from}-{to}/{total}\r\n"));
    }
    head.push_str("\r\n");
    let _ = conn.write_all(head.as_bytes());
    if cut {
        let _ = conn.write_all(&body[..body.len() / 2]);
        let _ = conn.flush();
        return; // closes the connection with half of the promised body
    }
    let _ = conn.write_all(body);
}

// ---------------------------------------------------------------- capturing sink

#[derive(Debug, Clone, Copy)]
pub struct ChunkRec {
    pub epoch: u64,
    pub item: u64,
    pub format: PcmFormat,
    pub start_frame: u64,
    pub frames: usize,
    /// Index of the chunk's first sample in `Capture::samples`.
    pub offset: usize,
}

#[derive(Default)]
pub struct Capture {
    pub samples: Vec<f32>,
    pub chunks: Vec<ChunkRec>,
    pub starts: usize,
    pub stops: usize,
}

impl Capture {
    /// Samples of one item (by running item number).
    pub fn item_samples(&self, item: u64) -> Vec<f32> {
        let mut out = Vec::new();
        for c in self.chunks.iter().filter(|c| c.item == item) {
            let n = c.frames * usize::from(c.format.channels);
            out.extend_from_slice(&self.samples[c.offset..c.offset + n]);
        }
        out
    }
}

pub struct CaptureSink {
    pub cap: Arc<Mutex<Capture>>,
    stop: Arc<AtomicBool>,
    block: usize,
    paced: bool,
}

impl CaptureSink {
    /// `paced`: sleep as long as each block lasts (plays in real time, like a device).
    pub fn new(block: usize, paced: bool) -> Arc<Self> {
        Arc::new(Self {
            cap: Arc::default(),
            stop: Arc::new(AtomicBool::new(false)),
            block,
            paced,
        })
    }
}

impl PcmSink for CaptureSink {
    fn start(&self, _format: PcmFormat, reader: PcmReader) {
        self.stop.store(false, Ordering::SeqCst);
        self.cap.lock().expect("lock").starts += 1;
        let (cap, stop, block, paced) = (
            Arc::clone(&self.cap),
            Arc::clone(&self.stop),
            self.block,
            self.paced,
        );
        std::thread::spawn(move || {
            let mut buf = vec![0.0f32; block * 8];
            while !stop.load(Ordering::SeqCst) {
                let info = reader.pull_into(&mut buf, block);
                if info.frames == 0 {
                    std::thread::sleep(Duration::from_millis(1));
                    continue;
                }
                let n = info.frames * usize::from(info.format.channels);
                let sleep = paced.then(|| {
                    Duration::from_secs_f64(info.frames as f64 / f64::from(info.format.rate))
                });
                let Ok(mut c) = cap.lock() else { return };
                let offset = c.samples.len();
                c.samples.extend_from_slice(&buf[..n]);
                c.chunks.push(ChunkRec {
                    epoch: info.track_epoch,
                    item: info.item,
                    format: info.format,
                    start_frame: info.start_frame,
                    frames: info.frames,
                    offset,
                });
                drop(c);
                if let Some(d) = sleep {
                    std::thread::sleep(d);
                }
            }
        });
    }
    fn stop(&self) {
        self.stop.store(true, Ordering::SeqCst);
        self.cap.lock().expect("lock").stops += 1;
    }
}

// ---------------------------------------------------------------- events

pub fn event_channel() -> (swiftly_audio::EventSink, Receiver<AudioEvent>) {
    let (tx, rx) = channel();
    let tx = Mutex::new(tx);
    (
        Arc::new(move |e| {
            let _ = tx.lock().expect("lock").send(e);
        }),
        rx,
    )
}

/// Waits for an event that matches; returns everything seen up to and including it.
pub fn wait_for(
    rx: &Receiver<AudioEvent>,
    seen: &mut Vec<AudioEvent>,
    what: &str,
    secs: u64,
    pred: impl Fn(&AudioEvent) -> bool,
) {
    let end = Instant::now() + Duration::from_secs(secs);
    loop {
        let left = end.saturating_duration_since(Instant::now());
        match rx.recv_timeout(left) {
            Ok(e) => {
                seen.push(e);
                if pred(&e) {
                    return;
                }
            }
            Err(_) => panic!("timeout waiting for {what}; events so far: {seen:?}"),
        }
    }
}

// ---------------------------------------------------------------- fixtures

/// Writes a PCM WAV (16 or 24 bit) from integer samples (interleaved).
pub fn wav_bytes(rate: u32, channels: u16, bits: u16, samples: &[i32]) -> Vec<u8> {
    let bytes = usize::from(bits / 8);
    let data_len = samples.len() * bytes;
    let mut v = Vec::with_capacity(44 + data_len);
    v.extend_from_slice(b"RIFF");
    v.extend_from_slice(&(36 + data_len as u32).to_le_bytes());
    v.extend_from_slice(b"WAVEfmt ");
    v.extend_from_slice(&16u32.to_le_bytes());
    v.extend_from_slice(&1u16.to_le_bytes());
    v.extend_from_slice(&channels.to_le_bytes());
    v.extend_from_slice(&rate.to_le_bytes());
    v.extend_from_slice(&(rate * u32::from(channels) * bytes as u32).to_le_bytes());
    v.extend_from_slice(&(channels * bytes as u16).to_le_bytes());
    v.extend_from_slice(&bits.to_le_bytes());
    v.extend_from_slice(b"data");
    v.extend_from_slice(&(data_len as u32).to_le_bytes());
    for s in samples {
        v.extend_from_slice(&s.to_le_bytes()[..bytes]);
    }
    v
}

/// Integer sine (amplitude 0.5 of full scale) for frames `from..to` of a continuous tone.
pub fn sine_ints(
    rate: u32,
    channels: u16,
    bits: u16,
    freq: f64,
    from: usize,
    to: usize,
) -> Vec<i32> {
    let full = f64::from(1u32 << (bits - 1));
    let mut out = Vec::with_capacity((to - from) * usize::from(channels));
    for n in from..to {
        let v =
            (0.5 * full * (2.0 * std::f64::consts::PI * freq * n as f64 / f64::from(rate)).sin())
                .round();
        for _ in 0..channels {
            out.push(v as i32);
        }
    }
    out
}

pub fn ints_to_f32(bits: u16, s: &[i32]) -> Vec<f32> {
    let full = f64::from(1u32 << (bits - 1));
    s.iter().map(|v| (f64::from(*v) / full) as f32).collect()
}

pub fn tmpdir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("swiftly-audio-{tag}-{}", std::process::id()));
    std::fs::create_dir_all(&d).expect("tmpdir");
    d
}

pub fn ffmpeg_available() -> bool {
    Command::new("ffmpeg")
        .arg("-version")
        .output()
        .is_ok_and(|o| o.status.success())
}

/// Converts `wav` with ffmpeg; `args` are the output options. Returns the encoded bytes.
pub fn encode(dir: &Path, wav: &[u8], name: &str, args: &[&str]) -> Vec<u8> {
    let input = dir.join(format!("{name}.in.wav"));
    let output = dir.join(name);
    std::fs::write(&input, wav).expect("write wav");
    let status = Command::new("ffmpeg")
        .args(["-v", "error", "-y", "-i"])
        .arg(&input)
        .args(args)
        .arg(&output)
        .status()
        .expect("run ffmpeg");
    assert!(status.success(), "ffmpeg failed for {name}");
    std::fs::read(&output).expect("read encoded")
}
