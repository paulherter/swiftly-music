//! The search: what was searched last and the genres; from the first letter on the hits. The field stands in the top row.

use swiftly_design::tokens_generated::{color as tone, touch};
use swiftly_l10n::tr;
use swiftly_layout::{Align, Alignment, Axis};
use swiftly_music::library::SearchKind;
use swiftly_music::model::{CollectionKind, CollectionRef};
use swiftly_music_vm as vm;
use swiftly_ui::components::color;
use swiftly_ui::{Node, PressStyle};

use super::artist::heading;
use super::kit::{self, Chip, Kit};
use super::outside::Wish;
use super::page::hits;
use super::song_row::{self, Song};
use super::tile::{self, Card, Offer, RailLook};
use super::{Do, MainShown, PageIntent, SCROLL, states};
use crate::asking::mine;
use crate::metric::{self, Layout};
use crate::nav::Route;

/// The chips under the search row.
const CHIPS_RISE: f32 = 4.0;
const CHIPS_ROW: f32 = 56.5;
/// The words searched last to the genres.
const BLOCK_GAP: f32 = 34.0;
/// "Nichts gefunden" from the top.
const NOTHING: f32 = 0.38;
const NOTHING_HALF: f32 = 56.0;
/// The best hit, and the songs beside it.
const TOP: (f32, f32) = (340.0, 224.0);
const TOP_PICTURE: f32 = 110.0;
const TOP_NAME: f32 = 24.0;
const TOP_CORNER: f32 = metric::CORNER;
const COLUMN_GAP: f32 = 40.0;
const SONGS: usize = 4;
const SONGS_LEAST: f32 = 340.0;
/// Old hits while the new ones load.
const OLD: f32 = 0.5;
/// The chip of a word searched before.
const RECENT: f32 = 40.0;
const CLOCK: f32 = 17.0;
const CROSS: f32 = 13.0;

fn send(intent: vm::SearchIntent) -> Do {
    Do::Page(PageIntent::Search(intent))
}

/// Chips belong to a search, not to its answer: they stand from the first letter. With nothing found there is nothing to
/// filter; a chosen one stays as the way back to the other hits.
fn shows_chips(v: &vm::SearchView, typed: bool) -> bool {
    if matches!(v.screen, vm::SearchScreen::NoResults { .. }) && v.selected.is_none() {
        return false;
    }
    !v.chips.is_empty() && (typed || !matches!(v.screen, vm::SearchScreen::Idle { .. }))
}

pub(crate) fn page(
    kit: &Kit,
    m: &MainShown,
    v: &vm::SearchView,
    lay: &Layout,
    clearance: f32,
) -> Node {
    use vm::SearchScreen as S;
    let width = lay.inner();
    let typed = !m.search.display.text.is_empty();
    let chips = shows_chips(v, typed);
    let mut column = Vec::new();
    if let Some(note) = &v.note {
        column.push(
            kit.text(note, kit::QUIET, tone::TEXT_SECONDARY, 2)
                .padding(kit::insets(
                    0.0,
                    metric::MARGIN,
                    touch::SPACE_MD,
                    metric::MARGIN,
                )),
        );
    }
    // Why the genres are missing, and the way to ask again.
    let idles = !typed && matches!(v.screen, S::Idle { .. });
    let outage = v.outage.as_ref().filter(|_| idles).map(|text| {
        let row = states::outage(kit, text, width, send(vm::SearchIntent::Load));
        kit::at(row, metric::MARGIN, 0.0)
    });
    let rise = if chips {
        CHIPS_RISE
    } else if matches!(v.screen, S::Idle { .. }) {
        metric::START_TOP
    } else {
        0.0
    };
    let above = metric::PAGE_TOP + rise + if chips { CHIPS_ROW } else { 0.0 };
    let mut rows = Vec::new();
    if chips {
        rows.push(self::chips(kit, v));
    }
    let waiting = || {
        kit::at(
            song_row::shapes(5, touch::SPACE_SM, width),
            metric::MARGIN,
            0.0,
        )
    };
    match &v.screen {
        S::Idle { .. } if typed => rows.push(waiting()),
        S::Idle { .. } => rows.extend(idle(kit, v, m.asks.as_deref(), width)),
        S::Searching { .. } | S::Results { .. } => rows.push(match hits(&v.screen) {
            Some(found) => found_all(kit, (v, found, m.asks.as_deref()), width).opacity(
                if m.old_hits { OLD } else { 1.0 },
                swiftly_ui::feel::select(),
            ),
            None => waiting(),
        }),
        S::NoResults { title, .. } => rows.push(nothing(
            kit,
            title,
            lay.page,
            (lay.height * NOTHING - NOTHING_HALF - metric::PAGE_TOP).max(0.0),
        )),
        S::Failed {
            message,
            retry_label,
            ..
        } => {
            let title = swiftly_l10n::tr("Server ist abgetaucht");
            let again = Some((retry_label.as_str(), send(vm::SearchIntent::Retry)));
            let what = ("wifi-slash", title, Some(message.as_str()));
            rows.push(states::inside(kit, lay, above, what, again));
        }
        S::Offline {
            title, retry_label, ..
        } => {
            let again = Some((retry_label.as_str(), send(vm::SearchIntent::Retry)));
            let what = ("wifi-slash", states::offline(kit, title), None);
            rows.push(states::inside(kit, lay, above, what, again));
        }
    }
    column.push(states::under_notices([outage], rows));
    Node::scroll(
        Axis::Vertical,
        None,
        kit::wide(
            Node::vstack(Align::Start, Some(0.0), column).padding(kit::insets(
                metric::PAGE_TOP + rise,
                0.0,
                clearance,
                0.0,
            )),
            Alignment::TOP_LEADING,
        ),
    )
    .key(SCROLL)
    .frame(Some(lay.page), Some(lay.height), Alignment::TOP_LEADING)
}

