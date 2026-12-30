//! The sign-in, page by page as on the Mac (`SignInScreen.swift`): which server, its address, who listens, the password, or
//! a Quick Connect code. [`crate::sign_in_way`] says which page stands.

use swiftly_design::tokens_generated::{color as tone, touch};
use swiftly_desktop::hub::{avatar_for_slot, avatar_ref};
use swiftly_desktop::look_glow;
use swiftly_images::Priority;
use swiftly_l10n::tr;
use swiftly_layout::{Align, Alignment};
use swiftly_music_vm::{self as vm, MusicService};
use swiftly_ui::a11y::Role;
use swiftly_ui::components::color;
use swiftly_ui::{Env, Node, Paint};

use super::kit::{self, Kit};
use super::marks;
use super::{AdvancedShown, Do, Field, FieldShown, SignInDo, SignInShown};
use crate::metric;
use crate::sign_in_way::Page;

/// The form (`forms::mac::FIELD_BOX` keeps the height of a field).
const WIDTH: f32 = touch::SIZE_FORM_WIDTH;
/// The glow over the form, and the stronger one of the first page and of the code.
const GLOW: u16 = 200;
const GLOW_BRIGHT: u16 = 320;
/// The picture over the title: from the window's top edge, and its height. The title stands at one height on every page.
const SLOT_TOP: f32 = 172.0;
const SLOT: f32 = 112.0;
/// The same in the right column of the settings, under the column's own title.
const COLUMN_SLOT_TOP: f32 = 81.0;
/// What the longest page needs under the edge; a lower window takes it from the room over the slot.
const NEED: f32 = 640.0;
/// What "Erweitert" needs on top of it, and each header in it.
const NEED_ADVANCED: f32 = 190.0;
const HEADER_ROW: f32 = touch::SIZE_CONTROL_HEIGHT;
/// The app's icon on the first page.
const ICON: f32 = 72.0;
/// A tile of a service, its corner and the room of its mark.
const TILE: (f32, f32) = (176.0, 112.0);
const TILE_CORNER: f32 = 22.0;
const TILE_MARK: f32 = 36.0;
/// A face of "Wer hört?", and how many stand in a row.
const FACE: f32 = 140.0;
const FACES: usize = 3;
/// The plus of "Andere Person" and the line around it.
const PLUS: f32 = 26.0;
const PLUS_LINE: f32 = 1.5;
/// The arrow of "Erweitert" and the cross of a header.
const CHEVRON: f32 = 11.0;
const CROSS: f32 = 18.0;
/// A cell of the code (width, height), the size of its figure and the gap between the two halves.
const CELL: (f32, f32) = (metric::screen(44.0), metric::screen(58.0));
const FIGURE: f32 = metric::screen(32.0);
const HALVES: f32 = touch::SPACE_SM;
/// A code has six figures; the cells stand before they are there.
const CELLS: usize = 6;
/// What is left of a code whose time is up.
const OVER: f32 = 0.4;

pub(crate) fn page(kit: &Kit, s: &SignInShown, env: &Env) -> Node {
    let more = match &s.advanced {
        Some(open) if s.page == Page::Address => {
            NEED_ADVANCED + open.names.len() as f32 * (HEADER_ROW + touch::SPACE_SM)
        }
        _ => 0.0,
    };
    let top = (env.size.h - NEED - more).clamp(touch::SPACE_SM, SLOT_TOP);
    let room = env.size.w - 2.0 * metric::MARGIN;
    let form = block(kit, s, env, room, false)
        .padding(kit::insets(top, 0.0, 0.0, 0.0))
        .key("sign-in-form");
    let glow = match s.page {
        Page::Services | Page::Code => GLOW_BRIGHT,
        _ => GLOW,
    };
    let mut layers = vec![
        // The glow is wider than the window: held to its width, or the form stands in the middle of the glow's box.
        look_glow::login_look_node(env.size.w, glow).frame(
            Some(env.size.w),
            None,
            Alignment::TOP_LEADING,
        ),
        kit::wide(form, Alignment::TOP),
    ];
    // The first page of a fresh start has no way back.
    if s.page != Page::Services {
        layers.push(kit::at(
            kit.glass_button(
                "sign-in-back",
                "caret-left",
                tr("Zurück"),
                Do::SignIn(SignInDo::Back),
            ),
            touch::SPACE_LG,
            touch::SPACE_HEADER_TOP,
        ));
    }
    Node::zstack(Alignment::TOP_LEADING, layers)
        .frame(Some(env.size.w), Some(env.size.h), Alignment::TOP_LEADING)
        .key("sign-in")
}

