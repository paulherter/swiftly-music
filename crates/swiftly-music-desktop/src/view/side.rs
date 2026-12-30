//! The column at the right edge: the running song, its lyrics or the queue, as the two glyphs in the player say. It stands free
//! under the top row and over the player; only a narrow window lays it over the page.

use std::sync::Arc;

use swiftly_design::tokens_generated::{color as tone, touch};
use swiftly_layout::{Align, Alignment, Axis, Size};
use swiftly_music_vm as vm;
use swiftly_render::Color;
use swiftly_text::LineHeight;
use swiftly_ui::components::{ON_GLASS, color};
use swiftly_ui::view::ScrollFade;
use swiftly_ui::{Motion, Node, Paint, PressStyle, feel};

use super::kit::{self, Dragged, Kit};
use super::tile;
use super::{Do, MainShown, player_bar};
use crate::metric::{self, Layout};
use crate::nav::Route;

/// The column on the screen, for the desk: its surface, the lines and the songs that scroll.
pub(crate) const BODY: &str = "side-body";
/// See [`BODY`].
pub(crate) const LYRICS: &str = "side-lyrics";
/// See [`BODY`].
pub(crate) const QUEUE: &str = "side-queue";
/// The songs themselves, which move under [`QUEUE`].
pub(crate) const QUEUE_LIST: &str = "side-queue-list";

/// The page about the song, which scrolls.
pub(crate) const SONG: &str = "side-about";

/// `WideSideColumn`: its surface and hairline, the margin of lines and rows, and that of the song's page.
const FILL: f32 = 0.06;
const HAIRLINE: f32 = 0.14;
const SIDE: f32 = touch::SPACE_LG;
const INSET: f32 = touch::SPACE_SM;
/// The small song stands as far from the upper edge as from the sides; the lines run out in that strip.
const TOP: f32 = touch::SPACE_LG;
/// The small song over lyrics and queue.
const SMALL_COVER: f32 = 56.0;
const HEAD_SONG: f32 = TOP + SMALL_COVER + touch::SPACE_SM;

/// The lyrics (`LyricsPane`): type, and how light a line is.
const LINE: f32 = 26.0;
const LINE_GAP: f32 = LINE * 0.86;
const PAUSE: f32 = LINE * 0.75;
/// The running line stands this far down the pane.
pub(crate) const FOCUS: f32 = 0.33;
const SUNG: f32 = 0.5;
const COMING: f32 = 0.62;
/// "Text von LrcLib": its room, and how far it stands over the pane's end.
const SOURCE_BAND: f32 = 84.0;
const SOURCE: f32 = 60.0;
/// The bars of a text that loads: the widths of three verses.
const BARS: [(f32, f32); 3] = [(0.78, 0.92), (0.67, 0.97), (0.86, 0.6)];

/// The queue (`QueueMetric`).
const HEAD: f32 = 40.0;
const HEAD_TYPE: f32 = 14.0;
pub(crate) const ROW: f32 = 58.0;
const TRAIL: f32 = 72.0;
const COVER: f32 = 48.0;
const GRIP: f32 = 44.0;
const GRIP_GLYPH: f32 = 20.0;
/// A surface of a row reaches this far beyond its content.
const REACH: f32 = touch::SPACE_SM;
const ROW_CORNER: f32 = metric::CORNER;
/// The lifted song (`QueueMetric.card`).
const CARD: [u8; 3] = [0x3A, 0x3A, 0x3E];
/// The offer to take a removal back, over the pane's end.
const UNDO: f32 = 16.0;

/// The page about the song.
const SONG_TITLE: f32 = 21.0;
const SONG_HEADING: f32 = 15.0;
const CARD_LINES: usize = 4;
const CARD_LINE: f32 = 17.0;
const CARD_FILL: f32 = 0.07;
const CARD_AHEAD: f32 = 0.4;
const CARD_GAP: f32 = 6.0;
const CHEVRON: f32 = 14.0;
/// A row or the card under the pointer.
const HOVER: f32 = 0.09;

