//! An artist: the shared frame with the round picture, the best known songs, then the rails and the text about them. A section
//! the core has nothing for is left out.

use swiftly_design::tokens_generated::{color as tone, touch};
use swiftly_layout::{Align, Alignment};
use swiftly_music_vm as vm;
use swiftly_ui::components::color;
use swiftly_ui::{Node, PressStyle};

use super::detail::{self, Act, Art, Bars, Buttons, Detail, Head};
use super::kit::{self, Kit};
use super::outside::Wish;
use super::page::artist_picture;
use super::song_row::{self, Song};
use super::tile::{self, Card, RailLook};
use super::{Do, MainShown, PageIntent, states};
use crate::metric::{self, Layout};
use crate::nav::Route;

/// Songs to the first rail.
const SONGS_GAP: f32 = 26.0;
/// The longer list pays off from this many songs on.
const LONG: usize = 5;
/// The widest text about an artist, and how much of it stands before "Mehr".
const ABOUT_MOST: f32 = 720.0;
const ABOUT_LINES: usize = 3;
/// More lines than any text has.
const EVERY_LINE: usize = 400;

pub(crate) fn page(
    kit: &Kit,
    m: &MainShown,
    v: &vm::ArtistView,
    lay: &Layout,
    clearance: f32,
) -> Node {
    if let vm::ArtistScreen::Error {
        message,
        retry_label,
    } = &v.screen
    {
        return states::status(
            kit,
            lay,
            "wifi-slash",
            swiftly_l10n::tr("Künstler nicht geladen"),
            Some(message),
            Some((
                retry_label,
                Do::Page(PageIntent::Artist(vm::ArtistIntent::Retry)),
            )),
        );
    }
    let mut d = Detail {
        head: None,
        round: true,
        buttons: None,
        ask: None,
        shapes: m.shapes,
        bars: Bars {
            acts: 2,
            ..Bars::default()
        },
    };
    if let vm::ArtistScreen::Loaded {
        head,
        top_songs,
        albums,
        singles,
        ..
    } = &v.screen
    {
        d.head = Some(Head {
            over: None,
            title: head.name.clone(),
            line: None,
            names: Vec::new(),
            leads: None,
            facts: head.facts.clone(),
            art: Art::Round(artist_picture(head).cloned()),
        });
        if !(top_songs.is_empty() && albums.is_empty() && singles.is_empty()) {
            d.buttons = Some(buttons(kit, v, head));
        }
    }
    detail::page(kit, &d, lay, clearance, |width| {
        let outage = v.outage.as_ref().map(|text| {
            let again = Do::Page(PageIntent::Artist(vm::ArtistIntent::Retry));
            detail::inset(states::outage(kit, text, width, again))
        });
        states::under_notices([outage], vec![sections(kit, m, v, width, lay)])
    })
}

fn buttons(kit: &Kit, v: &vm::ArtistView, head: &vm::ArtistHead) -> Buttons {
    let play = |intent| Do::PagePlay(PageIntent::Artist(intent));
    let mut acts = vec![Act::shuffle(kit, play(vm::ArtistIntent::Shuffle))];
    if let Some(on) = head.favourite {
        let what = Do::Page(PageIntent::Artist(vm::ArtistIntent::ToggleArtistHeart));
        acts.push(Act::keep(kit, on, what));
    }
    Buttons {
        label: v.play_label.clone(),
        play: Some(play(vm::ArtistIntent::PlayTop)),
        acts,
        more_alone: false,
    }
}

fn sections(kit: &Kit, m: &MainShown, v: &vm::ArtistView, width: f32, lay: &Layout) -> Node {
    let vm::ArtistScreen::Loaded {
        head,
        top_songs,
        albums,
        singles,
        missing,
        similar,
        appears_on,
    } = &v.screen
    else {
        return if m.shapes {
            let shapes = song_row::shapes(5, metric::number_column(0), width);
            let top = metric::RAIL_TITLE + touch::SPACE_SM;
            detail::inset(shapes).padding(kit::insets(top, 0.0, 0.0, 0.0))
        } else {
            Node::fixed(width, metric::SONG_ROW)
        };
    };
    // What the library lacks, only while it can be asked for.
    let asks = m.asks.as_ref().filter(|_| !missing.is_empty());
    let about = head.about.as_deref().unwrap_or_default().trim();
    let mut out = Vec::new();
    let bare = [
        top_songs.is_empty(),
        albums.is_empty(),
        singles.is_empty(),
        asks.is_none(),
        similar.is_empty(),
        appears_on.is_empty(),
        about.is_empty(),
    ];
    if bare.into_iter().all(|empty| empty) {
        let title = swiftly_l10n::tr("Noch keine Musik von diesem Künstler");
        let nothing = states::nothing(kit, lay, metric::HEAD_GAP, ("list-music", title), width);
        out.push(detail::inset(nothing));
    }
    let id = match &m.front {
        Some(Route::Artist(id)) => id.clone(),
        _ => String::new(),
    };
    if !top_songs.is_empty() {
        let all = (top_songs.len() >= LONG).then(|| Route::ArtistTop {
            id: id.clone(),
            name: head.name.clone(),
        });
        let songs = songs(kit, &v.top_songs_title, top_songs, all, width);
        out.push(detail::inset(songs));
    }
    // A rail runs out at the edge of the page, not at that of the songs.
    let look = RailLook {
        tile: metric::rail_tile(width),
        margin: metric::MARGIN,
        below: metric::RAIL_GAP,
    };
    let mut rail = |key: &str, title: &str, cards: Vec<Card>, all: Option<Route>| {
        if !cards.is_empty() {
            out.push(
                tile::rail(kit, key, title, all, cards, look)
                    .frame(Some(lay.page), None, Alignment::TOP_LEADING)
                    .key(format!("rail-box:{key}").as_str()),
            );
        }
    };
    let cards = |key: &str, albums: &[vm::AlbumCard]| -> Vec<Card> {
        albums.iter().map(|a| Card::album(key, a)).collect()
    };
    let runs_on = albums.len() as f32 * (look.tile + touch::SPACE_TILE_GAP) > width;
    rail(
        "albums",
        &v.albums_title,
        cards("albums", albums),
        runs_on.then_some(Route::ArtistAlbums(id)),
    );
    rail("singles", &v.singles_title, cards("singles", singles), None);
    if let Some(part) = asks {
        let cards = missing
            .iter()
            .map(|r| {
                let wish = Wish {
                    key: &r.key,
                    kind: vm::OutsideKind::Album,
                    title: &r.title,
                    line: crate::asking::release_line(r),
                    image: &r.image_url,
                };
                wish.card(part, "missing")
            })
            .collect();
        rail("missing", &v.missing_title, cards, None);
    }
    rail(
        "similar",
        &v.similar_title,
        similar
            .iter()
            // Under a person stands the name alone.
            .filter_map(|r| Card::entity("similar", r))
            .map(|c| Card { line: None, ..c })
            .collect(),
        None,
    );
    rail(
        "appears",
        &v.appears_title,
        cards("appears", appears_on),
        None,
    );
    if !about.is_empty() {
        out.push(detail::inset(self::about(kit, m, v, head, about, width)));
    }
    Node::vstack(Align::Start, Some(0.0), out).frame(Some(lay.page), None, Alignment::TOP_LEADING)
}

