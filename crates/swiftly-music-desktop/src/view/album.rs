//! The album page: the cover with its words and buttons, its songs disc by disc, and more by the same artist.

use swiftly_design::tokens_generated::{color as tone, touch};
use swiftly_l10n::Arg;
use swiftly_layout::{Align, Alignment};
use swiftly_music::offline::DownloadState;
use swiftly_music_vm as vm;
use swiftly_ui::components::color;
use swiftly_ui::{Node, PressStyle};

use super::detail::{self, Act, Art, Bars, Buttons, Detail, Head};
use super::kit::{self, Kit};
use super::tile::{self, Card, RailLook};
use super::{Do, MainShown, PageIntent, SongRef, song_row, states};
use crate::metric::{self, Layout};

/// A song row (`WideTrackLine`).
pub(crate) const SLOT: f32 = 56.0;
pub(crate) const TITLE_GAP: f32 = 4.0;
const MARK: f32 = 16.0;
/// The waves of what plays.
const MARKER: f32 = 18.0;
/// The heading of a disc (`WideDiscHeading`).
const DISC_LEAD: f32 = 18.0;
const DISC_ROW: f32 = 32.0;
/// The rows while they load.
const SHAPES: usize = 16;

pub(crate) fn page(
    kit: &Kit,
    m: &MainShown,
    v: &vm::AlbumView,
    lay: &Layout,
    clearance: f32,
) -> Node {
    if let vm::AlbumScreen::Error {
        message,
        retry_label,
    } = &v.screen
    {
        return states::status(
            kit,
            lay,
            "wifi-slash",
            swiftly_l10n::tr("Album nicht geladen"),
            Some(message),
            Some((
                retry_label,
                Do::Page(PageIntent::Album(vm::AlbumIntent::Retry)),
            )),
        );
    }
    let head = match &v.screen {
        vm::AlbumScreen::Loaded { head, .. } | vm::AlbumScreen::Empty { head, .. } => Some(head),
        _ => None,
    };
    let d = Detail {
        head: head.map(|h| Head {
            over: None,
            title: h.title.clone(),
            line: h.artist_line.clone(),
            names: h.artists.clone(),
            leads: None,
            facts: h.facts.clone(),
            art: Art::Cover(h.cover.clone()),
        }),
        round: false,
        buttons: match &v.screen {
            vm::AlbumScreen::Loaded { head, rows } => Some(buttons(kit, v, head, rows)),
            _ => None,
        },
        ask: None,
        shapes: m.shapes,
        bars: Bars {
            over: false,
            line: true,
            acts: 4,
        },
    };
    detail::page(kit, &d, lay, clearance, |width| {
        let list = songs(kit, v, m.shapes, width, lay);
        let outage = v.outage.as_ref().map(|text| {
            let again = Do::Page(PageIntent::Album(vm::AlbumIntent::Retry));
            states::outage(kit, text, width, again)
        });
        detail::songs(states::under_notices([outage], vec![list]))
    })
}

fn buttons(kit: &Kit, v: &vm::AlbumView, head: &vm::AlbumHead, rows: &[vm::TrackRow]) -> Buttons {
    let send = |intent| Do::Page(PageIntent::Album(intent));
    let play = |intent| Do::PagePlay(PageIntent::Album(intent));
    let mut acts = vec![Act::shuffle(kit, play(vm::AlbumIntent::Shuffle))];
    // The core knows the heart only from the server.
    if head.favourite_known {
        acts.push(Act::keep(
            kit,
            head.favourite,
            send(vm::AlbumIntent::ToggleFavourite(vm::Heart::Album)),
        ));
    }
    let loaded = rows
        .iter()
        .filter(|r| r.download == DownloadState::Loaded)
        .count();
    let load = Do::Download {
        state: head.download,
        load: Box::new(send(vm::AlbumIntent::Download)),
        remove: Box::new(send(vm::AlbumIntent::RemoveDownload)),
    };
    acts.push(Act::download(
        kit,
        head.download,
        (loaded, rows.len()),
        load,
    ));
    acts.push(Act::more(kit));
    Buttons {
        label: v.play_label.clone(),
        play: Some(play(vm::AlbumIntent::PlayAll)),
        acts,
        more_alone: false,
    }
}

fn songs(kit: &Kit, v: &vm::AlbumView, shapes: bool, width: f32, lay: &Layout) -> Node {
    let (head, rows) = match &v.screen {
        vm::AlbumScreen::Loaded { head, rows } => (head, rows),
        vm::AlbumScreen::Empty { title, .. } => {
            return states::nothing(
                kit,
                lay,
                metric::HEAD_TO_SONGS,
                ("list-music", title),
                width,
            );
        }
        _ if shapes => return song_shapes(width),
        _ => return Node::fixed(width, metric::TRACK_ROW),
    };
    let mut out = Vec::new();
    for (i, row) in rows.iter().enumerate() {
        if let Some(disc) = &row.disc_title {
            out.push(disc_heading(kit, disc, i == 0));
        }
        out.push(song(kit, row, head.favourite_known, width));
    }
    if let Some(more) = &head.more_by {
        let side = metric::rail_tile(width);
        out.push(
            tile::rail(
                kit,
                "more-by",
                &more.title,
                None,
                more.albums.iter().map(|a| Card::album("more", a)).collect(),
                RailLook {
                    tile: side,
                    margin: 0.0,
                    below: 0.0,
                },
            )
            .frame(Some(width), None, Alignment::TOP_LEADING)
            .padding(kit::insets(metric::MORE_TOP, 0.0, 0.0, 0.0)),
        );
    }
    Node::vstack(Align::Start, Some(0.0), out).frame(Some(width), None, Alignment::TOP_LEADING)
}

