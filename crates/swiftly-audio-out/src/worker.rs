//! The feeder: one thread that pulls from the engine, converts, fills the ring and keeps a stream open
//! on the current device. Everything it decides is in [`Worker::step`], which takes the time as an
//! argument and talks to the device through [`Backend`], so the tests run it without either.

use std::sync::Arc;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

use swiftly_audio::{PcmFormat, PcmReader, PullInfo, PullStatus};

use crate::convert::{Converter, Shape};
use crate::mix::ChannelOrder;
use crate::render::{Feed, Link, Renderer, StreamError};
use crate::select::OutFormat;

/// Frames per pull.
const PULL_FRAMES: usize = 2048;
/// Channels a pull has room for.
const PULL_CHANNELS: usize = 8;
/// Audio kept in the ring.
const LEAD_SECONDS: f64 = 0.4;
/// Size of the ring (a converted pull fits on top of the lead).
const RING_SECONDS: f64 = 0.8;
/// How often the ring is topped up while sound runs.
const PUMP: Duration = Duration::from_millis(10);
/// After this long without sound the device is closed, so that it and the machine can sleep.
const REST_AFTER: Duration = Duration::from_secs(5);
/// A stream whose callback has not come for this long is dead (the machine slept, a driver hangs).
const DEAD_AFTER: Duration = Duration::from_secs(2);
/// Added to the time the last block takes to be heard before a stream is closed behind its last sample.
const TAIL_MARGIN: Duration = Duration::from_millis(20);

/// Why there is no stream.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutError {
    /// The system has no output.
    NoDevice,
    /// There is one, but it cannot be opened now.
    Failed,
}

/// What the output is doing, for the app to show.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutputState {
    /// Nothing plays and the device is closed.
    Idle,
    /// A stream is open.
    Running {
        /// Rate and channels of the device stream.
        rate: u32,
        channels: u16,
        /// Rate of the file; equal to `rate` when nothing is converted.
        source_rate: u32,
    },
    /// No output device. Playback waits where it is and goes on when one appears.
    NoDevice,
    /// The device refuses; it is tried again.
    Failed,
}

/// The device side: how a file would be played, and a stream that calls [`Renderer::render`].
pub trait Backend {
    /// Dropping it stops the callbacks and returns only after the last one.
    type Stream;
    fn plan(&mut self, source: PcmFormat) -> Result<OutFormat, OutError>;
    fn open(&mut self, format: OutFormat, renderer: Renderer) -> Result<Self::Stream, OutError>;
    /// The device may be another one from here on.
    fn forget(&mut self);
}

/// Where the samples come from (the engine's reader).
pub trait PcmSource: Send {
    fn epoch(&self) -> u64;
    fn pull_into(&mut self, out: &mut [f32], max_frames: usize) -> PullInfo;
}

impl PcmSource for PcmReader {
    fn epoch(&self) -> u64 {
        PcmReader::epoch(self)
    }
    fn pull_into(&mut self, out: &mut [f32], max_frames: usize) -> PullInfo {
        PcmReader::pull_into(self, out, max_frames)
    }
}

/// What the engine asked for.
pub enum Cmd {
    Start(Box<dyn PcmSource>),
    Stop,
    Playing(bool),
    Flush,
    Quit,
}

pub type StateSink = Arc<dyn Fn(OutputState) + Send + Sync>;
/// Told when sound starts and stops being wanted.
pub type ActiveSink = Box<dyn FnMut(bool) + Send>;

fn wave(format: PcmFormat) -> Shape {
    Shape {
        rate: format.rate,
        channels: format.channels,
        order: ChannelOrder::Wave,
    }
}

fn same(a: PcmFormat, b: PcmFormat) -> bool {
    a.rate == b.rate && a.channels == b.channels
}

pub struct Worker<B: Backend> {
    backend: B,
    link: Arc<Link>,
    on_state: StateSink,
    state: OutputState,
    on_active: ActiveSink,
    was_active: bool,

    source: Option<Box<dyn PcmSource>>,
    /// Newest flush generation seen.
    epoch: u64,
    /// The engine plays.
    want: bool,
    /// The last song has ended; what is queued still plays.
    draining: bool,
    /// No sound of the running song has come yet, or the engine has none left: an empty ring is no dropout.
    between: bool,

    /// Format of the running song and of the stream, with what lies between them.
    src: Option<PcmFormat>,
    out: Option<OutFormat>,
    converter: Option<Converter>,
    feed: Option<Feed>,
    stream: Option<B::Stream>,

