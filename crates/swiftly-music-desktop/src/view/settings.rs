//! The settings: a window over the dimmed app, its areas at the left and the chosen area's page at the right
//! (`WindowSettings` of the Mac app), built from the parts both desktop apps share ([`win`]).

mod deeper;
mod pages;
mod sliders;

use std::sync::Arc;

use swiftly_design::tokens_generated::touch;
use swiftly_l10n::tr;
use swiftly_layout::{Align, Alignment, Axis};
use swiftly_music_vm as vm;
use swiftly_support::LookGlow;
use swiftly_ui::components::{color, focus_id};
use swiftly_ui::window_rows::{self as win, metric as rule};
use swiftly_ui::{Env, Node, PressStyle, ScopeSpec, feel};

use super::dialog::{self, DialogShown};
use super::kit::{self, Kit};
use super::{Do, FieldShown, SignInShown};
use crate::looks::LooksShown;
use crate::words;

pub(crate) use sliders::{DECIBELS, RowSlider, band_key, gain};

/// The scroll view of the page.
pub(crate) const COLUMN: &str = "settings-column";
/// What stands for the value of a header.
pub(crate) const DOTS: &str = "\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}";
/// The X, and the click beside the window.
const CLOSE: &str = "place:close";
/// The click beside an open menu.
const CLOSE_MENU: &str = "settings-menu-close";

/// The areas at the left.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Page {
    Account,
    Playback,
    Downloads,
    Look,
    Server,
    Help,
}

impl Page {
    const ALL: [Self; 6] = [
        Self::Account,
        Self::Playback,
        Self::Look,
        Self::Downloads,
        Self::Server,
        Self::Help,
    ];

    fn title(self) -> &'static str {
        match self {
            Self::Account => tr("Konto"),
            Self::Playback => tr("Wiedergabe"),
            Self::Downloads => tr("Downloads"),
            Self::Look => tr("Aussehen"),
            Self::Server => tr("Server"),
            Self::Help => tr("Hilfe"),
        }
    }

    fn icon(self) -> &'static str {
        match self {
            Self::Account => "user",
            Self::Playback => "play",
            Self::Downloads => "arrow-circle-down",
            Self::Look => "palette",
            Self::Server => "hard-drives",
            Self::Help => "life-buoy",
        }
    }
}

/// The pages over an area.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Deeper {
    AddAccount,
    AddServer,
    /// The same person signs in once more.
    SignInAgain,
    QuickConnect,
    News,
    Licences,
    Licence(String),
}

impl Deeper {
    /// Whether the sign-in stands on it.
    pub(crate) fn signs_in(&self) -> bool {
        matches!(self, Self::AddAccount | Self::AddServer | Self::SignInAgain)
    }
}

/// A row whose choices open in a menu at its button.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Menu {
    Quality,
    DownloadQuality,
    Equalizer,
    Glow,
}

impl Menu {
    /// The key of the button.
    pub(crate) fn key(self) -> &'static str {
        match self {
            Self::Quality => "settings-quality",
            Self::DownloadQuality => "settings-downloadquality",
            Self::Equalizer => "settings-equalizer",
            Self::Glow => "settings-glow",
        }
    }

    fn title(self) -> &'static str {
        match self {
            Self::Quality | Self::DownloadQuality => tr("Qualität"),
            Self::Equalizer => tr("Equalizer"),
            Self::Glow => tr("Startseiten-Schein"),
        }
    }

    /// What can be chosen. `glow`: the light that stands now.
    pub(crate) fn choices(self, part: &vm::MusicSettingsPart, glow: LookGlow) -> Vec<Choice> {
        use vm::MusicSettingsIntent as I;
        let quality = |now: u32, set: fn(u32) -> I| -> Vec<Choice> {
            vm::QUALITY_LEVELS
                .into_iter()
                .map(|kbps| Choice {
                    key: format!("settings-quality:{kbps}"),
                    word: words::quality(kbps),
                    chosen: kbps == now,
                    what: SettingsDo::Set(set(kbps)),
                })
                .collect()
        };
        match self {
            Self::Quality => quality(part.quality_wifi_kbps, I::SetQualityWifi),
            Self::DownloadQuality => quality(part.quality_download_kbps, I::SetQualityDownload),
            Self::Equalizer => vm::EqPreset::ALL
                .into_iter()
                .map(|preset| Choice {
                    key: format!("settings-preset:{}", preset.id()),
                    word: words::preset(preset).to_owned(),
                    chosen: preset == part.eq_preset,
                    what: SettingsDo::Set(I::SetEqPreset(preset)),
                })
                .collect(),
            Self::Glow => LookGlow::CHOICES
                .into_iter()
                .map(|choice| Choice {
                    key: format!("settings-glow:{choice:?}"),
                    word: words::glow(choice).to_owned(),
                    chosen: words::glow(choice) == words::glow(glow),
                    what: SettingsDo::Glow(choice),
                })
                .collect(),
        }
    }
}

