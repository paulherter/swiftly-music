//! Sound output of the music engine on Windows and Linux: [`DeviceSink`] is the
//! [`swiftly_audio::PcmSink`] of these systems.
//!
//! - `select` picks the device format for a file, `convert` (`mix`, `resample`) gets the samples there.
//! - `render` is the device callback: lock-free ring, volume, click protection.
//! - `worker` is the feeder thread: pulls, keeps a stream open, follows the default device.
//! - `device` is the only part that knows cpal.
//! - [`media`]: media keys and the system's player card. [`awake`]: no sleep while music plays.
//!
//! On other systems the crate builds and reports [`OutputState::NoDevice`]; Apple and Android have
//! their own outputs and do not depend on it.

// Device formats are listed on Linux only; other systems use a part of the choice.
#![cfg_attr(not(target_os = "linux"), allow(dead_code))]

pub mod awake;
mod convert;
#[cfg(any(target_os = "windows", target_os = "linux"))]
mod device;
#[cfg(all(
    feature = "media-keys",
    any(target_os = "windows", target_os = "linux")
))]
pub mod media;
mod mix;
mod render;
mod resample;
mod select;
mod worker;

use std::sync::Arc;
use std::sync::mpsc::{Sender, channel};

use swiftly_audio::{PcmFormat, PcmReader, PcmSink};

use render::Link;
use worker::{ActiveSink, Backend, Cmd, StateSink, Worker};

pub use worker::OutputState;

/// How the output behaves.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct OutputOptions {
    /// Linux only: hand surround files to the sound server as they are. The server hides how many
    /// speakers there really are, so by default they are folded to stereo here, where the levels are
    /// known not to clip. Windows says how many there are.
    pub surround: bool,
    /// Linux only: why the computer stays awake, in the language of the app. Desktops may show it.
    pub awake_reason: String,
}

/// The output of the engine: give it to `RustEngine::new` (or `MusicCore::player_vm`).
///
/// `SWIFTLY_MUTE` in the environment keeps it silent while everything else runs as usual.
pub struct DeviceSink {
    link: Arc<Link>,
    commands: Sender<Cmd>,
    muted: bool,
}

impl DeviceSink {
    /// `on_state` is called from the output's thread and must not block. On `NoDevice` the app should
    /// pause the player (`PlayerIntent::OutputLost`) if it does not want playback to go on by itself
    /// as soon as a device appears.
    pub fn new(
        options: OutputOptions,
        on_state: impl Fn(OutputState) + Send + Sync + 'static,
    ) -> Self {
        let OutputOptions {
            surround,
            awake_reason,
        } = options;
        #[cfg(any(target_os = "windows", target_os = "linux"))]
        let backend = move || device::CpalBackend::new(surround);
        #[cfg(not(any(target_os = "windows", target_os = "linux")))]
        let backend = move || {
            let _ = surround;
            NoBackend
        };
        let muted = std::env::var_os("SWIFTLY_MUTE").is_some();
        let mut awake = awake::KeepAwake::new(awake_reason);
        Self::with_backend(
            backend,
            muted,
            Arc::new(on_state),
            Box::new(move |active| awake.update(active)),
        )
    }

    /// The backend is made on the output's thread: streams stay on the thread that opened them.
    fn with_backend<B: Backend>(
        backend: impl FnOnce() -> B + Send + 'static,
        muted: bool,
        on_state: StateSink,
        on_active: ActiveSink,
    ) -> Self {
        let link = Arc::new(Link::new(if muted { 0.0 } else { 1.0 }));
        let (commands, receiver) = channel();
        let for_worker = Arc::clone(&link);
        let _ = std::thread::Builder::new()
            .name("swiftly-audio-out".into())
            .spawn(move || Worker::new(backend(), for_worker, on_state, on_active).run(&receiver));
        Self {
            link,
            commands,
            muted,
        }
    }

    /// Volume of this app as linear amplitude (0 to 1); a slider should square or cube its position.
    pub fn set_volume(&self, volume: f32) {
        if !self.muted {
            self.link.set_volume(volume);
        }
    }

    /// How often the sound broke off since the start (the decoder or the network was too slow). Ends,
    /// seeks and changes of format do not count.
    pub fn dropouts(&self) -> u64 {
        self.link.dry()
    }
}

impl PcmSink for DeviceSink {
    fn start(&self, _format: PcmFormat, reader: PcmReader) {
        // The first block says its format itself.
        let _ = self.commands.send(Cmd::Start(Box::new(reader)));
    }
    fn stop(&self) {
        let _ = self.commands.send(Cmd::Stop);
    }
    fn set_playing(&self, playing: bool) {
        if !playing {
            // The very next callback is silent, whatever the feeder is doing.
            self.link.set_gate(false);
        }
        let _ = self.commands.send(Cmd::Playing(playing));
    }
    fn flush(&self) {
        let _ = self.commands.send(Cmd::Flush);
    }
    fn buffered_seconds(&self) -> f64 {
        self.link.buffered_seconds()
    }
}

impl Drop for DeviceSink {
    fn drop(&mut self) {
        self.link.set_gate(false);
        let _ = self.commands.send(Cmd::Quit);
    }
}

/// Systems without an output in this crate.
#[cfg(not(any(target_os = "windows", target_os = "linux")))]
struct NoBackend;

#[cfg(not(any(target_os = "windows", target_os = "linux")))]
impl Backend for NoBackend {
    type Stream = ();
    fn plan(&mut self, _: PcmFormat) -> Result<select::OutFormat, worker::OutError> {
        Err(worker::OutError::NoDevice)
    }
    fn open(&mut self, _: select::OutFormat, _: render::Renderer) -> Result<(), worker::OutError> {
        Err(worker::OutError::NoDevice)
    }
    fn forget(&mut self) {}
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    //! The whole way from a file to the device callback, with the real engine and a device made of a
    //! thread that asks for 10 ms of sound every 10 ms.

