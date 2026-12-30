//! **One state for every list the screens load** (start page rails, library lists, search lists).
//!
//! A list is never a pile of flags (`isLoading`, `hasError`, `data?`): it is exactly one of
//! [`ListState::Loading`], [`Loaded`](ListState::Loaded), [`Empty`](ListState::Empty),
//! [`Failed`](ListState::Failed) or [`Offline`](ListState::Offline), and every change goes through
//! [`ListState::reduce`], the one place where the transitions live.
//!
//! The rules, in short:
//! * what is shown stays when a refresh fails (cached content beats an error), and a failure
//!   never turns a known-empty list into an error;
//! * an empty cache is a miss: the list stays `Loading` until the server answers;
//! * the server's answer always wins over the cache, also when it is empty;
//! * a failure with the network down is `Offline`, any other one is `Failed`;
//! * a further page that fails keeps its cursor ([`Paging::Failed`]): the list end shows "Erneut
//!   versuchen", and [`Paging::Retry`](PagingEvent::Retry) asks for the same page again.

use swiftly_net::ErrorKind;

use crate::source::MusicError;

/// Where the shown items came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Origin {
    /// Painted from the cache; a refresh is running or has failed.
    Cache,
    /// The server answered.
    Server,
}

/// Why a list could not be loaded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Failure {
    /// The server or the transport said no.
    Error(MusicError),
    /// Nothing came for too long (see [`crate::home::Home::timeout_passed`]): a placeholder must
    /// not stand forever.
    TimedOut,
}

/// Whether an error says "no network" rather than "the server said no".
pub fn is_connectivity(error: &MusicError) -> bool {
    matches!(
        error,
        MusicError::Net(ErrorKind::Network { .. } | ErrorKind::Transport(_))
    )
}

/// **The end of a list that pages**: one enum for every paged list (library lists, the "Alle" lists
/// of the start page, a genre's albums), never a pile of `more` / `loading_more` / `failed` flags.
/// Every change goes through [`Paging::reduce`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Paging {
    /// The list is complete.
    Complete,
    /// There is more from this cursor; reaching the end asks for it.
    More(usize),
    /// The page from this cursor is on its way.
    Loading(usize),
    /// The page from this cursor failed; the list end offers to try again.
    Failed(usize),
}

/// What happens at the end of a paged list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PagingEvent {
    /// The page from the cursor was asked for (the list end appeared, or "Erneut versuchen").
    Requested,
    /// The page arrived; `next` is where the following one starts.
    Arrived {
        /// Where the next page starts; `None` when the list is complete.
        next: Option<usize>,
    },
    /// The page could not be loaded: the cursor stays.
    Failed,
    /// "Erneut versuchen" at the list end: the failed page may be asked for again.
    Retry,
}

impl Paging {
    /// The paging of a list whose next page starts at `next`.
    pub fn from_next(next: Option<usize>) -> Self {
        next.map_or(Self::Complete, Self::More)
    }

    /// The one place where the end of a paged list changes.
    #[must_use]
    pub fn reduce(self, event: PagingEvent) -> Self {
        use PagingEvent as E;
        match (self, event) {
            (Self::More(at), E::Requested) => Self::Loading(at),
            (Self::Loading(_) | Self::More(_), E::Arrived { next }) => Self::from_next(next),
            (Self::More(at) | Self::Loading(at) | Self::Failed(at), E::Failed) => Self::Failed(at),
            (Self::Failed(at), E::Retry) => Self::More(at),
            // A request while one runs, a late answer after a failure, a retry with nothing failed ...
            (state, _) => state,
        }
    }

    /// The cursor to ask for when the list end appears: only when there is more and nobody asks yet
    /// (a failed page waits for "Erneut versuchen").
    pub fn next(self) -> Option<usize> {
        match self {
            Self::More(at) => Some(at),
            _ => None,
        }
    }

    /// Whether the list is not complete (more to ask for, on its way, or failed).
    pub fn is_open(self) -> bool {
        self != Self::Complete
    }
}

/// The state of one list.
#[derive(Debug, Clone, PartialEq)]
pub enum ListState<T> {
    /// Nothing yet: the screen shows placeholders of the final size.
    Loading,
    /// There is something to show.
    Loaded {
        /// The items in order.
        items: Vec<T>,
        /// Cache or server.
        origin: Origin,
        /// The end of the list: complete, more, or a further page that failed.
        paging: Paging,
    },
    /// The server answered and there is nothing.
    Empty,
    /// Loading failed and there is nothing to show.
    Failed(Failure),
    /// No network and there is nothing to show.
    Offline,
}

