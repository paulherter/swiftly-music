//! The decoder thread: opens items, decodes them into the PCM ring and goes on with the prepared
//! item at the very sample where the running one ends.

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

use swiftly_queue::player::FailKind;

use crate::Notice;
use crate::decode::{Fresh, Item, Miss};
use crate::pcm::{MarkerKind, PcmWriter, Shared};
use crate::source::{RangeFetcher, SourceConfig};

pub(crate) enum Cmd {
    Load {
        epoch: u64,
        url: String,
        start_s: f64,
        gain: f32,
    },
    Preload {
        url: String,
        gain: f32,
    },
    ClearPreload,
    Seek {
        epoch: u64,
        seconds: f64,
    },
    Stop {
        epoch: u64,
    },
    Opened {
        ticket: u64,
        result: Result<Item, FailKind>,
    },
    /// The new stream of the running item.
    Rejoined {
        ticket: u64,
        result: Result<Fresh, Miss>,
    },
    Quit,
}

struct Cur {
    url: String,
    item: Item,
    gain: f32,
    item_no: u64,
    /// A Start marker has to go in front of the next block.
    needs_start: bool,
    advanced: bool,
    /// The item is decoded to its end (kept so that a seek still works).
    eof: bool,
    end_sent: bool,
    /// It is fetched far ahead by now, and the place (seconds) from which it is heard.
    far: bool,
    from: Option<f64>,
}

/// The stream is closed only this long before the reader comes to its end: until then another item can still follow
/// without a gap.
const CLOSE_AT: f64 = 0.5;

/// After a failed round of tries for a new line the next one waits this long while the song still sounds.
const REST: Duration = Duration::from_secs(2);

/// Less than this is left in the ring: nothing of the running item is to be heard any more.
const DRY: f64 = 0.001;

/// The running item has lost its stream (a converted song whose line broke, or a seek): a new one is
/// asked for on a thread of its own, and what lies in the ring sounds on meanwhile.
struct Rejoin {
    began: Instant,
    stage: Stage,
}

enum Stage {
    Asking {
        ticket: u64,
        since: Instant,
    },
    Missed {
        kind: FailKind,
        /// Worth another try.
        again: bool,
        since: Instant,
        /// The song has stood in a pause since.
        stood: bool,
    },
}

/// Frames mixed per step of a crossfade.
const FADE_CHUNK: usize = 2048;

/// A crossfade in progress: the outgoing item `a` and the incoming one (`State::cur`) are decoded side
/// by side and mixed into the ring with an equal-power curve.
struct Fade {
    a: Cur,
    a_buf: Vec<f32>,
    a_eof: bool,
    b_buf: Vec<f32>,
    b_eof: bool,
    /// Length of the fade and frames mixed so far.
    total: u64,
    done: u64,
    channels: usize,
    /// Gain of the outgoing item relative to the incoming one: the reader applies the incoming gain
    /// to the mix, so the outgoing item is scaled by this first.
    ratio: f32,
    /// The Start marker of the incoming item, written once the samples before it are in the ring.
    marker: Option<MarkerKind>,
}

impl Fade {
    fn frames(buf: &[f32], channels: usize) -> usize {
        buf.len() / channels
    }
}

/// Where in a decoded block of the running item the fade begins.
struct FadePlan {
    /// Frames of the block that still play on their own.
    head: usize,
    /// Length of the fade in frames.
    frames: u64,
}

enum Preload {
    None,
    Opening {
        ticket: u64,
        url: String,
        gain: f32,
        since: Instant,
    },
    Ready {
        url: String,
        gain: f32,
        item: Box<Item>,
    },
}

struct LoadReq {
    since: Instant,
    ticket: u64,
    url: String,
    epoch: u64,
    start_s: f64,
    gain: f32,
}

pub(crate) struct Pipeline {
    pub rx: Receiver<Cmd>,
    pub tx: Sender<Cmd>,
    pub writer: PcmWriter,
    pub notices: Sender<Notice>,
    pub fetcher: Arc<dyn RangeFetcher>,
    pub source: SourceConfig,
    pub preload_wait: Duration,
    pub open_timeout: Duration,
    pub shared: Arc<Shared>,
}

