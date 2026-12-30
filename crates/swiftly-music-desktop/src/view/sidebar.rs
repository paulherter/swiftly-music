//! The sidebar: Start, and under it the library itself: its order and a plus in the heading, the filters, then one list.
//! Lieblingssongs and Geladen lead it. It is a library of its own beside the library page's, so neither changes the other's filter.

use std::rc::Rc;

use swiftly_design::tokens_generated::{color as tone, touch};
use swiftly_layout::{Align, Alignment, Axis, Size};
use swiftly_music::model::CollectionKind;
use swiftly_music_vm as vm;
use swiftly_render::Color;
use swiftly_ui::components::{ON_GLASS, color};
use swiftly_ui::view::ScrollFade;
use swiftly_ui::{Node, PressStyle};

use super::kit::{self, Chip, Kit};
use super::tile::{self, Offer};
use super::{Do, MainShown, states};
use crate::metric::{self, Layout};
use crate::nav::{Place, Route};

/// The scroll view of the library.
pub(crate) const LIST: &str = "sidebar-list";
/// The button of its orders.
pub(crate) const SORT: &str = "sidebar-sort";

/// The chosen row is as wide as the chosen place above it.
const SIDE: f32 = touch::SPACE_MD;
const ROW: f32 = touch::SIZE_CONTROL_HEIGHT;
const WIDTH: f32 = metric::SIDEBAR - 2.0 * SIDE;
const GLYPH: f32 = 22.0;
const TOOL: f32 = 18.0;
const WAVE: f32 = 16.0;
const HOVER: f32 = 0.05;
/// Rows in the shape of the list while it loads.
const SHAPES: usize = 6;
/// The core's name for Lieblingssongs as the source of a queue.
const FAVOURITES: &str = "favourites";

pub(crate) fn sidebar(kit: &Kit, m: &Rc<MainShown>, lay: &Layout) -> Node {
    let v = &m.shelf;
    let bare = matches!(v.screen, vm::LibraryScreen::Empty { .. });
    // The whole library is empty, not just one kind: neither filters nor empty Lieblingssongs.
    let nothing = v.selected.is_none() && bare;
    let mut parts = vec![
        start(kit, m.marked == Some(Place::Start)),
        heading(kit, m, bare),
    ];
    let mut used = metric::SIDEBAR_FIRST + 2.0 * ROW + touch::SPACE_MD;
    if !nothing {
        parts.push(filters(kit, v));
        used += ROW + touch::SPACE_XS;
    }
    // The list runs out above the player that lies over the sidebar's foot.
    let covered = if m.now.entry.is_some() {
        lay.bar_room()
    } else {
        0.0
    };
    parts.push(list(
        kit,
        m,
        nothing,
        (lay.height - used - covered).max(0.0),
    ));
    Node::vstack(Align::Start, Some(0.0), parts)
        .padding(kit::insets(metric::SIDEBAR_FIRST, 0.0, 0.0, 0.0))
        .frame(
            Some(metric::SIDEBAR),
            Some(lay.height),
            Alignment::TOP_LEADING,
        )
        .background(
            Node::rect(color(tone::SURFACE_CONTROL), 0.0),
            Alignment::CENTER,
        )
}

fn inset(node: Node) -> Node {
    node.padding(kit::insets(0.0, SIDE, 0.0, SIDE))
}

fn start(kit: &Kit, chosen: bool) -> Node {
    let word = swiftly_l10n::tr("Start");
    let (ink, glyph) = if chosen {
        (kit::accent(), "tab-home.fill")
    } else {
        (tone::TEXT_SECONDARY, "tab-home")
    };
    let said = if chosen {
        tone::TEXT_PRIMARY
    } else {
        tone::TEXT_SECONDARY
    };
    let style = kit::sized(kit::BODY, 16.0, if chosen { 600 } else { 500 });
    let body = Node::hstack(
        Align::Center,
        Some(touch::SPACE_MD),
        vec![
            kit::boxed(kit.icon(glyph, GLYPH, ink), GLYPH, GLYPH),
            kit.text(word, style, said, 1),
        ],
    )
    .padding(kit::insets(0.0, touch::SPACE_MD, 0.0, touch::SPACE_MD))
    .frame(Some(WIDTH), Some(ROW), Alignment::LEADING);
    inset(row(
        kit,
        body,
        "place:Start",
        word,
        chosen,
        Do::Choose(Place::Start),
    ))
}