fn chips(kit: &Kit, v: &vm::SearchView) -> Node {
    let row = v
        .chips
        .iter()
        .enumerate()
        .map(|(i, chip)| {
            let what = chip.kind.map_or(vm::SearchIntent::ClearKind, |kind| {
                vm::SearchIntent::ToggleKind { kind }
            });
            let look = Chip {
                glyph: None,
                word: &chip.label,
                label: &chip.label,
                selected: chip.selected,
                opens: false,
            };
            kit.chip(&format!("search-chip:{i}"), &look, send(what))
        })
        .collect();
    Node::hstack(Align::Start, Some(touch::SPACE_SM), row)
        .padding(kit::insets(0.0, metric::MARGIN, 0.0, metric::MARGIN))
        .frame(None, Some(CHIPS_ROW), Alignment::TOP_LEADING)
}

/// A glyph on its disc and one line, `top` under where the page begins.
fn nothing(kit: &Kit, title: &str, width: f32, top: f32) -> Node {
    let disc = kit::boxed(
        kit.icon("magnifying-glass", 28.0, tone::TEXT_PRIMARY),
        64.0,
        64.0,
    )
    .background(
        Node::rect(color(tone::SURFACE_CONTROL), 32.0),
        Alignment::CENTER,
    );
    Node::vstack(
        Align::Center,
        Some(touch::SPACE_LG),
        vec![
            disc,
            kit.centred(title, kit::HEADING, tone::TEXT_PRIMARY, 2)
                .a11y_label(swiftly_ui::a11y::Role::Status, title),
        ],
    )
    .frame(Some(width), None, Alignment::TOP)
    .padding(kit::insets(top, 0.0, 0.0, 0.0))
}

// ---- nothing typed -------------------------------------------------------------------------------------------------

/// Whether something waits for a yes.
fn waits(part: &vm::RequestsPart) -> bool {
    match &part.lists {
        vm::RequestLists::Loaded { waiting, .. } => !waiting.is_empty(),
        _ => false,
    }
}

/// How many of the last requests stand before the first letter.
const ASKED: usize = 12;

