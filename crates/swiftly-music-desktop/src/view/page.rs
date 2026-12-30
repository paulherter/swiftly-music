//! What a page shows, whichever it is, and the questions the window asks of every one of them.

use std::sync::Arc;

use swiftly_music_vm as vm;

use super::PageIntent;
use super::outside::urls;
use crate::asking::is_album;

/// The view of the page in front.
#[derive(Clone, PartialEq)]
pub(crate) enum PageShown {
    Start,
    Album(Arc<vm::AlbumView>),
    Tracks(Arc<vm::TrackListView>),
    Artist(Arc<vm::ArtistView>),
    Genre(Arc<vm::GenreView>),
    Rail(Arc<vm::RailListView>),
    Library(Arc<vm::LibraryView>),
    Search(Arc<vm::SearchView>),
    Downloaded(Arc<vm::DownloadedView>),
    /// Something the library lacks, by its key.
    Outside(String, Arc<vm::RequestsPart>),
    /// "Anfragen".
    Requests(Arc<vm::RequestsPart>),
}

/// The covers a list page takes its glow from: the first ones.
const GLOW_COVERS: usize = 8;

impl PageShown {
    /// Whether it still waits for its first answer. Start is asked elsewhere.
    pub(crate) fn waits(&self) -> bool {
        match self {
            Self::Start | Self::Search(_) => false,
            Self::Album(v) => matches!(v.screen, vm::AlbumScreen::Loading),
            Self::Tracks(v) => matches!(v.screen, vm::TrackListScreen::Loading),
            Self::Artist(v) => matches!(v.screen, vm::ArtistScreen::Loading),
            Self::Genre(v) => matches!(v.screen, vm::GenreScreen::Loading),
            Self::Rail(v) => matches!(v.screen, vm::RailListScreen::Loading),
            Self::Library(v) => matches!(v.screen, vm::LibraryScreen::Loading),
            Self::Downloaded(v) => matches!(v.screen, vm::DownloadedScreen::Loading),
            Self::Requests(part) => matches!(part.lists, vm::RequestLists::Loading),
            Self::Outside(key, part) if is_album(key) => matches!(
                outside_album(part, key),
                None | Some(vm::OutsideAlbumScreen::Loading)
            ),
            Self::Outside(key, part) => matches!(
                outside_artist(part, key),
                None | Some(vm::OutsideArtistScreen::Loading)
            ),
        }
    }

    /// What went wrong, for the note.
    pub(crate) fn notice(&self) -> Option<&String> {
        match self {
            Self::Start
            | Self::Rail(_)
            | Self::Downloaded(_)
            | Self::Outside(..)
            | Self::Requests(_) => None,
            Self::Album(v) => v.notice.as_ref(),
            Self::Tracks(v) => v.notice.as_ref(),
            Self::Artist(v) => v.notice.as_ref(),
            Self::Genre(v) => v.notice.as_ref(),
            Self::Library(v) => v.notice.as_ref(),
            Self::Search(v) => v.notice.as_ref(),
        }
    }

    /// The note was read.
    pub(crate) fn dismiss(&self) -> Option<PageIntent> {
        Some(match self {
            Self::Start
            | Self::Rail(_)
            | Self::Downloaded(_)
            | Self::Outside(..)
            | Self::Requests(_) => return None,
            Self::Album(_) => PageIntent::Album(vm::AlbumIntent::DismissNotice),
            Self::Tracks(_) => PageIntent::Tracks(vm::TrackListIntent::DismissNotice),
            Self::Artist(_) => PageIntent::Artist(vm::ArtistIntent::DismissNotice),
            Self::Genre(_) => PageIntent::Genre(vm::GenreIntent::DismissNotice),
            Self::Library(_) => PageIntent::Library(vm::LibraryIntent::DismissNotice),
            Self::Search(_) => PageIntent::Search(vm::SearchIntent::DismissNotice),
        })
    }

    /// Asks for the next part of a list that has more.
    pub(crate) fn more(&self) -> Option<PageIntent> {
        match self {
            Self::Genre(v) => match &v.screen {
                vm::GenreScreen::Loaded { end, .. } if end.wants_more() => {
                    Some(PageIntent::Genre(vm::GenreIntent::LoadMore))
                }
                _ => None,
            },
            Self::Rail(v) => match &v.screen {
                vm::RailListScreen::Loaded { end, .. } if end.wants_more() => {
                    Some(PageIntent::Rail(vm::RailListIntent::LoadMore))
                }
                _ => None,
            },
            Self::Library(v) => match &v.screen {
                vm::LibraryScreen::Loaded { end, .. } if end.wants_more() => {
                    Some(PageIntent::Library(vm::LibraryIntent::LoadMore))
                }
                _ => None,
            },
            _ => None,
        }
    }

