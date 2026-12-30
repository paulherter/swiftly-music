//! The pages that are open: one view model each, and what every page has in common for the desk (is it loading, which song
//! plays, which covers colour it, is there more to load).

use swiftly_music_vm as vm;

use crate::asking::{has_page, is_album};
use crate::nav::Route;
use crate::net::MusicTransport;
use crate::view::PageIntent;
use crate::view::page::PageShown;
use crate::wire::{Open, Session, Wiring};

/// The view model of a page that lies over a place.
pub(crate) enum Page {
    Album(Open<vm::AlbumVm<MusicTransport>>),
    Tracks(Open<vm::TrackListVm<MusicTransport>>),
    Artist(Open<vm::ArtistVm<MusicTransport>>),
    Genre(Open<vm::GenreVm<MusicTransport>>),
    Rail(Open<vm::RailListVm<MusicTransport>>),
    /// An album or an artist the library lacks.
    Outside(Outside),
    /// "Anfragen".
    Requests,
    /// "Geladen".
    Downloaded(vm::DownloadedVm<MusicTransport>),
}

/// A page of the catalogue; the core keeps it as long as it is open here.
pub(crate) struct Outside {
    requests: vm::RequestsVm<MusicTransport>,
    key: String,
}

impl Outside {
    pub(crate) fn open(requests: &vm::RequestsVm<MusicTransport>, key: &str) -> Self {
        let own = key.to_owned();
        requests.send(if is_album(key) {
            vm::RequestsIntent::OpenAlbum { key: own }
        } else {
            vm::RequestsIntent::OpenArtist { key: own }
        });
        Self {
            requests: requests.clone(),
            key: key.to_owned(),
        }
    }
}

impl Drop for Outside {
    fn drop(&mut self) {
        let key = self.key.clone();
        self.requests.send(if is_album(&key) {
            vm::RequestsIntent::CloseAlbum { key }
        } else {
            vm::RequestsIntent::CloseArtist { key }
        });
    }
}

impl Page {
    /// The page of a route, loading; `None` where this app has none.
    pub(crate) fn open(wiring: &Wiring, session: &Session, route: &Route) -> Option<Self> {
        let tracks = |target| Some(Self::Tracks(wiring.tracks(session, target)));
        match route {
            Route::Album(id) => Some(Self::Album(wiring.album(session, id))),
            Route::Playlist(id) => tracks(vm::TrackListTarget::Playlist { id: id.clone() }),
            Route::Favourites => tracks(vm::TrackListTarget::Favourites),
            Route::Mix(target) => tracks(vm::TrackListTarget::Mix {
                target: target.clone(),
            }),
            Route::ArtistTop { id, name } => tracks(vm::TrackListTarget::ArtistTop {
                id: id.clone(),
                name: name.clone(),
            }),
            Route::Artist(id) => Some(Self::Artist(wiring.artist(session, id))),
            Route::ArtistAlbums(id) => Some(Self::Rail(wiring.artist_albums(id))),
            Route::Genre(name) => Some(Self::Genre(wiring.genre(session, name))),
            Route::Rail(kind) => Some(Self::Rail(wiring.rail(kind.clone()))),
            Route::Downloaded => Some(Self::Downloaded(wiring.downloaded(session).clone())),
            Route::Outside(key) => {
                has_page(key).then(|| Self::Outside(Outside::open(&session.requests, key)))
            }
            Route::Requests => Some(Self::Requests),
            Route::Audiobook(_) => None,
        }
    }

    /// The list of songs behind it, if it is one.
    pub(crate) fn tracks(&self) -> Option<vm::TrackListVm<MusicTransport>> {
        match self {
            Self::Tracks(p) => Some(p.vm.clone()),
            _ => None,
        }
    }

    /// What it shows now.
    pub(crate) fn shown(&self, session: &Session) -> PageShown {
        match self {
            Self::Album(p) => PageShown::Album(p.vm.view()),
            Self::Tracks(p) => PageShown::Tracks(p.vm.view()),
            Self::Artist(p) => PageShown::Artist(p.vm.view()),
            Self::Genre(p) => PageShown::Genre(p.vm.view()),
            Self::Rail(p) => PageShown::Rail(p.vm.view()),
            Self::Outside(p) => PageShown::Outside(p.key.clone(), session.asking()),
            Self::Requests => PageShown::Requests(session.asking()),
            Self::Downloaded(p) => PageShown::Downloaded(p.view()),
        }
    }

    /// An intent of the page's own kind; one that was meant for another page is dropped.
    pub(crate) fn send(&self, intent: PageIntent) {
        match (self, intent) {
            (Self::Album(p), PageIntent::Album(i)) => p.vm.send(i),
            (Self::Tracks(p), PageIntent::Tracks(i)) => p.vm.send(i),
            (Self::Artist(p), PageIntent::Artist(i)) => p.vm.send(i),
            (Self::Genre(p), PageIntent::Genre(i)) => p.vm.send(i),
            (Self::Rail(p), PageIntent::Rail(i)) => p.vm.send(i),
            (Self::Downloaded(p), PageIntent::Downloaded(i)) => p.send(i),
            _ => {}
        }
    }

    /// Tells the page which song plays, so that it marks it.
    pub(crate) fn set_playing(&self, track_id: Option<String>) {
        match self {
            Self::Album(p) => p.vm.send(vm::AlbumIntent::SetPlaying(track_id)),
            Self::Tracks(p) => p.vm.send(vm::TrackListIntent::SetPlaying { track_id }),
            Self::Artist(p) => p.vm.send(vm::ArtistIntent::SetPlaying { track_id }),
            Self::Genre(_)
            | Self::Rail(_)
            | Self::Outside(_)
            | Self::Requests
            | Self::Downloaded(_) => {}
        }
    }
}

/// An open page and what the desk keeps for it.
pub(crate) struct Stand {
    pub page: Page,
    /// The scroll offset of what lies under it.
    pub left_at: f64,
    /// The song it was last told is playing.
    pub told: Option<Option<String>>,
}
