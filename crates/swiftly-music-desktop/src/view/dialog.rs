//! The small windows over the darkened app (a name, a question, the playlists a song can go to) and the note at the top.

use std::sync::Arc;

use swiftly_design::tokens_generated::{color as tone, touch};
use swiftly_desktop::look_glow;
use swiftly_layout::{Align, Alignment, Axis};
use swiftly_music_vm as vm;
use swiftly_ui::components::color;
use swiftly_ui::{Env, Node, PressStyle};

use super::kit::{self, Kit};
use super::settings::{self, SettingsDo};
use super::{Do, Field, FieldShown, Note, sign_in};
use crate::metric;

/// The air a window keeps to the edges of the app.
const AIR: f32 = 80.0;
/// The question's own corner and padding (`SwiftlyAskDialog`).
const ASK_CORNER: f32 = metric::CORNER_AREA;
const ASK_PAD: f32 = 22.0;
const ASK_GAP: f32 = 10.0;
const COVER_RADIUS: f32 = 8.0;

/// The small window that stands.
#[derive(Clone, PartialEq)]
pub(crate) enum DialogShown {
    Name {
        title: String,
        /// What stands in the empty field.
        hint: &'static str,
        /// It may stay empty.
        optional: bool,
        button: String,
        field: FieldShown,
    },
    /// A question with two answers; yes is what the button does.
    Ask {
        title: String,
        message: String,
        button: String,
        yes: Do,
    },
    /// One of the user's own headers. A stored value is never shown again: it can only be replaced or removed.
    Header {
        /// The header that is changed; `None`: a new one.
        known: Option<String>,
        name: FieldShown,
        value: FieldShown,
        /// Swiftly sets this one itself.
        locked: bool,
        ready: bool,
    },
    /// The playlists to choose from, loading or there; `true`: for a song that is in Lieblingssongs already.
    Picker(Arc<vm::PlaylistEditView>, bool),
}

pub(crate) fn layer(kit: &Kit, dialog: &DialogShown, env: &Env) -> Node {
    let (window, key) = match dialog {
        DialogShown::Name {
            title,
            hint,
            optional,
            button,
            field,
        } => (
            name(kit, env, (title, *hint), (button, *optional), field),
            "dialog-name",
        ),
        DialogShown::Ask {
            title,
            message,
            button,
            yes,
        } => (ask(kit, title, message, button, yes), "dialog-ask"),
        DialogShown::Header {
            known,
            name,
            value,
            locked,
            ready,
        } => {
            let asked = Asked {
                known: known.as_deref(),
                name,
                value,
                locked: *locked,
                ready: *ready,
            };
            (header(kit, env, &asked), "dialog-header")
        }
        DialogShown::Picker(v, marked) => (picker(kit, v, *marked, env), "dialog-picker"),
    };
    let shade = Node::rect(color(tone::SURFACE_OVERLAY), 0.0)
        .frame(Some(env.size.w), Some(env.size.h), Alignment::CENTER)
        .cursor(swiftly_ui::Cursor::Arrow)
        .on_tap_silent(kit.on("dialog-shade", Do::CloseDialog));
    // Between its buttons a click stays in the window.
    let window = window
        .cursor(swiftly_ui::Cursor::Arrow)
        .on_tap_silent(kit.on("dialog-window", Do::Hold));
    Node::zstack(Alignment::CENTER, vec![shade, window])
        .frame(Some(env.size.w), Some(env.size.h), Alignment::CENTER)
        .reveal_as(key)
}

fn surface(node: Node, corner: f32) -> Node {
    node.background(
        Node::rect(color(tone::SURFACE_CONTROL), corner),
        Alignment::CENTER,
    )
}

fn answers(kit: &Kit, button: &str, yes: Option<Do>, gap: f32, width: f32) -> Node {
    let each = (width - gap) / 2.0;
    let no = swiftly_l10n::tr("Abbrechen");
    Node::hstack(
        Align::Center,
        Some(gap),
        vec![
            kit.window_button("dialog-no", no, false, Some(Do::CloseDialog), each),
            kit.window_button("dialog-yes", button, true, yes, each),
        ],
    )
}