/// What the column shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Pane {
    Song,
    Lyrics,
    Queue,
}

impl Pane {
    /// The word it is kept under from one start to the next.
    pub fn word(self) -> &'static str {
        match self {
            Self::Song => "song",
            Self::Lyrics => "lyrics",
            Self::Queue => "queue",
        }
    }

    /// The pane of a kept word; anything else is the song.
    pub fn of(word: Option<&str>) -> Self {
        match word {
            Some("lyrics") => Self::Lyrics,
            Some("queue") => Self::Queue,
            _ => Self::Song,
        }
    }
}

/// A part of the player that is compared by identity: the core hands out the same one until something changed.
pub(crate) struct Same<T>(pub Arc<T>);

impl<T> Clone for Same<T> {
    fn clone(&self) -> Self {
        Self(Arc::clone(&self.0))
    }
}

impl<T> PartialEq for Same<T> {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

/// What the lyrics show.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Words {
    /// A text that comes at once shows no bars before it.
    Quiet,
    Bars,
    Text,
    None,
    Failed,
}

/// A song of the queue under the hand, or on its way from there into its new place.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Lifted {
    pub from: usize,
    pub to: usize,
    /// Its top in the column.
    pub y: f32,
    pub lands: bool,
}

/// The open column.
#[derive(Clone, PartialEq)]
pub(crate) struct SideShown {
    pub pane: Pane,
    /// It lies over the page, which must not show through.
    pub over: bool,
    pub lyrics: Same<vm::LyricsPart>,
    pub words: Words,
    /// The line that is sung, or that would be at the place the time line is dragged to.
    pub line: Option<usize>,
    pub queue: Same<vm::QueuePart>,
    /// The song is another device's.
    pub mirrored: bool,
    pub lifted: Option<Lifted>,
}

/// The songs that are still to come.
pub(crate) fn upcoming(queue: &vm::QueuePart) -> impl Iterator<Item = &Arc<vm::QueueRow>> {
    queue
        .rows
        .iter()
        .filter(|r| r.place == vm::RowPlace::Upcoming)
}

pub(crate) fn column(kit: &Kit, m: &MainShown, s: &SideShown, lay: &Layout) -> Node {
    let (y, h) = lay.column();
    let w = metric::COLUMN;
    let radius = metric::CORNER_AREA;
    let whole = |node: Node| node.frame(Some(w), Some(h), Alignment::TOP_LEADING);
    let (pane, key) = match s.pane {
        Pane::Song => (song(kit, m, s, (w, h)), "side-pane:song"),
        Pane::Lyrics => (lyrics(kit, m, s, w, h), "side-pane:lyrics"),
        Pane::Queue => (queue(kit, m, s, w, h, y), "side-pane:queue"),
    };
    let mut layers = Vec::new();
    if s.over {
        layers.push(whole(Node::rect(kit::ground(), radius)).key("side-ground"));
    }
    layers.push(whole(Node::rect(kit::white(FILL), radius)).key("side-fill"));
    layers.push(
        whole(pane)
            .appear_after_first_build()
            .appear_from(1.0, 0.0)
            .exit_to(1.0, 0.0)
            .opacity(1.0, feel::select())
            .key(key),
    );
    layers.push(
        whole(Node::fixed(w, h).paint(Paint::Stroke {
            color: kit::white(HAIRLINE),
            width: 1.0,
            radius,
        }))
        .key("side-edge"),
    );
    let body = whole(Node::zstack(Alignment::TOP_LEADING, layers))
        .clipped_rounded(radius)
        .cursor(swiftly_ui::Cursor::Arrow)
        // A click beside the lines and songs stays in the column.
        .on_tap_silent(kit.on(BODY, Do::Hold))
        .key(BODY);
    let place = kit::at(body, lay.width - w - metric::EDGE, y);
    if s.over {
        // It slides in from the edge of the window, its margin included.
        let way = w + metric::EDGE;
        place
            .offset(0.0, 0.0, feel::change())
            .appear_after_first_build()
            .appear_offset(way, 0.0)
            .exit_offset(way, 0.0)
            .key("side-over")
    } else {
        place.key("side")
    }
}

