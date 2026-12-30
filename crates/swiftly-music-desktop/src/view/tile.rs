//! Covers with their two lines under them, and the rails and grids they stand in.

use swiftly_design::Colour;
use swiftly_design::tokens_generated::{color as tone, touch};
use swiftly_layout::{Align, Alignment, Axis, Size};
use swiftly_music::genre_merge::genre_key;
use swiftly_music::model::{CollectionKind, CollectionRef};
use swiftly_music::offline::DownloadState;
use swiftly_music::start_rules::MixSuggestionTarget;
use swiftly_music_vm as vm;
use swiftly_ui::{Node, PressStyle};

use super::genre_look;
use super::kit::{self, Kit};
use super::outside::{self, Asked};
use super::{Do, downloaded, states};
use crate::metric;
use crate::nav::Route;

/// The cover under the pointer (`WidePlayable.shade`).
const SHADE: f32 = 0.28;
/// What gets lighter under the pointer because it has nothing to play.
const LIGHT: f32 = 0.05;
/// The room over and under the tiles of a row, for the mark of the keyboard.
const GROWS: f32 = 6.0;
/// The glyph of the play mark.
const PLAY_GLYPH: f32 = 18.0;
/// The heart's glyph on a tile.
const HEART: f32 = 0.35;
/// The mark of what is loaded, in front of the second line (`DownloadedMark`).
const LOADED: f32 = 13.0;
/// The state of a download on the cover: the dark disc, its distance from the corner, the mark in it (`WideDownloadedTile`).
const BADGE: f32 = 34.0;
const BADGE_INSET: f32 = 6.0;
const BADGE_MARK: f32 = 20.0;
const BADGE_DARK: f32 = 0.8;

/// The form of a tile.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Form {
    Square,
    /// An artist: a round picture, the name under its middle.
    Round,
    /// Lieblingssongs.
    Heart,
    /// A genre: a wide low card.
    Genre,
}

/// What a tile shows.
#[derive(Clone)]
pub(crate) struct Card {
    pub key: String,
    pub title: String,
    pub line: Option<String>,
    /// The artist `line` names, where a click on it leads.
    pub by: Option<String>,
    pub images: Option<vm::ImageUrls>,
    pub mosaic: Vec<vm::ImageUrls>,
    pub route: Route,
    /// What the play mark starts; without it there is none.
    pub plays: Option<Do>,
    pub form: Form,
    pub extra: Extra,
}

/// The menu of a tile, and what only one of the songs on this computer has, or one of something the library lacks.
#[derive(Clone, Default)]
pub(crate) struct Extra {
    pub badge: Option<Badge>,
    /// The menu of the right click.
    pub menu: Option<Do>,
    /// What a click does instead of opening the page.
    pub instead: Option<Do>,
    /// Something the library lacks: where the request for it stands.
    pub asked: Option<Asked>,
    /// It lies on this computer whole.
    pub loaded: bool,
    /// Only the server has it: without a network it cannot be heard, and the tile is dim.
    pub away: bool,
    /// Stands instead of a cover.
    pub glyph: Option<Own>,
}

/// The glyph of a tile without a cover: its name, the share of the tile it takes, its colour.
#[derive(Clone, Copy)]
pub(crate) struct Own {
    pub name: &'static str,
    pub share: f32,
    pub ink: Colour,
}

impl Extra {
    fn new(offer: Option<Offer>, loaded: bool) -> Self {
        Self {
            menu: offer.map(Offer::menu),
            loaded,
            ..Self::default()
        }
    }
}

/// What a right click on an album, a playlist or an artist offers: what its tile or row knows of it (`CollectionMenu`).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Offer {
    /// The node it opens on.
    pub key: String,
    pub of: CollectionRef,
    /// Where the download stands; `None`: the tile does not know it, and the menu has no such row.
    pub download: Option<DownloadState>,
    /// The heart of an album, in the same way.
    pub favourite: Option<bool>,
    /// The artist whose page is one entry away.
    pub artist: Option<String>,
    /// A playlist that is renamed and deleted from here.
    pub edits: bool,
}

impl Offer {
    /// The menu of `of`, of which nothing more is known yet; an audiobook has none.
    fn new(key: &str, of: CollectionRef) -> Option<Self> {
        (of.kind != CollectionKind::Audiobook).then(|| Self {
            key: key.to_owned(),
            of,
            download: None,
            favourite: None,
            artist: None,
            edits: false,
        })
    }

