//! "Swiftly unterstützen": a window over the app with the looks to leaf through at the left and the code for the phone at the
//! right (`SwiftlySupportPage`), the cinema ticket once the phone agreed, and the hint on Start. The parts are `swiftly_ui::support`, shared with the Player.

use std::rc::Rc;

use swiftly_design::tokens_generated::{color as tone, touch};
use swiftly_desktop::share_link::{ConnectState, ConnectStep, qr_rows};
use swiftly_l10n::{Arg, t_args, tr};
use swiftly_layout::{Align, Alignment, Axis, Size};
use swiftly_render::{Color, LinearGradient};
use swiftly_support::Look;
use swiftly_ui::a11y::{A11yNode, Role};
use swiftly_ui::components::{color, focus_id};
use swiftly_ui::support::{self as parts, FanPlace, WheelLook};
use swiftly_ui::support_ticket::{self as ticket, Stage};
use swiftly_ui::window_rows::{self as win, metric as rule};
use swiftly_ui::{Env, Motion, Node, Paint, ScopeSpec, corner, feel};

use super::kit::{self, Kit};
use super::{Do, marks};
use crate::metric::{self, Layout};

/// `SwiftlySupportPageMetric.window`; with less room it is one narrow column, at most this large.
const SIZE: Size = Size { w: 860.0, h: 530.0 };
const COLUMN: Size = Size { w: 430.0, h: 760.0 };
/// The icon in the middle of the wheel, and in a low window.
const ICON: (f32, f32) = (148.0, 104.0);
/// Below this height the app window is low.
const LOW: f32 = 720.0;
/// The height of the light behind the wheel.
const LIGHT: f32 = 420.0;
/// The white square of the QR code, and its quiet edge.
const PLACE: f32 = 212.0;
const QUIET: f32 = 16.0;
/// From this page width on the hint is one line (`MusicSupportHint.lineWidth`).
const HINT_LINE: f32 = 700.0;

/// Title, sentence, the name of a look, the code.
const TITLE: (f32, u16) = (26.0, 700);
const BODY: (f32, u16) = (15.0, 400);
const NAME: (f32, u16) = (17.0, 600);
const CODE: (f32, u16) = (26.0, 600);
/// Why a support ended.
const ENDED: (f32, u16) = (13.0, 400);
/// The words of the thank-you page rise by this much, and what the column needs below the ticket.
const RISE: f32 = 18.0;
const BELOW: f32 = 24.0 + 90.0 + 34.0 + 108.0 + 24.0;

/// The window itself, and the drag on its wheel.
pub(crate) const PAGE: &str = "support-page";
pub(crate) const PAN: &str = "support-pan";
/// The hand on the ticket: a click turns it, a pull tilts it.
pub(crate) const TURN: &str = "support-turn";
pub(crate) const TILT: &str = "support-tilt";
/// The pointer on the hint.
pub(crate) const HOVER: &str = "support-hint-hover";
const CLOSE: &str = "support-close";

/// What a click asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SupportDo {
    Open,
    Close,
    /// Brings this look to the middle.
    Leaf(usize),
    /// "Look ausprobieren".
    Try,
    /// "Neuen Code holen".
    Again,
    /// The ticket turns into the next look.
    Turn,
    /// "Zeig mir meine Startseite".
    Home,
    CloseHint,
}

/// The open window.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct SupportShown {
    pub looks: Vec<Look>,
    /// Where the wheel stands, between the icons too, and how far it has opened.
    pub place: f32,
    pub spread: f32,
    pub connect: ConnectState,
    /// The support has just come.
    pub thanks: Option<Thanks>,
}

/// The thank-you page: whose it is, and what it is rebuilt for. The ticket moves by itself.
#[derive(Clone)]
pub(crate) struct Thanks {
    pub name: String,
    pub stage: Rc<Stage>,
    pub light: Color,
    /// How far the words and the buttons have come.
    pub arrival: (f32, f32),
}

impl PartialEq for Thanks {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.stage, &other.stage)
            && self.light == other.light
            && self.arrival == other.arrival
            && self.name == other.name
    }
}

impl std::fmt::Debug for Thanks {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Thanks")
            .field("light", &self.light)
            .field("arrival", &self.arrival)
            .finish_non_exhaustive()
    }
}

/// The hint on Start.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct HintShown {
    /// The pile of icons has opened.
    pub dealt: bool,
    /// The pointer rests on the card.
    pub open: bool,
}

/// The side of an icon in the fan of a row.
pub(crate) fn fan_side() -> f32 {
    FanPlace::Centred.icon()
}

