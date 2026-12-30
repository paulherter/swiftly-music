//! The building blocks of the pages: text steps, icons, covers, tiles, glass, and the link from a node to what it does.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use swiftly_design::tokens_generated::{color as tone, touch};
use swiftly_design::{Colour, TextStyle, look_generated};
use swiftly_desktop::hub::HubSlot;
use swiftly_layout::{Align, Alignment, EdgeInsets, FlexFrame, Rect};
use swiftly_music::model::ArtistRef;
use swiftly_music_vm::ImageUrls;
use swiftly_render::Color;
use swiftly_ui::components::{ON_GLASS, color, glass_button, glass_color};
use swiftly_ui::icons::{Icons, SPOKES};
use swiftly_ui::{Action, Cx, Motion, Node, Paint};
use swiftly_vm::{ImageKind, ImageRef};

use super::Do;
use crate::metric;

/// The two colours of the heart picture (Lieblingssongs), `LibraryMetric.heartColors` of the Mac.
pub(crate) const HEART: [[u8; 3]; 2] = [[0x2B, 0x8E, 0x93], [0x12, 0x3B, 0x40]];

/// What the clickable nodes do, by their action. Items of long lists are built while a frame is made, long after the page,
/// so an entry stays until a page with the same key says something else.
#[derive(Clone, Default)]
pub(crate) struct Taps(Rc<RefCell<HashMap<u64, Do>>>);

impl Taps {
    pub(crate) fn on(&self, key: &str, what: Do) -> Action {
        let action = Action::from(key);
        self.0.borrow_mut().insert(action.0, what);
        action
    }

    pub(crate) fn get(&self, action: Action) -> Option<Do> {
        self.0.borrow().get(&action.0).cloned()
    }
}

/// The names of the nodes that show more under the pointer.
#[derive(Clone, Default)]
pub(crate) struct Hovers(Rc<RefCell<HashMap<u64, String>>>);

impl Hovers {
    pub(crate) fn on(&self, key: &str) -> Action {
        let action = Action::from(format!("hover:{key}").as_str());
        self.0.borrow_mut().insert(action.0, key.to_owned());
        action
    }

    pub(crate) fn get(&self, action: Action) -> Option<String> {
        self.0.borrow().get(&action.0).cloned()
    }
}

/// What can be dragged to another place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Dragged {
    /// A song of the playlist in front, by its place.
    Song(usize),
    /// A song of the queue, by its entry.
    Queued(u64),
}

/// The rows that can be dragged, by their action.
#[derive(Clone, Default)]
pub(crate) struct Drags(Rc<RefCell<HashMap<u64, Dragged>>>);

impl Drags {
    pub(crate) fn on(&self, key: &str, row: Dragged) -> Action {
        let action = Action::from(key);
        self.0.borrow_mut().insert(action.0, row);
        action
    }

    pub(crate) fn get(&self, action: Action) -> Option<Dragged> {
        self.0.borrow().get(&action.0).copied()
    }
}

/// One step of what turns: the ring moves with each, the spokes with every fifth (12 a second).
const STEP_MS: f64 = 1000.0 / 60.0;
const SPOKE_STEPS: usize = 60 / SPOKES;
/// The steps of one turn of the ring (`motion.spin`, 0.9 s).
const RING_STEPS: usize = 54;

/// What turns while something loads: one clock for every spinner in the window.
#[derive(Clone, Default)]
pub(crate) struct Spin {
    step: Rc<Cell<usize>>,
    spokes: Rc<Cell<bool>>,
    ring: Rc<Cell<bool>>,
}

impl Spin {
    fn step_at(now: f64) -> usize {
        (now / STEP_MS) as usize % (RING_STEPS * 60)
    }

    /// How far a ring has turned at `now`, 0 to 1.
    pub(crate) fn turn_at(now: f64) -> f32 {
        (Self::step_at(now) % RING_STEPS) as f32 / RING_STEPS as f32
    }

    /// When a ring moves next.
    pub(crate) fn next_ring(now: f64) -> f64 {
        ((now / STEP_MS).floor() + 1.0) * STEP_MS
    }

    /// When the picture changes next.
    pub(crate) fn next(&self, now: f64) -> f64 {
        if self.ring.get() {
            return Self::next_ring(now);
        }
        let spoke = STEP_MS * SPOKE_STEPS as f64;
        ((now / spoke).floor() + 1.0) * spoke
    }

