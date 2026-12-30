//! A playlist, Lieblingssongs, a mix or the best known songs of an artist: the shared frame with the numbered songs. In a
//! playlist one may change, a row is dragged to its new place as it stands.

use swiftly_design::look_generated;
use swiftly_layout::Alignment;
use swiftly_music::offline::DownloadState;
use swiftly_music_vm as vm;
use swiftly_ui::Node;
use swiftly_ui::components::{color, shared_glass};

use super::detail::{self, Act, Art, Bars, Buttons, Detail, Head};
use super::kit::{self, Kit};
use super::song_row::{self, Song};
use super::{Do, Held, MainShown, PageIntent, states};
use crate::metric::{self, Layout};
use crate::nav::Route;

/// The list whose rows are dragged.
pub(crate) const LIST: &str = "track-list";

/// The line at the new place, and the held song.
const LINE: f32 = 3.0;
const CARD: (f32, f32) = (300.0, 58.0);

fn send(intent: vm::TrackListIntent) -> Do {
    Do::Page(PageIntent::Tracks(intent))
}

fn play(intent: vm::TrackListIntent) -> Do {
    Do::PagePlay(PageIntent::Tracks(intent))
}

/// Whether the listener may change this playlist and its songs stand.
pub(crate) fn movable(v: &vm::TrackListView) -> bool {
    v.controls.is_some() && matches!(v.screen, vm::TrackListScreen::Loaded { .. })
}

pub(crate) fn page(
    kit: &Kit,
    m: &MainShown,
    v: &vm::TrackListView,
    lay: &Layout,
    clearance: f32,
) -> Node {
    if let vm::TrackListScreen::Error {
        message,
        retry_label,
    } = &v.screen
    {
        let title = if m.is_playlist() {
            swiftly_l10n::tr("Playlist nicht geladen")
        } else {
            swiftly_l10n::tr("Songs nicht geladen")
        };
        return states::status(
            kit,
            lay,
            "wifi-slash",
            title,
            Some(message),
            Some((retry_label, send(vm::TrackListIntent::Retry))),
        );
    }
    let (head, empty) = match &v.screen {
        vm::TrackListScreen::Loaded { head, .. } => (Some(head), false),
        vm::TrackListScreen::Empty { head, .. } => (Some(head), true),
        _ => (None, false),
    };
    let d = Detail {
        head: head.map(words),
        round: false,
        buttons: head.map(|h| buttons(kit, v, h, empty)),
        ask: None,
        shapes: m.shapes,
        bars: bars(m.front.as_ref()),
    };
    detail::page(kit, &d, lay, clearance, |width| {
        let outage = v
            .outage
            .as_ref()
            .map(|text| states::outage(kit, text, width, send(vm::TrackListIntent::Retry)));
        let list = songs(kit, m, v, width, lay);
        detail::songs(states::under_notices([outage], vec![list]))
    })
}

/// What the head will show, known from the way to it: only a playlist has nothing over its name.
fn bars(front: Option<&Route>) -> Bars {
    let (over, acts) = match front {
        Some(Route::Favourites | Route::ArtistTop { .. }) => (true, 2),
        Some(Route::Mix(_)) => (true, 1),
        _ => (false, 4),
    };
    Bars {
        over,
        line: false,
        acts,
    }
}

fn words(head: &vm::TrackListHead) -> Head {
    use vm::TrackListKind as K;
    Head {
        // What kind of list it is stands over its name.
        over: head.caption.clone(),
        title: head.title.clone(),
        line: None,
        names: Vec::new(),
        leads: None,
        facts: head.facts.clone(),
        art: match head.kind {
            K::Favourites => Art::Heart,
            _ if head.cover.is_some() => Art::Cover(head.cover.clone()),
            _ => Art::Mosaic(head.mosaic.clone()),
        },
    }
}