    pull: Vec<f32>,
    /// Converted samples the ring had no room for, from `pending_at` on.
    pending: Vec<f32>,
    pending_at: usize,
    /// First block of a song the open stream cannot play: it waits until the ring has played out.
    held: Option<(PcmFormat, Vec<f32>)>,

    /// Since when the ring is empty.
    empty_since: Option<Instant>,
    /// Since when nothing should sound.
    quiet_since: Option<Instant>,
    /// The device may have changed since `out` was chosen.
    replan: bool,
    retry_at: Option<Instant>,
    failures: u32,
    /// Set by the first look after opening: opening itself can take a while.
    opened_at: Option<Instant>,
    /// The last callback count and when it changed.
    beat: (u64, Instant),
}

impl<B: Backend> Worker<B> {
    pub fn new(backend: B, link: Arc<Link>, on_state: StateSink, on_active: ActiveSink) -> Self {
        let now = Instant::now();
        Self {
            backend,
            link,
            on_state,
            state: OutputState::Idle,
            on_active,
            was_active: false,
            source: None,
            epoch: 0,
            want: false,
            draining: false,
            between: true,
            src: None,
            out: None,
            converter: None,
            feed: None,
            stream: None,
            pull: vec![0.0; PULL_FRAMES * PULL_CHANNELS],
            pending: Vec::new(),
            pending_at: 0,
            held: None,
            empty_since: None,
            quiet_since: None,
            replan: false,
            retry_at: None,
            failures: 0,
            opened_at: None,
            beat: (0, now),
        }
    }