    /// The menu of what a tile of Start leads to.
    pub(crate) fn of_target(key: &str, target: &vm::TileTarget) -> Option<Self> {
        match target {
            vm::TileTarget::Collection(of) => Self::new(key, of.clone()),
            _ => None,
        }
    }

    /// The menu of a row of the library or a hit; a song has its own.
    pub(crate) fn of_row(key: &str, row: &vm::EntityRow) -> Option<Self> {
        let kind = match row.kind {
            vm::EntityKind::Song => return None,
            vm::EntityKind::Album => CollectionKind::Album,
            vm::EntityKind::Playlist => CollectionKind::Playlist,
            vm::EntityKind::Artist => CollectionKind::Artist,
        };
        let of = CollectionRef::new(kind, row.id.clone(), row.title.clone());
        Some(Self {
            download: Some(downloaded::state(row)),
            favourite: Some(row.favourite),
            artist: row.artist_id.clone(),
            ..Self::new(key, of)?
        })
    }

    /// The menu of a playlist that may be changed where it stands.
    pub(crate) fn editable(mut self) -> Self {
        self.edits = true;
        self
    }

    pub(crate) fn menu(self) -> Do {
        Do::TileMenu(Box::new(self))
    }
}

/// How far the download behind a tile is.
#[derive(Clone, Copy)]
pub(crate) enum Badge {
    /// The loaded share.
    Ring(f32),
    Failed,
}

impl Card {
    /// A tile of a rail of Start, or of the longer list behind it.
    pub(crate) fn of(rail: &str, tile: &vm::Tile, genre: bool) -> Self {
        let route = Route::of(&tile.target);
        let form = match &route {
            _ if genre => Form::Genre,
            Route::Artist(_) => Form::Round,
            Route::Favourites => Form::Heart,
            _ => Form::Square,
        };
        let key = format!("tile:{rail}:{}", tile.id);
        let menu = Offer::of_target(&key, &tile.target).map(|o| Offer {
            download: Some(if tile.downloaded {
                DownloadState::Loaded
            } else {
                DownloadState::NotLoaded
            }),
            favourite: tile.favourite,
            artist: tile.artist_id.clone().filter(|_| form != Form::Round),
            ..o
        });
        Self {
            key,
            title: tile.title.clone(),
            line: tile.line.clone(),
            by: matches!(route, Route::Album(_))
                .then(|| tile.artist_id.clone())
                .flatten(),
            images: tile.images.clone(),
            mosaic: tile.mosaic.clone(),
            route,
            plays: plays(&tile.target, &tile.title),
            form,
            extra: Extra::new(menu, tile.downloaded),
        }
    }

    /// An album of the rail `rail`.
    pub(crate) fn album(rail: &str, card: &vm::AlbumCard) -> Self {
        let key = format!("tile:{rail}:{}", card.row_key);
        let of = CollectionRef::new(CollectionKind::Album, card.id.clone(), card.title.clone());
        let menu = Offer::new(&key, of.clone()).map(|o| Offer {
            favourite: card.favourite,
            artist: card.artist_id.clone(),
            ..o
        });
        Self {
            key,
            title: card.title.clone(),
            line: card.line.clone(),
            // Here the line is the year.
            by: None,
            images: card.images.clone(),
            mosaic: Vec::new(),
            route: Route::Album(card.id.clone()),
            plays: Some(Do::PlayCollection(of)),
            form: Form::Square,
            // The core does not say it of an album of these rails.
            extra: Extra::new(menu, false),
        }
    }

    /// An album, an artist or a playlist of a list; a song has no tile.
    pub(crate) fn entity(rail: &str, row: &vm::EntityRow) -> Option<Self> {
        let id = row.id.clone();
        let (route, kind, form) = match row.kind {
            vm::EntityKind::Song => return None,
            vm::EntityKind::Album => (Route::Album(id), Some(CollectionKind::Album), Form::Square),
            vm::EntityKind::Playlist => (
                Route::Playlist(id),
                Some(CollectionKind::Playlist),
                Form::Square,
            ),
            vm::EntityKind::Artist => (Route::Artist(id), None, Form::Round),
        };
        let key = format!("tile:{rail}:{}", row.key);
        let menu = Offer::of_row(&key, row);
        Some(Self {
            key,
            title: row.title.clone(),
            line: row.line.clone(),
            by: (row.kind == vm::EntityKind::Album)
                .then(|| row.artist_id.clone())
                .flatten(),
            images: row.images.clone(),
            mosaic: Vec::new(),
            route,
            plays: kind.map(|k| {
                Do::PlayCollection(CollectionRef::new(k, row.id.clone(), row.title.clone()))
            }),
            form,
            extra: Extra {
                away: row.kind != vm::EntityKind::Artist
                    && matches!(
                        downloaded::state(row),
                        DownloadState::NotLoaded | DownloadState::Failed
                    ),
                ..Extra::new(menu, row.downloaded)
            },
        })
    }

