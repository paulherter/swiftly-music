#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The feeder without a device and without a clock: a scripted source, a device whose callbacks the
//! test calls, and time as a number.

use std::collections::VecDeque;
use std::sync::Mutex;

use super::*;
use crate::select::SampleKind;

#[derive(Default)]
struct Engine {
    epoch: u64,
    /// Format and what is left of the items, in order. All samples of an item are its value.
    items: VecDeque<(PcmFormat, f32, usize)>,
    /// A block of the generation before that comes first.
    late: Option<(PcmFormat, f32, usize)>,
    /// The decoder has nothing ready.
    stalled: bool,
}

struct Source(Arc<Mutex<Engine>>);

impl PcmSource for Source {
    fn epoch(&self) -> u64 {
        self.0.lock().unwrap().epoch
    }
    fn pull_into(&mut self, out: &mut [f32], max: usize) -> PullInfo {
        let mut e = self.0.lock().unwrap();
        let epoch = e.epoch;
        while e.items.front().is_some_and(|i| i.2 == 0) {
            e.items.pop_front();
        }
        let info = |format, frames, status| PullInfo {
            frames,
            format,
            track_epoch: epoch,
            item: 0,
            start_frame: 0,
            status,
        };
        if e.stalled {
            return info(file(0, 0), 0, PullStatus::Buffering);
        }
        if let Some((format, value, frames)) = e.late.take() {
            out[..frames * usize::from(format.channels)].fill(value);
            let mut block = info(format, frames, PullStatus::Data);
            block.track_epoch = epoch - 1;
            return block;
        }
        let Some((format, value, left)) = e.items.front_mut() else {
            return info(file(0, 0), 0, PullStatus::Idle);
        };
        let n = max.min(*left);
        *left -= n;
        out[..n * usize::from(format.channels)].fill(*value);
        info(*format, n, PullStatus::Data)
    }
}

/// The device: `rate` as given (`None`: the file's own), or missing, or refusing.
#[derive(Default)]
struct Device {
    fixed_rate: Option<u32>,
    missing: bool,
    busy: bool,
    opened: Vec<OutFormat>,
    renderer: Option<Renderer>,
}

struct Fake(Arc<Mutex<Device>>);
struct Stream(Arc<Mutex<Device>>);

impl Drop for Stream {
    fn drop(&mut self) {
        let renderer = self.0.lock().unwrap().renderer.take();
        drop(renderer);
    }
}

impl Backend for Fake {
    type Stream = Stream;
    fn plan(&mut self, source: PcmFormat) -> Result<OutFormat, OutError> {
        let d = self.0.lock().unwrap();
        if d.missing {
            return Err(OutError::NoDevice);
        }
        Ok(OutFormat {
            shape: Shape {
                rate: d.fixed_rate.unwrap_or(source.rate),
                channels: 2,
                order: ChannelOrder::Wave,
            },
            sample: SampleKind::F32,
        })
    }
    fn open(&mut self, format: OutFormat, renderer: Renderer) -> Result<Stream, OutError> {
        let mut d = self.0.lock().unwrap();
        if d.busy {
            return Err(OutError::Failed);
        }
        d.opened.push(format);
        d.renderer = Some(renderer);
        drop(d);
        Ok(Stream(Arc::clone(&self.0)))
    }
    fn forget(&mut self) {}
}

fn file(rate: u32, channels: u16) -> PcmFormat {
    PcmFormat {
        rate,
        channels,
        bits: 16,
    }
}

struct Rig {
    engine: Arc<Mutex<Engine>>,
    device: Arc<Mutex<Device>>,
    link: Arc<Link>,
    states: Arc<Mutex<Vec<OutputState>>>,
    worker: Worker<Fake>,
    now: Instant,
    heard: Vec<f32>,
}

impl Rig {
    fn new(items: &[(PcmFormat, f32, usize)]) -> Self {
        let engine = Arc::new(Mutex::new(Engine {
            epoch: 1,
            items: items.iter().copied().collect(),
            ..Engine::default()
        }));
        let device = Arc::new(Mutex::new(Device::default()));
        let link = Arc::new(Link::new(1.0));
        let states: Arc<Mutex<Vec<OutputState>>> = Arc::default();
        let log = Arc::clone(&states);
        let worker = Worker::new(
            Fake(Arc::clone(&device)),
            Arc::clone(&link),
            Arc::new(move |s| log.lock().unwrap().push(s)),
            Box::new(|_| {}),
        );
        Self {
            engine,
            device,
            link,
            states,
            worker,
            now: Instant::now(),
            heard: Vec::new(),
        }
    }