/// The sign-in in the right column of the settings, `width` wide.
pub(crate) fn column(kit: &Kit, s: &SignInShown, env: &Env, width: f32) -> Node {
    kit::wide(
        block(kit, s, env, width, true).padding(kit::insets(COLUMN_SLOT_TOP, 0.0, 0.0, 0.0)),
        Alignment::TOP,
    )
}

/// The page that stands: the picture in its slot, the title, and what belongs to it. `room`: how wide it may be.
fn block(kit: &Kit, s: &SignInShown, env: &Env, room: f32, in_column: bool) -> Node {
    let slot = slot(kit, s, in_column).frame(None, Some(SLOT), Alignment::CENTER);
    let mut rows = vec![slot, Node::fixed(1.0, touch::SPACE_BLOCK_GAP)];
    let mut width = WIDTH;
    match s.page {
        Page::Waiting => rows.push(heading(kit, tr("Wer kommt dazu?"), None)),
        Page::Services => {
            width = 3.0 * TILE.0 + 2.0 * touch::SPACE_MD;
            rows.extend(services(kit, s, room));
        }
        Page::Address => rows.extend(address(kit, s, env, WIDTH.min(room))),
        Page::Moved => {
            rows.push(heading(kit, &s.view.title, Some(&s.view.subtitle)));
            rows.push(go(kit, &s.view.primary_label, !s.view.busy));
            if s.again.is_some() {
                rows.push(other_account(kit));
            } else {
                rows.extend(change_address(kit, s));
            }
        }
        Page::People => {
            width = FACES as f32 * (FACE + touch::SPACE_MD) + 2.0 * touch::SPACE_LG;
            rows.extend(people(kit, s));
        }
        Page::Name | Page::Password => rows.extend(credentials(kit, s, env)),
        Page::Code => {
            if let Some(quick) = &s.view.quick_connect {
                rows.extend(code(kit, quick, &s.last_code));
            }
        }
    }
    Node::vstack(Align::Center, Some(0.0), rows)
        .frame(Some(width.min(room)), None, Alignment::TOP)
        .reveal_as(&format!("sign-in:{:?}", s.page))
}

/// The app's icon, the mark of the service, or the person whose password is asked for.
fn slot(kit: &Kit, s: &SignInShown, in_column: bool) -> Node {
    match s.page {
        // In the settings nobody needs to be told which app this is.
        Page::Services | Page::Address if s.service.is_none() && in_column => Node::fixed(1.0, 1.0),
        Page::Services | Page::Address if s.service.is_none() => marks::app_icon(&kit.icons, ICON),
        Page::Password => {
            if let Some(who) = &s.again {
                return face(kit, &who.name, who.image.as_deref(), SLOT);
            }
            let chosen = s.view.people.iter().find(|p| p.chosen);
            let name = s.view.chosen_name.as_deref().unwrap_or_default();
            face(kit, name, chosen.and_then(|p| p.image_url.as_deref()), SLOT)
        }
        _ => match s.service {
            Some(service) => service_mark(kit, service),
            None => Node::fixed(1.0, 1.0),
        },
    }
}

/// The mark of a service over a page, with its name where the mark has none in it.
fn service_mark(kit: &Kit, service: MusicService) -> Node {
    let mark = marks::service(&kit.icons, service);
    if marks::says_its_name(service) {
        return mark.a11y_label(Role::Image, service.name());
    }
    let name = kit.text(
        service.name(),
        touch::TEXT_HEADING_CATEGORY,
        tone::TEXT_PRIMARY,
        1,
    );
    Node::vstack(Align::Center, Some(touch::SPACE_SM), vec![mark, name])
}