/// Title and artist of the running song, each a way of its own, with the plus beside them.
fn words(kit: &Kit, m: &MainShown, size: f32, weight: u16) -> Node {
    let parts = vec![
        kit::wide(
            player_bar::names(kit, m, "side", kit::sized(kit::TITLE, size, weight), 2.0),
            Alignment::LEADING,
        )
        .layout_priority(1.0),
        player_bar::plus(kit, m, "side-plus"),
    ];
    Node::hstack(Align::Center, Some(0.0), parts)
}

/// The running song over lyrics and queue: its small cover and its words.
fn small_song(kit: &Kit, m: &MainShown, w: f32) -> Node {
    let cover = kit.cover(
        m.now.cover.as_ref(),
        SMALL_COVER,
        metric::CORNER,
        kit::NO_COVER,
    );
    Node::hstack(
        Align::Center,
        Some(touch::SPACE_MD),
        vec![
            cover,
            words(kit, m, kit::TITLE.size, 600).layout_priority(1.0),
        ],
    )
    .padding(kit::insets(
        TOP,
        SIDE,
        touch::SPACE_SM,
        SIDE - touch::SPACE_SM,
    ))
    .frame(Some(w), Some(HEAD_SONG), Alignment::TOP_LEADING)
}

// ---- the song ------------------------------------------------------------------------------------------------------

/// The cover as wide as the column, its words, a look into the lyrics, its album and who plays.
fn song(kit: &Kit, m: &MainShown, s: &SideShown, (w, h): (f32, f32)) -> Node {
    let inner = w - 2.0 * INSET;
    let mut parts = vec![
        kit.cover(m.now.cover.as_ref(), inner, metric::CORNER, kit::NO_COVER),
        words(kit, m, SONG_TITLE, 700)
            .padding(kit::insets(
                touch::SPACE_MD,
                touch::SPACE_SM,
                touch::SPACE_MD,
                0.0,
            ))
            .frame(Some(inner), None, Alignment::LEADING),
    ];
    parts.extend(card(kit, s, inner));
    parts.extend(about(kit, m, inner));
    let list = Node::vstack(Align::Start, Some(0.0), parts).padding(kit::insets(
        INSET,
        INSET,
        touch::SPACE_LG,
        INSET,
    ));
    // The corner of the column cuts it, as on the Mac: a row at the end stands there in part, not gone.
    Node::scroll(Axis::Vertical, None, list).key(SONG).frame(
        Some(w),
        Some(h),
        Alignment::TOP_LEADING,
    )
}

/// The line that is sung and the next ones on a soft card; a click opens the lyrics. A song without a text has none.
fn card(kit: &Kit, s: &SideShown, w: f32) -> Option<Node> {
    if s.words != Words::Text {
        return None;
    }
    let part = &s.lyrics.0;
    let synced = part.state == vm::LyricsState::Synced;
    let last = part.lines.len().saturating_sub(CARD_LINES);
    let first = s.line.unwrap_or(0).min(last);
    let word = swiftly_l10n::tr("Songtext");
    let quiet = kit::sized(kit::QUIET, kit::QUIET.size, 600);
    let head = Node::hstack(
        Align::Center,
        Some(0.0),
        vec![
            kit.text(word, quiet, tone::TEXT_SECONDARY, 1),
            Node::rest(),
            kit.icon("caret-right", CHEVRON, tone::TEXT_SECONDARY),
        ],
    )
    .padding(kit::insets(0.0, 0.0, touch::SPACE_XS, 0.0));
    let mut lines = vec![head];
    let style = kit::sized(kit::TITLE, CARD_LINE, 600);
    lines.extend(
        (part.lines.iter().enumerate())
            .skip(first)
            .take(CARD_LINES)
            .map(|(i, line)| {
                let lit = !synced || s.line == Some(i);
                let said = if line.text.is_empty() {
                    "♪"
                } else {
                    &line.text
                };
                kit.text(said, style, ON_GLASS, 1)
                    .opacity(if lit { 1.0 } else { CARD_AHEAD }, feel::change())
                    .key(format!("side-card:{i}").as_str())
            }),
    );
    let radius = metric::CORNER;
    let body = Node::vstack(Align::Start, Some(CARD_GAP), lines)
        .padding(kit::insets(SIDE, SIDE, SIDE, SIDE))
        .frame(Some(w), None, Alignment::LEADING)
        .background(Node::rect(kit::white(CARD_FILL), radius), Alignment::CENTER);
    Some(
        kit.pressable(body, "side-card", word, radius, Do::Pane(Pane::Lyrics))
            .press_style(PressStyle::Row)
            .hover_surface(kit::white(HOVER), radius),
    )
}

