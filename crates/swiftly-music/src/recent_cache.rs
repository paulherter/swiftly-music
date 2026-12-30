//! **A small store with a fixed limit** (`Zwischenspeicher.swift`): what was used last stays; when
//! it is full the oldest entry goes.
//!
//! Built for lyrics: the view asked the server on every opening, also for the
//! track that had played for three minutes. "No lyrics" is remembered too (`V` is then an
//! `Option` holding `None`), an error never is, or one hiccup of the server would stand as
//! "nothing there" until the restart.

use std::collections::HashMap;
use std::hash::Hash;

/// A cache with a fixed limit that drops the least recently used entry.
#[derive(Debug, Clone)]
pub struct RecentCache<K: Hash + Eq + Clone, V> {
    limit: usize,
    values: HashMap<K, V>,
    /// Oldest first.
    order: Vec<K>,
}

impl<K: Hash + Eq + Clone, V> RecentCache<K, V> {
    /// A cache for at most `limit` entries (at least 1).
    pub fn new(limit: usize) -> Self {
        Self {
            limit: limit.max(1),
            values: HashMap::new(),
            order: Vec::new(),
        }
    }

    /// The limit.
    pub fn limit(&self) -> usize {
        self.limit
    }

    /// How many entries there are.
    pub fn len(&self) -> usize {
        self.values.len()
    }

    /// Whether the cache is empty.
    pub fn is_empty(&self) -> bool {
        self.values.is_empty()
    }

    /// The remembered value; it counts as most recently used from now on.
    pub fn get(&mut self, key: &K) -> Option<&V> {
        if !self.values.contains_key(key) {
            return None;
        }
        self.refresh(key);
        self.values.get(key)
    }

    /// Remembers a value for a key.
    pub fn insert(&mut self, key: K, value: V) {
        if self.values.insert(key.clone(), value).is_some() {
            self.refresh(&key);
            return;
        }
        self.order.push(key);
        while self.order.len() > self.limit {
            let oldest = self.order.remove(0);
            self.values.remove(&oldest);
        }
    }

    /// Forgets everything.
    pub fn clear(&mut self) {
        self.values.clear();
        self.order.clear();
    }

    fn refresh(&mut self, key: &K) {
        if let Some(i) = self.order.iter().position(|k| k == key)
            && i != self.order.len() - 1
        {
            let k = self.order.remove(i);
            self.order.push(k);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lyrics::Lyrics;

    // "Voll: der am längsten nicht gebrauchte Eintrag geht"
    #[test]
    fn full_the_longest_unused_entry_goes() {
        let mut s = RecentCache::new(2);
        s.insert("a", 1);
        s.insert("b", 2);
        assert_eq!(s.get(&"a"), Some(&1)); // a is fresher than b now
        s.insert("c", 3);
        assert_eq!(s.len(), 2);
        assert_eq!(s.get(&"b"), None);
        assert_eq!(s.get(&"a"), Some(&1));
        assert_eq!(s.get(&"c"), Some(&3));
    }

    // "Überschreiben zählt nicht doppelt"
    #[test]
    fn overwriting_does_not_count_twice() {
        let mut s = RecentCache::new(2);
        s.insert("a", 1);
        s.insert("a", 2);
        s.insert("b", 3);
        assert_eq!(s.len(), 2);
        assert_eq!(s.get(&"a"), Some(&2));
    }

    // "Kein Liedtext wird gemerkt, nicht als fehlend gelesen"
    #[test]
    fn no_lyrics_is_remembered_not_read_as_missing() {
        let mut s: RecentCache<String, Option<Lyrics>> = RecentCache::new(50);
        s.insert("lied".into(), None);
        let remembered = s.get(&"lied".to_string());
        assert!(remembered.is_some());
        assert_eq!(remembered, Some(&None));
        s.clear();
        assert!(s.get(&"lied".to_string()).is_none());
        assert!(s.is_empty());
    }
}
