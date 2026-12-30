//! The rules of the start page (`Startregeln.swift`): "recently heard", the NEW badge and the
//! instant-mix suggestions.

use std::collections::{HashMap, HashSet};

use crate::model::{Album, AlbumKind, CollectionKind, CollectionRef, ImageRef, UnixMillis};

/// **"Recently heard": eight collections, newest first.**
///
/// The own list knows what was played from on this device, also artists and playlists the server
/// does not report that way. The server knows the albums that played on other devices. Both
/// together, by time.
pub struct RecentlyHeard;

impl RecentlyHeard {
    /// So many are shown.
    pub const COUNT: usize = 8;
    /// So many the device remembers: more than shown, so that after a switch to another account
    /// not everything has to be refilled at once.
    pub const REMEMBERED: usize = 40;

    /// **What belongs in: albums, playlists, artists**. No singles, no EPs, no
    /// audiobooks, and single tracks never. An entry is made only when the collection itself was
    /// started (Play or Shuffle on its page or tile); the call site decides that, not this rule.
    ///
    /// `kind` is what else is known about the album, for entries that do not carry their kind yet.
    pub fn counts(reference: &CollectionRef, kind: Option<AlbumKind>) -> bool {
        match reference.kind {
            CollectionKind::Artist | CollectionKind::Playlist => true,
            CollectionKind::Audiobook => false,
            CollectionKind::Album => {
                let k = reference.album_kind.or(kind);
                k != Some(AlbumKind::Single) && k != Some(AlbumKind::Ep)
            }
        }
    }

    /// Takes out what does not belong, for entries from before, when loading.
    pub fn cleaned(
        list: &[CollectionRef],
        kind: impl Fn(&CollectionRef) -> Option<AlbumKind>,
    ) -> Vec<CollectionRef> {
        list.iter()
            .filter(|r| Self::counts(r, kind(r)))
            .cloned()
            .collect()
    }

    /// Puts a collection first; if it is already there it moves to the front. What does not belong
    /// stays out.
    pub fn remember(new: CollectionRef, list: &[CollectionRef]) -> Vec<CollectionRef> {
        if !Self::counts(&new, None) {
            return list.to_vec();
        }
        let key = new.key();
        let mut result: Vec<CollectionRef> = vec![new];
        result.extend(list.iter().filter(|r| r.key() != key).cloned());
        result.truncate(Self::REMEMBERED);
        result
    }

    /// **An album counts as heard from the server only if at least half of its tracks were
    /// played**: otherwise someone heard a track from it, not the album. Without a known track
    /// count it does not count.
    pub fn album_heard(played: u32, track_count: Option<u32>) -> bool {
        match track_count {
            Some(count) if count > 0 && played > 0 => played * 2 >= count,
            _ => false,
        }
    }

    /// **The own list: the server only as long as it is empty.**
    ///
    /// What the server reports as heard are the albums of played tracks: a single track from the
    /// search brought its album here. It does not belong here. The server list therefore
    /// fills only the empty row right after a new sign-in; once there is an own entry, only the
    /// own list counts.
    ///
    /// Within the server list the newest time counts per collection; without time it stands
    /// behind all with time, in the server's order. Singles, EPs and audiobooks drop out
    /// ([`counts`](Self::counts)); `kind` knows about albums what an entry does not say itself.
    pub fn list(
        own: &[CollectionRef],
        server: &[CollectionRef],
        count: usize,
        kind: impl Fn(&CollectionRef) -> Option<AlbumKind>,
    ) -> Vec<CollectionRef> {
        let own = Self::cleaned(own, &kind);
        let source = if own.is_empty() {
            Self::cleaned(server, &kind)
        } else {
            own
        };
        Self::merge(source, count)
    }

    /// **Heard collections: the own list and the server's albums by time.** Own entries and the
    /// server's albums merge by time, newest first, once per collection; what the own list does
    /// not know yet comes from the server (albums played on another device, or on a freshly
    /// signed-in device where the own list is still empty). `count` entries at most. The car
    /// browse tree reads this; the start grid adds a fill on top ([`grid`](Self::grid)).
    pub fn heard(
        own: &[CollectionRef],
        server: &[CollectionRef],
        count: usize,
        kind: impl Fn(&CollectionRef) -> Option<AlbumKind>,
    ) -> Vec<CollectionRef> {
        let mut all = Self::cleaned(own, &kind);
        all.extend(Self::cleaned(server, &kind));
        Self::merge(all, count)
    }