    /// The same tile where playlists are renamed and deleted: in the library.
    pub(crate) fn editable(mut self) -> Self {
        self.extra.menu = match self.extra.menu.take() {
            Some(Do::TileMenu(offer)) if offer.of.kind == CollectionKind::Playlist => {
                Some(offer.editable().menu())
            }
            menu => menu,
        };
        self
    }

    /// What the library has first: Lieblingssongs and "Geladen".
    pub(crate) fn pinned(pinned: &vm::PinnedView) -> Self {
        let stored = pinned.kind == vm::PinnedKind::Downloaded;
        let (key, route, form) = if stored {
            ("tile:list:downloaded", Route::Downloaded, Form::Square)
        } else {
            ("tile:list:heart", Route::Favourites, Form::Heart)
        };
        Self {
            key: key.to_owned(),
            title: pinned.title.clone(),
            line: pinned.line.clone(),
            by: None,
            images: None,
            mosaic: Vec::new(),
            route,
            plays: (!stored).then(|| play_favourites(&pinned.title)),
            form,
            extra: Extra {
                glyph: stored.then_some(Own {
                    name: "arrow-down",
                    share: 0.3,
                    ink: tone::TEXT_PRIMARY,
                }),
                ..Extra::default()
            },
        }
    }

    /// A genre of the search.
    pub(crate) fn genre(genre: &vm::GenreTile) -> Self {
        Self {
            key: format!("tile:genre:{}", genre.name),
            title: genre.name.clone(),
            line: None,
            by: None,
            images: genre.images.clone(),
            mosaic: Vec::new(),
            route: Route::Genre(genre.name.clone()),
            plays: None,
            form: Form::Genre,
            extra: Extra::default(),
        }
    }
}

/// Lieblingssongs from the top.
pub(crate) fn play_favourites(title: &str) -> Do {
    let id = downloaded::HEART.to_owned();
    Do::PlayCollection(CollectionRef::new(
        CollectionKind::Playlist,
        id,
        title.to_owned(),
    ))
}

/// Albums, playlists and mixes have something to play; an artist, a genre and an album outside the library do not.
fn plays(target: &vm::TileTarget, title: &str) -> Option<Do> {
    use swiftly_music::model::CollectionKind as K;
    match target {
        vm::TileTarget::Collection(c) if matches!(c.kind, K::Album | K::Playlist) => {
            Some(Do::PlayCollection(c.clone()))
        }
        vm::TileTarget::Favourites => Some(play_favourites(title)),
        vm::TileTarget::Mix(MixSuggestionTarget::Artist { id, name }) => Some(Do::Collect(
            CollectionRef::new(K::Artist, id.clone(), name.clone()),
            vm::CollectionAction::Mix,
        )),
        // The core knows a genre's mix as a playlist with this id.
        vm::TileTarget::Mix(MixSuggestionTarget::Genre(name)) => {
            let id = format!("mix:g:{}", genre_key(name));
            Some(Do::PlayCollection(CollectionRef::new(
                K::Playlist,
                id,
                name.clone(),
            )))
        }
        _ => None,
    }
}

/// The room under a tile's picture.
fn captions(card: &Card) -> f32 {
    if card.form == Form::Round {
        metric::CAPTION
    } else {
        metric::CAPTIONS
    }
}

/// The room under the pictures of a row: the tallest of its tiles.
fn under(cards: &[Card]) -> f32 {
    cards.iter().map(captions).fold(metric::CAPTION, f32::max)
}

