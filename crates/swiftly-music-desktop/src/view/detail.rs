//! The one frame of every page with a head: album, playlist, Lieblingssongs, mix, artist. The head stands over the list: the
//! picture at the left, name and buttons beside it, ending where the picture ends.

use swiftly_design::Colour;
use swiftly_design::tokens_generated::{color as tone, touch};
use swiftly_l10n::Arg;
use swiftly_layout::{Align, Alignment, Axis, FlexFrame};
use swiftly_music::model::ArtistRef;
use swiftly_music::offline::DownloadState;
use swiftly_music_vm as vm;
use swiftly_ui::a11y::{A11yNode, Role};
use swiftly_ui::{Node, PressStyle};

use super::kit::{self, Chip, Kit};
use super::outside::{self, Block};
use super::{Do, SCROLL, states, tile};
use crate::metric::{self, Layout};
use crate::nav::Route;

/// "Mehr" of the page.
pub(crate) const MORE: &str = "page-more";

/// Who made it, under the name.
pub(crate) const NAMES: &str = "page-artists";

/// The sleeve (`SleeveMetric`).
const LINE_GAP: f32 = 3.0;
const FACT_GAP: f32 = 4.0;
const BUTTON_GAP: f32 = 17.0;
/// The heart's glyph on the picture of Lieblingssongs.
const HEART: f32 = 0.35;
/// The glyph of an action, and its word under it (`SwiftlyPartsTheme`).
const GLYPH: f32 = 20.0;
const WORD_GAP: f32 = 5.0;

/// The picture of a head.
#[derive(Clone)]
pub(crate) enum Art {
    Cover(Option<vm::ImageUrls>),
    /// Up to four covers as one.
    Mosaic(Vec<vm::ImageUrls>),
    Heart,
    /// An artist.
    Round(Option<vm::ImageUrls>),
}

/// What stands at the head of a page.
#[derive(Clone)]
pub(crate) struct Head {
    /// A small line over the name (what kind of mix it is).
    pub over: Option<String>,
    pub title: String,
    pub line: Option<String>,
    /// Who the line names, where a click leads somewhere.
    pub names: Vec<ArtistRef>,
    /// The one page the line leads to, where it is not an artist of the library.
    pub leads: Option<Route>,
    pub facts: String,
    pub art: Art,
}

/// One action of the row under the white button.
pub(crate) struct Act {
    pub key: &'static str,
    pub glyph: Node,
    pub word: String,
    /// For a screen reader, where the word alone does not say it.
    pub label: Option<String>,
    /// What it stands for is on.
    pub on: bool,
    pub what: Option<Do>,
}

/// The white button and the row under it.
pub(crate) struct Buttons {
    pub label: String,
    /// `None`: there is nothing to play, the button stands dimmed.
    pub play: Option<Do>,
    pub acts: Vec<Act>,
    /// "Mehr" stands alone where nothing can be played but the list can still be changed.
    pub more_alone: bool,
}

/// The quiet shapes of a head: which bars stand beside that of the name, and how many actions.
#[derive(Clone, Copy, Default)]
pub(crate) struct Bars {
    pub over: bool,
    pub line: bool,
    pub acts: usize,
}

/// What a page with a head shows.
pub(crate) struct Detail {
    /// `None` while it loads.
    pub head: Option<Head>,
    /// An artist loads with a round picture.
    pub round: bool,
    pub buttons: Option<Buttons>,
    /// Stands in their place on the page of something the library lacks.
    pub ask: Option<Block>,
    /// The quiet shapes stand.
    pub shapes: bool,
    pub bars: Bars,
}