    /// **The start grid (2 x 4): always filled with albums, also when everything is played from
    /// inside one playlist**.
    ///
    /// 1. The device's own heard collections (Lieblingssongs, playlists, albums played as a
    ///    whole), newest first.
    /// 2. Merged with them by time, once per collection: the albums of the server's recently
    ///    heard songs, even if only one song of the album was heard (`heard`; the "at least half"
    ///    rule of [`album_heard`](Self::album_heard) does not apply here).
    /// 3. Then `fill` (most played albums, then recently added ones, in that order): it never
    ///    outranks something heard, whatever time it carries.
    ///
    /// Singles, EPs and audiobooks never come in ([`counts`](Self::counts)). `count` entries at
    /// most; a result with an odd count above one loses its last entry so both columns stay even.
    pub fn grid(
        own: &[CollectionRef],
        heard: &[CollectionRef],
        fill: &[CollectionRef],
        count: usize,
        kind: impl Fn(&CollectionRef) -> Option<AlbumKind>,
    ) -> Vec<CollectionRef> {
        let mut all = Self::cleaned(own, &kind);
        all.extend(Self::cleaned(heard, &kind));
        // Without a time the fill stands behind everything that has one, in the given order.
        all.extend(Self::cleaned(fill, &kind).into_iter().map(|mut r| {
            r.time = None;
            r
        }));
        let mut grid = Self::merge(all, count);
        if grid.len() > 1 && grid.len() % 2 == 1 {
            grid.pop();
        }
        grid
    }

    /// Dedupes by key (the newest time wins, a missing picture is taken over), then newest first;
    /// entries without a time stand behind those with one, in first-seen order.
    fn merge(source: Vec<CollectionRef>, count: usize) -> Vec<CollectionRef> {
        // (reference, rank) in first-seen order.
        let mut slots: Vec<(CollectionRef, usize)> = Vec::new();
        let mut index: HashMap<String, usize> = HashMap::new();
        for (rank, reference) in source.into_iter().enumerate() {
            match index.get(&reference.key()) {
                Some(&at) => {
                    let (there, there_rank) = slots[at].clone();
                    if reference.time > there.time {
                        // Title and picture from the server are fresher than the stored ones.
                        slots[at] = (reference, there_rank);
                    } else if there.image.is_none() && reference.image.is_some() {
                        let mut better = there;
                        better.image = reference.image;
                        slots[at] = (better, there_rank);
                    }
                }
                None => {
                    index.insert(reference.key(), slots.len());
                    slots.push((reference, rank));
                }
            }
        }
        slots.sort_by(|a, b| match (a.0.time, b.0.time) {
            (Some(x), Some(y)) if x != y => y.cmp(&x),
            (Some(_), None) => std::cmp::Ordering::Less,
            (None, Some(_)) => std::cmp::Ordering::Greater,
            _ => a.1.cmp(&b.1),
        });
        slots.into_iter().take(count).map(|(r, _)| r).collect()
    }
}

/// **The NEW badge on a tile.** One word, no number: new means added in the last two weeks and
/// never heard.
pub struct Novelty;

impl Novelty {
    /// Days an album counts as new.
    pub const DAYS: i64 = 14;

    /// Whether an album with these facts is new at `now`.
    pub fn is_new(added: Option<UnixMillis>, play_count: Option<u32>, now: UnixMillis) -> bool {
        let Some(added) = added else { return false };
        if play_count.unwrap_or(0) != 0 {
            return false;
        }
        let age = now - added;
        (0..Self::DAYS * 86_400_000).contains(&age)
    }
}

/// What a suggested mix is for.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum MixSuggestionTarget {
    /// An artist.
    Artist {
        /// Id.
        id: String,
        /// Name.
        name: String,
    },
    /// A genre.
    Genre(String),
}

/// A suggestion for the "instant mix" row of the start page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MixSuggestion {
    /// What the mix is for.
    pub target: MixSuggestionTarget,
    /// Up to four covers for the mosaic (always four, repeated, when there is any).
    pub covers: Vec<ImageRef>,
}

