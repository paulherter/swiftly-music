//! The settings as the desk keeps them: a window over the app, which page stands in it, what is being asked of the server,
//! the open menu of a row. Its sliders are in [`sliders`].

mod sliders;

use std::rc::Rc;
use std::sync::PoisonError;

use swiftly_desktop::looks_panel;
use swiftly_jellyfin::OwnHeaders;
use swiftly_l10n::{Arg, plural, tr};
use swiftly_music::connection::ConnectionCheck;
use swiftly_music_vm as vm;
use swiftly_ui::Motion;

use super::{Desk, Phase, Question, active_account, dialog_of, main_phase};
use crate::net::MusicTransport;
use crate::sign_in_way::Way;
use crate::view::Field;
use crate::view::settings::{Answer, COLUMN, Deeper, Menu, Page, PlaceShown, SettingsDo};
use crate::wire::{self, Open, SignIn};
use sliders::Held;

/// An approved device is said so for this long, then the page goes.
const APPROVED_MS: f64 = 2_000.0;
/// See the module.
pub(super) struct Settings {
    page: Page,
    /// The open pages behind a row, each with the scroll offset of what it covers.
    trail: Vec<(Deeper, f64)>,
    /// The offset the right column takes once it is drawn.
    restore: Option<f64>,
    /// They were opened for the sign-in alone and go with it.
    sign_in_only: bool,
    /// Whose settings these are.
    account: Option<String>,
    approval: Open<vm::DeviceApprovalVm<MusicTransport>>,
    approved_until: Option<f64>,
    sign_in: Option<SignIn>,
    /// The check of the connection: its number, where the answer lands, what it said.
    run: u64,
    answer: wire::Answer,
    said: Answer,
    /// The header that is chosen in the table.
    chosen: Option<String>,
    /// The open menu of a row, and where its button is.
    menu: Option<(Menu, [f32; 4])>,
    /// The entry the next key begins at, once the menu is drawn.
    land: Option<String>,
    band: Option<usize>,
    held: Option<Held>,
    /// The band that was clicked last, and when.
    clicked: Option<(usize, f64)>,
    log: bool,
}

impl Settings {
    fn deeper(&self) -> Option<&Deeper> {
        self.trail.last().map(|(d, _)| d)
    }

    pub(super) fn sign_in(&self) -> Option<&SignIn> {
        self.sign_in.as_ref()
    }

    /// Whether an answer of the server is still to come.
    pub(super) fn waits(&self) -> bool {
        let signs_in = self.sign_in.as_ref().is_some_and(|s| s.vm.view().busy);
        signs_in || (self.page == Page::Server && self.said == Answer::Asking)
    }

    /// When something changes here without news.
    pub(super) fn next(&self) -> Option<f64> {
        self.approved_until
    }
}

impl Desk {
    /// Opens the settings, a window over the app. Behind a question nothing opens.
    pub fn open_settings(&mut self, now: f64) {
        let covered = self.who_asks() || self.support_open() || self.has_dialog();
        if self.settings.is_some() || covered || !self.signed_in() {
            return;
        }
        if self.pressed {
            self.cancel_press(now);
        }
        self.fields.blur(now);
        self.close_menu();
        self.close_people();
        self.settings = Some(Box::new(Settings {
            page: Page::Account,
            trail: Vec::new(),
            restore: None,
            sign_in_only: false,
            account: active_account(&self.wiring),
            approval: self.wiring.device_approval(),
            approved_until: None,
            sign_in: None,
            run: 0,
            answer: wire::Answer::default(),
            said: Answer::Asking,
            chosen: None,
            menu: None,
            land: None,
            band: None,
            held: None,
            clicked: None,
            log: swiftly_desktop::crash::log_path().is_file(),
        }));
        self.dirty = true;
    }

    /// Back to the app as it was left.
    pub(super) fn close_settings(&mut self, now: f64) {
        if self.settings.take().is_none() {
            return;
        }
        self.leave_looks();
        self.leave_sign_in(now);
        self.question = None;
        for field in [Field::Code, Field::HeaderName, Field::HeaderValue] {
            self.fields.set_text(field, "");
        }
        self.fields.blur(now);
        self.close_menu();
        self.dirty = true;
    }

