//! A song with its cover, in a playlist, a mix, an artist's page, the library and the hits. A click plays, the right click
//! opens the menu of "…"; the plus before the time puts it into Lieblingssongs.

use swiftly_design::tokens_generated::{color as tone, touch};
use swiftly_l10n::{Arg, t_args, tr};
use swiftly_layout::{Align, Alignment, Axis, Size};
use swiftly_music::model::ArtistRef;
use swiftly_music::offline::DownloadState;
use swiftly_music_vm as vm;
use swiftly_ui::components::color;
use swiftly_ui::{Node, PressStyle};

use super::kit::{self, Dragged, Kit};
use super::{Do, SongRef, states, tile};
use crate::metric;
use crate::nav::Route;

const COVER_RADIUS: f32 = metric::CORNER_SMALL;
const PLAY: f32 = 16.0;
const MARKER: f32 = 18.0;
/// The cover under the play mark.
const SHADE: f32 = 0.45;
/// The plus of a row: its slot and its glyph (`WideRowPlus`).
const PLUS: (f32, f32) = (28.0, 18.0);
/// "…" at the end of a row.
const MORE: f32 = 20.0;

/// What a row shows, from whichever record the page has.
#[derive(Clone)]
pub(crate) struct Song {
    pub of: SongRef,
    /// The song itself, for "Zu Playlist hinzufügen".
    pub id: String,
    /// The place in the list; `None`: the cover stands first.
    pub number: Option<usize>,
    pub title: String,
    pub line: Option<String>,
    /// Who `line` names.
    pub artists: Vec<ArtistRef>,
    pub images: Option<vm::ImageUrls>,
    pub playing: bool,
    pub favourite: bool,
    pub download: DownloadState,
    pub time: Option<String>,
    /// Stands in the middle of a row with room for it.
    pub album: Option<String>,
    pub album_id: Option<String>,
    pub play: Do,
    /// Puts it into Lieblingssongs or takes it out.
    pub heart: Do,
}

impl Song {
    /// A numbered song of a page.
    pub(crate) fn numbered(row: &vm::SongRow, play: Do, heart: Do) -> Self {
        let index = row.index as usize;
        Self {
            of: SongRef::Index(index),
            id: row.id.clone(),
            number: Some(index + 1),
            title: row.title.clone(),
            line: row.line.clone(),
            artists: row.artists.clone(),
            images: row.images.clone(),
            playing: row.playing,
            favourite: row.favourite,
            download: row.download,
            time: row.duration.clone(),
            album: row.album.clone(),
            album_id: row.album_id.clone(),
            play,
            heart,
        }
    }

    /// A song of the library or of the hits.
    pub(crate) fn found(row: &vm::EntityRow, play: Do, heart: Do) -> Self {
        Self {
            of: SongRef::Id(row.id.clone()),
            id: row.id.clone(),
            number: None,
            title: row.title.clone(),
            line: row.line.clone(),
            artists: row.artists.clone(),
            images: row.images.clone(),
            playing: row.playing,
            favourite: row.favourite,
            download: if row.downloaded {
                DownloadState::Loaded
            } else {
                row.download
            },
            time: row.duration.clone(),
            album: row.album.clone(),
            album_id: row.album_id.clone(),
            play,
            heart,
        }
    }

    /// The key of its row.
    pub(crate) fn key(&self) -> String {
        self.of.key()
    }
}

/// The place a held song came from.
const HELD: f32 = 0.35;

/// How strong a song stands: without a network only what is on this computer can be heard.
pub(crate) fn reach(kit: &Kit, state: &DownloadState) -> f32 {
    if kit.online.get() || *state == DownloadState::Loaded {
        1.0
    } else {
        touch::STATE_DISABLED_OPACITY
    }
}

