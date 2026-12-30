//! The column on the right as the desk keeps it: which pane stands, the line it follows, the song that is moved in the queue,
//! and the folded sidebar that lies over the page for a moment.

use std::sync::Arc;

use swiftly_motion::catalogue::Id;
use swiftly_music_vm as vm;
use swiftly_ui::Motion;

use super::{Desk, EDGE, EDGE_SPEED, Slider};
use crate::connect::Heard;
use crate::metric::Layout;
use crate::net::MusicTransport;
use crate::view::side::{self, Lifted, Pane, Same, SideShown, Words};

/// The bars of a text come after this wait, and after this long it counts as not loaded.
const BARS_AFTER_MS: f64 = 300.0;
const GIVE_UP_MS: f64 = 12_000.0;
/// So long the lines stay where they were scrolled to.
const STRAY_MS: f64 = 4_000.0;
/// So long a removal can be taken back.
const UNDO_MS: f64 = 5_000.0;
/// The lifted song glides into its place.
const LANDING_MS: f64 = 260.0;

/// A song of the queue under the hand.
#[derive(Clone, Copy)]
struct Lift {
    entry: u64,
    from: usize,
    to: usize,
    /// How far under the row's top it was taken.
    grip: f32,
    /// Its top in the window.
    y: f32,
    /// Let go: it is in its place at this moment.
    lands: Option<f64>,
}

/// See the module.
pub(super) struct Column {
    /// What it shows; it stays from one song to the next.
    pane: Pane,
    /// The column lies over the page, in a window too narrow to have it beside.
    up: bool,
    /// The folded sidebar lies over the page.
    pub sidebar: bool,
    /// The song whose text is loading, and since when.
    loading: Option<(Option<String>, f64)>,
    /// The text and the line the pane was brought to.
    text: Option<u64>,
    line: Option<Option<usize>>,
    strayed_until: f64,
    /// The offer to take a removal back, and its end.
    undo: Option<((String, usize), f64)>,
    lift: Option<Lift>,
    /// What stands for the queue of another device.
    none: Arc<vm::QueuePart>,
}

impl Column {
    /// The column as a window begins with it.
    pub(super) fn showing(pane: Pane) -> Self {
        Self {
            pane,
            up: false,
            sidebar: false,
            loading: None,
            text: None,
            line: None,
            strayed_until: 0.0,
            undo: None,
            lift: None,
            none: Arc::new(vm::QueuePart {
                version: 0,
                rows: Vec::new(),
                current: None,
                repeat: vm::Repeat::Off,
                shuffle: false,
                undo_title: None,
                undo_count: 0,
            }),
        }
    }
}

impl Column {
    /// What the column shows for the running song; `slid` is the place in milliseconds the time line is dragged to.
    pub(super) fn shown(
        &mut self,
        player: &vm::PlayerVm<MusicTransport>,
        heard: &Heard,
        slid: Option<u64>,
        now: f64,
        layout: Layout,
    ) -> Option<SideShown> {
        let over = !layout.column_beside;
        if heard.now.entry.is_none() || (over && !self.up) {
            return None;
        }
        let lyrics = player.lyrics();
        let words = self.words(&lyrics, now);
        Some(SideShown {
            pane: self.pane,
            over,
            words,
            line: line_of(&lyrics, slid),
            lyrics: Same(lyrics),
            queue: Same(if heard.mirrored() {
                Arc::clone(&self.none)
            } else {
                player.queue()
            }),
            mirrored: heard.mirrored(),
            lifted: self.lift.map(|l| Lifted {
                from: l.from,
                to: l.to,
                y: l.y.round(),
                lands: l.lands.is_some(),
            }),
        })
    }

