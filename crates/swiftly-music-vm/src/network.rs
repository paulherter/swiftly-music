//! **The network came back.** The host says so once, with [`crate::StartIntent::SetOnline`]; the core
//! passes it on to every page that is alive. Only a change from offline to online counts.
//!
//! What a page does with it (album, artist, genre, "Alle" list, song list):
//!
//! * A page somebody looks at asks the server again. Looked at means: an observer waits in its
//!   `changed(seen)`. The app watches a page only while it shows it.
//! * Any other page only notes that it is behind ([`Comeback`]) and asks once somebody watches it
//!   again. A deep stack of pages sends nothing.
//! * What is on the screen stays there while the server answers and when it does not.
//! * A return while a request is on its way starts no second one; that request is repeated only
//!   when it fails.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError};

use swiftly_l10n::Translator;
use swiftly_music::MusicError;
use swiftly_music::list_state::{Paging, PagingEvent};
use swiftly_music::model::Track;
use swiftly_music::source::LoginStatus;
use swiftly_net::HttpTransport;

use crate::core::MusicCore;
use crate::sign_in_text::music_error_text;

/// An open page: told that the network is back, answers whether it is still alive.
type NetworkListener = Box<dyn Fn() -> bool + Send + Sync>;

/// The device's network as the host last reported it, and the pages that wait for its return.
pub(crate) struct Network {
    online: AtomicBool,
    listeners: Mutex<Vec<NetworkListener>>,
}

impl Default for Network {
    fn default() -> Self {
        Self {
            online: AtomicBool::new(true),
            listeners: Mutex::new(Vec::new()),
        }
    }
}

impl<T: HttpTransport + 'static> MusicCore<T> {
    /// The host reports the network. Offline to online tells every registered page; the same state
    /// again (Wi-Fi to mobile) tells nobody. Call outside any screen lock.
    pub(crate) fn network_seen(&self, online: bool) {
        let network = &self.inner().network;
        let before = network.online.swap(online, Ordering::SeqCst);
        if online && !before {
            network
                .listeners
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .retain(|listener| listener());
        }
    }

    /// Registers a page. `on_return` runs when the network is back (outside any screen lock) and
    /// returns `false` once the page is gone.
    pub(crate) fn listen_network(&self, on_return: impl Fn() -> bool + Send + Sync + 'static) {
        self.inner()
            .network
            .listeners
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(Box::new(on_return));
    }
}

/// Whether a page still has to ask the server because the network was away.
#[derive(Default)]
pub(crate) struct Comeback(AtomicBool);

impl Comeback {
    /// The page is behind.
    pub(crate) fn note(&self) {
        self.0.store(true, Ordering::SeqCst);
    }

    /// Whether to ask now, which settles it. While the device is offline the page stays behind.
    pub(crate) fn take<T: HttpTransport + 'static>(&self, core: &MusicCore<T>) -> bool {
        core.inner().network.online.load(Ordering::SeqCst) && self.0.swap(false, Ordering::SeqCst)
    }
}

/// What a page keeps about its request on the way, so that an answer older than a tap does not take
/// the tap back.
#[derive(Default)]
pub(crate) struct Asked {
    /// The network came back meanwhile: ask again if this request fails.
    pub(crate) again: bool,
    /// The heart of the page itself (album, artist, playlist) when the request left; `None` when it
    /// was being changed at that moment.
    own: Option<bool>,
    /// The songs' hearts changed since then.
    hearts: HashMap<String, bool>,
}

impl Asked {
    /// A request leaves now.
    pub(crate) fn start(&mut self, own: Option<bool>) {
        *self = Self {
            own,
            ..Self::default()
        };
    }

    /// A song's heart changed.
    pub(crate) fn heart(&mut self, id: &str, on: bool) {
        self.hearts.insert(id.to_owned(), on);
    }

    /// Puts the hearts changed meanwhile onto the songs of the answer.
    pub(crate) fn keep_hearts(&self, tracks: &mut [Track]) {
        for track in tracks {
            if let Some(on) = self.hearts.get(&track.id) {
                track.favourite = *on;
            }
        }
    }

    /// The page's own heart after the answer: `shown` when it is being changed or was changed since
    /// the request left, else what the server says.
    pub(crate) fn own_heart(&self, shown: bool, server: bool, in_flight: bool) -> bool {
        if in_flight || self.own != Some(shown) {
            shown
        } else {
            server
        }
    }
}

/// Why the copy on the device stands there instead of the server's answer, in words. A refused
/// sign-in is no outage: the app says that itself.
pub(crate) fn outage_text(tr: &Translator, unreached: Option<&MusicError>) -> Option<String> {
    unreached
        .filter(|e| !matches!(e, MusicError::NotSignedIn))
        .filter(|e| LoginStatus::from_error(e) != LoginStatus::Invalid)
        .map(|e| music_error_text(tr, e))
        .filter(|text| !text.is_empty())
}