    /// The covers behind a page with a head: the very ones the head shows.
    pub(crate) fn head_covers(&self) -> HeadCovers {
        let one = |urls: &Option<vm::ImageUrls>| match urls.as_ref().and_then(address) {
            Some(a) => HeadCovers::Covers(vec![a]),
            None => HeadCovers::Plain,
        };
        match self {
            Self::Album(v) => match &v.screen {
                vm::AlbumScreen::Loaded { head, .. } | vm::AlbumScreen::Empty { head, .. } => {
                    one(&head.cover)
                }
                vm::AlbumScreen::Loading => HeadCovers::Unknown,
                vm::AlbumScreen::Error { .. } => HeadCovers::Plain,
            },
            Self::Tracks(v) => match &v.screen {
                vm::TrackListScreen::Loaded { head, .. }
                | vm::TrackListScreen::Empty { head, .. } => match head.kind {
                    vm::tracklist::TrackListKind::Favourites => HeadCovers::Heart,
                    _ if head.cover.is_some() => one(&head.cover),
                    _ => {
                        let count = if super::kit::shows_four(&head.mosaic) {
                            4
                        } else {
                            1
                        };
                        let all: Vec<String> =
                            head.mosaic.iter().take(count).filter_map(address).collect();
                        match all.len() {
                            1 | 4 => HeadCovers::Covers(all),
                            _ => HeadCovers::Plain,
                        }
                    }
                },
                vm::TrackListScreen::Loading => HeadCovers::Unknown,
                vm::TrackListScreen::Error { .. } => HeadCovers::Plain,
            },
            Self::Artist(v) => match &v.screen {
                vm::ArtistScreen::Loaded { head, .. } => one(&artist_picture(head).cloned()),
                vm::ArtistScreen::Loading => HeadCovers::Unknown,
                vm::ArtistScreen::Error { .. } => HeadCovers::Plain,
            },
            Self::Outside(..) if self.waits() => HeadCovers::Unknown,
            Self::Outside(key, part) => {
                let picture = match (outside_album(part, key), outside_artist(part, key)) {
                    (Some(vm::OutsideAlbumScreen::Loaded { album }), _) => &album.image_url,
                    (_, Some(vm::OutsideArtistScreen::Loaded { artist })) => &artist.image_url,
                    _ => &None,
                };
                one(&urls(picture))
            }
            _ => HeadCovers::Plain,
        }
    }

    /// The covers a page without a head takes its glow from.
    pub(crate) fn glow_keys(&self) -> Vec<String> {
        let first = |keys: &mut dyn Iterator<Item = Option<String>>| -> Vec<String> {
            keys.take(GLOW_COVERS).flatten().collect()
        };
        match self {
            Self::Library(v) => match &v.screen {
                vm::LibraryScreen::Loaded { rows, .. } => {
                    first(&mut rows.iter().map(|r| r.tint_key.clone()))
                }
                _ => Vec::new(),
            },
            Self::Rail(v) => match &v.screen {
                vm::RailListScreen::Loaded { tiles, .. } => {
                    first(&mut tiles.iter().map(|t| t.tint_key.clone()))
                }
                _ => Vec::new(),
            },
            Self::Genre(v) => genre_head(v)
                .and_then(|h| h.tint_key.clone())
                .into_iter()
                .collect(),
            Self::Search(v) => hits(&v.screen).map_or_else(Vec::new, |h| {
                let top = h.top.iter().map(|t| t.row.tint_key.clone());
                first(&mut top.chain(h.albums.iter().take(4).map(|r| r.tint_key.clone())))
            }),
            _ => Vec::new(),
        }
    }
}

impl PageShown {
    /// Whether it says where requests stand, so that the core has to ask for news of them. `on`: requests are possible.
    pub(crate) fn follows_requests(&self, on: bool) -> bool {
        on && match self {
            Self::Outside(..) | Self::Requests(_) => true,
            Self::Artist(v) => {
                matches!(&v.screen, vm::ArtistScreen::Loaded { missing, .. } if !missing.is_empty())
            }
            // Before the first letter stands what was asked for last.
            Self::Search(v) => match &v.screen {
                vm::SearchScreen::Idle { .. } => true,
                screen => hits(screen).is_some_and(|h| !h.outside.is_empty()),
            },
            _ => false,
        }
    }
}

/// The open page of an album the library lacks; `None` until the core has it.
pub(crate) fn outside_album<'a>(
    part: &'a vm::RequestsPart,
    key: &str,
) -> Option<&'a vm::OutsideAlbumScreen> {
    part.albums.iter().find(|p| p.key == key).map(|p| &p.screen)
}

/// The same of an artist.
pub(crate) fn outside_artist<'a>(
    part: &'a vm::RequestsPart,
    key: &str,
) -> Option<&'a vm::OutsideArtistScreen> {
    (part.artists.iter())
        .find(|p| p.key == key)
        .map(|p| &p.screen)
}

/// What lies behind a page with a head.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum HeadCovers {
    /// Not known yet: what stood before stands on.
    Unknown,
    /// No picture: the page stays dark.
    Plain,
    /// The heart's own green.
    Heart,
    /// One cover or a mosaic's four.
    Covers(Vec<String>),
}

/// The address a ground is made from.
pub(crate) fn address(urls: &vm::ImageUrls) -> Option<String> {
    urls.px600
        .as_ref()
        .or(urls.px300.as_ref())
        .or(urls.px1200.as_ref())
        .cloned()
}

/// The artist's one picture, the same as on every tile.
pub(crate) fn artist_picture(head: &vm::ArtistHead) -> Option<&vm::ImageUrls> {
    head.photo.as_ref().or(head.hero.as_ref())
}

/// The head of a genre page, also of an empty one.
pub(crate) fn genre_head(v: &vm::GenreView) -> Option<&vm::GenreHead> {
    match &v.screen {
        vm::GenreScreen::Loaded { head, .. } | vm::GenreScreen::Empty { head, .. } => Some(head),
        _ => None,
    }
}

/// The found hits, or the last ones while the next search runs.
pub(crate) fn hits(screen: &vm::SearchScreen) -> Option<&vm::ResultsView> {
    match screen {
        vm::SearchScreen::Searching { previous, .. } => previous.as_ref(),
        vm::SearchScreen::Results { results, .. } => Some(results),
        _ => None,
    }
}