/// The songs of a page, built only near the window.
pub(crate) fn list(
    kit: &Kit,
    songs: Vec<Song>,
    width: f32,
    held: Option<usize>,
    drags: bool,
) -> Node {
    let numbers = metric::number_column(songs.len());
    let kit = kit.clone();
    Node::lazy_stack(
        Axis::Vertical,
        0.0,
        songs.len(),
        Size::new(width, metric::SONG_ROW),
        0.0,
        0.0,
        move |i| {
            let Some(song) = songs.get(i) else {
                return Node::fixed(width, metric::SONG_ROW);
            };
            let mut row = row(&kit, song, numbers, held.is_none(), width);
            if drags {
                row = row.on_pan(
                    Some(Axis::Vertical),
                    kit.drags.on(&format!("drag:{i}"), Dragged::Song(i)),
                );
            }
            // The place a held song came from stands pale.
            let pale = if held == Some(i) {
                HELD
            } else {
                reach(&kit, &song.download)
            };
            row.opacity(pale, kit::STILL)
        },
    )
}

/// `lit`: the row shows the pointer on it; not while a song is carried over the list.
fn row(kit: &Kit, song: &Song, numbers: f32, lit: bool, width: f32) -> Node {
    let key = song.key();
    let numbered = song.number.is_some();
    let lead = match song.number {
        Some(number) => {
            let mark = if song.playing {
                kit.wave(MARKER)
            } else {
                number_or_play(kit, &number.to_string(), PLAY, lit)
            };
            kit::boxed(mark, numbers, metric::SONG_ROW)
        }
        None => Node::fixed(touch::SPACE_SM, 1.0),
    };
    let lead_width = if numbered { numbers } else { touch::SPACE_SM };
    // Two halves: the album begins at the same place in every row.
    let half = ((width - lead_width - touch::SIZE_CONTROL_HEIGHT) / 2.0).max(0.0);
    let album = song
        .album
        .as_ref()
        .filter(|_| width > metric::ALBUM_COLUMN_FROM);
    let face = face(kit, song, &key, lit && !numbered).layout_priority(1.0);
    let mut parts = vec![
        lead,
        match album {
            Some(_) => face.frame(Some(half), None, Alignment::LEADING),
            None => face,
        },
    ];
    let mut marks = Vec::new();
    if song.playing && !numbered {
        marks.push(kit.wave(MARKER));
    }
    if let Some(mark) = download_mark(kit, &song.download) {
        marks.push(mark);
    }
    marks.push(plus(kit, &key, &song.id, song.favourite, &song.heart, lit));
    marks.extend(song.time.as_ref().map(|time| self::time(kit, time)));
    let marks = Node::hstack(Align::Center, Some(touch::SPACE_MD), marks).padding(kit::insets(
        0.0,
        touch::SPACE_MD,
        0.0,
        touch::SPACE_SM,
    ));
    match album {
        Some(album) => {
            let name = match &song.album_id {
                Some(id) => kit.way(
                    &format!("{key}:album"),
                    album,
                    kit::QUIET,
                    color(tone::TEXT_SECONDARY),
                    Do::Open(Route::Album(id.clone())),
                ),
                None => kit.text(album, kit::QUIET, tone::TEXT_SECONDARY, 1),
            };
            let name = name.padding(kit::insets(0.0, touch::SPACE_MD, 0.0, 0.0));
            let second = vec![name.layout_priority(1.0), Node::rest(), marks];
            parts.push(Node::hstack(Align::Center, Some(0.0), second).frame(
                Some(half),
                None,
                Alignment::LEADING,
            ));
        }
        None => {
            parts.push(Node::rest());
            parts.push(marks);
        }
    }
    let menu = Do::SongMenu(song.of.clone());
    parts.push(more(kit, &song.of, metric::SONG_ROW));
    let body = Node::hstack(Align::Center, Some(0.0), parts).frame(
        Some(width),
        Some(metric::SONG_ROW),
        Alignment::LEADING,
    );
    let body = if lit {
        body.background(surface(), Alignment::CENTER)
    } else {
        body
    };
    let label = spoken(
        (&song.title, song.line.as_deref()),
        song.favourite,
        &song.download,
        song.time.as_deref(),
    );
    kit.pressable(body, &key, &label, metric::CORNER, song.play.clone())
        .press_style(PressStyle::Row)
        .hoverable()
        .on_secondary(kit.on(&format!("{key}:menu"), menu))
        .selected(song.playing)
}

