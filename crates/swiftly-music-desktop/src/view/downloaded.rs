//! Geladen: the albums and playlists on this computer as tiles, what still loads in front of them.

use swiftly_design::tokens_generated::color as tone;
use swiftly_music::model::{CollectionKind, CollectionRef};
use swiftly_music::offline::DownloadState;
use swiftly_music_vm as vm;
use swiftly_ui::Node;

use super::kit::{Chip, Kit};
use super::lists::{self, Heading};
use super::tile::{self, Badge, Card, Extra, Form, Own};
use super::{Do, MainShown, states};
use crate::metric::Layout;
use crate::nav::Route;

/// The core's key of the songs that were loaded one by one, and its id for Lieblingssongs.
pub(crate) const SINGLES: &str = "playlist:swiftly-songs";
/// See [`SINGLES`].
pub(crate) const HEART: &str = "favourites";

pub(crate) fn page(
    kit: &Kit,
    m: &MainShown,
    v: &vm::DownloadedView,
    lay: &Layout,
    clearance: f32,
) -> Node {
    use vm::DownloadedScreen as S;
    let width = lay.inner();
    let mut chips = Vec::new();
    let mut content = Vec::new();
    let mut count = None;
    let above = lists::above(false, false);
    match &v.screen {
        S::Loading if m.shapes => content.push(lists::grid_shapes(width, false)),
        S::Loading => {}
        S::Loaded { rows } => {
            count = Some(format!(
                "{} · {}",
                v.songs,
                crate::words::size(v.used_bytes)
            ));
            let word = v
                .sort_choices
                .iter()
                .find(|c| c.selected)
                .map_or("", |c| c.label.as_str());
            let label = format!("{}: {word}", swiftly_l10n::tr("Sortieren"));
            let chip = Chip {
                glyph: Some("arrows-down-up"),
                word,
                label: &label,
                selected: false,
                opens: true,
            };
            if v.sort_choices.len() > 1 {
                chips.push(kit.chip(lists::SORT, &chip, Do::SortMenu));
            }
            content.push(tile::grid(
                kit,
                in_order(rows).into_iter().filter_map(card).collect(),
                width,
            ));
        }
        // The core's second line speaks of a tap; the Mac shows the first alone.
        S::Empty { title, .. } => {
            let what = ("tray-arrow-down", title.as_str(), None);
            content.push(states::inside(kit, lay, above, what, None));
        }
    }
    let heading = Heading {
        title: &v.title,
        // Title alone until there is something.
        row: count.is_some(),
        count: count.as_deref(),
        chips,
    };
    lists::page(kit, lay, clearance, heading, content)
}

/// The core's order, but what still loads or failed in front, and the single songs at the end.
fn in_order(rows: &[vm::EntityRow]) -> Vec<&vm::EntityRow> {
    let mut rows: Vec<_> = rows.iter().collect();
    rows.sort_by_key(|r| {
        if r.key == SINGLES {
            2
        } else {
            u8::from(state(r) == DownloadState::Loaded)
        }
    });
    rows
}

/// Where the download of a row stands.
pub(crate) fn state(row: &vm::EntityRow) -> DownloadState {
    if row.downloaded {
        DownloadState::Loaded
    } else {
        row.download
    }
}

/// The single songs have no cover of their own.
fn own_glyph(key: &str) -> Option<Own> {
    (key == SINGLES).then_some(Own {
        name: "list-music",
        share: 1.0 / 3.0,
        ink: tone::TEXT_SECONDARY,
    })
}

fn card(row: &vm::EntityRow) -> Option<Card> {
    use DownloadState as D;
    let mut card = Card::entity("stored", row)?;
    if row.id == HEART {
        card.form = Form::Heart;
        card.route = Route::Favourites;
    }
    let state = state(row);
    let album = row.kind == vm::EntityKind::Album;
    match state {
        D::Waiting => card.line = Some(swiftly_l10n::tr("Wartet").to_owned()),
        D::Failed => {
            let line = if album {
                swiftly_l10n::tr("Album nicht geladen")
            } else {
                swiftly_l10n::tr("Playlist nicht geladen")
            };
            card.line = Some(line.to_owned());
            card.plays = None;
        }
        _ => {}
    }
    card.extra = Extra {
        badge: match state {
            D::Waiting | D::Loading { .. } => Some(Badge::Ring(states::loaded_share(state))),
            D::Failed => Some(Badge::Failed),
            _ => None,
        },
        menu: Some(Do::StoredMenu(row.key.clone())),
        asked: None,
        loaded: row.downloaded,
        away: false,
        glyph: own_glyph(&row.key),
        // One that failed is tried again.
        instead: (state == D::Failed).then(|| {
            let kind = if album {
                CollectionKind::Album
            } else {
                CollectionKind::Playlist
            };
            let reference = CollectionRef::new(kind, row.id.clone(), row.title.clone());
            Do::Downloads(vm::SmartDownloadsIntent::DownloadCollection { reference })
        }),
    };
    Some(card)
}

#[cfg(test)]
mod tests {
    use super::{HEART, SINGLES, own_glyph};

    #[test]
    fn the_single_songs_stand_under_the_list_and_not_under_the_bars() {
        assert_eq!(own_glyph(SINGLES).map(|g| g.name), Some("list-music"));
        assert!(own_glyph(HEART).is_none());
        assert!(own_glyph("album:a1").is_none());
    }
}
