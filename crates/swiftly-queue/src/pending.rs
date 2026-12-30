//! What was heard while the server was not reachable. Port of `Nachtraege.swift`
//! (`Nachtrag`, `Nachtragsliste`).
//!
//! A play report without network used to be lost. Now it is remembered and sent later, with the
//! time the song played (like Amperfy's `ScrobbleSyncer`).

/// One offline listen.
#[derive(Debug, Clone, PartialEq)]
pub struct PendingListen {
    pub track_id: String,
    pub title: String,
    /// When the song started, Unix seconds.
    pub time: f64,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct PendingList {
    entries: Vec<PendingListen>,
}

impl PendingList {
    /// Nobody keeps more: whoever listens offline for a year loses the oldest, not the app its
    /// memory.
    pub const AT_MOST: usize = 500;

    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Oldest first.
    pub fn entries(&self) -> &[PendingListen] {
        &self.entries
    }

    /// Remembers a listen; the same run of the same song only once.
    pub fn remember(&mut self, listen: PendingListen) {
        if self.entries.contains(&listen) {
            return;
        }
        self.entries.push(listen);
        self.entries.sort_by(|a, b| a.time.total_cmp(&b.time));
        if self.entries.len() > Self::AT_MOST {
            let over = self.entries.len() - Self::AT_MOST;
            self.entries.drain(..over);
        }
    }

    pub fn done(&mut self, listen: &PendingListen) {
        self.entries.retain(|e| e != listen);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn listen(id: &str, title: &str, time: f64) -> PendingListen {
        PendingListen {
            track_id: id.into(),
            title: title.into(),
            time,
        }
    }

    #[test]
    fn each_run_once_in_order() {
        let mut list = PendingList::new();
        let late = listen("b", "B", 200.0);
        let early = listen("a", "A", 100.0);
        list.remember(late.clone());
        list.remember(early.clone());
        list.remember(late.clone());
        assert_eq!(list.entries(), [early.clone(), late.clone()]);
        list.done(&early);
        assert_eq!(list.entries(), [late]);
    }

    #[test]
    fn beyond_the_limit_the_oldest_fall() {
        let mut list = PendingList::new();
        for i in 0..PendingList::AT_MOST + 3 {
            list.remember(listen(&i.to_string(), "", i as f64));
        }
        assert_eq!(list.entries().len(), PendingList::AT_MOST);
        assert_eq!(
            list.entries().first().map(|e| e.track_id.as_str()),
            Some("3")
        );
    }

    #[test]
    fn done_on_an_empty_list_and_is_empty() {
        let mut list = PendingList::new();
        assert!(list.is_empty());
        list.done(&listen("x", "", 1.0));
        assert!(list.is_empty());
    }
}
