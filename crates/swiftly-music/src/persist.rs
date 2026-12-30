//! **What survives an app restart** (`Musikmodell`: "Zuletzt gehört", "Nachträge", "Schlange über den
//! Neustart", the chosen library).
//!
//! Small values go through the [`KeyValueStore`] seam of `swiftly-settings` as JSON `Data`; the
//! saved queue is a file written with `swiftly-atomic` (a crash never leaves half a queue). Every
//! stored document has a version: the key says `v1`, and the JSON carries `"version": 1`. A
//! document of another version, or one that cannot be read, counts as absent: the app starts with
//! defaults and the next save writes a clean one. A damaged queue file is moved aside
//! ([`swiftly_atomic::set_aside`]), not deleted.
//!
//! Everything is **per account** ([`AccountKey::storage_name`], the same name the old app used for
//! its folders and keys).
//!
//! | what | where | limit |
//! |---|---|---|
//! | recently heard | key `musik.v1.recent.<account>` | [`RecentlyHeard::REMEMBERED`] (40) |
//! | pending listens | key `musik.v1.pending.<account>` | [`PendingList::AT_MOST`] (500) |
//! | pending hearts | key `musik.v1.hearts.<account>` | [`HEARTS_AT_MOST`] (1000), one per song, album, artist or playlist |
//! | chosen library | key `musik.v1.library.<account>` | one id or none |
//! | offline directory | key `musik.v1.offline.<account>` | what is downloaded and which collections need it |
//! | saved queue | file `<dir>/<account>/queue.v1.json` | the queue as it is |
//!
//! The save delay of the queue is the host's timer: [`QUEUE_SAVE_DELAY`] after the last change, and
//! at once when the app goes to the background.

use std::io;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use swiftly_queue::item::QueueItem;
use swiftly_queue::loudness::Loudness;
use swiftly_queue::pending::{PendingList, PendingListen};
use swiftly_queue::queue::{Queue, Repeat, SavedQueue};
use swiftly_settings::{KeyValueStore, StoreError, Value};

use crate::ids::AccountKey;
use crate::model::{CollectionRef, UnixMillis};
use crate::offline::Directory;
use crate::offline::store::{decode_directory, decode_legacy, encode_directory};
use crate::source::FavouriteTarget;
use crate::start_rules::RecentlyHeard;

/// The format version of every document this module writes.
pub const VERSION: u32 = 1;

/// A change of the queue is written this long after the last change (three songs in a row are one
/// write).
pub const QUEUE_SAVE_DELAY: Duration = Duration::from_secs(1);

/// Why something could not be saved. Loading never fails: it falls back to defaults.
#[derive(Debug)]
pub enum PersistError {
    /// The key-value store refused.
    Store(StoreError),
    /// The queue file could not be written.
    Io(io::Error),
    /// The value could not be turned into JSON.
    Encode(String),
}

impl std::fmt::Display for PersistError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Store(e) => write!(f, "{e}"),
            Self::Io(e) => write!(f, "queue file: {e}"),
            Self::Encode(e) => write!(f, "encoding: {e}"),
        }
    }
}

impl std::error::Error for PersistError {}

impl From<StoreError> for PersistError {
    fn from(e: StoreError) -> Self {
        Self::Store(e)
    }
}

impl From<io::Error> for PersistError {
    fn from(e: io::Error) -> Self {
        Self::Io(e)
    }
}

// ---------------------------------------------------------------- the documents

#[derive(Serialize, Deserialize)]
struct Envelope<T> {
    version: u32,
    data: T,
}

#[derive(Deserialize)]
struct Head {
    version: u32,
}

pub(crate) fn encode<T: Serialize>(data: &T) -> Vec<u8> {
    // Serialising plain data structures with string keys cannot fail.
    serde_json::to_vec(&Envelope {
        version: VERSION,
        data,
    })
    .unwrap_or_default()
}

pub(crate) fn decode<T: for<'de> Deserialize<'de>>(bytes: &[u8]) -> Option<T> {
    let head: Head = serde_json::from_slice(bytes).ok()?;
    if head.version != VERSION {
        return None;
    }
    serde_json::from_slice::<Envelope<T>>(bytes)
        .ok()
        .map(|e| e.data)
}

/// "Recently heard" as stored.
pub fn encode_recent(list: &[CollectionRef]) -> Vec<u8> {
    encode(&list)
}

/// "Recently heard" from stored bytes. One unreadable entry does not lose the others, and what does
/// not belong (singles, EPs, audiobooks) falls out, like in the old app.
pub fn decode_recent(bytes: &[u8]) -> Vec<CollectionRef> {
    let Some(values) = decode::<Vec<serde_json::Value>>(bytes) else {
        return Vec::new();
    };
    let list: Vec<CollectionRef> = values
        .into_iter()
        .filter_map(|v| serde_json::from_value(v).ok())
        .collect();
    let mut list = RecentlyHeard::cleaned(&list, |_| None);
    list.truncate(RecentlyHeard::REMEMBERED);
    list
}

#[derive(Serialize, Deserialize)]
struct StoredListen {
    track_id: String,
    #[serde(default)]
    title: String,
    time: f64,
}