/// One tile, `side` wide.
pub(crate) fn tile(kit: &Kit, card: &Card, side: f32) -> Node {
    if card.form == Form::Genre {
        return genre(kit, card, side);
    }
    let round = card.form == Form::Round;
    let radius = if round { side / 2.0 } else { metric::CORNER };
    let picture = if card.form == Form::Heart {
        kit.heart(side, radius, HEART)
    } else if let Some(glyph) = card.extra.glyph {
        let glyph = kit.icon(glyph.name, (side * glyph.share).round(), glyph.ink);
        kit::boxed(glyph, side, side).background(
            Node::rect(swiftly_ui::components::color(tone::SURFACE_CONTROL), radius),
            Alignment::CENTER,
        )
    } else if kit::shows_four(&card.mosaic) {
        kit.mosaic(&card.mosaic, side, radius)
    } else {
        let one = card.images.as_ref().or_else(|| card.mosaic.first());
        kit.cover(
            one,
            side,
            radius,
            if round { "user" } else { kit::NO_COVER },
        )
    };
    let mut cover = picture.overlay(edge(radius), Alignment::CENTER);
    if card.plays.is_none() {
        cover = cover.overlay(light(radius), Alignment::CENTER);
    }
    if let Some(badge) = card.extra.badge {
        cover = cover.overlay(mark(kit, badge), Alignment::TOP_TRAILING);
    }
    // Over a round picture there is no corner for it: the page says it.
    if let Some(asked) = card.extra.asked.as_ref().filter(|_| !round) {
        cover = cover.overlay(outside::mark(kit, &card.key, asked), Alignment::TOP_LEADING);
    }
    if let Some(plays) = &card.plays {
        let disc = kit::boxed(
            kit.icon("play.fill", PLAY_GLYPH, tone::SURFACE_BASE),
            metric::PLAY_MARK,
            metric::PLAY_MARK,
        )
        .background(
            Node::rect(kit::white(1.0), metric::PLAY_MARK / 2.0),
            Alignment::CENTER,
        )
        .on_tap(kit.on(&format!("{}:play", card.key), plays.clone()))
        .press_style(PressStyle::Text)
        .a11y_hidden()
        .key(format!("{}:play", card.key).as_str());
        let inset = metric::PLAY_INSET;
        cover = cover.overlay(
            Node::rect(kit::ground().with_alpha(SHADE), radius)
                .overlay(
                    disc.padding(kit::insets(inset, inset, inset, inset)),
                    Alignment::BOTTOM_TRAILING,
                )
                .frame(Some(side), Some(side), Alignment::CENTER)
                .under_pointer(true),
            Alignment::CENTER,
        );
    }
    let mut label = spoken(&card.title, card.line.as_deref());
    if let Some(word) = (card.extra.asked.as_ref()).and_then(|a| crate::asking::word(&a.status)) {
        label = spoken(&label, Some(word));
    }
    if card.extra.loaded {
        label = spoken(&label, Some(swiftly_l10n::tr("Geladen")));
    }
    let title = kit.text(&card.title, touch::TEXT_LABEL_TILE, tone::TEXT_PRIMARY, 1);
    let mut lines = vec![title];
    // Under a round picture stands only the name.
    if !round {
        lines.extend(second_line(kit, card));
    }
    let (within, place) = if round {
        (Align::Center, Alignment::CENTER)
    } else {
        (Align::Start, Alignment::LEADING)
    };
    let words = Node::vstack(within, Some(metric::CAPTION_GAP), lines)
        .padding(kit::insets(touch::SPACE_SM, 0.0, 0.0, 0.0))
        .frame(Some(side), None, place);
    let body = Node::vstack(Align::Start, Some(0.0), vec![cover, words]).frame(
        Some(side),
        Some(side + captions(card)),
        Alignment::TOP_LEADING,
    );
    let what = card.extra.instead.clone();
    let node = kit
        .pressable_if(
            what.is_some() || card.route.is_built(),
            body,
            &card.key,
            &label,
            radius,
            what.unwrap_or_else(|| Do::Open(card.route.clone())),
        )
        .press_style(PressStyle::Row)
        .hoverable();
    let node = if card.extra.away && !kit.online.get() {
        node.opacity(touch::STATE_DISABLED_OPACITY, kit::STILL)
    } else {
        node
    };
    match &card.extra.menu {
        Some(menu) => node.on_secondary(kit.on(&format!("{}:menu", card.key), menu.clone())),
        None => node,
    }
}

/// What has nothing to play only gets lighter under the pointer.
pub(super) fn light(radius: f32) -> Node {
    Node::rect(kit::white(LIGHT), radius).under_pointer(true)
}