    fn send(&mut self, command: Cmd) {
        assert!(self.worker.handle(command));
    }

    fn start(&mut self) {
        let source = Source(Arc::clone(&self.engine));
        self.send(Cmd::Start(Box::new(source)));
        self.send(Cmd::Playing(true));
    }

    /// `ms` of time in turns of 10 ms: the feeder, then a device callback for the same time.
    fn run(&mut self, ms: u64) {
        for _ in 0..ms / 10 {
            self.worker.step(self.now);
            self.now += Duration::from_millis(10);
            let mut d = self.device.lock().unwrap();
            let Some(rate) = d.opened.last().map(|o| o.shape.rate) else {
                continue;
            };
            if let Some(r) = &mut d.renderer {
                let mut out = vec![0.0f32; rate as usize / 100 * 2];
                r.render(&mut out, Duration::from_millis(10), |s| s);
                self.heard.extend(out);
            }
        }
    }

    /// Frames heard with exactly this value on the left side.
    fn frames_of(&self, value: f32) -> usize {
        self.heard
            .chunks_exact(2)
            .filter(|f| (f[0] - value).abs() < 1e-6)
            .count()
    }

    fn last_state(&self) -> Option<OutputState> {
        self.states.lock().unwrap().last().copied()
    }

    fn opened(&self) -> Vec<u32> {
        let d = self.device.lock().unwrap();
        d.opened.iter().map(|o| o.shape.rate).collect()
    }
}

#[test]
fn songs_of_one_format_follow_without_a_gap() {
    let f = file(44_100, 2);
    let mut rig = Rig::new(&[(f, 0.25, 10_000), (f, 0.5, 10_000)]);
    rig.start();
    rig.run(1000);
    let frames: Vec<f32> = rig.heard.chunks_exact(2).map(|f| f[0]).collect();
    let first = frames.iter().position(|s| *s != 0.0).unwrap();
    assert!(frames[first..first + 10_000].iter().all(|s| *s == 0.25));
    assert!(
        frames[first + 10_000..first + 20_000]
            .iter()
            .all(|s| *s == 0.5)
    );
    assert_eq!(rig.opened(), [44_100]);
}

#[test]
fn another_rate_opens_the_device_again_after_the_old_song_has_played_out() {
    let mut rig = Rig::new(&[
        (file(44_100, 2), 0.25, 22_050),
        (file(96_000, 2), 0.5, 48_000),
    ]);
    rig.start();
    rig.run(1500);
    assert_eq!(rig.opened(), [44_100, 96_000]);
    assert_eq!(rig.frames_of(0.25), 22_050);
    assert_eq!(rig.frames_of(0.5), 48_000);
}

#[test]
fn a_fixed_device_rate_stays_open_across_formats() {
    let mut rig = Rig::new(&[
        (file(44_100, 1), 0.25, 22_050),
        (file(96_000, 2), 0.25, 48_000),
    ]);
    rig.device.lock().unwrap().fixed_rate = Some(48_000);
    rig.start();
    rig.run(1500);
    assert_eq!(rig.opened(), [48_000]);
    // One second in all; only the filter edges at the ends and at the join differ from the level.
    let level = rig.frames_of(0.25);
    let near = rig
        .heard
        .chunks_exact(2)
        .filter(|f| (f[0] - 0.25).abs() < 0.2)
        .count();
    assert!(level > 47_000, "{level}");
    assert!((47_900..=48_200).contains(&near), "{near}");
    assert!(matches!(
        rig.last_state(),
        Some(OutputState::Running { rate: 48_000, .. })
    ));
}

#[test]
fn pause_holds_and_play_goes_on_where_it_was() {
    let f = file(48_000, 2);
    let mut rig = Rig::new(&[(f, 0.5, 48_000)]);
    rig.start();
    rig.run(300);
    rig.send(Cmd::Playing(false));
    let before = rig.heard.len();
    rig.run(1000);
    let quiet = &rig.heard[before..];
    assert!(quiet[2 * 144..].iter().all(|s| *s == 0.0));
    rig.send(Cmd::Playing(true));
    rig.run(1000);
    // All but the 3 ms fade back in.
    let played = rig.frames_of(0.5);
    assert!((47_800..=48_000).contains(&played), "{played}");
}