/// The song's album and everyone on it who has a page.
fn about(kit: &Kit, m: &MainShown, w: f32) -> Vec<Node> {
    let now = &m.now;
    let mut rows = Vec::new();
    if let (Some(id), Some(album)) = (&now.album_id, now.album.as_ref().filter(|a| !a.is_empty())) {
        let cover = kit.cover(
            now.cover.as_ref(),
            COVER,
            touch::RADIUS_SMALL,
            kit::NO_COVER,
        );
        let kind = swiftly_l10n::tr("Album");
        rows.push(way(kit, cover, (album, kind), Route::Album(id.clone()), w));
    }
    for artist in &now.artists {
        if let Some(id) = &artist.id {
            let face = kit.cover(None, COVER, COVER / 2.0, "user");
            let kind = swiftly_l10n::tr("Künstler");
            rows.push(way(
                kit,
                face,
                (&artist.name, kind),
                Route::Artist(id.clone()),
                w,
            ));
        }
    }
    if rows.is_empty() {
        return rows;
    }
    let title = swiftly_l10n::tr("Über den Song");
    let style = kit::sized(kit::TITLE, SONG_HEADING, 700);
    let mut out = vec![
        kit.text(title, style, ON_GLASS, 1)
            .a11y_label(swiftly_ui::a11y::Role::Heading, title)
            .padding(kit::insets(
                touch::SPACE_XL,
                touch::SPACE_SM,
                touch::SPACE_XS,
                touch::SPACE_SM,
            )),
    ];
    out.append(&mut rows);
    out
}

/// A row of the column: a picture, a name, a quiet line, an arrow; lit under the pointer.
fn way(kit: &Kit, picture: Node, (name, kind): (&str, &str), to: Route, w: f32) -> Node {
    let radius = metric::CORNER;
    let lines = vec![
        kit.text(name, kit::TITLE, ON_GLASS, 1),
        kit.text(kind, kit::QUIET, tone::TEXT_SECONDARY, 1),
    ];
    let body = Node::hstack(
        Align::Center,
        Some(touch::SPACE_MD),
        vec![
            picture,
            kit::wide(
                Node::vstack(Align::Start, Some(2.0), lines),
                Alignment::LEADING,
            )
            .layout_priority(1.0),
            kit.icon("caret-right", CHEVRON, tone::TEXT_SECONDARY),
        ],
    )
    .padding(kit::insets(0.0, touch::SPACE_SM, 0.0, touch::SPACE_SM))
    .frame(Some(w), Some(ROW), Alignment::LEADING);
    let key = format!("side-way:{to:?}");
    kit.pressable(
        body,
        &key,
        &tile::spoken(name, Some(kind)),
        radius,
        Do::Open(to),
    )
    .press_style(PressStyle::Row)
    .hover_surface(kit::white(HOVER), radius)
}

