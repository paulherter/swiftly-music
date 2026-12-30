//! **The pages of albums in the order the library shows them.**
//!
//! The rule: a page never belongs between albums that already stand. Every order a server has as one list is asked for in
//! that order. Two orders are put together from two lists, because no server has them as one:
//!
//! * "Recent" (added or played, whichever is later): the newest and the last played albums, both newest first.
//! * "Recently played": the played albums newest first, then the rest by name.
//!
//! [`AlbumFeed`] hands out only what no album still to come can precede (the *floor*); the others wait for a later page.

use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};

use futures_util::future::join;

use crate::library::{ALBUM_PAGE, PLAYED_FIRST};
use crate::library_order::LibrarySort;
use crate::model::{Album, Page, UnixMillis};
use crate::release_kind::is_single;
use crate::source::{AlbumSort, ListQuery, MusicError, MusicSource};

/// A server that tells no play times gives the order alone: these small times stand for it, behind every real one.
const RANKS: usize = 100_000;

/// One step of the album list, without singles.
pub(crate) struct AlbumsPage {
    pub albums: Vec<Album>,
    pub total: Option<usize>,
    /// The cursor of the next step.
    pub next: Option<usize>,
    /// The ranks of played albums that have no time, by entry key, highest first.
    pub ranks: Vec<(String, UnixMillis)>,
    /// Where the two lists stand, for the orders that need them.
    pub feed: Option<AlbumFeed>,
}

/// One of the two lists: where it goes on, and the latest time an album still to come can have.
#[derive(Debug, Clone, Default)]
struct Stream {
    next: Option<usize>,
    floor: Option<UnixMillis>,
}

impl Stream {
    fn start() -> Self {
        Self {
            next: Some(0),
            floor: Some(UnixMillis::MAX),
        }
    }

    fn open(&self) -> Option<Option<UnixMillis>> {
        self.next.map(|_| self.floor)
    }
}

/// The two lists behind "Recent" and "Recently played", and what waits for its place.
#[derive(Debug, Clone)]
pub(crate) struct AlbumFeed {
    sort: LibrarySort,
    played: Stream,
    /// "Recent": the newest. "Recently played": everything by name.
    rest: Stream,
    held: Vec<Album>,
    ranks: HashMap<String, UnixMillis>,
}

fn album_sort(sort: LibrarySort) -> AlbumSort {
    match sort {
        LibrarySort::Recent | LibrarySort::RecentlyAdded => AlbumSort::New,
        LibrarySort::RecentlyPlayed | LibrarySort::Name => AlbumSort::Name,
        LibrarySort::Artist => AlbumSort::Artist,
        LibrarySort::Year => AlbumSort::Year,
    }
}

async fn ask(
    source: &dyn MusicSource,
    sort: AlbumSort,
    at: Option<usize>,
    count: usize,
) -> Option<Result<Page<Album>, MusicError>> {
    let query = ListQuery {
        offset: at?,
        count,
        ..ListQuery::new(sort)
    };
    Some(source.albums(query).await)
}

/// The next step of the album list from `at`; `have` are the albums that already stand. Never empty while there is more:
/// an empty step would leave the end of the list waiting for good.
pub(crate) async fn albums_page(
    source: &dyn MusicSource,
    sort: LibrarySort,
    at: usize,
    feed: Option<AlbumFeed>,
    have: &HashSet<String>,
) -> Result<AlbumsPage, MusicError> {
    if matches!(sort, LibrarySort::Recent | LibrarySort::RecentlyPlayed) {
        let feed = feed.filter(|f| f.sort == sort && at > 0);
        return merged(source, sort, at, feed, have).await;
    }
    let (mut albums, mut total, mut next) = (Vec::new(), None, Some(at));
    let mut seen = have.clone();
    while let (true, Some(offset)) = (albums.is_empty(), next) {
        let page = source
            .albums(ListQuery {
                offset,
                count: ALBUM_PAGE,
                ..ListQuery::new(album_sort(sort))
            })
            .await?;
        total = total.or(page.total);
        next = page.next_offset;
        albums.extend(
            page.items
                .into_iter()
                .filter(|a| !is_single(a) && seen.insert(a.id.clone())),
        );
    }
    Ok(AlbumsPage {
        albums,
        total,
        next,
        ranks: Vec::new(),
        feed: None,
    })
}