    pub fn run(mut self, commands: &Receiver<Cmd>) {
        let mut wait = Duration::ZERO;
        loop {
            match commands.recv_timeout(wait) {
                Ok(first) => {
                    let mut next = Some(first);
                    while let Some(command) = next {
                        if !self.handle(command) {
                            return;
                        }
                        next = commands.try_recv().ok();
                    }
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
            wait = self.step(Instant::now());
        }
    }

    /// Returns false when the thread should end.
    pub fn handle(&mut self, command: Cmd) -> bool {
        match command {
            Cmd::Start(source) => {
                // The end of the song before may still be playing; the new one follows it.
                if self.draining {
                    self.draining = false;
                } else {
                    self.wipe();
                }
                self.epoch = source.epoch();
                self.between = true;
                self.source = Some(source);
            }
            Cmd::Stop => {
                // The engine has handed over everything and nothing newer was asked for: play it out.
                // A real stop has raised the generation: cut.
                let ended = self.source.take().is_some_and(|s| s.epoch() == self.epoch);
                if ended && self.want && self.waiting() {
                    if self.held.is_none()
                        && let Some(converter) = &mut self.converter
                    {
                        converter.finish(&mut self.pending);
                    }
                    self.draining = true;
                } else {
                    self.draining = false;
                    self.wipe();
                }
            }
            Cmd::Playing(playing) => {
                self.want = playing;
                if !playing && self.draining {
                    self.draining = false;
                    self.wipe();
                }
            }
            Cmd::Flush => {
                if let Some(newest) = self.source.as_ref().map(|s| s.epoch())
                    && newest != self.epoch
                {
                    self.draining = false;
                    self.wipe();
                    self.epoch = newest;
                }
            }
            Cmd::Quit => return false,
        }
        self.mark_gap();
        self.link.set_gate(self.active());
        true
    }

    /// Sound should run.
    fn active(&self) -> bool {
        self.draining || (self.want && self.source.is_some())
    }

    fn pending_left(&self) -> usize {
        self.pending.len() - self.pending_at
    }

    /// Something is still to be played.
    fn waiting(&self) -> bool {
        self.link.queued() > 0 || self.pending_left() > 0 || self.held.is_some()
    }

    /// Tells the callback whether an empty ring would be a dropout.
    fn mark_gap(&self) {
        self.link
            .set_gap_ok(self.between || self.draining || self.held.is_some());
    }

    /// Drops everything that has not been played.
    fn wipe(&mut self) {
        // Before the ring empties: the callback may look at any moment.
        self.between = true;
        self.mark_gap();
        if let Some(feed) = &self.feed {
            feed.discard(&self.link);
        }
        if let Some(converter) = &mut self.converter {
            converter.reset();
        }
        self.pending.clear();
        self.pending_at = 0;
        self.held = None;
        self.link.set_upstream(0.0);
    }

    /// One turn; returns how long the next one can wait.
    pub fn step(&mut self, now: Instant) -> Duration {
        self.watch(now);
        let active = self.active();
        if active != self.was_active {
            self.was_active = active;
            (self.on_active)(active);
        }
        if !active {
            return self.rest(now);
        }
        self.quiet_since = None;
        self.fill(now);
        self.mark_gap();
        self.open(now);
        if self.link.queued() > 0 {
            self.empty_since = None;
        } else {
            self.empty_since.get_or_insert(now);
        }
        if self.draining && self.held.is_none() && self.pending_left() == 0 && self.played_out(now)
        {
            self.draining = false;
            self.link.set_gate(self.active());
        }
        self.publish();
        PUMP
    }

    /// Looks after the open stream: errors it reported, callbacks that stopped coming.
    fn watch(&mut self, now: Instant) {
        if self.stream.is_none() {
            return;
        }
        let opened_at = *self.opened_at.get_or_insert_with(|| {
            self.beat.1 = now;
            now
        });
        let beats = self.link.beats();
        if beats != self.beat.0 {
            self.beat = (beats, now);
        }
        let error = self.link.take_error().or_else(|| {
            (now.saturating_duration_since(self.beat.1) > DEAD_AFTER)
                .then_some(StreamError::Rebuild)
        });
        if error.is_some() {
            self.close();
            self.failures += 1;
            // At once on the next device; a stream that keeps breaking is given time.
            self.retry_at = (self.failures > 1).then(|| now + self.backoff());
        } else if now.saturating_duration_since(opened_at) > DEAD_AFTER {
            self.failures = 0;
        }
    }

    fn backoff(&self) -> Duration {
        Duration::from_millis(250 * u64::from(self.failures.clamp(1, 8)))
    }

    /// Nothing should sound: the device is released after a while.
    fn rest(&mut self, now: Instant) -> Duration {
        self.publish();
        let since = *self.quiet_since.get_or_insert(now);
        let quiet = now.saturating_duration_since(since);
        if quiet < REST_AFTER {
            // Often enough to notice a broken stream before sound is wanted again.
            return (REST_AFTER - quiet).min(Duration::from_millis(500));
        }
        if self.stream.is_some() {
            self.close();
        }
        self.retry_at = None;
        self.failures = 0;
        self.set_state(OutputState::Idle);
        Duration::from_secs(3600)
    }

    fn publish(&self) {
        let mut ahead = 0.0;
        if let Some(out) = self.out {
            let per_second = f64::from(out.shape.rate) * f64::from(out.shape.channels);
            ahead += self.pending_left() as f64 / per_second.max(1.0);
        }
        if let Some((format, block)) = &self.held {
            let per_second = f64::from(format.rate) * f64::from(format.channels);
            ahead += block.len() as f64 / per_second.max(1.0);
        }
        ahead += self.converter.as_ref().map_or(0.0, Converter::held_seconds);
        self.link.set_upstream(ahead);
    }

    fn set_state(&mut self, state: OutputState) {
        if self.state != state {
            self.state = state;
            (self.on_state)(state);
        }
    }

    /// The ring is empty and the device has had time to play its own buffer.
    fn played_out(&self, now: Instant) -> bool {
        self.link.queued() == 0
            && (self.stream.is_none()
                || self.empty_since.is_some_and(|t| {
                    now.saturating_duration_since(t) >= self.link.tail() + TAIL_MARGIN
                }))
    }

    /// Moves converted samples into the ring; true when none are left.
    fn flush_pending(&mut self) -> bool {
        if let Some(feed) = &mut self.feed
            && self.pending_at < self.pending.len()
        {
            self.pending_at += feed.push(&self.link, &self.pending[self.pending_at..]);
        }
        if self.pending_at >= self.pending.len() {
            self.pending.clear();
            self.pending_at = 0;
            return true;
        }
        false
    }

    fn fill(&mut self, now: Instant) {
        loop {
            if !self.flush_pending() {
                return;
            }
            if self.held.is_some() {
                if self.link.queued() > 0 {
                    self.empty_since = None;
                    return;
                }
                self.empty_since.get_or_insert(now);
                if !self.played_out(now) || !self.switch(now) {
                    return;
                }
                continue;
            }
            if self.link.queued_seconds() >= LEAD_SECONDS {
                return;
            }
            let Some(source) = &mut self.source else {
                return;
            };
            let info = source.pull_into(&mut self.pull, PULL_FRAMES);
            if info.status != PullStatus::Data || info.frames == 0 {
                self.between |= info.status == PullStatus::Idle;
                return;
            }
            if info.track_epoch < self.epoch {
                continue;
            }
            if info.track_epoch > self.epoch {
                self.wipe();
                self.epoch = info.track_epoch;
            }
            self.between = false;
            self.accept(info.format, info.frames);
        }
    }

    /// Takes the block in `pull`.
    fn accept(&mut self, format: PcmFormat, frames: usize) {
        let samples = frames * usize::from(format.channels.max(1));
        if self.src.is_some_and(|s| same(s, format))
            && let Some(converter) = &mut self.converter
        {
            converter.process(&self.pull[..samples], &mut self.pending);
            return;
        }
        // Another format: the rest of the old one goes first.
        if let Some(converter) = &mut self.converter {
            converter.finish(&mut self.pending);
        }
        match (self.backend.plan(format), self.out) {
            // The stream stays as it is: no gap.
            (Ok(plan), Some(out)) if plan == out && !self.replan => {
                let mut converter = Converter::new(wave(format), out.shape);
                converter.process(&self.pull[..samples], &mut self.pending);
                self.converter = Some(converter);
                self.src = Some(format);
            }
            _ => self.held = Some((format, self.pull[..samples].to_vec())),
        }
    }

    /// The old format has played out: a new ring for the block that waits. The stream follows in
    /// [`Self::open`]. False while there is no device to ask.
    fn switch(&mut self, now: Instant) -> bool {
        if self.retry_at.is_some_and(|t| now < t) {
            return false;
        }
        let Some((format, block)) = self.held.take() else {
            return true;
        };
        // Closed before the question: an open stream can hide what the device takes.
        self.close();
        match self.backend.plan(format) {
            Ok(out) => {
                self.feed = Some(self.link.ring(out.shape, RING_SECONDS));
                let mut converter = Converter::new(wave(format), out.shape);
                converter.process(&block, &mut self.pending);
                self.converter = Some(converter);
                self.src = Some(format);
                self.out = Some(out);
                self.replan = false;
                true
            }
            Err(e) => {
                self.held = Some((format, block));
                self.fail(e, now);
                false
            }
        }
    }

    /// Opens a stream when there is something to play and none is open.
    fn open(&mut self, now: Instant) {
        let (Some(src), Some(mut out)) = (self.src, self.out) else {
            return;
        };
        if self.stream.is_some()
            || (self.link.queued() == 0 && self.pending_left() == 0)
            || self.retry_at.is_some_and(|t| now < t)
        {
            return;
        }
        if self.replan {
            match self.backend.plan(src) {
                Ok(plan) => {
                    if plan != out {
                        self.rebase(src, out, plan);
                        out = plan;
                    }
                    self.replan = false;
                }
                Err(e) => return self.fail(e, now),
            }
        }
        let Some(renderer) = self.link.unpark() else {
            return;
        };
        match self.backend.open(out, renderer) {
            Ok(stream) => {
                self.stream = Some(stream);
                self.retry_at = None;
                self.opened_at = None;
                self.set_state(OutputState::Running {
                    rate: out.shape.rate,
                    channels: out.shape.channels,
                    source_rate: src.rate,
                });
            }
            Err(e) => {
                self.backend.forget();
                self.replan = true;
                self.fail(e, now);
            }
        }
    }

    /// The new device wants another format: converts what is queued for the old one, so nothing is lost.
    fn rebase(&mut self, src: PcmFormat, old: OutFormat, new: OutFormat) {
        let mut queued = self
            .link
            .unpark()
            .map(Renderer::take_unplayed)
            .unwrap_or_default();
        queued.extend_from_slice(&self.pending[self.pending_at..]);
        self.pending.clear();
        self.pending_at = 0;
        if let Some(converter) = &mut self.converter {
            converter.finish(&mut queued);
        }
        let mut bridge = Converter::new(old.shape, new.shape);
        bridge.process(&queued, &mut self.pending);
        bridge.finish(&mut self.pending);
        self.feed = Some(self.link.ring(new.shape, RING_SECONDS));
        self.converter = Some(Converter::new(wave(src), new.shape));
        self.out = Some(new);
        self.flush_pending();
    }

    fn close(&mut self) {
        // Returns after the last callback; the ring is parked again.
        self.stream = None;
        self.link.closed();
        self.backend.forget();
        self.replan = true;
    }

    fn fail(&mut self, error: OutError, now: Instant) {
        self.failures += 1;
        self.retry_at = Some(now + self.backoff());
        if self.draining {
            // Nobody waits for the last moments of a song that has ended.
            self.draining = false;
            self.wipe();
            self.link.set_gate(false);
        }
        self.set_state(match error {
            OutError::NoDevice => OutputState::NoDevice,
            OutError::Failed => OutputState::Failed,
        });
    }
}

#[cfg(test)]
#[path = "worker_tests.rs"]
mod tests;