/// Pending listens as stored.
pub fn encode_pending(list: &PendingList) -> Vec<u8> {
    let stored: Vec<StoredListen> = list
        .entries()
        .iter()
        .filter(|l| l.time.is_finite())
        .map(|l| StoredListen {
            track_id: l.track_id.clone(),
            title: l.title.clone(),
            time: l.time,
        })
        .collect();
    encode(&stored)
}

/// Pending listens from stored bytes (the list sorts and limits itself again).
pub fn decode_pending(bytes: &[u8]) -> PendingList {
    let mut list = PendingList::new();
    let Some(values) = decode::<Vec<serde_json::Value>>(bytes) else {
        return list;
    };
    for value in values {
        if let Ok(l) = serde_json::from_value::<StoredListen>(value) {
            list.remember(PendingListen {
                track_id: l.track_id,
                title: l.title,
                time: l.time,
            });
        }
    }
    list
}

/// Nobody keeps more hearts that wait for the server; the oldest falls out.
pub const HEARTS_AT_MOST: usize = 1000;

#[derive(Serialize, Deserialize)]
struct StoredHeart {
    kind: String,
    id: String,
    on: bool,
}

fn encode_hearts(list: &[(FavouriteTarget, bool)]) -> Vec<u8> {
    let stored: Vec<StoredHeart> = list
        .iter()
        .map(|(target, on)| {
            let (kind, id) = match target {
                FavouriteTarget::Track(id) => ("track", id),
                FavouriteTarget::Album(id) => ("album", id),
                FavouriteTarget::Artist(id) => ("artist", id),
                FavouriteTarget::Playlist(id) => ("playlist", id),
            };
            StoredHeart {
                kind: kind.to_owned(),
                id: id.clone(),
                on: *on,
            }
        })
        .collect();
    encode(&stored)
}

fn decode_hearts(bytes: &[u8]) -> Vec<(FavouriteTarget, bool)> {
    decode::<Vec<serde_json::Value>>(bytes)
        .unwrap_or_default()
        .into_iter()
        .filter_map(|v| serde_json::from_value::<StoredHeart>(v).ok())
        .filter_map(|h| {
            let target = match h.kind.as_str() {
                "track" => FavouriteTarget::Track(h.id),
                "album" => FavouriteTarget::Album(h.id),
                "artist" => FavouriteTarget::Artist(h.id),
                "playlist" => FavouriteTarget::Playlist(h.id),
                _ => return None,
            };
            Some((target, h.on))
        })
        .collect()
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "lowercase")]
enum StoredRepeat {
    Off,
    All,
    One,
}

impl From<Repeat> for StoredRepeat {
    fn from(r: Repeat) -> Self {
        match r {
            Repeat::Off => Self::Off,
            Repeat::All => Self::All,
            Repeat::One => Self::One,
        }
    }
}

impl From<StoredRepeat> for Repeat {
    fn from(r: StoredRepeat) -> Self {
        match r {
            StoredRepeat::Off => Self::Off,
            StoredRepeat::All => Self::All,
            StoredRepeat::One => Self::One,
        }
    }
}

#[derive(Serialize, Deserialize, Default)]
struct StoredGain {
    #[serde(default)]
    track: Option<f64>,
    #[serde(default)]
    album: Option<f64>,
    #[serde(default)]
    track_peak: Option<f64>,
    #[serde(default)]
    album_peak: Option<f64>,
}

fn yes() -> bool {
    true
}

#[derive(Serialize, Deserialize)]
struct StoredItem {
    id: String,
    source: String,
    #[serde(default)]
    duration: Option<f64>,
    #[serde(default = "yes")]
    playable: bool,
    #[serde(default)]
    album_id: Option<String>,
    #[serde(default)]
    audiobook: bool,
    #[serde(default)]
    gain: Option<StoredGain>,
    #[serde(default)]
    by_itself: bool,
}

#[derive(Serialize, Deserialize)]
struct StoredQueue {
    /// The songs in play order.
    items: Vec<StoredItem>,
    /// The running one.
    current: Option<usize>,
    shuffled: bool,
    repeat: StoredRepeat,
    position_secs: f64,
    #[serde(default)]
    origin: Option<String>,
    /// The order before shuffling, as indices into `items`. Absent in older saves: then the
    /// play order stands for it.
    #[serde(default)]
    unshuffled: Option<Vec<usize>>,
    time: f64,
}

fn finite(value: f64) -> f64 {
    if value.is_finite() { value } else { 0.0 }
}

fn finite_opt(value: Option<f64>) -> Option<f64> {
    value.filter(|v| v.is_finite())
}

/// The saved queue as stored: the songs in play order, the running one, shuffle, repeat, the
/// position, where it came from and when, and the order before shuffling (so "shuffle off" after a
/// restart goes back to the album order; a save without it keeps the current order).
pub fn encode_queue(saved: &SavedQueue) -> Vec<u8> {
    let items = saved
        .queue
        .entries()
        .iter()
        .map(|e| StoredItem {
            id: e.item.id.clone(),
            source: e.item.source.clone(),
            duration: finite_opt(e.item.duration),
            playable: e.item.playable,
            album_id: e.item.album_id.clone(),
            audiobook: e.item.audiobook,
            gain: e.item.gain.as_ref().map(|g| StoredGain {
                track: finite_opt(g.track),
                album: finite_opt(g.album),
                track_peak: finite_opt(g.track_peak),
                album_peak: finite_opt(g.album_peak),
            }),
            by_itself: e.by_itself,
        })
        .collect();
    encode(&StoredQueue {
        items,
        current: saved.queue.position(),
        shuffled: saved.queue.is_shuffled(),
        repeat: saved.queue.repeat().into(),
        position_secs: finite(saved.position_secs),
        origin: saved.origin.clone(),
        unshuffled: Some(saved.queue.unshuffled_order()),
        time: finite(saved.time),
    })
}

