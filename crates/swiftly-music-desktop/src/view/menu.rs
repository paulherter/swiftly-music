//! The menu at a button (`SwiftlyMenuBox`, `WideMenus`): a box of glass with rows of 44. A right click keeps the small menu of
//! the system's kind, as on the Mac.

use swiftly_design::look_generated;
use swiftly_design::tokens_generated::{color as tone, touch};
use swiftly_layout::{Align, Alignment, Axis, Proposal, Rect};
use swiftly_ui::a11y::Role;
use swiftly_ui::components::{ON_GLASS, color, shared_glass, turning_ring};
use swiftly_ui::popover::{BoxedMenu, DISMISS, MenuEntry, MenuItem};
use swiftly_ui::{Env, Node, PressStyle, corner, feel};

use super::kit::{self, Kit};
use crate::metric;

/// `SwiftlyMenuMetric`: a row, the inset of the rows in the box, their own margin, the button to the box, the box to the window.
const ROW: f32 = 44.0;
const PAD: f32 = corner::MENU_PAD;
const SIDE: f32 = touch::SPACE_MD;
const GAP: f32 = 6.0;
const MARGIN: f32 = touch::SPACE_MD;
/// The line between two groups, and the air over and under it.
const LINE: f32 = 1.0;
const LINE_AIR: f32 = 6.0;
/// Room of a check or a glyph in front of the words.
const SLOT: f32 = 18.0;
const GLYPH: f32 = 15.0;
const CHECK: f32 = 14.0;
const DEVICE: f32 = 17.0;
const ARROW: f32 = 12.0;
/// A heading is this much lower than a row.
const HEADING: f32 = ROW - touch::SPACE_MD;
/// The menu grows out of its button from this size, as on the Mac.
const FROM: f32 = 0.96;

const WORD: swiftly_design::TextStyle = touch::TEXT_LABEL_BUTTON;

/// What a row is, told from what it carries.
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    /// The name of the whole list.
    Heading,
    /// Words that lead nowhere.
    Hint,
    /// One of several; the chosen one is ticked.
    Choice,
    /// A device: its glyph, its name, what it is.
    Device,
    Action,
}

fn kind(at: usize, item: &MenuItem) -> Kind {
    match (item.check_icon, item.icon.is_some() || item.busy.is_some()) {
        (true, true) => Kind::Device,
        (true, false) if item.enabled || item.checked => Kind::Choice,
        (true, false) => Kind::Hint,
        (false, false) if !item.enabled && at == 0 => Kind::Heading,
        (false, false) if !item.enabled => Kind::Hint,
        (false, _) => Kind::Action,
    }
}

/// The open menu over the window: under its button, over it where there is no room below. `end`: it ends where the button ends.
pub(crate) fn overlay(
    kit: &Kit,
    menu: &BoxedMenu<'_>,
    (button, width, end): (Rect, f32, bool),
    env: &Env,
) -> Node {
    let inner = width - 2.0 * PAD;
    let mut height = 2.0 * PAD;
    let mut rows = Vec::new();
    for (i, entry) in menu.entries.iter().enumerate() {
        let (row, h) = match entry {
            MenuEntry::Item(item) => self::row(kit, i, item, menu.highlighted == Some(i), inner),
            MenuEntry::Separator => (line(inner), LINE + 2.0 * LINE_AIR),
        };
        height += h;
        rows.push(row);
    }
    let (w, h) = (env.size.w, env.size.h);
    let below = h - MARGIN - (button.y + button.h) - GAP;
    let above = button.y - GAP - MARGIN;
    let up = height > below && above > below;
    let tall = height.min(if up { above } else { below }.max(3.0 * ROW + 2.0 * PAD));
    let wanted = if end {
        button.x + button.w - width
    } else {
        button.x
    };
    let x = wanted.min(w - MARGIN - width).max(MARGIN);
    let y = if up {
        button.y - GAP - tall
    } else {
        button.y + button.h + GAP
    };
    let from = ((button.x + button.w / 2.0 - x) / width).clamp(0.0, 1.0);

    let list = Node::vstack(Align::Start, Some(0.0), rows).frame(
        Some(inner),
        None,
        Alignment::TOP_LEADING,
    );
    let list = if tall < height {
        Node::scroll(Axis::Vertical, None, list)
            .key("menu-scroll")
            .frame(Some(inner), Some(tall - 2.0 * PAD), Alignment::TOP_LEADING)
    } else {
        list
    };
    let motion = feel::menu();
    let panel = list
        .padding(kit::insets(PAD, PAD, PAD, PAD))
        .frame(Some(width), Some(tall), Alignment::TOP_LEADING)
        .background(
            shared_glass(&look_generated::glass::MENUE, metric::CORNER_AREA),
            Alignment::CENTER,
        )
        .scaled(1.0, motion)
        .appear_from(FROM, 0.0)
        .exit_to(FROM, 0.0)
        .exit_with(feel::hover())
        .opacity(1.0, motion)
        .scale_about(from, if up { 1.0 } else { 0.0 })
        .key("menu-panel");
    let catcher = Node::fixed(w, h)
        .on_tap_silent(DISMISS)
        .on_secondary(DISMISS)
        .key("menu-catcher");
    Node::zstack(Alignment::TOP_LEADING, vec![catcher, kit::at(panel, x, y)])
        .frame(Some(w), Some(h), Alignment::TOP_LEADING)
        .key("menu-overlay")
}

