//! The sliders of the settings: the two that stand in a row, and the bands of the equalizer.

use swiftly_design::tokens_generated::{color as tone, touch};
use swiftly_l10n::{Arg, t_args, tr};
use swiftly_layout::{Align, Alignment};
use swiftly_music_vm as vm;
use swiftly_queue::equalizer::EQ_FREQS_HZ;
use swiftly_ui::Node;
use swiftly_ui::a11y::{A11yNode, Role};
use swiftly_ui::components::{ON_GLASS, color};
use swiftly_ui::window_rows as win;

use super::super::Do;
use super::super::kit;
use super::{Knob, Page, Pen, SettingsDo};
use crate::steps::{KNOB, Steps};
use crate::{metric, words};

/// The track of a band.
const TRACK: f32 = 4.0;
/// The most seconds two songs overlap.
const MOST_SECONDS: usize = 12;
/// The bands of an equalizer that is off.
const OFF: f32 = 0.45;

/// The loudness of a band.
pub(crate) const DECIBELS: Steps = Steps {
    least: -12,
    most: 12,
    upright: true,
};

/// A slider at the end of a row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RowSlider {
    /// How long two songs overlap.
    Fade,
    /// How much the smart downloads may take.
    Budget,
}

impl RowSlider {
    pub(crate) const ALL: [Self; 2] = [Self::Fade, Self::Budget];

    pub(crate) fn key(self) -> &'static str {
        match self {
            Self::Fade => "settings-fade",
            Self::Budget => "settings-budget",
        }
    }

    /// The page it stands on.
    pub(crate) fn page(self) -> Page {
        match self {
            Self::Fade => Page::Playback,
            Self::Budget => Page::Downloads,
        }
    }

    fn title(self) -> &'static str {
        match self {
            Self::Fade => tr("Überblenden"),
            Self::Budget => tr("Höchstens"),
        }
    }

    /// Whether it can be moved: a budget needs smart downloads.
    pub(crate) fn is_on(self, smart: &vm::SmartDownloadsView) -> bool {
        self == Self::Fade || smart.settings.is_on()
    }

    /// The step that is stored and how many there are; `None` where there is nothing to choose from.
    pub(crate) fn steps(
        self,
        part: &vm::MusicSettingsPart,
        smart: &vm::SmartDownloadsView,
    ) -> Option<(usize, usize)> {
        match self {
            Self::Fade => {
                let at = usize::try_from(part.crossfade_s).unwrap_or(MOST_SECONDS);
                Some((at.min(MOST_SECONDS), MOST_SECONDS + 1))
            }
            Self::Budget => {
                let at = budgets(smart).position(|c| c.selected).unwrap_or(0);
                Some((at, budgets(smart).count())).filter(|(_, count)| *count > 0)
            }
        }
    }

    /// What stores the step `at`.
    pub(crate) fn intent(
        self,
        at: usize,
        smart: &vm::SmartDownloadsView,
    ) -> Option<vm::MusicSettingsIntent> {
        match self {
            Self::Fade => u32::try_from(at)
                .ok()
                .map(vm::MusicSettingsIntent::SetCrossfade),
            Self::Budget => budgets(smart)
                .nth(at)
                .map(|c| vm::MusicSettingsIntent::SetSmartBudget(c.budget)),
        }
    }

    /// The words of every step.
    fn words(self, smart: &vm::SmartDownloadsView) -> Vec<String> {
        match self {
            Self::Fade => (0..=MOST_SECONDS as u32).map(words::fade).collect(),
            Self::Budget => budgets(smart).map(|c| c.label.clone()).collect(),
        }
    }
}

/// The sizes to choose from; "Aus" is the switch.
fn budgets(smart: &vm::SmartDownloadsView) -> impl Iterator<Item = &vm::SmartBudgetChoice> {
    smart
        .budget_choices
        .iter()
        .filter(|c| c.budget != vm::SmartBudget::Off)
}

/// The key of the slider of a band.
pub(crate) fn band_key(band: usize) -> String {
    format!("settings-band:{band}")
}

/// Track, fill from the middle to the knob, and the knob of a band.
fn upright(share: f32) -> Node {
    let (w, h) = (metric::BAND, metric::BAND_TRACK);
    let knob = DECIBELS.knob_at(share, h);
    let from = DECIBELS.knob_at(DECIBELS.share(0), h);
    let bar = |ink, at: f32, long: f32| {
        let line = Node::rect(ink, TRACK / 2.0);
        kit::at(
            line.frame(Some(TRACK), Some(long), Alignment::CENTER),
            (w - TRACK) / 2.0,
            at,
        )
    };
    let round = Node::rect(color(tone::TEXT_PRIMARY), KNOB / 2.0).frame(
        Some(KNOB),
        Some(KNOB),
        Alignment::CENTER,
    );
    Node::zstack(
        Alignment::TOP_LEADING,
        vec![
            bar(kit::white(win::metric::SLIDER_REST.0), KNOB / 2.0, h - KNOB),
            bar(
                color(kit::accent()),
                knob.min(from) + KNOB / 2.0,
                (knob - from).abs(),
            ),
            kit::at(round, (w - KNOB) / 2.0, knob),
        ],
    )
    .frame(Some(w), Some(h), Alignment::TOP_LEADING)
}

