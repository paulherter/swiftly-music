//! **Lists in the entity cache** (`swiftly-cache`): the glue between the model and the cache.
//!
//! The cache holds items once, by `(scope, kind, id)`, and lists as ids. This module stores a list
//! of model items that way and reads it back whole; a list with a missing or unreadable item is a
//! miss, never a half list. Scope is the account ([`scope_of`]); every list key carries the chosen
//! library ([`list_key`]), so the "one library" filter never mixes lists.

use serde::Serialize;
use serde::de::DeserializeOwned;
use swiftly_cache::{CacheError, EntityCache, Scope, Ticket};

use crate::ids::AccountKey;
use crate::model::{Album, Artist, Genre, Playlist, Track};

/// A model item the cache can hold.
pub trait CacheEntity: Serialize + DeserializeOwned {
    /// The cache `kind` column.
    const KIND: &'static str;
    /// The server's id.
    fn entity_id(&self) -> &str;
}

macro_rules! entity {
    ($type:ty, $kind:literal) => {
        impl CacheEntity for $type {
            const KIND: &'static str = $kind;
            fn entity_id(&self) -> &str {
                &self.id
            }
        }
    };
}

entity!(Album, "music.album");
entity!(Artist, "music.artist");
entity!(Track, "music.track");
entity!(Playlist, "music.playlist");

// Servers have no genre ids: the name is the key.
impl CacheEntity for Genre {
    const KIND: &'static str = "music.genre";
    fn entity_id(&self) -> &str {
        &self.name
    }
}

/// The cache scope of an account.
pub fn scope_of(account: &AccountKey) -> Scope {
    Scope(account.key())
}

/// The key of a list: what it is, in which library (`None` = all libraries).
pub fn list_key(base: &str, library: Option<&str>) -> String {
    format!("music:{base}@{}", library.unwrap_or("all"))
}

/// A list as read from the cache.
#[derive(Debug, Clone, PartialEq)]
pub struct CachedItems<T> {
    /// The items in order.
    pub items: Vec<T>,
    /// The server's total, if it gave one.
    pub total: Option<usize>,
    /// When it was fetched, seconds since 1970.
    pub fetched: f64,
    /// Marked out of date.
    pub stale: bool,
}

/// Reads a list whole; `None` when the list or any of its items is missing or unreadable.
pub fn read_list<T: CacheEntity>(
    cache: &EntityCache,
    scope: &Scope,
    key: &str,
) -> Option<CachedItems<T>> {
    let list = cache.get_list(scope, key)?;
    let mut items = Vec::with_capacity(list.ids.len());
    for cached in cache.get_entities(scope, T::KIND, &list.ids) {
        items.push(serde_json::from_slice(&cached?.data).ok()?);
    }
    Some(CachedItems {
        items,
        total: list.total.map(|t| t as usize),
        fetched: list.fetched,
        stale: list.stale,
    })
}

fn entities<T: CacheEntity>(items: &[T]) -> Result<Vec<(String, Vec<u8>)>, CacheError> {
    items
        .iter()
        .map(|item| {
            serde_json::to_vec(item)
                .map(|bytes| (item.entity_id().to_owned(), bytes))
                .map_err(|e| CacheError::Storage(e.to_string()))
        })
        .collect()
}

fn ids<T: CacheEntity>(items: &[T]) -> Vec<String> {
    items.iter().map(|i| i.entity_id().to_owned()).collect()
}

/// Stores a whole list (items and order), replacing the list under `key`.
///
/// # Errors
/// [`CacheError::StaleTicket`] when the account was dropped after the ticket was taken: the answer
/// must then be discarded, not shown. [`CacheError::Storage`] is harmless (the cache is
/// disposable); the caller shows the answer anyway.
pub fn write_list<T: CacheEntity>(
    cache: &EntityCache,
    ticket: &Ticket,
    key: &str,
    items: &[T],
    total: Option<usize>,
) -> Result<(), CacheError> {
    cache.put_entities(ticket, T::KIND, &entities(items)?)?;
    cache.put_list(ticket, key, &ids(items), total.map(|t| t as u64))?;
    Ok(())
}

/// Stores one page of a list that starts at `start`; pages merge into the list under `key`.
///
/// # Errors
/// As [`write_list`].
pub fn write_page<T: CacheEntity>(
    cache: &EntityCache,
    ticket: &Ticket,
    key: &str,
    start: usize,
    items: &[T],
    total: Option<usize>,
) -> Result<(), CacheError> {
    cache.put_entities(ticket, T::KIND, &entities(items)?)?;
    cache.put_list_page(ticket, key, start, &ids(items), total.map(|t| t as u64))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use swiftly_cache::CacheConfig;

    fn cache() -> EntityCache {
        EntityCache::in_memory(CacheConfig::default()).expect("cache")
    }

    fn account() -> AccountKey {
        AccountKey::new("https://music.example/", "u1")
    }

    #[test]
    fn a_list_comes_back_whole_and_in_order() {
        let cache = cache();
        let scope = scope_of(&account());
        let albums = vec![Album::new("b", "Beta"), Album::new("a", "Alpha")];
        write_list(&cache, &cache.ticket(&scope), "k", &albums, Some(2)).expect("write");
        let read = read_list::<Album>(&cache, &scope, "k").expect("hit");
        assert_eq!(read.items, albums);
        assert_eq!(read.total, Some(2));
        assert!(!read.stale);
    }

    #[test]
    fn nothing_crosses_accounts_or_libraries() {
        let cache = cache();
        let scope = scope_of(&account());
        let other = scope_of(&AccountKey::new("https://music.example/", "u2"));
        let albums = vec![Album::new("a", "Alpha")];
        write_list(
            &cache,
            &cache.ticket(&scope),
            &list_key("x", Some("m1")),
            &albums,
            None,
        )
        .expect("write");
        assert!(read_list::<Album>(&cache, &other, &list_key("x", Some("m1"))).is_none());
        assert!(read_list::<Album>(&cache, &scope, &list_key("x", None)).is_none());
        assert!(read_list::<Album>(&cache, &scope, &list_key("x", Some("m1"))).is_some());
    }

    #[test]
    fn a_dropped_account_rejects_the_answer_in_flight() {
        let cache = cache();
        let scope = scope_of(&account());
        let ticket = cache.ticket(&scope);
        cache.drop_scope(&scope);
        let result = write_list(&cache, &ticket, "k", &[Album::new("a", "Alpha")], None);
        assert_eq!(result, Err(CacheError::StaleTicket));
        assert!(read_list::<Album>(&cache, &scope, "k").is_none());
    }

    #[test]
    fn pages_merge_into_one_list() {
        let cache = cache();
        let scope = scope_of(&account());
        let ticket = cache.ticket(&scope);
        let first = vec![Track::new("t1", "One"), Track::new("t2", "Two")];
        let second = vec![Track::new("t3", "Three")];
        write_page(&cache, &ticket, "k", 0, &first, Some(3)).expect("page 1");
        write_page(&cache, &ticket, "k", 2, &second, Some(3)).expect("page 2");
        let read = read_list::<Track>(&cache, &scope, "k").expect("hit");
        let titles: Vec<&str> = read.items.iter().map(|t| t.title.as_str()).collect();
        assert_eq!(titles, ["One", "Two", "Three"]);
    }
}