    fn words(&mut self, part: &vm::LyricsPart, now: f64) -> Words {
        use vm::LyricsState as S;
        if part.state != S::Loading {
            self.loading = None;
        }
        match part.state {
            S::Synced | S::Plain if !part.lines.is_empty() => Words::Text,
            S::Synced | S::Plain | S::Missing | S::Disabled => Words::None,
            S::Failed => Words::Failed,
            S::Loading => {
                if self
                    .loading
                    .as_ref()
                    .is_none_or(|(t, _)| *t != part.track_id)
                {
                    self.loading = Some((part.track_id.clone(), now));
                }
                match now - self.loading.as_ref().map_or(now, |(_, since)| *since) {
                    waits if waits < BARS_AFTER_MS => Words::Quiet,
                    waits if waits < GIVE_UP_MS => Words::Bars,
                    _ => Words::Failed,
                }
            }
        }
    }

    /// When the column changes without news.
    pub(super) fn next(&self, now: f64) -> Option<f64> {
        let loading = self
            .loading
            .iter()
            .flat_map(|(_, t)| [t + BARS_AFTER_MS, t + GIVE_UP_MS]);
        let undo = self.undo.iter().map(|(_, until)| *until);
        let lands = self.lift.and_then(|l| l.lands);
        loading
            .chain([self.strayed_until])
            .chain(undo)
            .chain(lands)
            .filter(|t| *t > now)
            .reduce(f64::min)
    }

    /// The lifted song goes back to where it was.
    pub(super) fn drop_lift(&mut self) -> bool {
        self.lift.take().is_some()
    }
}

fn line_of(part: &vm::LyricsPart, slid: Option<u64>) -> Option<usize> {
    match slid {
        Some(ms) => part.line_at(ms),
        None => part.current,
    }
}

impl Desk {
    /// The pane that stands: only while there is a song.
    pub(super) fn pane(&self) -> Option<Pane> {
        (self.layout().column_beside || self.column_over()).then_some(self.side.pane)
    }

    fn has_song(&self) -> bool {
        self.session()
            .is_some_and(|s| s.heard().now.entry.is_some())
    }

    /// How the window is divided now.
    pub(crate) fn layout(&self) -> Layout {
        Layout::of(self.size.w, self.size.h, self.has_song())
    }

    /// The column lies over the page.
    pub(super) fn column_over(&self) -> bool {
        self.side.up && self.has_song() && !self.layout().column_beside
    }

    /// Lyrics or queue in the player. The column shows it, and the song again on the second click; where it lies over the page
    /// the second click takes it away.
    pub(super) fn toggle_pane(&mut self, wanted: Pane) {
        let again = self.pane() == Some(wanted);
        if self.layout().column_beside {
            self.set_pane(if again { Pane::Song } else { wanted });
        } else if again {
            self.close_column();
        } else {
            self.set_pane(wanted);
            self.side.up = true;
        }
    }

    /// The capsule: the column as it was last, or away with it.
    pub(super) fn toggle_column(&mut self) {
        self.set_pane(self.side.pane);
        self.side.up = !self.side.up;
    }

    pub(super) fn close_column(&mut self) {
        self.side.up = false;
        self.side.lift = None;
        self.dirty = true;
    }

    fn set_pane(&mut self, pane: Pane) {
        if self.side.pane != pane {
            self.wiring().keep_pane(pane);
        }
        let side = &mut self.side;
        side.pane = pane;
        side.text = None;
        side.strayed_until = 0.0;
        side.lift = None;
        side.loading = None;
        // The server may have a text by now; the core decides whether it is asked.
        if pane != Pane::Queue
            && let Some(s) = self.session()
        {
            let part = s.player.lyrics();
            if part.state == vm::LyricsState::Missing && part.track_id.is_some() {
                s.player.send(vm::PlayerIntent::RetryLyrics);
            }
        }
        self.dirty = true;
    }

    /// Whether something lies over the page and the player.
    pub(super) fn covered(&self) -> bool {
        self.settings.is_some()
            || self.people.is_some()
            || self.has_dialog()
            || self.side.sidebar
            || self.support_open()
    }

    /// The place in the song the time line is dragged to, in milliseconds.
    pub(super) fn slid(&self) -> Option<u64> {
        let (Slider::Seek, share) = self.drag? else {
            return None;
        };
        let total = self.session()?.heard().now.duration?;
        Some((f64::from(share) * total * 1000.0).max(0.0) as u64)
    }

    // ---- lyrics ----------------------------------------------------------------------------------------------