/// One entry of a menu.
pub(crate) struct Choice {
    pub key: String,
    pub word: String,
    pub chosen: bool,
    pub what: SettingsDo,
}

/// What a click in the settings asks for.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum SettingsDo {
    Open,
    /// The settings, at once on the page that adds an account.
    AddAccount,
    Close,
    Choose(Page),
    Deeper(Deeper),
    Set(vm::MusicSettingsIntent),
    /// The choices of a row.
    Menu(Menu),
    CloseMenu,
    /// The look with this id is worn from now on, or tried on.
    Wear(&'static str),
    /// The light behind the pages.
    Glow(LookGlow),
    /// The switch "Schneefall".
    Snow(bool),
    /// The accent with this id.
    Accent(&'static str),
    DownloadedOnly(bool),
    /// Asking for music the library lacks, on this computer.
    Asks(bool),
    /// Another account plays from now on.
    Switch(String),
    AskSignOut,
    AskRemoveAll,
    /// Asks the server whether it answers.
    Check,
    /// The code another device shows.
    SendCode,
    /// A header of the table is chosen; the one that is chosen opens.
    ChooseHeader(String),
    /// One header, by its name; `None`: a new one.
    Header(Option<String>),
    RemoveHeader(String),
    ShareLog,
    /// The band of the equalizer the arrow keys move.
    Band(usize),
}

/// How the server answers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Answer {
    Asking,
    Said(String),
}

/// A knob under the pointer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Knob {
    /// The step of the slider of a row.
    Row(RowSlider, usize),
    /// How far up the knob of a band is.
    Band(usize, f32),
}

/// The settings as they stand.
#[derive(Clone, PartialEq)]
pub(crate) struct PlaceShown {
    pub page: Page,
    pub deeper: Option<Deeper>,
    pub accounts: Arc<vm::AccountsPart>,
    pub settings: Arc<vm::MusicSettingsPart>,
    pub looks: LooksShown,
    /// The way to the support window stands.
    #[cfg(feature = "share")]
    pub sells: bool,
    pub smart: Arc<vm::SmartDownloadsView>,
    /// The switch "Anfragen"; `None`: the server takes no requests.
    pub asks: Option<bool>,
    pub approval: Arc<vm::DeviceApprovalView>,
    pub code: FieldShown,
    pub sign_in: Option<SignInShown>,
    pub answer: Answer,
    /// The names of the user's own headers; the values never come here.
    pub headers: Vec<String>,
    /// The chosen one of them.
    pub chosen: Option<String>,
    /// The app wrote something down when it stopped.
    pub log: bool,
    /// The open menu and where its button stands.
    pub menu: Option<(Menu, [f32; 4])>,
    pub band: Option<usize>,
    pub knob: Option<Knob>,
    pub dialog: Option<DialogShown>,
}

impl PlaceShown {
    fn active(&self) -> Option<&vm::AccountRow> {
        self.accounts.active()
    }
}

/// What every row needs.
struct Pen<'a> {
    kit: &'a Kit,
    p: &'a PlaceShown,
    env: &'a Env,
    /// The width of the page's content.
    width: f32,
}