    /// The window is built: whether it has a spinner shows now.
    pub(crate) fn begin(&self) {
        self.spokes.set(false);
        self.ring.set(false);
    }

    /// Whether the last picture had a spinner.
    pub(crate) fn runs(&self) -> bool {
        self.spokes.get() || self.ring.get()
    }

    /// Turns to `now`; `still`: with less motion nothing turns.
    pub(crate) fn turn(&self, now: f64, still: bool) -> usize {
        let step = match (still, self.ring.get(), self.spokes.get()) {
            (false, true, _) => Self::step_at(now),
            (false, false, true) => Self::step_at(now) / SPOKE_STEPS * SPOKE_STEPS,
            _ => 0,
        };
        self.step.set(step);
        step
    }
}

/// What every page needs to draw. Cheap to clone into the builders of lists.
#[derive(Clone)]
pub(crate) struct Kit {
    pub cx: Cx,
    pub icons: Icons,
    pub hub: HubSlot,
    pub taps: Taps,
    pub hovers: Hovers,
    pub drags: Drags,
    /// Something is on this computer: a page that fails shows the way there.
    pub stored: Rc<Cell<bool>>,
    /// The server no longer takes the stored sign-in: a page that fails leads to it.
    pub expired: Rc<Cell<bool>>,
    /// This computer has a network: what does not come is the server's fault.
    pub online: Rc<Cell<bool>>,
    /// "Erneut versuchen" waits for the server.
    pub trying: Rc<Cell<bool>>,
    pub spin: Spin,
    pub waves: super::waves::Waves,
    /// How far the picture is where the page starts, over its ground, and where what lies over the page starts: it snows
    /// between them.
    pub page_from: Rc<Cell<Option<usize>>>,
    pub page_to: Rc<Cell<Option<usize>>>,
    /// Where the open menu hangs, how wide it is, and whether it ends where its button ends.
    pub menu_at: Rc<Cell<(Rect, f32, bool)>>,
    /// Pixels of a layout point.
    pub scale: f32,
}

pub(crate) fn ground() -> Color {
    color(tone::SURFACE_BASE)
}

pub(crate) fn accent() -> Colour {
    swiftly_desktop::look_glow::accent()
}

/// White of a share, for what lies on glass or on a cover's colour.
pub(crate) fn white(alpha: f32) -> Color {
    color(ON_GLASS).with_alpha(alpha)
}

pub(crate) fn rgb(c: [u8; 3], alpha: f32) -> Color {
    let ch = |v: u8| f32::from(v) / 255.0;
    Color::new(ch(c[0]), ch(c[1]), ch(c[2]), alpha)
}

pub(crate) fn insets(top: f32, leading: f32, bottom: f32, trailing: f32) -> EdgeInsets {
    EdgeInsets {
        top,
        leading,
        bottom,
        trailing,
    }
}

/// `node` at a place of the layer it lies in.
pub(crate) fn at(node: Node, x: f32, y: f32) -> Node {
    node.padding(insets(y, x, 0.0, 0.0))
}

/// Takes the whole width.
pub(crate) fn wide(node: Node, align: Alignment) -> Node {
    node.flex_frame(FlexFrame {
        max_w: Some(f32::INFINITY),
        align: Some(align),
        ..FlexFrame::default()
    })
}

pub(crate) fn tall(node: Node, h: f32, align: Alignment) -> Node {
    node.frame(None, Some(h), align)
}

pub(crate) fn boxed(node: Node, w: f32, h: f32) -> Node {
    node.frame(Some(w), Some(h), Alignment::CENTER)
}

/// `s`, or its longest form with "…" in the middle that `fits`.
fn middle_cut(s: &str, fits: impl Fn(&str) -> bool) -> String {
    if fits(s) {
        return s.to_owned();
    }
    let chars: Vec<char> = s.chars().collect();
    let cut = |keep: usize| {
        let head: String = chars[..keep.div_ceil(2)].iter().collect();
        let tail: String = chars[chars.len() - keep / 2..].iter().collect();
        format!("{}…{}", head.trim_end(), tail.trim_start())
    };
    let (mut fit, mut over) = (0, chars.len());
    while over - fit > 1 {
        let keep = usize::midpoint(fit, over);
        if fits(&cut(keep)) {
            fit = keep;
        } else {
            over = keep;
        }
    }
    cut(fit)
}