/// Fills the 2x2 mosaic (row by row) from up to four distinct covers. Repeats sit on the diagonal,
/// never side by side or stacked, so a short list does not make stripes: one cover fills all four
/// fields, two give `A B / B A`, three `A B / C A`. Empty stays empty; more than four are cut.
pub fn mosaic_order(covers: &[ImageRef]) -> Vec<ImageRef> {
    let pick = |order: &[usize]| order.iter().map(|&i| covers[i].clone()).collect();
    match covers.len() {
        0 => Vec::new(),
        1 => pick(&[0, 0, 0, 0]),
        2 => pick(&[0, 1, 1, 0]),
        3 => pick(&[0, 1, 2, 0]),
        _ => pick(&[0, 1, 2, 3]),
    }
}

impl MixSuggestion {
    /// A unique id: `k:<artist id>` or `g:<genre lowercased>`.
    pub fn id(&self) -> String {
        match &self.target {
            MixSuggestionTarget::Artist { id, .. } => format!("k:{id}"),
            MixSuggestionTarget::Genre(name) => format!("g:{}", name.to_lowercase()),
        }
    }

    /// The name on the label and behind "Mix:".
    pub fn name(&self) -> &str {
        match &self.target {
            MixSuggestionTarget::Artist { name, .. } | MixSuggestionTarget::Genre(name) => name,
        }
    }
}

/// **Which mixes the start page offers.**
///
/// From the albums played lately and often: the two artists that stand there most and the most
/// frequent genre, in the order artist, genre, artist, so the kinds alternate. Compilations
/// ("Various Artists") count for no artist.
pub struct MixSuggestions;

/// Count, first position and display name of one candidate.
struct Tally {
    key: String,
    name: String,
    weight: f64,
    first: usize,
}

impl MixSuggestions {
    /// Builds the suggestions.
    pub fn build(albums: &[Album], max_artists: usize, max_genres: usize) -> Vec<MixSuggestion> {
        let mut artists: Vec<Tally> = Vec::new();
        let mut genres: Vec<Tally> = Vec::new();

        fn add(list: &mut Vec<Tally>, key: &str, name: &str, weight: f64, first: usize) {
            match list.iter_mut().find(|t| t.key == key) {
                Some(t) => t.weight += weight,
                None => list.push(Tally {
                    key: key.to_string(),
                    name: name.to_string(),
                    weight,
                    first,
                }),
            }
        }

        for (i, album) in albums.iter().enumerate() {
            // Further up the list weighs more: that is the fresher.
            let weight = 1.0 + 1.0 / (i as f64 + 1.0);
            if let (Some(id), Some(name)) = (&album.artist_id, &album.artist)
                && !Self::is_compilation(name, album)
            {
                add(&mut artists, id, name, weight, i);
            }
            for genre in album.genres.iter().filter(|g| !g.is_empty()) {
                add(&mut genres, &genre.to_lowercase(), genre, weight, i);
            }
        }

        let ranked = |mut list: Vec<Tally>, max: usize| -> Vec<Tally> {
            list.sort_by(|a, b| {
                b.weight
                    .total_cmp(&a.weight)
                    .then_with(|| a.first.cmp(&b.first))
            });
            list.truncate(max);
            list
        };

        let artist_mixes: Vec<MixSuggestion> = ranked(artists, max_artists)
            .into_iter()
            .map(|t| MixSuggestion {
                covers: Self::covers(
                    albums
                        .iter()
                        .filter(|a| a.artist_id.as_deref() == Some(t.key.as_str())),
                ),
                target: MixSuggestionTarget::Artist {
                    id: t.key,
                    name: t.name,
                },
            })
            .collect();
        let genre_mixes: Vec<MixSuggestion> = ranked(genres, max_genres)
            .into_iter()
            .map(|t| MixSuggestion {
                covers: Self::covers(
                    albums
                        .iter()
                        .filter(|a| a.genres.iter().any(|g| g.to_lowercase() == t.key)),
                ),
                target: MixSuggestionTarget::Genre(t.name),
            })
            .collect();

        // Artist, genre, artist ...
        let mut result = Vec::new();
        let mut a = artist_mixes.into_iter();
        let mut g = genre_mixes.into_iter();
        loop {
            let first = a.next();
            let second = g.next();
            if first.is_none() && second.is_none() {
                break;
            }
            result.extend(first);
            result.extend(second);
        }
        result
    }

    /// The default numbers: two artists and one genre.
    pub fn standard(albums: &[Album]) -> Vec<MixSuggestion> {
        Self::build(albums, 2, 1)
    }