/// What every row of the sidebar shares: the surface of the chosen one, a lighter one under the pointer.
fn row(kit: &Kit, body: Node, key: &str, label: &str, chosen: bool, what: Do) -> Node {
    let radius = metric::CORNER;
    let body = if chosen {
        body.background(
            Node::rect(color(tone::SURFACE_SELECTED), radius),
            Alignment::CENTER,
        )
    } else {
        body
    };
    kit.pressable(body, key, label, radius, what)
        .press_style(PressStyle::Side)
        .hover_surface(kit::white(HOVER), radius)
        .selected(chosen)
}

/// "Bibliothek", the way to the whole library as a page, with the order and the plus beside it.
fn heading(kit: &Kit, m: &MainShown, bare: bool) -> Node {
    let v = &m.shelf;
    let word = swiftly_l10n::tr("Bibliothek");
    let stands = m.marked == Some(Place::Library);
    let ink = if stands {
        tone::TEXT_PRIMARY
    } else {
        tone::TEXT_SECONDARY
    };
    let mut tools = Vec::new();
    if v.sort_choices.len() > 1 && !bare {
        let label = format!("{}: {}", swiftly_l10n::tr("Sortieren"), v.sort_label);
        tools.push(tool(kit, SORT, "arrows-down-up", &label, Do::ShelfSort));
    }
    if !v.device_only {
        let label = swiftly_l10n::tr("Neue Playlist");
        tools.push(tool(kit, "sidebar-plus", "plus", label, Do::NewPlaylist));
    }
    let width = WIDTH - ROW * tools.len() as f32;
    let body = kit
        .text(word, kit::TITLE, ink, 1)
        .padding(kit::insets(0.0, touch::SPACE_SM, 0.0, touch::SPACE_SM))
        .frame(Some(width), Some(ROW), Alignment::LEADING);
    let radius = metric::CORNER;
    let title = kit
        .pressable(
            body,
            "sidebar-library",
            word,
            radius,
            Do::Choose(Place::Library),
        )
        .press_style(PressStyle::Side)
        .hover_surface(kit::white(HOVER), radius);
    let mut parts = vec![title];
    parts.extend(tools);
    Node::hstack(Align::Center, Some(0.0), parts).padding(kit::insets(
        touch::SPACE_MD,
        SIDE,
        0.0,
        SIDE,
    ))
}

fn tool(kit: &Kit, key: &str, glyph: &str, label: &str, what: Do) -> Node {
    let mark = kit.icon(glyph, TOOL, tone::TEXT_SECONDARY);
    kit.bar_mark(key, mark, (ROW, ROW), label, false, what)
}

/// The songs are a page, not a list of covers. With long words the filters scroll.
fn filters(kit: &Kit, v: &vm::LibraryView) -> Node {
    let margin = SIDE + touch::SPACE_SM;
    let chips = (v.capsules.iter())
        .filter(|c| c.capsule != vm::LibraryCapsule::Songs)
        .map(|c| {
            let chip = Chip {
                glyph: None,
                word: &c.label,
                label: &c.label,
                selected: c.selected,
                opens: false,
            };
            let key = format!("sidebar-filter:{:?}", c.capsule);
            let capsule = c.capsule;
            kit.chip(
                &key,
                &chip,
                Do::Shelf(vm::LibraryIntent::ToggleCapsule { capsule }),
            )
        })
        .collect();
    let line = Node::hstack(Align::Center, Some(touch::SPACE_SM), chips)
        .padding(kit::insets(0.0, margin, 0.0, margin))
        .frame(None, Some(ROW), Alignment::LEADING);
    Node::scroll(Axis::Horizontal, None, line)
        .key("sidebar-filters")
        .frame(Some(metric::SIDEBAR), Some(ROW), Alignment::LEADING)
        .padding(kit::insets(0.0, 0.0, touch::SPACE_XS, 0.0))
}

// ---- the list ------------------------------------------------------------------------------------------------------

/// One row of the library.
#[derive(Clone)]
struct Entry {
    key: String,
    title: String,
    line: Option<String>,
    said: String,
    picture: Picture,
    /// The music comes from it; a song: it plays.
    marked: bool,
    /// Its page is in front.
    stands: bool,
    /// Without a network a row that is not on this computer stands dim.
    reachable: bool,
    what: Do,
    menu: Option<Offer>,
}