/// The hint, under "Weiterhören".
pub(crate) fn hint(kit: &Kit, h: HintShown, lay: &Layout) -> Node {
    const OPEN: &str = "support-hint";
    const PUT_AWAY: &str = "support-hint-close";
    let wide = lay.inner() >= HINT_LINE;
    let place = FanPlace::Edge {
        wide,
        dealt: h.dealt,
        open: h.open,
    };
    let _ = kit.on(OPEN, Do::Support(SupportDo::Open));
    let _ = kit.on(PUT_AWAY, Do::Support(SupportDo::CloseHint));
    parts::hint(
        &kit.cx,
        &kit.icons,
        &parts::Hint {
            title: tr("Swiftly unterstützen"),
            text: tr(
                "Swiftly ist kostenlos. Wenn es dir gefällt, kannst du es freiwillig unterstützen.",
            ),
            button: tr("Unterstützen"),
            icons: &marks::fan(&kit.icons, place.icon()),
            close: tr("Ausblenden"),
            wide,
            dealt: h.dealt,
            open: h.open,
            open_key: OPEN,
            close_key: PUT_AWAY,
            hover_key: HOVER,
        },
    )
    .padding(kit::insets(
        0.0,
        metric::MARGIN,
        metric::RAIL_GAP,
        metric::MARGIN,
    ))
}

/// Whether an app of this size leaves the window its room.
fn is_window(app: Size) -> bool {
    app.w >= SIZE.w + rule::CLEARANCE && app.h >= SIZE.h + rule::CLEARANCE
}

fn size(app: Size) -> Size {
    if is_window(app) {
        return SIZE;
    }
    Size {
        w: COLUMN.w.min(app.w - rule::MARGIN).max(1.0),
        h: COLUMN.h.min(app.h - rule::MARGIN).max(1.0),
    }
}

/// The side of the icon in the middle of the wheel in an app of this size.
pub(crate) fn icon_side(app: Size) -> f32 {
    if is_window(app) || app.h >= LOW {
        ICON.0
    } else {
        ICON.1
    }
}

fn style((size, weight): (f32, u16)) -> swiftly_design::TextStyle {
    kit::sized(touch::TEXT_BODY_DEFAULT, size, weight)
}

/// The window over the dimmed app.
pub(crate) fn window(kit: &Kit, s: &SupportShown, env: &Env) -> Node {
    let app = env.size;
    let size = size(app);
    let looks: Vec<WheelLook> = (s.looks.iter())
        .filter_map(|l| {
            Some(WheelLook {
                icon: marks::look_image(&kit.icons, l, ICON.0)?,
                name: tr(l.name_key).to_owned(),
                tone: marks::paint(l.glow_color),
                tint: marks::paint(l.glow_tint().unwrap_or(l.glow_color)),
            })
        })
        .collect();
    let span = if is_window(app) { 0.5 } else { 1.0 };
    let light = (size.w, LIGHT.min(size.h));
    let light = parts::look_light(&looks, s.place, span, light, kit::ground())
        .opacity(if s.thanks.is_some() { 0.0 } else { 1.0 }, parts::turn())
        .key("support-light");
    let body = match &s.thanks {
        Some(t) => thanks(kit, t, app)
            .appear_from(1.0, 0.0)
            .opacity(1.0, parts::turn())
            .exit_to(1.0, 0.0)
            .key("support-thanks"),
        None => offer(kit, s, &looks, env)
            .exit_to(0.985, 0.0)
            .opacity(1.0, parts::turn())
            .key("support-offer"),
    };
    let _ = kit.on(CLOSE, Do::Support(SupportDo::Close));
    let ground = Node::rect(kit::ground(), 0.0)
        .on_tap_silent(kit.on("support-ground", Do::Hold))
        .a11y_hidden();
    let page = Node::zstack(Alignment::TOP_LEADING, vec![light, body])
        .overlay(
            win::close_disc(&kit.icons, CLOSE, tr("Schließen")),
            Alignment::TOP_TRAILING,
        )
        .frame(Some(size.w), Some(size.h), Alignment::TOP_LEADING)
        .background(ground, Alignment::CENTER)
        .clipped_rounded(corner::AREA)
        .a11y(A11yNode::new(
            PAGE,
            Role::Dialog,
            tr("Swiftly unterstützen"),
        ))
        .scaled(1.0, feel::menu())
        .appear_from(rule::ENTER_SCALE, 0.0)
        .exit_to(1.0, 0.0)
        .key(PAGE);
    let shade = Node::rect(Color::new(0.0, 0.0, 0.0, rule::SCRIM), 0.0)
        .frame(Some(app.w), Some(app.h), Alignment::CENTER)
        .cursor(swiftly_ui::Cursor::Arrow)
        .on_tap_silent(kit.on("support-beside", Do::Support(SupportDo::Close)))
        .a11y_hidden()
        .reveal_as("support-shade");
    let (x, y) = ((app.w - size.w) / 2.0, (app.h - size.h) / 2.0);
    Node::zstack(Alignment::TOP_LEADING, vec![shade, kit::at(page, x, y)])
        .focus_scope(ScopeSpec::trap(focus_id("support")))
        .key("support")
}