/// A list of `size`; its rows themselves run out at the ends, over `depth`.
fn scroll(list: Node, key: &str, depth: f32, size: (f32, f32)) -> Node {
    Node::scroll(Axis::Vertical, None, list)
        .key(key)
        .scroll_fade(ScrollFade {
            ground: Color::CLEAR,
            depth,
            travel: depth / 2.0,
        })
        .frame(Some(size.0), Some(size.1), Alignment::TOP_LEADING)
}

// ---- lyrics --------------------------------------------------------------------------------------------------------

/// The key of a line, for the desk that brings it to its place.
pub(crate) fn line_key(index: usize) -> String {
    format!("lyric:{index}")
}

fn lyrics(kit: &Kit, m: &MainShown, s: &SideShown, w: f32, h: f32) -> Node {
    let inner = w - 2.0 * SIDE;
    let node = match s.words {
        Words::Quiet => Node::fixed(w, h),
        Words::Bars => bars(inner).padding(kit::insets(HEAD_SONG, 0.0, 0.0, 0.0)),
        Words::Text => return text(kit, m, s, w, h),
        Words::None => message(kit, swiftly_l10n::tr("Kein Songtext"), None, inner, h),
        Words::Failed => {
            let again = swiftly_l10n::tr("Erneut versuchen");
            let button = kit.window_button(
                "lyrics-again",
                again,
                false,
                Some(Do::Player(vm::PlayerIntent::RetryLyrics)),
                180.0,
            );
            let title = swiftly_l10n::tr("Text nicht geladen");
            message(kit, title, Some(button), inner, h)
        }
    };
    // Nothing to scroll: the small song stands by itself.
    Node::zstack(
        Alignment::TOP_LEADING,
        vec![
            node.frame(Some(w), Some(h), Alignment::TOP),
            small_song(kit, m, w),
        ],
    )
}

/// What an empty queue says. The queue of another device is not known here.
fn no_queue(mirrored: bool) -> &'static str {
    if mirrored {
        swiftly_l10n::tr("Was danach kommt, zeigt das Gerät, auf dem der Song läuft.")
    } else {
        swiftly_l10n::tr("Danach kommt nichts mehr")
    }
}

fn message(kit: &Kit, title: &str, button: Option<Node>, inner: f32, h: f32) -> Node {
    let mut rows = vec![
        kit.centred(title, touch::TEXT_HEADING_CATEGORY, ON_GLASS, 4)
            .a11y_label(swiftly_ui::a11y::Role::Status, title),
    ];
    rows.extend(button);
    Node::vstack(Align::Center, Some(touch::SPACE_LG), rows).frame(
        Some(inner),
        Some(h),
        Alignment::CENTER,
    )
}

fn bars(inner: f32) -> Node {
    let bar = |share: f32| {
        let h = LINE * 0.6;
        Node::rect(kit::white(0.12), h / 2.0).frame(Some(inner * share), Some(h), Alignment::CENTER)
    };
    let verses = BARS
        .iter()
        .map(|&(a, b)| Node::vstack(Align::Start, Some(LINE * 0.5), vec![bar(a), bar(b)]))
        .collect();
    Node::vstack(Align::Start, Some(LINE_GAP * 1.5), verses)
        .padding(kit::insets(touch::SPACE_LG, 0.0, 0.0, 0.0))
        .frame(Some(inner), None, Alignment::TOP_LEADING)
        .a11y_label(swiftly_ui::a11y::Role::Status, swiftly_l10n::tr("Lädt"))
}

/// How light a line stands beside the one that is sung.
fn level(index: usize, current: Option<usize>) -> f32 {
    match current {
        Some(now) if index == now => 1.0,
        Some(now) if index < now => SUNG,
        _ => COMING,
    }
}

