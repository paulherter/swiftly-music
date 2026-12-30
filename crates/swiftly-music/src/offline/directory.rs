//! **What lies on the device: the directory, not the files** (`Ablageverzeichnis`).
//!
//! Downloading is per collection (album, playlist, audiobook). A track can be in several: an album
//! and a playlist then share one file, and it goes only when no collection needs it any more.
//!
//! One directory belongs to one account. The host writes and deletes the files; here stands which
//! ones exist and who needs them, so this can be tested without a device.

use std::collections::{BTreeMap, BTreeSet};

use crate::model::{CollectionRef, ImageRef, Track, UnixMillis};
use crate::source::PlayKind;

/// One file that is on the device.
#[derive(Debug, Clone, PartialEq)]
pub struct StoredFile {
    /// The track as it was when it was loaded.
    pub track: Track,
    /// Relative to the account's folder.
    pub path: String,
    /// Bytes.
    pub size: u64,
    /// The original, or converted by the server.
    pub kind: PlayKind,
    /// The media type of the stored file.
    pub mime: Option<String>,
    /// When it finished.
    pub loaded_at: UnixMillis,
}

/// The key of the reserved collection that holds the songs the smart downloads keep on the
/// device ([`smart_reference`]). It is a playlist with an id no server hands out; it is no
/// collection of the user, so lists of "what was downloaded" leave it out ([`Directory::collections_of`]).
pub const SMART_KEY: &str = "playlist:swiftly-smart-downloads";

/// The reference of the smart set: the one collection the smart downloads own.
pub fn smart_reference() -> CollectionRef {
    CollectionRef::new(
        crate::model::CollectionKind::Playlist,
        "swiftly-smart-downloads",
        "",
    )
}

/// The key of the reserved collection that holds the **songs the user loaded one by one** ("Laden"
/// in a song's menu, like Apple Music). It is the user's own, so the smart downloads never touch
/// its files, but it is no album or playlist: the lists of what was downloaded leave it out
/// ([`Directory::collections_of`]); the Geladen page counts its songs.
pub const SONGS_KEY: &str = "playlist:swiftly-songs";

/// The reference of the single-song set.
pub fn songs_reference() -> CollectionRef {
    CollectionRef::new(crate::model::CollectionKind::Playlist, "swiftly-songs", "")
}

/// The id the app gives the user's favourite songs where a list needs one (recently heard, downloads).
/// The server knows no such playlist.
pub const FAVOURITES_ID: &str = "favourites";

/// The key of the **downloaded favourite songs**. Unlike the reserved sets it is shown among the
/// downloads, like any playlist.
pub const FAVOURITES_KEY: &str = "playlist:favourites";

/// Whether a key names one of the reserved sets (the smart set, the single songs), which no
/// list of albums and playlists shows.
pub fn is_reserved(key: &str) -> bool {
    key == SMART_KEY || key == SONGS_KEY
}

/// What the smart set takes, and what the user's own downloads take next to it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SmartUse {
    /// Songs in the smart set.
    pub total: usize,
    /// Of them on the device.
    pub done: usize,
    /// Bytes of the smart songs on the device that no user collection needs.
    pub auto_bytes: u64,
    /// Bytes of the files that a user collection needs (never touched by the smart downloads).
    pub manual_bytes: u64,
}

/// A collection that is loaded or wanted.
#[derive(Debug, Clone, PartialEq)]
pub struct Collection {
    /// What it is.
    pub reference: CollectionRef,
    /// All tracks of the collection in their order, also those not loaded yet.
    pub tracks: Vec<Track>,
    /// When it was added; the load queue goes by this.
    pub created: UnixMillis,
}

/// How far a collection is loaded (`Ablageverzeichnis.Stand`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Progress {
    /// Not in the directory.
    NotLoaded,
    /// Started: so many of so many.
    Partial {
        /// Tracks on the device.
        done: usize,
        /// Tracks in the collection.
        of: usize,
    },
    /// Every track is on the device.
    Whole,
}

/// What lies on the device, and which collections need it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Directory {
    /// Track id to file.
    files: BTreeMap<String, StoredFile>,
    /// [`CollectionRef::key`] to collection.
    collections: BTreeMap<String, Collection>,
    /// Album id to the cover file (relative to the account's folder): one per album, kept while
    /// a song of that album is on the device.
    covers: BTreeMap<String, String>,
}

impl Directory {
    /// An empty directory.
    pub fn new() -> Self {
        Self::default()
    }