/// The page. `list` gets the width between the margins and stands over the whole page, so that a rail can run out at its edge;
/// everything else keeps the margins itself ([`inset`]).
pub(crate) fn page(
    kit: &Kit,
    d: &Detail,
    lay: &Layout,
    clearance: f32,
    list: impl FnOnce(f32) -> Node,
) -> Node {
    let inner = lay.inner();
    let side = metric::head_side(inner);
    let width = (inner - side - metric::HEAD_GAP).max(0.0);
    // The picture stays at the top. The words end where it ends, and a long title lets them grow on below it.
    let head = Node::hstack(
        Align::Start,
        Some(metric::HEAD_GAP),
        vec![
            picture(kit, d, side),
            Node::vstack(
                Align::Start,
                Some(BUTTON_GAP),
                vec![words(kit, d, width), buttons(kit, d, width)],
            )
            .frame(Some(width), None, Alignment::LEADING)
            .flex_frame(FlexFrame {
                min_h: Some(side),
                align: Some(Alignment::BOTTOM_LEADING),
                ..FlexFrame::default()
            }),
        ],
    );
    let column = Node::vstack(
        Align::Start,
        Some(metric::HEAD_GAP),
        vec![inset(head), list(inner)],
    )
    .padding(kit::insets(
        metric::PAGE_TOP + metric::HEAD_TOP,
        0.0,
        clearance,
        0.0,
    ));
    Node::scroll(
        Axis::Vertical,
        None,
        kit::wide(column, Alignment::TOP_LEADING),
    )
    .key(SCROLL)
    .frame(Some(lay.page), Some(lay.height), Alignment::TOP_LEADING)
}

/// `node` between the margins of the page.
pub(crate) fn inset(node: Node) -> Node {
    node.padding(kit::insets(0.0, metric::MARGIN, 0.0, metric::MARGIN))
}

/// The songs under the head, between the margins.
pub(crate) fn songs(node: Node) -> Node {
    inset(node).padding(kit::insets(
        metric::HEAD_TO_SONGS - metric::HEAD_GAP,
        0.0,
        0.0,
        0.0,
    ))
}

fn picture(kit: &Kit, d: &Detail, side: f32) -> Node {
    let radius = if d.round { side / 2.0 } else { metric::CORNER };
    let picture = match d.head.as_ref().map(|h| &h.art) {
        None if d.shapes => states::shape(side, side, radius),
        None => return Node::fixed(side, side),
        Some(Art::Heart) => kit.heart(side, radius, HEART),
        Some(Art::Cover(urls)) => kit.cover(urls.as_ref(), side, radius, kit::NO_COVER),
        Some(Art::Round(urls)) => kit.cover(urls.as_ref(), side, radius, "user"),
        Some(Art::Mosaic(four)) if kit::shows_four(four) => kit.mosaic(four, side, radius),
        Some(Art::Mosaic(covers)) => kit.cover(covers.first(), side, radius, kit::NO_COVER),
    };
    picture
        .overlay(tile::edge(radius), Alignment::CENTER)
        .a11y_hidden()
}

/// The bars of a head that loads, each in the height of its line.
fn bars(d: &Detail, width: f32) -> Node {
    let bar = |share: f32, h: f32, row: f32, top: f32, below: f32| {
        let bar = if d.shapes {
            states::shape(width * share, h, h / 2.0)
        } else {
            Node::fixed(width * share, h)
        };
        kit::tall(bar, row, Alignment::LEADING).padding(kit::insets(top, 0.0, below, 0.0))
    };
    let mut rows = Vec::new();
    if d.bars.over {
        rows.push(bar(0.3, 12.0, 16.0, 0.0, LINE_GAP));
    }
    rows.push(bar(0.7, 26.0, 34.0, 0.0, 0.0));
    if d.bars.line {
        rows.push(bar(0.4, 16.0, 22.0, LINE_GAP, 0.0));
    }
    let top = if d.bars.line { FACT_GAP } else { LINE_GAP };
    rows.push(bar(0.55, 12.0, 16.0, top, 0.0));
    Node::vstack(Align::Start, Some(0.0), rows).frame(Some(width), None, Alignment::LEADING)
}