/// The run-out of a page under the search field or behind the player.
pub(crate) fn fade(down: bool, height: f32, width: f32) -> Node {
    let g = ground();
    let mut stops = vec![
        (0.0, g),
        (0.45, g.with_alpha(0.8)),
        (1.0, g.with_alpha(0.0)),
    ];
    if !down {
        stops = stops.into_iter().rev().map(|(p, c)| (1.0 - p, c)).collect();
    }
    Node::fixed(width, height).paint(Paint::Stops {
        stops,
        vertical: true,
        radius: 0.0,
    })
}

impl Kit {
    pub(crate) fn text(&self, s: &str, style: TextStyle, c: Colour, lines: usize) -> Node {
        self.text_in(s, style, color(c), lines, false, swiftly_text::Align::Start)
    }

    /// How wide `s` is on one line.
    pub(crate) fn wide(&self, s: &str, style: TextStyle) -> f32 {
        let style = swiftly_text::TextStyle::from(style);
        self.cx
            .measure_text(s, &style, Some(1), swiftly_layout::Proposal::NIL)
            .w
    }

    /// `s` on one line of `width`: where it is too long its middle gives way, so the words at its end stay ("… entfernt").
    pub(crate) fn middle(&self, s: &str, style: TextStyle, width: f32) -> String {
        middle_cut(s, |part| self.wide(part, style) <= width)
    }

    /// Figures of one width: times, numbers.
    pub(crate) fn figures(&self, s: &str, style: TextStyle, c: Colour) -> Node {
        self.text_in(s, style, color(c), 1, true, swiftly_text::Align::Start)
    }

    pub(crate) fn centred(&self, s: &str, style: TextStyle, c: Colour, lines: usize) -> Node {
        self.text_in(
            s,
            style,
            color(c),
            lines,
            false,
            swiftly_text::Align::Center,
        )
    }

    pub(crate) fn text_in(
        &self,
        s: &str,
        style: TextStyle,
        c: Color,
        lines: usize,
        tabular: bool,
        align: swiftly_text::Align,
    ) -> Node {
        let mut st = swiftly_text::TextStyle::from(style);
        if tabular {
            st = st.with_tabular();
        }
        Node::text(&self.cx, s, &st, c, Some(lines), align)
    }

    pub(crate) fn icon(&self, name: &str, pt: f32, c: Colour) -> Node {
        self.icons.node(name, pt, true, color(c))
    }

    /// The song on its way, over the play button: the system's spokes, as on the Mac.
    pub(crate) fn spokes(&self, pt: f32, c: Colour) -> Node {
        self.spin.spokes.set(true);
        let head = self.spin.step.get() / SPOKE_STEPS % SPOKES;
        self.icons.spinner(head, pt, color(c))
    }

    /// Something is on its way (`SwiftlySpinner`).
    pub(crate) fn ring(&self, c: Colour) -> Node {
        self.ring_of(RING, c)
    }

    /// [`Kit::ring`], `side` wide.
    pub(crate) fn ring_of(&self, side: f32, c: Colour) -> Node {
        self.spin.ring.set(true);
        let turn = (self.spin.step.get() % RING_STEPS) as f32 / RING_STEPS as f32;
        swiftly_ui::components::turning_ring(turn, side, color(c))
    }

    pub(crate) fn on(&self, key: &str, what: Do) -> Action {
        self.taps.on(key, what)
    }

    /// A round glass button: flat glass, a white glyph.
    pub(crate) fn glass_button(&self, key: &str, glyph: &str, label: &str, what: Do) -> Node {
        self.glass_disc(key, glyph, label, 40.0, what)
    }

    /// [`Kit::glass_button`] in another size: in the top row it is as tall as the field.
    pub(crate) fn glass_disc(
        &self,
        key: &str,
        glyph: &str,
        label: &str,
        disc: f32,
        what: Do,
    ) -> Node {
        let glass = glass_button(&look_generated::glass::KNOPF, disc, disc / 2.0);
        boxed(self.icon(glyph, 20.0, ON_GLASS), disc, disc)
            .background(glass, Alignment::CENTER)
            .hover_surface(white(0.14), disc / 2.0)
            .on_tap(self.on(key, what))
            .tooltip(label)
            .a11y_label(swiftly_ui::a11y::Role::Button, label)
            .key(key)
    }