    /// A directory from stored parts. A later entry with the same track id or collection key
    /// replaces an earlier one.
    pub fn from_parts(files: Vec<StoredFile>, collections: Vec<Collection>) -> Self {
        Self {
            files: files.into_iter().map(|f| (f.track.id.clone(), f)).collect(),
            collections: collections
                .into_iter()
                .map(|c| (c.reference.key(), c))
                .collect(),
            covers: BTreeMap::new(),
        }
    }

    /// The same directory with the stored cover files (album id to file name).
    pub fn with_covers(mut self, covers: BTreeMap<String, String>) -> Self {
        self.covers = covers;
        self
    }

    // ---------------------------------------------------------------- questions

    /// The file of a track, if it is on the device.
    pub fn file(&self, track_id: &str) -> Option<&StoredFile> {
        self.files.get(track_id)
    }

    /// Whether the track is on the device.
    pub fn is_loaded(&self, track_id: &str) -> bool {
        self.files.contains_key(track_id)
    }

    /// Every file, by track id.
    pub fn files(&self) -> impl Iterator<Item = &StoredFile> {
        self.files.values()
    }

    /// The collection with this [`CollectionRef::key`].
    pub fn collection(&self, key: &str) -> Option<&Collection> {
        self.collections.get(key)
    }

    /// Every collection, by key.
    pub fn collections(&self) -> impl Iterator<Item = &Collection> {
        self.collections.values()
    }

    /// The cover file of an album, relative to the account's folder.
    pub fn cover(&self, album_id: &str) -> Option<&str> {
        self.covers.get(album_id).map(String::as_str)
    }

    /// Every cover: album id to file name.
    pub fn covers(&self) -> impl Iterator<Item = (&str, &str)> {
        self.covers.iter().map(|(a, n)| (a.as_str(), n.as_str()))
    }

    /// Whether a song of this album is on the device.
    pub fn album_has_file(&self, album_id: &str) -> bool {
        self.files
            .values()
            .any(|f| f.track.album_id.as_deref() == Some(album_id))
    }

    /// The first album with a song on the device, a picture to load and no cover yet, skipping
    /// the albums in `skip`.
    pub fn missing_cover(&self, skip: &BTreeSet<String>) -> Option<(String, ImageRef)> {
        self.files.values().find_map(|f| {
            let album = f.track.album_id.as_ref()?;
            let image = f.track.image.as_ref()?;
            (!self.covers.contains_key(album) && !skip.contains(album))
                .then(|| (album.clone(), image.clone()))
        })
    }

    /// Whether any collection lists this track.
    pub fn is_needed(&self, track_id: &str) -> bool {
        self.collections
            .values()
            .any(|c| c.tracks.iter().any(|t| t.id == track_id))
    }

    /// How far one collection is loaded.
    pub fn progress(&self, key: &str) -> Progress {
        let Some(c) = self.collections.get(key) else {
            return Progress::NotLoaded;
        };
        let done = c.tracks.iter().filter(|t| self.is_loaded(&t.id)).count();
        if done == c.tracks.len() && done > 0 {
            Progress::Whole
        } else {
            Progress::Partial {
                done,
                of: c.tracks.len(),
            }
        }
    }

    /// The tracks of a collection that are still missing, in their order.
    pub fn missing(&self, key: &str) -> Vec<&Track> {
        self.collections
            .get(key)
            .map(|c| c.tracks.iter().filter(|t| !self.is_loaded(&t.id)).collect())
            .unwrap_or_default()
    }

    /// **Everything still to load**, collection by collection in the order they were added, each
    /// track once.
    pub fn queue(&self) -> Vec<&Track> {
        let mut collections: Vec<&Collection> = self.collections.values().collect();
        // The key breaks a tie, so the order never depends on how the map was filled.
        // What the user asked for goes before the smart set, whenever it was added.
        collections.sort_by(|a, b| {
            (a.reference.key() == SMART_KEY)
                .cmp(&(b.reference.key() == SMART_KEY))
                .then_with(|| a.created.cmp(&b.created))
                .then_with(|| a.reference.key().cmp(&b.reference.key()))
        });
        let mut seen = BTreeSet::new();
        let mut list = Vec::new();
        for c in collections {
            for t in &c.tracks {
                if !self.is_loaded(&t.id) && seen.insert(t.id.as_str()) {
                    list.push(t);
                }
            }
        }
        list
    }

