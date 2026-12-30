//! Start: "Weiterhören" and the rails under it.

use swiftly_design::tokens_generated::{color as tone, touch};
use swiftly_layout::{Align, Alignment, Axis};
use swiftly_music_vm as vm;
use swiftly_ui::{Node, PressStyle};

use super::kit::{self, Kit};
use super::tile::{self, Card, Offer, RailLook};
use super::{Do, MainShown, SCROLL, states};
use crate::metric::{self, Layout};
use crate::nav::Route;

/// "Weiterhören" (`WideListenAgain`): the titles, and the least width of one.
const AGAIN: usize = 9;
const AGAIN_LEAST: f32 = 236.0;
/// A title: its height, its cover, the heart on it.
const AGAIN_ROW: f32 = 72.0;
const AGAIN_COVER: f32 = 56.0;
const AGAIN_HEART: f32 = 22.0;
const AGAIN_GAP: (f32, f32) = (touch::SPACE_SM, touch::SPACE_XS);
/// The waves of what plays.
const MARKER: f32 = 18.0;

pub(crate) fn page(kit: &Kit, m: &MainShown, lay: &Layout, clearance: f32) -> Node {
    // Nothing is stored to show: that the server refuses the sign-in counts before everything else.
    if m.expired && m.rails.rails.is_empty() {
        return states::expired(kit, lay);
    }
    let has_content = !m.rails.grid.is_empty() || !m.rails.rails.is_empty();
    match m.status.as_ref() {
        vm::StartStatus::Empty { title, .. } => states::status(
            kit,
            lay,
            "audio-lines",
            title,
            None,
            Some((swiftly_l10n::tr("Neu laden"), Do::StartRefresh)),
        ),
        vm::StartStatus::Offline {
            title, retry_label, ..
        } => states::status(
            kit,
            lay,
            "wifi-slash",
            states::offline(kit, title),
            None,
            Some((retry_label, Do::StartAgain)),
        ),
        vm::StartStatus::Failed {
            message,
            retry_label,
        } => states::status(
            kit,
            lay,
            "wifi-slash",
            swiftly_l10n::tr("Server ist abgetaucht"),
            Some(message),
            Some((retry_label, Do::StartAgain)),
        ),
        _ if m.shapes => shapes(lay),
        _ if has_content => content(kit, m, lay, clearance),
        _ => Node::fixed(lay.page, lay.height)
            .a11y_label(swiftly_ui::a11y::Role::Status, swiftly_l10n::tr("Lädt")),
    }
}

/// The rails Start shows here: the playlists stand in the sidebar, and what the library lacks only while it can be asked for.
fn rails(part: &vm::RailsPart, asks: bool) -> impl Iterator<Item = &vm::Rail> {
    part.rails.iter().filter(move |r| {
        r.kind != vm::RailKind::Playlists
            && (asks
                || !r
                    .tiles
                    .iter()
                    .any(|t| matches!(t.target, vm::TileTarget::Outside(_))))
    })
}

