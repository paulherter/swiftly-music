//! Property tests for the list state machine and the tolerant decoding of stored data.

use proptest::prelude::*;
use swiftly_music::list_state::{ListEvent, ListState, Origin, Paging};
use swiftly_music::offline::store::{decode_directory, decode_legacy};
use swiftly_music::source::MusicError;
use swiftly_net::ErrorKind;

fn event() -> impl Strategy<Value = ListEvent<u8>> {
    let items = prop::collection::vec(any::<u8>(), 0..4);
    let next = prop::option::of(0usize..100);
    prop_oneof![
        (items.clone(), next.clone()).prop_map(|(items, next)| ListEvent::Cached { items, next }),
        (items.clone(), next.clone()).prop_map(|(items, next)| ListEvent::Fetched { items, next }),
        (items, next).prop_map(|(items, next)| ListEvent::Appended { items, next }),
        Just(ListEvent::FetchFailed(MusicError::Http { status: 500 })),
        Just(ListEvent::FetchFailed(MusicError::Net(
            ErrorKind::Network { code: -1009 }
        ))),
        Just(ListEvent::PagingFailed),
        Just(ListEvent::PagingRetry),
        Just(ListEvent::WentOffline),
        Just(ListEvent::TimedOut),
        Just(ListEvent::Retry),
    ]
}

proptest! {
    #[test]
    fn what_is_shown_is_only_replaced_by_the_server(events in prop::collection::vec(event(), 0..40)) {
        let mut state: ListState<u8> = ListState::Loading;
        for ev in events {
            let before = state.clone();
            let fetched = matches!(ev, ListEvent::Fetched { .. });
            let cached = matches!(ev, ListEvent::Cached { .. });
            let appended = matches!(ev, ListEvent::Appended { .. });
            state.apply(ev);
            if !fetched {
                // Content and a known-empty answer survive every event but a fresh fetch.
                match (&before, &state) {
                    (ListState::Loaded { items: a, origin: oa, .. }, ListState::Loaded { items: b, origin: ob, .. }) => {
                        prop_assert_eq!(oa, ob);
                        prop_assert!(b.starts_with(a));
                        prop_assert!(appended || a == b);
                    }
                    (ListState::Loaded { .. }, _) => prop_assert!(false, "content lost without a fetch"),
                    (ListState::Empty, s) => prop_assert_eq!(s, &ListState::Empty),
                    _ => {}
                }
                // The cache never claims to be the server.
                if cached && !before.is_loaded() {
                    prop_assert_ne!(state.origin(), Some(Origin::Server));
                }
            }
            // Accessors agree with the variant.
            prop_assert_eq!(state.is_loaded(), !matches!(state, ListState::Loading | ListState::Empty | ListState::Failed(_) | ListState::Offline));
            prop_assert!(state.is_loaded() || (state.items().is_empty() && state.next().is_none() && state.origin().is_none()));
            if let ListState::Loaded { items, .. } = &state {
                prop_assert!(!items.is_empty());
            }
        }
    }

    #[test]
    fn a_fetch_wins_from_every_state(events in prop::collection::vec(event(), 0..20), items in prop::collection::vec(any::<u8>(), 0..4), next in prop::option::of(0usize..9)) {
        let mut state: ListState<u8> = ListState::Loading;
        for ev in events {
            state.apply(ev);
        }
        state.apply(ListEvent::Fetched { items: items.clone(), next });
        if items.is_empty() {
            prop_assert!(state.is_empty_answer());
        } else {
            prop_assert_eq!(state, ListState::Loaded { items, origin: Origin::Server, paging: Paging::from_next(next) });
        }
    }

    #[test]
    fn retry_only_moves_failed_and_offline(events in prop::collection::vec(event(), 0..20)) {
        let mut state: ListState<u8> = ListState::Loading;
        for ev in events {
            state.apply(ev);
        }
        let before = state.clone();
        state.apply(ListEvent::Retry);
        match before {
            ListState::Failed(_) | ListState::Offline => prop_assert!(state.is_loading()),
            other => prop_assert_eq!(state, other),
        }
    }

    // Stored bytes may be anything (old versions, truncated writes): decoding never panics.
    #[test]
    fn decoding_garbage_never_panics(bytes in prop::collection::vec(any::<u8>(), 0..300)) {
        let dir = decode_directory(&bytes);
        let _ = (dir.used(), dir.files().count());
        let _ = decode_legacy(&bytes);
    }
}

#[test]
fn decoding_odd_documents_gives_an_empty_or_partial_directory() {
    for doc in [
        "",
        "null",
        "[]",
        "{}",
        "{\"files\":null}",
        "{\"files\":[1,\"x\",{}],\"collections\":[{}]}",
        "{\"files\":[{\"track\":{\"id\":\"\u{1F600}\"},\"size\":1.8446744073709552e19}]}",
    ] {
        let dir = decode_directory(doc.as_bytes());
        assert_eq!(dir.collections().count(), 0, "{doc}");
        let _ = dir.used();
    }
}