#[test]
fn a_long_pause_releases_the_device_and_keeps_the_sound() {
    let f = file(48_000, 2);
    let mut rig = Rig::new(&[(f, 0.5, 48_000)]);
    rig.start();
    rig.run(300);
    rig.send(Cmd::Playing(false));
    rig.run(6000);
    assert!(rig.device.lock().unwrap().renderer.is_none());
    assert_eq!(rig.last_state(), Some(OutputState::Idle));
    rig.send(Cmd::Playing(true));
    rig.run(1000);
    assert_eq!(rig.opened().len(), 2);
    let played = rig.frames_of(0.5);
    assert!((47_800..=48_000).contains(&played), "{played}");
}

#[test]
fn a_seek_drops_the_old_sound() {
    let f = file(48_000, 2);
    let mut rig = Rig::new(&[(f, 0.25, 480_000)]);
    rig.start();
    rig.run(300);
    {
        let mut e = rig.engine.lock().unwrap();
        e.epoch = 2;
        e.items = VecDeque::from([(f, 0.5, 48_000)]);
    }
    rig.send(Cmd::Flush);
    assert!(rig.link.buffered_seconds() < 0.011);
    let before = rig.frames_of(0.25);
    rig.run(300);
    assert_eq!(rig.frames_of(0.25), before);
    assert!(rig.frames_of(0.5) > 10_000);
}

#[test]
fn the_end_plays_out_and_a_stop_cuts() {
    let f = file(48_000, 2);
    let mut rig = Rig::new(&[(f, 0.5, 9_600)]);
    rig.start();
    rig.run(20);
    rig.send(Cmd::Stop);
    rig.run(500);
    assert_eq!(rig.frames_of(0.5), 9_600);
    assert!(!rig.worker.active());

    let mut rig = Rig::new(&[(f, 0.5, 48_000)]);
    rig.start();
    rig.run(100);
    rig.engine.lock().unwrap().epoch = 2;
    rig.send(Cmd::Stop);
    let before = rig.frames_of(0.5);
    rig.run(200);
    assert_eq!(rig.frames_of(0.5), before);
}

#[test]
fn a_song_started_during_the_tail_follows_it() {
    let f = file(48_000, 2);
    let mut rig = Rig::new(&[(f, 0.5, 9_600)]);
    rig.start();
    rig.run(20);
    rig.send(Cmd::Stop);
    {
        let mut e = rig.engine.lock().unwrap();
        e.epoch = 2;
        e.items = VecDeque::from([(f, 0.25, 9_600)]);
    }
    rig.start();
    rig.run(600);
    assert_eq!(rig.frames_of(0.5), 9_600);
    assert_eq!(rig.frames_of(0.25), 9_600);
}

#[test]
fn a_lost_device_goes_on_at_the_next_one() {
    let f = file(48_000, 2);
    let mut rig = Rig::new(&[(f, 0.5, 48_000)]);
    rig.start();
    rig.run(300);
    // The next device only runs at another rate.
    rig.device.lock().unwrap().fixed_rate = Some(96_000);
    rig.link.report(StreamError::Rebuild);
    rig.run(1200);
    assert_eq!(rig.opened(), [48_000, 96_000]);
    // 0.3 s at 48 kHz, 0.7 s at 96 kHz, less the edges of the filter and the fade.
    let played = rig.frames_of(0.5);
    assert!((80_500..=81_700).contains(&played), "{played}");
}

#[test]
fn without_a_device_playback_waits_and_goes_on_when_one_comes() {
    let f = file(48_000, 2);
    let mut rig = Rig::new(&[(f, 0.5, 48_000)]);
    rig.device.lock().unwrap().missing = true;
    rig.start();
    rig.run(3000);
    assert_eq!(rig.last_state(), Some(OutputState::NoDevice));
    assert!(rig.engine.lock().unwrap().items[0].2 >= 48_000 - PULL_FRAMES);
    rig.device.lock().unwrap().missing = false;
    rig.run(4000);
    assert_eq!(rig.frames_of(0.5), 48_000);
    assert!(matches!(
        rig.last_state(),
        Some(OutputState::Running {
            source_rate: 48_000,
            ..
        })
    ));
}

#[test]
fn a_refusing_device_is_tried_again() {
    let f = file(48_000, 2);
    let mut rig = Rig::new(&[(f, 0.5, 48_000)]);
    rig.device.lock().unwrap().busy = true;
    rig.start();
    rig.run(500);
    assert_eq!(rig.last_state(), Some(OutputState::Failed));
    rig.device.lock().unwrap().busy = false;
    rig.run(3000);
    assert_eq!(rig.frames_of(0.5), 48_000);
}