fn text(kit: &Kit, m: &MainShown, s: &SideShown, w: f32, h: f32) -> Node {
    let inner = w - 2.0 * SIDE;
    let part = &s.lyrics.0;
    let synced = part.state == vm::LyricsState::Synced;
    let style = swiftly_text::TextStyle::from(kit::sized(kit::TITLE, LINE, 700))
        .with_line_height(LineHeight::MetricsPlus(1.8));
    let lines = part
        .lines
        .iter()
        .enumerate()
        .map(|(i, line)| {
            let key = line_key(i);
            if line.text.trim().is_empty() {
                return Node::fixed(inner, PAUSE).key(key.as_str());
            }
            let node = Node::text(
                &kit.cx,
                &line.text,
                &style,
                color(ON_GLASS),
                None,
                swiftly_text::Align::Start,
            )
            .frame(Some(inner), None, Alignment::LEADING);
            if !synced {
                return node.key(key.as_str());
            }
            node.on_tap(kit.on(&key, Do::Lyric(i)))
                .press_style(PressStyle::Text)
                .cursor(swiftly_ui::Cursor::Pointer)
                .a11y_label(swiftly_ui::a11y::Role::Button, line.text.as_str())
                .selected(s.line == Some(i))
                .opacity(level(i, s.line), feel::change())
                .key(key.as_str())
        })
        .collect();
    let foreign = part.source == Some(vm::LyricsOrigin::LrcLib);
    let seen = if foreign {
        (h - SOURCE_BAND).max(0.0)
    } else {
        h
    };
    // The last line can reach the place of the running one.
    let end = if synced { seen * (1.0 - FOCUS) } else { TRAIL };
    let lines = Node::vstack(Align::Start, Some(LINE_GAP), lines).padding(kit::insets(
        touch::SPACE_LG,
        SIDE,
        end,
        SIDE,
    ));
    // The small song scrolls with the lines.
    let list = Node::vstack(Align::Start, Some(0.0), vec![small_song(kit, m, w), lines]);
    let mut layers = vec![scroll(list, LYRICS, TOP, (w, seen))];
    if foreign {
        let said = kit.text_in(
            swiftly_l10n::tr("Text von LrcLib"),
            kit::QUIET,
            kit::white(0.6),
            1,
            false,
            swiftly_text::Align::Start,
        );
        layers.push(kit::at(said, SIDE, h - SOURCE));
    }
    Node::zstack(Alignment::TOP_LEADING, layers).frame(Some(w), Some(h), Alignment::TOP_LEADING)
}

// ---- the queue -----------------------------------------------------------------------------------------------------

/// How far a row steps aside for the lifted one.
fn aside(index: usize, lifted: Option<Lifted>) -> f32 {
    match lifted {
        Some(l) if l.from < index && index <= l.to => -ROW,
        Some(l) if l.to <= index && index < l.from => ROW,
        _ => 0.0,
    }
}

