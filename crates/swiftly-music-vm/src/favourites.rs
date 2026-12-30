//! **One favourite store for every screen.** A heart on a track is flipped by the album page, the
//! player, a playlist, an artist page or a search; they all go through [`MusicCore::toggle_track_heart`]
//! (or the in-flight bookkeeping behind it), so

//! * a heart with a request in flight ignores a second tap on ANY screen, so the answers cannot
//!   arrive out of order;
//! * every screen that lists the track flips at once (the announcement of
//!   [`MusicCore::announce_heart`]) and flips back, with a notice on the tapping screen, when the
//!   server refuses;
//! * a list that loads while a request is in flight shows the heart the user just chose
//!   ([`MusicCore::heart_overlay`]);
//! * a heart set while the server is out of reach stays: it is kept with its account and sent once when the server is
//!   there again ([`MusicCore::send_heart`], [`MusicCore::flush_hearts`]). The newest choice wins.
//!
//! The hearts of albums, artists and playlists go the same way ([`MusicCore::begin_collection_heart`],
//! [`MusicCore::set_heart_remote`]). They stand on cards all over the app, so the store also remembers
//! when each was chosen: an answer of the server that was asked for before does not take it back
//! ([`MusicCore::hearts_since`]).

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use swiftly_music::list_state::is_connectivity;
use swiftly_music::model::{Album, Playlist, Track};
use swiftly_music::source::{FavouriteTarget, LoginStatus};
use swiftly_music::{MusicError, MusicSource};
use swiftly_net::HttpTransport;

use crate::core::MusicCore;

/// The hearts whose request is in flight, by track id, with the value that was asked for.
#[derive(Default)]
pub(crate) struct FavouriteStore {
    in_flight: Mutex<HashMap<String, bool>>,
    collections: Mutex<Chosen>,
    /// The kept hearts are on their way to the server.
    flushing: AtomicBool,
}

/// The hearts of albums, artists and playlists chosen since the account became active.
#[derive(Default)]
struct Chosen {
    /// Moves with every choice and every answer to one.
    moment: u64,
    hearts: HashMap<FavouriteTarget, Choice>,
}

struct Choice {
    on: bool,
    /// [`Chosen::moment`] of its last change.
    at: u64,
    in_flight: bool,
}

/// The hearts of albums and playlists that are newer than an answer of the server.
pub(crate) struct NewerHearts(HashMap<FavouriteTarget, bool>);

impl NewerHearts {
    /// The heart of `target`, where the answer says `server`.
    pub(crate) fn of(&self, target: &FavouriteTarget, server: bool) -> bool {
        self.0.get(target).copied().unwrap_or(server)
    }

    /// Puts them onto the albums of an answer.
    pub(crate) fn onto_albums(&self, albums: &mut [Album]) {
        if self.0.is_empty() {
            return;
        }
        for album in albums {
            album.favourite = self.of(&FavouriteTarget::Album(album.id.clone()), album.favourite);
        }
    }

    /// Puts them onto the playlists of an answer.
    pub(crate) fn onto_playlists(&self, playlists: &mut [Playlist]) {
        if self.0.is_empty() {
            return;
        }
        for list in playlists {
            list.favourite = self.of(&FavouriteTarget::Playlist(list.id.clone()), list.favourite);
        }
    }
}

/// Flips the heart of the album `target` names; whether one was there and changed.
pub(crate) fn flip_album(albums: &mut [Album], target: &FavouriteTarget, on: bool) -> bool {
    let FavouriteTarget::Album(id) = target else {
        return false;
    };
    let mut changed = false;
    for album in albums {
        if &album.id == id && album.favourite != on {
            album.favourite = on;
            changed = true;
        }
    }
    changed
}

/// Whether the heart may go through later: the server is not reachable, has trouble of its own, or wants a new sign-in.
fn may_go_later(error: &MusicError) -> bool {
    let trouble = match error {
        MusicError::Http { status }
        | MusicError::Net(swiftly_net::ErrorKind::Http { status, .. }) => *status >= 500,
        MusicError::NotSignedIn => true,
        _ => false,
    };
    trouble || is_connectivity(error) || LoginStatus::from_error(error) == LoginStatus::Invalid
}

impl FavouriteStore {
    fn map(&self) -> std::sync::MutexGuard<'_, HashMap<String, bool>> {
        self.in_flight
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// Marks the request of `id` as running; `false` when one already runs (the tap is ignored).
    pub(crate) fn begin(&self, id: &str, on: bool) -> bool {
        let mut map = self.map();
        if map.contains_key(id) {
            return false;
        }
        map.insert(id.to_owned(), on);
        true
    }

    /// The request of `id` is over.
    pub(crate) fn finish(&self, id: &str) {
        self.map().remove(id);
    }

    /// Forgets everything (another account became active).
    pub(crate) fn clear(&self) {
        self.map().clear();
        self.chosen().hearts.clear();
    }

