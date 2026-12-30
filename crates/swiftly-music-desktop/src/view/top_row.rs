//! The row over every page: the way back, the search field, the profile.

use swiftly_design::look_generated;
use swiftly_design::tokens_generated::{color as tone, touch};
use swiftly_layout::{Align, Alignment};
use swiftly_ui::components::{ON_GLASS, color, glass_rim, glass_surface};
use swiftly_ui::field::{FieldLook, FieldView, field_content, focus_line};
use swiftly_ui::{Cursor, Node};

use super::kit::{self, Kit};
use super::{Do, Field, MainShown, sign_in};
use crate::metric::{self, Layout};

/// The profile picture.
const AVATAR: f32 = 40.0;
/// Between two of them.
const GAP: f32 = touch::SPACE_SM;

/// Type and colours of the search field.
pub(crate) fn search_look() -> FieldLook {
    FieldLook {
        style: swiftly_text::TextStyle::from(touch::TEXT_BODY_LARGE),
        text: color(ON_GLASS),
        placeholder: color(tone::TEXT_SECONDARY),
        caret: color(kit::accent()),
        selection: color(kit::accent()).with_alpha(0.35),
        caret_height: Some(21.0),
    }
}

/// What the field says while it is empty.
pub(crate) fn hint() -> &'static str {
    swiftly_l10n::tr("Songs, Alben und Künstler")
}

pub(crate) fn row(kit: &Kit, m: &MainShown, lay: &Layout) -> Node {
    let side = metric::ROW_HEIGHT;
    let mut parts = Vec::new();
    if lay.folded {
        parts.push(kit.glass_disc(
            "sidebar-show",
            "menu",
            swiftly_l10n::tr("Seitenleiste einblenden"),
            side,
            Do::Sidebar(true),
        ));
    }
    // The way back always stands, dim where there is none: the field starts at one line on every page.
    let label = swiftly_l10n::tr("Zurück");
    parts.push(if m.back {
        kit.glass_disc("back", "caret-left", label, side, Do::Back)
    } else {
        kit::boxed(kit.icon("caret-left", 20.0, ON_GLASS), side, side)
            .background(
                glass_surface(&look_generated::glass::KNOPF, side, side / 2.0),
                Alignment::CENTER,
            )
            .opacity(touch::STATE_DISABLED_OPACITY, kit::STILL)
            .a11y_hidden()
            .key("back-rest")
    });
    parts.push(field(kit, &m.search).layout_priority(1.0));
    parts.push(avatar(kit, m));
    Node::hstack(Align::Center, Some(GAP), parts)
        .padding(kit::insets(0.0, metric::MARGIN, 0.0, metric::EDGE))
        .frame(
            Some(lay.ground()),
            Some(metric::ROW_HEIGHT),
            Alignment::LEADING,
        )
}

fn field(kit: &Kit, v: &FieldView) -> Node {
    let filled = !v.display.text.is_empty();
    let h = metric::ROW_HEIGHT;
    let content = field_content(&kit.cx, v, &search_look());
    // Only the field with the keyboard is found under the key of the text: a window over the page has a field of its own.
    let content = if v.focused {
        content
    } else {
        content.key("search-rest")
    };
    let mut row = vec![
        kit.icon("magnifying-glass", 17.0, ON_GLASS)
            .frame(Some(20.0), None, Alignment::CENTER),
        content.layout_priority(1.0),
        Node::spacer(),
    ];
    if filled {
        row.push(
            kit::boxed(kit.icon("x-circle.fill", 17.0, ON_GLASS), 44.0, 44.0)
                .cursor(Cursor::Arrow)
                .on_tap(kit.on("search-clear", Do::ClearSearch))
                .key("search-clear"),
        );
    }
    let trail = if filled {
        touch::SPACE_XS
    } else {
        touch::SPACE_LG
    };
    kit::wide(
        Node::hstack(Align::Center, Some(touch::SPACE_SM), row)
            .padding(kit::insets(0.0, touch::SPACE_LG, 0.0, trail))
            .frame(None, Some(h), Alignment::LEADING),
        Alignment::LEADING,
    )
    .background(
        glass_surface(&look_generated::glass::KNOPF, h, h / 2.0),
        Alignment::CENTER,
    )
    .overlay(
        focus_line(color(kit::accent()), h / 2.0, v.focused),
        Alignment::CENTER,
    )
    .on_tap_silent(kit.on(Field::Search.key(), Do::Field(Field::Search)))
    .text_box()
    .a11y_label(swiftly_ui::a11y::Role::SearchField, hint())
    .key(Field::Search.key())
}

/// Opens the menu of the accounts.
fn avatar(kit: &Kit, m: &MainShown) -> Node {
    let side = metric::ROW_HEIGHT;
    let face = kit::boxed(
        sign_in::face(kit, &m.person, m.profile.as_deref(), AVATAR),
        side,
        side,
    )
    .overlay(
        glass_rim(&look_generated::glass::KNOPF, AVATAR, AVATAR / 2.0).frame(
            Some(AVATAR),
            None,
            Alignment::CENTER,
        ),
        Alignment::CENTER,
    );
    let label = swiftly_l10n::tr("Profil");
    let what = Do::People(true);
    kit.pressable(face, "profile", label, side / 2.0, what)
        .press_style(swiftly_ui::PressStyle::Text)
        .tooltip(label)
}