fn idle(kit: &Kit, v: &vm::SearchView, asks: Option<&vm::RequestsPart>, width: f32) -> Vec<Node> {
    let vm::SearchScreen::Idle {
        recents_title,
        clear_label,
        recents,
        genres_title,
        genres,
        genres_loading,
    } = &v.screen
    else {
        return Vec::new();
    };
    let inset = |node: Node, below: f32| {
        node.padding(kit::insets(0.0, metric::MARGIN, below, metric::MARGIN))
    };
    let mut out = Vec::new();
    if !recents.is_empty() {
        let clear = kit
            .pressable(
                kit::tall(
                    kit.text(clear_label, kit::QUIET, tone::TEXT_SECONDARY, 1)
                        .fixed_size(true, true),
                    metric::RAIL_TITLE,
                    Alignment::CENTER,
                ),
                "recents-clear",
                clear_label,
                touch::RADIUS_SMALL,
                send(vm::SearchIntent::ClearRecents),
            )
            .press_style(PressStyle::Text);
        let head = Node::hstack(
            Align::Center,
            Some(touch::SPACE_SM),
            vec![heading(kit, recents_title), Node::rest(), clear],
        )
        .frame(Some(width), Some(metric::RAIL_TITLE), Alignment::LEADING);
        out.push(inset(
            Node::vstack(
                Align::Start,
                Some(touch::SPACE_SM),
                vec![head, recent_words(kit, recents, width)],
            ),
            BLOCK_GAP,
        ));
    }
    if let Some(part) = asks.filter(|p| !mine(p).is_empty() || waits(p)) {
        let cards = mine(part)
            .iter()
            .take(ASKED)
            .map(|r| {
                let wish = Wish {
                    key: &r.key,
                    kind: r.kind,
                    title: &r.title,
                    line: r.line.clone(),
                    image: &r.image_url,
                };
                wish.card(part, "asked")
            })
            .collect();
        let title = tr("Zuletzt angefragt");
        let all = Some(Route::Requests);
        out.push(outside_rail(kit, ("asked", title, all), cards));
    }
    if !genres.is_empty() {
        out.push(inset(heading(kit, genres_title), touch::SPACE_MD));
        let cards = genres.iter().map(Card::genre).collect();
        out.push(inset(tile::grid(kit, cards, width), 0.0));
    } else if *genres_loading && recents.is_empty() {
        let (count, side) = metric::columns(width, metric::GENRE.0);
        let row = || {
            Node::hstack(
                Align::Start,
                Some(touch::SPACE_TILE_GAP),
                (0..count)
                    .map(|_| states::shape(side, metric::GENRE.1, metric::CORNER_AREA))
                    .collect(),
            )
        };
        let rows = (0..8_usize.div_ceil(count)).map(|_| row()).collect();
        out.push(inset(
            Node::vstack(Align::Start, Some(touch::SPACE_TILE_GAP), rows)
                .a11y_label(swiftly_ui::a11y::Role::Status, swiftly_l10n::tr("Lädt")),
            0.0,
        ));
    }
    out
}

/// The words one after another, broken into lines.
fn recent_words(kit: &Kit, words: &[String], width: f32) -> Node {
    let gap = touch::SPACE_SM;
    let (mut lines, mut line, mut used) = (Vec::new(), Vec::new(), 0.0_f32);
    for (i, term) in words.iter().enumerate() {
        let around = touch::SPACE_MD + CLOCK + gap + RECENT;
        let wide = kit
            .cx
            .measure_text(
                term,
                &swiftly_text::TextStyle::from(kit::BODY),
                Some(1),
                swiftly_layout::Proposal::NIL,
            )
            .w
            .ceil();
        let wide = (wide + around).min(width);
        if !line.is_empty() && used + wide > width {
            lines.push(Node::hstack(
                Align::Center,
                Some(gap),
                std::mem::take(&mut line),
            ));
            used = 0.0;
        }
        line.push(recent(kit, i, term, wide));
        used += wide + gap;
    }
    if !line.is_empty() {
        lines.push(Node::hstack(Align::Center, Some(gap), line));
    }
    Node::vstack(Align::Start, Some(gap), lines)
}

fn recent(kit: &Kit, i: usize, term: &str, width: f32) -> Node {
    let search = kit
        .pressable(
            Node::hstack(
                Align::Center,
                Some(touch::SPACE_SM),
                vec![
                    kit.icon("clock-counter-clockwise", CLOCK, tone::TEXT_SECONDARY),
                    kit.text(term, kit::BODY, tone::TEXT_PRIMARY, 1)
                        .layout_priority(1.0),
                    Node::rest(),
                ],
            )
            .padding(kit::insets(0.0, touch::SPACE_MD, 0.0, 0.0))
            .frame(Some(width - RECENT), Some(RECENT), Alignment::LEADING),
            &format!("recent:{i}"),
            term,
            RECENT / 2.0,
            Do::Recent(term.to_owned()),
        )
        .press_style(PressStyle::Text);
    let forget = kit
        .pressable(
            kit::boxed(kit.icon("x", CROSS, tone::TEXT_TERTIARY), RECENT, RECENT),
            &format!("recent-forget:{i}"),
            &tile::spoken(term, Some(swiftly_l10n::tr("Entfernen"))),
            RECENT / 2.0,
            send(vm::SearchIntent::RemoveRecent {
                term: term.to_owned(),
            }),
        )
        .press_style(PressStyle::Text);
    Node::hstack(Align::Center, Some(0.0), vec![search, forget])
        .background(
            Node::rect(color(tone::SURFACE_CONTROL), RECENT / 2.0),
            Alignment::CENTER,
        )
        .key(format!("recent-box:{term}").as_str())
}