fn name(
    kit: &Kit,
    env: &Env,
    (title, hint): (&str, &'static str),
    (button, optional): (&str, bool),
    field: &FieldShown,
) -> Node {
    let (width, height) = metric::NAME_WINDOW;
    let inner = width - 2.0 * touch::SPACE_XL;
    let input = sign_in::field(kit, env, Field::Question, ("", hint, hint), field, false).frame(
        Some(inner),
        None,
        Alignment::CENTER,
    );
    let named = optional || !field.text.trim().is_empty();
    let rows = vec![
        kit.text(title, bold(), tone::TEXT_PRIMARY, 1)
            .a11y_label(swiftly_ui::a11y::Role::Heading, title),
        input,
        answers(
            kit,
            button,
            named.then_some(Do::Answer),
            touch::SPACE_MD,
            inner,
        ),
    ];
    surface(
        Node::vstack(Align::Start, Some(touch::SPACE_PAGE), rows).frame(
            Some(width),
            Some(height),
            Alignment::CENTER,
        ),
        metric::WINDOW_CORNER,
    )
}

/// What the window for a header shows.
struct Asked<'a> {
    known: Option<&'a str>,
    name: &'a FieldShown,
    value: &'a FieldShown,
    locked: bool,
    ready: bool,
}

fn header(kit: &Kit, env: &Env, asked: &Asked<'_>) -> Node {
    use swiftly_l10n::tr;
    let width = metric::HEADER_WINDOW;
    let inner = width - 2.0 * touch::SPACE_XL;
    let boxed = |node: Node| node.frame(Some(inner), None, Alignment::CENTER);
    let title = if asked.known.is_some() {
        tr("Eigene Header")
    } else {
        tr("Header hinzufügen")
    };
    let hint = if asked.known.is_some() {
        settings::DOTS
    } else {
        tr("Wert")
    };
    let mut fields = vec![
        boxed(sign_in::field(
            kit,
            env,
            Field::HeaderName,
            ("", tr("Header-Name"), tr("Name")),
            asked.name,
            false,
        )),
        boxed(sign_in::field(
            kit,
            env,
            Field::HeaderValue,
            ("", tr("Header-Wert"), hint),
            asked.value,
            true,
        )),
    ];
    if asked.locked {
        let line = tr("Den setzt Swiftly selbst.");
        fields.push(
            kit.text(line, kit::QUIET, look_glow::warning(), 2)
                .a11y_label(swiftly_ui::a11y::Role::Status, line),
        );
    }
    let mut rows = vec![
        kit.text(title, bold(), tone::TEXT_PRIMARY, 1)
            .a11y_label(swiftly_ui::a11y::Role::Heading, title),
        Node::vstack(Align::Start, Some(touch::SPACE_MD), fields),
        answers(
            kit,
            tr("Sichern"),
            asked.ready.then_some(Do::Answer),
            touch::SPACE_MD,
            inner,
        ),
    ];
    if let Some(name) = asked.known {
        rows.push(boxed(kit.quiet_button(
            "dialog-header-remove",
            tr("Header entfernen"),
            Do::Settings(SettingsDo::RemoveHeader(name.to_owned())),
        )));
    }
    let pad = touch::SPACE_XL;
    surface(
        Node::vstack(Align::Start, Some(touch::SPACE_PAGE), rows)
            .padding(kit::insets(pad, pad, pad, pad)),
        metric::WINDOW_CORNER,
    )
}

fn bold() -> swiftly_design::TextStyle {
    kit::sized(kit::HEADING, kit::HEADING.size, 700)
}

fn ask(kit: &Kit, title: &str, message: &str, button: &str, yes: &Do) -> Node {
    let width = metric::ASK_WINDOW;
    let inner = width - 2.0 * ASK_PAD;
    let mut rows = vec![
        kit.centred(title, touch::TEXT_HEADING_CATEGORY, tone::TEXT_PRIMARY, 3)
            .a11y_label(swiftly_ui::a11y::Role::Heading, title),
    ];
    if !message.is_empty() {
        rows.push(kit.centred(message, kit::QUIET, tone::TEXT_SECONDARY, 5));
    }
    rows.push(
        answers(kit, button, Some(yes.clone()), ASK_GAP, inner).padding(kit::insets(
            touch::SPACE_SM,
            0.0,
            0.0,
            0.0,
        )),
    );
    surface(
        Node::vstack(Align::Center, Some(touch::SPACE_MD), rows)
            .frame(Some(inner), None, Alignment::CENTER)
            .padding(kit::insets(ASK_PAD, ASK_PAD, ASK_PAD, ASK_PAD)),
        ASK_CORNER,
    )
}