/// The looks and the code side by side, one below the other in a small app.
fn offer(kit: &Kit, s: &SupportShown, looks: &[WheelLook], env: &Env) -> Node {
    let app = env.size;
    let size = size(app);
    if is_window(app) {
        let half = size.w / 2.0;
        let line = Node::rect(kit::white(rule::LINE), 0.0)
            .frame(Some(1.0), Some(size.h), Alignment::CENTER)
            .a11y_hidden();
        let code = choice(kit, s, env.scale).padding(kit::insets(56.0, 32.0, 32.0, 32.0));
        Node::hstack(
            Align::Start,
            Some(0.0),
            vec![
                hero(kit, s, looks, half, icon_side(app))
                    .frame(Some(half), Some(size.h), Alignment::CENTER)
                    .clipped()
                    .overlay(line, Alignment::TRAILING),
                Node::scroll(Axis::Vertical, None, code)
                    .key("support-scroll")
                    .frame(Some(half), Some(size.h), Alignment::TOP_LEADING),
            ],
        )
    } else {
        let column = Node::vstack(
            Align::Center,
            Some(touch::SPACE_XL),
            vec![
                hero(kit, s, looks, size.w, icon_side(app)),
                choice(kit, s, env.scale).padding(kit::insets(0.0, 20.0, 0.0, 20.0)),
            ],
        );
        Node::scroll(
            Axis::Vertical,
            None,
            column.padding(kit::insets(36.0, 0.0, 20.0, 0.0)),
        )
        .key("support-scroll")
        .frame(Some(size.w), Some(size.h), Alignment::TOP)
    }
}

/// The looks: the wheel, the name of the one in the middle, "Look ausprobieren".
fn hero(kit: &Kit, s: &SupportShown, looks: &[WheelLook], width: f32, side: f32) -> Node {
    for i in 0..looks.len() {
        let _ = kit.on(
            &format!("support-look:{i}"),
            Do::Support(SupportDo::Leaf(i)),
        );
    }
    let last = looks.len().saturating_sub(1);
    let chosen = (s.place.round().max(0.0) as usize).min(last);
    let name = looks.get(chosen).map_or("", |l| l.name.as_str());
    Node::vstack(
        Align::Center,
        Some(touch::SPACE_MD),
        vec![
            parts::look_wheel(
                looks,
                (s.place, s.spread),
                side,
                width,
                tr("Look"),
                ("support-wheel", PAN, "support-look:"),
            ),
            kit.centred(name, style(NAME), tone::TEXT_PRIMARY, 1)
                .a11y_hidden(),
            button(kit, "support-try", tr("Look ausprobieren"), SupportDo::Try),
        ],
    )
}

fn button(kit: &Kit, key: &str, label: &str, what: SupportDo) -> Node {
    let _ = kit.on(key, Do::Support(what));
    win::button(&kit.cx, &kit.icons, key, label, None, None, true)
}

/// The way to support: what to do, and the code.
fn choice(kit: &Kit, s: &SupportShown, scale: f32) -> Node {
    let title = tr("Hilf Swiftly zu wachsen");
    let text = tr("Scann den Code mit dem Handy.");
    let middle = |n: Node| kit::wide(n, Alignment::CENTER);
    let mut column = vec![
        middle(kit.centred(title, style(TITLE), tone::TEXT_PRIMARY, 2))
            .a11y_label(Role::Heading, title),
        middle(kit.centred(text, style(BODY), tone::TEXT_SECONDARY, 4))
            .padding(kit::insets(6.0, 0.0, 0.0, 0.0)),
    ];
    if let Some(ended) = &s.connect.ended {
        let why = kit.centred(ended, style(ENDED), tone::TEXT_SECONDARY, 3);
        column.push(middle(why).padding(kit::insets(12.0, 0.0, 0.0, 0.0)));
    }
    column
        .push(middle(code(kit, &s.connect.step, scale)).padding(kit::insets(22.0, 0.0, 0.0, 0.0)));
    Node::vstack(Align::Center, Some(0.0), column)
}

