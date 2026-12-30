//! The sliders of the settings under the pointer and the arrow keys: the two of the rows, which show the step they are
//! pulled to and store it when they are let go, and the bands of the equalizer, which are heard at once.

use swiftly_music_vm as vm;
use swiftly_queue::equalizer::EQ_BANDS;
use swiftly_ui::components::focus_id;
use swiftly_ui::{Dir, NavKey, window_rows as win};

use super::super::Desk;
use crate::steps::{KNOB, Pull};
use crate::view::settings::{self, DECIBELS, Knob, Page, RowSlider};

/// Two clicks on a band within this time set it to 0.
const DOUBLE_MS: f64 = 400.0;

/// A slider under the pressed pointer.
pub(super) enum Held {
    /// The slider of a row and the step it is pulled to.
    Row(RowSlider, usize),
    Band {
        band: usize,
        pull: Pull,
        /// Where its knob is, once it follows.
        share: Option<f32>,
    },
}

impl Held {
    pub(super) fn knob(&self) -> Option<Knob> {
        match *self {
            Self::Row(row, at) => Some(Knob::Row(row, at)),
            Self::Band { band, share, .. } => share.map(|share| Knob::Band(band, share)),
        }
    }
}

impl Desk {
    /// Whether the sliders of the settings can be reached: nothing lies over them.
    fn sliders_free(&self) -> bool {
        let open = self
            .settings
            .as_ref()
            .is_some_and(|s| s.menu.is_none() && s.trail.is_empty());
        open && self.question.is_none()
    }

    /// The steps of a slider of a row: which one is stored, and how many there are. `None` for one that is dimmed.
    fn row_steps(&self, row: RowSlider) -> Option<(usize, usize)> {
        let page = self.settings.as_ref()?.page;
        if page != row.page() {
            return None;
        }
        let part = self.wiring.core.settings().part();
        let smart = self.session()?.downloads.vm().view();
        row.steps(&part, &smart).filter(|_| row.is_on(&smart))
    }

    fn store_row(&self, row: RowSlider, at: usize) {
        let Some(session) = self.session() else {
            return;
        };
        let smart = session.downloads.vm().view();
        if let Some(intent) = row.intent(at, &smart) {
            self.wiring.core.settings().send(intent);
        }
    }

    /// The step of the slider under the pointer.
    fn row_step_here(&self, row: RowSlider) -> Option<usize> {
        let (_, count) = self.row_steps(row)?;
        let [left, ..] = self.ui.frame_of(row.key())?;
        Some(win::slider_step(self.pointer.0, left, count))
    }

    /// The button went down: on a slider the settings keep the pointer. On a band a mere click changes nothing, two set it to 0.
    pub(in crate::desk) fn hold_slider(&mut self, now: f64) -> bool {
        if !self.sliders_free() {
            return false;
        }
        let (x, y) = self.pointer;
        // What scrolled under the header is not there.
        if !self.within(settings::COLUMN, x, y) {
            return false;
        }
        let row = RowSlider::ALL
            .into_iter()
            .find(|r| self.row_steps(*r).is_some() && self.within(r.key(), x, y));
        if let Some(row) = row {
            let step = self.row_step_here(row);
            if let (Some(s), Some(at)) = (&mut self.settings, step) {
                s.held = Some(Held::Row(row, at));
            }
            self.dirty = true;
            return true;
        }
        self.hold_band(now)
    }

    fn hold_band(&mut self, now: f64) -> bool {
        let (x, y) = self.pointer;
        let playback = self.settings.as_ref().map(|s| s.page) == Some(Page::Playback);
        let band =
            (0..EQ_BANDS).find(|b| playback && self.within(settings::band_key(*b).as_str(), x, y));
        let Some(band) = band else {
            return false;
        };
        let Some([_, top, _, length]) = self.ui.frame_of(settings::band_key(band).as_str()) else {
            return false;
        };
        let share = DECIBELS.share(self.gain_of(band));
        let knob = DECIBELS.knob_at(share, length) + KNOB / 2.0;
        let mut twice = false;
        if let Some(s) = &mut self.settings {
            s.held = Some(Held::Band {
                band,
                pull: Pull::new((x, y), y - top, knob),
                share: None,
            });
            s.band = Some(band);
            twice = s
                .clicked
                .is_some_and(|(b, at)| b == band && now - at < DOUBLE_MS);
            s.clicked = (!twice).then_some((band, now));
        }
        if twice {
            self.set_gain(band, 0);
        }
        self.dirty = true;
        true
    }

