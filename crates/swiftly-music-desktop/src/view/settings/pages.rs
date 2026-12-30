//! The pages of the six areas, in the order and with the words of the Mac app (`WindowPages.swift`).

use swiftly_design::tokens_generated::{color as tone, touch};
use swiftly_l10n::{Arg, t_args, tr};
use swiftly_layout::{Align, Alignment};
use swiftly_music_vm as vm;
use swiftly_support::LookAccent;
use swiftly_ui::a11y::{A11yNode, Role};
use swiftly_ui::components::{color, focus_id};
use swiftly_ui::window_rows::{self as win, metric as rule};
use swiftly_ui::{Node, Paint, PressStyle};

use super::super::{Do, sign_in};
use super::{Answer, DOTS, Deeper, Menu, Page, Pen, RowSlider, SettingsDo, style};
use crate::looks::Offer;
use crate::view::{kit, marks};
use crate::{links, metric, words};

/// The bar under the smart downloads.
const BAR: f32 = 4.0;
/// The corner of a look's tile, as a share of its side (`SwiftlyLookMetric.tileCorner`).
const TILE_CORNER: f32 = 0.225;
/// The ring around the look that is worn, and around the chosen accent.
const RINGS: (f32, f32) = (2.0, 1.5);
/// How much of a locked look and of its name is seen (`SwiftlyLookMetric.rowDimmed`).
const DIMMED: (f32, f32) = (0.45, 0.6);
/// The lock on a look: its disc and its glyph.
const LOCK: (f32, f32) = (20.0, 10.0);

fn set(intent: vm::MusicSettingsIntent) -> Do {
    Do::Settings(SettingsDo::Set(intent))
}

fn deeper(to: Deeper) -> Do {
    Do::Settings(SettingsDo::Deeper(to))
}