    /// The space the files take: the sum of their sizes.
    pub fn used(&self) -> u64 {
        self.files
            .values()
            .fold(0u64, |sum, f| sum.saturating_add(f.size))
    }

    /// The collections of one kind, last added first.
    pub fn collections_of(&self, kind: crate::model::CollectionKind) -> Vec<&Collection> {
        let mut list: Vec<&Collection> = self
            .collections
            .values()
            .filter(|c| c.reference.kind == kind && !is_reserved(&c.reference.key()))
            .collect();
        list.sort_by(|a, b| {
            b.created
                .cmp(&a.created)
                .then_with(|| a.reference.key().cmp(&b.reference.key()))
        });
        list
    }

    /// The smart set, when there is one.
    pub fn smart(&self) -> Option<&Collection> {
        self.collections.get(SMART_KEY)
    }

    /// The ids of the tracks a collection of the user needs (every collection but the smart set).
    pub fn manual_ids(&self) -> BTreeSet<&str> {
        self.collections
            .iter()
            .filter(|(key, _)| key.as_str() != SMART_KEY)
            .flat_map(|(_, c)| c.tracks.iter().map(|t| t.id.as_str()))
            .collect()
    }

    /// What the smart set and the user's collections take on the device.
    pub fn smart_use(&self) -> SmartUse {
        let manual = self.manual_ids();
        let mut out = SmartUse {
            manual_bytes: manual
                .iter()
                .filter_map(|id| self.files.get(*id))
                .fold(0u64, |sum, f| sum.saturating_add(f.size)),
            ..SmartUse::default()
        };
        if let Some(set) = self.smart() {
            let mut seen = BTreeSet::new();
            for t in set.tracks.iter().filter(|t| seen.insert(t.id.as_str())) {
                out.total += 1;
                if let Some(f) = self.files.get(&t.id) {
                    out.done += 1;
                    if !manual.contains(t.id.as_str()) {
                        out.auto_bytes = out.auto_bytes.saturating_add(f.size);
                    }
                }
            }
        }
        out
    }

    /// The sizes of the files on the device, by track id.
    pub fn sizes(&self) -> std::collections::BTreeMap<String, u64> {
        self.files
            .iter()
            .map(|(id, f)| (id.clone(), f.size))
            .collect()
    }

    // ---------------------------------------------------------------- changes

    /// **Marks a collection for loading** (`vormerken`). When it is there already, the new track
    /// list counts (an album can have gained tracks) and it keeps its place in the queue.
    pub fn add_collection(
        &mut self,
        reference: CollectionRef,
        tracks: Vec<Track>,
        now: UnixMillis,
    ) {
        let key = reference.key();
        let created = self.collections.get(&key).map_or(now, |c| c.created);
        self.collections.insert(
            key,
            Collection {
                reference,
                tracks,
                created,
            },
        );
    }

    /// **Marks one song for loading**, in the single-song set (`songs_reference`); the set is made
    /// when it is not there. A song that is in the set already stays once.
    pub fn add_song(&mut self, track: Track, now: UnixMillis) {
        let set = self
            .collections
            .entry(SONGS_KEY.to_owned())
            .or_insert_with(|| Collection {
                reference: songs_reference(),
                tracks: Vec::new(),
                created: now,
            });
        if !set.tracks.iter().any(|t| t.id == track.id) {
            set.tracks.push(track);
        }
    }

    /// **Takes one song out of the single-song set** and says which file may go: only when no other
    /// collection needs it. An empty set is dropped. A song that is not in the set changes nothing.
    pub fn remove_song(&mut self, track_id: &str) -> Vec<StoredFile> {
        let Some(set) = self.collections.get_mut(SONGS_KEY) else {
            return Vec::new();
        };
        let before = set.tracks.len();
        set.tracks.retain(|t| t.id != track_id);
        if set.tracks.len() == before {
            return Vec::new();
        }
        if set.tracks.is_empty() {
            self.collections.remove(SONGS_KEY);
        }
        if self.needed_ids().contains(track_id) {
            return Vec::new();
        }
        self.files.remove(track_id).into_iter().collect()
    }

    /// Whether the user loaded this song on its own (it is in the single-song set).
    pub fn is_single(&self, track_id: &str) -> bool {
        self.collections
            .get(SONGS_KEY)
            .is_some_and(|c| c.tracks.iter().any(|t| t.id == track_id))
    }

