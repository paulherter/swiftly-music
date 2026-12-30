//! [`RustEngine`]: the [`AudioEngine`] seam implemented on the PCM pipeline. A platform only supplies
//! a [`PcmSink`].

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::{Duration, Instant};

use swiftly_queue::player::{AudioEngine, AudioEvent, FailKind};

use crate::Notice;
use crate::pcm::{PcmFormat, PcmReader, Shared, pipe};
use crate::pipeline::{Cmd, Pipeline};
use crate::source::{RangeFetcher, SourceConfig};

/// What a platform implements: a thin output for the PCM stream.
///
/// Contract (see the crate notes for the full text):
/// - `start` is called when an item has opened and the sink is not running. The sink keeps `reader` and
///   calls [`PcmReader::pull_into`] from its render callback or feeder thread, as often as it wants.
/// - Every pulled block says its own `format` and `track_epoch`. When the format differs from the previous
///   block, the sink drains what it holds and reconfigures (a tiny gap is accepted there). A block whose
///   `track_epoch` is older than the newest seen must be dropped, and nothing queued of an older epoch
///   may be played (see `flush`).
/// - While the engine is paused, `pull_into` returns `Paused` and takes nothing; the sink renders silence
///   or stops its clock.
/// - `stop` ends the session (called on stop and on an item that is broken). At the end of an item without a next one, and
///   when its request failed, the sink keeps running, so that whatever follows (the same song again, the next one) finds it;
///   `stop` comes when nothing does.
pub trait PcmSink: Send + Sync {
    fn start(&self, format: PcmFormat, reader: PcmReader);
    fn stop(&self);
    /// The engine plays or pauses. Default: nothing (the pulls already say `Paused`).
    fn set_playing(&self, _playing: bool) {}
    /// A load or seek happened: discard audio that was already handed to the output.
    fn flush(&self) {}
    /// Seconds of audio the sink holds between `pull_into` and the speaker; subtracted from positions.
    fn buffered_seconds(&self) -> f64 {
        0.0
    }
}

/// Receives the events of the engine, from any thread.
pub type EventSink = Arc<dyn Fn(AudioEvent) + Send + Sync>;

/// Tuning of a [`RustEngine`].
#[derive(Debug, Clone, Copy)]
pub struct EngineConfig {
    pub source: SourceConfig,
    /// Capacity of the sample ring (samples, all channels).
    pub ring_samples: usize,
    /// Interval of `Position` events while playing.
    pub position_interval: Duration,
    /// How long the end of an item waits for a prepared item that is still opening.
    pub preload_wait: Duration,
    /// Longest time an item may take to open (first bytes and probe) before the load fails with a
    /// network error; a late answer is dropped.
    pub open_timeout: Duration,
}

impl Default for EngineConfig {
    fn default() -> Self {
        Self {
            source: SourceConfig::default(),
            ring_samples: 786_432,
            position_interval: Duration::from_millis(500),
            preload_wait: Duration::from_secs(5),
            open_timeout: Duration::from_secs(25),
        }
    }
}

pub struct RustEngine {
    shared: Arc<Shared>,
    cmds: Sender<Cmd>,
    notices: Sender<Notice>,
    sink: Arc<dyn PcmSink>,
    #[cfg(feature = "test-hooks")]
    stale: Option<Arc<StaleSeekHook>>,
}

/// **Test hook (feature `test-hooks`, never in a release core):** the iPhone engine was seen to send one
/// position report from BEFORE a seek shortly after it, and nothing from the new place for a while; the
/// simulator engine confirms a seek within 50 ms and never does that. With `SWIFTLY_STALE_SEEK_REPORT_MS=<n>`
/// in the process environment every seek holds the engine's own position reports for `n` ms and sends one
/// report with the pre-seek position after `n / 2` ms, so the core's landing guard can be shown red and
/// green in the simulator (`PreviousRuleTests`). Without the variable the hook is inert.
#[cfg(feature = "test-hooks")]
struct StaleSeekHook {
    hold: Duration,
    /// The engine's own reports stay silent until then.
    until: std::sync::Mutex<Option<Instant>>,
    events: EventSink,
}