fn words(kit: &Kit, d: &Detail, width: f32) -> Node {
    let Some(head) = &d.head else {
        return bars(d, width);
    };
    let mut rows = Vec::new();
    if let Some(over) = &head.over {
        rows.push(
            kit.text(over, kit::QUIET, tone::TEXT_SECONDARY, 1)
                .padding(kit::insets(0.0, 0.0, FACT_GAP, 0.0)),
        );
    }
    let mut title = touch::TEXT_TITLE_LARGE;
    title.size = metric::HEAD_TITLE;
    rows.push(
        kit.text(&head.title, title, tone::TEXT_PRIMARY, 2)
            .a11y_label(swiftly_ui::a11y::Role::Heading, head.title.as_str()),
    );
    if let Some(line) = head.line.as_ref().filter(|l| !l.is_empty()) {
        let text = kit.text(line, touch::TEXT_BODY_LARGE, tone::TEXT_PRIMARY, 1);
        let known = head.names.iter().any(|a| a.id.is_some());
        let way = match &head.leads {
            Some(route) => Some(Do::Open(route.clone())),
            None => known.then(|| Do::Artists(head.names.clone(), NAMES.to_owned())),
        };
        let text = match way {
            Some(way) => kit
                .pressable(text, NAMES, line, touch::RADIUS_SMALL, way)
                .press_style(PressStyle::Text),
            None => text,
        };
        rows.push(text.padding(kit::insets(LINE_GAP, 0.0, 0.0, 0.0)));
    }
    if !head.facts.is_empty() {
        rows.push(
            kit.text(&head.facts, kit::QUIET, tone::TEXT_SECONDARY, 2)
                .padding(kit::insets(FACT_GAP, 0.0, 0.0, 0.0)),
        );
    }
    Node::vstack(Align::Start, Some(0.0), rows).frame(Some(width), None, Alignment::LEADING)
}

fn buttons(kit: &Kit, d: &Detail, width: f32) -> Node {
    let room = touch::MUSIC_BUTTON_HEIGHT + metric::BUTTON_TO_ROW + metric::ACTIONS;
    if let Some(ask) = &d.ask {
        return outside::block(kit, ask, width);
    }
    let Some(b) = &d.buttons else {
        // A page that is there and has nothing to start keeps no room for it.
        if d.head.is_some() {
            return Node::fixed(width, 0.0);
        }
        if !d.shapes {
            return Node::fixed(width, room);
        }
        let each = width / d.bars.acts.max(1) as f32;
        let act = |_| {
            Node::vstack(
                Align::Center,
                Some(touch::SPACE_SM),
                vec![
                    states::shape(GLYPH, GLYPH, GLYPH / 2.0),
                    states::shape(46.0, 10.0, 5.0),
                ],
            )
            .frame(Some(each), Some(metric::ACTIONS), Alignment::CENTER)
        };
        let row = Node::hstack(Align::Start, Some(0.0), (0..d.bars.acts).map(act).collect());
        return Node::vstack(
            Align::Start,
            Some(metric::BUTTON_TO_ROW),
            vec![
                states::shape(
                    width,
                    touch::MUSIC_BUTTON_HEIGHT,
                    touch::MUSIC_BUTTON_RADIUS,
                ),
                row.frame(Some(width), Some(metric::ACTIONS), Alignment::LEADING),
            ],
        );
    };
    let play = kit
        .main_button("page-play", Some("play.fill"), &b.label, b.play.clone())
        .frame(Some(width), None, Alignment::CENTER);
    let row = if b.more_alone {
        let word = swiftly_l10n::tr("Mehr");
        let chip = Chip {
            glyph: Some("dots-three"),
            word,
            label: word,
            selected: false,
            opens: false,
        };
        kit.chip(MORE, &chip, Do::PageMenu)
    } else {
        let each = width / b.acts.len().max(1) as f32;
        Node::hstack(
            Align::Start,
            Some(0.0),
            b.acts.iter().map(|a| action(kit, a, each)).collect(),
        )
    };
    Node::vstack(Align::Start, Some(metric::BUTTON_TO_ROW), vec![play, row])
}

