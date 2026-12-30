//! What the library lacks: its tiles with where a request stands, the page of an album and of an artist with the button that
//! asks for it, and the card that says asked-for music is there.

use std::sync::Arc;

use swiftly_design::Colour;
use swiftly_design::look_generated;
use swiftly_design::tokens_generated::{color as tone, touch};
use swiftly_desktop::look_glow;
use swiftly_l10n::{Arg, t_args, tr};
use swiftly_layout::{Align, Alignment, FlexFrame};
use swiftly_music::model::{CollectionKind, CollectionRef};
use swiftly_music_vm as vm;
use swiftly_ui::components::{ON_GLASS, color, shared_glass};
use swiftly_ui::{Node, PressStyle};

use super::detail::{self, Art, Bars, Detail, Head};
use super::kit::{self, Kit};
use super::page::{outside_album, outside_artist};
use super::tile::{self, Card, Extra, Form, RailLook};
use super::{Do, MainShown, album, song_row, states};
use crate::asking::{self, Dot, Step, Under};
use crate::metric::{self, Layout};
use crate::nav::Route;

/// The plate of a mark on a cover (`SwiftlyTileBadgePlate`) and its distance from the corner.
const PLATE: f32 = 22.0;
const PLATE_PAD: f32 = 6.0;
const PLATE_DARK: f32 = 0.78;
const PLATE_INSET: f32 = 6.0;
const PLUS: f32 = 13.0;
const DOT: f32 = 6.0;
/// The card about music that arrived.
const ARRIVAL: (f32, f32) = (400.0, 76.0);
const ARRIVAL_COVER: f32 = 52.0;
const ARRIVAL_CROSS: f32 = 16.0;
const ARRIVAL_BUTTON: f32 = 40.0;
const ARRIVAL_CORNER: f32 = metric::CORNER_AREA;

/// A picture the catalogue has in one size.
pub(crate) fn urls(address: &Option<String>) -> Option<vm::ImageUrls> {
    address.as_ref()?;
    Some(vm::ImageUrls {
        px120: address.clone(),
        px300: address.clone(),
        px600: address.clone(),
        px1000: address.clone(),
        px1200: address.clone(),
    })
}

pub(crate) fn dot(of: Dot, side: f32) -> Node {
    let ink = match of {
        Dot::Waits => look_glow::warning(),
        Dot::Runs => kit::accent(),
        Dot::There => tone::TEXT_PRIMARY,
        Dot::Refused => tone::STATE_ERROR,
    };
    Node::rect(color(ink), side / 2.0).frame(Some(side), Some(side), Alignment::CENTER)
}

/// The dark plate with a dot and a word, or a plus where nothing was asked for.
fn plate(kit: &Kit, said: Option<(Dot, &str)>) -> Node {
    let strong = kit::sized(kit::QUIET, 13.0, 600);
    let body = match said {
        Some((of, word)) => Node::hstack(
            Align::Center,
            Some(touch::SPACE_XS),
            vec![
                dot(of, DOT),
                kit.text(word, strong, tone::TEXT_PRIMARY, 1)
                    .fixed_size(true, true),
            ],
        ),
        None => kit.icon("plus", PLUS, tone::TEXT_PRIMARY),
    };
    body.padding(kit::insets(0.0, PLATE_PAD, 0.0, PLATE_PAD))
        .flex_frame(FlexFrame {
            min_w: Some(PLATE),
            align: Some(Alignment::CENTER),
            ..FlexFrame::default()
        })
        .frame(None, Some(PLATE), Alignment::CENTER)
        .background(
            Node::rect(kit::ground().with_alpha(PLATE_DARK), touch::RADIUS_SMALL),
            Alignment::CENTER,
        )
}

/// What the corner of a cover says about the request.
#[derive(Clone)]
pub(crate) struct Asked {
    pub key: String,
    pub status: vm::RequestStatus,
    /// What a screen reader says about the plus.
    pub label: String,
}