impl Pen<'_> {
    /// A row with a slider at its end: held it shows the step under the pointer, which is stored when it is let go.
    pub(super) fn slider(&self, row: RowSlider) -> Node {
        let kit = self.kit;
        let (part, smart) = (&self.p.settings, &self.p.smart);
        let (stored, count) = row.steps(part, smart).unwrap_or((0, 1));
        let at = match self.p.knob {
            Some(Knob::Row(held, at)) if held == row => at,
            _ => stored,
        };
        let on = row.is_on(smart);
        let all = row.words(smart);
        let all: Vec<&str> = all.iter().map(String::as_str).collect();
        let steps = win::Steps {
            at,
            count,
            shown: all.get(at).copied().unwrap_or_default(),
            all: &all,
            enabled: on,
        };
        let _ = kit.on(row.key(), Do::Slide);
        let slider = win::slider(
            &kit.cx,
            color(kit::accent()),
            row.key(),
            row.title(),
            &steps,
        );
        let words = win::RowWords {
            title: row.title(),
            locked: !on,
            ..win::RowWords::default()
        };
        win::row(&kit.cx, &words, None, vec![slider])
    }

    /// The bands of the equalizer, dimmed while it is off.
    pub(super) fn bands(&self) -> Node {
        let mut columns = Vec::new();
        for band in 0..EQ_FREQS_HZ.len() {
            if band > 0 {
                columns.push(Node::rest());
            }
            columns.push(self.band(band));
        }
        let off = self.p.settings.eq_preset == vm::EqPreset::Off;
        Node::hstack(Align::Start, Some(0.0), columns)
            .padding(kit::insets(
                touch::SPACE_MD,
                touch::SPACE_PAGE,
                touch::SPACE_MD,
                touch::SPACE_PAGE,
            ))
            .frame(Some(self.width), None, Alignment::TOP_LEADING)
            .opacity(if off { OFF } else { 1.0 }, swiftly_ui::feel::select())
    }

    fn band(&self, band: usize) -> Node {
        let kit = self.kit;
        let hertz = EQ_FREQS_HZ[band];
        let db = gain(&self.p.settings, band);
        let held = match self.p.knob {
            Some(Knob::Band(b, share)) if b == band => Some(share),
            _ => None,
        };
        let said = words::signed(db);
        let name = words::spoken_frequency(hertz);
        let key = band_key(band);
        let track = upright(held.unwrap_or_else(|| DECIBELS.share(db)));
        let spoken = t_args(
            "%@ dB bei %@",
            &[Arg::Str(said.clone()), Arg::Str(name.clone())],
        );
        // The pointer never taps it (the desk takes the press); from the keyboard a tap gives the arrows to this band.
        let what = Do::Settings(SettingsDo::Band(band));
        let track = kit
            .pressable(track, &key, &name, metric::BAND / 2.0, what)
            .press_style(swiftly_ui::PressStyle::Text)
            .cursor(swiftly_ui::Cursor::Pointer)
            .a11y(
                A11yNode::new(&key, Role::Slider, &name)
                    .with_value(spoken)
                    .with_range(
                        f64::from(db),
                        f64::from(DECIBELS.least),
                        f64::from(DECIBELS.most),
                    ),
            );
        let ink = if db == 0 {
            tone::TEXT_SECONDARY
        } else {
            tone::TEXT_PRIMARY
        };
        let figure = kit::sized(kit::QUIET, kit::QUIET.size, 600);
        let below = if self.p.band == Some(band) {
            ON_GLASS
        } else {
            tone::TEXT_TERTIARY
        };
        Node::vstack(
            Align::Center,
            Some(touch::SPACE_XS),
            vec![
                kit.figures(&said, figure, ink),
                track,
                kit.text(
                    &words::short_frequency(hertz),
                    touch::TEXT_CAPTION_SMALL,
                    below,
                    1,
                )
                .fixed_size(true, true),
            ],
        )
        .frame(Some(metric::BAND), None, Alignment::TOP)
    }
}

/// What a band is set to in the curve that plays now, in whole decibels.
pub(crate) fn gain(part: &vm::MusicSettingsPart, band: usize) -> i32 {
    part.eq_gains().get(band).map_or(0, |g| g.round() as i32)
}