    use std::sync::Mutex;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::mpsc::Receiver;
    use std::thread::JoinHandle;
    use std::time::{Duration, Instant};

    use swiftly_audio::{AudioEngine, AudioEvent, EngineConfig, FileFetcher, RustEngine};

    use super::*;
    use crate::convert::Shape;
    use crate::mix::ChannelOrder;
    use crate::render::Renderer;
    use crate::select::{OutFormat, SampleKind};
    use crate::worker::OutError;

    type Heard = Arc<Mutex<Vec<f32>>>;

    struct Clocked(Heard);
    struct Running {
        stop: Arc<AtomicBool>,
        thread: Option<JoinHandle<()>>,
    }

    impl Drop for Running {
        fn drop(&mut self) {
            self.stop.store(true, Ordering::Release);
            if let Some(t) = self.thread.take() {
                let _ = t.join();
            }
        }
    }

    impl Backend for Clocked {
        type Stream = Running;
        fn plan(&mut self, source: PcmFormat) -> Result<OutFormat, OutError> {
            Ok(OutFormat {
                shape: Shape {
                    rate: source.rate,
                    channels: source.channels,
                    order: ChannelOrder::Wave,
                },
                sample: SampleKind::F32,
            })
        }
        fn open(&mut self, format: OutFormat, mut r: Renderer) -> Result<Running, OutError> {
            let stop = Arc::new(AtomicBool::new(false));
            let (heard, done) = (Arc::clone(&self.0), Arc::clone(&stop));
            let samples = format.shape.rate as usize / 100 * usize::from(format.shape.channels);
            let thread = std::thread::spawn(move || {
                let mut block = vec![0.0f32; samples];
                let mut next = Instant::now();
                while !done.load(Ordering::Acquire) {
                    r.render(&mut block, Duration::from_millis(10), |s| s);
                    heard.lock().unwrap().extend_from_slice(&block);
                    next += Duration::from_millis(10);
                    std::thread::sleep(next.saturating_duration_since(Instant::now()));
                }
            });
            Ok(Running {
                stop,
                thread: Some(thread),
            })
        }
        fn forget(&mut self) {}
    }

    /// 16 bit stereo WAV of `samples`.
    fn wav(rate: u32, samples: &[i16]) -> Vec<u8> {
        let data = u32::try_from(samples.len() * 2).unwrap();
        let mut v = Vec::new();
        v.extend_from_slice(b"RIFF");
        v.extend_from_slice(&(36 + data).to_le_bytes());
        v.extend_from_slice(b"WAVEfmt ");
        v.extend_from_slice(&16u32.to_le_bytes());
        v.extend_from_slice(&1u16.to_le_bytes());
        v.extend_from_slice(&2u16.to_le_bytes());
        v.extend_from_slice(&rate.to_le_bytes());
        v.extend_from_slice(&(rate * 4).to_le_bytes());
        v.extend_from_slice(&4u16.to_le_bytes());
        v.extend_from_slice(&16u16.to_le_bytes());
        v.extend_from_slice(b"data");
        v.extend_from_slice(&data.to_le_bytes());
        for s in samples {
            v.extend_from_slice(&s.to_le_bytes());
        }
        v
    }

    fn wait(events: &Receiver<AudioEvent>, what: impl Fn(&AudioEvent) -> bool) {
        let end = Instant::now() + Duration::from_secs(20);
        while let Ok(e) = events.recv_timeout(end.saturating_duration_since(Instant::now())) {
            if what(&e) {
                return;
            }
        }
        panic!("the event did not come");
    }

    #[test]
    fn a_file_reaches_the_device_bit_for_bit() {
        // No sample is zero, so the silence around the song can be told from the song.
        let samples: Vec<i16> = (0..44_100)
            .map(|n: i32| i16::try_from(1 + (n * 7919) % 30_000).unwrap())
            .collect();
        let path = std::env::temp_dir().join(format!("swiftly-out-{}.wav", std::process::id()));
        std::fs::write(&path, wav(44_100, &samples)).unwrap();
        let address = format!("file://{}", path.display().to_string().replace('\\', "/"));

        let heard: Heard = Arc::default();
        let for_device = Arc::clone(&heard);
        let sink = DeviceSink::with_backend(
            move || Clocked(for_device),
            false,
            Arc::new(|_| {}),
            Box::new(|_| {}),
        );
        let (tx, events) = channel();
        let tx = Mutex::new(tx);
        let engine = RustEngine::new(
            Arc::new(FileFetcher),
            Arc::new(sink),
            Arc::new(move |e| {
                let _ = tx.lock().unwrap().send(e);
            }),
            EngineConfig::default(),
        );
        engine.load(&address, 0.0, 1.0);
        engine.play();
        wait(&events, |e| matches!(e, AudioEvent::ItemEnded));
        // The engine is done; the output still plays what it holds.
        std::thread::sleep(Duration::from_millis(800));
        drop(engine);
        let _ = std::fs::remove_file(&path);

        let heard = heard.lock().unwrap();
        let first = heard.iter().position(|s| *s != 0.0).expect("sound");
        let want: Vec<f32> = samples.iter().map(|s| f32::from(*s) / 32_768.0).collect();
        assert!(heard.len() >= first + want.len(), "the end is missing");
        assert_eq!(heard[first..first + want.len()], want[..]);
    }
}
