//! The mapping onto `swiftly-queue`: that crate holds the queue rules on its own minimal types
//! and expects the music model to map its tracks onto them. Loudness and repeat mode are
//! `swiftly-queue`'s own types, used by the music model directly.

use swiftly_queue::item::QueueItem;

use crate::ids::AccountKey;
use crate::model::Track;

impl Track {
    /// This track as the queue rules see it. Ids of different accounts may collide, so the item
    /// carries the account's [`AccountKey::key`] as its source.
    pub fn queue_item(&self, account: &AccountKey) -> QueueItem {
        QueueItem {
            duration: self.duration_secs,
            album_id: self.album_id.clone(),
            audiobook: self.is_audiobook_part,
            gain: self.gains,
            ..QueueItem::new(account.key(), self.id.clone())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use swiftly_queue::loudness::Loudness;

    #[test]
    fn a_track_maps_onto_a_queue_item_scoped_by_account() {
        let track = Track {
            duration_secs: Some(201.5),
            album_id: Some("a1".into()),
            gains: Some(Loudness {
                track: Some(-4.0),
                album: Some(-5.0),
                ..Loudness::default()
            }),
            ..Track::new("t1", "Song")
        };
        let item = track.queue_item(&AccountKey::new("https://M.example/", "anna"));
        assert_eq!(item.id, "t1");
        assert_eq!(item.source, "https://m.example|anna");
        assert_eq!(item.duration, Some(201.5));
        assert_eq!(item.album_id.as_deref(), Some("a1"));
        assert!(!item.audiobook && item.playable);
        assert_eq!(item.gain.and_then(|g| g.album), Some(-5.0));
        let other = track.queue_item(&AccountKey::new("https://m.example", "ben"));
        assert!(!item.same_track(&other));
    }
}