/// The saved queue from stored bytes; `None` when it is absent, of another version or unreadable.
pub fn decode_queue(bytes: &[u8]) -> Option<SavedQueue> {
    let stored: StoredQueue = decode(bytes)?;
    let by_itself: Vec<usize> = (0..stored.items.len())
        .filter(|i| stored.items[*i].by_itself)
        .collect();
    let items: Vec<QueueItem> = stored
        .items
        .into_iter()
        .map(|i| {
            let mut item = QueueItem::new(i.source, i.id);
            item.duration = i.duration;
            item.playable = i.playable;
            item.album_id = i.album_id;
            item.audiobook = i.audiobook;
            item.gain = i.gain.map(|g| Loudness {
                track: g.track,
                album: g.album,
                track_peak: g.track_peak,
                album_peak: g.album_peak,
            });
            item
        })
        .collect();
    let mut queue = Queue::restore(
        &items,
        stored.unshuffled.as_deref().unwrap_or(&[]),
        stored.current,
        stored.shuffled,
        stored.repeat.into(),
    );
    queue.mark_by_itself(by_itself);
    Some(SavedQueue {
        queue,
        position_secs: stored.position_secs,
        origin: stored.origin,
        time: stored.time,
    })
}

// ---------------------------------------------------------------- the store of one account

/// Serialises read-modify-write of the pending list: the player's pump (a listen that could not be
/// sent) and the outbox (a flush that marks one as sent) both change it from different threads.
static PENDING_LOCK: Mutex<()> = Mutex::new(());

/// Everything one account keeps over a restart.
pub struct AccountStore {
    store: Arc<dyn KeyValueStore>,
    dir: PathBuf,
    name: String,
    /// The decoded offline directory with the write generation it was read at.
    offline: Mutex<Option<(u64, Arc<Directory>)>>,
}

/// Write generation of each offline directory, by backing store and storage key: a save bumps only its own account in
/// its own store, so a cached directory of an older generation is read again and every other one keeps its cache. One
/// global counter made every account decode its directory again after any save (and broke the "decoded once" test
/// whenever another test saved at the same time).
static OFFLINE_GEN: std::sync::LazyLock<Mutex<std::collections::HashMap<String, u64>>> =
    std::sync::LazyLock::new(|| Mutex::new(std::collections::HashMap::new()));

fn offline_generation(key: &str, bump: bool) -> u64 {
    let mut map = OFFLINE_GEN.lock().unwrap_or_else(PoisonError::into_inner);
    let generation = map.entry(key.to_owned()).or_insert(0);
    if bump {
        *generation += 1;
    }
    *generation
}

impl AccountStore {
    /// `store` holds the small values, `dir` is the folder under which the queue file of each
    /// account lives (`<dir>/<account>/queue.v1.json`).
    pub fn new(
        store: Arc<dyn KeyValueStore>,
        dir: impl Into<PathBuf>,
        account: &AccountKey,
    ) -> Self {
        Self {
            store,
            dir: dir.into(),
            name: account.storage_name(),
            offline: Mutex::new(None),
        }
    }

    /// The generation slot of this account's offline directory: the backing store's address and the key.
    fn offline_slot(&self) -> String {
        format!(
            "{:p}/{}",
            Arc::as_ptr(&self.store).cast::<()>(),
            self.key("offline")
        )
    }

    fn key(&self, what: &str) -> String {
        format!("musik.v{VERSION}.{what}.{}", self.name)
    }

    fn queue_path(&self) -> PathBuf {
        self.dir
            .join(&self.name)
            .join(format!("queue.v{VERSION}.json"))
    }

    fn put(&self, key: &str, bytes: Vec<u8>) -> Result<(), PersistError> {
        Ok(self.store.set(key, Value::Data(bytes))?)
    }

    // -- offline directory

    /// What lies on the device for this account. When nothing is stored yet, `legacy` (the bytes
    /// of the Swift app's `verzeichnis.json` in the account folder) is imported; the next
    /// [`save_offline`](Self::save_offline) writes the new document.
    pub fn load_offline(&self, legacy: Option<&[u8]>) -> Directory {
        match self.store.get_data(&self.key("offline")) {
            Some(bytes) => decode_directory(&bytes),
            None => legacy.and_then(decode_legacy).unwrap_or_default(),
        }
    }

    /// Stores the directory.
    ///
    /// # Errors
    /// When the store refuses.
    pub fn save_offline(&self, directory: &Directory) -> Result<(), PersistError> {
        let saved = self.put(&self.key("offline"), encode_directory(directory));
        offline_generation(&self.offline_slot(), true);
        saved
    }

    /// The directory, decoded once and kept until the next `save_offline`: a lookup per song that
    /// starts costs a hash probe, not the decoding of every entry.
    pub fn offline_cached(&self) -> Arc<Directory> {
        let generation = offline_generation(&self.offline_slot(), false);
        let mut slot = self.offline.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((g, d)) = slot.as_ref()
            && *g == generation
        {
            return Arc::clone(d);
        }
        let fresh = Arc::new(self.load_offline(None));
        *slot = Some((generation, Arc::clone(&fresh)));
        fresh
    }