    /// A look that was only tried on goes with its page.
    fn leave_looks(&mut self) {
        if self.looks.leave() {
            self.looks.apply();
        }
    }

    /// One page back in the right column. Returns whether there was one.
    pub(super) fn settings_back(&mut self, now: f64) -> bool {
        let Some(s) = &mut self.settings else {
            return false;
        };
        let Some((left, at)) = s.trail.pop() else {
            return false;
        };
        s.restore = Some(at);
        s.settle_in();
        let closes = s.sign_in_only && s.trail.is_empty();
        if left.signs_in() {
            self.leave_sign_in(now);
        }
        if left == Deeper::QuickConnect {
            self.fields.set_text(Field::Code, "");
        }
        self.fields.blur(now);
        if closes {
            self.close_settings(now);
        }
        true
    }

    /// The sign-in has run out: straight to its password, and from there back to the page this was asked on.
    pub(super) fn sign_in_again(&mut self, now: f64) {
        self.open_settings(now);
        self.choose_page(Page::Server, now);
        self.open_deeper(Deeper::SignInAgain, now);
        if let Some(s) = &mut self.settings {
            s.sign_in_only = true;
        }
    }

    /// The sign-in in the right column is over, whatever came of it.
    fn leave_sign_in(&mut self, now: f64) {
        if let Some(s) = &mut self.settings {
            s.sign_in = None;
        }
        // The fields belong to the sign-in of the whole window as well.
        if self.signed_in() {
            self.start_way(Way::default());
            for field in [Field::Address, Field::Name, Field::Password] {
                self.fields.set_text(field, "");
            }
            self.fields.blur(now);
        }
    }

    /// "Anderes Konto" takes the place of the password page. The account that ran out stays; the way back leads where the
    /// password was asked for.
    pub(super) fn other_account(&mut self, now: f64) {
        let Some((_, at)) = self.settings.as_mut().and_then(|s| s.trail.pop()) else {
            return;
        };
        self.open_deeper(Deeper::AddServer, now);
        if let Some((_, under)) = self.settings.as_mut().and_then(|s| s.trail.last_mut()) {
            *under = at;
        }
    }

    fn choose_page(&mut self, page: Page, now: f64) {
        if let Some(s) = &mut self.settings {
            s.sign_in_only = false;
        }
        while self.settings_back(now) {}
        self.leave_looks();
        if let Some(s) = &mut self.settings {
            s.page = page;
            s.restore = Some(0.0);
            s.settle_in();
        }
        match page {
            Page::Server => self.ask_server(),
            Page::Downloads => {
                if let Some(m) = self.session() {
                    let downloads = m.downloads.vm();
                    downloads.send(vm::SmartDownloadsIntent::Refresh);
                }
            }
            _ => {}
        }
    }

    fn open_deeper(&mut self, to: Deeper, now: f64) {
        let at = self.ui.scroll_of(COLUMN).map_or(0.0, |(at, ..)| at);
        let address = self.server_address();
        let accounts = self.wiring.core.accounts();
        let Some(s) = &mut self.settings else {
            return;
        };
        s.trail.push((to.clone(), at));
        s.restore = Some(0.0);
        s.settle_in();
        match &to {
            to if to.signs_in() => {
                let sign_in = self.wiring.sign_in();
                let known = (*to != Deeper::AddServer).then_some(address).flatten();
                let who = accounts.active().filter(|_| *to == Deeper::SignInAgain);
                let way = match (&known, who) {
                    (Some(_), Some(_)) => Way::once_more(),
                    (Some(_), None) => Way::to_known_server(),
                    (None, _) => Way::default(),
                };
                let name = who.map_or("", |a| a.user_name.as_str());
                self.fields.set_text(Field::Name, name);
                self.fields.set_text(Field::Password, "");
                self.fields
                    .set_text(Field::Address, known.as_deref().unwrap_or(""));
                if let Some(address) = known {
                    // Its headers stay what they are.
                    sign_in.vm.send(vm::SignInIntent::SubmitAddress {
                        address,
                        headers: Vec::new(),
                    });
                }
                s.sign_in = Some(sign_in);
                self.start_way(way);
            }
            Deeper::QuickConnect => {
                s.approval.vm.send(vm::DeviceApprovalIntent::Load);
                self.fields.set_text(Field::Code, "");
                self.fields.focus(Field::Code, now);
            }
            _ => {}
        }
    }