    /// The address of a picture that covers `w` by `h` points.
    fn picture(&self, urls: Option<&ImageUrls>, w: f32, h: f32) -> Option<ImageRef> {
        let urls = urls?;
        let pixels = w.max(h) * self.scale;
        let or = |a: &Option<String>, b: &Option<String>| a.clone().or_else(|| b.clone());
        let address = if pixels > 600.0 {
            or(&urls.px1200, &urls.px600)
        } else if pixels > 300.0 {
            or(&urls.px600, &urls.px300)
        } else if pixels > 120.0 {
            or(&urls.px300, &urls.px120)
        } else {
            or(&urls.px120, &urls.px300)
        }?;
        Some(ImageRef {
            address,
            kind: ImageKind::Poster,
            wanted_width: w.round() as u32,
            wanted_height: h.round() as u32,
        })
    }

    /// A square cover; `glyph` stands where there is none.
    pub(crate) fn cover(
        &self,
        urls: Option<&ImageUrls>,
        side: f32,
        radius: f32,
        glyph: &str,
    ) -> Node {
        self.picture_box(urls, (side, side), radius, glyph)
    }

    /// A picture that fills a box of `size`; `glyph` stands where there is none.
    pub(crate) fn picture_box(
        &self,
        urls: Option<&ImageUrls>,
        (w, h): (f32, f32),
        radius: f32,
        glyph: &str,
    ) -> Node {
        let image = self.picture(urls, w, h);
        let hub = self.hub.borrow().clone();
        match hub {
            Some(hub) => hub.node_with_symbol_sized(
                image.as_ref(),
                w,
                h,
                radius,
                glyph,
                (w.min(h) * 0.4).round().min(NO_COVER_MOST),
            ),
            None => Node::rect(color(tone::SURFACE_CONTROL), radius).frame(
                Some(w),
                Some(h),
                Alignment::CENTER,
            ),
        }
    }

    /// Four covers as one picture.
    pub(crate) fn mosaic(&self, four: &[ImageUrls], side: f32, radius: f32) -> Node {
        let cell = side / 2.0;
        let row = |a: usize| {
            Node::hstack(
                Align::Start,
                Some(0.0),
                (a..a + 2)
                    .map(|i| self.cover(four.get(i), cell, 0.0, NO_COVER))
                    .collect(),
            )
        };
        Node::vstack(Align::Start, Some(0.0), vec![row(0), row(2)]).clipped_rounded(radius)
    }

    /// The picture of Lieblingssongs; its glyph takes `share` of it.
    pub(crate) fn heart(&self, side: f32, radius: f32, share: f32) -> Node {
        let glyph = boxed(self.icon("heart.fill", side * share, ON_GLASS), side, side);
        glyph.background(
            Node::fixed(side, side).paint(Paint::Stops {
                stops: vec![(0.0, rgb(HEART[0], 1.0)), (1.0, rgb(HEART[1], 1.0))],
                vertical: true,
                radius,
            }),
            Alignment::CENTER,
        )
    }
}

impl Kit {
    /// A node that is clicked, and reached and pressed from the keyboard. Held it gets lighter or darker, never smaller.
    pub(crate) fn pressable(
        &self,
        node: Node,
        key: &str,
        label: &str,
        corner: f32,
        what: Do,
    ) -> Node {
        let mut look = swiftly_ui::view::FocusLook::tile(corner)
            .scaled(1.0)
            .with_glow(white(0.5));
        look.shadow = None;
        node.on_tap(self.on(key, what))
            .focusable(key, Some(look))
            .press_style(swiftly_ui::PressStyle::Side)
            .a11y_label(swiftly_ui::a11y::Role::Button, label)
            .key(key)
    }

    /// [`Kit::pressable`], or the same look dimmed and without a click while its page does not exist yet.
    pub(crate) fn pressable_if(
        &self,
        built: bool,
        node: Node,
        key: &str,
        label: &str,
        corner: f32,
        what: Do,
    ) -> Node {
        if built {
            self.pressable(node, key, label, corner, what)
        } else {
            node.opacity(touch::STATE_DISABLED_OPACITY, STILL)
                .a11y_label(swiftly_ui::a11y::Role::Text, label)
                .key(key)
        }
    }

    /// A glyph of the floating player in a box of its own, in the accent while what it stands for is on.
    pub(crate) fn bar_glyph(
        &self,
        key: &str,
        glyph: (&str, f32),
        size: (f32, f32),
        label: &str,
        on: bool,
        what: Do,
    ) -> Node {
        let ink = if on { accent() } else { ON_GLASS };
        let mark = self.icon(glyph.0, glyph.1, ink);
        self.bar_mark(key, mark, size, label, on, what)
    }