/// The window, the shade over the app, and what is open over the window.
pub(crate) fn page(kit: &Kit, p: &PlaceShown, env: &Env) -> Node {
    let full = win::page_rect(env.size).w;
    let pen = Pen {
        kit,
        p,
        env,
        width: full - 2.0 * rule::PAGE,
    };
    let (title, content) = pen.column();
    let key = format!("settings:{:?}:{:?}", p.page, p.deeper);
    // The first group of an area brings the gap of every group: it goes, the page begins right under its header.
    let top = if p.deeper.is_none() {
        rule::PAGE_TOP - rule::GROUP_TOP
    } else {
        rule::PAGE_TOP
    };
    let content = Node::vstack(Align::Start, Some(0.0), content)
        .frame(Some(pen.width), None, Alignment::TOP_LEADING)
        .padding(kit::insets(top, rule::PAGE, rule::PAGE_BOTTOM, rule::PAGE))
        .reveal_as(&key);
    let back = p.deeper.is_some().then(|| back(kit));
    let height = win::window_rect(env.size).h - rule::HEADER;
    let column = Node::vstack(
        Align::Start,
        Some(0.0),
        vec![
            win::header(&kit.cx, full, &title, back, None),
            Node::scroll(Axis::Vertical, None, content)
                .key(COLUMN)
                .frame(Some(full), Some(height), Alignment::TOP_LEADING),
        ],
    );
    let _ = kit.on(CLOSE, Do::Settings(SettingsDo::Close));
    let _ = kit.on(win::GROUND, Do::Hold);
    let window = win::window(
        &kit.icons,
        env.size,
        pen.areas(),
        column,
        (CLOSE, tr("Schließen")),
    )
    .frame(Some(env.size.w), Some(env.size.h), Alignment::TOP_LEADING)
    .cursor(swiftly_ui::Cursor::Arrow)
    .scaled(1.0, feel::menu())
    .appear_from(rule::ENTER_SCALE, 0.0)
    .exit_to(1.0, 0.0)
    .key("settings-window");
    let shade = Node::rect(swiftly_render::Color::new(0.0, 0.0, 0.0, rule::SCRIM), 0.0)
        .frame(Some(env.size.w), Some(env.size.h), Alignment::CENTER)
        .a11y_hidden()
        .reveal_as("settings-shade");
    let mut layers = vec![shade, window];
    layers.extend(p.menu.map(|(menu, at)| pen.menu(menu, at)));
    if let Some(shown) = &p.dialog {
        layers.push(
            dialog::layer(kit, shown, env)
                .focus_scope(ScopeSpec::trap(focus_id("settings-dialog"))),
        );
    }
    // The keyboard stays in the window: the app behind it only stands there.
    Node::zstack(Alignment::TOP_LEADING, layers)
        .focus_scope(ScopeSpec::trap(focus_id("settings")))
        .key("settings")
}

/// The way back from a page over an area.
fn back(kit: &Kit) -> Node {
    let key = "settings-back";
    let side = rule::BACK.0;
    kit.glass_disc(key, "caret-left", tr("Zurück"), side, Do::Back)
        .press_style(PressStyle::Text)
        .focusable(focus_id(key), Some(win::focus_edge(side / 2.0)))
}