#[test]
fn a_stream_that_stops_calling_is_replaced() {
    let f = file(48_000, 2);
    let mut rig = Rig::new(&[(f, 0.5, 96_000)]);
    rig.start();
    rig.run(200);
    // The device hangs: the feeder looks twice without a callback in between.
    rig.worker.step(rig.now);
    rig.now += Duration::from_secs(30);
    rig.run(500);
    assert_eq!(rig.opened().len(), 2);
}

#[test]
fn a_block_of_the_old_generation_after_the_flush_is_dropped() {
    let f = file(48_000, 2);
    let mut rig = Rig::new(&[(f, 0.25, 480_000)]);
    rig.start();
    rig.run(300);
    {
        let mut e = rig.engine.lock().unwrap();
        e.epoch = 2;
        e.items = VecDeque::from([(f, 0.5, 48_000)]);
        e.late = Some((f, 0.75, 1000));
    }
    rig.send(Cmd::Flush);
    let before = rig.frames_of(0.25);
    rig.run(1500);
    assert!(rig.engine.lock().unwrap().late.is_none(), "it was pulled");
    assert_eq!(rig.frames_of(0.75), 0);
    assert_eq!(rig.frames_of(0.25), before);
    // All but the 3 ms fade over the cut.
    assert!((47_800..=48_000).contains(&rig.frames_of(0.5)));
}

#[test]
fn a_block_of_the_new_generation_before_the_flush_is_kept() {
    let f = file(48_000, 2);
    let mut rig = Rig::new(&[(f, 0.25, 480_000)]);
    rig.start();
    rig.run(300);
    {
        let mut e = rig.engine.lock().unwrap();
        e.epoch = 2;
        e.items = VecDeque::from([(f, 0.5, 48_000)]);
    }
    // The feeder sees the new sound on its own; the flush comes late and must not cut it.
    rig.run(100);
    let before = rig.frames_of(0.25);
    rig.send(Cmd::Flush);
    rig.run(1500);
    assert_eq!(rig.frames_of(0.25), before);
    assert!((47_800..=48_000).contains(&rig.frames_of(0.5)));
}

#[test]
fn only_a_break_in_the_sound_counts_as_a_dropout() {
    let f = file(48_000, 2);
    let mut rig = Rig::new(&[(f, 0.25, 24_000), (file(96_000, 2), 0.5, 480_000)]);
    rig.start();
    rig.run(1500);
    assert_eq!(rig.opened(), [48_000, 96_000]);
    assert_eq!(rig.link.dry(), 0, "another format");
    {
        let mut e = rig.engine.lock().unwrap();
        e.epoch = 2;
        e.items = VecDeque::from([(file(96_000, 2), 0.5, 96_000)]);
        e.stalled = true;
    }
    rig.send(Cmd::Flush);
    rig.run(200);
    assert_eq!(rig.link.dry(), 0, "a seek");
    rig.engine.lock().unwrap().stalled = false;
    rig.run(200);
    rig.engine.lock().unwrap().stalled = true;
    rig.run(1000);
    assert_eq!(rig.link.dry(), 1, "the decoder was too slow");
    rig.engine.lock().unwrap().stalled = false;
    rig.run(2000);
    rig.send(Cmd::Stop);
    rig.run(500);
    assert_eq!(rig.link.dry(), 1, "the end");
}

#[test]
fn a_device_with_long_blocks_plays_the_last_one_before_it_is_closed() {
    const BLOCK_MS: u64 = 60;
    const LATENCY_MS: u64 = 10;
    let mut rig = Rig::new(&[
        (file(48_000, 2), 0.25, 14_400),
        (file(96_000, 2), 0.5, 96_000),
    ]);
    rig.start();
    // When the last frame of the first song has been heard, in ms.
    let (mut ms, mut heard_until) = (0u64, 0u64);
    while rig.opened().len() < 2 {
        assert!(ms < 5000, "the second song never came");
        rig.worker.step(rig.now + Duration::from_millis(ms));
        if ms.is_multiple_of(BLOCK_MS) && rig.opened() == [48_000] {
            let mut d = rig.device.lock().unwrap();
            let mut out = vec![0.0f32; 48 * 2 * BLOCK_MS as usize];
            if let Some(r) = &mut d.renderer {
                r.render(&mut out, Duration::from_millis(LATENCY_MS), |s| s);
            }
            let sound = out.chunks_exact(2).filter(|f| f[0] == 0.25).count() as u64;
            if sound > 0 {
                heard_until = ms + LATENCY_MS + sound / 48;
            }
        }
        ms += 10;
    }
    let closed_at = ms - 10;
    assert!(heard_until >= 300, "{heard_until}");
    assert!(closed_at >= heard_until, "{closed_at} < {heard_until}");
}