// ---- the hits ------------------------------------------------------------------------------------------------------

/// The best hit beside the songs, then a rail for each other kind.
fn found_all(
    kit: &Kit,
    (v, found, asks): (&vm::SearchView, &vm::ResultsView, Option<&vm::RequestsPart>),
    width: f32,
) -> Node {
    let label = |kind: SearchKind| {
        v.chips
            .iter()
            .find(|c| c.kind == Some(kind))
            .map_or("", |c| c.label.as_str())
    };
    let titled = |title: &str, body: Node| {
        Node::vstack(
            Align::Start,
            Some(metric::TITLE_TO_TILES),
            vec![
                kit::tall(heading(kit, title), metric::RAIL_TITLE, Alignment::LEADING),
                body,
            ],
        )
    };
    let songs = |most: usize, width: f32| {
        let rows = found
            .songs
            .iter()
            .take(most)
            .map(|row| {
                let id = row.id.clone();
                Song::found(
                    row,
                    Do::PagePlay(PageIntent::Search(vm::SearchIntent::PlaySong { id })),
                    send(vm::SearchIntent::ToggleFavourite { id: row.id.clone() }),
                )
            })
            .collect();
        titled(
            label(SearchKind::Songs),
            song_row::list(kit, rows, width, None, false),
        )
    };
    let best = found
        .top
        .as_ref()
        .map(|top| titled(&top.title, card(kit, &top.row, width.min(TOP.0))));
    let mut rows = Vec::new();
    let mut block = |node: Node| {
        rows.push(node.padding(kit::insets(
            0.0,
            metric::MARGIN,
            metric::RAIL_GAP,
            metric::MARGIN,
        )));
    };
    let beside = width >= TOP.0 + COLUMN_GAP + SONGS_LEAST;
    match best {
        Some(best) if beside && !found.songs.is_empty() => {
            let songs = songs(SONGS, width - TOP.0 - COLUMN_GAP);
            block(Node::hstack(
                Align::Start,
                Some(COLUMN_GAP),
                vec![best, songs],
            ));
        }
        best => {
            if let Some(best) = best {
                block(best);
            }
            if !found.songs.is_empty() {
                block(songs(found.songs.len(), width));
            }
        }
    }
    for (kind, key, of) in [
        (SearchKind::Albums, "hit-albums", &found.albums),
        (SearchKind::Artists, "hit-artists", &found.artists),
        (SearchKind::Playlists, "hit-playlists", &found.playlists),
    ] {
        if of.is_empty() {
            continue;
        }
        let cards = of.iter().filter_map(|r| Card::entity(key, r)).collect();
        rows.push(tile::rail(
            kit,
            key,
            label(kind),
            None,
            cards,
            RailLook {
                tile: metric::TILE,
                margin: metric::MARGIN,
                below: metric::RAIL_GAP,
            },
        ));
    }
    if let Some(part) = asks {
        let artist = |i: &&vm::OutsideItem| i.kind == vm::OutsideKind::Artist;
        let card = |i: &vm::OutsideItem| Wish::of(i, i.line.clone()).card(part, "outside");
        let (people, music): (Vec<_>, Vec<_>) = found.outside.iter().partition(artist);
        for (key, title, of) in [
            ("outside", found.outside_title.as_str(), music),
            ("outside-artists", tr("Künstler, die noch fehlen"), people),
        ] {
            if !of.is_empty() {
                let cards = of.into_iter().map(card).collect();
                rows.push(outside_rail(kit, (key, title, None), cards));
            }
        }
    }
    if rows.is_empty() {
        // The chosen chip has no hits, the other kinds do.
        rows.push(nothing(
            kit,
            swiftly_l10n::tr("Nichts gefunden"),
            width + 2.0 * metric::MARGIN,
            touch::SPACE_XL,
        ));
    }
    Node::vstack(Align::Start, Some(0.0), rows)
}

