//! "Anfragen": the account's own requests with where each stands; who may decide has a second list behind a chip, the ones
//! that wait for a yes.

use swiftly_design::tokens_generated::{color as tone, touch};
use swiftly_l10n::{t_args, tr};
use swiftly_layout::{Align, Alignment, Axis, Size};
use swiftly_music_vm as vm;
use swiftly_ui::components::color;
use swiftly_ui::{Node, PressStyle};

use super::kit::{self, Chip, Kit};
use super::lists::{self, Heading};
use super::{Do, MainShown, outside, states, tile};
use crate::asking;
use crate::metric::Layout;
use crate::nav::Route;

const ROW: f32 = 76.0;
const COVER: f32 = 60.0;
const CORNER: f32 = 10.0;
const GAP: f32 = 16.0;
const DOT: f32 = 7.0;
/// A row whose answer is on its way.
const BUSY: f32 = 0.5;
const SHAPES: usize = 8;

fn send(intent: vm::RequestsIntent) -> Do {
    Do::Requests(intent)
}

pub(crate) fn page(
    kit: &Kit,
    m: &MainShown,
    part: &vm::RequestsPart,
    lay: &Layout,
    clearance: f32,
) -> Node {
    let width = lay.inner();
    let manages = asking::manages(part);
    let deciding = m.decides && manages;
    let above = lists::above(false, manages);
    let empty = |glyph, title| states::inside(kit, lay, above, (glyph, title, None), None);
    let rows = match &part.lists {
        vm::RequestLists::Error {
            message,
            retry_label,
        } => {
            let again = Some((retry_label.as_str(), send(vm::RequestsIntent::Refresh)));
            let what = (
                "wifi-slash",
                tr("Server ist abgetaucht"),
                Some(message.as_str()),
            );
            Err(states::inside(kit, lay, above, what, again))
        }
        vm::RequestLists::Loading => Ok(None),
        vm::RequestLists::Loaded { waiting, .. } if deciding => Ok(Some(waiting.as_slice())),
        vm::RequestLists::Loaded { mine, .. } => Ok(Some(mine.as_slice())),
    };
    let content = match rows {
        Err(failed) => failed,
        Ok(None) if m.shapes => shapes(width),
        Ok(None) => Node::fixed(width, ROW),
        Ok(Some([])) if deciding => empty("check", tr("Alles erledigt")),
        Ok(Some([])) => empty("magnifying-glass", tr("Hier ist noch nichts")),
        Ok(Some(rows)) => list(kit, part, rows, deciding, width),
    };
    let chips = if manages {
        let answer = asking::approve_word(part);
        [(false, tr("Meine")), (true, answer.as_str())]
            .into_iter()
            .map(|(waiting, word)| {
                let chip = Chip {
                    glyph: None,
                    word,
                    label: word,
                    selected: deciding == waiting,
                    opens: false,
                };
                let key = if waiting {
                    "requests-waiting"
                } else {
                    "requests-mine"
                };
                kit.chip(key, &chip, Do::Decides(waiting))
            })
            .collect()
    } else {
        Vec::new()
    };
    let heading = Heading {
        title: tr("Anfragen (Bereich)"),
        count: None,
        row: !chips.is_empty(),
        chips,
    };
    lists::page(kit, lay, clearance, heading, vec![content])
}

fn list(
    kit: &Kit,
    part: &vm::RequestsPart,
    rows: &[vm::RequestRow],
    deciding: bool,
    width: f32,
) -> Node {
    let words = Words {
        withdraw: part.withdraw_label.clone(),
        approve: part.approve_label.clone(),
        decline: part.decline_label.clone(),
    };
    let (kit, rows) = (kit.clone(), rows.to_vec());
    Node::lazy_stack(
        Axis::Vertical,
        0.0,
        rows.len(),
        Size::new(width, ROW),
        0.0,
        0.0,
        move |i| match rows.get(i) {
            Some(r) => row(&kit, &words, r, deciding, width),
            None => Node::fixed(width, ROW),
        },
    )
}

/// The words of the buttons, from the core.
struct Words {
    withdraw: String,
    approve: String,
    decline: String,
}

/// Picture and words, from the middle on where the request stands, and at the right what can be done.
fn row(kit: &Kit, words: &Words, r: &vm::RequestRow, deciding: bool, width: f32) -> Node {
    let half = ((width - touch::SPACE_MD) / 2.0).max(0.0);
    let end = if deciding {
        answers(kit, words, r)
    } else {
        Some(state(kit, words, r).frame(Some(half), None, Alignment::LEADING))
    };
    let face = if deciding {
        kit::wide(face(kit, r, deciding), Alignment::LEADING).layout_priority(1.0)
    } else {
        face(kit, r, deciding).frame(Some(half), None, Alignment::LEADING)
    };
    let mut parts = vec![face];
    parts.extend(end);
    let inset = COVER + GAP;
    let line = Node::rect(color(tone::BORDER_HAIRLINE), 0.0)
        .frame(Some((width - inset).max(0.0)), Some(1.0), Alignment::CENTER)
        .padding(kit::insets(0.0, inset, 0.0, 0.0));
    Node::hstack(Align::Center, Some(touch::SPACE_MD), parts)
        .frame(Some(width), Some(ROW), Alignment::LEADING)
        .overlay(line, Alignment::BOTTOM_LEADING)
        .opacity(if r.busy { BUSY } else { 1.0 }, swiftly_ui::feel::select())
        .key(format!("request:{}", r.id).as_str())
}