impl Pen<'_> {
    /// The title and what stands under it.
    pub(super) fn column(&self) -> (String, Vec<Node>) {
        if let Some(over) = &self.p.deeper {
            return self.over(over);
        }
        let page = self.p.page;
        let content = match page {
            Page::Account => self.account(),
            Page::Playback => self.playback(),
            Page::Downloads => self.downloads(),
            Page::Look => self.look(),
            Page::Server => self.server(),
            Page::Help => self.help(),
        };
        (page.title().to_owned(), content)
    }

    // ---- Konto -----------------------------------------------------------------------------------------------

    fn account(&self) -> Vec<Node> {
        let p = self.p;
        let people = p.accounts.rows.iter().map(|a| self.person(a)).collect();
        let mut column = vec![
            self.group(tr("Konten"), people),
            self.group(tr("Hinzufügen"), vec![self.ways_in()]),
        ];
        // Only with somebody to choose from.
        if p.accounts.rows.len() > 1 {
            let asks = p.settings.ask_who;
            column.push(self.group(
                "",
                vec![self.switch(
                    "settings-ask",
                    tr("Beim Start fragen, wer hört"),
                    asks,
                    true,
                    set(vm::MusicSettingsIntent::SetAskWho(!asks)),
                )],
            ));
        }
        let out = Do::Settings(SettingsDo::AskSignOut);
        column.push(
            self.button("settings-out", tr("Abmelden"), None, None, Some(out))
                .padding(kit::insets(rule::GROUP_TOP, 0.0, 0.0, 0.0)),
        );
        column.extend(self.your_look());
        column
    }

    /// "Dein Look" with the way to the looks for somebody who supports, else the way to the support window
    /// (`MusicSupportGroup`).
    fn your_look(&self) -> Option<Node> {
        let looks = &self.p.looks;
        if !looks.supporter {
            return self.support_entry();
        }
        let title = tr("Dein Look");
        let to = Do::Settings(SettingsDo::Choose(Page::Look));
        let change = self.button(
            "settings-your-look",
            tr("Ändern"),
            None,
            Some(title),
            Some(to),
        );
        let name = win::value(&self.kit.cx, looks.worn, false);
        Some(self.group("", vec![self.row(title, vec![name, change])]))
    }

    /// "Swiftly unterstützen", only where the window behind it leads somewhere (`MusicSupportEntry`).
    #[cfg(feature = "share")]
    fn support_entry(&self) -> Option<Node> {
        use crate::view::support::{SupportDo, fan_side};
        if !self.p.sells {
            return None;
        }
        let (kit, key) = (self.kit, "settings-support");
        let (title, text) = (tr("Swiftly unterstützen"), tr("Looks als Dankeschön"));
        let icons = marks::fan(&kit.icons, fan_side());
        let row = swiftly_ui::support::support_row(&kit.cx, &kit.icons, title, text, &icons);
        let _ = kit.on(key, Do::Support(SupportDo::Open));
        let said = A11yNode::new(key, Role::Button, title)
            .with_value(text)
            .merged();
        Some(self.group("", vec![win::pressed_whole(row, key, said)]))
    }

    #[cfg(not(feature = "share"))]
    const fn support_entry(&self) -> Option<Node> {
        None
    }

    fn person(&self, a: &vm::AccountRow) -> Node {
        let kit = self.kit;
        let key = format!("settings-person:{}", a.key);
        let _ = kit.on(&key, Do::Settings(SettingsDo::Switch(a.key.clone())));
        let under = format!("{} \u{00B7} {}", a.service.name(), a.server_name);
        let picture = sign_in::face(kit, &a.user_name, a.image_url.as_deref(), rule::PERSON.1);
        let row = win::person_row(
            &kit.cx,
            &kit.icons,
            color(kit::accent()),
            picture,
            &a.user_name,
            &under,
            a.active,
        );
        let said = A11yNode::new(&key, Role::Button, &a.user_name)
            .with_value(under)
            .with_selected(a.active)
            .merged();
        win::pressed_whole(row, &key, said)
    }

    /// The buttons under the accounts; Quick Connect only where the server offers it.
    fn ways_in(&self) -> Node {
        let approval = &self.p.approval;
        let mut list = vec![
            (
                "settings-addaccount",
                tr("Konto hinzufügen"),
                Some("plus"),
                Deeper::AddAccount,
            ),
            (
                "settings-addserver",
                tr("Server hinzufügen"),
                Some("plus"),
                Deeper::AddServer,
            ),
        ];
        if approval.offered {
            let to = Deeper::QuickConnect;
            list.push(("settings-quickconnect", approval.title.as_str(), None, to));
        }
        let buttons = list
            .into_iter()
            .map(|(key, word, icon, to)| {
                let wide = win::button_width(&self.kit.cx, word, usize::from(icon.is_some()));
                (self.button(key, word, icon, None, Some(deeper(to))), wide)
            })
            .collect();
        win::buttons(self.width, buttons)
    }

    // ---- Wiedergabe ------------------------------------------------------------------------------------------

    fn playback(&self) -> Vec<Node> {
        use vm::MusicSettingsIntent as I;
        let s = &self.p.settings;
        let mut sound: Vec<Node> = vec![
            // The first row has no line, and is a point lower for it, as in [`win::card`].
            self.choice(Menu::Quality)
                .padding(kit::insets(-1.0, 0.0, 0.0, 0.0)),
            win::lined(self.switch(
                "settings-loudness",
                tr("Lautstärke angleichen"),
                s.loudness_levelling,
                true,
                set(I::SetLoudnessLevelling(!s.loudness_levelling)),
            )),
            win::lined(self.slider(RowSlider::Fade)),
            win::lined(self.choice(Menu::Equalizer)),
        ];
        // The bands belong to the row over them: no line between the two.
        sound.push(self.bands());
        let runs = vec![
            self.switch(
                "settings-similar",
                tr("Ähnliche Musik weiterspielen"),
                s.autoplay_similar,
                true,
                set(I::SetAutoplaySimilar(!s.autoplay_similar)),
            ),
            self.switch(
                "settings-lyrics-online",
                tr("Songtexte aus dem Netz"),
                s.lyrics_online,
                true,
                set(I::SetLyricsOnline(!s.lyrics_online)),
            ),
            self.switch(
                "settings-scrobble",
                tr("Wiedergaben melden"),
                s.scrobble,
                true,
                set(I::SetScrobble(!s.scrobble)),
            ),
            self.switch(
                "set-connect",
                crate::connect::NAME,
                s.swiftly_connect,
                true,
                set(I::SetSwiftlyConnect(!s.swiftly_connect)),
            ),
        ];
        vec![
            self.group_card(tr("Klang"), win::card_plain(sound)),
            self.group(tr("Ablauf"), runs),
        ]
    }

    // ---- Geladen ---------------------------------------------------------------------------------------------

    fn downloads(&self) -> Vec<Node> {
        let (p, smart) = (self.p, &self.p.smart);
        let on = smart.settings.is_on();
        // Nothing here, nothing to remove.
        let remove = (smart.used_bytes > 0).then_some(Do::Settings(SettingsDo::AskRemoveAll));
        let used = t_args("%@ geladen", &[Arg::Str(words::size(smart.used_bytes))]);
        let button = self.button("settings-remove", tr("Alles entfernen"), None, None, remove);
        // What the manager has to say ("Nicht genug Speicherplatz.") comes as a note over the window, as everywhere here.
        let room = vec![
            self.row(&used, vec![button]).key("settings-used"),
            self.slider(RowSlider::Budget),
        ];
        let only = p.settings.downloaded_only;
        let loads = vec![
            self.choice(Menu::DownloadQuality),
            self.switch(
                "settings-only",
                tr("Nur Heruntergeladenes"),
                only,
                true,
                Do::Settings(SettingsDo::DownloadedOnly(!only)),
            ),
        ];
        let budget = if on {
            vm::SmartBudget::Off
        } else {
            first_budget(smart)
        };
        let mut alone = vec![self.switch(
            "set-smart",
            &smart.title,
            on,
            true,
            set(vm::MusicSettingsIntent::SetSmartBudget(budget)),
        )];
        alone.extend(smart.kind_choices.iter().map(|c| {
            self.switch(
                &format!("settings-kind:{:?}", c.kind),
                &c.label,
                on && c.on,
                on,
                set(vm::MusicSettingsIntent::SetSmartKind(c.kind, !c.on)),
            )
        }));
        let mut column = vec![
            self.group(tr("Speicher"), room),
            self.group(tr("Laden"), loads),
            self.group(tr("Automatisch laden"), alone),
        ];
        if on {
            column.push(self.smart_status());
        }
        column
    }

    /// How far the smart downloads are.
    fn smart_status(&self) -> Node {
        let (v, kit) = (&self.p.smart, self.kit);
        let quiet = |s: &str| kit.figures(s, style(rule::ROW_VALUE), tone::TEXT_SECONDARY);
        let end = if v.state == vm::SmartState::Error {
            let again = Do::Downloads(vm::SmartDownloadsIntent::Refresh);
            self.button(
                "settings-retry",
                tr("Erneut versuchen"),
                None,
                None,
                Some(again),
            )
        } else {
            quiet(&words::size(v.auto_bytes)).fixed_size(true, true)
        };
        let width = (self.width - 2.0 * rule::ROW_PAD.0).max(0.0);
        let done = width * v.fraction.clamp(0.0, 1.0) as f32;
        let bar = |ink: swiftly_render::Color, w: f32| {
            Node::rect(ink, BAR / 2.0).frame(Some(w), Some(BAR), Alignment::CENTER)
        };
        let line = Node::hstack(
            Align::Center,
            Some(rule::ROW_GAP),
            vec![
                kit::wide(quiet(&v.status), Alignment::LEADING).layout_priority(1.0),
                end,
            ],
        );
        Node::vstack(
            Align::Start,
            Some(touch::SPACE_SM),
            vec![
                line,
                Node::zstack(
                    Alignment::LEADING,
                    vec![
                        bar(kit::white(rule::SLIDER_REST.0), width),
                        bar(color(kit::accent()), done),
                    ],
                )
                .a11y_hidden(),
            ],
        )
        .padding(kit::insets(
            rule::ROW_GAP,
            rule::ROW_PAD.0,
            0.0,
            rule::ROW_PAD.0,
        ))
    }

    // ---- Aussehen --------------------------------------------------------------------------------------------

    fn look(&self) -> Vec<Node> {
        let on = self.p.settings.cover_tint;
        let tint = self.switch(
            "settings-tint",
            tr("Farbe aus dem Cover"),
            on,
            true,
            set(vm::MusicSettingsIntent::SetCoverTint(!on)),
        );
        let mut own = vec![self.choice(Menu::Glow)];
        own.extend(self.accents());
        if let Some(on) = self.p.looks.snow {
            let snow = self.switch(
                "settings-snow",
                tr("Schneefall"),
                on,
                true,
                Do::Settings(SettingsDo::Snow(!on)),
            );
            own.insert(0, snow);
        }
        let mut column = vec![self.looks(), self.group("", own)];
        if !self.p.looks.supporter {
            column.extend(self.support_entry());
        }
        column.push(self.group(tr("Darstellung"), vec![tint]));
        column
    }

    /// All looks side by side, in as many lines as they need.
    fn looks(&self) -> Node {
        let (_, column, gap) = metric::LOOK;
        let across = (((self.width + gap) / (column + gap)) as usize).max(1);
        let offers = self.p.looks.offers.iter();
        let shown: Vec<&Offer> = offers.filter(|o| marks::has_look(&o.look)).collect();
        let lines = shown
            .chunks(across)
            .map(|line| {
                let tiles = line.iter().map(|look| self.look_tile(look)).collect();
                Node::hstack(Align::Start, Some(gap), tiles)
            })
            .collect();
        // The first tile stands on the margin, its ring reaches past it.
        let past = (metric::LOOK.1 - metric::LOOK.0) / 2.0;
        Node::vstack(Align::Start, Some(touch::SPACE_LG), lines).padding(kit::insets(
            rule::GROUP_TOP,
            -past,
            0.0,
            -past,
        ))
    }

    fn look_tile(&self, look: &Offer) -> Node {
        let kit = self.kit;
        let (side, frame, _) = metric::LOOK;
        let radius = (side * TILE_CORNER).round();
        let quiet = |n: Node, share: f32| {
            if look.locked {
                n.opacity(share, kit::STILL)
            } else {
                n
            }
        };
        let edge = Node::fixed(side, side).paint(Paint::Stroke {
            color: color(tone::BORDER_HAIRLINE),
            width: 1.0,
            radius,
        });
        let tile = marks::look(&kit.icons, &look.look, side, radius)
            .overlay(edge, Alignment::CENTER)
            .a11y_hidden();
        let ring = radius + (frame - side) / 2.0;
        let mut boxed = kit::boxed(quiet(tile, DIMMED.0), frame, frame);
        if look.worn {
            boxed = boxed.overlay(
                Node::fixed(frame, frame).paint(Paint::Stroke {
                    color: kit::white(1.0),
                    width: RINGS.0,
                    radius: ring,
                }),
                Alignment::CENTER,
            );
        }
        if look.locked {
            // It stands on the corner of the frame, 4 past the tile.
            let (disc, glyph) = LOCK;
            let lock = kit::boxed(kit.icon("lock.fill", glyph, tone::TEXT_PRIMARY), disc, disc)
                .background(
                    Node::rect(color(tone::SURFACE_RAISED), disc / 2.0),
                    Alignment::CENTER,
                )
                .a11y_hidden();
            boxed = boxed.overlay(lock, Alignment::BOTTOM_TRAILING);
        }
        let (ink, words) = if look.worn {
            let strong = kit::sized(style(rule::ROW_UNDER), rule::ROW_UNDER.0, 600);
            (tone::TEXT_PRIMARY, strong)
        } else {
            (tone::TEXT_SECONDARY, style(rule::ROW_UNDER))
        };
        let name = quiet(kit.centred(look.name, words, ink, 1), DIMMED.1).frame(
            Some(frame),
            None,
            Alignment::CENTER,
        );
        let key = format!("settings-look:{}", look.id);
        let mut said = A11yNode::new(&key, Role::Button, look.name)
            .with_selected(look.worn)
            .merged();
        if look.locked {
            said = said.with_hint(tr("Nur für Unterstützer"));
        }
        let card = Node::vstack(Align::Center, Some(touch::SPACE_XS), vec![boxed, name]);
        kit.pressable(
            card,
            &key,
            look.name,
            ring,
            Do::Settings(SettingsDo::Wear(look.id)),
        )
        .press_style(PressStyle::Text)
        .a11y(said)
    }

    /// The accent, one dot for each colour, for a supporter; else the way to the support window, where there is one.
    fn accents(&self) -> Option<Node> {
        if !self.p.looks.supporter {
            return self.accent_entry();
        }
        let dots = LookAccent::ALL.iter().map(|a| self.accent_dot(a)).collect();
        let dots = Node::hstack(Align::Center, Some(touch::SPACE_XS), dots);
        Some(self.row(tr("Akzentfarbe"), vec![dots]))
    }

    #[cfg(feature = "share")]
    fn accent_entry(&self) -> Option<Node> {
        let title = tr("Akzentfarbe");
        let to = Do::Support(crate::view::support::SupportDo::Open);
        let label = tr("Unterstützer werden");
        let way = || {
            self.button(
                "settings-accent-support",
                label,
                None,
                Some(title),
                Some(to),
            )
        };
        self.p.sells.then(|| self.row(title, vec![way()]))
    }

    #[cfg(not(feature = "share"))]
    const fn accent_entry(&self) -> Option<Node> {
        None
    }

    fn accent_dot(&self, accent: &LookAccent) -> Node {
        let kit = self.kit;
        let (dot, ring) = metric::ACCENT_DOT;
        let chosen = self.p.looks.accent.id == accent.id;
        let mut node = kit::boxed(
            Node::rect(marks::paint(accent.main), dot / 2.0).frame(
                Some(dot),
                Some(dot),
                Alignment::CENTER,
            ),
            ring,
            ring,
        );
        if chosen {
            node = node.overlay(
                Node::fixed(ring, ring).paint(Paint::Stroke {
                    color: kit::white(1.0),
                    width: RINGS.1,
                    radius: ring / 2.0,
                }),
                Alignment::CENTER,
            );
        }
        let key = format!("settings-accent:{}", accent.id);
        let name = tr(accent.name_key());
        let what = Do::Settings(SettingsDo::Accent(accent.id));
        kit.pressable(node, &key, name, ring / 2.0, what)
            .press_style(PressStyle::Text)
            .a11y(A11yNode::new(&key, Role::Button, name).with_selected(chosen))
    }

    // ---- Server ----------------------------------------------------------------------------------------------

    fn server(&self) -> Vec<Node> {
        let (p, kit) = (self.p, self.kit);
        let active = p.active();
        // A server that does not answer stays grey: a state, not an alarm.
        let (answer, check) = match &p.answer {
            Answer::Asking => (
                win::value(&kit.cx, "\u{2026}", false).a11y_label(Role::Status, tr("Lädt")),
                Do::Hold,
            ),
            Answer::Said(said) => (
                win::value(&kit.cx, said, false).a11y_label(Role::Status, said.as_str()),
                Do::Settings(SettingsDo::Check),
            ),
        };
        let service = active.map_or("", |a| a.service.name());
        let check = self
            .button(
                "settings-check",
                tr("Prüfen (Knopf)"),
                None,
                Some(service),
                Some(check),
            )
            .tooltip(tr("Verbindung prüfen"));
        let mut rows = vec![
            self.row(service, vec![answer.key("settings-line"), check]),
            self.act(
                "settings-signinagain",
                tr("Neu anmelden"),
                tr("Anmelden"),
                deeper(Deeper::SignInAgain),
            ),
        ];
        // Only where the server takes requests at all.
        if let Some(asks) = p.asks {
            rows.push(self.switch(
                "set-asks",
                tr("Anfragen (Bereich)"),
                asks,
                true,
                Do::Settings(SettingsDo::Asks(!asks)),
            ));
        }
        let name = active.map_or("", |a| a.server_name.as_str());
        vec![
            self.group(name, rows),
            self.group_card(tr("Eigene Header"), self.headers())
                .key("settings-headers"),
        ]
    }

    /// The names of the headers, every value as dots only, and plus and minus under them.
    fn headers(&self) -> Node {
        let kit = self.kit;
        let line = || {
            Node::rect(kit::white(rule::LINE), 0.0)
                .frame(Some(self.width), Some(1.0), Alignment::CENTER)
                .a11y_hidden()
        };
        let words = |name: &str, value: &str, quiet: bool| {
            let (token, ink) = if quiet {
                (rule::ROW_UNDER, tone::TEXT_TERTIARY)
            } else {
                (rule::ROW_VALUE, tone::TEXT_PRIMARY)
            };
            let half = (self.width - 2.0 * rule::ROW_PAD.0 - rule::ROW_GAP) / 2.0;
            let cell = |s: &str| {
                kit.text(s, style(token), ink, 1)
                    .frame(Some(half), None, Alignment::LEADING)
            };
            Node::hstack(
                Align::Center,
                Some(rule::ROW_GAP),
                vec![cell(name), cell(value)],
            )
            .frame(Some(self.width), Some(metric::TABLE_ROW), Alignment::CENTER)
        };
        let chosen = self.p.chosen.as_deref();
        let mut rows = vec![words(tr("Name"), tr("Wert"), true), line()];
        rows.extend(self.p.headers.iter().map(|name| {
            let is = chosen == Some(name.as_str());
            let mut row = words(name, DOTS, false);
            if is {
                row = row.background(Node::rect(kit::white(rule::FILL.0), 0.0), Alignment::CENTER);
            }
            let key = format!("settings-header:{name}");
            let what = Do::Settings(SettingsDo::ChooseHeader(name.clone()));
            kit.pressable(row, &key, name, 0.0, what).a11y(
                A11yNode::new(&key, Role::Button, name.as_str())
                    .with_selected(is)
                    .merged(),
            )
        }));
        if !self.p.headers.is_empty() {
            rows.push(line());
        }
        let add = Do::Settings(SettingsDo::Header(None));
        let remove = chosen.map(|c| Do::Settings(SettingsDo::RemoveHeader(c.to_owned())));
        let tools = vec![
            self.tool(
                "settings-header-new",
                "plus",
                tr("Header hinzufügen"),
                Some(add),
            ),
            self.tool(
                "settings-header-remove",
                "minus",
                tr("Header entfernen"),
                remove,
            ),
        ];
        rows.push(
            Node::hstack(Align::Center, Some(2.0), tools)
                .padding(kit::insets(0.0, touch::SPACE_SM, 0.0, touch::SPACE_SM))
                .frame(
                    Some(self.width),
                    Some(metric::TABLE_ROW),
                    Alignment::LEADING,
                ),
        );
        win::card_plain(rows)
    }

    /// A glyph of the table that is a button; dimmed without something to do.
    fn tool(&self, key: &str, glyph: &str, label: &str, what: Option<Do>) -> Node {
        let (kit, side) = (self.kit, rule::BUTTON.0);
        let mark = kit::boxed(
            kit.icon(glyph, rule::ROUND.1, tone::TEXT_SECONDARY),
            side,
            side,
        );
        match what {
            Some(what) => kit
                .pressable(mark, key, label, rule::BUTTON.2, what)
                .press_style(PressStyle::Text)
                .focusable(focus_id(key), Some(win::focus_edge(rule::BUTTON.2)))
                .tooltip(label),
            None => mark
                .opacity(touch::STATE_DISABLED_OPACITY, kit::STILL)
                .a11y(A11yNode::new(key, Role::Button, label).disabled(true))
                .key(key),
        }
    }

    // ---- Hilfe -----------------------------------------------------------------------------------------------

    fn help(&self) -> Vec<Node> {
        let mut problem = vec![self.act(
            "settings-github",
            tr("Fehler melden"),
            tr("Melden"),
            Do::Link(links::report()),
        )];
        // This app writes down only what stopped it, not the last hour: its row has another name than the Mac's, and it stands
        // only when there is something to pass on.
        if self.p.log {
            problem.push(self.act(
                "settings-log",
                tr("Protokoll"),
                tr("Teilen"),
                Do::Settings(SettingsDo::ShareLog),
            ));
        }
        problem.push(self.act(
            "settings-discord",
            tr("Discord"),
            tr("Beitreten"),
            Do::Link(links::DISCORD.to_owned()),
        ));
        let version = win::value(&self.kit.cx, crate::VERSION, false);
        let about = vec![
            self.row(tr("Version"), vec![version]),
            self.act(
                "settings-news",
                tr("Was ist neu"),
                tr("Anzeigen"),
                deeper(Deeper::News),
            ),
            self.act(
                "settings-licences",
                tr("Open-Source-Lizenzen"),
                tr("Anzeigen"),
                deeper(Deeper::Licences),
            ),
        ];
        vec![
            self.group(tr("Problem"), problem),
            self.group("Swiftly", about),
        ]
    }
}

/// What the switch "Smart Downloads" turns on: 10 GB, else the smallest size.
fn first_budget(smart: &vm::SmartDownloadsView) -> vm::SmartBudget {
    let sizes = || {
        smart
            .budget_choices
            .iter()
            .map(|c| c.budget)
            .filter(|b| *b != vm::SmartBudget::Off)
    };
    sizes()
        .find(|b| *b == vm::SmartBudget::Gb10)
        .or_else(|| sizes().next())
        .unwrap_or(vm::SmartBudget::Off)
}