/// The quiet line under the name, behind the mark of what is loaded.
fn second_line(kit: &Kit, card: &Card) -> Option<Node> {
    let line = card.line.as_ref().map(|l| match &card.by {
        Some(artist) => kit.way(
            &format!("{}:artist", card.key),
            l,
            kit::QUIET,
            swiftly_ui::components::color(tone::TEXT_SECONDARY),
            Do::Open(Route::Artist(artist.clone())),
        ),
        None => kit.text(l, kit::QUIET, tone::TEXT_SECONDARY, 1),
    });
    if !card.extra.loaded {
        return line;
    }
    let mark = kit.icon("arrow-circle-down.fill", LOADED, kit::accent());
    let parts = std::iter::once(mark).chain(line).collect();
    Some(Node::hstack(Align::Center, Some(touch::SPACE_XS), parts))
}

fn mark(kit: &Kit, badge: Badge) -> Node {
    let mark = match badge {
        Badge::Ring(share) => states::ring(BADGE_MARK, share),
        Badge::Failed => kit.icon("circle-alert", BADGE_MARK, tone::STATE_ERROR),
    };
    let ground = Node::rect(kit::ground().with_alpha(BADGE_DARK), BADGE / 2.0);
    kit::boxed(mark, BADGE, BADGE)
        .background(ground, Alignment::CENTER)
        .padding(kit::insets(BADGE_INSET, 0.0, 0.0, BADGE_INSET))
        .a11y_hidden()
}

/// A genre: its fixed colour, the name in the middle of the height, at the right a cover from it; without one its glyph large
/// and quiet.
fn genre(kit: &Kit, card: &Card, width: f32) -> Node {
    const GLYPH: f32 = 72.0;
    const COVER: f32 = 56.0;
    let radius = metric::CORNER_AREA;
    let height = metric::GENRE.1;
    // The colour belongs to the genre, whatever the tile calls it.
    let name = match &card.route {
        Route::Genre(name) => name.as_str(),
        _ => card.title.as_str(),
    };
    let ground = Node::rect(genre_look::ground(name), radius).frame(
        Some(width),
        Some(height),
        Alignment::CENTER,
    );
    let (ground, right) = match &card.images {
        Some(images) => {
            let cover = kit
                .cover(Some(images), COVER, metric::CORNER, kit::NO_COVER)
                .padding(kit::insets(0.0, 0.0, 0.0, touch::SPACE_SM));
            let right = COVER + 2.0 * touch::SPACE_SM;
            (ground.overlay(cover, Alignment::TRAILING), right)
        }
        None => {
            let glyph = (kit.icons).node(genre_look::icon(name), GLYPH, true, kit::white(0.22));
            // The glyph runs off the upper right corner.
            let ground = ground
                .overlay(
                    glyph.offset(10.0, -4.0, kit::STILL),
                    Alignment::TOP_TRAILING,
                )
                .clipped_rounded(radius);
            (ground, touch::SPACE_LG)
        }
    };
    let words = kit
        .text(&card.title, kit::TITLE, tone::TEXT_PRIMARY, 1)
        .padding(kit::insets(0.0, touch::SPACE_LG, 0.0, right))
        .frame(Some(width), Some(height), Alignment::LEADING);
    let body = ground
        .overlay(light(radius), Alignment::CENTER)
        .overlay(words, Alignment::CENTER)
        .frame(Some(width), Some(height), Alignment::CENTER);
    kit.pressable_if(
        card.route.is_built(),
        body,
        &card.key,
        &card.title,
        radius,
        Do::Open(card.route.clone()),
    )
    .press_style(PressStyle::Row)
    .hoverable()
}

/// The fine line that parts a dark cover from the page.
pub(crate) fn edge(radius: f32) -> Node {
    Node::flexible().paint(swiftly_ui::Paint::Stroke {
        color: swiftly_ui::components::color(tone::MUSIC_COVER_EDGE),
        width: touch::MUSIC_COVER_EDGE_WIDTH,
        radius,
    })
}

pub(crate) fn spoken(title: &str, line: Option<&str>) -> String {
    match line {
        Some(line) => format!("{title}, {line}"),
        None => title.to_owned(),
    }
}

