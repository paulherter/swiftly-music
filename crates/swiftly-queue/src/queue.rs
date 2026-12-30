//! What plays and what comes after. Port of `Warteschlange.swift` (`Warteschlange`,
//! `Schlangenstand`).
//!
//! A plain value without playback: the player asks it what comes next and tells it when it is
//! time, so every rule can be tested without a sound. Every entry has its own id: the same song
//! may stand twice in the queue ("play next" on the running song) and then it must be clear
//! which of the two is meant.
//!
//! Differences from Swift, all deliberate: entry ids are a per-queue counter instead of UUIDs
//! (deterministic, no `uuid` dependency); randomness comes in through [`ShuffleRng`]; the start
//! index is a `usize` (clamped to the last entry like Swift clamps an `Int`); songs compare by
//! source and id ([`QueueItem::same_track`]).

use std::collections::{HashMap, HashSet};

use crate::item::QueueItem;

/// Random numbers for shuffling (Swift: `RandomNumberGenerator`).
pub trait ShuffleRng {
    /// A number in `0..bound` (`bound > 0`).
    fn below(&mut self, bound: usize) -> usize;
}

/// SplitMix64: the fixed random of the Swift tests (`FesterZufall`), also fine for real shuffling.
#[derive(Debug, Clone)]
pub struct SplitMix64 {
    state: u64,
}

impl SplitMix64 {
    pub fn new(seed: u64) -> Self {
        Self { state: seed }
    }

    pub fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
}

impl ShuffleRng for SplitMix64 {
    fn below(&mut self, bound: usize) -> usize {
        // Multiply-shift: uniform enough for a shuffle, no modulo bias to speak of.
        ((u128::from(self.next_u64()) * bound as u128) >> 64) as usize
    }
}

/// A SplitMix64 seeded from the operating system (through std's randomised hasher).
#[derive(Debug, Clone)]
pub struct SystemRandom(SplitMix64);

impl SystemRandom {
    pub fn new() -> Self {
        use std::hash::{BuildHasher, Hasher};
        let seed = std::collections::hash_map::RandomState::new()
            .build_hasher()
            .finish();
        Self(SplitMix64::new(seed))
    }
}

impl Default for SystemRandom {
    fn default() -> Self {
        Self::new()
    }
}

impl ShuffleRng for SystemRandom {
    fn below(&mut self, bound: usize) -> usize {
        self.0.below(bound)
    }
}

fn shuffle<T>(items: &mut [T], rng: &mut impl ShuffleRng) {
    for i in (1..items.len()).rev() {
        let j = rng.below(i + 1);
        items.swap(i, j);
    }
}

/// Repeat in three steps like every player: off, then the whole queue, then one song, then off.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Repeat {
    #[default]
    Off,
    All,
    One,
}

impl Repeat {
    /// The step after a tap on the button.
    pub fn next(self) -> Repeat {
        match self {
            Repeat::Off => Repeat::All,
            Repeat::All => Repeat::One,
            Repeat::One => Repeat::Off,
        }
    }
}

/// Identifies one entry of one queue.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct EntryId(pub u64);

#[derive(Debug, Clone, PartialEq)]
pub struct QueueEntry {
    pub id: EntryId,
    pub item: QueueItem,
    /// Nobody chose it: the player added it because the queue ran out.
    pub by_itself: bool,
}

/// An entry [`Queue::remove`] took out and where it stood.
#[derive(Debug, Clone, PartialEq)]
pub struct Removed {
    /// The entry itself, with its id.
    pub entry: QueueEntry,
    /// The entry that stood before it; `None` when it stood first.
    pub after: Option<EntryId>,
    /// Its place in the play order, when `after` is gone by the time of the undo.
    pub index: usize,
}

/// The entries [`Queue::clear_upcoming`] takes out, for an undo ([`Queue::put_back`]).
#[derive(Debug, Clone, PartialEq)]
pub struct Cleared {
    /// In play order, with their ids.
    pub entries: Vec<QueueEntry>,
    /// The entry that ran at the time.
    pub after: EntryId,
    /// The order without shuffling at the time.
    pub origin: Vec<EntryId>,
}

/// What one edit took out of the queue.
#[derive(Debug, Clone, PartialEq)]
pub enum TakenOut {
    /// By [`Queue::remove`].
    One(Removed),
    /// By [`Queue::clear_upcoming`].
    Upcoming(Cleared),
}

