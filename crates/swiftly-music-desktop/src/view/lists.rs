//! The pages under a title: the library, a genre, the longer list behind a rail. The title, how many there are, a row of chips
//! and round buttons, then tiles or songs over the whole width.

use swiftly_design::tokens_generated::{color as tone, touch};
use swiftly_layout::{Align, Alignment, Axis};
use swiftly_music_vm as vm;
use swiftly_ui::Node;

use super::kit::{self, Chip, Kit};
use super::page::genre_head;
use super::song_row::{self, Song};
use super::tile::{self, Card};
use super::{Do, MainShown, PageIntent, SCROLL, states};
use crate::metric::{self, Layout};
use crate::nav::Route;

/// The chip of the order, and of the music library.
pub(crate) const SORT: &str = "list-sort";
/// See [`SORT`].
pub(crate) const LIBRARY: &str = "list-library";

/// The title of a list page (`TypeScale.titleTab`).
const TITLE: f32 = 33.0;

/// What stands over the tiles or songs.
pub(super) struct Heading<'a> {
    pub title: &'a str,
    /// The facts under it.
    pub count: Option<&'a str>,
    /// The chips and round buttons in one line.
    pub chips: Vec<Node>,
    /// Their line keeps its room while they are not known yet.
    pub row: bool,
}

/// A scrolled page under its heading; the content comes with the width between the margins.
pub(super) fn page(
    kit: &Kit,
    lay: &Layout,
    clearance: f32,
    heading: Heading<'_>,
    content: Vec<Node>,
) -> Node {
    let inner = lay.inner();
    let mut style = touch::TEXT_TITLE_LARGE;
    style.size = TITLE;
    let mut rows = vec![
        kit.text(heading.title, style, tone::TEXT_PRIMARY, 1)
            .a11y_label(swiftly_ui::a11y::Role::Heading, heading.title)
            .frame(Some(inner), Some(metric::TITLE_ROW), Alignment::TOP_LEADING),
    ];
    if let Some(count) = heading.count {
        rows.push(kit.figures(count, kit::QUIET, tone::TEXT_SECONDARY).frame(
            Some(inner),
            Some(metric::COUNT_ROW),
            Alignment::TOP_LEADING,
        ));
    }
    rows.push(if heading.row {
        Node::hstack(Align::Start, Some(touch::SPACE_SM), heading.chips).frame(
            Some(inner),
            Some(metric::TOOL_ROW),
            Alignment::TOP_LEADING,
        )
    } else {
        Node::fixed(inner, touch::SPACE_SM)
    });
    rows.extend(content);
    Node::scroll(
        Axis::Vertical,
        None,
        kit::wide(
            Node::vstack(Align::Start, Some(0.0), rows).padding(kit::insets(
                metric::PAGE_TOP + metric::TITLE_RISE,
                metric::MARGIN,
                clearance,
                metric::MARGIN,
            )),
            Alignment::TOP_LEADING,
        ),
    )
    .key(SCROLL)
    .frame(Some(lay.page), Some(lay.height), Alignment::TOP_LEADING)
}

/// How far under the window's upper edge the content of such a page begins.
pub(super) fn above(count: bool, row: bool) -> f32 {
    let head = metric::PAGE_TOP + metric::TITLE_RISE + metric::TITLE_ROW;
    let count = if count { metric::COUNT_ROW } else { 0.0 };
    head + count
        + if row {
            metric::TOOL_ROW
        } else {
            touch::SPACE_SM
        }
}

/// The quiet shapes of a grid that loads.
pub(crate) fn grid_shapes(width: f32, round: bool) -> Node {
    let (count, side) = metric::columns(width, metric::TILE);
    let radius = if round { side / 2.0 } else { metric::CORNER };
    let align = if round { Align::Center } else { Align::Start };
    let tile = || {
        let mut parts = vec![
            states::shape(side, side, radius),
            states::shape(side.min(120.0), 12.0, 6.0).padding(kit::insets(10.0, 0.0, 6.0, 0.0)),
        ];
        if !round {
            parts.push(states::shape(80.0, 12.0, 6.0));
        }
        Node::vstack(align, Some(0.0), parts).frame(
            Some(side),
            Some(
                side + if round {
                    metric::CAPTION
                } else {
                    metric::CAPTIONS
                },
            ),
            Alignment::TOP,
        )
    };
    let rows = (0..3)
        .map(|_| {
            Node::hstack(
                Align::Start,
                Some(touch::SPACE_TILE_GAP),
                (0..count).map(|_| tile()).collect(),
            )
        })
        .collect();
    Node::vstack(Align::Start, Some(metric::GRID_ROW), rows)
        .a11y_label(swiftly_ui::a11y::Role::Status, swiftly_l10n::tr("Lädt"))
}