/// A heading and a row of tiles that is scrolled sideways.
pub(crate) fn rail(
    kit: &Kit,
    key: &str,
    title: &str,
    all: Option<Route>,
    cards: Vec<Card>,
    look: RailLook,
) -> Node {
    let margin = look.margin;
    let mut head = vec![
        kit.text(title, kit::HEADING, tone::TEXT_PRIMARY, 1)
            .a11y_label(swiftly_ui::a11y::Role::Heading, title),
        Node::rest(),
    ];
    if let Some(route) = all {
        head.push(more(kit, &format!("all:{key}"), title, route));
    }
    let head = kit::wide(
        Node::hstack(Align::Center, Some(touch::SPACE_MD), head),
        Alignment::LEADING,
    )
    .padding(kit::insets(0.0, margin, 0.0, margin))
    .frame(None, Some(metric::RAIL_TITLE), Alignment::LEADING);
    let (w, h) = if cards.first().is_some_and(|c| c.form == Form::Genre) {
        metric::GENRE
    } else {
        (look.tile, look.tile + under(&cards))
    };
    let kit2 = kit.clone();
    let tiles = Node::lazy_stack(
        Axis::Horizontal,
        touch::SPACE_TILE_GAP,
        cards.len(),
        Size::new(w, h),
        margin,
        margin,
        move |i| match cards.get(i) {
            Some(card) => tile(&kit2, card, w),
            None => Node::fixed(w, h),
        },
    );
    // The mark of the keyboard round a tile is not cut at the edge of its row.
    let tiles = tiles.padding(kit::insets(GROWS, 0.0, GROWS, 0.0));
    Node::vstack(
        Align::Start,
        Some(metric::TITLE_TO_TILES - GROWS),
        vec![
            head,
            Node::scroll(Axis::Horizontal, None, tiles)
                .rail_end(touch::SPACE_XL)
                .key(format!("rail:{key}").as_str())
                .frame(None, Some(h + 2.0 * GROWS), Alignment::TOP_LEADING),
        ],
    )
    .padding(kit::insets(0.0, 0.0, (look.below - GROWS).max(0.0), 0.0))
}

/// "Alle ›" beside a heading.
pub(crate) fn more(kit: &Kit, key: &str, title: &str, route: Route) -> Node {
    // The arrow is a letter, as on the Mac: it stands closer than a glyph and has the height of the word.
    let words = format!("{} \u{203A}", swiftly_l10n::tr("Alle"));
    let body = kit
        .text(&words, kit::BODY, tone::TEXT_TERTIARY, 1)
        .fixed_size(true, true);
    kit.pressable(
        body,
        key,
        &format!("{}, {title}", swiftly_l10n::tr("Alle")),
        touch::RADIUS_SMALL,
        Do::Open(route),
    )
    .press_style(PressStyle::Text)
}

/// Tiles that fill `width`, built only near the window, so a library of thousands draws a screen of them.
pub(crate) fn grid(kit: &Kit, cards: Vec<Card>, width: f32) -> Node {
    let genre = cards.first().is_some_and(|c| c.form == Form::Genre);
    let (least, gap) = if genre {
        (metric::GENRE.0, touch::SPACE_TILE_GAP)
    } else {
        (metric::TILE, metric::GRID_ROW)
    };
    let (count, side) = metric::columns(width, least);
    let height = if genre {
        metric::GENRE.1
    } else {
        side + under(&cards)
    };
    let kit = kit.clone();
    Node::lazy_stack(
        Axis::Vertical,
        gap,
        cards.len().div_ceil(count),
        Size::new(width, height),
        0.0,
        0.0,
        move |row| {
            let tiles = cards
                .iter()
                .skip(row * count)
                .take(count)
                .map(|c| tile(&kit, c, side))
                .collect();
            Node::hstack(Align::Start, Some(touch::SPACE_TILE_GAP), tiles).frame(
                Some(width),
                Some(height),
                Alignment::TOP_LEADING,
            )
        },
    )
}

/// The measures of a rail.
#[derive(Clone, Copy)]
pub(crate) struct RailLook {
    pub tile: f32,
    pub margin: f32,
    pub below: f32,
}

/// The right click on a row or a card.
pub(crate) fn with_menu(kit: &Kit, node: Node, key: &str, offer: Option<Offer>) -> Node {
    match offer {
        Some(offer) => node.on_secondary(kit.on(&format!("{key}:menu"), offer.menu())),
        None => node,
    }
}