#[cfg(feature = "test-hooks")]
impl StaleSeekHook {
    fn from_env(events: &EventSink) -> Option<Arc<Self>> {
        let ms: u64 = std::env::var("SWIFTLY_STALE_SEEK_REPORT_MS")
            .ok()?
            .trim()
            .parse()
            .ok()?;
        (ms > 0).then(|| {
            Arc::new(Self {
                hold: Duration::from_millis(ms),
                until: std::sync::Mutex::new(None),
                events: Arc::clone(events),
            })
        })
    }

    fn holding(&self) -> bool {
        self.until
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .is_some_and(|t| Instant::now() < t)
    }

    /// A seek happened while the engine stood at `pre` seconds.
    fn seeked(self: &Arc<Self>, pre: Option<f64>) {
        *self
            .until
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(Instant::now() + self.hold);
        let Some(pre) = pre else { return };
        let hook = Arc::clone(self);
        let _ = std::thread::Builder::new()
            .name("swiftly-audio-stale-hook".into())
            .spawn(move || {
                std::thread::sleep(hook.hold / 2);
                (hook.events)(AudioEvent::Position(pre));
            });
    }
}

impl RustEngine {
    /// A fade that is not wanted any more lies in the ring already, mixed into the running song, and nobody hears it yet:
    /// that song goes on alone from the place that is heard.
    fn take_back_fade(&self) {
        if self.shared.fading_into.load(Ordering::Acquire)
            > self.shared.heard_item.load(Ordering::Acquire)
            && let Some(heard) = self.shared.heard_s(self.sink.buffered_seconds())
        {
            self.seek(heard);
        }
    }

    pub fn new(
        fetcher: Arc<dyn RangeFetcher>,
        sink: Arc<dyn PcmSink>,
        events: EventSink,
        config: EngineConfig,
    ) -> Self {
        let shared = Arc::new(Shared::new());
        let (notice_tx, notice_rx) = channel();
        let (cmd_tx, cmd_rx) = channel();
        let (writer, reader) = pipe(config.ring_samples, Arc::clone(&shared), notice_tx.clone());
        let pipeline = Pipeline {
            rx: cmd_rx,
            tx: cmd_tx.clone(),
            writer,
            notices: notice_tx.clone(),
            fetcher,
            source: config.source,
            preload_wait: config.preload_wait,
            open_timeout: config.open_timeout,
            shared: Arc::clone(&shared),
        };
        let _ = std::thread::Builder::new()
            .name("swiftly-audio-decode".into())
            .spawn(move || pipeline.run());
        #[cfg(feature = "test-hooks")]
        let stale = StaleSeekHook::from_env(&events);
        let controller = Controller {
            rx: notice_rx,
            shared: Arc::clone(&shared),
            sink: Arc::clone(&sink),
            reader,
            events,
            interval: config.position_interval,
            sink_running: false,
            out: Out::Idle,
            turn: None,
            over: None,
            #[cfg(feature = "test-hooks")]
            stale: stale.clone(),
        };
        let _ = std::thread::Builder::new()
            .name("swiftly-audio-events".into())
            .spawn(move || controller.run());
        Self {
            shared,
            cmds: cmd_tx,
            notices: notice_tx,
            sink,
            #[cfg(feature = "test-hooks")]
            stale,
        }
    }

    fn bump(&self) -> u64 {
        self.shared.epoch.fetch_add(1, Ordering::AcqRel) + 1
    }
}

impl Drop for RustEngine {
    fn drop(&mut self) {
        let _ = self.cmds.send(Cmd::Quit);
        let _ = self.notices.send(Notice::Quit);
        self.sink.stop();
    }
}