// ---- the playlists -------------------------------------------------------------------------------------------------

fn picker(kit: &Kit, v: &vm::PlaylistEditView, marked: bool, env: &Env) -> Node {
    let (width, most) = metric::PICKER;
    let height = most.min(env.size.h - AIR);
    let inner = width - 2.0 * touch::SPACE_MD;
    let (title, list) = match &v.screen {
        vm::PlaylistEditScreen::Picker {
            title,
            new_label,
            rows,
        } => {
            let art = |glyph, ink| {
                kit::boxed(
                    kit.icon(glyph, metric::TOOL_GLYPH, ink),
                    metric::SONG_COVER,
                    metric::SONG_COVER,
                )
                .background(
                    Node::rect(color(tone::SURFACE_PRESSED), COVER_RADIUS),
                    Alignment::CENTER,
                )
            };
            let mut list = Vec::new();
            if marked {
                let word = swiftly_l10n::tr("Lieblingssongs");
                let what = swiftly_l10n::tr("Aus Lieblingssongs entfernen");
                list.push(
                    row(
                        kit,
                        "picker-marked",
                        word,
                        None,
                        art("check", kit::accent()),
                        inner,
                        Do::Unmark,
                    )
                    .a11y_label(
                        swiftly_ui::a11y::Role::Button,
                        super::tile::spoken(word, Some(what)),
                    ),
                );
            }
            list.push(row(
                kit,
                "picker-new",
                new_label,
                None,
                art("plus", tone::TEXT_PRIMARY),
                inner,
                Do::NewPlaylist,
            ));
            list.extend(rows.iter().map(|r| {
                row(
                    kit,
                    &format!("picker:{}", r.id),
                    &r.name,
                    r.line.as_deref(),
                    kit.cover(
                        r.cover.as_ref(),
                        metric::SONG_COVER,
                        COVER_RADIUS,
                        kit::NO_COVER,
                    ),
                    inner,
                    Do::Edit(vm::PlaylistEditIntent::AddTo {
                        playlist_id: r.id.clone(),
                    }),
                )
            }));
            (title.as_str(), list)
        }
        _ => (
            swiftly_l10n::tr("Zu Playlist hinzufügen"),
            (0..6).map(|_| shape(inner)).collect(),
        ),
    };
    let close = kit
        .pressable(
            kit::boxed(
                kit.icon("x", 18.0, tone::TEXT_PRIMARY),
                touch::SIZE_CONTROL_HEIGHT,
                touch::SIZE_CONTROL_HEIGHT,
            ),
            "dialog-close",
            swiftly_l10n::tr("Schließen"),
            touch::RADIUS_SMALL,
            Do::CloseDialog,
        )
        .press_style(PressStyle::Text);
    let head_height = touch::SPACE_MD + touch::SIZE_CONTROL_HEIGHT + touch::SPACE_SM;
    let head = Node::hstack(
        Align::Center,
        Some(touch::SPACE_SM),
        vec![
            kit.text(title, bold(), tone::TEXT_PRIMARY, 1)
                .a11y_label(swiftly_ui::a11y::Role::Heading, title)
                .layout_priority(1.0),
            Node::rest(),
            close,
        ],
    )
    .padding(kit::insets(
        touch::SPACE_MD,
        touch::SPACE_XL,
        touch::SPACE_SM,
        touch::SPACE_MD,
    ))
    .frame(Some(width), Some(head_height), Alignment::LEADING);
    let rows = Node::scroll(
        Axis::Vertical,
        None,
        Node::vstack(Align::Start, Some(0.0), list).padding(kit::insets(
            0.0,
            touch::SPACE_MD,
            touch::SPACE_MD,
            touch::SPACE_MD,
        )),
    )
    .key("picker-list")
    .frame(
        Some(width),
        Some((height - head_height).max(0.0)),
        Alignment::TOP_LEADING,
    );
    surface(
        Node::vstack(Align::Start, Some(0.0), vec![head, rows]),
        metric::WINDOW_CORNER,
    )
    .clipped_rounded(metric::WINDOW_CORNER)
}