    /// Where the server of the account in use is.
    fn server_address(&self) -> Option<String> {
        let key = active_account(&self.wiring)?;
        key.split_once('|').map(|(address, _)| address.to_owned())
    }

    fn ask_server(&mut self) {
        if let Some(s) = &mut self.settings {
            s.run += 1;
            s.said = Answer::Asking;
            self.wiring.check_connection(s.run, &s.answer);
        }
    }

    fn header_names(&self) -> Vec<String> {
        let headers = active_account(&self.wiring).map(|key| self.wiring.core.own_headers(&key));
        headers
            .unwrap_or_default()
            .into_iter()
            .map(|h| h.name)
            .collect()
    }

    // ---- frames ----------------------------------------------------------------------------------------------

    /// What happened outside since the last frame.
    pub(super) fn follow_settings(&mut self, now: f64) {
        let account = active_account(&self.wiring);
        let Some(s) = &mut self.settings else {
            return;
        };
        let landed = s
            .answer
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take_if(|(run, _)| *run == s.run);
        if let Some((_, check)) = landed {
            s.said = Answer::Said(match check {
                ConnectionCheck::Ok { ms, .. } => {
                    let ms = i64::try_from(ms).unwrap_or(i64::MAX);
                    plural("Verbunden \u{00B7} %lld ms", ms, &[Arg::Int(ms)])
                }
                ConnectionCheck::Unauthorized => tr("Nicht angemeldet").to_owned(),
                ConnectionCheck::Unreachable | ConnectionCheck::Error { .. } => {
                    tr("Nicht erreichbar").to_owned()
                }
            });
        }
        let approved = s.approval.vm.view().step == vm::DeviceApprovalStep::Approved
            && s.deeper() == Some(&Deeper::QuickConnect);
        s.approved_until = match (approved, s.approved_until) {
            (true, None) => Some(now + APPROVED_MS),
            (true, until) => until,
            (false, _) => None,
        };
        let approval_ends = s.approved_until.is_some_and(|t| now >= t);
        let signed_in = s
            .sign_in
            .as_ref()
            .is_some_and(|s| s.vm.view().step == vm::SignInStep::SignedIn);
        let other = s.account != account;
        if other {
            s.account = account;
            s.chosen = None;
            s.approval.vm.send(vm::DeviceApprovalIntent::Load);
        }
        let checks = other && s.page == Page::Server;
        if approval_ends {
            s.approved_until = None;
            self.settings_back(now);
        }
        if signed_in {
            // Another account brought new pages with it; the same one signed in anew needs them as well.
            if !other {
                self.phase = main_phase(&self.wiring);
                self.forget_account();
            }
            // Last: it may close the settings over the new pages.
            self.settings_back(now);
        }
        if checks || (signed_in && !other) {
            self.ask_server();
        }
    }

    /// The page stands where it belongs after another one was turned to, and the keyboard begins at the chosen entry of a
    /// menu that opened. Returns whether the picture has to be drawn anew at once.
    pub(super) fn settle_column(&mut self, now: f64) -> bool {
        let Some(s) = &mut self.settings else {
            return false;
        };
        let landed = s
            .land
            .take()
            .is_some_and(|key| self.ui.place_focus(key.as_str()));
        let Some(to) = s.restore.take() else {
            return landed;
        };
        let at = self.ui.scroll_of(COLUMN).map_or(0.0, |(at, ..)| at);
        let moved = (to - at).abs() > f64::EPSILON
            && self
                .ui
                .scroll_key_with(COLUMN, to - at, Motion::Instant, now);
        landed || moved
    }