    /// [`Kit::bar_glyph`] with a mark that is already drawn.
    pub(crate) fn bar_mark(
        &self,
        key: &str,
        mark: Node,
        size: (f32, f32),
        label: &str,
        on: bool,
        what: Do,
    ) -> Node {
        let (w, h) = size;
        self.pressable(boxed(mark, w, h), key, label, h / 2.0, what)
            .press_style(swiftly_ui::PressStyle::Text)
            .tooltip(label)
            .selected(on)
    }

    /// The running mark: the song or playlist that plays. Its waves move while music is heard ([`super::waves`]).
    pub(crate) fn wave(&self, pt: f32) -> Node {
        Node::fixed(pt, pt).paint(swiftly_ui::Paint::Lines(self.waves.lines()))
    }

    /// The white main button, as wide as it is given.
    pub(crate) fn main_button(
        &self,
        key: &str,
        glyph: Option<&str>,
        label: &str,
        what: Option<Do>,
    ) -> Node {
        let ink = tone::SURFACE_BASE;
        let style = sized(touch::TEXT_LABEL_ROW_TITLE, 17.0, 600);
        let mut parts = Vec::new();
        if let Some(glyph) = glyph {
            parts.push(self.icon(glyph, 17.0, ink));
        }
        parts.push(self.text(label, style, ink, 1));
        let body = wide(
            tall(
                Node::hstack(Align::Center, Some(touch::SPACE_SM), parts),
                touch::MUSIC_BUTTON_HEIGHT,
                Alignment::CENTER,
            ),
            Alignment::CENTER,
        )
        .background(
            Node::rect(white(1.0), touch::MUSIC_BUTTON_RADIUS),
            Alignment::CENTER,
        );
        match what {
            Some(what) => self
                .pressable(body, key, label, touch::MUSIC_BUTTON_RADIUS, what)
                .press_style(swiftly_ui::PressStyle::Text),
            None => body
                .opacity(touch::STATE_DISABLED_OPACITY, STILL)
                .a11y_label(swiftly_ui::a11y::Role::Button, label)
                .key(key),
        }
    }

    /// The second button beside the white one: the same size on a quiet surface.
    pub(crate) fn second_button(&self, key: &str, label: &str, what: Option<Do>) -> Node {
        let radius = touch::MUSIC_BUTTON_RADIUS;
        let style = sized(touch::TEXT_LABEL_ROW_TITLE, 17.0, 600);
        let body = wide(
            tall(
                self.text(label, style, tone::TEXT_PRIMARY, 1),
                touch::MUSIC_BUTTON_HEIGHT,
                Alignment::CENTER,
            ),
            Alignment::CENTER,
        )
        .background(
            Node::rect(color(tone::SURFACE_CONTROL), radius),
            Alignment::CENTER,
        );
        match what {
            Some(what) => self
                .pressable(body, key, label, radius, what)
                .press_style(swiftly_ui::PressStyle::Text),
            None => body
                .opacity(touch::STATE_DISABLED_OPACITY, STILL)
                .a11y_label(swiftly_ui::a11y::Role::Button, label)
                .key(key),
        }
    }

    /// A button of a small window: white for the answer, grey for the way back.
    pub(crate) fn window_button(
        &self,
        key: &str,
        label: &str,
        first: bool,
        what: Option<Do>,
        width: f32,
    ) -> Node {
        let (ink, surface) = if first {
            (tone::SURFACE_BASE, white(1.0))
        } else {
            (tone::TEXT_PRIMARY, color(tone::SURFACE_PRESSED))
        };
        let radius = touch::RADIUS_CONTROL;
        let body = self
            .text(label, touch::TEXT_LABEL_BUTTON, ink, 1)
            .frame(
                Some(width),
                Some(touch::SIZE_CONTROL_HEIGHT),
                Alignment::CENTER,
            )
            .background(Node::rect(surface, radius), Alignment::CENTER);
        match what {
            Some(what) => self
                .pressable(body, key, label, radius, what)
                .press_style(swiftly_ui::PressStyle::Text),
            None => body
                .opacity(touch::STATE_DISABLED_OPACITY, STILL)
                .a11y_label(swiftly_ui::a11y::Role::Button, label)
                .key(key),
        }
    }