/// The title of a page and the line under it.
fn heading(kit: &Kit, title: &str, line: Option<&str>) -> Node {
    let mut rows = vec![
        kit.centred(title, touch::TEXT_TITLE_LARGE, tone::TEXT_PRIMARY, 2)
            .a11y_label(Role::Heading, title),
    ];
    if let Some(line) = line.filter(|l| !l.is_empty()) {
        rows.push(kit.centred(line, kit::BODY, tone::TEXT_SECONDARY, 5));
    }
    Node::vstack(Align::Center, Some(touch::SPACE_SM), rows)
}

/// "Welchen Server hast du?": the services side by side, and the way for somebody who only knows an address.
fn services(kit: &Kit, s: &SignInShown, room: f32) -> Vec<Node> {
    let count = s.view.services.len().max(1) as f32;
    let width = TILE
        .0
        .min((room - (count - 1.0) * touch::SPACE_MD) / count)
        .max(0.0);
    let tiles = s
        .view
        .services
        .iter()
        .map(|row| {
            let service = row.service;
            let mut lines = vec![marks::service(&kit.icons, service).frame(
                None,
                Some(TILE_MARK),
                Alignment::CENTER,
            )];
            if !marks::says_its_name(service) {
                lines.push(kit.text(
                    &row.name,
                    touch::TEXT_LABEL_ROW_TITLE,
                    tone::TEXT_PRIMARY,
                    1,
                ));
            }
            let body = kit::boxed(
                Node::vstack(Align::Center, Some(touch::SPACE_MD), lines),
                width,
                TILE.1,
            )
            .background(
                Node::rect(color(tone::SURFACE_CONTROL), TILE_CORNER),
                Alignment::CENTER,
            );
            let what = Do::SignIn(SignInDo::Service(Some(service)));
            kit.pressable(body, marks::key(service), &row.name, TILE_CORNER, what)
        })
        .collect();
    vec![
        heading(kit, tr("Welchen Server hast du?"), None),
        Node::hstack(Align::Center, Some(touch::SPACE_MD), tiles).padding(kit::insets(
            touch::SPACE_CARD_GAP,
            0.0,
            0.0,
            0.0,
        )),
        kit.quiet_button(
            "service-none",
            tr("Adresse eingeben"),
            Do::SignIn(SignInDo::Service(None)),
        )
        .padding(kit::insets(touch::SPACE_XL, 0.0, 0.0, 0.0)),
    ]
}

/// "Wo steht dein Server?".
fn address(kit: &Kit, s: &SignInShown, env: &Env, width: f32) -> Vec<Node> {
    let v = &s.view;
    let example = match s.service {
        Some(MusicService::Jellyfin) => tr("jellyfin.beispiel.de"),
        _ => tr("musik.beispiel.de"),
    };
    let label = v.address_label.as_str();
    let field = field(
        kit,
        env,
        Field::Address,
        ("globe", label, example),
        &s.address,
        false,
    );
    let mut rows = vec![
        heading(kit, tr("Wo steht dein Server?"), None),
        field.padding(kit::insets(touch::SPACE_CARD_GAP, 0.0, 0.0, 0.0)),
        advanced(kit, s.advanced.as_ref(), env, width).disabled(v.busy),
    ];
    rows.extend(error(kit, s));
    let word = match (&v.error, v.busy) {
        (_, true) => v.primary_label.as_str(),
        (Some(_), false) => tr("Nochmal"),
        (None, false) => tr("Weiter"),
    };
    let ready = !v.busy && !s.address.text.trim().is_empty();
    rows.push(go(kit, word, ready));
    rows
}

