//! The support window and the rare hint on Start as the desk keeps them. The rules of the hint are the core's
//! ([`SupportPrompt`]), the parts are `swiftly_ui::support`, the code comes from a [`ConnectLink`].

use std::rc::Rc;

use swiftly_desktop::looks_panel;
use swiftly_desktop::share_link::{ConnectLink, ConnectStep, LiveConnect, ScriptedConnect};
use swiftly_l10n::tr;
use swiftly_support::support::{Source, SupportPlan, SupportStatus};
use swiftly_support::{Look, PromptContext, SupportPlatform, SupportPrompt};
use swiftly_ui::support::{DEAL_WAIT_MS, LookWheel};
use swiftly_ui::support_ticket::{self as ticket, Brand, Stage, Ticket};
use swiftly_ui::{Dir, NavKey, Phase};

use super::super::Desk;
use crate::looks::wheel_looks;
use crate::nav::Place;
use crate::view::marks;
use crate::view::page::PageShown;
use crate::view::settings::{Page, SettingsDo};
use crate::view::support::{self, HintShown, SupportDo, SupportShown, Thanks};

/// Between two looks at whether the hint is due.
const LOOK_AGAIN_MS: f64 = 60_000.0;

/// Between two looks at the code while the window is open.
const WAIT_MS: f64 = 250.0;

/// See the module.
#[derive(Default)]
pub(in crate::desk) struct Support {
    /// What fetches the code. Without it (tests, pictures) no way to the window stands.
    link: Option<Rc<dyn ConnectLink>>,
    /// The link is the real one.
    live: bool,
    open: Option<Open>,
    hint: Option<Hint>,
    /// When the app came up.
    since: Option<f64>,
    /// When the hint is thought of next.
    ask_at: f64,
}

struct Open {
    wheel: LookWheel,
    looks: Vec<Look>,
    /// The phone agreed: the name of the person, and the ticket.
    thanks: Option<(String, Rc<Stage>)>,
}

struct Hint {
    since: f64,
    under_pointer: bool,
}

impl Support {
    /// When something changes here without news.
    pub(in crate::desk) fn next(&self, now: f64) -> Option<f64> {
        let dealt = self.hint.as_ref().map(|h| h.since + DEAL_WAIT_MS);
        let asks = (self.link.is_some() && self.hint.is_none()).then_some(self.ask_at);
        dealt
            .into_iter()
            .chain(asks)
            .filter(|t| *t > now)
            .reduce(f64::min)
    }
}

impl Desk {
    /// The app itself, not a test: the code comes from the service, and a support that came with one is looked after.
    pub fn connect_support(&mut self) {
        let Some(link) = self.wiring.support_link() else {
            return;
        };
        link.check_at_start();
        self.support.link = Some(Rc::new(LiveConnect::over(Some(link))));
        self.support.live = true;
    }

    /// Whether the ways to the support window stand.
    pub(in crate::desk) fn sells(&self) -> bool {
        self.support.link.is_some() && !self.looks.supports()
    }

    pub(in crate::desk) fn support_open(&self) -> bool {
        self.support.open.is_some()
    }

    /// Whether the wheel is on its way.
    pub(in crate::desk) fn support_moves(&self) -> bool {
        self.support.open.as_ref().is_some_and(|o| match &o.thanks {
            Some((_, stage)) => stage.is_active(),
            None => o.wheel.is_active(),
        })
    }

    /// The open window waits for the phone: when it looks at the code again.
    pub(in crate::desk) fn support_waits(&self, now: f64) -> Option<f64> {
        self.support_open().then_some(now + WAIT_MS)
    }

    pub(in crate::desk) fn support_shown(&self) -> Option<Rc<SupportShown>> {
        let open = self.support.open.as_ref()?;
        let link = self.support.link.as_ref()?;
        Some(Rc::new(SupportShown {
            looks: open.looks.clone(),
            place: open.wheel.place(),
            spread: open.wheel.spread(),
            connect: link.state(),
            thanks: open.thanks.as_ref().map(|(name, stage)| Thanks {
                name: name.clone(),
                stage: Rc::clone(stage),
                light: stage.light(),
                arrival: stage.arrival(),
            }),
        }))
    }

    pub(in crate::desk) fn hint_shown(&self, now: f64) -> Option<HintShown> {
        let still = self.less_motion();
        self.support.hint.as_ref().map(|h| HintShown {
            dealt: still || now >= h.since + DEAL_WAIT_MS,
            open: h.under_pointer && !still,
        })
    }

