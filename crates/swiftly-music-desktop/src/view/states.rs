//! What a page shows while it loads and when it has nothing.

use swiftly_design::tokens_generated::{color as tone, touch};
use swiftly_layout::{Align, Alignment, EdgeInsets};
use swiftly_music::offline::DownloadState;
use swiftly_music_vm as vm;
use swiftly_ui::components::color;
use swiftly_ui::{Node, Paint};

use super::Do;
use super::kit::{self, Kit};
use crate::metric::{self, Layout};
use crate::nav::Route;

/// Where the words of a page that has nothing to show begin, as a share of the window (`WideStatus.page`), and those of a list
/// under a head; the room over their disc comes on top.
const SHARE: f32 = 0.36;
const LIST_SHARE: f32 = 0.28;
const OVER_DISC: f32 = 21.0;
const DISC: f32 = 64.0;
const GLYPH: f32 = 28.0;
/// How far under its place a notice comes from.
const NOTICE_RISE: f32 = 6.0;
/// The cross of a card.
const CROSS: f32 = 12.0;
/// The widest text of a status; two buttons share it.
const WIDTH: f32 = 420.0;

/// How much of the quiet text's colour the ring's track has.
const TRACK: f32 = 0.5;

/// A quiet surface that stands for something that loads.
pub(crate) fn shape(w: f32, h: f32, radius: f32) -> Node {
    Node::fixed(w, h).paint(Paint::Fill {
        color: color(tone::SURFACE_CONTROL),
        radius,
    })
}

/// A ring that is closed as far as the work is done; a short piece of it while nothing is known yet.
pub(crate) fn ring(side: f32, share: f32) -> Node {
    let width = (side / 11.0).max(1.5);
    let quiet = color(tone::TEXT_TERTIARY);
    let arc = |color, to| Paint::Arc {
        color,
        width,
        from: 0.0,
        to,
    };
    Node::fixed(side, side)
        .paint(arc(quiet.with_alpha(quiet.a * TRACK), 1.0))
        .paint(arc(color(kit::accent()), share.clamp(0.08, 1.0)))
}

/// How much of a download is there.
pub(crate) fn loaded_share(state: DownloadState) -> f32 {
    match state {
        DownloadState::Loading { done, total } if total > 0 => done as f32 / total as f32,
        DownloadState::Loaded => 1.0,
        _ => 0.0,
    }
}

/// What stands under the last row of a paged list.
pub(crate) fn list_end(kit: &Kit, end: &vm::ListEnd, retry: Do, width: f32) -> Node {
    let body = match end {
        vm::ListEnd::Complete | vm::ListEnd::More => return Node::fixed(width, 1.0),
        vm::ListEnd::Loading => kit
            .ring(tone::TEXT_SECONDARY)
            .a11y_label(swiftly_ui::a11y::Role::Status, swiftly_l10n::tr("Lädt")),
        vm::ListEnd::Failed {
            message,
            retry_label,
        } => Node::vstack(
            Align::Center,
            Some(0.0),
            vec![
                kit.centred(message, kit::BODY, tone::TEXT_SECONDARY, 2),
                kit.quiet_button("list-more-again", retry_label, retry),
            ],
        ),
    };
    body.padding(kit::insets(touch::SPACE_XL, 0.0, touch::SPACE_XL, 0.0))
        .frame(Some(width), None, Alignment::CENTER)
}

/// `rest` under its notices: each fades and rises a little as it comes and goes, and the rest makes room (`Motion.notice`).
/// What comes together with its page is simply there.
pub(crate) fn under_notices<const N: usize>(notices: [Option<Node>; N], rest: Vec<Node>) -> Node {
    let mut rows: Vec<Node> = notices
        .into_iter()
        .enumerate()
        .filter_map(|(i, notice)| {
            let notice = notice?
                .appear_offset(0.0, NOTICE_RISE)
                .exit_offset(0.0, NOTICE_RISE);
            Some(notice.listed(format!("notice:{i}").as_str()))
        })
        .collect();
    rows.push(
        Node::vstack(Align::Start, Some(0.0), rest)
            .glides(swiftly_ui::feel::reveal())
            .key("under-notices"),
    );
    Node::vstack(Align::Start, Some(0.0), rows).key("noticed")
}