fn line(width: f32) -> Node {
    Node::rect(color(tone::BORDER_HAIRLINE), 0.0)
        .frame(Some(width - 2.0 * SIDE), Some(LINE), Alignment::CENTER)
        .padding(kit::insets(LINE_AIR, SIDE, LINE_AIR, SIDE))
}

/// One row and its height.
fn row(kit: &Kit, at: usize, item: &MenuItem, lit: bool, width: f32) -> (Node, f32) {
    let kind = kind(at, item);
    let words = width - 2.0 * SIDE;
    match kind {
        Kind::Heading => {
            let text = kit.text(
                &item.label,
                kit::sized(kit::QUIET, 13.0, 600),
                tone::TEXT_TERTIARY,
                1,
            );
            let node = text
                .a11y_label(Role::Heading, item.label.as_str())
                .padding(kit::insets(0.0, SIDE, 0.0, SIDE))
                .frame(Some(width), Some(HEADING), Alignment::LEADING);
            return (node, HEADING);
        }
        Kind::Hint => {
            let style = swiftly_text::TextStyle::from(kit::QUIET);
            let room = Proposal {
                w: Some(words),
                h: None,
            };
            let text = kit.cx.measure_text(&item.label, &style, Some(3), room);
            let h = text.h.ceil() + touch::SPACE_XS + touch::SPACE_SM;
            let node = kit
                .text(&item.label, kit::QUIET, tone::TEXT_TERTIARY, 3)
                .frame(Some(words), None, Alignment::LEADING)
                .padding(kit::insets(touch::SPACE_XS, SIDE, touch::SPACE_SM, SIDE));
            return (node, h);
        }
        Kind::Choice | Kind::Device | Kind::Action => {}
    }
    let ink = if item.destructive {
        tone::STATE_WARNING
    } else if item.checked {
        kit::accent()
    } else {
        ON_GLASS
    };
    let mut parts = Vec::new();
    let glyph = match (kind, item.busy, item.icon) {
        (_, Some((turn, ink)), _) => Some(turning_ring(turn, kit::RING - 2.0, ink)),
        (Kind::Choice, ..) if item.checked => Some(kit.icon("check", CHECK, ink)),
        (Kind::Choice, ..) => Some(Node::fixed(CHECK, CHECK)),
        (Kind::Device, None, Some(name)) => Some(kit.icon(name, DEVICE, ink)),
        (_, None, Some(name)) => Some(kit.icon(name, GLYPH, ink)),
        (_, None, None) => None,
    };
    parts.extend(glyph.map(|g| kit::boxed(g, SLOT, SLOT).a11y_hidden()));
    parts.push(kit.text(&item.label, WORD, ink, 1).layout_priority(1.0));
    parts.push(Node::rest());
    if let Some(value) = &item.shortcut {
        let style = if kind == Kind::Action {
            kit::BODY
        } else {
            kit::QUIET
        };
        parts.push(kit.text(value, style, tone::TEXT_TERTIARY, 1));
    }
    if item.opens {
        parts.push(kit.icon("caret-right", ARROW, tone::TEXT_TERTIARY));
    }
    let row = Node::hstack(Align::Center, Some(touch::SPACE_SM), parts)
        .padding(kit::insets(0.0, SIDE, 0.0, SIDE))
        .frame(Some(width), Some(ROW), Alignment::LEADING);
    let row = if item.enabled {
        row.hover_surface(color(tone::SURFACE_SELECTED), corner::MENU_ROW)
            .selected(lit)
            .on_tap(item.action)
            .press_style(PressStyle::Row)
    } else if item.busy.is_some() || item.checked {
        row
    } else {
        row.opacity(touch::STATE_DISABLED_OPACITY, kit::STILL)
    };
    let label = item
        .shortcut
        .as_ref()
        .map_or_else(|| item.label.clone(), |v| format!("{}, {v}", item.label));
    (row.a11y_label(Role::Button, label).key(item.action.0), ROW)
}