struct State {
    epoch: u64,
    cur: Option<Cur>,
    /// The item the decoder finished before it took over `cur`: the reader may still be inside it (the
    /// ring holds up to ~9 s), and a seek then belongs to it, not to `cur`.
    prev: Option<Cur>,
    preload: Preload,
    load: Option<LoadReq>,
    pending: Vec<f32>,
    pending_off: usize,
    fade: Option<Fade>,
    rejoin: Option<Rejoin>,
    /// The line of the running item failed for good; told once what is there has been heard.
    broken: Option<FailKind>,
    items: u64,
    tickets: u64,
    block: Vec<f32>,
    wait_since: Option<Instant>,
}

impl Pipeline {
    pub fn run(mut self) {
        crate::source::mark_decode_thread();
        let mut st = State {
            epoch: 0,
            cur: None,
            prev: None,
            preload: Preload::None,
            load: None,
            pending: Vec::new(),
            pending_off: 0,
            fade: None,
            rejoin: None,
            broken: None,
            items: 0,
            tickets: 0,
            block: Vec::new(),
            wait_since: None,
        };
        loop {
            // Commands first; sleep on them only when there is nothing to produce.
            let busy =
                st.cur.as_ref().is_some_and(|c| !c.end_sent) || st.pending_off < st.pending.len();
            let first = if busy {
                self.rx.try_recv().ok()
            } else {
                match self.rx.recv_timeout(Duration::from_millis(50)) {
                    Ok(c) => Some(c),
                    Err(RecvTimeoutError::Timeout) => None,
                    Err(RecvTimeoutError::Disconnected) => return,
                }
            };
            let mut next = first;
            while let Some(cmd) = next {
                if matches!(cmd, Cmd::Quit) {
                    return;
                }
                self.handle(&mut st, cmd);
                next = self.rx.try_recv().ok();
            }
            self.expire_openings(&mut st);
            self.fetch_far(&mut st);
            self.produce(&mut st);
        }
    }

    /// An item that does not open in time (a stuck server or HTTP client) fails the load
    /// like a server that is gone; its late answer finds no one waiting and is dropped.
    fn expire_openings(&self, st: &mut State) {
        if st
            .load
            .as_ref()
            .is_some_and(|r| r.since.elapsed() > self.open_timeout)
            && let Some(req) = st.load.take()
        {
            self.notice(Notice::Failed {
                epoch: req.epoch,
                kind: FailKind::Unreachable,
            });
        }
        if matches!(&st.preload, Preload::Opening { since, .. } if since.elapsed() > self.open_timeout)
        {
            st.preload = Preload::None;
            self.notice(Notice::PreloadFailed {
                kind: FailKind::Unreachable,
            });
        }
    }

    /// A command is on its way that wants another place or song: nothing of the old one is worth waiting for.
    fn outdated(&self, epoch: u64) -> bool {
        self.shared.epoch() != epoch
    }

    /// The running song is fetched far ahead once it has really been heard for a while: whoever skips from
    /// song to song pays for little.
    fn fetch_far(&self, st: &mut State) {
        let Some(cur) = st.cur.as_mut().filter(|c| !c.far) else {
            return;
        };
        if self.shared.heard_item.load(Ordering::Acquire) != cur.item_no {
            return;
        }
        let Some(at) = self.shared.heard_s(0.0) else {
            return;
        };
        if at - *cur.from.get_or_insert(at) >= self.source.far_after {
            cur.item.fetch_far(true);
            cur.far = true;
        }
    }

    /// The line of the running item is gone for good. What lies in the ring is heard first.
    fn break_off(&mut self, st: &mut State, kind: FailKind) {
        st.fade = None;
        // An item the engine went on to by itself counts as the running one even without a sound: else its
        // failure would be told of the song before.
        if let Some(cur) = st.cur.as_mut().filter(|c| c.needs_start && c.advanced) {
            self.writer.marker(MarkerKind::Start {
                epoch: st.epoch,
                item: cur.item_no,
                format: cur.item.fmt,
                gain: cur.gain,
                start_frame: 0,
                advanced: true,
                crossfade: false,
            });
            cur.needs_start = false;
            cur.advanced = false;
        }
        st.broken = Some(kind);
    }

    fn notice(&self, n: Notice) {
        let _ = self.notices.send(n);
    }