    // -- recently heard

    /// The remembered "recently heard" list, newest first; empty when nothing is stored.
    pub fn load_recent(&self) -> Vec<CollectionRef> {
        self.store
            .get_data(&self.key("recent"))
            .map(|b| decode_recent(&b))
            .unwrap_or_default()
    }

    /// Stores the list.
    ///
    /// # Errors
    /// When the store refuses.
    pub fn save_recent(&self, list: &[CollectionRef]) -> Result<(), PersistError> {
        self.put(&self.key("recent"), encode_recent(list))
    }

    /// Remembers a collection that was just played: stamps `now`, puts it first (see
    /// [`RecentlyHeard::remember`]), saves, and returns the new list. A save error does not lose
    /// the in-memory list. The reserved sets of the downloads (the songs loaded one by one) are no
    /// album or playlist of the server and stay out.
    pub fn remember_recent(&self, mut new: CollectionRef, now: UnixMillis) -> Vec<CollectionRef> {
        if crate::offline::is_reserved(&new.key()) {
            return self.load_recent();
        }
        new.time = Some(now);
        let known = self.load_recent();
        // A play that knows only the name keeps the picture and the artists of an earlier one.
        if let Some(old) = known.iter().find(|r| r.key() == new.key()) {
            if new.image.is_none() {
                new.image.clone_from(&old.image);
            }
            if new.artists.is_empty() {
                new.artists.clone_from(&old.artists);
            }
        }
        let list = RecentlyHeard::remember(new, &known);
        let _ = self.save_recent(&list);
        list
    }

    /// Gives entries of the list the picture and the artists the server has for them now, by
    /// [`CollectionRef::key`]; the order and the times stay. Returns whether anything changed.
    pub fn refresh_recent(&self, now: &[CollectionRef]) -> bool {
        let mut list = self.load_recent();
        let mut changed = false;
        for entry in &mut list {
            let key = entry.key();
            if let Some(fresh) = now.iter().find(|r| r.key() == key)
                && (entry.image != fresh.image || entry.artists != fresh.artists)
            {
                entry.image.clone_from(&fresh.image);
                entry.artists.clone_from(&fresh.artists);
                changed = true;
            }
        }
        changed && self.save_recent(&list).is_ok()
    }

    // -- pending listens

    /// The listens that could not be sent yet.
    pub fn load_pending(&self) -> PendingList {
        self.store
            .get_data(&self.key("pending"))
            .map(|b| decode_pending(&b))
            .unwrap_or_default()
    }

    /// Stores the list.
    ///
    /// # Errors
    /// When the store refuses.
    pub fn save_pending(&self, list: &PendingList) -> Result<(), PersistError> {
        self.put(&self.key("pending"), encode_pending(list))
    }

    /// Remembers one more listen, saves, returns the list.
    pub fn remember_pending(&self, listen: PendingListen) -> PendingList {
        let _guard = PENDING_LOCK.lock().unwrap_or_else(PoisonError::into_inner);
        let mut list = self.load_pending();
        list.remember(listen);
        let _ = self.save_pending(&list);
        list
    }

    /// Throws the whole list away: nothing of it is sent any more.
    pub fn forget_pending(&self) {
        let _guard = PENDING_LOCK.lock().unwrap_or_else(PoisonError::into_inner);
        if !self.load_pending().is_empty() {
            let _ = self.save_pending(&PendingList::default());
        }
    }

    /// One listen was sent: removes it, saves, returns the list.
    pub fn pending_done(&self, listen: &PendingListen) -> PendingList {
        let _guard = PENDING_LOCK.lock().unwrap_or_else(PoisonError::into_inner);
        let mut list = self.load_pending();
        list.done(listen);
        let _ = self.save_pending(&list);
        list
    }

    // -- pending hearts

    /// The hearts the server has not heard of yet, oldest first; one per target.
    pub fn load_hearts(&self) -> Vec<(FavouriteTarget, bool)> {
        self.store
            .get_data(&self.key("hearts"))
            .map(|b| decode_hearts(&b))
            .unwrap_or_default()
    }

    /// Keeps a heart for later. The newest choice for a target is the only one.
    pub fn remember_heart(&self, target: &FavouriteTarget, on: bool) {
        let _guard = PENDING_LOCK.lock().unwrap_or_else(PoisonError::into_inner);
        let mut list = self.load_hearts();
        list.retain(|(t, _)| t != target);
        list.push((target.clone(), on));
        if list.len() > HEARTS_AT_MOST {
            list.drain(..list.len() - HEARTS_AT_MOST);
        }
        let _ = self.put(&self.key("hearts"), encode_hearts(&list));
    }

    /// The server knows about the heart of `target`. With `sent`, only when that is still the kept choice: a newer one
    /// waits for its own turn.
    pub fn heart_done(&self, target: &FavouriteTarget, sent: Option<bool>) {
        let _guard = PENDING_LOCK.lock().unwrap_or_else(PoisonError::into_inner);
        let mut list = self.load_hearts();
        let before = list.len();
        list.retain(|(t, on)| t != target || sent.is_some_and(|s| s != *on));
        if list.len() != before {
            let _ = self.put(&self.key("hearts"), encode_hearts(&list));
        }
    }