    fn chosen(&self) -> std::sync::MutexGuard<'_, Chosen> {
        self.collections
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    fn begin_collection(&self, target: &FavouriteTarget, on: bool) -> bool {
        let mut chosen = self.chosen();
        if chosen.hearts.get(target).is_some_and(|c| c.in_flight) {
            return false;
        }
        chosen.moment += 1;
        let choice = Choice {
            on,
            at: chosen.moment,
            in_flight: true,
        };
        chosen.hearts.insert(target.clone(), choice);
        true
    }

    fn finish_collection(&self, target: &FavouriteTarget, on: bool) -> bool {
        let mut chosen = self.chosen();
        chosen.moment += 1;
        let at = chosen.moment;
        let Some(choice) = chosen.hearts.get_mut(target) else {
            return false;
        };
        *choice = Choice {
            on,
            at,
            in_flight: false,
        };
        true
    }

    /// The choices an answer asked for at `since` may not know.
    fn chosen_since(&self, since: u64) -> Vec<(FavouriteTarget, bool)> {
        self.chosen()
            .hearts
            .iter()
            .filter(|(_, choice)| choice.in_flight || choice.at > since)
            .map(|(target, choice)| (target.clone(), choice.on))
            .collect()
    }

    /// Puts the hearts being flipped onto freshly loaded tracks.
    pub(crate) fn overlay(&self, tracks: &mut [Track]) {
        let map = self.map();
        if map.is_empty() {
            return;
        }
        for track in tracks {
            if let Some(on) = map.get(&track.id) {
                track.favourite = *on;
            }
        }
    }
}