/// The mark in the corner of a cover; the plus asks by itself, without the page.
pub(crate) fn mark(kit: &Kit, tile: &str, asked: &Asked) -> Node {
    let status = &asked.status;
    let said = asking::word(status).map(|word| (asking::dot(status), word));
    let asks = *status == vm::RequestStatus::Idle;
    let mark = plate(kit, said).padding(kit::insets(PLATE_INSET, PLATE_INSET, 0.0, 0.0));
    if !asks {
        return mark.a11y_hidden();
    }
    let name = format!("{tile}:ask");
    let what = Do::Requests(vm::RequestsIntent::Request {
        key: asked.key.clone(),
    });
    let side = touch::SIZE_CONTROL_HEIGHT;
    mark.frame(Some(side), Some(side), Alignment::TOP_LEADING)
        .on_tap(kit.on(&name, what))
        .press_style(PressStyle::Text)
        .a11y_label(swiftly_ui::a11y::Role::Button, asked.label.as_str())
        .key(name.as_str())
}

/// Something the library lacks, on its way to a tile.
pub(crate) struct Wish<'a> {
    pub key: &'a str,
    pub kind: vm::OutsideKind,
    pub title: &'a str,
    pub line: Option<String>,
    pub image: &'a Option<String>,
}

impl<'a> Wish<'a> {
    pub(crate) fn of(item: &'a vm::OutsideItem, line: Option<String>) -> Self {
        Self {
            key: &item.key,
            kind: item.kind,
            title: &item.title,
            line,
            image: &item.image_url,
        }
    }

    /// Its tile in the rail `rail`. A click opens the page; a song has none and is asked for at once.
    pub(crate) fn card(self, part: &vm::RequestsPart, rail: &str) -> Card {
        let round = self.kind == vm::OutsideKind::Artist;
        let instead = (!asking::has_page(self.key)).then(|| {
            if asking::can_ask(part, self.key) {
                Do::Requests(vm::RequestsIntent::Request {
                    key: self.key.to_owned(),
                })
            } else {
                Do::Hold
            }
        });
        Card {
            key: format!("tile:{rail}:{}", self.key),
            title: self.title.to_owned(),
            line: self.line,
            by: None,
            images: urls(self.image),
            mosaic: Vec::new(),
            route: Route::Outside(self.key.to_owned()),
            plays: None,
            form: if round { Form::Round } else { Form::Square },
            extra: Extra {
                instead,
                asked: Some(Asked {
                    key: self.key.to_owned(),
                    status: part.state_of(self.key),
                    label: tile::spoken(&part.request_label, Some(self.title)),
                }),
                ..Extra::default()
            },
        }
    }
}

// ---- the button that asks ------------------------------------------------------------------------------------------

/// What asks for an album or an artist, and where that stands (`RequestBlock`).
#[derive(Clone)]
pub(crate) struct Block {
    pub part: Arc<vm::RequestsPart>,
    pub key: String,
    /// "Album holen", "Alle holen".
    pub ask: &'static str,
    /// "Zum Album", "Zum Künstler".
    pub open: &'static str,
    /// The page of the library that has it by now.
    pub to: Option<Route>,
}

pub(crate) fn block(kit: &Kit, b: &Block, width: f32) -> Node {
    let request = || {
        Some(Do::Requests(vm::RequestsIntent::Request {
            key: b.key.clone(),
        }))
    };
    let white = |label: &str, what| kit.main_button("request", None, label, what);
    let step = asking::step(&b.part, &b.key, b.to.is_some());
    let button = match &step {
        Step::Open => Some(white(b.open, b.to.clone().map(Do::Open))),
        Step::Ask => Some(white(b.ask, request())),
        Step::Sending | Step::Full => Some(white(b.ask, None)),
        Step::Again => Some(white(tr("Nochmal anfragen"), request())),
        Step::Withdraw { id, busy } => {
            let what =
                (!busy).then(|| Do::Requests(vm::RequestsIntent::Withdraw { id: id.clone() }));
            Some(kit.second_button("request", &b.part.withdraw_label, what))
        }
        Step::Nothing => None,
    };
    let mut rows: Vec<Node> = button
        .into_iter()
        .map(|n| n.frame(Some(width), None, Alignment::CENTER))
        .collect();
    let sentence = |text: &str, ink: Colour| {
        kit.text(text, kit::QUIET, ink, 6)
            .frame(Some(width), None, Alignment::LEADING)
            .a11y_label(swiftly_ui::a11y::Role::Status, text)
    };
    match asking::under(&b.part, &b.key).filter(|_| step != Step::Open) {
        Some(Under::Limit(text)) => rows.push(sentence(&text, look_glow::warning())),
        Some(Under::State { dot, label, why }) => {
            rows.push(
                plate(kit, Some((dot, label.as_str())))
                    .padding(kit::insets(touch::SPACE_SM, 0.0, 0.0, 0.0))
                    .a11y_label(swiftly_ui::a11y::Role::Status, label.as_str()),
            );
            rows.extend(why.map(|w| sentence(&w, tone::TEXT_SECONDARY)));
        }
        None => {}
    }
    Node::vstack(Align::Start, Some(touch::SPACE_MD), rows).frame(
        Some(width),
        None,
        Alignment::TOP_LEADING,
    )
}

