//! The network goes away under music that plays: the player stays at the song and its place and tries
//! again by itself, with growing pauses, until sound comes or [`RESUME_ON_LINE`] is over.
//!
//! In a pause between two tries the state is [`State::Loading`] with the wish to play: for the listener it
//! is a song that loads. Pause, stop, skip and a new queue end the waiting, a jump moves the place the next
//! try starts at, play and a reported network try at once. Once it is given up the player stands in
//! [`State::Failed`] at the same place, where play goes on.

use super::*;

/// Seconds before each try, the last one repeats: seven tries at most until the player gives up. (The engine
/// has asked several times itself before it reports a failure.)
const PAUSES: [f64; 6] = [1.0, 2.0, 4.0, 8.0, 16.0, 30.0];
/// So many seconds of the song have to be heard before the next failure counts as a new one: a line that
/// comes back only for moments must not start over with short pauses each time.
const STEADY: f64 = 10.0;
/// Seconds before a prepared song whose line failed is asked for again; doubles up to four times this.
const PREPARE_AGAIN: f64 = 15.0;

/// The line of the running song failed.
#[derive(Debug, Clone, Copy)]
pub(super) struct Outage {
    entry: EntryId,
    /// Unix seconds: they also count while the app sleeps.
    since: f64,
    /// Where the song stood.
    pub(super) from: f64,
    tries: usize,
    /// When the next try is due (monotonic); `None` while one is on its way, and once there is sound.
    pub(super) next: Option<f64>,
}

/// The line of a prepared song failed.
#[derive(Debug, Clone, Copy)]
pub(super) struct PrepareAgain {
    entry: EntryId,
    tries: u32,
    /// Monotonic; `None` once it was asked for again.
    at: Option<f64>,
}

impl<R: ShuffleRng> Player<R> {
    /// The player waits for its next try; nothing is loaded.
    pub(super) fn pausing(&self) -> bool {
        self.outage.is_some_and(|o| o.next.is_some())
    }

    /// When a try is due (monotonic).
    pub(super) fn try_due(&self) -> Option<f64> {
        self.outage.and_then(|o| o.next)
    }

    /// When the prepared song is due to be asked for again. In a pause nobody needs it.
    pub(super) fn prepare_due(&self) -> Option<f64> {
        self.prepare_again
            .filter(|_| self.state == State::Playing)
            .and_then(|p| p.at)
    }

    /// The line failed: waits at the song, or stands at once where nobody wants to hear it now. That also
    /// holds for a queue that has not made a sound yet: the listener looks at it and has to be told.
    pub(super) fn line_failed(&mut self, now: Now, out: &mut Vec<Command>) {
        let wish = self.wants_play();
        if wish && self.sounded {
            self.wait_for_the_line(now, out);
        } else {
            self.fail(self.line_reason(), wish, now, out);
        }
    }

    pub(super) fn line_reason(&self) -> FailReason {
        if self.no_line() {
            FailReason::Offline
        } else {
            FailReason::Engine(FailKind::Unreachable)
        }
    }

    fn wait_for_the_line(&mut self, now: Now, out: &mut Vec<Command>) {
        let Some(entry) = self.current_entry() else {
            return;
        };
        let known = self
            .outage
            .filter(|o| o.entry == entry && o.since <= now.unix);
        let outage = known.unwrap_or(Outage {
            entry,
            since: now.unix,
            from: self.position,
            tries: 0,
            next: None,
        });
        let left = outage.since + RESUME_ON_LINE - now.unix;
        if left <= 0.0 {
            self.fail(self.line_reason(), false, now, out);
            return;
        }
        self.end_run(false, out);
        let pause = PAUSES[outage.tries.min(PAUSES.len() - 1)];
        self.outage = Some(Outage {
            tries: outage.tries + 1,
            next: Some(now.mono + pause.min(left)),
            ..outage
        });
        self.preload = None;
        self.landing = None;
        if let Some(c) = self.current.as_mut() {
            c.loaded = false;
            c.engine_playing = false;
            c.copy = None;
            c.slipped = false;
        }
        self.state = State::Loading { autoplay: true };
        self.waiting_since.get_or_insert(now.mono);
        self.clock.set(self.position, 0.0, now.mono);
    }