/// "CD 2" over its songs.
pub(crate) fn disc_heading(kit: &Kit, title: &str, first: bool) -> Node {
    let top = if first { 0.0 } else { touch::SPACE_XL };
    kit.text(title, kit::TITLE, tone::TEXT_SECONDARY, 1)
        .frame(None, Some(DISC_ROW), Alignment::TOP_LEADING)
        .padding(kit::insets(top, DISC_LEAD, 0.0, 0.0))
}

/// `keeps`: the server says what is in Lieblingssongs, so the row has a plus.
fn song(kit: &Kit, row: &vm::TrackRow, keeps: bool, width: f32) -> Node {
    let of = SongRef::Index(row.index);
    let key = of.key();
    let mark = if row.playing {
        kit.wave(MARKER)
    } else {
        song_row::number_or_play(kit, &row.number.to_string(), MARK, true)
    };
    let title = if row.playing {
        kit::accent()
    } else {
        tone::TEXT_PRIMARY
    };
    let mut lines = vec![kit.text(&row.title, kit::TITLE, title, 1)];
    if let Some(guests) = &row.extra_artists {
        lines.push(kit.artists(
            &key,
            &swiftly_l10n::t_args("mit %@", &[Arg::Str(guests.clone())]),
            &row.artists,
            kit::QUIET,
            color(tone::TEXT_SECONDARY),
        ));
    }
    let mut marks = Vec::new();
    marks.extend(song_row::download_mark(kit, &row.download));
    if keeps {
        let heart = vm::AlbumIntent::ToggleFavourite(vm::Heart::Track(row.index));
        let heart = Do::Page(PageIntent::Album(heart));
        marks.push(song_row::plus(
            kit,
            &key,
            &row.id,
            row.favourite,
            &heart,
            true,
        ));
    }
    marks.extend(row.duration.as_ref().map(|t| song_row::time(kit, t)));
    let marks = Node::hstack(Align::Center, Some(touch::SPACE_MD), marks).padding(kit::insets(
        0.0,
        touch::SPACE_MD,
        0.0,
        touch::SPACE_SM,
    ));
    let parts = vec![
        kit::boxed(mark, SLOT, metric::TRACK_ROW),
        Node::vstack(Align::Start, Some(2.0), lines)
            .padding(kit::insets(0.0, TITLE_GAP, 0.0, 0.0))
            .layout_priority(1.0),
        Node::rest(),
        marks,
        song_row::more(kit, &of, metric::TRACK_ROW),
    ];
    let body = Node::hstack(Align::Center, Some(0.0), parts)
        .frame(Some(width), Some(metric::TRACK_ROW), Alignment::LEADING)
        .background(song_row::surface(), Alignment::CENTER);
    let label = song_row::spoken(
        (&row.title, row.extra_artists.as_deref()),
        row.favourite,
        &row.download,
        row.duration.as_deref(),
    );
    let play = Do::PagePlay(PageIntent::Album(vm::AlbumIntent::PlayFrom(row.index)));
    kit.pressable(body, &key, &label, metric::CORNER, play)
        .press_style(PressStyle::Row)
        .hoverable()
        .on_secondary(kit.on(&format!("{key}:menu"), Do::SongMenu(of)))
        .selected(row.playing)
        .opacity(song_row::reach(kit, &row.download), kit::STILL)
}

pub(crate) fn song_shapes(width: f32) -> Node {
    const WIDTHS: [f32; 4] = [150.0, 210.0, 120.0, 180.0];
    let rows = (0..SHAPES)
        .map(|i| {
            Node::hstack(
                Align::Center,
                Some(0.0),
                vec![
                    kit::boxed(
                        states::shape(16.0, 16.0, metric::CORNER_SMALL),
                        SLOT + TITLE_GAP,
                        metric::TRACK_ROW,
                    ),
                    states::shape(
                        WIDTHS.get(i % WIDTHS.len()).copied().unwrap_or(150.0),
                        16.0,
                        8.0,
                    ),
                    Node::rest(),
                    states::shape(28.0, 12.0, 6.0).padding(kit::insets(
                        0.0,
                        0.0,
                        0.0,
                        touch::SIZE_CONTROL_HEIGHT + touch::SPACE_SM,
                    )),
                ],
            )
            .frame(Some(width), Some(metric::TRACK_ROW), Alignment::LEADING)
        })
        .collect();
    Node::vstack(Align::Start, Some(0.0), rows)
        .a11y_label(swiftly_ui::a11y::Role::Status, swiftly_l10n::tr("Lädt"))
}