    fn open_async(&self, st: &mut State, url: &str) -> u64 {
        st.tickets += 1;
        let ticket = st.tickets;
        let (fetcher, cfg, tx, url, abort, asked) = (
            Arc::clone(&self.fetcher),
            self.source,
            self.tx.clone(),
            url.to_string(),
            Arc::clone(&self.shared.abort),
            Arc::clone(&self.shared.epoch),
        );
        let spawned = std::thread::Builder::new()
            .name("swiftly-audio-open".into())
            .spawn(move || {
                let result = Item::open(fetcher, &url, cfg, abort, asked);
                let _ = tx.send(Cmd::Opened { ticket, result });
            });
        if spawned.is_err() {
            let _ = self.tx.send(Cmd::Opened {
                ticket,
                result: Err(FailKind::Other),
            });
        }
        ticket
    }

    /// Asks for the stream of the running item anew, at the place where it was lost.
    fn ask_anew(&self, st: &mut State, began: Instant) {
        let Some(line) = st.cur.as_ref().and_then(|c| c.item.new_line()) else {
            return;
        };
        st.tickets += 1;
        let ticket = st.tickets;
        let tx = self.tx.clone();
        let spawned = std::thread::Builder::new()
            .name("swiftly-audio-rejoin".into())
            .spawn(move || {
                let result = line.open();
                let _ = tx.send(Cmd::Rejoined { ticket, result });
            });
        if spawned.is_err() {
            let _ = self.tx.send(Cmd::Rejoined {
                ticket,
                result: Err(Miss::Failed(FailKind::Other)),
            });
        }
        st.rejoin = Some(Rejoin {
            began,
            stage: Stage::Asking {
                ticket,
                since: Instant::now(),
            },
        });
    }

    /// The running item could not go on. True: only its stream is lost, and a new one is on its way.
    fn lost_line(&self, st: &mut State) -> bool {
        let Some(item) = st.cur.as_ref().map(|c| &c.item).filter(|i| i.is_lost()) else {
            return false;
        };
        let now = Instant::now();
        if let Some(kind) = item.given_up(self.source.attempts.max(1)) {
            st.rejoin = Some(Rejoin {
                began: now,
                stage: Stage::Missed {
                    kind,
                    again: false,
                    since: now,
                    stood: false,
                },
            });
        } else if self.shared.epoch() == st.epoch {
            self.ask_anew(st, now);
        }
        // Else a command is on its way that wants another place or song.
        true
    }

    /// Whether the running item has its stream. While it does not: asks again as long as the song still
    /// sounds, and gives up once nothing of it is left to hear. Nobody asks for a song that stands in a
    /// pause; it gets a new try when it plays again.
    fn on_line(&mut self, st: &mut State) -> bool {
        let Some(rejoin) = st.rejoin.as_mut() else {
            return true;
        };
        let began = rejoin.began;
        let nap = Duration::from_millis(2);
        match &mut rejoin.stage {
            Stage::Asking { since, .. } => {
                if since.elapsed() > self.open_timeout {
                    rejoin.stage = Stage::Missed {
                        kind: FailKind::Unreachable,
                        again: true,
                        since: Instant::now(),
                        stood: false,
                    };
                } else {
                    std::thread::sleep(nap);
                }
            }
            Stage::Missed { stood, .. } if !self.shared.playing.load(Ordering::Acquire) => {
                *stood = true;
                std::thread::sleep(Duration::from_millis(10));
            }
            Stage::Missed {
                kind,
                again,
                since,
                stood,
            } => {
                let (kind, again, since, stood) = (*kind, *again, *since, *stood);
                let dry = st
                    .cur
                    .as_ref()
                    .is_none_or(|c| self.writer.runs_dry(c.item.fmt, DRY));
                let patient = kind == FailKind::Unreachable
                    && again
                    && began.elapsed() < self.source.drop_patience;
                let rest = if dry { self.source.backoff } else { REST };
                if again && stood {
                    self.ask_anew(st, Instant::now());
                } else if dry && !patient {
                    self.give_up(st, kind);
                } else if again && since.elapsed() >= rest {
                    self.ask_anew(st, began);
                } else {
                    std::thread::sleep(nap);
                }
            }
        }
        false
    }