    /// The song goes on from this line, and the lines follow it again.
    pub(super) fn go_to_line(&mut self, index: usize) {
        self.side.strayed_until = 0.0;
        self.side.line = None;
        self.player(vm::PlayerIntent::SeekToLyric(index));
    }

    /// The wheel turned over the lines: they stay there for a moment.
    pub(super) fn stray_at(&mut self, x: f32, y: f32, now: f64) {
        if !self.within(side::LYRICS, x, y) {
            return;
        }
        let synced = self
            .session()
            .is_some_and(|s| s.player.lyrics().state == vm::LyricsState::Synced);
        if synced {
            self.side.strayed_until = now + STRAY_MS;
            self.side.line = None;
        }
    }

    /// Brings the running line to its place. Returns whether the picture has to be drawn anew at once.
    pub(super) fn follow_lyrics(&mut self, now: f64) -> bool {
        use vm::LyricsState as S;
        if self.pane() != Some(Pane::Lyrics) || now < self.side.strayed_until {
            return false;
        }
        let slid = self.slid();
        let Some(part) = self.session().map(|s| s.player.lyrics()) else {
            return false;
        };
        if !matches!(part.state, S::Synced | S::Plain) {
            return false;
        }
        let line = line_of(&part, slid);
        let fresh = self.side.text != Some(part.text);
        if !fresh && self.side.line == Some(line) {
            return false;
        }
        let (Some([_, top, _, height]), Some((offset, ..))) = (
            self.ui.frame_of(side::LYRICS),
            self.ui.scroll_of(side::LYRICS),
        ) else {
            return false;
        };
        let way = match line {
            None => -offset,
            Some(i) => {
                let Some([_, y, _, h]) = self.ui.frame_of(side::line_key(i).as_str()) else {
                    return false;
                };
                f64::from(y + side::FOCUS * h - top - side::FOCUS * height)
            }
        };
        // A new text stands in its place at once, then it moves with the song.
        let motion = if fresh {
            Motion::Instant
        } else {
            Motion::of(Id::ArrivalStack)
        };
        if !self.ui.scroll_key_with(side::LYRICS, way, motion, now) {
            return false;
        }
        self.side.text = Some(part.text);
        self.side.line = Some(line);
        true
    }

    // ---- the queue -------------------------------------------------------------------------------------------

    /// The place of a song among those to come, how many these are, and where they begin in the core's list.
    fn queued(&self, entry: u64) -> Option<(usize, usize, usize)> {
        let queue = self.session()?.player.queue();
        let base = queue
            .rows
            .iter()
            .position(|r| r.place == vm::RowPlace::Upcoming)?;
        let at = side::upcoming(&queue).position(|r| r.entry == entry)?;
        Some((at, side::upcoming(&queue).count(), base))
    }

    /// The song moves by `step` places, as the menu of its row offers.
    pub(super) fn step_queued(&mut self, entry: u64, step: isize) {
        let Some((at, count, base)) = self.queued(entry) else {
            return;
        };
        if let Some(to) = at.checked_add_signed(step).filter(|to| *to < count) {
            self.player(vm::PlayerIntent::MoveInQueue {
                from: base + at,
                to: base + to,
            });
        }
    }

    /// Whether the song has one before and one after it.
    pub(crate) fn queue_neighbours(&self, entry: u64) -> Option<(bool, bool)> {
        self.queued(entry)
            .map(|(at, count, _)| (at > 0, at + 1 < count))
    }

    pub(super) fn lifts(&self) -> bool {
        self.side.lift.is_some()
    }

    /// The grip of a song was taken at the window height `pressed`.
    pub(super) fn lift(&mut self, entry: u64, pressed: f32) {
        let list = self.ui.frame_of(side::QUEUE_LIST);
        let (Some((from, ..)), Some([_, top, ..])) = (self.queued(entry), list) else {
            return;
        };
        let y = top + from as f32 * side::ROW;
        self.side.lift = Some(Lift {
            entry,
            from,
            to: from,
            grip: pressed - y,
            y,
            lands: None,
        });
        self.follow_lift();
    }