    /// Time passed: the next try, or the end of the waiting.
    pub(super) fn outage_tick(&mut self, now: Now, out: &mut Vec<Command>) {
        if self.try_due().is_none_or(|at| now.mono < at) {
            return;
        }
        let Some(outage) = self.outage else {
            return;
        };
        let left = outage.since + RESUME_ON_LINE - now.unix;
        // (Two clocks: a hair before the end is the end.)
        if left <= 0.01 {
            self.fail(self.line_reason(), false, now, out);
        } else if self.no_line() {
            // Nothing to ask for; the system reports the next network.
            if let Some(o) = self.outage.as_mut() {
                o.next = Some(now.mono + left);
            }
        } else {
            self.try_again(now, out);
        }
    }

    /// Asks for the song anew, at its place. A try that is still on its way is replaced.
    pub(super) fn try_again(&mut self, now: Now, out: &mut Vec<Command>) {
        let Some(entry) = self.queue.current().cloned() else {
            return;
        };
        if let Some(o) = self.outage.as_mut() {
            o.next = None;
        }
        self.preload = None;
        self.landing = None;
        self.state = State::Loading { autoplay: true };
        self.waiting_since.get_or_insert(now.mono);
        self.current = Some(Current::fresh(&entry));
        out.push(Command::ResolveUrl {
            entry: entry.id,
            item: entry.item,
            network: self.connection,
            role: UrlRole::Current,
        });
    }

    /// Whether the report of `new` starts a try at once: in a pause any network does, while a try is on
    /// its way only another line than the one it uses.
    pub(super) fn outage_ends_with(&self, new: Connection, now: Now) -> bool {
        self.state == State::Loading { autoplay: true }
            && self.outage.is_some_and(|o| {
                now.unix - o.since < RESUME_ON_LINE && (o.next.is_some() || new != self.connection)
            })
    }

    /// The network is another one: its first failure is followed by a short pause again.
    pub(super) fn try_on_new_line(&mut self, now: Now, out: &mut Vec<Command>) {
        if let Some(o) = self.outage.as_mut() {
            o.tries = 0;
        }
        self.try_again(now, out);
    }

    /// The listener wants silence while the player waits: it stands at its place, and nothing starts by
    /// itself any more.
    pub(super) fn stop_waiting(&mut self, now: Now, out: &mut Vec<Command>) {
        if self.outage.is_some() {
            self.fail(self.line_reason(), false, now, out);
        }
    }

    /// A jump while the player waits or tries.
    pub(super) fn seek_in_outage(&mut self, seconds: f64, now: Now, out: &mut Vec<Command>) {
        let end = self.duration.unwrap_or(seconds) - SEEK_END_MARGIN;
        let target = seconds.min(end).max(0.0);
        self.position = target;
        self.clock.set(target, 0.0, now.mono);
        let Some(o) = self.outage.as_mut() else {
            return;
        };
        o.from = target;
        // The song is being loaded for the old place already.
        if o.next.is_none()
            && self.current.as_ref().is_some_and(|c| c.path.is_some())
            && let State::Loading { autoplay } = self.state
        {
            self.try_again(now, out);
            self.state = State::Loading { autoplay };
        }
    }

    /// Sound at `p`: after a while the outage is over.
    pub(super) fn outage_heard(&mut self, p: f64) {
        if self.outage.is_some_and(|o| p - o.from >= STEADY) {
            self.outage = None;
        }
    }

    /// The prepared song failed. Its line is worth another try: a tunnel that lies in the middle of this
    /// song must not cost the change to the next one its seam.
    pub(super) fn preload_failed(&mut self, kind: FailKind, now: Now) {
        let Some(p) = self.preload.take() else {
            return;
        };
        self.failed_preload.insert(p.entry);
        if kind != FailKind::Unreachable {
            return;
        }
        let tries = self
            .prepare_again
            .filter(|a| a.entry == p.entry)
            .map_or(0, |a| a.tries);
        self.prepare_again = Some(PrepareAgain {
            entry: p.entry,
            tries: tries + 1,
            at: Some(now.mono + PREPARE_AGAIN * f64::from(1u32 << tries.min(2))),
        });
    }

    /// Time passed: the reconcile after this input asks for the prepared song again.
    pub(super) fn prepare_tick(&mut self, now: Now) {
        if self.prepare_due().is_some_and(|at| now.mono >= at)
            && let Some(again) = self.prepare_again.as_mut()
        {
            again.at = None;
            self.failed_preload.remove(&again.entry);
        }
    }
}