/// The server did not answer, but what was stored is still there: one row over the content, with the way to try again.
pub(crate) fn outage(kit: &Kit, text: &str, width: f32, again: Do) -> Node {
    // The row has one line: what is wrong, without the core's question after it.
    let said = text
        .split_once(". ")
        .map_or_else(|| text.to_owned(), |(first, _)| format!("{first}."));
    let label = swiftly_l10n::tr("Erneut versuchen");
    let word = kit
        .text(label, kit::TITLE, kit::accent(), 1)
        .fixed_size(true, true);
    let high = |node| kit::tall(node, touch::SIZE_CONTROL_HEIGHT, Alignment::CENTER);
    let button = if kit.trying.get() {
        // The word keeps its place under the ring.
        let ring = kit.ring_of(kit::RING_SMALL, tone::TEXT_PRIMARY);
        let word = word.opacity(0.0, kit::STILL);
        high(Node::zstack(Alignment::CENTER, vec![word, ring]))
            .a11y_label(swiftly_ui::a11y::Role::Status, swiftly_l10n::tr("Lädt"))
            .key("outage-trying")
    } else {
        kit.pressable(
            high(word),
            "outage-again",
            label,
            touch::RADIUS_SMALL,
            Do::TryAgain(Box::new(again)),
        )
        .press_style(swiftly_ui::PressStyle::Text)
    };
    Node::hstack(
        Align::Center,
        Some(touch::SPACE_MD),
        vec![
            kit.icon("wifi-slash", metric::TOOL_GLYPH, tone::TEXT_SECONDARY),
            kit.text(&said, kit::BODY, tone::TEXT_PRIMARY, 1)
                .layout_priority(1.0),
            Node::rest(),
            button,
        ],
    )
    .padding(kit::insets(0.0, touch::SPACE_LG, 0.0, touch::SPACE_LG))
    .frame(
        Some(width),
        Some(touch::SIZE_CONTROL_HEIGHT),
        Alignment::LEADING,
    )
    .background(
        Node::rect(color(tone::SURFACE_CONTROL), metric::CORNER),
        Alignment::CENTER,
    )
    .padding(kit::insets(0.0, 0.0, touch::SPACE_XL, 0.0))
    .a11y_label(swiftly_ui::a11y::Role::Status, said.as_str())
}

/// The room over the disc of a status that stands `above` under the window's upper edge.
fn drop_from(lay: &Layout, share: f32, above: f32) -> f32 {
    (lay.height * share - above).max(touch::SPACE_XL) + OVER_DISC
}

/// A list under a head that has nothing to show: a glyph on its disc and one line.
/// `gap`: what lies between the head and the list.
pub(crate) fn nothing(
    kit: &Kit,
    lay: &Layout,
    gap: f32,
    (glyph, title): (&str, &str),
    width: f32,
) -> Node {
    let head = metric::head_side(lay.inner()) + gap;
    let above = metric::PAGE_TOP + metric::HEAD_TOP + head;
    let top = drop_from(lay, LIST_SHARE, above);
    kit::wide(
        Node::vstack(Align::Center, Some(0.0), words(kit, glyph, title, None)),
        Alignment::TOP,
    )
    .padding(kit::insets(top, 0.0, 0.0, 0.0))
    .frame(Some(width), None, Alignment::TOP)
}

fn words(kit: &Kit, glyph: &str, title: &str, line: Option<&str>) -> Vec<Node> {
    let disc = kit::boxed(kit.icon(glyph, GLYPH, tone::TEXT_PRIMARY), DISC, DISC).background(
        Node::rect(color(tone::SURFACE_CONTROL), DISC / 2.0),
        Alignment::CENTER,
    );
    let mut rows = vec![
        disc,
        kit.centred(title, touch::TEXT_HEADING_RAIL, tone::TEXT_PRIMARY, 3)
            .padding(kit::insets(touch::SPACE_LG, 0.0, 0.0, 0.0))
            .a11y_label(swiftly_ui::a11y::Role::Status, title),
    ];
    if let Some(line) = line.filter(|l| !l.is_empty()) {
        rows.push(
            kit.centred(line, kit::BODY, tone::TEXT_SECONDARY, 4)
                .padding(kit::insets(touch::SPACE_SM, 0.0, 0.0, 0.0)),
        );
    }
    rows
}

/// The glyph of a page that could not be loaded.
const FAILURE: &str = "wifi-slash";

/// Nothing is stored and nothing can be fetched. The core calls that "Kein Netz" also when only the server is away
/// (`OfflineWords.title`).
pub(crate) fn offline<'a>(kit: &Kit, title: &'a str) -> &'a str {
    if kit.online.get() {
        swiftly_l10n::tr("Server ist abgetaucht")
    } else {
        title
    }
}

/// The sign-in has run out and nothing is stored to show (`WideExpired`).
pub(crate) fn expired(kit: &Kit, lay: &Layout) -> Node {
    sign_in(kit, lay).padding(page_top(lay))
}

/// The room over a status that has the page for itself.
fn page_top(lay: &Layout) -> EdgeInsets {
    let top = metric::PAGE_TOP + drop_from(lay, SHARE, metric::PAGE_TOP);
    kit::insets(top, 0.0, 0.0, 0.0)
}