    /// The lifted song goes with the pointer, the others make room.
    pub(super) fn follow_lift(&mut self) {
        let Some(lift) = self.side.lift.filter(|l| l.lands.is_none()) else {
            return;
        };
        let known = self.queued(lift.entry).filter(|(at, ..)| *at == lift.from);
        let list = self.ui.frame_of(side::QUEUE_LIST);
        self.side.lift = known.zip(list).map(|((_, count, _), [_, top, ..])| {
            let y = self.pointer.1 - lift.grip;
            let slot = ((y - top) / side::ROW).round().max(0.0) as usize;
            Lift {
                y,
                to: slot.min(count - 1),
                ..lift
            }
        });
    }

    /// Let go: it glides into its new place, and only then the core hears of it.
    pub(super) fn land(&mut self) {
        self.follow_lift();
        let list = self.ui.frame_of(side::QUEUE_LIST);
        let at = self.drawn_at + LANDING_MS;
        if let (Some(lift), Some([_, top, ..])) = (&mut self.side.lift, list) {
            lift.y = top + lift.to as f32 * side::ROW;
            lift.lands = Some(at);
        } else {
            self.side.lift = None;
        }
    }

    /// How fast the lifted song near an end of the list moves it, in points a second.
    pub(super) fn queue_pull(&self) -> f64 {
        if self.side.lift.is_none_or(|l| l.lands.is_some()) {
            return 0.0;
        }
        let Some([_, top, _, h]) = self.ui.frame_of(side::QUEUE) else {
            return 0.0;
        };
        let y = self.pointer.1;
        let over = (top + EDGE - y).clamp(0.0, EDGE);
        let under = (y - (top + h - EDGE)).clamp(0.0, EDGE);
        f64::from((under - over) / EDGE) * EDGE_SPEED
    }

    /// What is due in the column before a frame is made.
    pub(super) fn tend_column(&mut self, now: f64) {
        let pull = self.queue_pull();
        if pull != 0.0 {
            let step = pull * ((now - self.drawn_at) / 1000.0).clamp(0.0, 0.05);
            self.ui
                .scroll_key_with(side::QUEUE, step, Motion::Instant, now);
            self.follow_lift();
        }
        if let Some(lift) = self
            .side
            .lift
            .filter(|l| l.lands.is_some_and(|at| now >= at))
        {
            self.side.lift = None;
            // The song that runs may have changed meanwhile.
            if let Some((at, _, base)) = self.queued(lift.entry)
                && at == lift.from
                && lift.to != at
            {
                self.player(vm::PlayerIntent::MoveInQueue {
                    from: base + at,
                    to: base + lift.to,
                });
            }
        }
        self.tend_undo(now);
        let lay = self.layout();
        self.side.sidebar &= lay.folded;
        self.side.up &= !lay.column_beside;
    }

    /// The offer to take a removal back stands for a while.
    fn tend_undo(&mut self, now: f64) {
        let offer = self.session().and_then(|s| {
            let queue = s.player.queue();
            Some((queue.undo_title.clone()?, queue.undo_count))
        });
        match offer {
            None => self.side.undo = None,
            Some(offer) => match &self.side.undo {
                Some((known, until)) if *known == offer => {
                    if now >= *until {
                        self.side.undo = None;
                        self.player(vm::PlayerIntent::DismissUndo);
                    }
                }
                _ => self.side.undo = Some((offer, now + UNDO_MS)),
            },
        }
    }

    /// Whether the text of the open lyrics is still on its way.
    pub(super) fn lyrics_wait(&self) -> bool {
        self.pane() == Some(Pane::Lyrics)
            && self
                .session()
                .is_some_and(|s| s.player.lyrics().state == vm::LyricsState::Loading)
    }

    /// Whether the pointer is over the column but over none of its lists: the wheel moves nothing there.
    pub(super) fn beside_lists(&self, x: f32, y: f32) -> bool {
        self.pane().is_some()
            && self.within(side::BODY, x, y)
            && ![side::LYRICS, side::QUEUE, side::SONG]
                .iter()
                .any(|k| self.within(k, x, y))
    }
}