    /// Once a frame: the wheel moves on, the hint comes when it is due, and who supports by now is asked no more.
    pub(in crate::desk) fn follow_support(&mut self, now: f64) {
        let since = *self.support.since.get_or_insert_with(|| {
            let records = self.wiring.support_records();
            let _ = records.record_launch(looks_panel::moment().0);
            now
        });
        self.follow_connect(now);
        if !self.sells() {
            // The thank-you page stays until it is closed.
            match self.support.open.as_ref().map(|o| &o.thanks) {
                Some(Some((_, stage))) => stage.advance(now),
                // The status was written after this frame looked for it: the next one says thanks.
                Some(None) if self.phone_agreed() => {}
                _ => {
                    self.close_support();
                }
            }
            self.support.hint = None;
            return;
        }
        if let Some(open) = &mut self.support.open {
            open.wheel.advance(now);
        }
        if self.support.hint.is_none() && now >= self.support.ask_at.max(since) {
            self.support.ask_at = now + LOOK_AGAIN_MS;
            if self.on_bare_start() && self.hint_is_due((now - since) / 1000.0) {
                self.show_hint(now);
            }
        }
    }

    fn phone_agreed(&self) -> bool {
        (self.support.link.as_ref()).is_some_and(|l| l.state().step == ConnectStep::Done)
    }

    /// The phone agreed: the support counts here from now on, and the window says thanks.
    fn follow_connect(&mut self, now: f64) {
        let asks = (self.support.open.as_ref()).is_some_and(|o| o.thanks.is_none());
        if !asks || !self.phone_agreed() {
            return;
        }
        // The status is written right after the licence; until then the window waits, and the next look finds it.
        if !self.wiring.support_records().status().is_supporter() {
            return;
        }
        self.follow_player(&crate::player_support::look());
        let accounts = self.wiring.core.accounts();
        let name = accounts.rows.iter().find(|a| a.active);
        let name = name.map_or_else(String::new, |a| a.user_name.clone());
        let still = self.less_motion();
        let ticket = self.ticket(&name);
        if let Some(open) = &mut self.support.open {
            let colors = open.looks.iter().map(|l| marks::paint(l.accent.main));
            let stage = Stage::new(ticket, colors.collect(), open.wheel.chosen(), still);
            stage.advance(now);
            open.thanks = Some((name, Rc::new(stage)));
        }
        if let Some(link) = &self.support.link {
            link.close();
        }
    }

    /// The ticket of this person: kind and day as they are stored.
    fn ticket(&self, name: &str) -> Ticket {
        let records = self.wiring.support_records();
        let since = match records.status() {
            SupportStatus::Supporter { since, .. } => since,
            _ => None,
        };
        let plan = match records.plan() {
            Some(SupportPlan::Monthly) => Some(tr("Monatlich")),
            Some(SupportPlan::Yearly) => Some(tr("Jährlich")),
            Some(SupportPlan::Lifetime) => Some(tr("Für immer")),
            Some(SupportPlan::Tip) | None => None,
        };
        let (now, calendar) = looks_panel::moment();
        Ticket {
            brand: Brand::Music,
            name: if name.is_empty() { tr("Danke") } else { name }.to_owned(),
            plan: plan.map(str::to_owned),
            date: ticket::date(calendar.civil(since.unwrap_or(now))),
        }
    }

    /// Start itself is in front, with nothing over it.
    fn on_bare_start(&self) -> bool {
        let start = self
            .front_page()
            .is_some_and(|(page, _)| matches!(page, PageShown::Start));
        start && !self.covered() && !self.who_asks()
    }

    /// The core's rule; that it appears is noted at once, closing it needs no answer.
    fn hint_is_due(&self, seconds_since_launch: f64) -> bool {
        let (now, calendar) = looks_panel::moment();
        let records = self.wiring.support_records();
        let mut history = records.prompt_history();
        let due = SupportPrompt::decide(
            &PromptContext {
                now,
                status: records.status(),
                usage: records.usage(),
                history: &history,
                // The player never lies over the whole page here.
                is_playing: false,
                seconds_since_launch,
                platform: if cfg!(windows) {
                    SupportPlatform::Windows
                } else {
                    SupportPlatform::Linux
                },
            },
            calendar,
        )
        .shows_card;
        if due {
            history.record_notice_shown(now);
            let _ = records.set_prompt_history(&history);
        }
        due
    }

    fn show_hint(&mut self, now: f64) {
        self.support.hint = Some(Hint {
            since: now,
            under_pointer: false,
        });
        self.dirty = true;
    }

    /// The pointer came onto the hint or left it.
    pub(in crate::desk) fn hint_hovered(&mut self, on: bool) {
        if let Some(hint) = &mut self.support.hint {
            hint.under_pointer = on;
            self.dirty = true;
        }
    }

    pub(in crate::desk) fn support_do(&mut self, what: SupportDo, now: f64) {
        match what {
            SupportDo::Open => self.open_support(now),
            SupportDo::Close => {
                self.close_support();
            }
            SupportDo::Leaf(to) => {
                let animated = !self.less_motion();
                if let Some(open) = &mut self.support.open {
                    open.wheel.go(to, animated, now);
                }
            }
            SupportDo::Try => self.try_look(now),
            SupportDo::Again => {
                if let Some(link) = &self.support.link {
                    link.open();
                }
            }
            SupportDo::Turn => {
                if let Some((_, stage)) = self.thanks() {
                    stage.turn(1.0);
                }
            }
            SupportDo::Home => {
                self.close_support();
                self.close_settings(now);
                self.choose(Place::Start, now);
            }
            SupportDo::CloseHint => self.support.hint = None,
        }
        self.dirty = true;
    }