/// What happens to a list.
#[derive(Debug, Clone, PartialEq)]
pub enum ListEvent<T> {
    /// What the cache had, read first.
    Cached {
        /// The items.
        items: Vec<T>,
        /// Where the next page starts.
        next: Option<usize>,
    },
    /// The server's answer (the first page).
    Fetched {
        /// The items.
        items: Vec<T>,
        /// Where the next page starts.
        next: Option<usize>,
    },
    /// A further page of a list that is already shown.
    Appended {
        /// The items of the page.
        items: Vec<T>,
        /// Where the next page starts.
        next: Option<usize>,
    },
    /// The server call failed.
    FetchFailed(MusicError),
    /// A further page failed: what is there stays, the cursor stays, the list end offers a retry.
    PagingFailed,
    /// "Erneut versuchen" at the list end: the failed page may be asked for again.
    PagingRetry,
    /// The device has no network, so nothing was asked.
    WentOffline,
    /// The wait is over (watchdog).
    TimedOut,
    /// "Try again": an error or offline hint goes back to placeholders.
    Retry,
}

impl<T> ListState<T> {
    /// [`reduce`](Self::reduce) in place.
    pub fn apply(&mut self, event: ListEvent<T>) {
        *self = std::mem::replace(self, Self::Loading).reduce(event);
    }

    /// The one place where every transition happens.
    #[must_use]
    pub fn reduce(self, event: ListEvent<T>) -> Self {
        use ListEvent as E;
        match (self, event) {
            // The server's answer wins in every state.
            (_, E::Fetched { items, next }) => {
                if items.is_empty() {
                    Self::Empty
                } else {
                    Self::Loaded {
                        items,
                        origin: Origin::Server,
                        paging: Paging::from_next(next),
                    }
                }
            }
            // The cache is only a first picture: it fills a list that has nothing, never replaces.
            (
                state @ (Self::Loading | Self::Failed(_) | Self::Offline),
                E::Cached { items, next },
            ) => {
                if items.is_empty() {
                    state
                } else {
                    Self::Loaded {
                        items,
                        origin: Origin::Cache,
                        paging: Paging::from_next(next),
                    }
                }
            }
            (
                Self::Loaded {
                    mut items,
                    origin,
                    paging: _,
                },
                E::Appended { items: more, next },
            ) => {
                items.extend(more);
                Self::Loaded {
                    items,
                    origin,
                    paging: Paging::from_next(next),
                }
            }
            (
                Self::Loaded {
                    items,
                    origin,
                    paging,
                },
                E::PagingFailed,
            ) => Self::Loaded {
                items,
                origin,
                paging: paging.reduce(PagingEvent::Failed),
            },
            (
                Self::Loaded {
                    items,
                    origin,
                    paging,
                },
                E::PagingRetry,
            ) => Self::Loaded {
                items,
                origin,
                paging: paging.reduce(PagingEvent::Retry),
            },
            // Nothing shown: a failure is visible.
            (Self::Loading | Self::Failed(_) | Self::Offline, E::FetchFailed(error)) => {
                if is_connectivity(&error) {
                    Self::Offline
                } else {
                    Self::Failed(Failure::Error(error))
                }
            }
            (Self::Loading | Self::Failed(_), E::WentOffline) => Self::Offline,
            (Self::Loading, E::TimedOut) => Self::Failed(Failure::TimedOut),
            (Self::Failed(_) | Self::Offline, E::Retry) => Self::Loading,
            // Everything else leaves the list as it is: a refresh that fails while something is
            // shown, an offline hint over content, a late page of a replaced list ...
            (state, _) => state,
        }
    }

    /// The items shown, empty unless loaded.
    pub fn items(&self) -> &[T] {
        match self {
            Self::Loaded { items, .. } => items,
            _ => &[],
        }
    }

    /// The items shown, to change one in place (a heart).
    pub fn items_mut(&mut self) -> &mut [T] {
        match self {
            Self::Loaded { items, .. } => items,
            _ => &mut [],
        }
    }

    /// Whether placeholders show.
    pub fn is_loading(&self) -> bool {
        matches!(self, Self::Loading)
    }