/// `top`: the column's upper edge in the window, from which the lifted song is measured.
fn queue(kit: &Kit, m: &MainShown, s: &SideShown, w: f32, h: f32, top: f32) -> Node {
    let rows: Vec<_> = upcoming(&s.queue.0).cloned().collect();
    let head = Node::vstack(
        Align::Start,
        Some(0.0),
        vec![small_song(kit, m, w), queue_head(kit, !rows.is_empty(), w)],
    );
    let mut layers = Vec::new();
    if rows.is_empty() {
        layers.push(head);
        let room = w - 2.0 * SIDE;
        let title = no_queue(s.mirrored);
        layers.push(kit::at(message(kit, title, None, room, h), SIDE, 0.0));
    } else {
        let lifted = s.lifted;
        let held = lifted.and_then(|l| rows.get(l.from).cloned());
        let (kit2, count) = (kit.clone(), rows.len());
        let list = Node::lazy_stack(
            Axis::Vertical,
            0.0,
            count,
            Size::new(w, ROW),
            0.0,
            TRAIL,
            move |i| {
                let Some(row) = rows.get(i) else {
                    return Node::fixed(w, ROW);
                };
                // Once the song is in its place the list is in the new order, and no row moves any more.
                let motion = if lifted.is_some() {
                    feel::change()
                } else {
                    Motion::Instant
                };
                let away = lifted.is_some_and(|l| l.from == i);
                queue_row(&kit2, row, w)
                    .opacity(if away { 0.0 } else { 1.0 }, kit::STILL)
                    .offset(0.0, aside(i, lifted), motion)
                    .key(format!("queue-place:{}", row.entry).as_str())
            },
        )
        .key(QUEUE_LIST);
        let all = Node::vstack(Align::Start, Some(0.0), vec![head, list]);
        layers.push(scroll(all, QUEUE, TOP, (w, h)));
        if let (Some(l), Some(row)) = (lifted, held) {
            let motion = if l.lands {
                feel::change()
            } else {
                Motion::Instant
            };
            layers.push(
                queue_face(kit, &row, w)
                    .background(
                        Node::rect(kit::rgb(CARD, 1.0), ROW_CORNER).padding(kit::insets(
                            0.0,
                            SIDE - REACH,
                            0.0,
                            SIDE - REACH,
                        )),
                        Alignment::CENTER,
                    )
                    .a11y_hidden()
                    .offset(0.0, l.y - top, motion)
                    .key("queue-lifted"),
            );
        }
    }
    if let Some(text) = undo_text(&s.queue.0) {
        let height = touch::SIZE_CONTROL_HEIGHT;
        layers.push(
            kit::at(undo(kit, &text, w - 2.0 * SIDE), SIDE, h - UNDO - height)
                .reveal_as("queue-undo"),
        );
    }
    Node::zstack(Alignment::TOP_LEADING, layers).frame(Some(w), Some(h), Alignment::TOP_LEADING)
}