/// "Erweitert": what a service in front of the server asks for, closed until somebody needs it.
fn advanced(kit: &Kit, open: Option<&AdvancedShown>, env: &Env, width: f32) -> Node {
    let word = tr("Erweitert");
    let glyph = if open.is_some() {
        "caret-down"
    } else {
        "caret-right"
    };
    let head = Node::hstack(
        Align::Center,
        Some(touch::SPACE_XS),
        vec![
            kit.text(word, kit::QUIET, tone::TEXT_SECONDARY, 1),
            kit.icon(glyph, CHEVRON, tone::TEXT_SECONDARY),
        ],
    )
    .padding(kit::insets(0.0, touch::SPACE_MD, 0.0, touch::SPACE_MD));
    let head = kit::tall(head, touch::SIZE_CONTROL_HEIGHT, Alignment::CENTER);
    let head = kit
        .pressable(
            head,
            "sign-in-advanced",
            word,
            touch::RADIUS_SMALL,
            Do::SignIn(SignInDo::Advanced),
        )
        .press_style(swiftly_ui::PressStyle::Text);
    let mut rows = vec![head];
    if let Some(open) = open {
        rows.push(kit.centred(
            tr(
                "Nur nötig, wenn vor deinem Server noch ein Dienst sitzt, etwa Cloudflare Access, Authelia oder Pangolin. Swiftly schickt die Header nur an diese Adresse.",
            ),
            kit::QUIET,
            tone::TEXT_TERTIARY,
            4,
        ));
        rows.extend(open.names.iter().map(|name| kept_header(kit, name, width)));
        let half = (width - touch::SPACE_SM) / 2.0;
        let name = field(
            kit,
            env,
            Field::HeaderName,
            ("", tr("Header-Name"), tr("Name")),
            &open.name,
            false,
        );
        let value = field(
            kit,
            env,
            Field::HeaderValue,
            ("", tr("Header-Wert"), tr("Wert")),
            &open.value,
            true,
        );
        rows.push(Node::hstack(
            Align::Center,
            Some(touch::SPACE_SM),
            vec![
                name.frame(Some(half), None, Alignment::CENTER),
                value.frame(Some(half), None, Alignment::CENTER),
            ],
        ));
        if open.locked {
            let line = tr("Den setzt Swiftly selbst.");
            rows.push(
                kit.text(line, kit::QUIET, look_glow::warning(), 2)
                    .a11y_label(Role::Status, line),
            );
        }
        rows.push(
            kit.quiet_button_with(
                "sign-in-header-add",
                "plus",
                tr("Header hinzufügen"),
                Do::SignIn(SignInDo::AddHeader),
            )
            .disabled(!open.ready),
        );
    }
    Node::vstack(Align::Center, Some(touch::SPACE_SM), rows).padding(kit::insets(
        touch::SPACE_SM,
        0.0,
        0.0,
        0.0,
    ))
}

/// A header that goes along: its name, dots for its value, and the cross that takes it out.
fn kept_header(kit: &Kit, name: &str, width: f32) -> Node {
    let label = tr("Header entfernen");
    let cross = kit::boxed(
        kit.icon("x", CROSS, tone::TEXT_TERTIARY),
        HEADER_ROW,
        HEADER_ROW,
    );
    let cross = kit
        .pressable(
            cross,
            &format!("sign-in-header-drop:{name}"),
            label,
            touch::RADIUS_SMALL,
            Do::SignIn(SignInDo::DropHeader(name.to_owned())),
        )
        .tooltip(label);
    Node::hstack(
        Align::Center,
        Some(touch::SPACE_SM),
        vec![
            kit::wide(
                kit.text(name, kit::BODY, tone::TEXT_PRIMARY, 1),
                Alignment::LEADING,
            ),
            kit.text(super::settings::DOTS, kit::BODY, tone::TEXT_SECONDARY, 1),
            cross,
        ],
    )
    .frame(Some(width), Some(HEADER_ROW), Alignment::CENTER)
}