fn content(kit: &Kit, m: &MainShown, lay: &Layout, clearance: f32) -> Node {
    let inset = |row: Node| row.padding(kit::insets(0.0, metric::MARGIN, 0.0, metric::MARGIN));
    let card = (m.expired_card).then(|| inset(states::expired_card(kit, lay.inner())));
    let outage = (m.rails.outage.as_ref())
        .map(|text| inset(states::outage(kit, text, lay.inner(), Do::StartRefresh)));
    let mut rows = Vec::new();
    let again = again(&m.rails);
    if !again.is_empty() {
        rows.push(listen_again(kit, m, &again, lay));
    }
    #[cfg(feature = "share")]
    rows.extend(
        m.hint
            .map(|h| super::support::hint(kit, h, lay).key("support-hint-box")),
    );
    for rail in rails(&m.rails, m.asks.is_some()) {
        let key = format!("{:?}", rail.kind);
        let genre = rail.kind == vm::RailKind::Genres;
        let cards = rail
            .tiles
            .iter()
            .map(|t| Card::of(&key, t, genre))
            .collect();
        rows.push(
            tile::rail(
                kit,
                &key,
                &rail.title,
                all(rail),
                cards,
                RailLook {
                    tile: metric::TILE,
                    margin: metric::MARGIN,
                    below: metric::RAIL_GAP,
                },
            )
            .key(format!("rail-box:{key}").as_str()),
        );
    }
    let column = states::under_notices([card, outage], rows).padding(kit::insets(
        metric::PAGE_TOP + metric::START_TOP,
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

/// Where "Alle" beside a rail leads (`WideStartRail.all`).
fn all(rail: &vm::Rail) -> Option<Route> {
    use vm::RailKind as K;
    if rail.tiles.len() <= 3 {
        return None;
    }
    match &rail.kind {
        K::GenreAlbums { name } => Some(Route::Genre(name.clone())),
        K::NewReleases
        | K::Added
        | K::Frequent
        | K::Genres
        | K::Mixes
        | K::FavouriteAlbums
        | K::Unheard => Some(Route::Rail(rail.kind.clone())),
        _ => None,
    }
}

/// One title of "Weiterhören".
struct Again<'a> {
    key: String,
    target: &'a vm::TileTarget,
    title: &'a str,
    line: Option<&'a str>,
    images: Option<&'a vm::ImageUrls>,
    person: bool,
}

/// Always nine: what was heard last, then what is heard often and what came last into the library.
fn again(part: &vm::RailsPart) -> Vec<Again<'_>> {
    let mut out: Vec<Again<'_>> = (part.grid.iter())
        .map(|i| Again {
            key: format!("quick:{}", i.id),
            target: &i.target,
            title: &i.title,
            line: i.line.as_deref(),
            images: i.image.as_ref(),
            person: i.kind == vm::GridKind::Artist,
        })
        .collect();
    let of = |kind: vm::RailKind| {
        (part.rails.iter())
            .filter(move |r| r.kind == kind)
            .flat_map(|r| &r.tiles)
    };
    for tile in of(vm::RailKind::Frequent).chain(of(vm::RailKind::Added)) {
        if out.len() >= AGAIN {
            break;
        }
        let route = Route::of(&tile.target);
        if out.iter().all(|a| Route::of(a.target) != route) {
            out.push(Again {
                key: format!("quick:more:{}", tile.id),
                target: &tile.target,
                title: &tile.title,
                line: tile.line.as_deref(),
                images: tile.images.as_ref(),
                person: false,
            });
        }
    }
    out.truncate(AGAIN);
    out
}

/// The columns of "Weiterhören", and how wide a title is. Two where three would cut the names. The covers begin on the line of
/// the heading, the light under the pointer 8 before it.
fn again_columns(lay: &Layout) -> (usize, f32) {
    let (gap, inner) = (AGAIN_GAP.0, lay.inner());
    let count = if inner < 3.0 * AGAIN_LEAST + 2.0 * gap {
        2
    } else {
        3
    };
    let room = inner + 2.0 * touch::SPACE_SM - gap * (count - 1) as f32;
    (count, (room / count as f32).max(0.0))
}

/// The rows of "Weiterhören" under their heading.
fn again_block(heading: Node, titles: Vec<Node>, columns: usize) -> Node {
    let margin = metric::MARGIN;
    let mut rows = Vec::new();
    let mut titles = titles.into_iter().peekable();
    while titles.peek().is_some() {
        let row = titles.by_ref().take(columns).collect();
        rows.push(Node::hstack(Align::Start, Some(AGAIN_GAP.0), row));
    }
    let beside = margin - touch::SPACE_SM;
    Node::vstack(
        Align::Start,
        Some(metric::TITLE_TO_TILES),
        vec![
            kit::tall(heading, metric::RAIL_TITLE, Alignment::LEADING)
                .padding(kit::insets(0.0, margin, 0.0, margin)),
            Node::vstack(Align::Start, Some(AGAIN_GAP.1), rows)
                .padding(kit::insets(0.0, beside, 0.0, beside)),
        ],
    )
    .padding(kit::insets(0.0, 0.0, metric::RAIL_GAP, 0.0))
}

fn listen_again(kit: &Kit, m: &MainShown, items: &[Again<'_>], lay: &Layout) -> Node {
    let (columns, width) = again_columns(lay);
    // Two columns show full rows only.
    let most = if columns == 2 { AGAIN - 1 } else { AGAIN };
    let titles = (items.iter().take(most))
        .map(|i| again_row(kit, m, i, width))
        .collect();
    let word = swiftly_l10n::tr("Weiterhören");
    again_block(super::artist::heading(kit, word), titles, columns)
}

/// What stands on a title without a picture.
fn no_picture(person: bool) -> &'static str {
    if person { "user" } else { kit::NO_COVER }
}

fn again_row(kit: &Kit, m: &MainShown, item: &Again<'_>, width: f32) -> Node {
    let route = Route::of(item.target);
    let plays = m.now.entry.is_some()
        && matches!(&route, Route::Album(id) if m.now.album_id.as_ref() == Some(id));
    let radius = metric::CORNER_SMALL;
    let cover = if route == Route::Favourites {
        kit.heart(AGAIN_COVER, radius, AGAIN_HEART / AGAIN_COVER)
    } else {
        kit.cover(item.images, AGAIN_COVER, radius, no_picture(item.person))
    };
    let ink = if plays {
        kit::accent()
    } else {
        tone::TEXT_PRIMARY
    };
    let mut lines = vec![kit.text(item.title, kit::TITLE, ink, 1)];
    lines.extend((item.line).map(|l| kit.text(l, kit::QUIET, tone::TEXT_SECONDARY, 1)));
    let mut parts = vec![
        cover,
        Node::vstack(Align::Start, Some(2.0), lines).layout_priority(1.0),
        Node::rest(),
    ];
    if plays {
        parts.push(
            kit.wave(MARKER)
                .padding(kit::insets(0.0, 0.0, 0.0, touch::SPACE_SM)),
        );
    }
    let pad = touch::SPACE_SM;
    let body = Node::hstack(Align::Center, Some(touch::SPACE_MD), parts)
        .padding(kit::insets(0.0, pad, 0.0, pad))
        .frame(Some(width), Some(AGAIN_ROW), Alignment::LEADING);
    let node = kit
        .pressable_if(
            route.is_built(),
            body,
            &item.key,
            &tile::spoken(item.title, item.line),
            metric::CORNER,
            Do::Open(route),
        )
        .press_style(PressStyle::Row)
        .hover_surface(kit::white(0.1), metric::CORNER)
        .selected(plays);
    tile::with_menu(
        kit,
        node,
        &item.key,
        Offer::of_target(&item.key, item.target),
    )
}

/// The page that is coming, as quiet surfaces in its places.
fn shapes(lay: &Layout) -> Node {
    let (columns, width) = again_columns(lay);
    let title = || {
        let pad = touch::SPACE_SM;
        Node::hstack(
            Align::Center,
            Some(touch::SPACE_MD),
            vec![
                states::shape(AGAIN_COVER, AGAIN_COVER, metric::CORNER_SMALL),
                states::shape(110.0, 14.0, 7.0),
            ],
        )
        .padding(kit::insets(0.0, pad, 0.0, pad))
        .frame(Some(width), Some(AGAIN_ROW), Alignment::LEADING)
    };
    let most = if columns == 2 { AGAIN - 1 } else { AGAIN };
    let mut rows = vec![again_block(
        states::shape(150.0, 18.0, 9.0),
        (0..most).map(|_| title()).collect(),
        columns,
    )];
    let count = (lay.page / (metric::TILE + touch::SPACE_TILE_GAP)).ceil() as usize;
    for _ in 0..4 {
        let tile = || {
            Node::vstack(
                Align::Start,
                Some(0.0),
                vec![
                    states::shape(metric::TILE, metric::TILE, metric::CORNER),
                    states::shape(120.0, 12.0, 6.0).padding(kit::insets(10.0, 0.0, 6.0, 0.0)),
                    states::shape(80.0, 12.0, 6.0),
                ],
            )
            .frame(
                Some(metric::TILE),
                Some(metric::TILE + metric::CAPTIONS),
                Alignment::TOP_LEADING,
            )
        };
        rows.push(
            Node::vstack(
                Align::Start,
                Some(metric::TITLE_TO_TILES),
                vec![
                    kit::tall(
                        states::shape(150.0, 18.0, 9.0),
                        metric::RAIL_TITLE,
                        Alignment::LEADING,
                    ),
                    Node::hstack(
                        Align::Start,
                        Some(touch::SPACE_TILE_GAP),
                        (0..count).map(|_| tile()).collect(),
                    ),
                ],
            )
            .padding(kit::insets(0.0, metric::MARGIN, metric::RAIL_GAP, 0.0)),
        );
    }
    Node::vstack(Align::Start, Some(0.0), rows)
        .padding(kit::insets(
            metric::PAGE_TOP + metric::START_TOP,
            0.0,
            0.0,
            0.0,
        ))
        .frame(Some(lay.page), Some(lay.height), Alignment::TOP_LEADING)
        .clipped()
        .a11y_label(swiftly_ui::a11y::Role::Status, swiftly_l10n::tr("Lädt"))
}

#[cfg(test)]
mod tests {
    use super::{kit, no_picture};

    #[test]
    fn an_artist_without_a_picture_is_a_person_under_listen_again() {
        assert_eq!(no_picture(true), "user");
        assert_eq!(no_picture(false), kit::NO_COVER);
    }
}