impl AudioEngine for RustEngine {
    fn load(&self, url: &str, start_s: f64, gain: f32) {
        self.shared.playing.store(false, Ordering::Release);
        self.shared.set_gain(gain);
        self.shared.abort.fetch_add(1, Ordering::AcqRel);
        let epoch = self.bump();
        self.sink.flush();
        let _ = self.cmds.send(Cmd::Load {
            epoch,
            url: url.to_string(),
            start_s,
            gain,
        });
    }
    fn preload_next(&self, url: &str, gain: f32) {
        let _ = self.cmds.send(Cmd::Preload {
            url: url.to_string(),
            gain,
        });
    }
    fn clear_preload(&self) {
        // (Without a fade the decoder thread drops what it took over.)
        self.take_back_fade();
        let _ = self.cmds.send(Cmd::ClearPreload);
    }
    fn play(&self) {
        self.shared.playing.store(true, Ordering::Release);
        self.sink.set_playing(true);
    }
    fn pause(&self) {
        self.shared.playing.store(false, Ordering::Release);
        self.sink.set_playing(false);
        let _ = self.notices.send(Notice::Pause);
    }
    fn seek(&self, seconds: f64) {
        #[cfg(feature = "test-hooks")]
        if let Some(hook) = &self.stale {
            hook.seeked(self.shared.heard_s(self.sink.buffered_seconds()));
        }
        let epoch = self.bump();
        self.sink.flush();
        let _ = self.cmds.send(Cmd::Seek { epoch, seconds });
    }
    fn set_gain(&self, gain: f32) {
        self.shared.set_gain(gain);
    }
    fn set_crossfade(&self, seconds: f32) {
        let ms = if seconds.is_finite() {
            (seconds.clamp(0.0, 12.0) * 1000.0).round() as u32
        } else {
            0
        };
        self.shared.crossfade_ms.store(ms, Ordering::Relaxed);
        if ms == 0 {
            self.take_back_fade();
        }
    }
    fn set_equalizer(&self, gains_db: swiftly_queue::equalizer::EqGains) {
        self.shared
            .set_eq(gains_db.map(swiftly_queue::equalizer::clamp_gain));
    }
    fn stop(&self) {
        self.shared.playing.store(false, Ordering::Release);
        self.shared.abort.fetch_add(1, Ordering::AcqRel);
        let epoch = self.bump();
        let _ = self.cmds.send(Cmd::Stop { epoch });
        let _ = self.notices.send(Notice::Stopped { epoch });
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Out {
    Idle,
    Playing,
    Paused,
    Buffering,
}

/// The stream is over; the sink still plays what it holds.
struct Over {
    epoch: u64,
    /// Seconds still to be heard, counted only while it plays.
    left: f64,
    seen: Instant,
}

/// How often a change that is about to be heard is looked at.
const CHANGE_LOOK: Duration = Duration::from_millis(20);

struct Controller {
    rx: Receiver<Notice>,
    shared: Arc<Shared>,
    sink: Arc<dyn PcmSink>,
    reader: PcmReader,
    events: EventSink,
    interval: Duration,
    sink_running: bool,
    out: Out,
    /// (epoch, item) the reader went on to while the sink still plays the end of the one before.
    turn: Option<(u64, u64)>,
    over: Option<Over>,
    #[cfg(feature = "test-hooks")]
    stale: Option<Arc<StaleSeekHook>>,
}

impl Controller {
    fn run(mut self) {
        let mut ticked = Instant::now();
        loop {
            let mut wait = self.interval.saturating_sub(ticked.elapsed());
            if self.turn.is_some() || self.over.is_some() {
                wait = wait.min(CHANGE_LOOK);
            }
            match self.rx.recv_timeout(wait) {
                Ok(Notice::Quit) | Err(RecvTimeoutError::Disconnected) => return,
                Ok(n) => self.handle(n),
                Err(RecvTimeoutError::Timeout) => {}
            }
            self.settle();
            if ticked.elapsed() >= self.interval {
                ticked = Instant::now();
                self.tick();
            }
        }
    }

    /// Tells a change and the end once they are heard.
    fn settle(&mut self) {
        if self.turn.is_some() && self.shared.until_heard(self.sink.buffered_seconds()) <= 0.0 {
            self.turned();
        }
        let epoch = self.shared.epoch();
        if self.over.as_ref().is_some_and(|o| o.epoch != epoch) {
            self.over = None;
        }
        let Some(over) = self.over.as_mut() else {
            return;
        };
        if self.shared.playing.load(Ordering::Acquire) {
            over.left -= over.seen.elapsed().as_secs_f64();
        }
        over.seen = Instant::now();
        if over.left <= 0.0 {
            self.over = None;
            self.turned();
            self.out = Out::Idle;
            self.shared.playing.store(false, Ordering::Release);
            self.emit(AudioEvent::ItemEnded);
        }
    }

    /// The item the reader went on to is the running one now.
    fn turned(&mut self) {
        if let Some((epoch, item)) = self.turn.take()
            && self.current(epoch)
            && item > self.shared.dropped.load(Ordering::Acquire)
        {
            self.shared.now_heard(item);
            self.emit(AudioEvent::AdvancedToPreloaded);
        }
    }

    fn current(&self, epoch: u64) -> bool {
        epoch == self.shared.epoch()
    }

    fn emit(&self, e: AudioEvent) {
        (self.events)(e);
    }

    fn set_out(&mut self, out: Out) {
        if self.out != out {
            self.out = out;
            self.emit(match out {
                Out::Playing => AudioEvent::Playing,
                Out::Paused => AudioEvent::Paused,
                Out::Buffering => AudioEvent::Buffering,
                Out::Idle => return,
            });
        }
    }

    fn stop_sink(&mut self) {
        if self.sink_running {
            self.sink_running = false;
            self.sink.stop();
        }
    }

    fn tick(&mut self) {
        #[cfg(feature = "test-hooks")]
        if self.stale.as_ref().is_some_and(|h| h.holding()) {
            return;
        }
        if self.out == Out::Playing
            && self.shared.playing.load(Ordering::Acquire)
            && let Some(s) = self.shared.heard_s(self.sink.buffered_seconds())
        {
            self.emit(AudioEvent::Position(s));
        }
    }

    fn handle(&mut self, n: Notice) {
        match n {
            Notice::Opened {
                epoch,
                duration,
                format,
            } if self.current(epoch) => {
                self.out = Out::Idle;
                if !self.sink_running {
                    self.sink_running = true;
                    self.sink.start(format, self.reader.clone());
                }
                self.emit(AudioEvent::Loaded { duration });
            }
            Notice::Failed { epoch, kind } if self.current(epoch) => {
                self.turned();
                self.over = None;
                if matches!(kind, FailKind::Network | FailKind::Unreachable) {
                    // The player tries this place again, or stops: until then the output stays open (without one a
                    // phone puts the app to sleep). What the sink still holds is heard, so it counts.
                    if let Some(at) = self.shared.heard_s(0.0) {
                        self.emit(AudioEvent::Position(at));
                    }
                } else {
                    self.stop_sink();
                }
                self.out = Out::Idle;
                self.emit(AudioEvent::Failed(kind));
            }
            Notice::PreloadFailed { kind } => self.emit(AudioEvent::PreloadFailed(kind)),
            Notice::Advanced { epoch, item } if self.current(epoch) => {
                // Two changes inside what the sink holds: the first one is not kept waiting.
                self.turned();
                self.turn = Some((epoch, item));
            }
            Notice::Ended { epoch } if self.current(epoch) => {
                self.over = Some(Over {
                    epoch,
                    left: self.sink.buffered_seconds(),
                    seen: Instant::now(),
                });
            }
            Notice::Flowing { epoch } if self.current(epoch) => {
                if self.shared.playing.load(Ordering::Acquire) {
                    self.set_out(Out::Playing);
                }
            }
            Notice::Starved { epoch } if self.current(epoch) => {
                if self.shared.playing.load(Ordering::Acquire) {
                    self.set_out(Out::Buffering);
                }
            }
            // The word may come late: with "play" pressed again meanwhile, the music runs.
            Notice::Pause => {
                if !self.shared.playing.load(Ordering::Acquire) {
                    self.set_out(Out::Paused);
                }
            }
            Notice::Stopped { epoch } if self.current(epoch) => {
                self.stop_sink();
                self.out = Out::Idle;
            }
            _ => {}
        }
    }
}