    // -- the chosen library

    /// The chosen library; `None` for all.
    pub fn load_library(&self) -> Option<String> {
        self.store
            .get_data(&self.key("library"))
            .and_then(|b| decode::<Option<String>>(&b))
            .flatten()
    }

    /// Stores the choice (`None` for all libraries).
    ///
    /// # Errors
    /// When the store refuses.
    pub fn save_library(&self, library: Option<&str>) -> Result<(), PersistError> {
        self.put(&self.key("library"), encode(&library))
    }

    // -- the saved queue

    /// The saved queue, if there is one worth restoring (a running song). A file that cannot be
    /// read is moved aside.
    pub fn load_queue(&self) -> Option<SavedQueue> {
        let path = self.queue_path();
        let bytes = std::fs::read(&path).ok()?;
        match decode_queue(&bytes) {
            Some(saved) => saved.is_restorable().then_some(saved),
            None => {
                // Another version stays where it is (a newer app may read it); damage goes aside.
                if serde_json::from_slice::<Head>(&bytes).is_err() {
                    let _ = swiftly_atomic::set_aside(&path);
                }
                None
            }
        }
    }

    /// Writes the queue atomically.
    ///
    /// # Errors
    /// When the file cannot be written; the old file is then untouched.
    pub fn save_queue(&self, saved: &SavedQueue) -> Result<(), PersistError> {
        Ok(swiftly_atomic::write(
            &self.queue_path(),
            &encode_queue(saved),
        )?)
    }