// ---- the library ---------------------------------------------------------------------------------------------------

fn send(intent: vm::LibraryIntent) -> Do {
    Do::Page(PageIntent::Library(intent))
}

/// The word of the music library that is chosen.
pub(crate) fn library_name(choice: &vm::LibraryChoice) -> &str {
    if choice.id.is_none() {
        swiftly_l10n::tr("Alle Musik")
    } else {
        &choice.name
    }
}

/// Everything mixed; Playlists, Alben, Künstler and Songs are filters that go on and off.
pub(crate) fn library(
    kit: &Kit,
    m: &MainShown,
    v: &vm::LibraryView,
    lay: &Layout,
    clearance: f32,
) -> Node {
    use vm::LibraryCapsule as C;
    use vm::LibraryScreen as S;
    let width = lay.inner();
    let songs = v.selected == Some(C::Songs);
    let above = above(false, true);
    let again = || send(vm::LibraryIntent::Retry);
    let mut content = Vec::new();
    let outage = v.outage.as_ref().map(|text| {
        let again = send(vm::LibraryIntent::Refresh);
        states::outage(kit, text, width, again)
    });
    // One quiet line says why the list is short.
    if let Some(note) = &v.note {
        content.push(
            kit.text(note, kit::QUIET, tone::TEXT_SECONDARY, 2)
                .padding(kit::insets(0.0, 0.0, touch::SPACE_MD, 0.0)),
        );
    }
    match &v.screen {
        S::Loading if m.shapes && songs => {
            content.push(song_row::shapes(14, touch::SPACE_SM, width));
        }
        S::Loading if m.shapes => {
            content.push(grid_shapes(width, v.selected == Some(C::Artists)));
        }
        S::Loading => {}
        S::Loaded { rows, end, .. } => {
            content.push(if songs {
                song_row::list(kit, rows.iter().map(song).collect(), width, None, false)
            } else {
                let rows = (rows.iter())
                    .filter_map(|r| Card::entity("list", r))
                    .map(Card::editable);
                let cards = pinned(v).map(Card::pinned).chain(rows).collect();
                tile::grid(kit, cards, width)
            });
            let again = send(vm::LibraryIntent::RetryMore);
            content.push(states::list_end(kit, end, again, width));
        }
        S::Empty { title } => {
            let heart = pinned(v)
                .find(|p| p.kind == vm::PinnedKind::Favourites)
                .filter(|p| p.line.is_some());
            content.push(match heart {
                Some(heart) => tile::grid(kit, vec![Card::pinned(heart)], width),
                None => {
                    let word = swiftly_l10n::tr("Neu laden");
                    let reload = Some((word, send(vm::LibraryIntent::Refresh)));
                    states::inside(kit, lay, above, ("library", title, None), reload)
                }
            });
        }
        S::Offline { title, retry_label } => {
            let title = states::offline(kit, title);
            let again = Some((retry_label.as_str(), again()));
            let what = ("wifi-slash", title, None);
            content.push(states::inside(kit, lay, above, what, again));
        }
        S::Failed {
            message,
            retry_label,
        } => {
            let title = swiftly_l10n::tr("Server ist abgetaucht");
            let again = Some((retry_label.as_str(), again()));
            let what = ("wifi-slash", title, Some(message.as_str()));
            content.push(states::inside(kit, lay, above, what, again));
        }
    }
    let heading = Heading {
        title: swiftly_l10n::tr("Bibliothek"),
        count: None,
        chips: tools(kit, v),
        row: true,
    };
    let content = vec![states::under_notices([outage], content)];
    page(kit, lay, clearance, heading, content)
}