// ---- the pages -----------------------------------------------------------------------------------------------------

/// The page of an album or an artist the library lacks.
pub(crate) fn page(
    kit: &Kit,
    m: &MainShown,
    (key, part): (&str, &Arc<vm::RequestsPart>),
    lay: &Layout,
    clearance: f32,
) -> Node {
    if asking::is_album(key) {
        album_page(kit, m, (key, part), lay, clearance)
    } else {
        artist_page(kit, m, (key, part), lay, clearance)
    }
}

fn failed(kit: &Kit, lay: &Layout, title: &str, key: &str, said: (&str, &str)) -> Node {
    let again = Do::Requests(vm::RequestsIntent::RetryPage {
        key: key.to_owned(),
    });
    let button = Some((said.1, again));
    states::status(kit, lay, "wifi-slash", title, Some(said.0), button)
}

fn album_page(
    kit: &Kit,
    m: &MainShown,
    (key, part): (&str, &Arc<vm::RequestsPart>),
    lay: &Layout,
    clearance: f32,
) -> Node {
    use vm::OutsideAlbumScreen as S;
    let of = match outside_album(part, key) {
        Some(S::Error {
            message,
            retry_label,
        }) => {
            let title = tr("Album nicht geladen");
            return failed(
                kit,
                lay,
                title,
                key,
                (message.as_str(), retry_label.as_str()),
            );
        }
        Some(S::Loaded { album }) => Some(album),
        Some(S::Loading) | None => None,
    };
    let d = Detail {
        head: of.map(|a| Head {
            over: None,
            title: a.title.clone(),
            line: Some(a.artist.clone()),
            names: Vec::new(),
            leads: a.artist_key.clone().map(Route::Outside),
            facts: asking::album_facts(a),
            art: Art::Cover(urls(&a.image_url)),
        }),
        round: false,
        buttons: None,
        ask: of.map(|a| Block {
            part: Arc::clone(part),
            key: a.key.clone(),
            ask: tr("Album holen"),
            open: tr("Zum Album"),
            to: a.library_id.clone().map(Route::Album),
        }),
        shapes: m.shapes,
        bars: Bars {
            line: true,
            ..Bars::default()
        },
    };
    detail::page(kit, &d, lay, clearance, |width| {
        detail::inset(match of {
            Some(a) => songs(kit, &a.tracks, width),
            None if m.shapes => album::song_shapes(width),
            None => Node::fixed(width, metric::TRACK_ROW),
        })
    })
}