    pub(super) fn settings_shown(&mut self, now: f64) -> Option<Rc<PlaceShown>> {
        let view = self
            .settings
            .as_ref()?
            .sign_in
            .as_ref()
            .map(|s| s.vm.view());
        let sign_in = view.map(|v| self.sign_in_fields(v, now));
        let headers = self.header_names();
        let (s, m) = match (&self.settings, &self.phase) {
            (Some(s), Phase::Main(m)) => (s, m),
            _ => return None,
        };
        let core = &self.wiring.core;
        let (today, calendar) = looks_panel::moment();
        Some(Rc::new(PlaceShown {
            page: s.page,
            deeper: s.deeper().cloned(),
            accounts: core.accounts(),
            settings: core.settings().part(),
            looks: self.looks.shown(today, calendar),
            #[cfg(feature = "share")]
            sells: self.sells(),
            smart: m.session.downloads.vm().view(),
            asks: m
                .session
                .asking()
                .is_on()
                .then(|| self.wiring.asks_wanted()),
            approval: s.approval.vm.view(),
            code: self.field_shown(Field::Code),
            sign_in,
            answer: s.said.clone(),
            chosen: s.chosen.clone().filter(|c| headers.contains(c)),
            headers,
            log: s.log,
            menu: s.menu,
            band: s.band,
            knob: s.held.as_ref().and_then(Held::knob),
            dialog: dialog_of(
                self.question.as_ref(),
                &m.session.edit.view(),
                false,
                &self.fields,
            ),
        }))
    }

    /// Whether the wheel turns beside what may move: the app behind the window, or the page under an open menu.
    pub(super) fn beside_settings(&self) -> bool {
        let Some(s) = &self.settings else {
            return false;
        };
        let front = if s.menu.is_some() {
            "window.menu"
        } else {
            "window"
        };
        !self.within(front, self.pointer.0, self.pointer.1)
    }

    /// Closes the open menu of a row. Returns whether there was one.
    pub(super) fn close_choice(&mut self) -> bool {
        let open = self.settings.as_mut().and_then(|s| s.menu.take());
        self.dirty |= open.is_some();
        open.is_some()
    }

    fn open_choice(&mut self, menu: Menu) {
        let Some(at) = self.ui.frame_of(menu.key()) else {
            return;
        };
        let settings = self.wiring.core.settings().part();
        let (today, calendar) = looks_panel::moment();
        let glow = self.looks.shown(today, calendar).glow;
        if let Some(s) = &mut self.settings {
            s.menu = Some((menu, at));
            s.land = menu
                .choices(&settings, glow)
                .into_iter()
                .find(|c| c.chosen)
                .map(|c| c.key);
        }
    }

    // ---- what a click does -----------------------------------------------------------------------------------

    pub(super) fn settings_do(&mut self, what: SettingsDo, now: f64) {
        // Whatever is chosen, the open menu goes with it.
        self.close_choice();
        self.close_people();
        match what {
            SettingsDo::Open => self.open_settings(now),
            SettingsDo::AddAccount => {
                self.open_settings(now);
                self.open_deeper(Deeper::AddAccount, now);
            }
            SettingsDo::Close => self.close_settings(now),
            SettingsDo::Choose(page) => self.choose_page(page, now),
            SettingsDo::Deeper(to) => self.open_deeper(to, now),
            SettingsDo::Set(intent) => self.wiring.core.settings().send(intent),
            SettingsDo::Wear(look) => {
                self.looks.wear(look);
                self.looks.apply();
            }
            SettingsDo::Glow(glow) => {
                self.looks.set_glow(glow);
                self.looks.apply();
            }
            SettingsDo::Snow(on) => {
                self.looks.set_snow(on);
                self.looks.apply();
            }
            SettingsDo::Accent(id) => {
                self.looks.set_accent(id);
                self.looks.apply();
            }
            SettingsDo::Menu(menu) => self.open_choice(menu),
            SettingsDo::CloseMenu => {
                self.close_choice();
            }
            SettingsDo::DownloadedOnly(on) => {
                let intent = vm::MusicSettingsIntent::SetDownloadedOnly(on);
                self.wiring.core.settings().send(intent);
                if let Some(s) = self.session() {
                    s.downloaded_only_changed();
                }
            }
            SettingsDo::Asks(on) => self.wiring.set_asks_wanted(on),
            SettingsDo::Switch(key) => {
                if active_account(&self.wiring).is_some_and(|k| k != key) {
                    self.wiring.core.switch_to(&key);
                }
            }
            SettingsDo::AskSignOut => {
                let accounts = self.wiring.core.accounts();
                self.question = accounts.active().map(|a| Question::SignOut {
                    key: a.key.clone(),
                    server: a.server_name.clone(),
                });
            }
            SettingsDo::AskRemoveAll => {
                let gone = self.session().map(|s| {
                    let songs = self.wiring.downloaded(s).view().songs.clone();
                    let size = crate::words::size(s.downloads.vm().view().used_bytes);
                    [songs, size]
                        .into_iter()
                        .filter(|w| !w.is_empty())
                        .collect::<Vec<_>>()
                        .join(", ")
                });
                self.question = gone.map(|gone| Question::RemoveAll { gone });
            }
            SettingsDo::Check => self.ask_server(),
            SettingsDo::SendCode => {
                let code = self.fields.text(Field::Code).trim().to_owned();
                if let Some(s) = &self.settings {
                    s.approval
                        .vm
                        .send(vm::DeviceApprovalIntent::Submit { code });
                }
            }
            SettingsDo::Header(name) => {
                self.fields
                    .set_text(Field::HeaderName, name.as_deref().unwrap_or(""));
                self.fields.set_text(Field::HeaderValue, "");
                let first = if name.is_some() {
                    Field::HeaderValue
                } else {
                    Field::HeaderName
                };
                self.question = Some(Question::Header { known: name });
                self.fields.focus(first, now);
            }
            SettingsDo::ChooseHeader(name) => {
                // The second click opens it.
                let again = self.settings.as_mut().is_some_and(|s| {
                    let before = s.chosen.replace(name.clone());
                    before.as_ref() == Some(&name)
                });
                if again {
                    self.settings_do(SettingsDo::Header(Some(name)), now);
                }
            }
            SettingsDo::RemoveHeader(name) => {
                self.question = None;
                self.fields.blur(now);
                self.keep_headers(|all| all.retain(|h| !same(&h.name, &name)));
            }
            SettingsDo::ShareLog => {
                swiftly_desktop::effects::perform(&swiftly_desktop::effects::Effect::ShareLog);
            }
            SettingsDo::Band(band) => {
                if let Some(s) = &mut self.settings {
                    s.band = Some(band);
                }
            }
        }
        self.dirty = true;
    }