    /// No new stream came, and all that was there is heard.
    fn give_up(&mut self, st: &mut State, kind: FailKind) {
        st.rejoin = None;
        if !st.cur.as_mut().is_some_and(|c| c.item.ends_here(kind)) {
            self.break_off(st, kind);
        }
    }

    fn reset_output(st: &mut State) {
        st.pending.clear();
        st.pending_off = 0;
        st.wait_since = None;
    }

    fn handle(&mut self, st: &mut State, cmd: Cmd) {
        match cmd {
            Cmd::Load {
                epoch,
                url,
                start_s,
                gain,
            } => {
                st.epoch = epoch;
                Self::reset_output(st);
                st.load = None;
                // A skip wins over a new line for the song before.
                st.rejoin = None;
                st.broken = None;
                st.prev = None;
                st.fade = None;
                // The running item is the one wanted (the prepared item was already taken over at its
                // end): reuse it from the start.
                if let Some(cur) = st.cur.take().filter(|c| c.url == url) {
                    self.start_item(st, cur.item, url, epoch, start_s, gain, true);
                    return;
                }
                st.cur = None;
                match std::mem::replace(&mut st.preload, Preload::None) {
                    Preload::Ready { url: u, item, .. } if u == url => {
                        self.start_item(st, *item, url, epoch, start_s, gain, false);
                    }
                    Preload::Opening { ticket, url: u, .. } if u == url => {
                        st.load = Some(LoadReq {
                            since: Instant::now(),
                            ticket,
                            epoch,
                            url,
                            start_s,
                            gain,
                        });
                    }
                    _ => {
                        let ticket = self.open_async(st, &url);
                        st.load = Some(LoadReq {
                            since: Instant::now(),
                            ticket,
                            epoch,
                            url,
                            start_s,
                            gain,
                        });
                    }
                }
            }
            Cmd::Preload { url, gain } => {
                let same = match &st.preload {
                    Preload::Opening { url: u, .. } | Preload::Ready { url: u, .. } => *u == url,
                    Preload::None => false,
                };
                if !same {
                    let ticket = self.open_async(st, &url);
                    st.preload = Preload::Opening {
                        ticket,
                        url,
                        gain,
                        since: Instant::now(),
                    };
                }
            }
            Cmd::ClearPreload => {
                st.preload = Preload::None;
                self.leave_taken_over(st);
            }
            Cmd::Seek { epoch, seconds } => {
                st.epoch = epoch;
                Self::reset_output(st);
                // A seek wins over a new line for the old place.
                st.rejoin = None;
                st.broken = None;
                if let Some(req) = st.load.as_mut() {
                    req.epoch = epoch;
                    req.start_s = seconds;
                } else if !self.outdated(epoch) {
                    // (Only the last of many seeks is carried out: each one may wait for the network.)
                    // A seek ends a fade: the reader may still be in the outgoing item (then the seek
                    // belongs to it and the incoming one goes back to the prepared slot), or already
                    // in the incoming one.
                    if let Some(fade) = st.fade.take() {
                        st.prev = Some(fade.a);
                    }
                    self.step_back_if_reader_is_behind(st);
                    let Some(cur) = st.cur.as_mut() else { return };
                    // At the new place it has to be heard for a while again.
                    cur.item.fetch_far(false);
                    cur.far = false;
                    cur.from = None;
                    match cur.item.seek(seconds) {
                        // Cut short by the next command, which finds the item as it is.
                        Err(_) if self.shared.epoch() != epoch => {}
                        Ok(()) => {
                            cur.needs_start = true;
                            cur.advanced = false;
                            cur.eof = false;
                            cur.end_sent = false;
                        }
                        Err(kind) => {
                            st.cur = None;
                            self.notice(Notice::Failed { epoch, kind });
                        }
                    }
                }
            }
            Cmd::Stop { epoch } => {
                st.epoch = epoch;
                st.cur = None;
                st.rejoin = None;
                st.broken = None;
                st.prev = None;
                st.fade = None;
                st.load = None;
                st.preload = Preload::None;
                Self::reset_output(st);
            }
            Cmd::Opened { ticket, result } => {
                if st.load.as_ref().is_some_and(|r| r.ticket == ticket) {
                    let Some(req) = st.load.take() else { return };
                    match result {
                        Ok(item) => {
                            self.start_item(
                                st,
                                item,
                                req.url,
                                req.epoch,
                                req.start_s,
                                req.gain,
                                false,
                            );
                        }
                        Err(kind) => self.notice(Notice::Failed {
                            epoch: req.epoch,
                            kind,
                        }),
                    }
                } else if matches!(&st.preload, Preload::Opening { ticket: t, .. } if *t == ticket)
                {
                    let Preload::Opening { url, gain, .. } =
                        std::mem::replace(&mut st.preload, Preload::None)
                    else {
                        return;
                    };
                    match result {
                        Ok(item) => {
                            st.preload = Preload::Ready {
                                url,
                                gain,
                                item: Box::new(item),
                            };
                        }
                        Err(kind) => self.notice(Notice::PreloadFailed { kind }),
                    }
                }
            }
            Cmd::Rejoined { ticket, result } => {
                let asked = st
                    .rejoin
                    .as_mut()
                    .filter(|r| matches!(r.stage, Stage::Asking { ticket: t, .. } if t == ticket));
                let (Some(rejoin), Some(cur)) = (asked, st.cur.as_mut()) else {
                    return;
                };
                let kind = match result {
                    Ok(fresh) => {
                        cur.item.join(fresh);
                        // The new stream starts with the near window.
                        cur.far = false;
                        st.rejoin = None;
                        return;
                    }
                    Err(Miss::Empty) if cur.item.nothing_follows() => {
                        st.rejoin = None;
                        return;
                    }
                    Err(Miss::Empty) => FailKind::Network,
                    Err(Miss::Failed(kind)) => kind,
                };
                rejoin.stage = Stage::Missed {
                    kind,
                    again: matches!(kind, FailKind::Network | FailKind::Unreachable),
                    since: Instant::now(),
                    stood: false,
                };
            }
            Cmd::Quit => {}
        }
    }