/// The songs of an album that is not there: they can only be read.
fn songs(kit: &Kit, tracks: &[vm::OutsideTrack], width: f32) -> Node {
    let first = tracks.first().map(|t| t.disc);
    let discs = tracks.iter().any(|t| Some(t.disc) != first);
    let mut before = None;
    let mut out = Vec::new();
    for t in tracks {
        if discs && before != Some(t.disc) {
            let title = t_args("CD %@", &[Arg::Str(t.disc.to_string())]);
            out.push(album::disc_heading(kit, &title, before.is_none()));
        }
        before = Some(t.disc);
        let mut parts = vec![
            kit::boxed(
                kit.figures(&t.index.to_string(), kit::BODY, tone::TEXT_TERTIARY),
                album::SLOT,
                metric::TRACK_ROW,
            ),
            kit.text(&t.title, kit::TITLE, tone::TEXT_PRIMARY, 1)
                .padding(kit::insets(0.0, album::TITLE_GAP, 0.0, touch::SPACE_MD))
                .layout_priority(1.0),
            Node::rest(),
        ];
        if let Some(time) = &t.duration {
            parts.push(song_row::time(kit, time).padding(kit::insets(
                0.0,
                0.0,
                0.0,
                touch::SPACE_SM,
            )));
        }
        out.push(Node::hstack(Align::Center, Some(0.0), parts).frame(
            Some(width),
            Some(metric::TRACK_ROW),
            Alignment::LEADING,
        ));
    }
    Node::vstack(Align::Start, Some(0.0), out).frame(Some(width), None, Alignment::TOP_LEADING)
}

fn artist_page(
    kit: &Kit,
    m: &MainShown,
    (key, part): (&str, &Arc<vm::RequestsPart>),
    lay: &Layout,
    clearance: f32,
) -> Node {
    use vm::OutsideArtistScreen as S;
    let of = match outside_artist(part, key) {
        Some(S::Error {
            message,
            retry_label,
        }) => {
            let title = tr("Künstler nicht geladen");
            return failed(
                kit,
                lay,
                title,
                key,
                (message.as_str(), retry_label.as_str()),
            );
        }
        Some(S::Loaded { artist }) => Some(artist),
        Some(S::Loading) | None => None,
    };
    let d = Detail {
        head: of.map(|a| Head {
            over: None,
            title: a.name.clone(),
            line: None,
            names: Vec::new(),
            leads: None,
            facts: match a.library_id {
                None => tr("Noch nicht in deiner Bibliothek").to_owned(),
                Some(_) => a.line.clone().unwrap_or_default(),
            },
            art: Art::Round(urls(&a.image_url)),
        }),
        round: true,
        buttons: None,
        ask: of.map(|a| Block {
            part: Arc::clone(part),
            key: a.key.clone(),
            ask: tr("Alle holen"),
            open: tr("Zum Künstler"),
            to: a.library_id.clone().map(Route::Artist),
        }),
        shapes: m.shapes,
        bars: Bars::default(),
    };
    detail::page(kit, &d, lay, clearance, |width| match of {
        Some(a) => releases(kit, part, a, width),
        None if m.shapes => detail::inset(release_shapes(width)),
        None => Node::fixed(width, metric::RAIL_TITLE),
    })
}

fn releases(kit: &Kit, part: &vm::RequestsPart, artist: &vm::OutsideArtist, width: f32) -> Node {
    let rails = artist
        .sections
        .iter()
        .map(|section| {
            let key = format!("outside-{}", section.title);
            let cards = section
                .items
                .iter()
                .map(|item| {
                    let year = item.year.map(|y| y.to_string());
                    Wish::of(item, year.or_else(|| item.line.clone())).card(part, &key)
                })
                .collect();
            let look = RailLook {
                tile: metric::rail_tile(width),
                // It runs out at the edge of the page.
                margin: metric::MARGIN,
                below: metric::RAIL_GAP,
            };
            tile::rail(kit, &key, &section.title, None, cards, look)
                .key(format!("rail-box:{key}").as_str())
        })
        .collect();
    Node::vstack(Align::Start, Some(0.0), rails)
}

fn release_shapes(width: f32) -> Node {
    let side = metric::rail_tile(width);
    let tile = || {
        Node::vstack(
            Align::Start,
            Some(0.0),
            vec![
                states::shape(side, side, metric::CORNER),
                states::shape(side.min(120.0), 12.0, 6.0).padding(kit::insets(10.0, 0.0, 6.0, 0.0)),
                states::shape(80.0, 12.0, 6.0),
            ],
        )
    };
    Node::hstack(
        Align::Start,
        Some(touch::SPACE_TILE_GAP),
        (0..4).map(|_| tile()).collect(),
    )
    .frame(Some(width), None, Alignment::TOP_LEADING)
    .clipped()
    .padding(kit::insets(
        metric::RAIL_TITLE + metric::TITLE_TO_TILES,
        0.0,
        0.0,
        0.0,
    ))
    .a11y_label(swiftly_ui::a11y::Role::Status, tr("Lädt"))
}