/// The largest style in which `text` stands in two lines of `width`, down to half (`minimumScaleFactor(0.5)`).
fn title_style(kit: &Kit, text: &str, width: f32) -> swiftly_design::TextStyle {
    let (size, weight, tracking) = ticket::TITLE;
    let at = |size: f32| {
        let mut st = style((size, weight));
        st.tracking = tracking * size / ticket::TITLE.0;
        st
    };
    (0..10)
        .map(|i| at(size - 2.0 * i as f32))
        .find(|st| {
            let st = swiftly_text::TextStyle::from(*st);
            let mut fonts = kit.cx.text.borrow_mut();
            let l = fonts.layout(text, &st, Some(width), None, swiftly_text::Align::Start);
            l.line_count() <= 2 && l.width() <= width
        })
        .unwrap_or_else(|| at(size / 2.0))
}

/// The cinema ticket with the name of the person, the words and the buttons: beside it in the window, below it in the column.
fn thanks(kit: &Kit, t: &Thanks, app: Size) -> Node {
    let (window, size) = (is_window(app), size(app));
    let title = if t.name.is_empty() {
        tr("Danke").to_owned()
    } else {
        t_args(tr("Danke, %@"), &[Arg::Str(t.name.clone())])
    };
    let half = size.w / 2.0;
    let width = if window { half - 32.0 } else { size.w - 40.0 };
    let (side, align) = if window {
        (Align::Start, swiftly_text::Align::Start)
    } else {
        (Align::Center, swiftly_text::Align::Center)
    };
    let words = |s: &str, st, c| kit.text_in(s, st, color(c), 3, false, align);
    // Rises into place once the ticket stands.
    let arrived = |n: Node, there: f32| {
        n.opacity(there, Motion::Instant)
            .offset(0.0, (1.0 - there) * RISE, Motion::Instant)
    };
    let text = tr("Looks und Icons gehören jetzt dir.");
    let said = Node::vstack(
        side,
        Some(6.0),
        vec![
            words(&title, title_style(kit, &title, width), tone::TEXT_PRIMARY)
                .a11y_label(Role::Heading, title.as_str()),
            words(
                text,
                style((ticket::TEXT.0, ticket::TEXT.1)),
                tone::TEXT_SECONDARY,
            ),
        ],
    )
    .frame(
        Some(width),
        None,
        if window {
            Alignment::LEADING
        } else {
            Alignment::CENTER
        },
    );
    let button = |key, label, first, what| {
        kit.window_button(key, label, first, Some(Do::Support(what)), width)
    };
    let home = tr("Zeig mir meine Startseite");
    let buttons = Node::vstack(
        Align::Center,
        Some(touch::SPACE_SM),
        vec![
            button("support-home", home, true, SupportDo::Home),
            button("support-done", tr("Fertig"), false, SupportDo::Close),
        ],
    );
    let (said, buttons) = (arrived(said, t.arrival.0), arrived(buttons, t.arrival.1));
    let _ = kit.on(TURN, Do::Support(SupportDo::Turn));
    let stage = |w: f32, h: f32| ticket::stage(&kit.cx, &t.stage, (w, h), TURN, TILT).key(TURN);
    let page = if window {
        let words = Node::vstack(Align::Start, Some(32.0), vec![said, buttons]);
        Node::hstack(
            Align::Center,
            Some(0.0),
            vec![
                stage(half, size.h),
                words.frame(Some(half), Some(size.h), Alignment::LEADING),
            ],
        )
    } else {
        // Words, buttons and the air around them; the ticket takes what is left.
        Node::vstack(
            Align::Center,
            Some(0.0),
            vec![
                stage(size.w, (size.h - BELOW).max(160.0)),
                said.padding(kit::insets(24.0, 20.0, 34.0, 20.0)),
                buttons,
            ],
        )
    };
    let light = ticket::light(t.light, (size.w, size.h));
    Node::zstack(Alignment::TOP_LEADING, vec![light, page]).frame(
        Some(size.w),
        Some(size.h),
        Alignment::TOP,
    )
}