    /// The prepared item is not wanted any more, but the decoder went on with it already while the one before is still heard:
    /// what lies in the ring of it is skipped, and whatever is prepared next follows the item that is heard.
    fn leave_taken_over(&mut self, st: &mut State) {
        let heard = self.shared.heard_item.load(Ordering::Acquire);
        let (Some(prev), Some(cur)) = (&st.prev, &st.cur) else {
            return;
        };
        if st.fade.is_some()
            || prev.item_no != heard
            || self.shared.fading_into.load(Ordering::Acquire) == cur.item_no
        {
            return;
        }
        self.shared.dropped.store(cur.item_no, Ordering::Release);
        Self::reset_output(st);
        st.rejoin = None;
        st.broken = None;
        st.cur = st.prev.take();
        st.wait_since = Some(Instant::now());
    }

    /// A seek arrives after the decoder went on with the prepared item, but the reader still plays the
    /// previous one: the seek belongs to the previous item. It becomes the running item again and the
    /// one that was taken over goes back to the prepared slot (rewound).
    fn step_back_if_reader_is_behind(&mut self, st: &mut State) {
        let Some(prev) = st.prev.take() else { return };
        self.shared.fading_into.store(0, Ordering::Release);
        let reader = self.shared.heard_item.load(Ordering::Acquire);
        let Some(cur) = st.cur.take() else {
            st.cur = Some(prev);
            return;
        };
        if reader >= cur.item_no || reader != prev.item_no {
            st.cur = Some(cur);
            return;
        }
        if matches!(st.preload, Preload::None) {
            let mut taken = cur;
            if taken.item.seek(0.0).is_ok() {
                st.preload = if taken.item.is_lost() {
                    Preload::Opening {
                        ticket: self.open_async(st, &taken.url),
                        url: taken.url,
                        gain: taken.gain,
                        since: Instant::now(),
                    }
                } else {
                    Preload::Ready {
                        url: taken.url,
                        gain: taken.gain,
                        item: Box::new(taken.item),
                    }
                };
            }
        }
        st.cur = Some(prev);
    }