fn action(kit: &Kit, act: &Act, width: f32) -> Node {
    let body = Node::vstack(
        Align::Center,
        Some(WORD_GAP),
        vec![
            kit::boxed(act.glyph.clone(), GLYPH, GLYPH),
            kit.text(&act.word, kit::QUIET, tone::TEXT_TERTIARY, 1),
        ],
    )
    .frame(Some(width), Some(metric::ACTIONS), Alignment::CENTER);
    let button = kit
        .pressable_if(
            act.what.is_some(),
            body,
            act.key,
            act.label.as_ref().unwrap_or(&act.word),
            touch::RADIUS_BUTTON,
            act.what.clone().unwrap_or(Do::Hold),
        )
        .press_style(PressStyle::Text)
        .hover_surface(
            swiftly_ui::components::color(tone::SURFACE_HOVER),
            touch::RADIUS_BUTTON,
        );
    if act.on {
        // Said, not shown: the glyph wears the accent, the ground under it stays the pointer's.
        let label = act.label.as_ref().unwrap_or(&act.word).as_str();
        return button.a11y(A11yNode::new("", Role::Button, label).with_selected(true));
    }
    button
}

impl Act {
    fn new(kit: &Kit, key: &'static str, glyph: &str, ink: Colour, word: &str, what: Do) -> Self {
        Self {
            key,
            glyph: kit.icon(glyph, GLYPH, ink),
            word: word.to_owned(),
            label: None,
            on: false,
            what: Some(what),
        }
    }

    /// "Zufall".
    pub(crate) fn shuffle(kit: &Kit, what: Do) -> Self {
        let word = swiftly_l10n::tr("Zufall");
        Self::new(
            kit,
            "page-shuffle",
            "shuffle",
            tone::TEXT_PRIMARY,
            word,
            what,
        )
    }

    /// "Merken": the plus becomes a tick.
    pub(crate) fn keep(kit: &Kit, on: bool, what: Do) -> Self {
        let (glyph, ink) = if on {
            ("check", kit::accent())
        } else {
            ("plus", tone::TEXT_PRIMARY)
        };
        let word = swiftly_l10n::tr("Merken (Musik)");
        Self {
            on,
            ..Self::new(kit, "page-heart", glyph, ink, word, what)
        }
    }

    /// "Mehr".
    pub(crate) fn more(kit: &Kit) -> Self {
        let word = swiftly_l10n::tr("Mehr");
        Self::new(
            kit,
            MORE,
            "dots-three",
            tone::TEXT_PRIMARY,
            word,
            Do::PageMenu,
        )
    }

    /// "Laden": the ring counts the songs while they load, and its cross stops them.
    pub(crate) fn download(
        kit: &Kit,
        state: DownloadState,
        songs: (usize, usize),
        what: Do,
    ) -> Self {
        const RING: f32 = 32.0;
        const CROSS: f32 = 12.0;
        let key = "page-download";
        match state {
            DownloadState::NotLoaded => {
                let word = swiftly_l10n::tr("Laden");
                Self::new(kit, key, "tray-arrow-down", tone::TEXT_PRIMARY, word, what)
            }
            DownloadState::Loaded => {
                let word = swiftly_l10n::tr("Geladen");
                Self {
                    on: true,
                    ..Self::new(
                        kit,
                        key,
                        "arrow-circle-down.fill",
                        kit::accent(),
                        word,
                        what,
                    )
                }
            }
            DownloadState::Failed => {
                let word = swiftly_l10n::tr("Laden");
                let failed = swiftly_l10n::tr("Laden fehlgeschlagen, erneut versuchen");
                Self {
                    label: Some(format!("{word}, {failed}")),
                    ..Self::new(kit, key, "tray-arrow-down", tone::TEXT_PRIMARY, word, what)
                }
            }
            DownloadState::Waiting | DownloadState::Loading { .. } => {
                let (done, total) = songs;
                let word = swiftly_l10n::t_args(
                    "%lld von %lld",
                    &[Arg::Int(done as i64), Arg::Int(total as i64)],
                );
                let label = format!("{}, {word}", swiftly_l10n::tr("Download stoppen"));
                let ring = states::ring(RING, states::loaded_share(state))
                    .overlay(kit.icon("x", CROSS, tone::TEXT_PRIMARY), Alignment::CENTER);
                Self {
                    key,
                    glyph: ring,
                    word,
                    label: Some(label),
                    on: false,
                    what: Some(what),
                }
            }
        }
    }
}