/// The code to scan and the same in letters. The place keeps its size, so nothing jumps.
fn code(kit: &Kit, step: &ConnectStep, scale: f32) -> Node {
    let nothing = || {
        kit.centred(" ", style(CODE), tone::TEXT_PRIMARY, 1)
            .a11y_hidden()
    };
    let (place, letters) = match step {
        ConnectStep::Showing { code, link, .. } => {
            let half = code.chars().count() / 2;
            let (a, b): (String, String) = (
                code.chars().take(half).collect(),
                code.chars().skip(half).collect(),
            );
            // A screen reader says the letters one by one.
            let spelled: Vec<String> = code.chars().map(String::from).collect();
            let letters = kit
                .centred(&format!("{a} {b}"), style(CODE), tone::TEXT_PRIMARY, 1)
                .a11y_label(Role::Text, spelled.join(" "))
                .key("support-code");
            (
                qr_card(link, scale).unwrap_or_else(|| Node::fixed(PLACE, PLACE)),
                letters,
            )
        }
        ConnectStep::Failed(why) => {
            let why = kit.centred(why, style(BODY), tone::TEXT_SECONDARY, 5);
            let again = button(
                kit,
                "support-again",
                tr("Neuen Code holen"),
                SupportDo::Again,
            );
            let both = Node::vstack(Align::Center, Some(touch::SPACE_MD), vec![why, again]);
            (both, nothing())
        }
        ConnectStep::Closed | ConnectStep::Opening | ConnectStep::Done => (
            Node::rect(kit::white(rule::LINE), corner::AREA)
                .a11y_label(Role::Status, tr("Code wird geholt")),
            nothing(),
        ),
    };
    let place = place.frame(Some(PLACE), Some(PLACE), Alignment::CENTER);
    Node::vstack(Align::Center, Some(touch::SPACE_LG), vec![place, letters])
}

/// The modules of the QR code for `link`, each a square of `module` points: one node, whose cells reach under their neighbour, so
/// no seam shows between two dark ones wherever the page stands (`Paint::Cells`). The light ones are cells too for that reason.
fn qr_modules(link: &str, module: f32) -> Option<Node> {
    let rows = qr_rows(link)?;
    let side = rows.len() as f32 * module;
    let mut cells = Vec::new();
    for (y, runs) in rows.iter().enumerate() {
        let mut x = 0;
        for (i, n) in runs.iter().enumerate().filter(|(_, n)| **n > 0) {
            let ink = if i % 2 == 0 {
                Color::WHITE
            } else {
                color(tone::SURFACE_BASE)
            };
            let at = [x as f32, y as f32, *n as f32, 1.0].map(|v| v * module);
            cells.push((at, LinearGradient::horizontal(ink, ink)));
            x += n;
        }
    }
    let code = Node::flexible().paint(Paint::Cells(cells.into()));
    Some(code.frame(Some(side), Some(side), Alignment::CENTER))
}

/// Dark on light, as every camera expects it. A module is a whole number of the screen's pixels, so all are the same size.
fn qr_card(link: &str, scale: f32) -> Option<Node> {
    let count = qr_rows(link)?.len().max(1) as f32;
    let module = (((PLACE - 2.0 * QUIET) * scale / count).floor() / scale).max(1.0);
    Some(
        qr_modules(link, module)?
            .frame(Some(PLACE), Some(PLACE), Alignment::CENTER)
            .background(Node::rect(kit::white(1.0), corner::AREA), Alignment::CENTER)
            .a11y_label(Role::Image, tr("QR-Code")),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use swiftly_ui::{Cx, Idiom, Ui};

    /// The finder pattern's dark bar is one dark bar at every scale and wherever the code stands: rows that met inside a pixel
    /// let the white card shine through as thin lines across the whole code.
    #[test]
    fn no_line_runs_through_the_code() {
        for scale in [1.0, 1.25, 1.5, 1.76, 2.0] {
            for down in [0.0, 0.225, 0.3, 0.5] {
                let page = move |_: &(), _: &Env, _: &Cx| {
                    let code = qr_modules("https://swiftlyplayer.com/t/music#ABCDEFGH", 6.0);
                    code.unwrap_or_else(|| Node::fixed(1.0, 1.0))
                        .padding(kit::insets(4.0 + down, 4.0 + down, 0.0, 0.0))
                        .background(Node::rect(Color::WHITE, 0.0), Alignment::CENTER)
                };
                let env = Env::new(Size::new(200.0, 200.0), scale, Idiom::Desktop);
                let mut u = Ui::new(page, (), env, Cx::deterministic());
                let list = u.frame(0.0);
                let img = u.render(&list, Color::WHITE);
                let px = |v: f32| ((4.0 + down + v) * scale) as usize;
                for v in px(1.0)..px(41.0) {
                    let (side, top) = (img.pixel(px(3.0), v), img.pixel(v, px(3.0)));
                    assert!(
                        side[0] < 40 && top[0] < 40,
                        "a light line at {v} px, scale {scale}, {down} down: {side:?} {top:?}"
                    );
                }
                assert_eq!(img.pixel(px(9.0), px(9.0))[0], 255, "light stays light");
            }
        }
    }
}