    /// Records a cover file that finished.
    pub fn record_cover(&mut self, album_id: impl Into<String>, name: impl Into<String>) {
        self.covers.insert(album_id.into(), name.into());
    }

    /// Drops the covers of albums that have no song on the device any more; returns their file
    /// names, to delete.
    pub fn prune_covers(&mut self) -> Vec<String> {
        let gone: Vec<String> = self
            .covers
            .keys()
            .filter(|album| !self.album_has_file(album))
            .cloned()
            .collect();
        gone.into_iter()
            .filter_map(|album| self.covers.remove(&album))
            .collect()
    }

    /// Forgets the covers whose file is not there any more (`present` says which names are);
    /// returns whether any went.
    pub fn drop_covers_not_in(&mut self, present: impl Fn(&str) -> bool) -> bool {
        let before = self.covers.len();
        self.covers.retain(|_, name| present(name));
        self.covers.len() != before
    }

    /// Records a file that finished (`eintragen`).
    pub fn record(&mut self, file: StoredFile) {
        self.files.insert(file.track.id.clone(), file);
    }

    /// A file no longer counts as loaded, because it is gone from the disk (`vergessen`). The
    /// collections stay: the track is back in the queue.
    pub fn forget(&mut self, track_id: &str) {
        self.files.remove(track_id);
    }

    /// **Takes a collection out and says which files may go**: only those no other collection
    /// needs (`entfernen`).
    pub fn remove(&mut self, key: &str) -> Vec<StoredFile> {
        let Some(gone) = self.collections.remove(key) else {
            return Vec::new();
        };
        let needed: BTreeSet<String> = self.needed_ids().into_iter().map(str::to_owned).collect();
        let mut free = Vec::new();
        for track in &gone.tracks {
            if !needed.contains(&track.id)
                && let Some(file) = self.files.remove(&track.id)
            {
                free.push(file);
            }
        }
        free
    }

    /// Everything gone, e.g. when signing out; returns the files (`leeren`).
    pub fn clear(&mut self) -> Vec<StoredFile> {
        self.collections.clear();
        std::mem::take(&mut self.files).into_values().collect()
    }

    /// Files no collection lists any more, e.g. after an abort (`verwaisteEntfernen`).
    pub fn remove_orphans(&mut self) -> Vec<StoredFile> {
        let needed: BTreeSet<String> = self.needed_ids().into_iter().map(str::to_owned).collect();
        let orphans: Vec<String> = self
            .files
            .keys()
            .filter(|id| !needed.contains(id.as_str()))
            .cloned()
            .collect();
        orphans
            .into_iter()
            .filter_map(|id| self.files.remove(&id))
            .collect()
    }