/// "Wer hört?": the people of the server, and "Andere Person" for a name of one's own.
fn people(kit: &Kit, s: &SignInShown) -> Vec<Node> {
    let v = &s.view;
    let title = match &v.people_title {
        Some(title) if !s.known => title.as_str(),
        _ => tr("Wer kommt dazu?"),
    };
    let named = |face: Node, name: &str, ink| {
        let name = kit.centred(name, kit::BODY, ink, 2);
        Node::vstack(Align::Center, Some(touch::SPACE_SM), vec![face, name]).frame(
            Some(FACE + touch::SPACE_MD),
            None,
            Alignment::TOP,
        )
    };
    let mut tiles: Vec<Node> = v
        .people
        .iter()
        .map(|p| {
            let picture = face(kit, &p.name, p.image_url.as_deref(), FACE);
            let what = Do::SignIn(SignInDo::Person(p.id.clone()));
            let key = format!("person:{}", p.id);
            let tile = named(picture, &p.name, tone::TEXT_PRIMARY);
            kit.pressable(tile, &key, &p.name, touch::RADIUS_CARD, what)
        })
        .collect();
    let other = tr("Andere Person");
    let plus = kit::boxed(kit.icon("plus", PLUS, tone::TEXT_SECONDARY), FACE, FACE).background(
        Node::rect(swiftly_render::Color::CLEAR, FACE / 2.0).paint(Paint::Stroke {
            color: color(tone::BORDER_HAIRLINE),
            width: PLUS_LINE,
            radius: FACE / 2.0,
        }),
        Alignment::CENTER,
    );
    tiles.push(kit.pressable(
        named(plus, other, tone::TEXT_SECONDARY),
        "person-other",
        other,
        touch::RADIUS_CARD,
        Do::SignIn(SignInDo::SomeoneElse),
    ));
    let mut lines = Vec::new();
    let mut tiles = tiles.into_iter().peekable();
    while tiles.peek().is_some() {
        let line = tiles.by_ref().take(FACES).collect();
        lines.push(Node::hstack(Align::Start, Some(touch::SPACE_LG), line));
    }
    let mut rows = vec![
        heading(kit, title, None),
        Node::vstack(Align::Center, Some(touch::SPACE_BLOCK_GAP), lines).padding(kit::insets(
            touch::SPACE_CARD_GAP,
            0.0,
            0.0,
            0.0,
        )),
    ];
    rows.extend(quick(kit, s, touch::SPACE_XL));
    rows
}

/// Name and password, or only the password of the person that was chosen.
fn credentials(kit: &Kit, s: &SignInShown, env: &Env) -> Vec<Node> {
    let v = &s.view;
    let alone = s.page == Page::Password;
    let mut rows = Vec::new();
    if let Some(who) = s.again.as_ref().filter(|_| alone) {
        let line = format!("{} \u{00B7} {}", who.name, who.server);
        rows.push(heading(kit, tr("Melde dich neu an"), Some(&line)));
    } else if alone {
        rows.push(heading(
            kit,
            v.chosen_name.as_deref().unwrap_or_default(),
            None,
        ));
    } else {
        let title = v.server_name.as_deref().unwrap_or(&v.title);
        rows.push(heading(kit, title, Some(&v.subtitle)));
        let label = v.name_label.as_str();
        rows.push(
            field(
                kit,
                env,
                Field::Name,
                ("circle-user", label, label),
                &s.name,
                false,
            )
            .padding(kit::insets(touch::SPACE_CARD_GAP, 0.0, 0.0, 0.0)),
        );
    }
    let label = v.password_label.as_str();
    let gap = if alone {
        touch::SPACE_XL
    } else {
        touch::SPACE_MD
    };
    rows.push(
        field(
            kit,
            env,
            Field::Password,
            ("lock", label, label),
            &s.password,
            true,
        )
        .padding(kit::insets(gap, 0.0, 0.0, 0.0)),
    );
    rows.extend(error(kit, s));
    rows.extend(quick(kit, s, touch::SPACE_SM));
    let word = if s.busy {
        v.primary_label.as_str()
    } else {
        tr("Anmelden")
    };
    let ready = !s.busy && (alone || !s.name.text.trim().is_empty());
    rows.push(go(kit, word, ready));
    if !alone && !s.known {
        rows.extend(change_address(kit, s));
    }
    if alone && s.again.is_some() {
        rows.push(other_account(kit));
    }
    rows
}