/// A song of the library.
fn song(row: &vm::EntityRow) -> Song {
    let id = || row.id.clone();
    Song::found(
        row,
        Do::PagePlay(PageIntent::Library(vm::LibraryIntent::PlaySong {
            id: id(),
        })),
        send(vm::LibraryIntent::ToggleFavourite { id: id() }),
    )
}

/// The whole library is empty, not just one filter: neither filters nor empty Lieblingssongs.
fn nothing(v: &vm::LibraryView) -> bool {
    v.selected.is_none() && matches!(v.screen, vm::LibraryScreen::Empty { .. })
}

/// Lieblingssongs lead the playlists as a tile of their own, "Geladen" the whole library.
fn pinned(v: &vm::LibraryView) -> impl Iterator<Item = &vm::PinnedView> {
    let mixed = v.selected.is_none();
    let playlists = v.selected == Some(vm::LibraryCapsule::Playlists);
    let heart = (mixed || playlists) && !nothing(v);
    let of = |kind| v.pinned.iter().find(|p| p.kind == kind);
    let heart = of(vm::PinnedKind::Favourites).filter(|_| heart);
    let stored = of(vm::PinnedKind::Downloaded).filter(|_| mixed);
    heart.into_iter().chain(stored)
}

/// Filters, order, music library, "Neue Playlist" and shuffle in one line. An empty list has nothing to sort or shuffle; the
/// music library (the way back out of an empty one) and "Neue Playlist" stay.
fn tools(kit: &Kit, v: &vm::LibraryView) -> Vec<Node> {
    let bare = matches!(v.screen, vm::LibraryScreen::Empty { .. });
    let playlists = v.selected == Some(vm::LibraryCapsule::Playlists);
    let mixed = v.selected.is_none();
    let mut out = Vec::new();
    if nothing(v) {
        out.push(Node::rest());
    } else {
        let chips = (v.capsules.iter())
            .map(|c| {
                let chip = Chip {
                    glyph: None,
                    word: &c.label,
                    label: &c.label,
                    selected: c.selected,
                    opens: false,
                };
                let what = vm::LibraryIntent::ToggleCapsule { capsule: c.capsule };
                kit.chip(&format!("list-filter:{:?}", c.capsule), &chip, send(what))
            })
            .collect();
        // They take the room the other tools leave and scroll in a narrow window.
        let row = Node::hstack(Align::Start, Some(touch::SPACE_SM), chips);
        out.push(
            Node::scroll(Axis::Horizontal, None, row)
                .key("list-filters")
                .frame(None, Some(metric::TOOL), Alignment::LEADING),
        );
    }
    if !bare && !v.sort_choices.is_empty() {
        let label = format!("{}: {}", swiftly_l10n::tr("Sortieren"), v.sort_label);
        let chip = Chip {
            glyph: Some("arrows-down-up"),
            word: &v.sort_label,
            label: &label,
            selected: false,
            opens: true,
        };
        out.push(kit.chip(SORT, &chip, Do::SortMenu));
    }
    if !v.libraries.is_empty() && !playlists {
        let word = v
            .libraries
            .iter()
            .find(|l| l.selected)
            .map_or(swiftly_l10n::tr("Alle Musik"), library_name);
        let label = format!("{}: {word}", swiftly_l10n::tr("Welche Musik?"));
        let chip = Chip {
            glyph: Some("funnel"),
            word,
            label: &label,
            selected: false,
            opens: true,
        };
        out.push(kit.chip(LIBRARY, &chip, Do::LibraryMenu));
    }
    if (playlists || mixed) && !v.device_only {
        let label = swiftly_l10n::tr("Neue Playlist");
        out.push(kit.tool("list-new", "plus", label, Some(Do::NewPlaylist)));
    }
    if !playlists && !bare && !v.device_only {
        let shuffle = Do::PagePlay(PageIntent::Library(vm::LibraryIntent::ShuffleAll));
        out.push(kit.tool(
            "list-shuffle",
            "shuffle",
            &v.shuffle_label,
            (!v.shuffling).then_some(shuffle),
        ));
    }
    out
}

// ---- a genre -------------------------------------------------------------------------------------------------------