impl Pen<'_> {
    fn areas(&self) -> Node {
        let kit = self.kit;
        let keys = Page::ALL.map(|page| {
            let key = format!("settings-{page:?}").to_lowercase();
            let _ = kit.on(&key, Do::Settings(SettingsDo::Choose(page)));
            key
        });
        let areas: Vec<win::Area<'_>> = Page::ALL
            .into_iter()
            .zip(&keys)
            .map(|(page, key)| win::Area {
                key: key.as_str(),
                title: page.title(),
                icon: page.icon(),
                selected: self.p.page == page,
            })
            .collect();
        let accent = color(kit::accent());
        win::sidebar(&kit.cx, &kit.icons, accent, tr("Einstellungen"), &areas)
    }

    /// The open menu of a row.
    fn menu(&self, menu: Menu, at: [f32; 4]) -> Node {
        let kit = self.kit;
        let choices = menu.choices(&self.p.settings, self.p.looks.glow);
        for choice in &choices {
            let _ = kit.on(&choice.key, Do::Settings(choice.what.clone()));
        }
        let entries: Vec<win::Entry<'_>> = choices
            .iter()
            .map(|c| win::Entry {
                key: c.key.clone(),
                label: &c.word,
                selected: c.chosen,
            })
            .collect();
        let _ = kit.on(CLOSE_MENU, Do::Settings(SettingsDo::CloseMenu));
        win::menu(
            &kit.cx,
            &kit.icons,
            self.env.size,
            at,
            menu.title(),
            &entries,
            CLOSE_MENU,
        )
        .key("settings-menu")
    }

    // ---- rows ------------------------------------------------------------------------------------------------

    /// A group with the gap above it.
    fn group(&self, title: &str, rows: Vec<Node>) -> Node {
        self.group_card(title, win::card(rows))
    }

    fn group_card(&self, title: &str, card: Node) -> Node {
        win::group(&self.kit.cx, title, None, card, None).padding(kit::insets(
            rule::GROUP_TOP,
            0.0,
            0.0,
            0.0,
        ))
    }

    fn row(&self, title: &str, end: Vec<Node>) -> Node {
        let words = win::RowWords {
            title,
            ..win::RowWords::default()
        };
        win::row(&self.kit.cx, &words, None, end)
    }

    /// A small button with a verb. `row`: the title of the row it stands in.
    fn button(
        &self,
        key: &str,
        label: &str,
        icon: Option<&str>,
        row: Option<&str>,
        what: Option<Do>,
    ) -> Node {
        let enabled = what.is_some();
        if let Some(what) = what {
            let _ = self.kit.on(key, what);
        }
        win::button(
            &self.kit.cx,
            &self.kit.icons,
            key,
            label,
            icon,
            row,
            enabled,
        )
        .press_style(PressStyle::None)
    }

    /// A row with one button at its end.
    fn act(&self, key: &str, title: &str, verb: &str, what: Do) -> Node {
        let button = self.button(key, verb, None, Some(title), Some(what));
        self.row(title, vec![button])
    }

    /// A row with a menu.
    fn choice(&self, menu: Menu) -> Node {
        let kit = self.kit;
        let _ = kit.on(menu.key(), Do::Settings(SettingsDo::Menu(menu)));
        let choices = menu.choices(&self.p.settings, self.p.looks.glow);
        let shown = choices.iter().find(|c| c.chosen);
        let button = win::menu_button(
            &kit.cx,
            &kit.icons,
            menu.key(),
            menu.title(),
            shown.map_or("", |c| c.word.as_str()),
            true,
        )
        .press_style(PressStyle::None);
        self.row(menu.title(), vec![button])
    }

    /// A row that is a switch as a whole. `enabled` off: it stands there dimmed.
    fn switch(&self, key: &str, title: &str, on: bool, enabled: bool, what: Do) -> Node {
        let kit = self.kit;
        let words = win::RowWords {
            title,
            locked: !enabled,
            ..win::RowWords::default()
        };
        let end = win::switch(color(kit::accent()), on, enabled);
        let row = win::row(&kit.cx, &words, None, vec![end]);
        let a11y = swiftly_ui::a11y::A11yNode::new(key, swiftly_ui::a11y::Role::Switch, title)
            .with_toggled(on)
            .merged()
            .disabled(!enabled);
        if enabled {
            let _ = kit.on(key, what);
            win::pressed_whole(row, key, a11y)
        } else {
            row.a11y(a11y).key(key)
        }
    }
}

/// A style of the window's own numbers, for the few words no shared part draws.
fn style(token: (f32, u16, f32, f32)) -> swiftly_design::TextStyle {
    kit::sized(touch::TEXT_BODY_DEFAULT, token.0, token.1)
}