fn buttons(kit: &Kit, v: &vm::TrackListView, head: &vm::TrackListHead, empty: bool) -> Buttons {
    let mut acts = vec![Act::shuffle(kit, play(vm::TrackListIntent::Shuffle))];
    if let Some(on) = head.favourite {
        acts.push(Act::keep(
            kit,
            on,
            send(vm::TrackListIntent::TogglePlaylistHeart),
        ));
    }
    if let Some(state) = head.download {
        let rows = match &v.screen {
            vm::TrackListScreen::Loaded { rows, .. } => rows.as_slice(),
            _ => &[],
        };
        let loaded = rows
            .iter()
            .filter(|r| r.download == DownloadState::Loaded)
            .count();
        let load = Do::Download {
            state,
            load: Box::new(send(vm::TrackListIntent::Download)),
            remove: Box::new(send(vm::TrackListIntent::RemoveDownload)),
        };
        acts.push(Act::download(kit, state, (loaded, rows.len()), load));
    }
    if has_menu(v) {
        acts.push(Act::more(kit));
    }
    if empty && !has_menu(v) {
        acts.clear();
    }
    Buttons {
        label: v.play_label.clone(),
        play: (!empty).then(|| play(vm::TrackListIntent::PlayAll)),
        acts,
        more_alone: empty && has_menu(v),
    }
}

/// Only a real playlist has a menu; without songs only one that may be changed.
pub(crate) fn has_menu(v: &vm::TrackListView) -> bool {
    match &v.screen {
        vm::TrackListScreen::Loaded { head, .. } => head.kind == vm::TrackListKind::Playlist,
        vm::TrackListScreen::Empty { head, .. } => {
            head.kind == vm::TrackListKind::Playlist && v.controls.is_some()
        }
        _ => false,
    }
}

fn songs(kit: &Kit, m: &MainShown, v: &vm::TrackListView, width: f32, lay: &Layout) -> Node {
    let rows = match &v.screen {
        vm::TrackListScreen::Loaded { rows, .. } => rows,
        vm::TrackListScreen::Empty { head, title } => {
            let glyph = if head.kind == vm::TrackListKind::Favourites {
                "heart"
            } else {
                "list-music"
            };
            return states::nothing(kit, lay, metric::HEAD_TO_SONGS, (glyph, title), width);
        }
        _ if m.shapes => return song_row::shapes(14, metric::number_column(0), width),
        _ => return Node::fixed(width, metric::SONG_ROW),
    };
    let songs: Vec<Song> = rows
        .iter()
        .map(|row| {
            let index = row.index;
            Song::numbered(
                row,
                play(vm::TrackListIntent::PlayFrom { index }),
                send(vm::TrackListIntent::ToggleSongHeart { index }),
            )
        })
        .collect();
    let held = m
        .held
        .and_then(|h| songs.get(h.from).map(|s| (h, s.clone())));
    let list = song_row::list(
        kit,
        songs,
        width,
        held.as_ref().map(|(h, _)| h.from),
        movable(v),
    );
    let mut layers = vec![list];
    if let Some((held, song)) = held {
        layers.extend(held_song(kit, held, &song, width));
    }
    Node::zstack(Alignment::TOP_LEADING, layers)
        .frame(Some(width), None, Alignment::TOP_LEADING)
        .key(LIST)
}

/// The line where the held song would go, and the song under the hand.
fn held_song(kit: &Kit, held: Held, song: &Song, width: f32) -> Vec<Node> {
    let mut out = Vec::new();
    if held.moves() {
        let y = held.gap as f32 * metric::SONG_ROW - LINE / 2.0;
        out.push(
            Node::rect(color(kit::accent()), LINE / 2.0)
                .frame(Some(width), Some(LINE), Alignment::CENTER)
                .offset(0.0, y, kit::STILL)
                .key("held-line"),
        );
    }
    let inset = (CARD.1 - metric::SONG_COVER) / 2.0;
    let card = song_row::face(kit, song, "held", false)
        .padding(kit::insets(0.0, inset, 0.0, inset))
        .frame(Some(CARD.0), Some(CARD.1), Alignment::LEADING)
        .background(
            shared_glass(&look_generated::glass::MENUE, metric::CORNER),
            Alignment::CENTER,
        );
    let x = (f32::from(held.x) - CARD.0 / 2.0).clamp(0.0, (width - CARD.0).max(0.0));
    let y = held.y as f32 + (metric::SONG_ROW - CARD.1) / 2.0;
    out.push(card.offset(x, y, kit::STILL).a11y_hidden().key("held-song"));
    out
}
