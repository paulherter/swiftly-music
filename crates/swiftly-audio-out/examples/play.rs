//! Plays files one after another through the real output, for a check by ear or with `SWIFTLY_MUTE=1`
//! without sound:
//!
//! `cargo run -p swiftly-audio-out --example play -- [--seek SECONDS] [--pause] FILE...`
//!
//! `--seek` jumps there after two seconds, `--pause` pauses two seconds after three. Prints the output's
//! state, the engine's events and at the end how often the sound broke off.

use std::process::ExitCode;
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use swiftly_audio::{AudioEngine, AudioEvent, EngineConfig, FileFetcher, RustEngine};
use swiftly_audio_out::{DeviceSink, OutputOptions};

/// The `file://` address of a path (the characters an address cannot hold are escaped).
fn address(path: &str) -> std::io::Result<String> {
    let full = std::fs::canonicalize(path)?;
    let text = full.to_string_lossy();
    let text = text
        .strip_prefix(r"\\?\")
        .unwrap_or(&text)
        .replace('\\', "/");
    let mut out = String::from("file://");
    for b in text.bytes() {
        match b {
            b'%' | b'?' | b'#' => out.push_str(&format!("%{b:02X}")),
            _ if b.is_ascii() => out.push(char::from(b)),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    Ok(out)
}

fn main() -> ExitCode {
    let (mut files, mut seek, mut pause) = (Vec::new(), None, false);
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--seek" => seek = args.next().and_then(|s| s.parse::<f64>().ok()),
            "--pause" => pause = true,
            path => match address(path) {
                Ok(a) => files.push(a),
                Err(e) => {
                    eprintln!("{path}: {e}");
                    return ExitCode::FAILURE;
                }
            },
        }
    }
    let mut files = files.into_iter();
    let Some(first) = files.next() else {
        eprintln!("usage: play [--seek SECONDS] [--pause] FILE...");
        return ExitCode::FAILURE;
    };

    let sink = Arc::new(DeviceSink::new(OutputOptions::default(), |state| {
        println!("output: {state:?}");
    }));
    let (tx, events) = channel();
    let tx = Mutex::new(tx);
    let output: Arc<dyn swiftly_audio::PcmSink> = Arc::<DeviceSink>::clone(&sink);
    let engine = RustEngine::new(
        Arc::new(FileFetcher),
        output,
        Arc::new(move |event| {
            if let Ok(tx) = tx.lock() {
                let _ = tx.send(event);
            }
        }),
        EngineConfig::default(),
    );
    engine.load(&first, 0.0, 1.0);
    engine.play();
    if let Some(next) = files.next() {
        engine.preload_next(&next, 1.0);
    }

    let begun = Instant::now();
    let (mut paused, mut resumed) = (false, false);
    let mut failed = false;
    loop {
        match events.recv_timeout(Duration::from_millis(50)) {
            Ok(event) => {
                println!("{:7.2} s  {event:?}", begun.elapsed().as_secs_f64());
                match event {
                    AudioEvent::AdvancedToPreloaded => {
                        if let Some(next) = files.next() {
                            engine.preload_next(&next, 1.0);
                        }
                    }
                    AudioEvent::ItemEnded => break,
                    AudioEvent::Failed(_) => {
                        failed = true;
                        break;
                    }
                    _ => {}
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
        if begun.elapsed() > Duration::from_secs(2)
            && let Some(to) = seek.take()
        {
            engine.seek(to);
        }
        if pause && !paused && begun.elapsed() > Duration::from_secs(3) {
            paused = true;
            engine.pause();
        }
        if paused && !resumed && begun.elapsed() > Duration::from_secs(5) {
            resumed = true;
            engine.play();
        }
    }
    // The output still plays what it holds.
    std::thread::sleep(Duration::from_secs(1));
    println!("dropouts: {}", sink.dropouts());
    if failed {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}