impl<T: HttpTransport + 'static> MusicCore<T> {
    /// Marks a track's heart request as running (see [`FavouriteStore`]); `false` = ignore the tap.
    pub(crate) fn begin_heart(&self, id: &str, on: bool) -> bool {
        self.inner().favourites.begin(id, on)
    }

    /// The request of a track's heart is over.
    pub(crate) fn finish_heart(&self, id: &str) {
        self.inner().favourites.finish(id);
    }

    /// Puts the hearts being flipped, and those the server has not heard of yet, onto freshly loaded tracks.
    pub(crate) fn heart_overlay(&self, tracks: &mut [Track]) {
        if let Some(store) = self.active_store() {
            let kept: HashMap<String, bool> = store
                .load_hearts()
                .into_iter()
                .filter_map(|(target, on)| match target {
                    FavouriteTarget::Track(id) => Some((id, on)),
                    _ => None,
                })
                .collect();
            if !kept.is_empty() {
                for track in &mut *tracks {
                    if let Some(on) = kept.get(&track.id) {
                        track.favourite = *on;
                    }
                }
            }
        }
        self.inner().favourites.overlay(tracks);
    }

    /// Marks the heart request of an album, artist or playlist as running; `false` = ignore the tap.
    pub(crate) fn begin_collection_heart(&self, target: &FavouriteTarget, on: bool) -> bool {
        self.inner().favourites.begin_collection(target, on)
    }

    /// That request is over and the heart is `on`. `false` when it no longer counts: another
    /// account became active meanwhile.
    pub(crate) fn finish_collection_heart(&self, target: &FavouriteTarget, on: bool) -> bool {
        self.inner().favourites.finish_collection(target, on)
    }

    /// Now, for [`Self::hearts_since`]: take it when a request leaves.
    pub(crate) fn heart_moment(&self) -> u64 {
        self.inner().favourites.chosen().moment
    }

    /// The hearts of albums, artists and playlists that an answer asked for at `since` may not know:
    /// chosen later, still on their way, or kept until the server is there again.
    pub(crate) fn hearts_since(&self, since: u64) -> NewerHearts {
        let kept = self
            .active_store()
            .map(|store| store.load_hearts())
            .unwrap_or_default();
        let mut hearts: HashMap<FavouriteTarget, bool> = kept.into_iter().collect();
        hearts.extend(self.inner().favourites.chosen_since(since));
        NewerHearts(hearts)
    }

    /// **Sets a heart at the server, the one way for every screen.** A server that cannot be reached is no refusal: the
    /// heart is kept with the account of `source` and sent later, and the screen keeps it.
    pub(crate) async fn send_heart(
        &self,
        source: &Arc<dyn MusicSource>,
        target: &FavouriteTarget,
        on: bool,
    ) -> Result<(), MusicError> {
        let store = self.store_for(&source.account());
        match source.set_favourite(target, on).await {
            Ok(()) => {
                store.heart_done(target, None);
                // The server is there: what still waits goes along.
                self.flush_hearts();
                Ok(())
            }
            Err(error) if is_connectivity(&error) => {
                store.remember_heart(target, on);
                Ok(())
            }
            Err(error) => {
                // Refused now: an older choice must not come through behind the user's back.
                store.heart_done(target, None);
                Err(error)
            }
        }
    }

    /// Sends the hearts the active account still keeps, each once. Nothing kept: nothing happens.
    pub(crate) fn flush_hearts(&self) {
        let (Some(source), Some(store)) = (self.active_source(), self.active_store()) else {
            return;
        };
        if store.load_hearts().is_empty()
            || self
                .inner()
                .favourites
                .flushing
                .swap(true, Ordering::AcqRel)
        {
            return;
        }
        let me = self.clone();
        self.inner().host.spawner.spawn(Box::pin(async move {
            let account = source.account();
            for (target, on) in store.load_hearts() {
                // Another account became active: its hearts are its own, these wait for their account.
                if me.active_source().is_none_or(|s| s.account() != account) {
                    break;
                }
                // Chosen anew or sent meanwhile.
                if !store.load_hearts().contains(&(target.clone(), on)) {
                    continue;
                }
                let track = match &target {
                    FavouriteTarget::Track(id) => Some(id.as_str()),
                    _ => None,
                };
                let begun = match track {
                    Some(id) => me.begin_heart(id, on),
                    None => me.begin_collection_heart(&target, on),
                };
                if !begun {
                    continue;
                }
                let result = source.set_favourite(&target, on).await;
                let refused = matches!(&result, Err(error) if !may_go_later(error));
                let ours = match track {
                    Some(id) => {
                        me.finish_heart(id);
                        true
                    }
                    None => me.finish_collection_heart(&target, on != refused),
                };
                match result {
                    Ok(()) => store.heart_done(&target, Some(on)),
                    Err(error) if may_go_later(&error) => break,
                    // The song is gone, or the user may not: it never gets there.
                    Err(_) => {
                        store.heart_done(&target, Some(on));
                        if let Some(id) = track {
                            me.announce_heart(id, !on);
                        } else if ours {
                            me.announce_collection_heart(&target, !on);
                        }
                    }
                }
            }
            me.inner()
                .favourites
                .flushing
                .store(false, Ordering::Release);
        }));
    }

    /// **Flips the heart of a track everywhere.** Announces `on` to every screen (the caller's own
    /// listener included, so call it OUTSIDE the caller's locks), asks the server, and on a refusal
    /// announces the old value again and calls `failed` with the reason. Returns `false` when a
    /// request for this track already runs.
    pub(crate) fn toggle_track_heart(
        &self,
        source: Arc<dyn MusicSource>,
        id: &str,
        on: bool,
        failed: impl FnOnce(MusicError) + Send + 'static,
    ) -> bool {
        if !self.begin_heart(id, on) {
            return false;
        }
        self.announce_heart(id, on);
        let me = self.clone();
        let id = id.to_owned();
        self.inner().host.spawner.spawn(Box::pin(async move {
            let result = me
                .send_heart(&source, &FavouriteTarget::Track(id.clone()), on)
                .await;
            me.finish_heart(&id);
            if let Err(error) = result {
                me.announce_heart(&id, !on);
                failed(error);
            }
        }));
        true
    }

    /// Sets the heart of an album, artist or playlist everywhere: announces it to every screen,
    /// asks the server, announces the old value again on a refusal, then calls `done`. The caller
    /// began it ([`Self::begin_collection_heart`]) and holds no lock. The tapping screen flips its
    /// own heart before and flips it back when `done` gets an error.
    pub(crate) fn set_heart_remote(
        &self,
        source: Arc<dyn MusicSource>,
        target: FavouriteTarget,
        on: bool,
        done: impl FnOnce(Result<(), MusicError>) + Send + 'static,
    ) {
        self.announce_collection_heart(&target, on);
        let me = self.clone();
        self.inner().host.spawner.spawn(Box::pin(async move {
            let result = me.send_heart(&source, &target, on).await;
            let ours = me.finish_collection_heart(&target, on == result.is_ok());
            if result.is_err() && ours {
                me.announce_collection_heart(&target, !on);
            }
            done(result);
        }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn album(id: &str) -> FavouriteTarget {
        FavouriteTarget::Album(id.into())
    }

    /// The heart an answer asked for at `since` ends up with, when it says "no heart".
    fn after(store: &FavouriteStore, since: u64) -> bool {
        let hearts = NewerHearts(store.chosen_since(since).into_iter().collect());
        let mut answer = [Album::new("a1", "Alpha")];
        hearts.onto_albums(&mut answer);
        answer[0].favourite
    }

    #[test]
    fn an_answer_older_than_a_heart_does_not_take_it_back() {
        let store = FavouriteStore::default();
        let before = store.chosen().moment;
        assert!(store.begin_collection(&album("a1"), true));
        assert!(
            !store.begin_collection(&album("a1"), false),
            "one at a time"
        );
        let meanwhile = store.chosen().moment;
        assert!(after(&store, meanwhile), "still on its way");
        assert!(store.finish_collection(&album("a1"), true));
        assert!(after(&store, before));
        assert!(after(&store, meanwhile), "the server may not have known it");
        let later = store.chosen().moment;
        assert!(!after(&store, later), "the server's news");
    }

    #[test]
    fn a_heart_of_the_account_before_no_longer_counts() {
        let store = FavouriteStore::default();
        assert!(store.begin_collection(&album("a1"), true));
        store.clear();
        assert!(!after(&store, 0));
        assert!(!store.finish_collection(&album("a1"), false));
        assert!(!after(&store, 0));
    }
}