    #[allow(clippy::too_many_arguments)]
    fn start_item(
        &mut self,
        st: &mut State,
        mut item: Item,
        url: String,
        epoch: u64,
        start_s: f64,
        gain: f32,
        reuse: bool,
    ) {
        item.fetch_far(false);
        // (A seek that is cut short by the next command leaves the item to that one.)
        if (start_s > 0.0 || reuse)
            && let Err(kind) = item.seek(start_s)
            && !self.outdated(epoch)
        {
            self.notice(Notice::Failed { epoch, kind });
            return;
        }
        self.notice(Notice::Opened {
            epoch,
            duration: item.duration_s,
            format: item.fmt,
        });
        st.items += 1;
        st.cur = Some(Cur {
            url,
            item,
            gain,
            item_no: st.items,
            needs_start: true,
            advanced: false,
            eof: false,
            end_sent: false,
            far: false,
            from: None,
        });
    }

    /// One step of work: flush pending samples, or decode the next block.
    fn produce(&mut self, st: &mut State) {
        if st.pending_off < st.pending.len() {
            let n = self.writer.write(&st.pending[st.pending_off..]);
            st.pending_off += n;
            if st.pending_off < st.pending.len() {
                std::thread::sleep(Duration::from_millis(2));
                return;
            }
            st.pending.clear();
            st.pending_off = 0;
        }
        if !self.writer.marker_space() {
            std::thread::sleep(Duration::from_millis(2));
            return;
        }
        if self.outdated(st.epoch) {
            std::thread::sleep(Duration::from_millis(1));
            return;
        }
        if let Some(kind) = st.broken {
            let silent = st
                .cur
                .as_ref()
                .is_none_or(|c| self.writer.runs_dry(c.item.fmt, DRY));
            if silent && self.writer.all_told() {
                st.broken = None;
                st.cur = None;
                self.notice(Notice::Failed {
                    epoch: st.epoch,
                    kind,
                });
            } else {
                std::thread::sleep(Duration::from_millis(2));
            }
            return;
        }
        if !self.on_line(st) {
            return;
        }
        let epoch = st.epoch;
        if st.fade.is_some() {
            self.produce_fade(st);
            return;
        }
        if let (Some(prev), Some(cur)) = (&st.prev, &st.cur)
            && (self.shared.heard_item.load(Ordering::Acquire) >= cur.item_no
                || prev.item_no >= cur.item_no)
        {
            st.prev = None;
        }
        let Some(cur) = st.cur.as_mut() else { return };
        if cur.eof {
            self.at_end(st);
            return;
        }
        match cur.item.next_block(&mut st.block) {
            Ok(Some(_)) if st.block.is_empty() => {}
            Ok(Some(start_frame)) => {
                if cur.needs_start || cur.item.fmt_changed {
                    cur.item.fmt_changed = false;
                    self.writer.marker(MarkerKind::Start {
                        epoch,
                        item: cur.item_no,
                        format: cur.item.fmt,
                        gain: cur.gain,
                        start_frame,
                        advanced: cur.advanced,
                        crossfade: false,
                    });
                    cur.needs_start = false;
                    cur.advanced = false;
                }
                let channels = usize::from(cur.item.fmt.channels.max(1));
                let plan = plan_fade(
                    &self.shared,
                    &st.preload,
                    cur,
                    start_frame,
                    st.block.len() / channels,
                );
                if let Some(plan) = plan {
                    let tail = st.block[plan.head * channels..].to_vec();
                    if self.begin_fade(st, tail, plan.frames) {
                        st.block.truncate(plan.head * channels);
                    }
                }
                std::mem::swap(&mut st.pending, &mut st.block);
                st.pending_off = self.writer.write(&st.pending);
            }
            Ok(None) => {
                cur.eof = true;
                st.wait_since = Some(Instant::now());
                self.at_end(st);
            }
            Err(kind) => {
                if !self.lost_line(st) {
                    self.fail(st, epoch, kind);
                }
            }
        }
    }

    /// The running item cannot go on.
    fn fail(&mut self, st: &mut State, epoch: u64, kind: FailKind) {
        match kind {
            // A command cut the read short: it finds the item as it is.
            _ if self.outdated(epoch) => {}
            FailKind::Network | FailKind::Unreachable => self.break_off(st, kind),
            FailKind::Decode | FailKind::NotFound | FailKind::Other => {
                st.cur = None;
                st.fade = None;
                self.notice(Notice::Failed { epoch, kind });
            }
        }
    }