#[derive(Clone)]
enum Picture {
    Heart,
    Stored,
    Cover(Option<vm::ImageUrls>),
    Artist(Option<vm::ImageUrls>),
}

fn entries(kit: &Kit, m: &MainShown, nothing: bool) -> Vec<Entry> {
    let v = &m.shelf;
    let source = (m.now.context.as_ref()).and_then(|c| c.reference.as_ref());
    let plays =
        |kind: CollectionKind, id: &str| source.is_some_and(|s| s.kind == kind && s.id == id);
    let pinned = (v.pinned.iter())
        .filter(|p| !nothing || p.kind != vm::PinnedKind::Favourites)
        .map(|p| {
            let heart = p.kind == vm::PinnedKind::Favourites;
            let (key, picture, route) = if heart {
                ("shelf:favourites", Picture::Heart, Route::Favourites)
            } else {
                ("shelf:downloaded", Picture::Stored, Route::Downloaded)
            };
            Entry {
                key: key.to_owned(),
                title: p.title.clone(),
                line: p.line.clone(),
                said: tile::spoken(&p.title, p.line.as_deref()),
                picture,
                marked: heart && plays(CollectionKind::Playlist, FAVOURITES),
                stands: m.front.as_ref() == Some(&route),
                reachable: true,
                what: Do::Show(route),
                menu: None,
            }
        });
    let rows: &[vm::EntityRow] = match &v.screen {
        vm::LibraryScreen::Loaded { rows, .. } => rows,
        _ => &[],
    };
    let online = kit.online.get();
    pinned
        .chain(rows.iter().map(|r| {
            let key = format!("shelf:{:?}:{}", r.kind, r.id);
            let id = || r.id.clone();
            let (marked, route) = match r.kind {
                vm::EntityKind::Song => (m.now.track_id.as_deref() == Some(r.id.as_str()), None),
                vm::EntityKind::Album => (
                    plays(CollectionKind::Album, &r.id),
                    Some(Route::Album(id())),
                ),
                vm::EntityKind::Artist => (
                    plays(CollectionKind::Artist, &r.id),
                    Some(Route::Artist(id())),
                ),
                vm::EntityKind::Playlist => (
                    plays(CollectionKind::Playlist, &r.id),
                    Some(Route::Playlist(id())),
                ),
            };
            Entry {
                title: r.title.clone(),
                line: r.line.clone(),
                said: tile::spoken(&r.title, r.line.as_deref()),
                picture: if r.kind == vm::EntityKind::Artist {
                    Picture::Artist(r.images.clone())
                } else {
                    Picture::Cover(r.images.clone())
                },
                marked,
                stands: route.is_some() && m.front == route,
                reachable: online || r.downloaded || v.device_only,
                menu: Offer::of_row(&key, r).map(|offer| {
                    if r.kind == vm::EntityKind::Playlist {
                        offer.editable()
                    } else {
                        offer
                    }
                }),
                what: match route {
                    Some(route) => Do::Show(route),
                    None => Do::Shelf(vm::LibraryIntent::PlaySong { id: id() }),
                },
                key,
            }
        }))
        .collect()
}

fn list(kit: &Kit, m: &MainShown, nothing: bool, room: f32) -> Node {
    let v = &m.shelf;
    let mut parts = Vec::new();
    if let Some(note) = &v.note {
        parts.push(words(kit, note));
    }
    let rows = entries(kit, m, nothing);
    if !rows.is_empty() {
        let kit = kit.clone();
        parts.push(Node::lazy_stack(
            Axis::Vertical,
            0.0,
            rows.len(),
            Size::new(WIDTH, metric::LIBRARY_ROW),
            0.0,
            0.0,
            move |i| match rows.get(i) {
                Some(e) => entry(&kit, e),
                None => Node::fixed(WIDTH, metric::LIBRARY_ROW),
            },
        ));
    }
    match &v.screen {
        vm::LibraryScreen::Loading => {
            parts.push(shapes(v.selected == Some(vm::LibraryCapsule::Artists)));
        }
        vm::LibraryScreen::Loaded { .. } => {}
        vm::LibraryScreen::Empty { title } => parts.push(words(kit, title)),
        vm::LibraryScreen::Offline { title, retry_label } => {
            parts.push(words(kit, title));
            parts.push(again(kit, retry_label));
        }
        vm::LibraryScreen::Failed { retry_label, .. } => {
            parts.push(words(kit, swiftly_l10n::tr("Server ist abgetaucht")));
            parts.push(again(kit, retry_label));
        }
    }
    let list = Node::vstack(Align::Start, Some(0.0), parts).padding(kit::insets(
        0.0,
        SIDE,
        touch::SPACE_XL,
        SIDE,
    ));
    // Another filter or order starts at its top.
    let of = format!("sidebar-of:{:?}:{:?}", v.selected, v.sort);
    Node::scroll(Axis::Vertical, None, list)
        .key(LIST)
        .scroll_fade(ScrollFade {
            ground: Color::CLEAR,
            depth: touch::SPACE_XL,
            travel: touch::SPACE_MD,
        })
        .frame(Some(metric::SIDEBAR), Some(room), Alignment::TOP_LEADING)
        .key(of.as_str())
}