fn row(
    kit: &Kit,
    key: &str,
    title: &str,
    line: Option<&str>,
    art: Node,
    width: f32,
    what: Do,
) -> Node {
    let mut lines = vec![kit.text(title, kit::TITLE, tone::TEXT_PRIMARY, 1)];
    if let Some(line) = line {
        lines.push(kit.text(line, kit::QUIET, tone::TEXT_SECONDARY, 1));
    }
    let body = Node::hstack(
        Align::Center,
        Some(touch::SPACE_MD),
        vec![
            art,
            Node::vstack(Align::Start, Some(2.0), lines).layout_priority(1.0),
            Node::rest(),
        ],
    )
    .padding(kit::insets(0.0, touch::SPACE_MD, 0.0, touch::SPACE_MD))
    .frame(Some(width), Some(metric::PICKER_ROW), Alignment::LEADING);
    kit.pressable(
        body,
        key,
        &super::tile::spoken(title, line),
        touch::RADIUS_CONTROL,
        what,
    )
    .press_style(PressStyle::Row)
    .hover_surface(color(tone::SURFACE_SELECTED), touch::RADIUS_CONTROL)
}

fn shape(width: f32) -> Node {
    let quiet = |w: f32, h: f32, r: f32| {
        Node::rect(color(tone::SURFACE_PRESSED), r).frame(Some(w), Some(h), Alignment::CENTER)
    };
    Node::hstack(
        Align::Center,
        Some(touch::SPACE_MD),
        vec![
            quiet(metric::SONG_COVER, metric::SONG_COVER, COVER_RADIUS),
            quiet(160.0, 14.0, 7.0),
            Node::rest(),
        ],
    )
    .padding(kit::insets(0.0, touch::SPACE_MD, 0.0, touch::SPACE_MD))
    .frame(Some(width), Some(metric::PICKER_ROW), Alignment::LEADING)
}

// ---- the note ------------------------------------------------------------------------------------------------------

/// Between the window's edge and the note (`toast_layer`), and inside it.
const NOTE_SIDE: f32 = 24.0;
const NOTE_PAD: f32 = 18.0;

/// A short message; with a button where there is a way back.
pub(crate) fn note(kit: &Kit, note: &Note, env: &Env) -> Node {
    let Some(action) = &note.action else {
        return swiftly_ui::components::toast(&kit.cx, &note.text, "toast");
    };
    let button = kit
        .pressable(
            kit::tall(
                kit.text(action, touch::TEXT_LABEL_TILE, kit::accent(), 1)
                    .fixed_size(true, true),
                touch::SIZE_CONTROL_HEIGHT,
                Alignment::CENTER,
            ),
            "note-action",
            action,
            touch::RADIUS_SMALL,
            Do::NoteAction,
        )
        .press_style(PressStyle::Text);
    let room = env.size.w
        - 2.0 * (NOTE_SIDE + NOTE_PAD)
        - touch::SPACE_MD
        - kit.wide(action, touch::TEXT_LABEL_TILE);
    let line = kit.middle(&note.text, touch::TEXT_LABEL_TILE, room);
    Node::hstack(
        Align::Center,
        Some(touch::SPACE_MD),
        vec![
            kit.text(&line, touch::TEXT_LABEL_TILE, tone::TEXT_PRIMARY, 1),
            button,
        ],
    )
    .padding(kit::insets(0.0, NOTE_PAD, 0.0, NOTE_PAD))
    .background(
        Node::rect(
            color(tone::SURFACE_CONTROL),
            touch::SIZE_CONTROL_HEIGHT / 2.0,
        ),
        Alignment::CENTER,
    )
    .a11y_label(swiftly_ui::a11y::Role::Status, note.text.as_str())
    .reveal_as("toast")
}