    /// Up to four different covers. With fewer they repeat: the mosaic always has four fields.
    /// See [`mosaic_order`] for where the repeats go.
    fn covers<'a>(albums: impl Iterator<Item = &'a Album>) -> Vec<ImageRef> {
        let mut seen: HashSet<&ImageRef> = HashSet::new();
        let mut list: Vec<ImageRef> = Vec::new();
        for album in albums {
            let Some(image) = &album.image else { continue };
            if !seen.insert(image) {
                continue;
            }
            list.push(image.clone());
            if list.len() == 4 {
                break;
            }
        }
        mosaic_order(&list)
    }

    fn is_compilation(name: &str, album: &Album) -> bool {
        if album.kind == Some(AlbumKind::Compilation) {
            return true;
        }
        [
            "various artists",
            "various",
            "verschiedene interpreten",
            "va",
        ]
        .contains(&name.to_lowercase().as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: i64 = 86_400_000;

    fn day(n: i64) -> UnixMillis {
        1_790_000_000_000 + n * DAY
    }

    fn reference(kind: CollectionKind, id: &str, time: Option<UnixMillis>) -> CollectionRef {
        CollectionRef {
            time,
            ..CollectionRef::new(kind, id, "")
        }
    }

    fn no_kind(_: &CollectionRef) -> Option<AlbumKind> {
        None
    }

    // "Merken: vorn, ohne Doppelte, begrenzt"
    #[test]
    fn remember_front_no_duplicates_limited() {
        let mut list: Vec<CollectionRef> = Vec::new();
        for i in 0..45 {
            list = RecentlyHeard::remember(
                reference(CollectionKind::Album, &i.to_string(), Some(day(i))),
                &list,
            );
        }
        assert_eq!(list.len(), RecentlyHeard::REMEMBERED);
        assert_eq!(list[0].id, "44");
        list =
            RecentlyHeard::remember(reference(CollectionKind::Album, "30", Some(day(50))), &list);
        assert_eq!(list[0].id, "30");
        assert_eq!(list.iter().filter(|r| r.id == "30").count(), 1);
    }

    // "Server nur, solange die eigene Liste leer ist"
    #[test]
    fn the_server_only_while_the_own_list_is_empty() {
        let own = vec![
            CollectionRef {
                title: "Lina".into(),
                ..reference(CollectionKind::Artist, "k1", Some(day(5)))
            },
            CollectionRef {
                title: "Nachtfahrt".into(),
                ..reference(CollectionKind::Album, "a1", Some(day(1)))
            },
        ];
        let server = vec![
            CollectionRef {
                title: "Kupfer".into(),
                ..reference(CollectionKind::Album, "a2", Some(day(3)))
            },
            CollectionRef {
                title: "Nachtfahrt".into(),
                image: Some(ImageRef::new("b")),
                ..reference(CollectionKind::Album, "a1", Some(day(6)))
            },
            CollectionRef {
                title: "ohne Zeit".into(),
                ..reference(CollectionKind::Album, "a3", None)
            },
        ];
        let keys = |l: &[CollectionRef]| l.iter().map(CollectionRef::key).collect::<Vec<_>>();
        // With own entries: only those, the server adds nothing.
        assert_eq!(
            keys(&RecentlyHeard::list(
                &own,
                &server,
                RecentlyHeard::COUNT,
                no_kind
            )),
            ["artist:k1", "album:a1"]
        );
        // Empty (just signed in): the server, by time, without time behind.
        let fresh = RecentlyHeard::list(&[], &server, RecentlyHeard::COUNT, no_kind);
        assert_eq!(keys(&fresh), ["album:a1", "album:a2", "album:a3"]);
        assert_eq!(fresh[0].image.as_ref().map(|i| i.id.as_str()), Some("b"));
        // Own entries that do not count do not fill the list.
        let only_book = vec![reference(CollectionKind::Audiobook, "h", Some(day(9)))];
        assert_eq!(
            RecentlyHeard::list(&only_book, &server, RecentlyHeard::COUNT, no_kind).len(),
            3
        );
    }

    // "Vom Server gehört: mindestens die Hälfte der Lieder"
    #[test]
    fn heard_from_the_server_at_least_half_of_the_tracks() {
        assert!(RecentlyHeard::album_heard(6, Some(12)));
        assert!(RecentlyHeard::album_heard(7, Some(13)));
        assert!(!RecentlyHeard::album_heard(6, Some(13)));
        assert!(!RecentlyHeard::album_heard(1, Some(12)));
        assert!(RecentlyHeard::album_heard(1, Some(1)));
        assert!(!RecentlyHeard::album_heard(3, None));
        assert!(!RecentlyHeard::album_heard(0, Some(0)));
    }

    // "Zuletzt gehört: nur Alben, Playlists, Künstler — keine Singles, EPs, Hörbücher"
    #[test]
    fn only_albums_playlists_artists() {
        let album = |kind: Option<AlbumKind>| CollectionRef {
            album_kind: kind,
            ..CollectionRef::new(CollectionKind::Album, "a", "")
        };
        assert!(RecentlyHeard::counts(&album(Some(AlbumKind::Album)), None));
        assert!(RecentlyHeard::counts(&album(Some(AlbumKind::Live)), None));
        assert!(RecentlyHeard::counts(
            &CollectionRef::new(CollectionKind::Playlist, "p", ""),
            None
        ));
        assert!(RecentlyHeard::counts(
            &CollectionRef::new(CollectionKind::Artist, "k", ""),
            None
        ));
        assert!(!RecentlyHeard::counts(
            &album(Some(AlbumKind::Single)),
            None
        ));
        assert!(!RecentlyHeard::counts(&album(Some(AlbumKind::Ep)), None));
        assert!(!RecentlyHeard::counts(
            &CollectionRef::new(CollectionKind::Audiobook, "h", ""),
            None
        ));
        // Without an own statement what else is known about the album counts.
        assert!(!RecentlyHeard::counts(
            &album(None),
            Some(AlbumKind::Single)
        ));
        assert!(RecentlyHeard::counts(&album(None), None));
        // An album with one track becomes a single that does not count.
        let one = CollectionRef::from_album(
            &Album {
                track_count: Some(1),
                ..Album::new("1", "Kupfer")
            },
            None,
        );
        assert!(!RecentlyHeard::counts(&one, None));
    }

    // "Zuletzt gehört: Single wird nicht gemerkt, alte Einträge fallen beim Laden heraus"
    #[test]
    fn a_single_is_not_remembered_old_entries_drop_out_on_load() {
        let old = vec![CollectionRef::new(CollectionKind::Album, "a", "")];
        let single = CollectionRef {
            album_kind: Some(AlbumKind::Single),
            ..CollectionRef::new(CollectionKind::Album, "s", "")
        };
        let ids = |l: &[CollectionRef]| l.iter().map(CollectionRef::key).collect::<Vec<_>>();
        assert_eq!(ids(&RecentlyHeard::remember(single, &old)), ["album:a"]);
        let book = CollectionRef::new(CollectionKind::Audiobook, "h", "");
        assert_eq!(
            ids(&RecentlyHeard::remember(book.clone(), &old)),
            ["album:a"]
        );
        let stored = vec![
            CollectionRef::new(CollectionKind::Album, "a", ""),
            CollectionRef::new(CollectionKind::Album, "s", ""),
            book,
            CollectionRef {
                album_kind: Some(AlbumKind::Ep),
                ..CollectionRef::new(CollectionKind::Album, "e", "")
            },
            CollectionRef::new(CollectionKind::Playlist, "p", ""),
        ];
        let clean = RecentlyHeard::cleaned(&stored, |r| (r.id == "s").then_some(AlbumKind::Single));
        assert_eq!(ids(&clean), ["album:a", "playlist:p"]);
    }

    // "Zuletzt gehört: Singles vom Server fallen heraus"
    #[test]
    fn singles_from_the_server_drop_out() {
        let single = CollectionRef::from_album(
            &Album {
                last_played: Some(day(4)),
                ..Album::new("s", "Lied - Single")
            },
            None,
        );
        let album = CollectionRef::from_album(
            &Album {
                track_count: Some(11),
                last_played: Some(day(3)),
                ..Album::new("a", "Kupfer")
            },
            None,
        );
        let ep = reference(CollectionKind::Album, "e", Some(day(2)));
        let list = RecentlyHeard::list(&[], &[single, album, ep], RecentlyHeard::COUNT, |r| {
            (r.id == "e").then_some(AlbumKind::Ep)
        });
        assert_eq!(
            list.iter().map(CollectionRef::key).collect::<Vec<_>>(),
            ["album:a"]
        );
    }

    fn grid_ids(list: &[CollectionRef]) -> Vec<String> {
        list.iter().map(CollectionRef::key).collect()
    }

    // Grid (a): only Lieblingssongs heard on the device, one song each of the server's albums
    #[test]
    fn grid_only_favourites_heard_still_gets_the_albums_of_single_songs() {
        let own = vec![reference(
            CollectionKind::Playlist,
            "favourites",
            Some(day(10)),
        )];
        let heard = vec![
            reference(CollectionKind::Album, "a1", Some(day(9))),
            reference(CollectionKind::Album, "a2", Some(day(7))),
            reference(CollectionKind::Album, "a3", Some(day(11))),
        ];
        let grid = RecentlyHeard::grid(&own, &heard, &[], RecentlyHeard::COUNT, no_kind);
        // Four entries, newest first: the favourites sit among the albums by time.
        assert_eq!(
            grid_ids(&grid),
            ["album:a3", "playlist:favourites", "album:a1", "album:a2"]
        );
    }

    // Grid (b): few sources, filled from the most played, then the added; each once
    #[test]
    fn grid_is_filled_from_most_played_then_added_each_once() {
        let own = vec![reference(
            CollectionKind::Playlist,
            "favourites",
            Some(day(10)),
        )];
        let heard = vec![reference(CollectionKind::Album, "h1", Some(day(9)))];
        // The fill carries times of its own: it must still stay behind what was heard.
        let fill: Vec<CollectionRef> = ["m1", "h1", "m2", "n1", "m1", "n2", "n3", "n4", "n5"]
            .iter()
            .enumerate()
            .map(|(i, id)| reference(CollectionKind::Album, id, Some(day(100 + i as i64))))
            .collect();
        let grid = RecentlyHeard::grid(&own, &heard, &fill, RecentlyHeard::COUNT, no_kind);
        assert_eq!(
            grid_ids(&grid),
            [
                "playlist:favourites",
                "album:h1",
                "album:m1",
                "album:m2",
                "album:n1",
                "album:n2",
                "album:n3",
                "album:n4"
            ]
        );
        assert_eq!(grid.len(), RecentlyHeard::COUNT);
        assert_eq!(grid[1].time, Some(day(9)), "heard keeps its time");
    }

    // Grid (c): singles, EPs and audiobooks never, also not from the fill
    #[test]
    fn grid_never_takes_singles_eps_or_audiobooks() {
        let single = CollectionRef {
            album_kind: Some(AlbumKind::Single),
            ..reference(CollectionKind::Album, "s", Some(day(9)))
        };
        let ep = reference(CollectionKind::Album, "e", None);
        let book = reference(CollectionKind::Audiobook, "b", Some(day(8)));
        let fine = reference(CollectionKind::Album, "ok", None);
        let grid = RecentlyHeard::grid(
            &[],
            &[single.clone(), book],
            &[single, ep, fine.clone(), fine],
            RecentlyHeard::COUNT,
            |r| (r.id == "e").then_some(AlbumKind::Ep),
        );
        assert_eq!(grid_ids(&grid), ["album:ok"]);
    }

    // Grid (d): an odd count above one loses its last entry; one alone stays
    #[test]
    fn grid_with_an_odd_count_drops_the_last_one() {
        let heard = |n: i64| -> Vec<CollectionRef> {
            (0..n)
                .map(|i| reference(CollectionKind::Album, &format!("a{i}"), Some(day(20 - i))))
                .collect()
        };
        let grid = |n| RecentlyHeard::grid(&[], &heard(n), &[], RecentlyHeard::COUNT, no_kind);
        assert_eq!(grid(0).len(), 0);
        assert_eq!(grid(1).len(), 1);
        assert_eq!(grid(2).len(), 2);
        assert_eq!(grid(3).len(), 2);
        assert_eq!(grid_ids(&grid(3)), ["album:a0", "album:a1"]);
        assert_eq!(grid(7).len(), 6);
        assert_eq!(grid(8).len(), 8);
        assert_eq!(grid(12).len(), 8);
    }

    // Grid (e): "Zuletzt gehört" (`list`) and `heard` keep their behaviour: no fill, no trim
    #[test]
    fn list_and_heard_have_no_fill_and_no_trimming() {
        let server = vec![
            reference(CollectionKind::Album, "a1", Some(day(3))),
            reference(CollectionKind::Album, "a2", Some(day(2))),
            reference(CollectionKind::Album, "a3", Some(day(1))),
        ];
        assert_eq!(
            RecentlyHeard::list(&[], &server, RecentlyHeard::COUNT, no_kind).len(),
            3
        );
        assert_eq!(
            RecentlyHeard::heard(&[], &server, RecentlyHeard::COUNT, no_kind).len(),
            3
        );
        let own = vec![reference(CollectionKind::Playlist, "p", Some(day(1)))];
        // `list`: once the device has an own entry, the server does not count.
        assert_eq!(
            grid_ids(&RecentlyHeard::list(
                &own,
                &server,
                RecentlyHeard::COUNT,
                no_kind
            )),
            ["playlist:p"]
        );
    }

    // "Künstler und Album mit gleicher Kennung sind zwei Sammlungen"
    #[test]
    fn artist_and_album_with_the_same_id_are_two_collections() {
        let list = RecentlyHeard::list(
            &[
                reference(CollectionKind::Artist, "x", Some(day(1))),
                reference(CollectionKind::Album, "x", Some(day(2))),
            ],
            &[],
            RecentlyHeard::COUNT,
            no_kind,
        );
        assert_eq!(list.len(), 2);
    }

    // "NEU: zwei Wochen und nie gehört"
    #[test]
    fn new_means_two_weeks_and_never_heard() {
        let now = day(20);
        assert!(Novelty::is_new(Some(day(19)), Some(0), now));
        assert!(Novelty::is_new(Some(day(19)), None, now));
        assert!(!Novelty::is_new(Some(day(19)), Some(1), now));
        assert!(!Novelty::is_new(Some(day(5)), Some(0), now));
        assert!(!Novelty::is_new(None, Some(0), now));
    }

    // "Mixe: Künstler, Genre, Künstler — ohne Sammelalben, Mosaik mit vier Feldern"
    #[test]
    fn mixes_artist_genre_artist_without_compilations_mosaic_of_four() {
        let a = |id: &str, artist: &str, artist_id: &str, genres: &[&str]| Album {
            artist: Some(artist.into()),
            artist_id: Some(artist_id.into()),
            genres: genres.iter().map(|g| (*g).to_string()).collect(),
            image: Some(ImageRef::new(format!("b{id}"))),
            ..Album::new(id, id)
        };
        let albums = vec![
            a("1", "Lina Brenner", "k1", &["Synth-Pop"]),
            a("2", "Various Artists", "va", &["Jazz"]),
            a("3", "Maren Solvik", "k2", &["Jazz"]),
            a("4", "Lina Brenner", "k1", &["Synth-Pop"]),
            a("5", "Various Artists", "va", &["Jazz"]),
            a("6", "Maren Solvik", "k2", &["Jazz"]),
            a("7", "Oskar Wendt Trio", "k3", &["Jazz"]),
        ];
        let mixes = MixSuggestions::standard(&albums);
        assert_eq!(
            mixes.iter().map(MixSuggestion::name).collect::<Vec<_>>(),
            ["Lina Brenner", "Jazz", "Maren Solvik"]
        );
        assert!(mixes.iter().all(|m| m.covers.len() == 4));
        assert_eq!(
            mixes[0]
                .covers
                .iter()
                .map(|c| c.id.as_str())
                .collect::<Vec<_>>(),
            ["b1", "b4", "b4", "b1"]
        );
        assert!(MixSuggestions::standard(&[]).is_empty());
    }

    #[test]
    fn short_mosaics_repeat_on_the_diagonal() {
        let c = |ids: &[&str]| -> Vec<String> {
            let covers: Vec<ImageRef> = ids.iter().map(|i| ImageRef::new(*i)).collect();
            mosaic_order(&covers).into_iter().map(|c| c.id).collect()
        };
        assert!(c(&[]).is_empty());
        assert_eq!(c(&["a"]), ["a", "a", "a", "a"]);
        assert_eq!(c(&["a", "b"]), ["a", "b", "b", "a"]);
        assert_eq!(c(&["a", "b", "c"]), ["a", "b", "c", "a"]);
        assert_eq!(c(&["a", "b", "c", "d"]), ["a", "b", "c", "d"]);
        assert_eq!(c(&["a", "b", "c", "d", "e"]), ["a", "b", "c", "d"]);
    }
}
