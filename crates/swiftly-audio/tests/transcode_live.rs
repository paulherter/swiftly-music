//! Live: time to the first sound of a server transcode on the Navidrome demo, over the plain range path
//! (the whole body first) and as a progressive stream. Needs the internet; run with `--ignored`.
//! Each run asks for a bit rate nobody asked for yet, so the server converts instead of answering from its cache.

#![allow(clippy::expect_used, clippy::unwrap_used)]

mod common;

use std::io::Write;
use std::sync::Arc;
use std::time::{Duration, Instant};

use common::*;
use swiftly_audio::{AudioEngine, AudioEvent, EngineConfig, RustEngine, TransportFetcher};
use swiftly_net::ReqwestTransport;
use swiftly_queue::progressive::{SeekMode, mark};

fn out(line: &str) {
    println!("{line}");
    if let Ok(path) = std::env::var("SWIFTLY_TIMING_LOG")
        && let Ok(mut f) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
    {
        let _ = writeln!(f, "{line}");
    }
}

fn first_sound(url: &str) -> Option<Duration> {
    let rt = tokio::runtime::Runtime::new().unwrap();
    let transport = {
        let _g = rt.enter();
        Arc::new(ReqwestTransport::new().unwrap())
    };
    let fetcher = Arc::new(TransportFetcher::new(
        transport,
        rt.handle().clone(),
        vec![],
    ));
    let sink = CaptureSink::new(512, false);
    let (events, rx) = event_channel();
    let config = EngineConfig {
        open_timeout: Duration::from_secs(90),
        ..EngineConfig::default()
    };
    let engine = RustEngine::new(
        fetcher,
        Arc::clone(&sink) as Arc<dyn swiftly_audio::PcmSink>,
        events,
        config,
    );
    let began = Instant::now();
    engine.load(url, 0.0, 1.0);
    engine.play();
    let mut got = None;
    while began.elapsed() < Duration::from_secs(100) {
        if let Ok(AudioEvent::Failed(kind)) = rx.try_recv() {
            out(&format!("   failed: {kind:?} after {:?}", began.elapsed()));
            break;
        }
        if !sink.cap.lock().unwrap().chunks.is_empty() {
            got = Some(began.elapsed());
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    engine.stop();
    drop(engine);
    got
}

#[test]
#[ignore = "needs the internet: https://demo.navidrome.org (demo/demo)"]
fn navidrome_transcode_first_sound_range_path_vs_progressive() {
    let base = "https://demo.navidrome.org/rest/stream.view?u=demo&p=demo&v=1.16.1&c=timing";
    let seed = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    for (label, id, secs) in [
        ("mp3 song 177 s", "3z5g9XFdcdXj4o6gnwtPvH", 177),
        ("flac song 289 s", "4lFYbBkBKkhvgN8K8RQnmb", 289),
    ] {
        for (i, progressive) in [false, true].into_iter().enumerate() {
            let rate = 40 + (seed % 90) + (i as u64) * 100 + secs % 7;
            let url =
                format!("{base}&id={id}&format=mp3&maxBitRate={rate}&estimateContentLength=true");
            let url = if progressive {
                mark(&url, SeekMode::TimeOffset)
            } else {
                url
            };
            let took = first_sound(&url);
            out(&format!(
                "== navidrome {label} -> mp3 {rate} kbit, {}: first sound {}",
                if progressive {
                    "progressive stream"
                } else {
                    "range path (before)"
                },
                took.map_or("NEVER".to_owned(), |t| format!("{} ms", t.as_millis()))
            ));
        }
    }
}