/// Cover, name and quiet line; the one that plays in the accent with the running mark.
fn entry(kit: &Kit, e: &Entry) -> Node {
    let side = metric::LIBRARY_COVER;
    let radius = metric::CORNER_SMALL;
    let picture = match &e.picture {
        Picture::Heart => kit.heart(side, radius, 0.4),
        Picture::Stored => kit::boxed(kit.icon("arrow-down", TOOL, ON_GLASS), side, side)
            .background(
                Node::rect(color(tone::SURFACE_CONTROL), radius),
                Alignment::CENTER,
            ),
        Picture::Cover(images) => kit.cover(images.as_ref(), side, radius, kit::NO_COVER),
        Picture::Artist(images) => kit.cover(images.as_ref(), side, side / 2.0, "user"),
    };
    let ink = if e.marked {
        kit::accent()
    } else {
        tone::TEXT_PRIMARY
    };
    let mut lines = vec![kit.text(&e.title, kit::TITLE, ink, 1)];
    if let Some(line) = &e.line {
        lines.push(kit.text(line, kit::QUIET, tone::TEXT_SECONDARY, 1));
    }
    let mut parts = vec![
        picture,
        // As wide as the row leaves it: a gap of its own on the right would cost a name its last letters.
        kit::wide(
            Node::vstack(Align::Start, Some(1.0), lines),
            Alignment::LEADING,
        ),
    ];
    if e.marked {
        parts.push(kit.wave(WAVE));
    }
    let body = Node::hstack(Align::Center, Some(touch::SPACE_MD), parts)
        .padding(kit::insets(0.0, touch::SPACE_SM, 0.0, touch::SPACE_SM))
        .frame(Some(WIDTH), Some(metric::LIBRARY_ROW), Alignment::LEADING)
        .opacity(
            if e.reachable {
                1.0
            } else {
                touch::STATE_DISABLED_OPACITY
            },
            kit::STILL,
        );
    let node = row(kit, body, &e.key, &e.said, e.stands, e.what.clone());
    tile::with_menu(kit, node, &e.key, e.menu.clone())
}

fn words(kit: &Kit, text: &str) -> Node {
    let pad = touch::SPACE_SM;
    kit.text(text, kit::QUIET, tone::TEXT_SECONDARY, 4)
        .padding(kit::insets(pad, pad, pad, pad))
        .frame(Some(WIDTH), None, Alignment::LEADING)
}

fn again(kit: &Kit, label: &str) -> Node {
    let retry = Do::Shelf(vm::LibraryIntent::Retry);
    kit.link("sidebar-again", label, tone::TEXT_PRIMARY, retry)
}

fn shapes(round: bool) -> Node {
    let side = metric::LIBRARY_COVER;
    let corner = if round {
        side / 2.0
    } else {
        metric::CORNER_SMALL
    };
    let rows = (0..SHAPES)
        .map(|_| {
            Node::hstack(
                Align::Center,
                Some(touch::SPACE_MD),
                vec![
                    states::shape(side, side, corner),
                    states::shape(110.0, 12.0, 6.0),
                ],
            )
            .padding(kit::insets(0.0, touch::SPACE_SM, 0.0, touch::SPACE_SM))
            .frame(Some(WIDTH), Some(metric::LIBRARY_ROW), Alignment::LEADING)
        })
        .collect();
    Node::vstack(Align::Start, Some(0.0), rows)
        .a11y_label(swiftly_ui::a11y::Role::Status, swiftly_l10n::tr("Lädt"))
}