/// The same over the content that is still there (`SwiftlyNotice` on `WideStartPage`).
pub(crate) fn expired_card(kit: &Kit, width: f32) -> Node {
    let title = swiftly_l10n::tr("Die Anmeldung ist abgelaufen");
    let line = swiftly_l10n::tr("Melde dich neu an.");
    let words = Node::vstack(
        Align::Start,
        Some(touch::SPACE_XS),
        vec![
            kit.text(title, kit::TITLE, tone::TEXT_PRIMARY, 2),
            kit.text(line, touch::TEXT_CAPTION_SMALL, tone::TEXT_TERTIARY, 1),
        ],
    );
    let side = touch::SIZE_CONTROL_HEIGHT;
    let cross = kit.pressable(
        kit::boxed(kit.icon("x", CROSS, tone::TEXT_TERTIARY), side, side),
        "expired-close",
        swiftly_l10n::tr("Schließen"),
        touch::RADIUS_SMALL,
        Do::CloseExpired,
    );
    Node::hstack(
        Align::Center,
        Some(touch::SPACE_SM),
        vec![
            kit::wide(words, Alignment::LEADING).layout_priority(1.0),
            kit.quiet_button(
                "expired-again",
                swiftly_l10n::tr("Neu anmelden"),
                Do::SignInAgain,
            ),
            cross.press_style(swiftly_ui::PressStyle::Text),
        ],
    )
    .padding(kit::insets(
        touch::SPACE_MD,
        touch::SPACE_SM,
        touch::SPACE_MD,
        touch::SPACE_LG,
    ))
    .frame(Some(width), None, Alignment::LEADING)
    .background(
        Node::rect(color(tone::SURFACE_CONTROL), touch::RADIUS_CARD),
        Alignment::CENTER,
    )
    .padding(kit::insets(0.0, 0.0, touch::SPACE_LG, 0.0))
    .a11y_label(swiftly_ui::a11y::Role::Status, title)
}

/// A glyph, one line, a second one where it says what is wrong, and a button. Where the page could not be loaded and there
/// are songs on this computer, a second button leads to them; with an expired sign-in the page says that instead, because
/// trying again cannot help (`WideFailed`).
pub(crate) fn status(
    kit: &Kit,
    lay: &Layout,
    glyph: &str,
    title: &str,
    line: Option<&str>,
    action: Option<(&str, Do)>,
) -> Node {
    said(kit, lay, (glyph, title, line), action).padding(page_top(lay))
}

/// [`status`] on a page whose title stays: the status begins `above` under the window's upper edge.
pub(crate) fn inside(
    kit: &Kit,
    lay: &Layout,
    above: f32,
    what: (&str, &str, Option<&str>),
    action: Option<(&str, Do)>,
) -> Node {
    let top = drop_from(lay, SHARE, above);
    said(kit, lay, what, action).padding(kit::insets(top, 0.0, 0.0, 0.0))
}

/// What could not be loaded says how to go on; everything else just what it is.
fn said(
    kit: &Kit,
    lay: &Layout,
    what: (&str, &str, Option<&str>),
    action: Option<(&str, Do)>,
) -> Node {
    let failed = what.0 == FAILURE;
    if failed && kit.expired.get() {
        return sign_in(kit, lay);
    }
    placed(kit, lay, what, action, failed && kit.stored.get())
}

/// The way back in, and to what is on this computer.
fn sign_in(kit: &Kit, lay: &Layout) -> Node {
    let title = swiftly_l10n::tr("Die Anmeldung ist abgelaufen");
    let action = Some((swiftly_l10n::tr("Neu anmelden"), Do::SignInAgain));
    placed(kit, lay, ("user", title, None), action, kit.stored.get())
}

/// The words of a status in the middle of the page, its buttons beside each other; `stored`: with the way to the songs on
/// this computer.
fn placed(
    kit: &Kit,
    lay: &Layout,
    (glyph, title, line): (&str, &str, Option<&str>),
    action: Option<(&str, Do)>,
    stored: bool,
) -> Node {
    let mut rows = words(kit, glyph, title, line);
    let width = WIDTH.min(lay.inner());
    let mut buttons = Vec::new();
    if let Some((label, what)) = action {
        buttons.push(kit.main_button("status-action", None, label, Some(what)));
    }
    if stored {
        let way = Some(Do::Open(Route::Downloaded));
        let label = swiftly_l10n::tr("Geladene Musik");
        buttons.push(kit.second_button("status-stored", label, way));
    }
    if !buttons.is_empty() {
        let each = (width - touch::SPACE_MD) / 2.0;
        let buttons = buttons
            .into_iter()
            .map(|b| b.frame(Some(each), None, Alignment::CENTER))
            .collect();
        rows.push(
            Node::hstack(Align::Center, Some(touch::SPACE_MD), buttons).padding(kit::insets(
                touch::SPACE_XL,
                0.0,
                0.0,
                0.0,
            )),
        );
    }
    let column =
        Node::vstack(Align::Center, Some(0.0), rows).frame(Some(width), None, Alignment::TOP);
    kit::wide(column, Alignment::TOP)
}