    fn open_support(&mut self, now: f64) {
        if self.support_open() || !self.sells() {
            return;
        }
        // Made anew, so that it says why a support ended since the start.
        if self.support.live
            && let Some(link) = self.wiring.support_link()
        {
            self.support.link = Some(Rc::new(LiveConnect::over(Some(link))));
        }
        let Some(link) = self.support.link.clone() else {
            return;
        };
        if self.pressed {
            self.cancel_press(now);
        }
        self.fields.blur(now);
        self.close_menu();
        self.close_people();
        let (today, calendar) = looks_panel::moment();
        let looks = wheel_looks(today, calendar);
        let start = looks.iter().position(|l| *l == Look::ORIGINAL).unwrap_or(0);
        let wheel = LookWheel::new(looks.len(), start, now, self.less_motion());
        self.support.open = Some(Open {
            wheel,
            looks,
            thanks: None,
        });
        link.open();
    }

    /// Takes the window away; whether it stood.
    pub(in crate::desk) fn close_support(&mut self) -> bool {
        if self.support.open.take().is_none() {
            return false;
        }
        if let Some(link) = &self.support.link {
            link.close();
        }
        self.dirty = true;
        true
    }

    /// "Look ausprobieren": the window goes, and the page "Aussehen" tries on the look that stood in the middle.
    fn try_look(&mut self, now: f64) {
        let look =
            (self.support.open.as_ref()).and_then(|o| o.looks.get(o.wheel.chosen()).copied());
        self.close_support();
        self.open_settings(now);
        self.settings_do(SettingsDo::Choose(Page::Look), now);
        if let Some(look) = look {
            self.settings_do(SettingsDo::Wear(look.id), now);
        }
    }

    /// The hand on the wheel.
    pub(in crate::desk) fn leaf(&mut self, phase: Phase, dx: f32, speed: f32, now: f64) {
        let size = support::icon_side(self.ui.env().size);
        if let Some(open) = &mut self.support.open {
            match phase {
                Phase::Began | Phase::Changed => open.wheel.drag(dx, size, now),
                Phase::Ended => open.wheel.release(speed, size, now),
                Phase::Cancelled => open.wheel.release(0.0, size, now),
            }
            self.dirty = true;
        }
    }

    fn thanks(&self) -> Option<&(String, Rc<Stage>)> {
        self.support.open.as_ref()?.thanks.as_ref()
    }

    /// The hand on the ticket.
    pub(in crate::desk) fn tilt(&mut self, phase: Phase, (dx, dy): (f32, f32)) {
        if let Some((_, stage)) = self.thanks() {
            match phase {
                Phase::Began | Phase::Changed => stage.drag(dx, dy),
                Phase::Ended => stage.release(dx),
                Phase::Cancelled => stage.release(0.0),
            }
            self.dirty = true;
        }
    }

    /// The arrows leaf through the looks or turn the ticket; every other key goes through the window as through any page.
    pub(in crate::desk) fn support_key(&mut self, key: NavKey, down: bool, now: f64) -> bool {
        let by = match key {
            NavKey::Arrow(Dir::Left) => -1,
            NavKey::Arrow(Dir::Right) => 1,
            _ => return false,
        };
        let Some(open) = &mut self.support.open else {
            return false;
        };
        if down {
            match &open.thanks {
                Some((_, stage)) => stage.turn(f64::from(by)),
                None => open.wheel.step_by(by, now),
            }
        }
        true
    }

    /// The ways to the support window stand with an invented code behind them, and the hint is on Start: for tests and
    /// pictures.
    #[doc(hidden)]
    pub fn pretend_way_to_support(&mut self) {
        self.support.link = Some(Rc::new(ScriptedConnect::default()));
        // The window would ask the service for a code of its own otherwise.
        self.support.live = false;
        self.show_hint(self.drawn_at);
    }
    /// The phone agreed to the invented code: for tests and pictures.
    #[doc(hidden)]
    pub fn pretend_support_comes(&mut self) {
        let records = self.wiring.support_records();
        let _ = records.set_status(SupportStatus::Supporter {
            source: Source::Key,
            since: Some(looks_panel::moment().0),
        });
        let _ = records.set_plan(Some(SupportPlan::Yearly));
        let link = ScriptedConnect::default();
        if let Ok(mut state) = link.0.lock() {
            state.step = ConnectStep::Done;
        }
        self.support.link = Some(Rc::new(link));
        self.dirty = true;
    }
}