    /// A chip: a glyph, a word, the small arrow of one that opens a list.
    pub(crate) fn chip(&self, key: &str, chip: &Chip<'_>, what: Do) -> Node {
        let radius = metric::TOOL / 2.0;
        let mut parts = Vec::new();
        if let Some(glyph) = chip.glyph {
            parts.push(self.icon(glyph, 16.0, ON_GLASS));
        }
        parts.push(
            self.text(chip.word, BODY, ON_GLASS, 1)
                .fixed_size(true, true),
        );
        if chip.opens {
            parts.push(self.icon("caret-down", 12.0, tone::TEXT_SECONDARY));
        }
        let ground = if chip.selected {
            Node::rect(color(tone::ACCENT_SELECTION_QUIET), radius)
        } else {
            glass_button(&look_generated::glass::KNOPF, metric::TOOL, radius)
        };
        let body = tall(
            Node::hstack(Align::Center, Some(touch::SPACE_SM), parts).padding(insets(
                0.0,
                touch::SPACE_MD,
                0.0,
                touch::SPACE_MD,
            )),
            metric::TOOL,
            Alignment::CENTER,
        )
        .background(ground, Alignment::CENTER)
        .hover_surface(white(0.08), radius);
        self.pressable(body, key, chip.label, radius, what)
            .selected(chip.selected)
    }

    /// The round button beside the chips; `None` while its work runs.
    pub(crate) fn tool(&self, key: &str, glyph: &str, label: &str, what: Option<Do>) -> Node {
        let disc = metric::TOOL;
        let glass = glass_button(&look_generated::glass::KNOPF, disc, disc / 2.0);
        let mark = if what.is_none() {
            self.ring(ON_GLASS)
        } else {
            self.icon(glyph, metric::TOOL_GLYPH, ON_GLASS)
        };
        let body = boxed(mark, disc, disc)
            .background(glass, Alignment::CENTER)
            .hover_surface(white(0.14), disc / 2.0);
        match what {
            Some(what) => self
                .pressable(body, key, label, disc / 2.0, what)
                .tooltip(label),
            None => body
                .a11y_label(swiftly_ui::a11y::Role::Status, label)
                .key(key),
        }
    }

    /// A quiet word that is a button.
    pub(crate) fn quiet_button(&self, key: &str, label: &str, what: Do) -> Node {
        self.link(key, label, tone::TEXT_SECONDARY, what)
    }

    /// [`Kit::quiet_button`] with a glyph before the word.
    pub(crate) fn quiet_button_with(&self, key: &str, glyph: &str, label: &str, what: Do) -> Node {
        let ink = tone::TEXT_SECONDARY;
        let parts = vec![
            self.icon(glyph, metric::TOOL_GLYPH, ink),
            self.text(label, BODY, ink, 1),
        ];
        let words = Node::hstack(Align::Center, Some(touch::SPACE_SM), parts);
        self.wordy(key, label, words, what)
    }

    /// [`Kit::quiet_button`] in a colour of its own.
    pub(crate) fn link(&self, key: &str, label: &str, ink: Colour, what: Do) -> Node {
        self.wordy(key, label, self.text(label, BODY, ink, 1), what)
    }

    /// A quiet line inside something that is clicked itself: it leads elsewhere, and a line stands under it while the pointer is on
    /// it. As wide as its
    /// words, so beside them the click is the row's.
    pub(crate) fn way(
        &self,
        key: &str,
        line: &str,
        style: TextStyle,
        ink: Color,
        what: Do,
    ) -> Node {
        self.text_in(line, style, ink, 1, false, swiftly_text::Align::Start)
            .toned(swiftly_ui::interact::Tones::new(
                ink,
                color(tone::TEXT_PRIMARY),
            ))
            .overlay(
                Node::rect(ink, 0.0)
                    .frame(None, Some(1.0), Alignment::CENTER)
                    .under_pointer(true),
                Alignment::BOTTOM,
            )
            .hoverable()
            .on_tap(self.on(key, what))
            .press_style(swiftly_ui::PressStyle::Text)
            .cursor(swiftly_ui::Cursor::Pointer)
            .a11y_label(swiftly_ui::a11y::Role::Button, line)
            .key(key)
    }

    /// The line that names the artists of a song: a way to them where the server knows one, else plain words.
    pub(crate) fn artists(
        &self,
        key: &str,
        line: &str,
        of: &[ArtistRef],
        style: TextStyle,
        ink: Color,
    ) -> Node {
        if of.iter().any(|a| a.id.is_some()) {
            let key = format!("{key}:artists");
            self.way(
                &key,
                line,
                style,
                ink,
                Do::Artists(of.to_vec(), key.clone()),
            )
        } else {
            self.text_in(line, style, ink, 1, false, swiftly_text::Align::Start)
        }
    }