    /// Removes the saved queue (nothing is playing and nothing waits).
    pub fn clear_queue(&self) {
        let _ = std::fs::remove_file(self.queue_path());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{AlbumKind, CollectionKind, ImageRef};
    use proptest::prelude::*;
    use swiftly_queue::queue::SplitMix64;
    use swiftly_settings::MemoryStore;

    fn account() -> AccountKey {
        AccountKey::new("https://music.example", "u1")
    }

    fn dir(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("swiftly-persist-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    fn account_store(name: &str) -> AccountStore {
        AccountStore::new(Arc::new(MemoryStore::new()), dir(name), &account())
    }

    fn album_ref(id: &str, time: i64) -> CollectionRef {
        CollectionRef {
            time: Some(time),
            ..CollectionRef::new(CollectionKind::Album, id, id)
        }
    }

    // ------------------------------------------------------------ strategies

    fn text() -> impl Strategy<Value = String> {
        "[a-zA-Z0-9 äöü]{0,12}"
    }

    fn ident() -> impl Strategy<Value = String> {
        "[a-z0-9]{1,10}"
    }

    fn collection_ref() -> impl Strategy<Value = CollectionRef> {
        (
            prop_oneof![
                Just(CollectionKind::Album),
                Just(CollectionKind::Artist),
                Just(CollectionKind::Playlist),
                Just(CollectionKind::Audiobook),
            ],
            ident(),
            text(),
            proptest::option::of((ident(), proptest::option::of(ident()), any::<bool>())),
            proptest::option::of(0i64..4_000_000_000_000),
            proptest::option::of(prop_oneof![
                Just(AlbumKind::Album),
                Just(AlbumKind::Ep),
                Just(AlbumKind::Single),
                Just(AlbumKind::Live),
            ]),
        )
            .prop_map(|(kind, id, title, image, time, album_kind)| CollectionRef {
                kind,
                id,
                title,
                image: image.map(|(id, tag, backdrop)| ImageRef { id, tag, backdrop }),
                time,
                album_kind,
                artists: Vec::new(),
            })
    }

    fn pending_listen() -> impl Strategy<Value = PendingListen> {
        (ident(), text(), 0.0f64..2.0e9).prop_map(|(track_id, title, time)| PendingListen {
            track_id,
            title,
            time,
        })
    }

    fn queue_item() -> impl Strategy<Value = QueueItem> {
        (
            ident(),
            ident(),
            proptest::option::of(0.0f64..20_000.0),
            any::<bool>(),
            proptest::option::of(ident()),
            any::<bool>(),
            proptest::option::of((
                proptest::option::of(-20.0f64..20.0),
                proptest::option::of(-20.0f64..20.0),
                proptest::option::of(0.0f64..1.0),
                proptest::option::of(0.0f64..1.0),
            )),
        )
            .prop_map(
                |(id, source, duration, playable, album_id, audiobook, gain)| {
                    let mut item = QueueItem::new(source, id);
                    item.duration = duration;
                    item.playable = playable;
                    item.album_id = album_id;
                    item.audiobook = audiobook;
                    item.gain = gain.map(|(track, album, track_peak, album_peak)| Loudness {
                        track,
                        album,
                        track_peak,
                        album_peak,
                    });
                    item
                },
            )
    }

    fn repeat() -> impl Strategy<Value = Repeat> {
        prop_oneof![Just(Repeat::Off), Just(Repeat::All), Just(Repeat::One)]
    }

    // ------------------------------------------------------------ round trips

    proptest! {
        #[test]
        fn recent_list_round_trips(refs in proptest::collection::vec(collection_ref(), 0..70)) {
            let mut list: Vec<CollectionRef> = Vec::new();
            for r in refs {
                list = RecentlyHeard::remember(r, &list);
            }
            prop_assert!(list.len() <= RecentlyHeard::REMEMBERED);
            prop_assert_eq!(decode_recent(&encode_recent(&list)), list.clone());
            // Through the store as well.
            let store = account_store("recent-prop");
            store.save_recent(&list).expect("save");
            prop_assert_eq!(store.load_recent(), list);
        }

        #[test]
        fn pending_listens_round_trip(listens in proptest::collection::vec(pending_listen(), 0..600)) {
            let mut list = PendingList::new();
            for l in listens {
                list.remember(l);
            }
            prop_assert!(list.entries().len() <= PendingList::AT_MOST);
            prop_assert_eq!(decode_pending(&encode_pending(&list)), list);
        }

        #[test]
        fn saved_queue_round_trips(
            items in proptest::collection::vec(queue_item(), 0..30),
            current in proptest::option::of(0usize..40),
            shuffled in any::<bool>(),
            repeat in repeat(),
            position_secs in 0.0f64..20_000.0,
            origin in proptest::option::of(ident()),
            time in 0.0f64..4.0e9,
        ) {
            let mut queue = Queue::new();
            queue.mirror(&items, current, shuffled, repeat);
            let saved = SavedQueue { queue, position_secs, origin, time };
            let back = decode_queue(&encode_queue(&saved)).expect("decodes");
            prop_assert_eq!(back, saved);
        }

        #[test]
        fn a_shuffled_queue_unshuffles_to_the_original_after_save_and_load(
            count in 1usize..40,
            start in proptest::option::of(0usize..50),
            seed in any::<u64>(),
            steps in 0usize..6,
        ) {
            let items: Vec<QueueItem> = (0..count)
                .map(|i| QueueItem::new("s", format!("t{i}")))
                .collect();
            let mut rng = SplitMix64::new(seed);
            let mut queue = Queue::new();
            queue.set(&items, start, true, &mut rng);
            for _ in 0..steps {
                queue.advance();
            }
            let saved = SavedQueue { queue, position_secs: 1.0, origin: None, time: 2.0 };
            let mut back = decode_queue(&encode_queue(&saved)).expect("decodes").queue;
            let ids = |q: &Queue| -> Vec<String> {
                q.entries().iter().map(|e| e.item.id.clone()).collect()
            };
            prop_assert_eq!(ids(&back), ids(&saved.queue));
            prop_assert_eq!(back.position(), saved.queue.position());
            back.set_shuffle(false, &mut rng);
            let original: Vec<String> = items.iter().map(|i| i.id.clone()).collect();
            prop_assert_eq!(ids(&back), original);
        }
    }

    // ------------------------------------------------------------ the store

    #[test]
    fn a_remembered_collection_comes_back_after_a_restart() {
        let shared: Arc<dyn KeyValueStore> = Arc::new(MemoryStore::new());
        let dir = dir("restart");
        let first = AccountStore::new(Arc::clone(&shared), &dir, &account());
        first.remember_recent(album_ref("a", 0), 1_000);
        first.remember_recent(album_ref("b", 0), 2_000);
        let second = AccountStore::new(shared, &dir, &account());
        let ids: Vec<String> = second.load_recent().into_iter().map(|r| r.id).collect();
        assert_eq!(ids, ["b", "a"]);
        assert_eq!(second.load_recent()[0].time, Some(2_000));
    }

    #[test]
    fn recently_heard_keeps_forty_and_drops_what_does_not_belong() {
        let store = account_store("forty");
        for i in 0..50 {
            store.remember_recent(album_ref(&format!("a{i}"), 0), i);
        }
        assert_eq!(store.load_recent().len(), RecentlyHeard::REMEMBERED);
        assert_eq!(store.load_recent()[0].id, "a49");
        // A single and an audiobook are no "recently heard", also when stored by an older build.
        let mut single = album_ref("s", 5);
        single.album_kind = Some(AlbumKind::Single);
        let book = CollectionRef::new(CollectionKind::Audiobook, "book", "Book");
        let bytes = encode_recent(&[single, book, album_ref("ok", 6)]);
        let ids: Vec<String> = decode_recent(&bytes).into_iter().map(|r| r.id).collect();
        assert_eq!(ids, ["ok"]);
    }

    #[test]
    fn one_unreadable_entry_does_not_lose_the_list() {
        let bytes = br#"{"version":1,"data":[{"kind":"album","id":"a","title":"A"},{"kind":42},{"kind":"artist","id":"k"}]}"#;
        let ids: Vec<String> = decode_recent(bytes).into_iter().map(|r| r.id).collect();
        assert_eq!(ids, ["a", "k"]);
    }

    #[test]
    fn an_old_save_without_the_unshuffled_order_still_loads() {
        let bytes = br#"{"version":1,"data":{"items":[{"id":"b","source":"s"},{"id":"a","source":"s"}],"current":0,"shuffled":true,"repeat":"off","position_secs":3.0,"time":4.0}}"#;
        let saved = decode_queue(bytes).expect("old v1 save loads");
        let mut queue = saved.queue;
        assert!(queue.is_shuffled());
        queue.set_shuffle(false, &mut SplitMix64::new(1));
        let ids: Vec<&str> = queue.entries().iter().map(|e| e.item.id.as_str()).collect();
        assert_eq!(ids, ["b", "a"]);
    }

    #[test]
    fn another_version_or_garbage_counts_as_absent() {
        assert!(decode_recent(br#"{"version":2,"data":[{"kind":"album","id":"a"}]}"#).is_empty());
        assert!(decode_recent(b"not json").is_empty());
        assert!(decode_pending(br#"{"version":9,"data":[]}"#).is_empty());
        assert!(decode_queue(br#"{"version":2,"data":{}}"#).is_none());
        assert!(decode_queue(b"").is_none());
    }

    #[test]
    fn accounts_do_not_share_anything() {
        let shared: Arc<dyn KeyValueStore> = Arc::new(MemoryStore::new());
        let dir = dir("accounts");
        let one = AccountStore::new(
            Arc::clone(&shared),
            &dir,
            &AccountKey::new("https://a.example", "u1"),
        );
        let two = AccountStore::new(shared, &dir, &AccountKey::new("https://a.example", "u2"));
        one.remember_recent(album_ref("a", 0), 1);
        one.save_library(Some("m1")).expect("save");
        assert!(two.load_recent().is_empty());
        assert_eq!(two.load_library(), None);
        assert_eq!(one.load_library().as_deref(), Some("m1"));
    }

    #[test]
    fn the_reserved_sets_of_the_downloads_are_never_recently_heard() {
        let store = account_store("reserved");
        store.remember_recent(album_ref("a", 0), 1);
        let list = store.remember_recent(crate::offline::songs_reference(), 2);
        assert_eq!(list.len(), 1);
        assert_eq!(store.load_recent().len(), 1);
    }

    #[test]
    fn the_chosen_library_can_be_cleared() {
        let store = account_store("library");
        assert_eq!(store.load_library(), None);
        store.save_library(Some("m2")).expect("save");
        assert_eq!(store.load_library().as_deref(), Some("m2"));
        store.save_library(None).expect("save");
        assert_eq!(store.load_library(), None);
    }

    #[test]
    fn a_lookup_in_a_big_offline_directory_costs_no_decoding() {
        use crate::offline::{Directory, StoredFile};
        use crate::source::PlayKind;
        let files: Vec<StoredFile> = (0..20_000)
            .map(|i| StoredFile {
                track: crate::model::Track::new(format!("t{i}"), format!("Song {i}")),
                path: format!("a/{i}.flac"),
                size: 1000,
                kind: PlayKind::Direct,
                mime: None,
                loaded_at: Default::default(),
            })
            .collect();
        let store = account_store("offline-big");
        store
            .save_offline(&Directory::from_parts(files, Vec::new()))
            .expect("save");
        let first = store.offline_cached();
        assert!(first.is_loaded("t19999"));
        let began = std::time::Instant::now();
        for i in 0..1000 {
            assert!(!store.offline_cached().is_loaded(&format!("x{i}")));
        }
        let per = began.elapsed() / 1000;
        assert!(per < Duration::from_millis(1), "{per:?} per resolve");
        assert!(Arc::ptr_eq(&first, &store.offline_cached()), "decoded once");
        // A save is seen at once.
        store.save_offline(&Directory::new()).expect("save");
        assert!(!store.offline_cached().is_loaded("t19999"));
    }

    #[test]
    fn the_offline_directory_survives_a_restart_and_the_old_file_is_imported_once() {
        let store = account_store("offline");
        assert_eq!(store.load_offline(None), Directory::new());
        // First start after the switch: the Swift app's file is read.
        let legacy = br#"{"dateien":{"a":{"lied":{"id":"a","titel":"Auffahrt"},"pfad":"a.flac"}},
            "sammlungen":{"album:al1":{"verweis":{"art":"album","kennung":"al1","titel":"Nachtfahrt"},
            "lieder":[{"id":"a","titel":"Auffahrt"}]}}}"#;
        let imported = store.load_offline(Some(legacy));
        assert!(imported.is_loaded("a"));
        assert!(imported.collection("album:al1").is_some());
        store.save_offline(&imported).expect("save");
        // Once saved, the new document counts and the old file is not read any more.
        assert_eq!(store.load_offline(Some(b"{}")), imported);
        // Accounts do not share it.
        let other = AccountStore::new(
            Arc::new(MemoryStore::new()),
            dir("offline-other"),
            &AccountKey::new("https://music.example", "u2"),
        );
        assert_eq!(other.load_offline(None), Directory::new());
    }

    #[test]
    fn pending_listens_survive_and_are_sent_once() {
        let shared: Arc<dyn KeyValueStore> = Arc::new(MemoryStore::new());
        let dir = dir("pending");
        let first = AccountStore::new(Arc::clone(&shared), &dir, &account());
        let late = PendingListen {
            track_id: "b".into(),
            title: "B".into(),
            time: 200.0,
        };
        let early = PendingListen {
            track_id: "a".into(),
            title: "A".into(),
            time: 100.0,
        };
        first.remember_pending(late.clone());
        first.remember_pending(early.clone());
        first.remember_pending(late.clone());
        let second = AccountStore::new(shared, &dir, &account());
        assert_eq!(
            second.load_pending().entries(),
            [early.clone(), late.clone()]
        );
        second.pending_done(&early);
        assert_eq!(second.load_pending().entries(), [late]);
    }

    #[test]
    fn pending_listens_changed_from_several_threads_are_not_lost() {
        let shared: Arc<dyn KeyValueStore> = Arc::new(MemoryStore::new());
        let dir = dir("pending-threads");
        let threads: Vec<_> = (0..4)
            .map(|t| {
                let store = AccountStore::new(Arc::clone(&shared), &dir, &account());
                std::thread::spawn(move || {
                    for i in 0..40 {
                        store.remember_pending(PendingListen {
                            track_id: format!("t{t}-{i}"),
                            title: String::new(),
                            time: f64::from(t * 100 + i),
                        });
                    }
                })
            })
            .collect();
        for thread in threads {
            thread.join().expect("thread");
        }
        let store = AccountStore::new(shared, &dir, &account());
        assert_eq!(store.load_pending().entries().len(), 160);
    }

    fn song(id: &str) -> QueueItem {
        QueueItem::new("s", id).with_duration(200.0)
    }

    #[test]
    fn the_queue_waits_at_the_same_place_after_a_restart() {
        let store = account_store("queue");
        let mut queue = Queue::new();
        let items: Vec<QueueItem> = ["a", "b", "c", "d"].iter().map(|i| song(i)).collect();
        queue.set(&items, Some(1), true, &mut SplitMix64::new(7));
        queue.set_repeat(Repeat::All);
        queue.add_by_itself(&[song("e")]);
        let saved = SavedQueue {
            queue,
            position_secs: 61.5,
            origin: Some("album:x".into()),
            time: 1_000.0,
        };
        store.save_queue(&saved).expect("save");
        let back = store.load_queue().expect("restorable");
        let ids = |q: &Queue| {
            q.entries()
                .iter()
                .map(|e| e.item.id.clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(ids(&back.queue), ids(&saved.queue));
        let by_itself: Vec<bool> = back.queue.entries().iter().map(|e| e.by_itself).collect();
        assert_eq!(by_itself, [false, false, false, false, true]);
        assert_eq!(back.queue.position(), saved.queue.position());
        assert!(back.queue.is_shuffled());
        assert_eq!(back.queue.repeat(), Repeat::All);
        assert_eq!(back.position_secs, 61.5);
        assert_eq!(back.origin.as_deref(), Some("album:x"));
        // Clearing removes it.
        store.clear_queue();
        assert!(store.load_queue().is_none());
    }

    #[test]
    fn a_song_added_after_a_restart_still_comes_before_the_ones_nobody_chose() {
        let mut queue = Queue::new();
        queue.set(
            &[song("a"), song("b")],
            Some(0),
            false,
            &mut SplitMix64::new(7),
        );
        queue.add_by_itself(&[song("x"), song("y")]);
        let bytes = encode_queue(&SavedQueue {
            queue,
            position_secs: 3.0,
            origin: None,
            time: 1_000.0,
        });
        let after = |bytes: &[u8]| {
            let mut queue = decode_queue(bytes).expect("queue").queue;
            queue.add_to_end(&[song("c")]);
            queue
                .entries()
                .iter()
                .map(|e| e.item.id.clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(after(&bytes), ["a", "b", "c", "x", "y"]);
        // A save from before the mark does not tell them apart: behind all, as it was then.
        let text = String::from_utf8(bytes).expect("text");
        let old = text
            .replace(",\"by_itself\":true", "")
            .replace(",\"by_itself\":false", "");
        assert!(!old.contains("by_itself"), "{old}");
        assert_eq!(after(old.as_bytes()), ["a", "b", "x", "y", "c"]);
    }

    #[test]
    fn an_empty_queue_is_not_worth_restoring() {
        let store = account_store("queue-empty");
        let saved = SavedQueue {
            queue: Queue::new(),
            position_secs: 0.0,
            origin: None,
            time: 0.0,
        };
        store.save_queue(&saved).expect("save");
        assert!(store.load_queue().is_none());
    }

    #[test]
    fn a_damaged_queue_file_is_moved_aside_not_lost() {
        let store = account_store("queue-broken");
        let path = store.queue_path();
        std::fs::create_dir_all(path.parent().expect("parent")).expect("dir");
        std::fs::write(&path, b"{ half a file").expect("write");
        assert!(store.load_queue().is_none());
        assert!(
            !path.exists(),
            "the damaged file must not block the next save"
        );
        let kept = std::fs::read_dir(path.parent().expect("parent"))
            .expect("dir")
            .filter_map(Result::ok)
            .any(|e| e.file_name().to_string_lossy().contains("broken"));
        assert!(kept, "the damaged content stays for support");
    }

    #[test]
    fn a_queue_of_a_newer_version_is_left_alone() {
        let store = account_store("queue-newer");
        let path = store.queue_path();
        std::fs::create_dir_all(path.parent().expect("parent")).expect("dir");
        std::fs::write(&path, br#"{"version":2,"data":{"x":1}}"#).expect("write");
        assert!(store.load_queue().is_none());
        assert!(path.exists());
    }

    #[test]
    fn non_finite_numbers_do_not_make_the_queue_unreadable() {
        let mut queue = Queue::new();
        queue.mirror(&[song("a")], Some(0), false, Repeat::Off);
        let saved = SavedQueue {
            queue,
            position_secs: f64::NAN,
            origin: None,
            time: f64::INFINITY,
        };
        let back = decode_queue(&encode_queue(&saved)).expect("decodes");
        assert_eq!(back.position_secs, 0.0);
    }
}