/// The surface of the row under the pointer; a hair stands between those of two rows.
pub(crate) fn surface() -> Node {
    Node::rect(kit::white(0.1), metric::CORNER)
        .padding(kit::insets(1.0, 0.0, 1.0, 0.0))
        .under_pointer(true)
}

/// "…" at the end of a row.
pub(crate) fn more(kit: &Kit, of: &SongRef, height: f32) -> Node {
    let key = of.more_key();
    kit::boxed(
        kit.icon("dots-three", MORE, tone::TEXT_SECONDARY),
        touch::SIZE_CONTROL_HEIGHT,
        height,
    )
    .on_tap(kit.on(&key, Do::SongMenu(of.clone())))
    .press_style(PressStyle::Text)
    .a11y_label(swiftly_ui::a11y::Role::Button, tr("Mehr"))
    .key(key.as_str())
}

/// The plus of a row: under the pointer it puts the song into Lieblingssongs. Then a tick stands there for good and leads to the
/// playlists.
pub(crate) fn plus(kit: &Kit, row: &str, id: &str, on: bool, heart: &Do, lit: bool) -> Node {
    let (side, glyph) = PLUS;
    let mark = if on {
        kit.icon("check", glyph, kit::accent())
    } else if lit {
        kit.icon("plus", glyph, tone::TEXT_PRIMARY)
            .under_pointer(true)
    } else {
        return Node::fixed(side, 1.0);
    };
    let (label, what) = if on {
        (
            tile::spoken(tr("Zu Playlist hinzufügen"), Some(tr("In Lieblingssongs"))),
            Do::Marked {
                id: id.to_owned(),
                out: Box::new(heart.clone()),
            },
        )
    } else {
        (tr("Zu Lieblingssongs hinzufügen").to_owned(), heart.clone())
    };
    let key = format!("{row}:plus");
    kit::boxed(mark, side, side)
        .on_tap(kit.on(&key, what))
        .press_style(PressStyle::Text)
        .a11y_label(swiftly_ui::a11y::Role::Button, label)
        .key(key.as_str())
}

/// The time of a song, in a column of its own: every plus stands above the next.
pub(crate) fn time(kit: &Kit, time: &str) -> Node {
    let width = if time.chars().count() > 5 { 58.0 } else { 40.0 };
    kit.figures(time, kit::QUIET, tone::TEXT_SECONDARY)
        .fixed_size(true, true)
        .frame(Some(width), None, Alignment::TRAILING)
}

/// What a screen reader says about a row (`WideSong.spoken`).
pub(crate) fn spoken(
    (title, line): (&str, Option<&str>),
    favourite: bool,
    download: &DownloadState,
    time: Option<&str>,
) -> String {
    let mut words = vec![title.to_owned()];
    words.extend(line.map(str::to_owned));
    if favourite {
        words.push(tr("In Lieblingssongs").to_owned());
    }
    words.extend(match download {
        DownloadState::Loaded => Some(tr("Geladen").to_owned()),
        DownloadState::Waiting => Some(tr("Download wartet").to_owned()),
        DownloadState::Loading { .. } => {
            let share = (states::loaded_share(*download) * 100.0).round() as i64;
            Some(t_args("Lädt, %@ Prozent", &[Arg::Str(share.to_string())]))
        }
        DownloadState::Failed => Some(tr("Laden fehlgeschlagen, erneut versuchen").to_owned()),
        DownloadState::NotLoaded => None,
    });
    words.extend(time.map(str::to_owned));
    words.join(", ")
}