    /// Whether items are shown.
    pub fn is_loaded(&self) -> bool {
        matches!(self, Self::Loaded { .. })
    }

    /// Whether the server has said "nothing".
    pub fn is_empty_answer(&self) -> bool {
        matches!(self, Self::Empty)
    }

    /// Where the next page starts, if it may be asked for now (not after a failed page).
    pub fn next(&self) -> Option<usize> {
        self.paging().next()
    }

    /// The end of the list; `Complete` unless loaded.
    pub fn paging(&self) -> Paging {
        match self {
            Self::Loaded { paging, .. } => *paging,
            _ => Paging::Complete,
        }
    }

    /// Where the shown items came from.
    pub fn origin(&self) -> Option<Origin> {
        match self {
            Self::Loaded { origin, .. } => Some(*origin),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use swiftly_net::ErrorKind;

    fn loaded(items: &[u32], origin: Origin) -> ListState<u32> {
        ListState::Loaded {
            items: items.to_vec(),
            origin,
            paging: Paging::Complete,
        }
    }

    fn fetched(items: &[u32]) -> ListEvent<u32> {
        ListEvent::Fetched {
            items: items.to_vec(),
            next: None,
        }
    }

    fn cached(items: &[u32]) -> ListEvent<u32> {
        ListEvent::Cached {
            items: items.to_vec(),
            next: None,
        }
    }

    fn server_error() -> MusicError {
        MusicError::Http { status: 500 }
    }

    fn network_error() -> MusicError {
        MusicError::Net(ErrorKind::Network { code: -1009 })
    }

    #[test]
    fn cached_first_then_the_server_replaces_it() {
        let state = ListState::Loading.reduce(cached(&[1, 2]));
        assert_eq!(state, loaded(&[1, 2], Origin::Cache));
        let state = state.reduce(fetched(&[1, 2, 3]));
        assert_eq!(state, loaded(&[1, 2, 3], Origin::Server));
    }

    #[test]
    fn an_empty_cache_is_a_miss() {
        assert_eq!(
            ListState::<u32>::Loading.reduce(cached(&[])),
            ListState::Loading
        );
    }

    #[test]
    fn the_cache_never_replaces_what_the_server_said() {
        let state = loaded(&[1], Origin::Server).reduce(cached(&[9, 9]));
        assert_eq!(state, loaded(&[1], Origin::Server));
        assert_eq!(
            ListState::<u32>::Empty.reduce(cached(&[9])),
            ListState::Empty
        );
    }

    #[test]
    fn a_failed_refresh_keeps_what_is_shown() {
        for origin in [Origin::Cache, Origin::Server] {
            let state = loaded(&[1, 2], origin);
            assert_eq!(
                state.clone().reduce(ListEvent::FetchFailed(server_error())),
                state
            );
            assert_eq!(
                state
                    .clone()
                    .reduce(ListEvent::FetchFailed(network_error())),
                state
            );
            assert_eq!(state.clone().reduce(ListEvent::WentOffline), state);
            assert_eq!(state.clone().reduce(ListEvent::TimedOut), state);
        }
    }

    #[test]
    fn a_failure_never_turns_a_known_empty_list_into_an_error() {
        let state = ListState::<u32>::Empty;
        assert_eq!(
            state.clone().reduce(ListEvent::FetchFailed(server_error())),
            state
        );
    }

    #[test]
    fn nothing_shown_a_failure_is_failed_or_offline() {
        assert_eq!(
            ListState::<u32>::Loading.reduce(ListEvent::FetchFailed(server_error())),
            ListState::Failed(Failure::Error(server_error()))
        );
        assert_eq!(
            ListState::<u32>::Loading.reduce(ListEvent::FetchFailed(network_error())),
            ListState::Offline
        );
        assert_eq!(
            ListState::<u32>::Loading.reduce(ListEvent::WentOffline),
            ListState::Offline
        );
    }

    #[test]
    fn the_server_answer_wins_also_when_empty_or_after_a_failure() {
        assert_eq!(
            loaded(&[1], Origin::Cache).reduce(fetched(&[])),
            ListState::Empty
        );
        assert_eq!(
            ListState::<u32>::Offline.reduce(fetched(&[4])),
            loaded(&[4], Origin::Server)
        );
        assert_eq!(
            ListState::<u32>::Failed(Failure::TimedOut).reduce(fetched(&[4])),
            loaded(&[4], Origin::Server)
        );
    }

    #[test]
    fn a_placeholder_does_not_stand_forever() {
        assert_eq!(
            ListState::<u32>::Loading.reduce(ListEvent::TimedOut),
            ListState::Failed(Failure::TimedOut)
        );
        assert_eq!(
            ListState::<u32>::Failed(Failure::TimedOut).reduce(ListEvent::Retry),
            ListState::Loading
        );
        assert_eq!(
            ListState::<u32>::Offline.reduce(ListEvent::Retry),
            ListState::Loading
        );
        assert_eq!(
            ListState::<u32>::Empty.reduce(ListEvent::Retry),
            ListState::Empty
        );
    }

    #[test]
    fn pages_append_and_a_failed_page_stops_paging() {
        let state = ListState::Loading.reduce(ListEvent::Fetched {
            items: vec![1, 2],
            next: Some(2),
        });
        assert_eq!(state.next(), Some(2));
        let state = state.reduce(ListEvent::Appended {
            items: vec![3],
            next: Some(3),
        });
        assert_eq!(state.items(), [1, 2, 3]);
        assert_eq!(state.next(), Some(3));
        let state = state.reduce(ListEvent::PagingFailed);
        assert_eq!(state.items(), [1, 2, 3]);
        assert_eq!(state.next(), None);
        assert_eq!(state.paging(), Paging::Failed(3), "the cursor stays");
        // A late page of a list that was replaced by an empty answer is dropped.
        let empty = ListState::<u32>::Empty.reduce(ListEvent::Appended {
            items: vec![7],
            next: None,
        });
        assert_eq!(empty, ListState::Empty);
    }

    #[test]
    fn a_failed_page_is_asked_for_again_after_retry_and_success_clears_it() {
        let state = ListState::Loading.reduce(ListEvent::Fetched {
            items: vec![1, 2],
            next: Some(2),
        });
        let state = state.reduce(ListEvent::PagingFailed);
        assert_eq!(state.paging(), Paging::Failed(2));
        assert_eq!(state.next(), None, "a failed page waits for the button");
        // A refresh failure or offline hint does not touch the list end.
        let state = state.reduce(ListEvent::FetchFailed(network_error()));
        assert_eq!(state.paging(), Paging::Failed(2));
        let state = state.reduce(ListEvent::PagingRetry);
        assert_eq!(state.paging(), Paging::More(2));
        assert_eq!(state.next(), Some(2), "the same page again");
        let state = state.reduce(ListEvent::Appended {
            items: vec![3],
            next: None,
        });
        assert_eq!(state.items(), [1, 2, 3]);
        assert_eq!(state.paging(), Paging::Complete);
        // A retry with nothing failed changes nothing.
        assert_eq!(state.clone().reduce(ListEvent::PagingRetry), state);
        assert_eq!(
            ListState::<u32>::Offline.reduce(ListEvent::PagingRetry),
            ListState::Offline
        );
    }

    #[test]
    fn paging_moves_only_along_its_transitions() {
        use PagingEvent as E;
        let more = Paging::More(4);
        assert_eq!(more.reduce(E::Requested), Paging::Loading(4));
        assert_eq!(Paging::Loading(4).reduce(E::Requested), Paging::Loading(4));
        assert_eq!(
            Paging::Loading(4).reduce(E::Arrived { next: Some(8) }),
            Paging::More(8)
        );
        assert_eq!(
            Paging::Loading(4).reduce(E::Arrived { next: None }),
            Paging::Complete
        );
        assert_eq!(Paging::Loading(4).reduce(E::Failed), Paging::Failed(4));
        assert_eq!(Paging::Failed(4).reduce(E::Requested), Paging::Failed(4));
        assert_eq!(
            Paging::Failed(4).reduce(E::Arrived { next: Some(9) }),
            Paging::Failed(4),
            "a late answer does not hide the failure"
        );
        assert_eq!(Paging::Failed(4).reduce(E::Retry), Paging::More(4));
        assert_eq!(Paging::Complete.reduce(E::Failed), Paging::Complete);
        assert_eq!(Paging::Complete.reduce(E::Retry), Paging::Complete);
        assert_eq!(Paging::Complete.reduce(E::Requested), Paging::Complete);
        assert!(Paging::Failed(4).is_open() && !Paging::Complete.is_open());
    }
}