/// What went wrong.
fn error(kit: &Kit, s: &SignInShown) -> Option<Node> {
    s.view.error.as_ref().map(|error| {
        kit.centred(error, kit::QUIET, tone::STATE_ERROR, 4)
            .a11y_label(Role::Status, error.as_str())
            .padding(kit::insets(touch::SPACE_SM, 0.0, 0.0, 0.0))
    })
}

/// The white button of a page.
fn go(kit: &Kit, word: &str, ready: bool) -> Node {
    kit.main_button(
        "sign-in-go",
        None,
        word,
        ready.then_some(Do::SignIn(SignInDo::Go)),
    )
    .padding(kit::insets(touch::SPACE_XL, 0.0, 0.0, 0.0))
}

/// The other way in, where the server offers it.
fn quick(kit: &Kit, s: &SignInShown, gap: f32) -> Option<Node> {
    let label = s.view.quick_connect_label.as_ref()?;
    (!s.view.busy).then(|| {
        kit.link(
            "sign-in-quick",
            label,
            kit::accent(),
            Do::SignIn(SignInDo::QuickConnect),
        )
        .padding(kit::insets(gap, 0.0, 0.0, 0.0))
    })
}

/// Away from the account that ran out (`WideSignInExpired`).
fn other_account(kit: &Kit) -> Node {
    kit.quiet_button(
        "sign-in-other",
        tr("Anderes Konto"),
        Do::SignIn(SignInDo::OtherAccount),
    )
    .padding(kit::insets(touch::SPACE_MD, 0.0, 0.0, 0.0))
}

fn change_address(kit: &Kit, s: &SignInShown) -> Option<Node> {
    let label = s.view.change_address_label.as_ref()?;
    (!s.view.busy).then(|| {
        kit.quiet_button(
            "sign-in-address",
            label,
            Do::SignIn(SignInDo::ChangeAddress),
        )
        .padding(kit::insets(touch::SPACE_MD, 0.0, 0.0, 0.0))
    })
}

/// The round picture of a person, the first letter where there is none or it does not come.
pub(crate) fn face(kit: &Kit, name: &str, address: Option<&str>, side: f32) -> Node {
    let letter = || {
        let initial: String = name
            .trim()
            .chars()
            .next()
            .map(|c| c.to_uppercase().collect())
            .unwrap_or_default();
        let style = kit::sized(touch::TEXT_TITLE_LARGE, (side * 0.42).round(), 600);
        kit::boxed(
            kit.text(&initial, style, tone::TEXT_SECONDARY, 1),
            side,
            side,
        )
    };
    let hub = kit.hub.borrow().clone();
    let picture = match (hub, address) {
        (Some(hub), Some(address)) => {
            let image = avatar_ref(address);
            let slot = hub.slot(Some(&image), side, side, Priority::Visible);
            avatar_for_slot(slot, side, letter)
        }
        _ => letter(),
    };
    picture
        .frame(Some(side), Some(side), Alignment::CENTER)
        .background(
            Node::rect(color(tone::SURFACE_RAISED), side / 2.0),
            Alignment::CENTER,
        )
}