async fn merged(
    source: &dyn MusicSource,
    sort: LibrarySort,
    at: usize,
    feed: Option<AlbumFeed>,
    have: &HashSet<String>,
) -> Result<AlbumsPage, MusicError> {
    let mut feed = feed.unwrap_or_else(|| AlbumFeed::new(sort));
    let (mut total, mut ranks) = (None, Vec::new());
    loop {
        let (played, rest) = feed.due();
        let (played, rest) = join(
            ask(source, AlbumSort::RecentlyPlayed, played, PLAYED_FIRST),
            ask(source, album_sort(sort), rest, ALBUM_PAGE),
        )
        .await;
        let rest_asked = rest.is_some();
        match rest {
            // The full list is the one that must not miss a page: it fails as a whole and is asked for again.
            Some(Err(error)) => return Err(error),
            Some(Ok(page)) => {
                total = total.or(page.total);
                feed.take_rest(page);
            }
            None => {}
        }
        match played {
            // Without the played ones the full list goes on alone: every album is in it. It is asked before anything is
            // handed out, so a server that is gone fails the step and the played ones are asked for again.
            Some(Err(_)) => {
                feed.played.next = None;
                if !rest_asked && feed.rest.next.is_some() {
                    continue;
                }
            }
            Some(Ok(page)) => ranks.extend(feed.take_played(page)),
            None => {}
        }
        let albums = feed.release(have);
        let open = feed.played.next.is_some() || feed.rest.next.is_some();
        if !albums.is_empty() || !open {
            return Ok(AlbumsPage {
                albums,
                total,
                next: open.then_some(at + 1),
                ranks,
                feed: Some(feed),
            });
        }
    }
}

impl AlbumFeed {
    fn new(sort: LibrarySort) -> Self {
        Self {
            sort,
            played: Stream::start(),
            rest: Stream::start(),
            held: Vec::new(),
            ranks: HashMap::new(),
        }
    }

    /// Which lists to ask, from where: both at first, then the one that holds the others back.
    fn due(&self) -> (Option<usize>, Option<usize>) {
        match (self.played.open(), self.rest.open()) {
            (Some(p), Some(r)) if p > r => (self.played.next, None),
            (Some(p), Some(r)) if p < r => (None, self.rest.next),
            _ => (self.played.next, self.rest.next),
        }
    }

    fn time(&self, album: &Album) -> Option<UnixMillis> {
        let played = album
            .last_played
            .or_else(|| self.ranks.get(&album.id).copied());
        match self.sort {
            LibrarySort::Recent => album.added.max(played),
            _ => played,
        }
    }

    fn take_played(&mut self, page: Page<Album>) -> Vec<(String, UnixMillis)> {
        let start = self.played.next.unwrap_or(0);
        self.played.next = page.next_offset;
        let mut ranked = Vec::new();
        for (i, album) in page.items.into_iter().enumerate() {
            if album.last_played.is_none() {
                let rank = RANKS.saturating_sub(start + i) as UnixMillis;
                ranked.push((format!("album:{}", album.id), rank));
                self.ranks.insert(album.id.clone(), rank);
            }
            let played = album
                .last_played
                .or_else(|| self.ranks.get(&album.id).copied());
            self.played.floor = self.played.floor.min(played);
            self.hold(album);
        }
        ranked
    }

    fn take_rest(&mut self, page: Page<Album>) {
        self.rest.next = page.next_offset;
        for album in page.items {
            self.rest.floor = match self.sort {
                LibrarySort::Recent => self.rest.floor.min(album.added),
                // By name nothing is known about the times: these stand behind every played one.
                _ => None,
            };
            self.hold(album);
        }
    }

    /// Both lists hold the same albums; only the played one may know when.
    fn hold(&mut self, album: Album) {
        if is_single(&album) {
            return;
        }
        match self.held.iter_mut().find(|a| a.id == album.id) {
            Some(known) => known.last_played = known.last_played.max(album.last_played),
            None => self.held.push(album),
        }
    }

    /// What no album still to come can precede, newest first; without a time in the server's order.
    fn release(&mut self, have: &HashSet<String>) -> Vec<Album> {
        let floor = self.played.open().max(self.rest.open());
        self.held.retain(|a| !have.contains(&a.id));
        let held = std::mem::take(&mut self.held);
        let (mut out, wait): (Vec<Album>, Vec<Album>) = held
            .into_iter()
            .partition(|a| floor.is_none_or(|floor| self.time(a) >= floor));
        self.held = wait;
        out.sort_by_key(|a| Reverse(self.time(a)));
        out
    }
}