// ---- it is there ---------------------------------------------------------------------------------------------------

/// The card that says music that was asked for came in.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ArrivalShown {
    pub key: String,
    pub title: String,
    pub image: Option<String>,
    pub person: bool,
    /// The library's album: it plays from the card.
    pub album: Option<String>,
}

/// How high the card is.
pub(crate) const ARRIVAL_HEIGHT: f32 = ARRIVAL.1;

pub(crate) fn arrival(kit: &Kit, a: &ArrivalShown, room: f32) -> Node {
    let title = t_args("„%@“ ist da", &[Arg::Str(a.title.clone())]);
    let act = match &a.album {
        Some(id) => Some((
            tr("Abspielen"),
            Do::PlayCollection(CollectionRef::new(
                CollectionKind::Album,
                id.clone(),
                a.title.clone(),
            )),
        )),
        None if asking::has_page(&a.key) => {
            Some((tr("Anzeigen"), Do::Open(Route::Outside(a.key.clone()))))
        }
        None => None,
    };
    let radius = if a.person {
        ARRIVAL_COVER / 2.0
    } else {
        touch::RADIUS_SMALL
    };
    let glyph = if a.person { "user" } else { kit::NO_COVER };
    let words = Node::vstack(
        Align::Start,
        Some(2.0),
        vec![
            kit.text(&title, kit::TITLE, ON_GLASS, 1),
            kit.text(tr("Deine Anfrage"), kit::QUIET, ON_GLASS, 1),
        ],
    );
    let mut parts = vec![
        kit.cover(urls(&a.image).as_ref(), ARRIVAL_COVER, radius, glyph),
        kit::wide(words, Alignment::LEADING).layout_priority(1.0),
    ];
    if let Some((word, what)) = act {
        let label = kit
            .text(word, touch::TEXT_LABEL_BUTTON, tone::SURFACE_BASE, 1)
            .fixed_size(true, true)
            .padding(kit::insets(0.0, touch::SPACE_LG, 0.0, touch::SPACE_LG))
            .frame(None, Some(ARRIVAL_BUTTON), Alignment::CENTER)
            .background(
                Node::rect(kit::white(1.0), touch::RADIUS_CONTROL),
                Alignment::CENTER,
            );
        let seen = Do::ArrivalSeen {
            key: a.key.clone(),
            then: Some(Box::new(what)),
        };
        parts.push(
            kit.pressable(label, "arrival-act", word, touch::RADIUS_CONTROL, seen)
                .press_style(PressStyle::Text),
        );
    }
    let close = Do::ArrivalSeen {
        key: a.key.clone(),
        then: None,
    };
    parts.push(
        kit.pressable(
            kit::boxed(
                kit.icon("x", ARRIVAL_CROSS, ON_GLASS),
                touch::SPACE_XL,
                ARRIVAL_COVER,
            ),
            "arrival-close",
            tr("Schließen"),
            touch::RADIUS_SMALL,
            close,
        )
        .press_style(PressStyle::Text),
    );
    Node::hstack(Align::Center, Some(touch::SPACE_MD), parts)
        .padding(kit::insets(0.0, touch::SPACE_MD, 0.0, touch::SPACE_MD))
        .frame(
            Some(ARRIVAL.0.min(room)),
            Some(ARRIVAL.1),
            Alignment::CENTER,
        )
        .background(
            shared_glass(&look_generated::glass::MENUE, ARRIVAL_CORNER),
            Alignment::CENTER,
        )
        // A click between its buttons stays in it.
        .cursor(swiftly_ui::Cursor::Arrow)
        .on_tap_silent(kit.on("arrival", Do::Hold))
        .a11y_label(swiftly_ui::a11y::Role::Status, title.as_str())
        .reveal_as(&format!("arrival:{}", a.key))
}