impl TakenOut {
    /// The entries, in play order.
    pub fn entries(&self) -> &[QueueEntry] {
        match self {
            TakenOut::One(removed) => std::slice::from_ref(&removed.entry),
            TakenOut::Upcoming(cleared) => &cleared.entries,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Queue {
    entries: Vec<QueueEntry>,
    /// The place of the running entry; `None` for an empty queue.
    position: Option<usize>,
    shuffled: bool,
    /// Holds beyond a refill: whoever switches repeat on wants it for the next album too.
    repeat: Repeat,
    /// The order without shuffling, as ids: where switching shuffle off returns to.
    origin: Vec<EntryId>,
    next_id: u64,
}

impl Queue {
    pub fn new() -> Self {
        Self::default()
    }

    fn fresh(&mut self, item: &QueueItem) -> QueueEntry {
        let id = EntryId(self.next_id);
        self.next_id += 1;
        QueueEntry {
            id,
            item: item.clone(),
            by_itself: false,
        }
    }

    fn fresh_all(&mut self, items: &[QueueItem]) -> Vec<QueueEntry> {
        items.iter().map(|i| self.fresh(i)).collect()
    }

    pub fn entries(&self) -> &[QueueEntry] {
        &self.entries
    }

    pub fn position(&self) -> Option<usize> {
        self.position
    }

    pub fn is_shuffled(&self) -> bool {
        self.shuffled
    }

    pub fn repeat(&self) -> Repeat {
        self.repeat
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn current(&self) -> Option<&QueueEntry> {
        self.position.and_then(|p| self.entries.get(p))
    }

    /// Where "next" leads. At the end with repeat back to the start, but never onto itself:
    /// with one song only there is no next, it starts over ([`Queue::repeats_current`]).
    /// This is also the item to preload.
    pub fn next_entry(&self) -> Option<&QueueEntry> {
        let position = self.position?;
        if self.entries.is_empty() {
            return None;
        }
        if position + 1 < self.entries.len() {
            return self.entries.get(position + 1);
        }
        if self.repeat == Repeat::Off || self.entries.len() <= 1 {
            return None;
        }
        self.entries.first()
    }

    /// Where "back" leads; at the start with repeat to the end.
    pub fn previous_entry(&self) -> Option<&QueueEntry> {
        let position = self.position?;
        if self.entries.is_empty() {
            return None;
        }
        if position > 0 {
            return self.entries.get(position - 1);
        }
        if self.repeat == Repeat::Off || self.entries.len() <= 1 {
            return None;
        }
        self.entries.last()
    }

    /// Whether the running song starts over at its end: with "one", and with "all" when the
    /// queue holds only this song. "Next" by hand still goes to the next one.
    pub fn repeats_current(&self) -> bool {
        self.current().is_some()
            && (self.repeat == Repeat::One
                || (self.repeat == Repeat::All && self.entries.len() == 1))
    }

    /// What comes after the running entry.
    pub fn upcoming(&self) -> &[QueueEntry] {
        match self.position {
            Some(p) => &self.entries[p + 1..],
            None => &[],
        }
    }

    /// What played already.
    pub fn played(&self) -> &[QueueEntry] {
        match self.position {
            Some(p) => &self.entries[..p],
            None => &[],
        }
    }

    // MARK: fill

    /// Refill and start at `start`. Shuffled, the chosen song stands first and the rest follows
    /// in random order: whoever taps a song wants to hear that one. Without a chosen song
    /// (`start == None`, "shuffle" on an album page) the first one is random too.
    pub fn set(
        &mut self,
        items: &[QueueItem],
        start: Option<usize>,
        shuffle_on: bool,
        rng: &mut impl ShuffleRng,
    ) {
        let new = self.fresh_all(items);
        self.origin = new.iter().map(|e| e.id).collect();
        self.shuffled = shuffle_on;
        if new.is_empty() {
            self.entries = Vec::new();
            self.position = None;
            return;
        }
        let begin = start.map(|s| s.min(new.len() - 1));
        if shuffle_on {
            if let Some(begin) = begin {
                let mut rest = new;
                let first = rest.remove(begin);
                shuffle(&mut rest, rng);
                let mut all = vec![first];
                all.extend(rest);
                self.entries = all;
            } else {
                let mut all = new;
                shuffle(&mut all, rng);
                self.entries = all;
            }
            self.position = Some(0);
        } else {
            self.entries = new;
            self.position = Some(begin.unwrap_or(0));
        }
    }

    /// The queue of another device, for showing. The order is the one that device plays in;
    /// `shuffled` is only the switch in the sheet. While the songs stay the same, entries keep
    /// their ids: otherwise "play next" would get new rows at every poll and flicker.
    pub fn mirror(
        &mut self,
        items: &[QueueItem],
        current: Option<usize>,
        shuffled: bool,
        repeat: Repeat,
    ) {
        let same = items.len() == self.entries.len()
            && items
                .iter()
                .zip(&self.entries)
                .all(|(i, e)| i.id == e.item.id);
        if same {
            for (entry, item) in self.entries.iter_mut().zip(items) {
                entry.item = item.clone();
            }
        } else {
            self.entries = self.fresh_all(items);
        }
        self.origin = self.entries.iter().map(|e| e.id).collect();
        self.position = if self.entries.is_empty() {
            None
        } else {
            current.map(|c| c.min(self.entries.len() - 1))
        };
        self.shuffled = shuffled;
        self.repeat = repeat;
    }

    /// A queue read back from storage: `items` in play order, `unshuffled` the order before
    /// shuffling as indices into `items` (what [`Queue::unshuffled_order`] gave), so switching
    /// shuffle off after a restart goes back to the album order. Indices that are out of range
    /// or repeated are dropped, items that are missing hang at the end in play order; an empty
    /// `unshuffled` (an old save without it) means the play order itself.
    pub fn restore(
        items: &[QueueItem],
        unshuffled: &[usize],
        current: Option<usize>,
        shuffled: bool,
        repeat: Repeat,
    ) -> Queue {
        let mut queue = Queue::new();
        queue.entries = queue.fresh_all(items);
        let mut seen = vec![false; items.len()];
        let mut origin = Vec::with_capacity(items.len());
        for &i in unshuffled {
            if i < items.len() && !seen[i] {
                seen[i] = true;
                origin.push(queue.entries[i].id);
            }
        }
        for (i, entry) in queue.entries.iter().enumerate() {
            if !seen[i] {
                origin.push(entry.id);
            }
        }
        queue.origin = origin;
        queue.position = if queue.entries.is_empty() {
            None
        } else {
            current.map(|c| c.min(queue.entries.len() - 1))
        };
        queue.shuffled = shuffled;
        queue.repeat = repeat;
        queue
    }

    /// The order without shuffling as indices into [`Queue::entries`]: what `restore` takes.
    /// Always a permutation of all entries.
    pub fn unshuffled_order(&self) -> Vec<usize> {
        let place: HashMap<EntryId, usize> = self
            .entries
            .iter()
            .enumerate()
            .map(|(i, e)| (e.id, i))
            .collect();
        let mut seen = vec![false; self.entries.len()];
        let mut order = Vec::with_capacity(self.entries.len());
        for id in &self.origin {
            if let Some(&i) = place.get(id)
                && !seen[i]
            {
                seen[i] = true;
                order.push(i);
            }
        }
        // Not in the origin (should not happen): at the end in creation order, as `set_shuffle`.
        let mut rest: Vec<usize> = (0..self.entries.len()).filter(|i| !seen[*i]).collect();
        rest.sort_by_key(|i| self.entries[*i].id);
        order.extend(rest);
        order
    }

    /// Directly after the running entry, in the order given. Also into the unshuffled order,
    /// so they stay "next" after switching shuffle off.
    pub fn play_next(&mut self, items: &[QueueItem]) {
        let new = self.fresh_all(items);
        if new.is_empty() {
            return;
        }
        let Some(position) = self.position else {
            self.origin = new.iter().map(|e| e.id).collect();
            self.entries = new;
            self.position = Some(0);
            return;
        };
        let ids: Vec<EntryId> = new.iter().map(|e| e.id).collect();
        let running = self.current().map(|e| e.id);
        self.entries.splice(position + 1..position + 1, new);
        match running.and_then(|r| self.origin.iter().position(|o| *o == r)) {
            Some(i) => {
                self.origin.splice(i + 1..i + 1, ids);
            }
            None => self.origin.extend(ids),
        }
    }

    /// "Add to queue": behind everything somebody chose, in the order given, and in front of the songs the player added
    /// by itself (see [`QueueEntry::by_itself`]). While one of those plays, the first song chosen comes right behind it.
    pub fn add_to_end(&mut self, items: &[QueueItem]) {
        let new = self.fresh_all(items);
        if new.is_empty() {
            return;
        }
        let running = self.current().map(|e| e.id);
        let own: HashSet<EntryId> = self
            .entries
            .iter()
            .filter(|e| !e.by_itself)
            .map(|e| e.id)
            .collect();
        let behind = |id: &EntryId| Some(*id) == running || own.contains(id);
        let ids: Vec<EntryId> = new.iter().map(|e| e.id).collect();
        // Never in front of the running entry, also when the last chosen song played long ago.
        let place = self
            .entries
            .iter()
            .rposition(|e| behind(&e.id))
            .map_or(0, |i| i + 1);
        self.entries.splice(place..place, new);
        let place = self.origin.iter().rposition(behind).map_or(0, |i| i + 1);
        self.origin.splice(place..place, ids);
        if self.position.is_none() {
            self.position = Some(0);
        }
    }

    /// At the very end, for songs nobody chose.
    pub fn add_by_itself(&mut self, items: &[QueueItem]) {
        let mut new = self.fresh_all(items);
        if new.is_empty() {
            return;
        }
        for entry in &mut new {
            entry.by_itself = true;
        }
        self.origin.extend(new.iter().map(|e| e.id));
        self.entries.extend(new);
        if self.position.is_none() {
            self.position = Some(0);
        }
    }

    /// Takes out what the player added by itself and has not played yet.
    pub fn drop_upcoming_by_itself(&mut self) {
        let from = self.position.map_or(0, |p| p + 1);
        let gone: HashSet<EntryId> = self
            .entries
            .iter()
            .skip(from)
            .filter(|e| e.by_itself)
            .map(|e| e.id)
            .collect();
        self.entries.retain(|e| !gone.contains(&e.id));
        self.origin.retain(|id| !gone.contains(id));
    }

    /// Marks the entries at these places (of [`Queue::entries`]) as added by the player itself, for
    /// a queue that was put back with [`Queue::restore`].
    pub fn mark_by_itself(&mut self, places: impl IntoIterator<Item = usize>) {
        for place in places {
            if let Some(entry) = self.entries.get_mut(place) {
                entry.by_itself = true;
            }
        }
    }

    // MARK: moving on

    /// To the next entry; at the end without repeat `None`, and the position stays.
    pub fn advance(&mut self) -> Option<&QueueEntry> {
        let target = self.next_entry()?.id;
        let i = self.entries.iter().position(|e| e.id == target)?;
        self.position = Some(i);
        self.current()
    }

    /// To the previous entry; at the start without repeat `None`.
    pub fn go_back(&mut self) -> Option<&QueueEntry> {
        let target = self.previous_entry()?.id;
        let i = self.entries.iter().position(|e| e.id == target)?;
        self.position = Some(i);
        self.current()
    }

    /// Moves on to the next song that is playable (without network: the downloaded ones).
    /// Counted like [`Queue::advance`], so with repeat past the end, but never in a circle:
    /// if there is none, the position stays and the result is `None`.
    pub fn advance_to_playable(
        &mut self,
        playable: impl Fn(&QueueItem) -> bool,
    ) -> Option<&QueueEntry> {
        let start = self.position?;
        let mut probe = self.clone();
        for _ in 0..self.entries.len() {
            let Some(ok) = probe.advance().map(|e| playable(&e.item)) else {
                break;
            };
            if probe.position == Some(start) {
                break;
            }
            if ok {
                self.position = probe.position;
                return self.current();
            }
        }
        None
    }

    /// [`Queue::advance_to_playable`] with the `playable` flag of the items.
    pub fn advance_to_flagged(&mut self) -> Option<&QueueEntry> {
        self.advance_to_playable(|i| i.playable)
    }

    // MARK: repeat

    pub fn set_repeat(&mut self, repeat: Repeat) {
        self.repeat = repeat;
    }

    /// A tap on the button: off, all, one, off.
    pub fn cycle_repeat(&mut self) {
        self.repeat = self.repeat.next();
    }

    pub fn jump_to(&mut self, id: EntryId) -> Option<&QueueEntry> {
        let i = self.entries.iter().position(|e| e.id == id)?;
        self.position = Some(i);
        self.current()
    }

    // MARK: change

    /// Takes an entry out. Not the running one: that goes through [`Queue::advance`], or the
    /// player would have nothing left to play.
    /// What [`Queue::remove`] would take out for `id` and where it stands now; `None` for the
    /// running entry and for an unknown id.
    pub fn removal_of(&self, id: EntryId) -> Option<Removed> {
        let i = self.entries.iter().position(|e| e.id == id)?;
        if Some(i) == self.position {
            return None;
        }
        Some(Removed {
            entry: self.entries[i].clone(),
            after: i.checked_sub(1).map(|j| self.entries[j].id),
            index: i,
        })
    }

    /// Returns what it took out, so a caller can offer an undo ([`Queue::reinsert`]).
    pub fn remove(&mut self, id: EntryId) -> Option<Removed> {
        let removed = self.removal_of(id)?;
        self.entries.remove(removed.index);
        self.origin.retain(|o| *o != id);
        if let Some(position) = self.position
            && removed.index < position
        {
            self.position = Some(position - 1);
        }
        Some(removed)
    }

    /// Moves an upcoming entry to another place among the upcoming ones (`to` counts from the
    /// first upcoming, 0 = next).
    pub fn move_entry(&mut self, id: EntryId, to: i64) {
        let Some(position) = self.position else {
            return;
        };
        let Some(i) = self.entries.iter().position(|e| e.id == id) else {
            return;
        };
        if i <= position {
            return;
        }
        let entry = self.entries.remove(i);
        let lowest = position as i64 + 1;
        let place = lowest
            .saturating_add(to)
            .clamp(lowest, self.entries.len() as i64) as usize;
        self.entries.insert(place, entry);
        // Not shuffled: the play order is the original order, so switching shuffle on and off
        // again must not undo the move.
        if !self.shuffled {
            self.origin = self.entries.iter().map(|e| e.id).collect();
        }
    }

    /// Puts an entry that [`Queue::remove`] took out back, with its id: right behind `after`
    /// (the entry that stood before it), or at `index` when that one is gone too. In the
    /// original order it goes behind the same neighbour, else at the end.
    pub fn reinsert(&mut self, removed: Removed) {
        let Removed {
            entry,
            after,
            index,
        } = removed;
        if self.entries.iter().any(|e| e.id == entry.id) {
            return;
        }
        let place = match after.and_then(|a| self.entries.iter().position(|e| e.id == a)) {
            Some(i) => i + 1,
            None if after.is_some() => index.min(self.entries.len()),
            None => 0,
        };
        let id = entry.id;
        self.entries.insert(place, entry);
        match self.position {
            Some(position) if place <= position => self.position = Some(position + 1),
            Some(_) => {}
            None => self.position = Some(0),
        }
        let at = after
            .and_then(|a| self.origin.iter().position(|o| *o == a))
            .map(|i| i + 1);
        match at {
            Some(i) => self.origin.insert(i, id),
            None if after.is_none() => self.origin.insert(0, id),
            None => self.origin.push(id),
        }
    }

    /// What [`Queue::clear_upcoming`] would take out; `None` when nothing is upcoming.
    pub fn clearing(&self) -> Option<Cleared> {
        let position = self.position?;
        let entries = self.entries.get(position + 1..)?.to_vec();
        if entries.is_empty() {
            return None;
        }
        Some(Cleared {
            entries,
            after: self.entries[position].id,
            origin: self.origin.clone(),
        })
    }

    /// Puts cleared entries back, with their ids: behind the entry that ran then, and never before
    /// the one that runs now. What was added since comes after them.
    pub fn put_back(&mut self, cleared: Cleared) {
        let Cleared {
            mut entries,
            after,
            origin,
        } = cleared;
        let here: HashSet<EntryId> = self.entries.iter().map(|e| e.id).collect();
        entries.retain(|e| !here.contains(&e.id));
        let rank: HashMap<EntryId, usize> =
            origin.iter().enumerate().map(|(i, id)| (*id, i)).collect();
        if !self.shuffled {
            // Shuffle may have been switched off since.
            entries.sort_by_key(|e| rank.get(&e.id).copied().unwrap_or(usize::MAX));
        }
        let behind = |id: EntryId| self.entries.iter().position(|e| e.id == id);
        let place = behind(after)
            .max(self.position)
            .map_or(self.entries.len(), |i| i + 1);
        let ids: Vec<EntryId> = entries.iter().map(|e| e.id).collect();
        self.entries.splice(place..place, entries);
        if self.position.is_none() && !self.entries.is_empty() {
            self.position = Some(0);
        }
        if self.shuffled {
            // The original order as it was, what is new since at its end.
            self.origin.extend(ids);
            self.origin
                .sort_by_key(|id| rank.get(id).copied().unwrap_or(usize::MAX));
        } else {
            self.origin = self.entries.iter().map(|e| e.id).collect();
        }
    }

    /// Empties everything after the running entry.
    pub fn clear_upcoming(&mut self) {
        let Some(position) = self.position else {
            return;
        };
        let gone: HashSet<EntryId> = self.entries[position + 1..].iter().map(|e| e.id).collect();
        self.entries.truncate(position + 1);
        self.origin.retain(|o| !gone.contains(o));
    }

    // MARK: shuffle

    /// Shuffle on or off without the running song breaking off.
    ///
    /// On: only what still comes is shuffled; what played stays, and songs nobody chose stay behind the chosen ones. Off: back to the original
    /// order, and it goes on with the song that follows the running one there, like the big
    /// players do.
    pub fn set_shuffle(&mut self, on: bool, rng: &mut impl ShuffleRng) {
        if on == self.shuffled {
            return;
        }
        self.shuffled = on;
        let Some(position) = self.position else {
            return;
        };
        if on {
            let upcoming = &mut self.entries[position + 1..];
            upcoming.sort_by_key(|e| e.by_itself);
            let chosen = upcoming.partition_point(|e| !e.by_itself);
            let (chosen, by_itself) = upcoming.split_at_mut(chosen);
            shuffle(chosen, rng);
            shuffle(by_itself, rng);
        } else {
            let Some(running) = self.current().map(|e| e.id) else {
                return;
            };
            let mut by_id: HashMap<EntryId, QueueEntry> = HashMap::new();
            for e in self.entries.drain(..) {
                by_id.entry(e.id).or_insert(e);
            }
            let mut ordered: Vec<QueueEntry> = Vec::new();
            for id in &self.origin {
                if let Some(e) = by_id.remove(id) {
                    ordered.push(e);
                }
            }
            // What is missing in the origin (should not happen) hangs at the end, in creation
            // order (Swift: in the order it had).
            let mut rest: Vec<QueueEntry> = by_id.into_values().collect();
            rest.sort_by_key(|e| e.id);
            ordered.extend(rest);
            self.entries = ordered;
            self.position = Some(
                self.entries
                    .iter()
                    .position(|e| e.id == running)
                    .unwrap_or(0),
            );
        }
    }

    /// Replaces a song wherever it stands, for example after the favourite was toggled. Entry
    /// ids and the position stay.
    pub fn update(&mut self, item: &QueueItem) {
        for entry in &mut self.entries {
            if entry.item.same_track(item) {
                entry.item = item.clone();
            }
        }
    }
}

/// The queue with its place, to store, so that after a restart the same song waits at the same
/// place (Swift: `Schlangenstand`). Serialisation is the storage layer's business.
#[derive(Debug, Clone, PartialEq)]
pub struct SavedQueue {
    pub queue: Queue,
    /// Seconds into the running song.
    pub position_secs: f64,
    /// Where the queue came from (opaque key of the collection), if known.
    pub origin: Option<String>,
    /// Unix seconds when it was saved.
    pub time: f64,
}

impl SavedQueue {
    /// Whether restoring is worth it: there is a running song.
    pub fn is_restorable(&self) -> bool {
        self.queue.current().is_some()
    }

    /// The place where it goes on. Shortly before the end of a song rather from the start:
    /// otherwise it would be over right after a tap on play.
    pub fn resume_at(&self) -> f64 {
        if self.position_secs <= 1.0 {
            return 0.0;
        }
        if let Some(duration) = self.queue.current().and_then(|e| e.item.duration)
            && self.position_secs > duration - 5.0
        {
            return 0.0;
        }
        self.position_secs
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song(id: &str) -> QueueItem {
        QueueItem::new("s", id).with_duration(200.0)
    }

    fn five() -> Vec<QueueItem> {
        ["a", "b", "c", "d", "e"].iter().map(|i| song(i)).collect()
    }

    fn ids(q: &Queue) -> Vec<String> {
        q.entries().iter().map(|e| e.item.id.clone()).collect()
    }

    fn id_of(e: Option<&QueueEntry>) -> Option<&str> {
        e.map(|e| e.item.id.as_str())
    }

    fn rng(seed: u64) -> SplitMix64 {
        SplitMix64::new(seed)
    }

    fn filled(start: usize) -> Queue {
        let mut q = Queue::new();
        q.set(&five(), Some(start), false, &mut rng(1));
        q
    }

    #[test]
    fn set_and_start_at_a_song() {
        let q = filled(2);
        assert_eq!(id_of(q.current()), Some("c"));
        assert_eq!(id_of(q.next_entry()), Some("d"));
        assert_eq!(id_of(q.previous_entry()), Some("b"));
        let up: Vec<_> = q.upcoming().iter().map(|e| e.item.id.as_str()).collect();
        assert_eq!(up, ["d", "e"]);
        let played: Vec<_> = q.played().iter().map(|e| e.item.id.as_str()).collect();
        assert_eq!(played, ["a", "b"]);
    }

    #[test]
    fn shuffled_the_chosen_song_stands_first_the_rest_in_another_order() {
        let mut g = rng(7);
        let mut q = Queue::new();
        q.set(&five(), Some(3), true, &mut g);
        assert_eq!(id_of(q.current()), Some("d"));
        assert_eq!(q.position(), Some(0));
        let mut sorted = ids(&q);
        sorted.sort();
        assert_eq!(sorted, ["a", "b", "c", "d", "e"]);
        assert!(q.is_shuffled());
    }

    #[test]
    fn shuffle_without_a_start_song_is_fully_random_but_complete() {
        let mut q = Queue::new();
        q.set(&five(), None, true, &mut rng(11));
        let mut sorted = ids(&q);
        sorted.sort();
        assert_eq!(sorted, ["a", "b", "c", "d", "e"]);
        assert_eq!(q.position(), Some(0));
    }

    #[test]
    fn at_the_end_the_position_stays_and_at_the_start_too() {
        let mut q = filled(4);
        assert!(q.advance().is_none());
        assert_eq!(id_of(q.current()), Some("e"));
        let mut q = filled(0);
        assert!(q.go_back().is_none());
        assert_eq!(id_of(q.current()), Some("a"));
        assert_eq!(id_of(q.advance()), Some("b"));
    }

    #[test]
    fn an_empty_list_gives_an_empty_queue() {
        let mut q = Queue::new();
        q.set(&[], Some(0), false, &mut rng(1));
        assert!(q.is_empty());
        assert!(q.current().is_none());
        assert!(q.advance().is_none());
    }

    #[test]
    fn play_next_stands_right_behind_the_running_one_in_the_given_order() {
        let mut q = filled(1);
        q.play_next(&[song("x"), song("y")]);
        assert_eq!(ids(&q), ["a", "b", "x", "y", "c", "d", "e"]);
        assert_eq!(id_of(q.next_entry()), Some("x"));
    }

    #[test]
    fn the_same_song_may_stand_twice() {
        let mut q = filled(0);
        q.play_next(&[song("a")]);
        assert_eq!(&ids(&q)[..2], ["a", "a"]);
        assert_ne!(q.entries()[0].id, q.entries()[1].id);
    }

    #[test]
    fn add_to_end_also_into_an_empty_queue() {
        let mut q = Queue::new();
        q.add_to_end(&[song("x")]);
        assert_eq!(id_of(q.current()), Some("x"));
        q.add_to_end(&[song("y")]);
        assert_eq!(ids(&q), ["x", "y"]);
    }

    /// "a b" chosen, "x y z" added by the player.
    fn topped_up() -> Queue {
        let mut q = Queue::new();
        q.set(&[song("a"), song("b")], Some(0), false, &mut rng(1));
        q.add_by_itself(&[song("x"), song("y"), song("z")]);
        q
    }

    fn id_named(q: &Queue, name: &str) -> EntryId {
        q.entries().iter().find(|e| e.item.id == name).unwrap().id
    }

    #[test]
    fn chosen_songs_come_before_the_ones_nobody_chose_in_the_order_of_adding() {
        let mut q = topped_up();
        q.add_to_end(&[song("c"), song("d")]);
        q.add_to_end(&[song("e")]);
        assert_eq!(ids(&q), ["a", "b", "c", "d", "e", "x", "y", "z"]);
        // "Play next" stays in front of them.
        q.play_next(&[song("n")]);
        q.add_to_end(&[song("f")]);
        assert_eq!(ids(&q), ["a", "n", "b", "c", "d", "e", "f", "x", "y", "z"]);
    }

    #[test]
    fn a_chosen_song_follows_the_running_one_that_nobody_chose() {
        let mut q = topped_up();
        q.jump_to(id_named(&q, "y"));
        q.add_to_end(&[song("c")]);
        q.add_to_end(&[song("d")]);
        assert_eq!(ids(&q), ["a", "b", "x", "y", "c", "d", "z"]);
        assert_eq!(id_of(q.current()), Some("y"));
        assert_eq!(id_of(q.next_entry()), Some("c"));
    }

    #[test]
    fn an_order_made_by_hand_stays() {
        let mut q = topped_up();
        q.move_entry(id_named(&q, "z"), 0);
        q.move_entry(id_named(&q, "y"), 2);
        assert_eq!(ids(&q), ["a", "z", "b", "y", "x"]);
        q.add_to_end(&[song("c")]);
        assert_eq!(ids(&q), ["a", "z", "b", "c", "y", "x"]);
    }

    #[test]
    fn shuffled_the_chosen_songs_still_come_first_and_the_old_order_returns() {
        for seed in 0..20 {
            let mut q = topped_up();
            q.set_shuffle(true, &mut rng(seed));
            q.add_to_end(&[song("c")]);
            assert_eq!(ids(&q)[..3], ["a", "b", "c"]);
            q.set_shuffle(false, &mut rng(seed));
            assert_eq!(ids(&q), ["a", "b", "c", "x", "y", "z"]);
        }
        // Several chosen ones are mixed among themselves only.
        for seed in 0..20 {
            let mut q = topped_up();
            q.add_to_end(&[song("c"), song("d")]);
            q.set_shuffle(true, &mut rng(seed));
            let mut chosen = ids(&q)[1..4].to_vec();
            chosen.sort();
            assert_eq!(chosen, ["b", "c", "d"]);
        }
    }

    #[test]
    fn repeat_goes_round_with_the_added_song_in_its_place() {
        let mut q = topped_up();
        q.set_repeat(Repeat::All);
        q.jump_to(id_named(&q, "z"));
        q.add_to_end(&[song("c")]);
        assert_eq!(ids(&q), ["a", "b", "x", "y", "z", "c"]);
        let round: Vec<String> = (0..3)
            .filter_map(|_| q.advance().map(|e| e.item.id.clone()))
            .collect();
        assert_eq!(round, ["c", "a", "b"]);
        let mut q = topped_up();
        q.set_repeat(Repeat::One);
        q.add_to_end(&[song("c")]);
        assert!(q.repeats_current());
        assert_eq!(ids(&q)[..3], ["a", "b", "c"]);
    }

    #[test]
    fn remove_moves_the_position_but_not_the_running_entry() {
        let mut q = filled(2);
        let first = q.entries()[0].id;
        q.remove(first);
        assert_eq!(id_of(q.current()), Some("c"));
        assert_eq!(q.position(), Some(1));
        let running = q.current().map(|e| e.id).unwrap();
        q.remove(running);
        assert_eq!(q.current().map(|e| e.id), Some(running));
    }

    #[test]
    fn move_among_the_upcoming() {
        let mut q = filled(0);
        let e = q.entries()[4].id;
        q.move_entry(e, 0);
        assert_eq!(ids(&q), ["a", "e", "b", "c", "d"]);
        q.move_entry(e, 99);
        assert_eq!(ids(&q), ["a", "b", "c", "d", "e"]);
        // Already played ones stay where they are.
        q.advance();
        q.advance();
        let played = q.entries()[0].id;
        q.move_entry(played, 0);
        assert_eq!(ids(&q), ["a", "b", "c", "d", "e"]);
    }

    /// Shuffle off: the original order, and on behind the running song.
    fn play_ids(q: &Queue) -> Vec<String> {
        ids(q)
    }

    #[test]
    fn a_move_before_the_end_keeps_the_running_entry_and_clamps_to_the_upcoming() {
        let mut q = filled(1);
        let running = q.current().map(|e| e.id);
        let e = q.entries()[4].id;
        q.move_entry(e, 0);
        assert_eq!(play_ids(&q), ["a", "b", "e", "c", "d"]);
        assert_eq!(q.current().map(|x| x.id), running);
        // Before the running one is held right behind it; an entry that played does not move.
        q.move_entry(e, -5);
        assert_eq!(play_ids(&q), ["a", "b", "e", "c", "d"]);
        let played = q.entries()[0].id;
        q.move_entry(played, 2);
        assert_eq!(play_ids(&q), ["a", "b", "e", "c", "d"]);
        let first_upcoming = q.entries()[2].id;
        q.move_entry(first_upcoming, 99);
        assert_eq!(play_ids(&q), ["a", "b", "c", "d", "e"]);
    }

    #[test]
    fn a_move_without_shuffle_is_part_of_the_original_order() {
        let mut q = filled(0);
        let e = q.entries()[4].id;
        q.move_entry(e, 0);
        q.set_shuffle(true, &mut rng(3));
        q.set_shuffle(false, &mut rng(3));
        assert_eq!(play_ids(&q), ["a", "e", "b", "c", "d"]);
    }

    #[test]
    fn a_move_while_shuffled_leaves_the_original_order_alone() {
        let mut q = filled(0);
        q.set_shuffle(true, &mut rng(5));
        let last = q.entries()[4].id;
        q.move_entry(last, 0);
        assert_eq!(q.entries()[1].id, last);
        q.set_shuffle(false, &mut rng(5));
        assert_eq!(play_ids(&q), ["a", "b", "c", "d", "e"]);
    }

    #[test]
    fn a_removed_entry_returns_with_its_id_behind_the_same_neighbour() {
        let mut q = filled(2);
        let before: Vec<EntryId> = q.entries().iter().map(|e| e.id).collect();
        // An upcoming one.
        let removed = q.remove(before[3]).expect("removed");
        assert_eq!(play_ids(&q), ["a", "b", "c", "e"]);
        q.reinsert(removed);
        assert_eq!(play_ids(&q), ["a", "b", "c", "d", "e"]);
        assert_eq!(q.entries()[3].id, before[3]);
        // A played one: the position moves with it.
        let removed = q.remove(before[0]).expect("removed");
        assert_eq!(q.position(), Some(1));
        q.reinsert(removed);
        assert_eq!(q.position(), Some(2));
        assert_eq!(id_of(q.current()), Some("c"));
        assert_eq!(play_ids(&q), ["a", "b", "c", "d", "e"]);
        // The running one cannot be removed.
        assert!(q.removal_of(before[2]).is_none());
        assert!(q.remove(before[2]).is_none());
    }

    #[test]
    fn a_cleared_queue_returns_whole_with_its_ids() {
        let mut q = filled(1);
        let before = q.clone();
        let cleared = q.clearing().expect("upcoming");
        q.clear_upcoming();
        assert_eq!(play_ids(&q), ["a", "b"]);
        assert!(q.clearing().is_none());
        q.put_back(cleared.clone());
        assert_eq!(q, before);
        // Twice doubles nothing.
        q.put_back(cleared);
        assert_eq!(q, before);
    }

    #[test]
    fn a_cleared_shuffled_queue_returns_shuffled_and_keeps_its_original_order() {
        let mut q = filled(0);
        q.set_shuffle(true, &mut rng(5));
        let before = q.clone();
        let cleared = q.clearing().expect("upcoming");
        q.clear_upcoming();
        q.put_back(cleared.clone());
        assert_eq!(q, before);
        // Shuffle went off before the undo: they come in the original order.
        q.clear_upcoming();
        q.set_shuffle(false, &mut rng(5));
        q.put_back(cleared);
        assert_eq!(play_ids(&q), ["a", "b", "c", "d", "e"]);
    }

    #[test]
    fn cleared_songs_come_behind_the_running_one_and_before_what_was_added_since() {
        let mut q = filled(1);
        let cleared = q.clearing().expect("upcoming");
        q.clear_upcoming();
        let x = QueueItem {
            id: "x".to_owned(),
            ..q.entries()[0].item.clone()
        };
        q.add_to_end(std::slice::from_ref(&x));
        q.put_back(cleared.clone());
        assert_eq!(play_ids(&q), ["a", "b", "c", "d", "e", "x"]);
        // The added song runs already: they are still to come, not played.
        q.clear_upcoming();
        q.add_to_end(&[x]);
        let added = q.entries()[2].id;
        q.jump_to(added);
        q.put_back(cleared);
        assert_eq!(play_ids(&q), ["a", "b", "x", "c", "d", "e"]);
        assert_eq!(q.position(), Some(2));
    }

    #[test]
    fn a_reinsert_falls_back_to_the_index_when_the_neighbour_is_gone_and_never_doubles() {
        let mut q = filled(0);
        let ids_now: Vec<EntryId> = q.entries().iter().map(|e| e.id).collect();
        let removed = q.remove(ids_now[3]).expect("removed");
        q.remove(ids_now[2]);
        q.reinsert(removed.clone());
        // Its index (3) is past the end of the shorter list: it goes last.
        assert_eq!(play_ids(&q), ["a", "b", "e", "d"]);
        q.reinsert(removed);
        assert_eq!(play_ids(&q), ["a", "b", "e", "d"], "already there");
        // The first entry of a queue: back to the front.
        let mut q = filled(2);
        let first = q.entries()[0].id;
        let removed = q.remove(first).expect("removed");
        q.reinsert(removed);
        assert_eq!(play_ids(&q), ["a", "b", "c", "d", "e"]);
        assert_eq!(q.position(), Some(2));
        // Shuffled, then shuffle off: the entry is in the original order too.
        q.set_shuffle(true, &mut rng(9));
        let victim = q.entries()[3].id;
        let removed = q.remove(victim).expect("removed");
        q.reinsert(removed);
        q.set_shuffle(false, &mut rng(9));
        assert_eq!(play_ids(&q), ["a", "b", "c", "d", "e"]);
    }

    #[test]
    fn shuffle_on_and_off_lets_the_running_song_play_on() {
        let mut g = rng(3);
        let mut q = filled(1);
        q.play_next(&[song("x")]);
        q.set_shuffle(true, &mut g);
        assert_eq!(id_of(q.current()), Some("b"));
        let played: Vec<_> = q.played().iter().map(|e| e.item.id.as_str()).collect();
        assert_eq!(played, ["a"]);
        let mut up: Vec<_> = q.upcoming().iter().map(|e| e.item.id.clone()).collect();
        up.sort();
        assert_eq!(up, ["c", "d", "e", "x"]);
        q.advance();
        let now = q.current().map(|e| e.item.id.clone());
        q.set_shuffle(false, &mut g);
        assert_eq!(ids(&q), ["a", "b", "x", "c", "d", "e"]);
        assert_eq!(q.current().map(|e| e.item.id.clone()), now);
    }

    #[test]
    fn what_comes_can_be_cleared() {
        let mut q = filled(1);
        q.clear_upcoming();
        assert_eq!(ids(&q), ["a", "b"]);
        assert!(q.next_entry().is_none());
    }

    #[test]
    fn a_changed_song_is_replaced_everywhere_ids_stay() {
        let mut q = filled(0);
        let id = q.entries()[2].id;
        let mut new = song("c");
        new.duration = Some(99.0);
        q.update(&new);
        assert_eq!(q.entries()[2].item.duration, Some(99.0));
        assert_eq!(q.entries()[2].id, id);
    }

    #[test]
    fn repeat_cycles_off_all_one_off() {
        let mut q = Queue::new();
        assert_eq!(q.repeat(), Repeat::Off);
        q.cycle_repeat();
        assert_eq!(q.repeat(), Repeat::All);
        q.cycle_repeat();
        assert_eq!(q.repeat(), Repeat::One);
        q.cycle_repeat();
        assert_eq!(q.repeat(), Repeat::Off);
    }

    #[test]
    fn repeat_all_at_the_end_back_to_the_front_at_the_start_back_to_the_end() {
        let mut q = filled(4);
        assert!(q.next_entry().is_none());
        q.set_repeat(Repeat::All);
        assert_eq!(id_of(q.next_entry()), Some("a"));
        assert!(!q.repeats_current());
        assert_eq!(id_of(q.advance()), Some("a"));
        assert_eq!(q.position(), Some(0));
        assert_eq!(id_of(q.previous_entry()), Some("e"));
        assert_eq!(id_of(q.go_back()), Some("e"));
    }

    #[test]
    fn repeat_one_restarts_the_running_one_but_next_goes_on() {
        let mut q = filled(1);
        q.set_repeat(Repeat::One);
        assert!(q.repeats_current());
        assert_eq!(id_of(q.next_entry()), Some("c"));
        assert_eq!(id_of(q.advance()), Some("c"));
        assert!(q.repeats_current());
    }

    #[test]
    fn a_single_song_with_all_repeats_itself_without_pointing_at_itself() {
        let mut q = Queue::new();
        q.set(&[song("a")], Some(0), false, &mut rng(1));
        q.set_repeat(Repeat::All);
        assert!(q.next_entry().is_none());
        assert!(q.previous_entry().is_none());
        assert!(q.repeats_current());
        q.set_repeat(Repeat::Off);
        assert!(!q.repeats_current());
    }

    #[test]
    fn repeat_holds_beyond_a_refill_and_shuffling() {
        let mut q = Queue::new();
        q.set_repeat(Repeat::All);
        q.set(&five(), Some(0), false, &mut rng(1));
        q.set_shuffle(true, &mut rng(2));
        assert_eq!(q.repeat(), Repeat::All);
        assert!(q.is_shuffled());
    }

    #[test]
    fn an_empty_queue_repeats_nothing() {
        let mut q = Queue::new();
        q.set_repeat(Repeat::One);
        assert!(!q.repeats_current());
        assert!(q.next_entry().is_none());
        assert!(q.advance().is_none());
    }

    #[test]
    fn mirror_keeps_the_entries_while_the_songs_are_the_same() {
        let items: Vec<_> = ["a", "b", "c"].iter().map(|i| song(i)).collect();
        let mut q = Queue::new();
        q.mirror(&items, Some(0), true, Repeat::All);
        let before: Vec<_> = q.entries().iter().map(|e| e.id).collect();
        assert_eq!(id_of(q.current()), Some("a"));
        assert!(q.is_shuffled());
        assert_eq!(q.repeat(), Repeat::All);
        q.mirror(&items, Some(2), false, Repeat::Off);
        let same: Vec<_> = q.entries().iter().map(|e| e.id).collect();
        assert_eq!(same, before);
        assert_eq!(id_of(q.current()), Some("c"));
        q.mirror(&items[..2], Some(1), false, Repeat::Off);
        let changed: Vec<_> = q.entries().iter().map(|e| e.id).collect();
        assert_ne!(changed, before[..2].to_vec());
        q.mirror(&[], Some(0), false, Repeat::Off);
        assert!(q.current().is_none());
    }

    // Saved queue over a restart (Swift: SchlangenstandTests).

    #[test]
    fn saved_queue_keeps_order_place_shuffle_and_repeat() {
        let mut g = rng(3);
        let mut q = Queue::new();
        q.set(&five(), Some(1), true, &mut g);
        q.set_repeat(Repeat::All);
        let stand = SavedQueue {
            queue: q,
            position_secs: 42.0,
            origin: None,
            time: 0.0,
        };
        let back = stand.clone();
        assert_eq!(back, stand);
        assert_eq!(id_of(back.queue.current()), Some("b"));
        assert!(back.queue.is_shuffled());
        assert_eq!(back.queue.repeat(), Repeat::All);
        assert_eq!(back.resume_at(), 42.0);
        // Switching shuffle off finds the old order again.
        let mut plain = back.queue.clone();
        plain.set_shuffle(false, &mut g);
        assert_eq!(ids(&plain), ["a", "b", "c", "d", "e"]);
        assert_eq!(id_of(plain.current()), Some("b"));
    }

    #[test]
    fn a_restored_queue_goes_back_to_the_old_order_when_shuffle_goes_off() {
        let mut g = rng(11);
        let mut q = Queue::new();
        q.set(&five(), Some(2), true, &mut g);
        let items: Vec<QueueItem> = q.entries().iter().map(|e| e.item.clone()).collect();
        let mut back = Queue::restore(
            &items,
            &q.unshuffled_order(),
            q.position(),
            q.is_shuffled(),
            q.repeat(),
        );
        assert_eq!(ids(&back), ids(&q));
        assert!(back.is_shuffled());
        back.set_shuffle(false, &mut g);
        assert_eq!(ids(&back), ["a", "b", "c", "d", "e"]);
        assert_eq!(id_of(back.current()), Some("c"));
    }

    #[test]
    fn restore_without_an_old_order_or_with_a_broken_one_stays_complete() {
        let items = five();
        let plain = Queue::restore(&items, &[], Some(1), false, Repeat::Off);
        assert_eq!(plain.unshuffled_order(), [0, 1, 2, 3, 4]);
        let broken = Queue::restore(&items, &[3, 3, 9, 1], Some(9), true, Repeat::One);
        assert_eq!(broken.unshuffled_order(), [3, 1, 0, 2, 4]);
        assert_eq!(broken.position(), Some(4));
        assert!(
            Queue::restore(&[], &[1], Some(0), false, Repeat::Off)
                .current()
                .is_none()
        );
    }

    #[test]
    fn shortly_before_the_end_it_starts_over_an_empty_queue_is_not_worth_it() {
        let q = filled(0);
        let at = |secs: f64, queue: &Queue| SavedQueue {
            queue: queue.clone(),
            position_secs: secs,
            origin: None,
            time: 0.0,
        };
        assert_eq!(at(198.0, &q).resume_at(), 0.0);
        assert_eq!(at(0.5, &q).resume_at(), 0.0);
        assert!(!at(0.0, &Queue::new()).is_restorable());
        assert!(at(0.0, &q).is_restorable());
    }

    // Without network (Swift: OhneNetzTests).

    #[test]
    fn next_skips_what_is_not_loaded() {
        let mut q = filled(0);
        let loaded: HashSet<&str> = ["d"].into();
        let got = q.advance_to_playable(|i| loaded.contains(i.id.as_str()));
        assert_eq!(id_of(got), Some("d"));
        assert_eq!(q.position(), Some(3));
    }

    #[test]
    fn without_a_playable_song_the_position_stays_with_repeat_it_goes_past_the_end() {
        let mut q = filled(2);
        assert!(q.advance_to_playable(|i| i.id == "a").is_none());
        assert_eq!(q.position(), Some(2));
        q.set_repeat(Repeat::All);
        assert_eq!(id_of(q.advance_to_playable(|i| i.id == "a")), Some("a"));
        // Never in a circle back onto the running one.
        assert!(q.advance_to_playable(|i| i.id == "a").is_none());
        assert_eq!(q.position(), Some(0));
    }

    #[test]
    fn the_playable_flag_is_the_default_predicate() {
        let mut items = five();
        items[1].playable = false;
        items[2].playable = false;
        let mut q = Queue::new();
        q.set(&items, Some(0), false, &mut rng(1));
        assert_eq!(id_of(q.advance_to_flagged()), Some("d"));
    }

    #[test]
    fn same_ids_of_different_accounts_are_different_tracks() {
        let mut q = Queue::new();
        q.set(
            &[QueueItem::new("acc1", "a"), QueueItem::new("acc2", "a")],
            Some(0),
            false,
            &mut rng(1),
        );
        let mut changed = QueueItem::new("acc2", "a");
        changed.duration = Some(5.0);
        q.update(&changed);
        assert_eq!(q.entries()[0].item.duration, None);
        assert_eq!(q.entries()[1].item.duration, Some(5.0));
    }

    mod props {
        use super::*;
        use proptest::prelude::*;

        proptest! {
            /// Save and load keep the shuffled order, and shuffle off finds the original again.
            #[test]
            fn restore_then_unshuffle_gives_the_original_order(
                count in 1usize..40,
                start in proptest::option::of(0usize..50),
                seed in any::<u64>(),
                steps in 0usize..6,
            ) {
                let items: Vec<QueueItem> =
                    (0..count).map(|i| song(&format!("t{i}"))).collect();
                let original: Vec<String> = items.iter().map(|i| i.id.clone()).collect();
                let mut g = rng(seed);
                let mut q = Queue::new();
                q.set(&items, start, true, &mut g);
                for _ in 0..steps {
                    q.advance();
                }
                let play: Vec<QueueItem> = q.entries().iter().map(|e| e.item.clone()).collect();
                let mut back = Queue::restore(
                    &play,
                    &q.unshuffled_order(),
                    q.position(),
                    q.is_shuffled(),
                    q.repeat(),
                );
                prop_assert_eq!(ids(&back), ids(&q));
                prop_assert_eq!(back.position(), q.position());
                let running = id_of(back.current()).map(str::to_owned);
                back.set_shuffle(false, &mut g);
                prop_assert_eq!(ids(&back), original);
                prop_assert_eq!(id_of(back.current()).map(str::to_owned), running);
            }
        }
    }
}