    /// The pressed pointer moved. Returns whether a slider has it.
    pub(in crate::desk) fn pull_slider(&mut self) -> bool {
        let held = self.settings.as_ref().and_then(|s| s.held.as_ref());
        match held {
            None => return false,
            Some(&Held::Row(row, _)) => {
                let step = self.row_step_here(row);
                if let (Some(s), Some(at)) = (&mut self.settings, step) {
                    s.held = Some(Held::Row(row, at));
                }
            }
            Some(&Held::Band { band, .. }) => self.pull_band(band),
        }
        self.dirty = true;
        true
    }

    fn pull_band(&mut self, band: usize) {
        let to = self.pointer;
        let frame = self.ui.frame_of(settings::band_key(band).as_str());
        let held = self.settings.as_mut().and_then(|s| s.held.as_mut());
        let Some([_, top, _, length]) = frame else {
            return;
        };
        let Some(Held::Band { pull, share, .. }) = held else {
            return;
        };
        if !pull.follows(to, DECIBELS.upright) {
            return;
        }
        let along = DECIBELS.share_at(pull.knob(to.1 - top), length);
        *share = Some(along);
        self.set_gain(band, DECIBELS.step(along));
    }

    /// The button went up (`keep`), or the press was taken away. Returns whether a slider had the pointer.
    pub(in crate::desk) fn drop_slider(&mut self, keep: bool) -> bool {
        let Some(held) = self.settings.as_mut().and_then(|s| s.held.take()) else {
            return false;
        };
        if let (Held::Row(row, at), true) = (held, keep) {
            self.store_row(row, at);
        }
        self.dirty = true;
        true
    }

    fn gain_of(&self, band: usize) -> i32 {
        settings::gain(&self.wiring.core.settings().part(), band)
    }

    fn set_gain(&self, band: usize, db: i32) {
        let db = db.clamp(DECIBELS.least, DECIBELS.most);
        if db == self.gain_of(band) {
            return;
        }
        let intent = vm::MusicSettingsIntent::SetEqBand {
            band: band as u32,
            db,
        };
        self.wiring.core.settings().send(intent);
    }

    /// The arrows on the band that has them: up and down change it, left and right go to the next one.
    pub(in crate::desk) fn band_key(&mut self, key: NavKey, down: bool) -> bool {
        let free = self.sliders_free();
        let Some(s) = &mut self.settings else {
            return false;
        };
        let (Some(band), true) = (s.band, free && s.page == Page::Playback) else {
            return false;
        };
        let NavKey::Arrow(way) = key else {
            // Tab goes on through the page.
            s.band = None;
            return false;
        };
        if !down {
            return true;
        }
        match way {
            Dir::Left => s.band = Some(band.saturating_sub(1)),
            Dir::Right => s.band = Some((band + 1).min(EQ_BANDS - 1)),
            Dir::Up | Dir::Down => {
                let step = if way == Dir::Up { 1 } else { -1 };
                self.set_gain(band, self.gain_of(band) + step);
            }
        }
        true
    }

    /// Left and right on the slider of a row that has the keyboard: one step.
    pub(in crate::desk) fn row_key(&mut self, key: NavKey, down: bool) -> bool {
        let NavKey::Arrow(way @ (Dir::Left | Dir::Right)) = key else {
            return false;
        };
        if !self.sliders_free() || !self.ui.focus_visible() {
            return false;
        }
        let focused = self.ui.focused();
        let row = RowSlider::ALL
            .into_iter()
            .find(|r| focused == Some(focus_id(r.key())));
        let Some((row, (at, count))) = row.and_then(|r| Some((r, self.row_steps(r)?))) else {
            return false;
        };
        let to = if way == Dir::Left {
            at.saturating_sub(1)
        } else {
            (at + 1).min(count.saturating_sub(1))
        };
        if down && to != at {
            self.store_row(row, to);
        }
        true
    }
}