fn songs(kit: &Kit, title: &str, rows: &[vm::SongRow], all: Option<Route>, width: f32) -> Node {
    let songs = rows
        .iter()
        .map(|row| {
            let index = row.index;
            Song::numbered(
                row,
                Do::PagePlay(PageIntent::Artist(vm::ArtistIntent::PlayFrom { index })),
                Do::Page(PageIntent::Artist(vm::ArtistIntent::ToggleSongHeart {
                    index,
                })),
            )
        })
        .collect();
    let mut head = vec![heading(kit, title), Node::rest()];
    if let Some(route) = all {
        head.push(tile::more(kit, "all:songs", title, route));
    }
    Node::vstack(
        Align::Start,
        Some(touch::SPACE_SM),
        vec![
            Node::hstack(Align::Center, Some(touch::SPACE_MD), head).frame(
                Some(width),
                Some(metric::RAIL_TITLE),
                Alignment::LEADING,
            ),
            song_row::list(kit, songs, width, None, false),
        ],
    )
    .padding(kit::insets(0.0, 0.0, SONGS_GAP, 0.0))
}

pub(crate) fn heading(kit: &Kit, title: &str) -> Node {
    kit.text(title, kit::HEADING, tone::TEXT_PRIMARY, 1)
        .a11y_label(swiftly_ui::a11y::Role::Heading, title)
}

/// The text about the artist: three lines, "Mehr" opens the rest; under it who took the photo and wrote the text.
fn about(
    kit: &Kit,
    m: &MainShown,
    v: &vm::ArtistView,
    head: &vm::ArtistHead,
    text: &str,
    width: f32,
) -> Node {
    let width = width.min(ABOUT_MOST);
    let style = swiftly_text::TextStyle::from(kit::BODY).with_line_spacing(touch::SPACE_XS);
    let words = |lines| {
        Node::text(
            &kit.cx,
            text,
            &style,
            color(tone::TEXT_SECONDARY),
            Some(lines),
            swiftly_text::Align::Start,
        )
    };
    let long =
        words(EVERY_LINE).fitted_height(width) > words(ABOUT_LINES).fitted_height(width) + 1.0;
    let lines = if m.about_open {
        EVERY_LINE
    } else {
        ABOUT_LINES
    };
    let mut rows = vec![
        kit::tall(
            heading(kit, &v.about_title),
            metric::RAIL_TITLE,
            Alignment::LEADING,
        ),
        words(lines).padding(kit::insets(touch::SPACE_SM, 0.0, 0.0, 0.0)),
    ];
    let quiet = |key: &str, node: Node, label: &str, what: Do| {
        kit.pressable(
            kit::tall(node, touch::SIZE_CONTROL_HEIGHT, Alignment::LEADING),
            key,
            label,
            touch::RADIUS_SMALL,
            what,
        )
        .press_style(PressStyle::Text)
    };
    if long {
        let label = if m.about_open {
            swiftly_l10n::tr("Weniger")
        } else {
            swiftly_l10n::tr("Mehr")
        };
        let word = kit.text(label, kit::TITLE, tone::TEXT_PRIMARY, 1);
        rows.push(quiet("about-more", word, label, Do::AboutMore));
    }
    if let Some(credit) = head.credit.as_ref().filter(|c| !c.is_empty()) {
        let line = kit.text(credit, touch::TEXT_CAPTION_SMALL, tone::TEXT_TERTIARY, 2);
        rows.push(match &head.credit_url {
            Some(url) => quiet("about-credit", line, credit, Do::Link(url.clone())),
            None => line.padding(kit::insets(touch::SPACE_SM, 0.0, touch::SPACE_SM, 0.0)),
        });
    }
    Node::vstack(Align::Start, Some(0.0), rows).frame(Some(width), None, Alignment::TOP_LEADING)
}