fn face(kit: &Kit, r: &vm::RequestRow, deciding: bool) -> Node {
    let round = r.kind == vm::OutsideKind::Artist;
    let (radius, glyph) = if round {
        (COVER / 2.0, "user")
    } else {
        (CORNER, kit::NO_COVER)
    };
    let line = asking::request_line(r, deciding);
    let mut lines = vec![kit.text(&r.title, kit::TITLE, tone::TEXT_PRIMARY, 1)];
    if !line.is_empty() {
        lines.push(kit.text(&line, kit::QUIET, tone::TEXT_SECONDARY, 1));
    }
    let body = Node::hstack(
        Align::Center,
        Some(GAP),
        vec![
            kit.cover(outside::urls(&r.image_url).as_ref(), COVER, radius, glyph),
            Node::vstack(Align::Start, Some(2.0), lines).layout_priority(1.0),
        ],
    );
    let route = Route::Outside(r.key.clone());
    let label = tile::spoken(&r.title, Some(&line));
    if !route.is_built() {
        return body.a11y_label(swiftly_ui::a11y::Role::Text, label);
    }
    let key = format!("request-open:{}", r.id);
    kit.pressable(body, &key, &label, CORNER, Do::Open(route))
        .press_style(PressStyle::Text)
}

/// Dot and words, and the way back or once more.
fn state(kit: &Kit, words: &Words, r: &vm::RequestRow) -> Node {
    let mut parts = vec![
        outside::dot(asking::dot(&r.status), DOT),
        kit.text(
            &asking::request_said(r),
            kit::QUIET,
            tone::TEXT_SECONDARY,
            1,
        )
        .layout_priority(1.0),
        Node::rest(),
    ];
    let button = if r.can_withdraw {
        let id = r.id.clone();
        Some((words.withdraw.as_str(), vm::RequestsIntent::Withdraw { id }))
    } else if r.can_retry {
        let key = r.key.clone();
        Some((tr("Nochmal anfragen"), vm::RequestsIntent::Request { key }))
    } else {
        None
    };
    if let Some((word, intent)) = button {
        let key = format!("request-again:{}", r.id);
        parts.push(chip(kit, &key, None, word, r, send(intent)));
    }
    Node::hstack(Align::Center, Some(touch::SPACE_SM), parts)
}

fn answers(kit: &Kit, words: &Words, r: &vm::RequestRow) -> Option<Node> {
    if !r.can_decide {
        return None;
    }
    let yes = send(vm::RequestsIntent::Approve { id: r.id.clone() });
    let no = Do::AskDecline {
        id: r.id.clone(),
        title: r.title.clone(),
        button: words.decline.clone(),
    };
    let key = |what: &str| format!("request-{what}:{}", r.id);
    let chips = vec![
        chip(kit, &key("yes"), Some("check"), &words.approve, r, yes),
        chip(kit, &key("no"), Some("x"), &words.decline, r, no),
    ];
    Some(Node::hstack(Align::Center, Some(touch::SPACE_SM), chips).fixed_size(true, true))
}

fn chip(
    kit: &Kit,
    key: &str,
    glyph: Option<&'static str>,
    word: &str,
    r: &vm::RequestRow,
    what: Do,
) -> Node {
    let label = tile::spoken(word, Some(&r.title));
    let look = Chip {
        glyph,
        word,
        label: &label,
        selected: false,
        opens: false,
    };
    // While an answer is on its way there is nothing to click.
    let what = if r.busy { Do::Hold } else { what };
    kit.chip(key, &look, what).fixed_size(true, true)
}

/// "„Kies“ ablehnen?"
pub(crate) fn decline_title(title: &str) -> String {
    t_args(
        "„%@“ ablehnen?",
        &[swiftly_l10n::Arg::Str(title.to_owned())],
    )
}

fn shapes(width: f32) -> Node {
    let row = || {
        Node::hstack(
            Align::Center,
            Some(GAP),
            vec![
                states::shape(COVER, COVER, CORNER),
                Node::vstack(
                    Align::Start,
                    Some(touch::SPACE_SM),
                    vec![
                        states::shape(160.0, 14.0, 7.0),
                        states::shape(100.0, 11.0, 5.5),
                    ],
                ),
            ],
        )
        .frame(Some(width), Some(ROW), Alignment::LEADING)
    };
    Node::vstack(
        Align::Start,
        Some(0.0),
        (0..SHAPES).map(|_| row()).collect(),
    )
    .a11y_label(swiftly_ui::a11y::Role::Status, tr("Lädt"))
}