/// The number of a song, and the play mark in its place under the pointer.
pub(crate) fn number_or_play(kit: &Kit, number: &str, glyph: f32, lit: bool) -> Node {
    let number = kit.figures(number, kit::BODY, tone::TEXT_TERTIARY);
    if !lit {
        return number;
    }
    let play = kit.icon("play.fill", glyph, tone::TEXT_PRIMARY);
    Node::zstack(
        Alignment::CENTER,
        vec![number.under_pointer(false), play.under_pointer(true)],
    )
}

/// Cover, title and artist: the row and the card under the hand show the same. `plays`: under the pointer the cover shows the
/// play mark.
pub(crate) fn face(kit: &Kit, song: &Song, key: &str, plays: bool) -> Node {
    let side = metric::SONG_COVER;
    let mut cover = kit.cover(song.images.as_ref(), side, COVER_RADIUS, kit::NO_COVER);
    if plays {
        let mark = kit.icon("play.fill", PLAY, tone::TEXT_PRIMARY);
        cover = cover.overlay(
            kit::boxed(mark, side, side)
                .background(
                    Node::rect(kit::ground().with_alpha(SHADE), COVER_RADIUS),
                    Alignment::CENTER,
                )
                .under_pointer(true),
            Alignment::CENTER,
        );
    }
    let title = if song.playing {
        kit::accent()
    } else {
        tone::TEXT_PRIMARY
    };
    let mut lines = vec![kit.text(&song.title, kit::TITLE, title, 1)];
    if let Some(line) = &song.line {
        let ink = color(tone::TEXT_SECONDARY);
        // On an artist's page the line is the album.
        let album = (song.album_id.as_ref()).filter(|_| song.album.as_ref() == Some(line));
        lines.push(match album {
            Some(id) => {
                let way = Do::Open(Route::Album(id.clone()));
                kit.way(&format!("{key}:line"), line, kit::QUIET, ink, way)
            }
            None => kit.artists(key, line, &song.artists, kit::QUIET, ink),
        });
    }
    Node::hstack(
        Align::Center,
        Some(touch::SPACE_MD),
        vec![
            cover,
            Node::vstack(Align::Start, Some(2.0), lines).layout_priority(1.0),
        ],
    )
}

/// The small mark of a song that is on the device or on its way there.
pub(crate) fn download_mark(kit: &Kit, state: &DownloadState) -> Option<Node> {
    const MARK: f32 = 14.0;
    const RING: f32 = 12.0;
    match state {
        DownloadState::Loaded => Some(kit.icon("arrow-circle-down.fill", MARK, kit::accent())),
        DownloadState::Waiting | DownloadState::Loading { .. } => {
            let ring = states::ring(RING, states::loaded_share(*state));
            Some(kit::boxed(ring, MARK, MARK))
        }
        DownloadState::Failed => Some(kit.icon("circle-alert", MARK, tone::STATE_ERROR)),
        DownloadState::NotLoaded => None,
    }
}

/// The songs while they load, in their own shape.
pub(crate) fn shapes(count: usize, lead: f32, width: f32) -> Node {
    let rows = (0..count)
        .map(|_| {
            Node::hstack(
                Align::Center,
                Some(touch::SPACE_MD),
                vec![
                    states::shape(metric::SONG_COVER, metric::SONG_COVER, COVER_RADIUS),
                    Node::vstack(
                        Align::Start,
                        Some(touch::SPACE_SM),
                        vec![
                            states::shape(160.0, 14.0, 7.0),
                            states::shape(100.0, 11.0, 5.5),
                        ],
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
            .padding(kit::insets(0.0, lead, 0.0, 0.0))
            .frame(Some(width), Some(metric::SONG_ROW), Alignment::LEADING)
        })
        .collect();
    Node::vstack(Align::Start, Some(0.0), rows)
        .a11y_label(swiftly_ui::a11y::Role::Status, tr("Lädt"))
}
