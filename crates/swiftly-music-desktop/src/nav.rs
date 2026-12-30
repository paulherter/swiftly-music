//! Where the window is: the place chosen in the sidebar and the pages opened from it. The search is a place of its own that
//! lies over the one it was opened from.

use swiftly_music::model::CollectionKind;
use swiftly_music::start_rules::MixSuggestionTarget;
use swiftly_music_vm::{RailKind, TileTarget};

/// What the pages stand on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Place {
    /// Start.
    Start,
    /// The whole library side by side; the heading of the sidebar's own list leads there.
    Library,
}

/// A page that is opened from another one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Route {
    /// An album.
    Album(String),
    /// A playlist.
    Playlist(String),
    /// Lieblingssongs.
    Favourites,
    /// An artist.
    Artist(String),
    /// Every album of an artist.
    ArtistAlbums(String),
    /// The best known songs of an artist.
    ArtistTop {
        /// Id.
        id: String,
        /// Name.
        name: String,
    },
    /// A genre by its name.
    Genre(String),
    /// A mix.
    Mix(MixSuggestionTarget),
    /// "Geladen": what is on this computer.
    Downloaded,
    /// The longer list behind a rail of Start.
    Rail(RailKind),
    /// An album or an artist the library lacks, by its key.
    Outside(String),
    /// "Anfragen".
    Requests,
    /// An audiobook.
    Audiobook(String),
}

impl Route {
    /// The page behind a tile.
    pub fn of(target: &TileTarget) -> Self {
        match target {
            TileTarget::Collection(c) => match c.kind {
                CollectionKind::Album => Self::Album(c.id.clone()),
                CollectionKind::Artist => Self::Artist(c.id.clone()),
                CollectionKind::Playlist => Self::Playlist(c.id.clone()),
                CollectionKind::Audiobook => Self::Audiobook(c.id.clone()),
            },
            TileTarget::Favourites => Self::Favourites,
            TileTarget::Genre(name) => Self::Genre(name.clone()),
            TileTarget::Mix(target) => Self::Mix(target.clone()),
            TileTarget::Outside(key) => Self::Outside(key.clone()),
        }
    }

    /// Whether this app has the page. A tile without one is dim and takes no click.
    pub fn is_built(&self) -> bool {
        match self {
            // A song outside the library has none.
            Self::Outside(key) => crate::asking::has_page(key),
            Self::Audiobook(_) => false,
            _ => true,
        }
    }
}

/// The place and the pages on top of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Trail {
    place: Place,
    path: Vec<Route>,
    /// The search is in front: the pages opened from it.
    search: Option<Vec<Route>>,
}

impl Default for Trail {
    fn default() -> Self {
        Self {
            place: Place::Start,
            path: Vec::new(),
            search: None,
        }
    }
}

impl Trail {
    fn shown(&self) -> &Vec<Route> {
        self.search.as_ref().unwrap_or(&self.path)
    }

    fn shown_mut(&mut self) -> &mut Vec<Route> {
        self.search.as_mut().unwrap_or(&mut self.path)
    }

    /// The page in front; `None`: the place itself, or the search.
    pub fn front(&self) -> Option<&Route> {
        self.shown().last()
    }

    /// The sidebar row that is marked: only while its own page is in front.
    pub fn marked(&self) -> Option<Place> {
        (self.search.is_none() && self.path.is_empty()).then_some(self.place)
    }

    /// The place under the pages.
    pub fn place(&self) -> Place {
        self.place
    }

    /// Whether the search or a page opened from it is in front.
    pub fn searching(&self) -> bool {
        self.search.is_some()
    }

    /// Opens a page; the one already in front stays. Returns whether anything changed.
    pub fn push(&mut self, route: Route) -> bool {
        if !route.is_built() || self.front() == Some(&route) {
            return false;
        }
        self.shown_mut().push(route);
        true
    }

    /// Opens a page from the sidebar: it takes the place of every page that is open, and of the search.
    pub fn show(&mut self, route: Route) -> bool {
        if !route.is_built() || (self.search.is_none() && self.path == [route.clone()]) {
            return false;
        }
        self.search = None;
        self.path = vec![route];
        true
    }

    /// Goes to a place, away from every page. `false`: it is in front already.
    pub fn choose(&mut self, place: Place) -> bool {
        if self.marked() == Some(place) {
            return false;
        }
        self.place = place;
        self.path.clear();
        self.search = None;
        true
    }

    /// Opens the search over what is shown. `false`: it is open already.
    pub fn open_search(&mut self) -> bool {
        if self.search.is_some() {
            return false;
        }
        self.search = Some(Vec::new());
        true
    }

    /// One page back; from the search itself to where it was opened.
    pub fn back(&mut self) -> bool {
        if self.search.as_ref().is_some_and(Vec::is_empty) {
            self.search = None;
            return true;
        }
        self.shown_mut().pop().is_some()
    }

    /// Whether there is a way back.
    pub fn can_go_back(&self) -> bool {
        self.search.is_some() || !self.path.is_empty()
    }
}