/// The Quick Connect step: what to do, the code, how long it is good for, and the ways on.
fn code(kit: &Kit, quick: &vm::QuickConnectView, last: &str) -> Vec<Node> {
    let mut rows = vec![
        kit.centred(&quick.title, touch::TEXT_TITLE_LARGE, tone::TEXT_PRIMARY, 2)
            .a11y_label(Role::Heading, quick.title.as_str()),
    ];
    // A code that ran out needs no reason: its heading says it.
    let line = match &quick.error {
        Some(_) if quick.expired => None,
        Some(error) => Some(error),
        None => Some(&quick.hint),
    };
    if let Some(line) = line {
        rows.push(
            kit.centred(line, kit::BODY, tone::TEXT_SECONDARY, 4)
                .padding(kit::insets(touch::SPACE_SM, 0.0, 0.0, 0.0)),
        );
    }
    let over = quick.error.is_some();
    if !over || !last.is_empty() {
        rows.push(
            cells(kit, last)
                .opacity(if over { OVER } else { 1.0 }, kit::STILL)
                .padding(kit::insets(touch::SPACE_XL, 0.0, 0.0, 0.0)),
        );
    }
    if let Some(wait) = &quick.wait_line {
        rows.push(
            kit.figures(wait, kit::QUIET, tone::TEXT_SECONDARY)
                .padding(kit::insets(touch::SPACE_LG, 0.0, 0.0, 0.0)),
        );
    }
    if quick.code.is_some() {
        rows.push(
            kit.quiet_button(
                "sign-in-copy",
                tr("Code kopieren"),
                Do::SignIn(SignInDo::CopyCode),
            )
            .padding(kit::insets(touch::SPACE_SM, 0.0, 0.0, 0.0)),
        );
    }
    if let Some(label) = &quick.new_code_label {
        rows.push(
            kit.main_button(
                "sign-in-new-code",
                None,
                label,
                Some(Do::SignIn(SignInDo::QuickConnect)),
            )
            .padding(kit::insets(touch::SPACE_XL, 0.0, 0.0, 0.0)),
        );
    }
    rows.push(kit.quiet_button(
        "sign-in-password",
        &quick.password_label,
        Do::SignIn(SignInDo::NameAndPassword),
    ));
    rows
}

/// The code in single cells, empty while it is on its way.
fn cells(kit: &Kit, code: &str) -> Node {
    let figures: Vec<char> = code.chars().collect();
    let count = CELLS.max(figures.len());
    let mut row = Vec::new();
    for i in 0..count {
        if i == count / 2 {
            row.push(Node::fixed(HALVES, 1.0));
        }
        let figure = figures.get(i).map(char::to_string).unwrap_or_default();
        let style = kit::sized(touch::TEXT_TITLE_LARGE, FIGURE, 700);
        row.push(
            kit::boxed(
                kit.figures(&figure, style, tone::TEXT_PRIMARY),
                CELL.0,
                CELL.1,
            )
            .background(
                Node::rect(color(tone::SURFACE_CONTROL), touch::RADIUS_SMALL),
                Alignment::CENTER,
            ),
        );
    }
    let spoken: Vec<String> = figures.iter().map(char::to_string).collect();
    Node::hstack(Align::Center, Some(touch::SPACE_SM), row)
        .a11y_label(Role::Text, spoken.join(" "))
        .key("sign-in-code")
}

/// A field of a form: its glyph (empty: none), its name for a screen reader, and what it says while it is empty.
pub(crate) fn field(
    kit: &Kit,
    env: &Env,
    field: Field,
    (glyph, label, hint): (&str, &str, &str),
    shown: &FieldShown,
    secret: bool,
) -> Node {
    use swiftly_desktop::forms;
    let _ = kit.on(field.key(), Do::Field(field));
    // The eye only while there is something to show, as in the Mac's field.
    let eye = (field == Field::Password && !shown.text.is_empty()).then(|| eye(kit, shown.bare));
    let role = if secret {
        Role::PasswordField
    } else {
        Role::TextField
    };
    forms::input_with(
        &kit.cx,
        &kit.icons,
        &forms::fm(env),
        field.key(),
        glyph,
        hint,
        &shown.text,
        secret && !shown.bare,
        shown.edit.is_some(),
        shown.edit.as_ref(),
        eye,
    )
    .cursor(swiftly_ui::Cursor::Text)
    .a11y_label(role, label)
}

/// Shows and hides the typed password.
fn eye(kit: &Kit, bare: bool) -> Node {
    const SIDE: f32 = 32.0;
    let (glyph, label) = if bare {
        ("eye-slash", tr("Passwort verbergen"))
    } else {
        ("eye", tr("Passwort zeigen"))
    };
    kit::boxed(kit.icon(glyph, 15.0, tone::TEXT_PRIMARY), SIDE, SIDE)
        .hover_surface(kit::white(0.08), SIDE / 2.0)
        .on_tap(kit.on("sign-in-eye", Do::Eye))
        .tooltip(label)
        .a11y_label(Role::Button, label)
        .key("sign-in-eye")
}