/// A rail of what the library lacks.
fn outside_rail(
    kit: &Kit,
    (key, title, all): (&str, &str, Option<Route>),
    cards: Vec<Card>,
) -> Node {
    let look = RailLook {
        tile: metric::TILE,
        margin: metric::MARGIN,
        below: metric::RAIL_GAP,
    };
    tile::rail(kit, key, title, all, cards, look)
}

/// The best hit: picture, name, what it is, and the white play button where it can be started at once.
fn card(kit: &Kit, row: &vm::EntityRow, width: f32) -> Node {
    use vm::EntityKind as K;
    let id = row.id.clone();
    let collection =
        |kind| Do::PlayCollection(CollectionRef::new(kind, row.id.clone(), row.title.clone()));
    let play_song = || {
        Do::PagePlay(PageIntent::Search(vm::SearchIntent::PlaySong {
            id: row.id.clone(),
        }))
    };
    // An artist has nothing to start without the page.
    let (open, play) = match row.kind {
        K::Song => (play_song(), Some(play_song())),
        K::Album => (
            Do::Open(Route::Album(id)),
            Some(collection(CollectionKind::Album)),
        ),
        K::Playlist => (
            Do::Open(Route::Playlist(id)),
            Some(collection(CollectionKind::Playlist)),
        ),
        K::Artist => (Do::Open(Route::Artist(id)), None),
    };
    // An artist's own line only counts the albums.
    let line = match row.kind {
        K::Artist => swiftly_l10n::tr("Künstler").to_owned(),
        K::Album => match &row.line {
            Some(line) => format!("{} · {line}", swiftly_l10n::tr("Album")),
            None => swiftly_l10n::tr("Album").to_owned(),
        },
        K::Playlist | K::Song => row.line.clone().unwrap_or_default(),
    };
    let (radius, glyph) = if row.kind == K::Artist {
        (TOP_PICTURE / 2.0, "user")
    } else {
        (touch::RADIUS_SMALL, kit::NO_COVER)
    };
    let pad = touch::SPACE_PAGE;
    // Both lines end before the play button.
    let room = if play.is_some() {
        touch::SIZE_CONTROL_HEIGHT + touch::SPACE_MD
    } else {
        0.0
    };
    let body = Node::vstack(
        Align::Start,
        Some(touch::SPACE_XS),
        vec![
            kit.cover(row.images.as_ref(), TOP_PICTURE, radius, glyph),
            Node::spacer(),
            kit.text(
                &row.title,
                kit::sized(touch::TEXT_TITLE_LARGE, TOP_NAME, 700),
                tone::TEXT_PRIMARY,
                1,
            )
            .padding(kit::insets(0.0, 0.0, 0.0, room)),
            kit.text(&line, kit::QUIET, tone::TEXT_SECONDARY, 1)
                .padding(kit::insets(0.0, 0.0, 0.0, room)),
        ],
    )
    .padding(kit::insets(pad, pad, pad, pad))
    .frame(Some(width), Some(TOP.1), Alignment::LEADING)
    .background(
        Node::rect(color(tone::SURFACE_CONTROL), TOP_CORNER),
        Alignment::CENTER,
    )
    .overlay(tile::light(TOP_CORNER), Alignment::CENTER);
    let body = kit
        .pressable(
            body,
            "top-hit",
            &tile::spoken(
                &row.title,
                Some(&line).filter(|l| !l.is_empty()).map(String::as_str),
            ),
            TOP_CORNER,
            open,
        )
        .press_style(PressStyle::Row)
        .hoverable();
    let body = tile::with_menu(kit, body, "top-hit", Offer::of_row("top-hit", row));
    let Some(play) = play else {
        return body;
    };
    let disc = touch::SIZE_CONTROL_HEIGHT;
    let button = kit
        .pressable(
            kit::boxed(kit.icon("play.fill", 18.0, tone::SURFACE_BASE), disc, disc)
                .background(Node::rect(kit::white(1.0), disc / 2.0), Alignment::CENTER),
            "top-hit:play",
            swiftly_l10n::tr("Abspielen"),
            disc / 2.0,
            play,
        )
        .press_style(PressStyle::Text)
        .padding(kit::insets(pad, pad, pad, pad));
    body.overlay(button, Alignment::BOTTOM_TRAILING)
}