pub(crate) fn genre(
    kit: &Kit,
    m: &MainShown,
    v: &vm::GenreView,
    lay: &Layout,
    clearance: f32,
) -> Node {
    use vm::GenreScreen as S;
    let send = |intent| Do::Page(PageIntent::Genre(intent));
    let above = above(true, true);
    let name = match &m.front {
        Some(Route::Genre(name)) => name.as_str(),
        _ => "",
    };
    let head = genre_head(v);
    let width = lay.inner();
    let mut chips = Vec::new();
    let mut content = Vec::new();
    let outage = v.outage.as_ref().map(|text| {
        let again = send(vm::GenreIntent::Retry);
        states::outage(kit, text, width, again)
    });
    match &v.screen {
        S::Loading if m.shapes => content.push(grid_shapes(width, false)),
        S::Loaded { head, albums, end } => {
            let chip = Chip {
                glyph: Some("play.fill"),
                word: &head.mix_label,
                label: &head.mix_label,
                selected: false,
                opens: false,
            };
            let mix = Do::PagePlay(PageIntent::Genre(vm::GenreIntent::PlayMix));
            chips.push(kit.chip("genre-mix", &chip, mix));
            let cards = (albums.iter())
                .map(|a| Card {
                    // The line is the artist here, and leads there.
                    by: a.artist_id.clone().filter(|_| a.line.is_some()),
                    ..Card::album("list", a)
                })
                .collect();
            content.push(tile::grid(kit, cards, width));
            let again = send(vm::GenreIntent::RetryMore);
            content.push(states::list_end(kit, end, again, width));
        }
        S::Loading => {}
        S::Empty { title, .. } => {
            let what = ("library", title.as_str(), None);
            content.push(states::inside(kit, lay, above, what, None));
        }
        S::Error {
            message,
            retry_label,
        } => {
            let title = swiftly_l10n::tr("Server ist abgetaucht");
            let what = ("wifi-slash", title, Some(message.as_str()));
            let again = Some((retry_label.as_str(), send(vm::GenreIntent::Retry)));
            content.push(states::inside(kit, lay, above, what, again));
        }
    }
    let heading = Heading {
        title: head.map_or(name, |h| h.name.as_str()),
        count: Some(head.map_or(" ", |h| h.facts.as_str())),
        chips,
        row: true,
    };
    let content = vec![states::under_notices([outage], content)];
    page(kit, lay, clearance, heading, content)
}

// ---- the longer list behind a rail ---------------------------------------------------------------------------------

pub(crate) fn rail(
    kit: &Kit,
    m: &MainShown,
    v: &vm::RailListView,
    lay: &Layout,
    clearance: f32,
) -> Node {
    use vm::RailListScreen as S;
    let above = above(false, false);
    let retry = || Do::Page(PageIntent::Rail(vm::RailListIntent::Retry));
    let width = lay.inner();
    let mut content = Vec::new();
    match &v.screen {
        S::Offline { title, retry_label } => {
            let again = Some((retry_label.as_str(), retry()));
            let what = ("wifi-slash", states::offline(kit, title), None);
            content.push(states::inside(kit, lay, above, what, again));
        }
        S::Failed {
            message,
            retry_label,
        } => {
            let title = swiftly_l10n::tr("Server ist abgetaucht");
            let again = Some((retry_label.as_str(), retry()));
            let what = ("wifi-slash", title, Some(message.as_str()));
            content.push(states::inside(kit, lay, above, what, again));
        }
        S::Loading if m.shapes => content.push(grid_shapes(width, false)),
        S::Loading => {}
        S::Loaded { tiles, end } => {
            let genres = m.front == Some(Route::Rail(vm::RailKind::Genres));
            let cards = tiles.iter().map(|t| Card::of("list", t, genres)).collect();
            content.push(tile::grid(kit, cards, width));
            let again = Do::Page(PageIntent::Rail(vm::RailListIntent::RetryMore));
            content.push(states::list_end(kit, end, again, width));
        }
        S::Empty { title } => {
            let what = ("library", title.as_str(), None);
            content.push(states::inside(kit, lay, above, what, None));
        }
    }
    let heading = Heading {
        title: &v.title,
        count: None,
        chips: Vec::new(),
        row: false,
    };
    page(kit, lay, clearance, heading, content)
}