fn undo(kit: &Kit, text: &str, width: f32) -> Node {
    let word = swiftly_l10n::tr("Rückgängig");
    let back = Do::Player(vm::PlayerIntent::RestoreRemoved);
    let button = kit
        .pressable(
            kit::tall(
                kit.text(word, touch::TEXT_LABEL_TILE, ON_GLASS, 1)
                    .fixed_size(true, true),
                touch::SIZE_CONTROL_HEIGHT,
                Alignment::CENTER,
            ),
            "queue-restore",
            word,
            touch::RADIUS_SMALL,
            back,
        )
        .press_style(PressStyle::Text);
    let room = width
        - 2.0 * touch::SPACE_LG
        - 2.0 * touch::SPACE_MD
        - kit.wide(word, touch::TEXT_LABEL_TILE);
    let line = kit.middle(text, kit::BODY, room);
    Node::hstack(
        Align::Center,
        Some(touch::SPACE_MD),
        vec![
            kit.text(&line, kit::BODY, ON_GLASS, 1).layout_priority(1.0),
            Node::spacer_min(0.0).layout_priority(-1.0),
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
        Node::rect(kit::rgb(CARD, 1.0), ROW_CORNER),
        Alignment::CENTER,
    )
    .on_tap_silent(kit.on("queue-undo-ground", Do::Hold))
    .a11y_label(swiftly_ui::a11y::Role::Status, text)
}

fn queue_head(kit: &Kit, filled: bool, w: f32) -> Node {
    let title = swiftly_l10n::tr("Als Nächstes (Warteschlange)");
    let mut parts = vec![
        kit.text(
            title,
            kit::sized(kit::QUIET, HEAD_TYPE, 600),
            tone::TEXT_SECONDARY,
            1,
        )
        .a11y_label(swiftly_ui::a11y::Role::Heading, title)
        .layout_priority(1.0),
        Node::rest(),
    ];
    if filled {
        let word = swiftly_l10n::tr("Leeren");
        let body = kit::tall(
            kit.text_in(
                word,
                kit::sized(kit::QUIET, HEAD_TYPE, 400),
                color(tone::TEXT_SECONDARY),
                1,
                false,
                swiftly_text::Align::Start,
            )
            .fixed_size(true, true),
            HEAD,
            Alignment::CENTER,
        );
        let clear = Do::Player(vm::PlayerIntent::ClearUpcoming);
        parts.push(
            kit.pressable(body, "queue-clear", word, touch::RADIUS_SMALL, clear)
                .press_style(PressStyle::Text),
        );
    }
    Node::hstack(Align::Center, Some(touch::SPACE_SM), parts)
        .padding(kit::insets(0.0, SIDE, 0.0, SIDE))
        .frame(Some(w), Some(HEAD), Alignment::LEADING)
}

fn queue_row(kit: &Kit, row: &vm::QueueRow, w: f32) -> Node {
    let entry = row.entry;
    let key = format!("queue:{entry}");
    let hover = Node::flexible()
        .hover_surface(kit::white(0.08), ROW_CORNER)
        .padding(kit::insets(0.0, SIDE - REACH, 0.0, SIDE - REACH));
    let play = Do::Player(vm::PlayerIntent::PlayFromQueue(entry));
    let label = tile::spoken(&row.title, row.artist.as_deref());
    let song = kit
        .pressable(
            queue_face(kit, row, w).background(hover, Alignment::CENTER),
            &key,
            &label,
            ROW_CORNER,
            play,
        )
        .press_style(PressStyle::Row)
        .on_secondary(kit.on(&format!("{key}:menu"), Do::QueueMenu(entry)));
    // Taken at the grip the song moves; anywhere else a click plays it.
    let grip = Node::fixed(GRIP, ROW)
        .cursor(swiftly_ui::Cursor::Grab)
        .on_pan(
            Some(Axis::Vertical),
            kit.drags.on(&format!("{key}:grip"), Dragged::Queued(entry)),
        )
        .a11y_hidden()
        .key(format!("{key}:grip").as_str());
    song.overlay(
        grip.padding(kit::insets(0.0, 0.0, 0.0, SIDE - (GRIP - GRIP_GLYPH) / 2.0)),
        Alignment::TRAILING,
    )
}

/// Cover, title, artist and the three lines of the grip: the row and the lifted card show the same.
fn queue_face(kit: &Kit, row: &vm::QueueRow, w: f32) -> Node {
    let title = kit::sized(kit::TITLE, 15.0, 600);
    let mut lines = vec![kit.text(&row.title, title, ON_GLASS, 1)];
    if let Some(artist) = row.artist.as_ref().filter(|a| !a.is_empty()) {
        let key = format!("queue:{}", row.entry);
        lines.push(kit.artists(&key, artist, &row.artists, kit::QUIET, kit::white(0.7)));
    }
    let grip = kit.icons.node("equals", GRIP_GLYPH, true, kit::white(0.6));
    Node::hstack(
        Align::Center,
        Some(touch::SPACE_MD),
        vec![
            kit.cover(
                row.cover.as_ref(),
                COVER,
                touch::RADIUS_SMALL,
                kit::NO_COVER,
            ),
            Node::vstack(Align::Start, Some(2.0), lines).layout_priority(1.0),
            Node::rest(),
            grip,
        ],
    )
    .padding(kit::insets(0.0, SIDE, 0.0, SIDE))
    .frame(Some(w), Some(ROW), Alignment::LEADING)
}

/// The song that left the queue, and the way back.
pub(crate) fn undo_text(queue: &vm::QueuePart) -> Option<String> {
    let title = queue.undo_title.as_ref()?;
    let count = i64::try_from(queue.undo_count).unwrap_or(i64::MAX);
    // Several, or cleared: the core names only the first song, all of them come back.
    Some(if count > 1 {
        swiftly_l10n::plural(
            "%lld Songs entfernt",
            count,
            &[swiftly_l10n::Arg::Int(count)],
        )
    } else if title.is_empty() {
        swiftly_l10n::tr("Aus der Warteschlange entfernt").to_owned()
    } else {
        swiftly_l10n::t_args("„%@“ entfernt", &[swiftly_l10n::Arg::Str(title.clone())])
    })
}