    /// The ids of all tracks any collection lists.
    pub(crate) fn needed_ids(&self) -> BTreeSet<&str> {
        self.collections
            .values()
            .flat_map(|c| c.tracks.iter().map(|t| t.id.as_str()))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::CollectionKind;

    fn track(id: &str) -> Track {
        Track::new(id, "")
    }

    fn file(id: &str) -> StoredFile {
        StoredFile {
            track: track(id),
            path: format!("{id}.flac"),
            size: 1000,
            kind: PlayKind::Direct,
            mime: Some("audio/flac".into()),
            loaded_at: 1000,
        }
    }

    fn ids(list: Vec<&Track>) -> Vec<&str> {
        list.into_iter().map(|t| t.id.as_str()).collect()
    }

    // The cases of `AblageTests` (RegelnTests.swift), with the same values.

    #[test]
    fn mark_record_progress() {
        let mut v = Directory::new();
        let album = CollectionRef::new(CollectionKind::Album, "al1", "Nachtfahrt");
        v.add_collection(album.clone(), vec![track("a"), track("b")], 0);
        assert_eq!(
            v.progress(&album.key()),
            Progress::Partial { done: 0, of: 2 }
        );
        assert_eq!(ids(v.queue()), ["a", "b"]);
        v.record(file("a"));
        assert_eq!(
            v.progress(&album.key()),
            Progress::Partial { done: 1, of: 2 }
        );
        v.record(file("b"));
        assert_eq!(v.progress(&album.key()), Progress::Whole);
        assert!(v.is_loaded("a"));
        assert_eq!(v.used(), 2000);
        assert_eq!(v.progress("album:gibtsnicht"), Progress::NotLoaded);
    }

    /// A track in an album and a playlist: the file stays until none needs it.
    #[test]
    fn removing_leaves_shared_files() {
        let mut v = Directory::new();
        let album = CollectionRef::new(CollectionKind::Album, "al1", "");
        let list = CollectionRef::new(CollectionKind::Playlist, "p1", "");
        v.add_collection(album.clone(), vec![track("a"), track("b")], 1);
        v.add_collection(list.clone(), vec![track("b"), track("c")], 2);
        assert_eq!(ids(v.queue()), ["a", "b", "c"]);
        for id in ["a", "b", "c"] {
            v.record(file(id));
        }
        let free = v.remove(&album.key());
        assert_eq!(
            free.iter().map(|f| f.track.id.as_str()).collect::<Vec<_>>(),
            ["a"]
        );
        assert!(v.is_loaded("b"));
        assert_eq!(v.progress(&list.key()), Progress::Whole);
        assert!(v.remove("album:weg").is_empty());
    }

    #[test]
    fn a_missing_file_goes_back_into_the_queue() {
        let mut v = Directory::new();
        let album = CollectionRef::new(CollectionKind::Album, "al1", "");
        v.add_collection(album.clone(), vec![track("a"), track("b")], 0);
        v.record(file("a"));
        v.record(file("b"));
        v.forget("a");
        assert_eq!(
            v.progress(&album.key()),
            Progress::Partial { done: 1, of: 2 }
        );
        assert_eq!(ids(v.queue()), ["a"]);
    }

    #[test]
    fn orphans_and_clearing() {
        let mut v = Directory::new();
        v.record(file("x"));
        let orphans = v.remove_orphans();
        assert_eq!(orphans.len(), 1);
        assert_eq!(orphans[0].track.id, "x");
        v.add_collection(
            CollectionRef::new(CollectionKind::Album, "a", ""),
            vec![track("y")],
            0,
        );
        v.record(file("y"));
        assert_eq!(v.clear().len(), 1);
        assert_eq!(v.collections().count(), 0);
    }

    // New cases.

    #[test]
    fn adding_again_takes_the_new_list_and_keeps_the_place() {
        let mut v = Directory::new();
        let album = CollectionRef::new(CollectionKind::Album, "al1", "");
        let other = CollectionRef::new(CollectionKind::Playlist, "p1", "");
        v.add_collection(album.clone(), vec![track("a")], 1);
        v.add_collection(other, vec![track("z")], 2);
        v.add_collection(album.clone(), vec![track("a"), track("b")], 9);
        assert_eq!(v.collection(&album.key()).unwrap().created, 1);
        assert_eq!(ids(v.queue()), ["a", "b", "z"]);
    }

    #[test]
    fn a_collection_without_tracks_is_never_whole() {
        let mut v = Directory::new();
        let album = CollectionRef::new(CollectionKind::Album, "al1", "");
        v.add_collection(album.clone(), Vec::new(), 0);
        assert_eq!(
            v.progress(&album.key()),
            Progress::Partial { done: 0, of: 0 }
        );
    }

    #[test]
    fn equal_creation_times_queue_by_key() {
        let mut v = Directory::new();
        v.add_collection(
            CollectionRef::new(CollectionKind::Playlist, "p", ""),
            vec![track("p1")],
            5,
        );
        v.add_collection(
            CollectionRef::new(CollectionKind::Album, "a", ""),
            vec![track("a1")],
            5,
        );
        assert_eq!(ids(v.queue()), ["a1", "p1"]);
    }

    #[test]
    fn collections_of_a_kind_newest_first() {
        let mut v = Directory::new();
        for (i, id) in ["a", "b", "c"].iter().enumerate() {
            v.add_collection(
                CollectionRef::new(CollectionKind::Album, *id, ""),
                vec![track(id)],
                i as i64,
            );
        }
        v.add_collection(
            CollectionRef::new(CollectionKind::Playlist, "p", ""),
            vec![track("p")],
            7,
        );
        let albums: Vec<&str> = v
            .collections_of(CollectionKind::Album)
            .iter()
            .map(|c| c.reference.id.as_str())
            .collect();
        assert_eq!(albums, ["c", "b", "a"]);
    }

    #[test]
    fn a_track_listed_twice_in_a_collection_frees_once() {
        let mut v = Directory::new();
        let list = CollectionRef::new(CollectionKind::Playlist, "p1", "");
        v.add_collection(list.clone(), vec![track("a"), track("a")], 0);
        v.record(file("a"));
        assert_eq!(v.remove(&list.key()).len(), 1);
    }
}