/// One part of an answer made of several requests.
pub(crate) struct Piece<V> {
    pub(crate) value: V,
    /// Its request got through.
    pub(crate) whole: bool,
}

impl<V> Piece<V> {
    /// The new value; what is shown (`old`) stays when the request did not get through.
    pub(crate) fn over(self, old: Option<V>) -> V {
        match old {
            Some(old) if !self.whole => old,
            _ => self.value,
        }
    }
}

/// **The first page of a paged list came again.** What the user scrolled past stays behind it: the
/// shown entries after the last one both lists have. An entry before that place that the answer
/// lacks is gone from the server. A page that failed at the end of the list may be asked for again.
pub(crate) fn keep_place<V: Clone>(
    old: &[V],
    paging: Paging,
    mut fresh: Vec<V>,
    next: Option<usize>,
    id: fn(&V) -> &str,
) -> (Vec<V>, Paging) {
    if next.is_none() {
        return (fresh, Paging::Complete);
    }
    let paging = paging.reduce(PagingEvent::Retry);
    if fresh.is_empty() {
        return (old.to_vec(), paging);
    }
    let last_common = fresh
        .iter()
        .rev()
        .find_map(|item| old.iter().position(|o| id(o) == id(item)));
    let rest: Vec<V> = last_common
        .map(|at| &old[at + 1..])
        .unwrap_or_default()
        .iter()
        .filter(|o| !fresh.iter().any(|f| id(f) == id(o)))
        .cloned()
        .collect();
    if rest.is_empty() {
        // A page on its way still lands behind these entries.
        let paging = match paging {
            Paging::Loading(at) => Paging::Loading(at),
            _ => Paging::from_next(next),
        };
        return (fresh, paging);
    }
    fresh.extend(rest);
    // Entries that are gone moved the rest up on the server: the cursor follows, so none is skipped.
    // (One that comes twice is dropped when its page arrives.)
    let gone = old.len().saturating_sub(fresh.len());
    let paging = match paging {
        Paging::More(at) => Paging::More(at.saturating_sub(gone)),
        other => other,
    };
    (fresh, paging)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(text: &str) -> Vec<String> {
        text.split_whitespace().map(str::to_owned).collect()
    }

    fn kept(old: &str, paging: Paging, fresh: &str, next: Option<usize>) -> (String, Paging) {
        let (items, paging) = keep_place(&ids(old), paging, ids(fresh), next, |item| item.as_str());
        (items.join(" "), paging)
    }

    #[test]
    fn a_first_page_that_comes_again_keeps_what_was_scrolled_past() {
        let more = Paging::More(6);
        assert_eq!(
            kept("a b c d e f", more, "a b c", Some(3)),
            ("a b c d e f".to_owned(), more)
        );
        // A new one on top pushes one behind the page, not off the list.
        assert_eq!(
            kept("a b c d e f", more, "n a b", Some(3)),
            ("n a b c d e f".to_owned(), more)
        );
        // One that is gone goes, and the cursor moves along.
        assert_eq!(
            kept("a b c d e f", more, "a c d", Some(3)),
            ("a c d e f".to_owned(), Paging::More(5))
        );
        // The whole list came.
        assert_eq!(
            kept("a b c d", Paging::Complete, "a b", None),
            ("a b".to_owned(), Paging::Complete)
        );
        // Nothing in common: a different list.
        assert_eq!(
            kept("a b c d", more, "x y", Some(2)),
            ("x y".to_owned(), Paging::More(2))
        );
    }

    #[test]
    fn the_end_of_a_kept_list_can_be_asked_for_again_and_a_page_on_its_way_stays() {
        assert_eq!(
            kept("a b c d", Paging::Failed(4), "a b", Some(2)).1,
            Paging::More(4)
        );
        assert_eq!(
            kept("a b", Paging::Loading(2), "a b", Some(2)).1,
            Paging::Loading(2)
        );
        assert_eq!(
            kept("a b c d", Paging::Complete, "a b", Some(2)),
            ("a b c d".to_owned(), Paging::Complete)
        );
    }

    #[test]
    fn a_tap_after_the_request_left_beats_its_answer() {
        let mut asked = Asked::default();
        asked.heart("t2", true);
        asked.start(Some(false));
        asked.heart("t1", true);
        let mut answer = [Track::new("t1", "One"), Track::new("t2", "Two")];
        asked.keep_hearts(&mut answer);
        assert!(answer[0].favourite);
        assert!(!answer[1].favourite, "tapped before an earlier request");

        assert!(asked.own_heart(false, true, false), "the server's news");
        assert!(asked.own_heart(true, false, false), "tapped meanwhile");
        assert!(!asked.own_heart(false, true, true), "still on its way");
        asked.start(None);
        assert!(asked.own_heart(true, false, false), "was on its way");
    }
}