    fn wordy(&self, key: &str, label: &str, words: Node, what: Do) -> Node {
        let body = tall(
            words.padding(insets(0.0, touch::SPACE_MD, 0.0, touch::SPACE_MD)),
            touch::SIZE_CONTROL_HEIGHT,
            Alignment::CENTER,
        );
        self.pressable(body, key, label, touch::RADIUS_SMALL, what)
            .press_style(swiftly_ui::PressStyle::Text)
    }
}

/// What a chip says.
pub(crate) struct Chip<'a> {
    pub glyph: Option<&'a str>,
    pub word: &'a str,
    /// For a screen reader: what the word is about.
    pub label: &'a str,
    pub selected: bool,
    /// It opens a list.
    pub opens: bool,
}

/// Whether four different covers are there for a mosaic.
pub(crate) fn shows_four(images: &[ImageUrls]) -> bool {
    images.len() >= 4 && (0..4).all(|i| (0..i).all(|k| images[i] != images[k]))
}

/// The glass of the player: the page blurred under a dark tint, in no colour of the cover, with a hairline around it. Flat: no
/// shadow, no bulge.
pub(crate) fn player_glass(w: f32, h: f32, radius: f32) -> Node {
    /// The Mac's `.ultraThinMaterial` with `glassMini` over it, as one layer: it lifts a dark page and calms a bright cover.
    /// Measured on the built Mac app: 10 becomes 25, 26 becomes 31.
    const MATERIAL: ([u8; 3], f32) = ([0x21, 0x21, 0x22], 0.66);
    let edge = Paint::Stroke {
        color: glass_color(look_generated::glass_colour::MINI_EDGE),
        width: 1.0,
        radius,
    };
    Node::fixed(w, h)
        .paint(Paint::BlurSaturated {
            blur: 2.0 * look_generated::blur::MINI_PLAYER.sigma as f32,
            saturation: look_generated::blur::MINI_PLAYER.saturate as f32,
            tint: rgb(MATERIAL.0, MATERIAL.1),
            radius,
        })
        .overlay(Node::fixed(w, h).paint(edge), Alignment::CENTER)
}

/// The style of a token with another size or weight.
pub(crate) fn sized(mut style: TextStyle, size: f32, weight: u16) -> TextStyle {
    style.size = size;
    style.weight = weight;
    style
}

/// What stands where music has no picture, on every place that shows one: the bars (`NoCover.music`).
pub(crate) const NO_COVER: &str = "audio-lines";
/// The spinner beside nothing else.
pub(crate) const SPINNER: f32 = 20.0;
/// `SwiftlyPartsTheme.spinner`.
pub(crate) const RING: f32 = 18.0;
/// `SwiftlyPartsTheme.spinnerSmall`.
pub(crate) const RING_SMALL: f32 = 14.0;
/// The largest it gets.
const NO_COVER_MOST: f32 = 28.0;

pub(crate) const TITLE: TextStyle = touch::TEXT_LABEL_ROW_TITLE;
pub(crate) const QUIET: TextStyle = touch::TEXT_CAPTION_DEFAULT;
pub(crate) const BODY: TextStyle = touch::TEXT_BODY_DEFAULT;
pub(crate) const HEADING: TextStyle = touch::TEXT_HEADING_RAIL;

/// A change that needs no movement.
pub(crate) const STILL: Motion = Motion::Instant;

#[cfg(test)]
mod middle_tests {
    use super::middle_cut;

    #[test]
    fn a_long_title_gives_way_and_the_word_stays() {
        let long = "„3. Satz: Ein sehr langer Liedtitel über das Meer und die Heimkehr“ entfernt";
        let cut = middle_cut(long, |s| s.chars().count() <= 40);
        assert!(
            cut.starts_with("„3. Satz") && cut.ends_with("“ entfernt"),
            "{cut}"
        );
        assert!((38..=40).contains(&cut.chars().count()), "{cut}");
        assert_eq!(
            middle_cut("„Echo 1“ entfernt", |s| s.chars().count() <= 40),
            "„Echo 1“ entfernt"
        );
        assert_eq!(middle_cut(long, |_| false), "…");
    }
}