    /// Starts the fade into the prepared item: `tail` is what is left of the running item's last
    /// decoded block (inside the fade), `frames` the fade length. Returns false (nothing changed)
    /// when the prepared item cannot start now.
    fn begin_fade(&mut self, st: &mut State, tail: Vec<f32>, frames: u64) -> bool {
        let Preload::Ready { url, gain, item } = std::mem::replace(&mut st.preload, Preload::None)
        else {
            return false;
        };
        let (url, mut item) = (url, *item);
        let restore = |st: &mut State, url: String, mut item: Item| {
            let _ = item.seek(0.0);
            st.preload = Preload::Ready {
                url,
                gain,
                item: Box::new(item),
            };
        };
        let mut first = Vec::new();
        let b_start = match item.next_block(&mut first) {
            Ok(Some(start)) => start,
            _ => {
                restore(st, url, item);
                return false;
            }
        };
        let Some(a) = st.cur.take() else {
            restore(st, url, item);
            return false;
        };
        if item.fmt.rate != a.item.fmt.rate
            || item.fmt.channels != a.item.fmt.channels
            || item.fmt_changed
        {
            st.cur = Some(a);
            restore(st, url, item);
            return false;
        }
        st.items += 1;
        self.shared.fading_into.store(st.items, Ordering::Release);
        let marker = MarkerKind::Start {
            epoch: st.epoch,
            item: st.items,
            format: item.fmt,
            gain,
            start_frame: b_start,
            advanced: true,
            crossfade: true,
        };
        let fade = Fade {
            channels: usize::from(item.fmt.channels.max(1)),
            ratio: a.gain / gain,
            a,
            a_buf: tail,
            a_eof: false,
            b_buf: first,
            b_eof: false,
            total: frames,
            done: 0,
            marker: Some(marker),
        };
        st.cur = Some(Cur {
            url,
            item,
            gain,
            item_no: st.items,
            needs_start: false,
            advanced: false,
            eof: false,
            end_sent: false,
            far: false,
            from: None,
        });
        st.fade = Some(fade);
        true
    }

    /// One step of the fade: top up both decoders, mix what both have, and when the fade is over
    /// hand the rest of the incoming item to the normal path.
    fn produce_fade(&mut self, st: &mut State) {
        let epoch = st.epoch;
        let Some(mut fade) = st.fade.take() else {
            return;
        };
        if let Some(marker) = fade.marker.take() {
            self.writer.marker(marker);
        }
        let ch = fade.channels;
        // Top up (one block each when they hold less than a chunk).
        if !fade.a_eof && Fade::frames(&fade.a_buf, ch) < FADE_CHUNK {
            match fade.a.item.next_block(&mut st.block) {
                Ok(Some(_)) => fade.a_buf.extend_from_slice(&st.block),
                // The outgoing item ended early (or broke): the rest of the fade is the incoming one alone.
                Ok(None) | Err(_) => fade.a_eof = true,
            }
        }
        if !fade.b_eof && Fade::frames(&fade.b_buf, ch) < FADE_CHUNK {
            let result = match st.cur.as_mut() {
                Some(cur) => cur.item.next_block(&mut st.block),
                None => Ok(None),
            };
            match result {
                Ok(Some(_)) => fade.b_buf.extend_from_slice(&st.block),
                Ok(None) => fade.b_eof = true,
                Err(kind) => {
                    // The fade goes on where it stands once the new stream is there.
                    st.fade = Some(fade);
                    if !self.lost_line(st) {
                        self.fail(st, epoch, kind);
                    }
                    return;
                }
            }
        }
        let a_have = Fade::frames(&fade.a_buf, ch);
        let b_have = Fade::frames(&fade.b_buf, ch);
        let left = usize::try_from(fade.total - fade.done).unwrap_or(usize::MAX);
        let mut n = FADE_CHUNK.min(left);
        if !fade.a_eof {
            n = n.min(a_have);
        }
        if !fade.b_eof {
            n = n.min(b_have);
        }
        st.pending.clear();
        st.pending_off = 0;
        st.pending.reserve(n * ch);
        let total = fade.total as f64;
        for i in 0..n {
            let t = (fade.done + i as u64) as f64 / total;
            let angle = t * std::f64::consts::FRAC_PI_2;
            let out_gain = angle.cos() as f32 * fade.ratio;
            let in_gain = angle.sin() as f32;
            for c in 0..ch {
                let a = if i < a_have {
                    fade.a_buf[i * ch + c]
                } else {
                    0.0
                };
                let b = if i < b_have {
                    fade.b_buf[i * ch + c]
                } else {
                    0.0
                };
                st.pending.push(a * out_gain + b * in_gain);
            }
        }
        fade.a_buf.drain(..(n.min(a_have) * ch));
        fade.b_buf.drain(..(n.min(b_have) * ch));
        fade.done += n as u64;
        if fade.done >= fade.total {
            // Over: the rest of the incoming block goes on as it is.
            st.pending.extend_from_slice(&fade.b_buf);
            if let Some(cur) = st.cur.as_mut() {
                cur.eof = fade.b_eof;
            }
            // The reader may still be in front of the fade: a seek then belongs to the outgoing item.
            st.prev = Some(fade.a);
        } else {
            st.fade = Some(fade);
        }
        st.pending_off = self.writer.write(&st.pending);
    }