    /// Changes the headers of the server in use. What may not go out is not kept either.
    fn keep_headers(&self, change: impl FnOnce(&mut Vec<vm::OwnHeader>)) {
        let Some(key) = active_account(&self.wiring) else {
            return;
        };
        let mut all = self.wiring.core.own_headers(&key);
        change(&mut all);
        self.wiring
            .core
            .set_own_headers(&key, &OwnHeaders::cleaned(&all));
    }

    /// "Sichern" of a header: the new value takes the place of the old one; without a new value the stored one stays.
    pub(super) fn save_header(&mut self, known: Option<&str>) {
        let name = self.fields.text(Field::HeaderName).trim().to_owned();
        let value = self.fields.text(Field::HeaderValue).trim().to_owned();
        // The value is a key to the server: it stays nowhere but in the core.
        self.fields.set_text(Field::HeaderValue, "");
        self.keep_headers(|all| put_header(all, known, &name, &value));
    }
}

impl Settings {
    /// Another page is in front: nothing on it is held.
    fn settle_in(&mut self) {
        self.menu = None;
        self.land = None;
        self.band = None;
        self.held = None;
        self.clicked = None;
    }
}

/// Whether two names are the same header.
fn same(a: &str, b: &str) -> bool {
    a.eq_ignore_ascii_case(b)
}

/// Puts a header among the others: in the place of `known`, or of one with the same name, else at the end. An empty `value`
/// keeps the stored one.
#[doc(hidden)]
pub fn put_header(all: &mut Vec<vm::OwnHeader>, known: Option<&str>, name: &str, value: &str) {
    let old = known.unwrap_or(name);
    let place = all.iter().position(|h| same(&h.name, old));
    let value = if value.is_empty() {
        match place {
            Some(at) if known.is_some() => all[at].value.clone(),
            _ => return,
        }
    } else {
        value.to_owned()
    };
    all.retain(|h| !same(&h.name, name) && !same(&h.name, old));
    let at = place.unwrap_or(all.len()).min(all.len());
    all.insert(at, vm::OwnHeader::new(name, &value));
}

/// Whether the window for a header can be answered, and whether Swiftly sets that header itself.
pub(super) fn header_ready(known: bool, name: &str, value: &str) -> (bool, bool) {
    let locked = OwnHeaders::is_locked(name);
    let ready = !name.trim().is_empty() && !locked && (known || !value.trim().is_empty());
    (ready, locked)
}