    /// The running item is decoded to its end: continue with the prepared one, wait for it while it
    /// opens, or close the stream.
    fn at_end(&mut self, st: &mut State) {
        let epoch = st.epoch;
        let Some(cur) = st.cur.as_ref().filter(|c| !c.end_sent) else {
            return; // the stream was closed: the machine loads the next item itself
        };
        let dry = self.writer.runs_dry(cur.item.fmt, CLOSE_AT);
        match std::mem::replace(&mut st.preload, Preload::None) {
            Preload::Ready { url, gain, item } => {
                st.items += 1;
                st.prev = st.cur.take();
                st.cur = Some(Cur {
                    url,
                    item: *item,
                    gain,
                    item_no: st.items,
                    needs_start: true,
                    advanced: true,
                    eof: false,
                    end_sent: false,
                    far: false,
                    from: None,
                });
                st.wait_since = None;
            }
            opening @ Preload::Opening { .. } => {
                let waited = st
                    .wait_since
                    .is_some_and(|t| t.elapsed() > self.preload_wait);
                if waited && dry {
                    self.finish(st, epoch);
                } else {
                    st.preload = opening;
                    std::thread::sleep(Duration::from_millis(2));
                }
            }
            Preload::None if dry => self.finish(st, epoch),
            Preload::None => std::thread::sleep(Duration::from_millis(2)),
        }
    }

    fn finish(&mut self, st: &mut State, epoch: u64) {
        if let Some(cur) = st.cur.as_mut()
            && !cur.end_sent
        {
            cur.end_sent = true;
            self.writer.marker(MarkerKind::End { epoch });
        }
    }
}

/// Whether the block just decoded of `cur` reaches into the fade zone, and if so where the fade begins.
/// No fade without a prepared item that is ready, a fade length, equal formats, and a known length of
/// the running item (the fade starts that far before its end). A converted song fades by the length its
/// address tells; when its rest arrives late, the fade starts later and is shorter.
fn plan_fade(
    shared: &Shared,
    preload: &Preload,
    cur: &Cur,
    start_frame: u64,
    block_frames: usize,
) -> Option<FadePlan> {
    let ms = shared.crossfade_ms.load(Ordering::Relaxed);
    if ms == 0 {
        return None;
    }
    let Preload::Ready {
        gain, item: next, ..
    } = preload
    else {
        return None;
    };
    let fmt = cur.item.fmt;
    if next.fmt.rate != fmt.rate || next.fmt.channels != fmt.channels || *gain < 1e-3 {
        return None;
    }
    let total = cur.item.fade_end()?;
    let mut wanted = u64::from(ms) * u64::from(fmt.rate) / 1000;
    // Never longer than half of the incoming item.
    if let Some(next_total) = next.told_frames() {
        wanted = wanted.min(next_total / 2);
    }
    let end = start_frame + block_frames as u64;
    let zone_start = total.saturating_sub(wanted);
    if end <= zone_start || end > total + u64::from(fmt.rate) {
        return None;
    }
    let begin = zone_start.max(start_frame);
    let frames = total.saturating_sub(begin);
    // A sliver of a fade is not worth it (a seek into the last moments of the item).
    if frames < u64::from(fmt.rate) / 20 {
        return None;
    }
    Some(FadePlan {
        head: usize::try_from(begin - start_frame).ok()?,
        frames,
    })
}
