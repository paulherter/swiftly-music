//! One tile per genre. Servers list "Hip-Hop", "Hip hop", "Hip  Hop" and "bluesrock" as separate
//! genres; this merges the spellings that differ only in case, outer blanks, repeated blanks and
//! `-`/`_`/blank (letters are kept: "hiphop" stays its own genre). A server name that holds several
//! genres ("Holiday, J-Pop") counts for each of them. Done once here, for every OS.

use std::collections::HashMap;

use crate::genre_split::split_genres;
use crate::model::Genre;

/// The comparison key of a genre name: lowercase, `-`/`_`/blank equal, runs collapsed, ends trimmed.
pub fn genre_key(name: &str) -> String {
    name.to_lowercase()
        .split(|c: char| c.is_whitespace() || c == '-' || c == '_')
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

fn capitalised(name: &str) -> String {
    let mut chars = name.chars();
    chars
        .next()
        .map_or_else(String::new, |c| c.to_uppercase().chain(chars).collect())
}

/// Merges genres that share a key. Order: first appearance of each key (stable). The shown name is
/// the most used spelling (by album count, else track count, else 1 each); ties go to the one
/// starting with a capital, then to the first seen. When that one is all lowercase, the most used
/// spelling with capitals is shown (not one in capitals only, unless it is short: "R&B"), else it
/// gets a capital.
/// The `variants` are the server's own names, unsplit: only those find songs there.
pub fn merge_genres(genres: Vec<Genre>) -> Vec<Genre> {
    let mut at: HashMap<String, usize> = HashMap::new();
    let mut groups: Vec<Vec<Genre>> = Vec::new();
    for genre in genres.into_iter().flat_map(singles) {
        let key = genre_key(&genre.name);
        let key = if key.is_empty() {
            genre.name.clone()
        } else {
            key
        };
        match at.get(&key) {
            Some(&i) => groups[i].push(genre),
            None => {
                at.insert(key, groups.len());
                groups.push(vec![genre]);
            }
        }
    }
    groups.into_iter().map(merge_group).collect()
}

/// One entry per genre the server name holds, each with that name as its spelling.
fn singles(genre: Genre) -> Vec<Genre> {
    let names = split_genres(&genre.name);
    if names.is_empty() {
        return vec![genre];
    }
    names
        .into_iter()
        .map(|name| Genre {
            name,
            variants: genre.spellings(),
            ..genre.clone()
        })
        .collect()
}

fn weight(g: &Genre) -> u32 {
    g.album_count.or(g.track_count).unwrap_or(1)
}

fn merge_group(group: Vec<Genre>) -> Genre {
    // (name, weight) per distinct original spelling.
    let mut names: Vec<(String, u32)> = Vec::new();
    for g in &group {
        match names.iter_mut().find(|(n, _)| *n == g.name) {
            Some(entry) => entry.1 += weight(g),
            None => names.push((g.name.clone(), weight(g))),
        }
    }
    let upper = |n: &str| n.chars().next().is_some_and(char::is_uppercase);
    let mut best = 0;
    for (i, (name, w)) in names.iter().enumerate().skip(1) {
        let (bn, bw) = &names[best];
        if *w > *bw || (*w == *bw && upper(name) && !upper(bn)) {
            best = i;
        }
    }
    let shown = names[best].0.trim().to_string();
    let written = |n: &str| {
        let letters = || n.chars().filter(|c| c.is_alphabetic());
        letters().any(char::is_uppercase)
            && (letters().count() < 4 || letters().any(char::is_lowercase))
    };
    let shown = if shown.chars().any(char::is_uppercase) {
        shown
    } else {
        // `rev`: of equals the first one wins.
        let better = names.iter().rev().filter(|(n, _)| written(n));
        better
            .max_by_key(|(_, w)| *w)
            .map_or_else(|| capitalised(&shown), |(n, _)| n.trim().to_owned())
    };
    let sum = |f: fn(&Genre) -> Option<u32>| {
        group
            .iter()
            .map(f)
            .fold(None, |a: Option<u32>, b| match (a, b) {
                (None, x) | (x, None) => x,
                (Some(x), Some(y)) => Some(x + y),
            })
    };
    let mut variants: Vec<String> = Vec::new();
    for spelling in group.iter().flat_map(Genre::spellings) {
        if !variants.contains(&spelling) {
            variants.push(spelling);
        }
    }
    // The picture of the genre itself, before one of a name that holds several.
    let own = |g: &&Genre| {
        let key = genre_key(&g.name);
        g.spellings().iter().any(|s| genre_key(s) == key)
    };
    let image = group
        .iter()
        .filter(own)
        .chain(group.iter())
        .find_map(|g| g.image.clone());
    Genre {
        name: shown,
        album_count: sum(|g| g.album_count),
        track_count: sum(|g| g.track_count),
        image,
        variants,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn g(name: &str, albums: u32) -> Genre {
        Genre {
            name: name.into(),
            album_count: Some(albums),
            ..Genre::default()
        }
    }

    #[test]
    fn hip_hop_spellings_become_one_tile() {
        let all = merge_genres(vec![
            g("Rock", 4),
            g("Hip hop", 2),
            g("Hip-Hop", 5),
            g("Hip  Hop", 1),
        ]);
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].name, "Rock");
        assert_eq!(all[1].name, "Hip-Hop");
        assert_eq!(all[1].album_count, Some(8));
        assert_eq!(all[1].spellings(), vec!["Hip hop", "Hip-Hop", "Hip  Hop"]);
    }

    #[test]
    fn lowercase_only_gets_a_capital() {
        let all = merge_genres(vec![g("bluesrock", 3)]);
        assert_eq!(all[0].name, "Bluesrock");
        assert_eq!(all[0].spellings(), vec!["bluesrock"]);
    }

    #[test]
    fn tie_prefers_capital_and_letters_stay_apart() {
        let all = merge_genres(vec![g("hip hop", 2), g("Hip Hop", 2), g("hiphop", 1)]);
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].name, "Hip Hop");
        assert_eq!(all[1].name, "Hiphop");
    }

    #[test]
    fn a_much_used_lowercase_name_takes_the_capitals_of_another_spelling() {
        let all = merge_genres(vec![
            g("j-pop", 9),
            g("J-Pop", 2),
            g("rock", 5),
            g("ROCK", 1),
        ]);
        assert_eq!(all[0].name, "J-Pop");
        assert_eq!(all[1].name, "Rock");
    }

    #[test]
    fn a_name_with_a_left_over_separator_is_the_same_tile() {
        let all = merge_genres(vec![g("Rock", 4), g("Rock;", 1), g("Rock; rock", 2)]);
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].name, "Rock");
        assert_eq!(all[0].spellings(), vec!["Rock", "Rock;", "Rock; rock"]);
    }

    #[test]
    fn unique_genres_keep_order_and_single_spelling() {
        let all = merge_genres(vec![g("Pop", 1), g("Jazz", 1)]);
        assert_eq!(
            all.iter().map(|x| x.name.as_str()).collect::<Vec<_>>(),
            ["Pop", "Jazz"]
        );
        assert_eq!(all[0].spellings(), vec!["Pop"]);
    }

    #[test]
    fn a_name_with_several_genres_counts_for_each_and_stays_the_servers_name() {
        use crate::model::ImageRef;
        let mut mixed = g("Holiday, J-Pop, J-Rock", 2);
        mixed.image = Some(ImageRef::new("mixed"));
        let mut own = g("j-pop", 3);
        own.image = Some(ImageRef::new("own"));
        let all = merge_genres(vec![mixed, own, g("Folk, World, & Country", 1)]);
        let seen: Vec<(&str, Option<u32>)> = all
            .iter()
            .map(|x| (x.name.as_str(), x.album_count))
            .collect();
        assert_eq!(
            seen,
            [
                ("Holiday", Some(2)),
                ("J-Pop", Some(5)),
                ("J-Rock", Some(2)),
                ("Folk, World, & Country", Some(1)),
            ]
        );
        assert_eq!(all[1].spellings(), vec!["Holiday, J-Pop, J-Rock", "j-pop"]);
        assert_eq!(all[1].image.as_ref().map(|i| i.id.as_str()), Some("own"));
        assert_eq!(all[0].image.as_ref().map(|i| i.id.as_str()), Some("mixed"));
        assert_eq!(
            merge_genres(all.clone()),
            all,
            "a second pass changes nothing"
        );
    }
}

#[cfg(test)]
mod edge_tests {
    use super::*;

    fn g(name: &str, albums: u32) -> Genre {
        Genre {
            name: name.into(),
            album_count: Some(albums),
            ..Genre::default()
        }
    }

    fn names(all: &[Genre]) -> Vec<&str> {
        all.iter().map(|x| x.name.as_str()).collect()
    }

    #[test]
    fn genre_key_collapses_separators_and_lowercases_unicode() {
        assert_eq!(genre_key("Hip-Hop"), "hip hop");
        assert_eq!(genre_key("  hip__hop - "), "hip hop");
        assert_eq!(genre_key("ÄÖ_Ü"), "äö ü");
        assert_eq!(genre_key("   "), "");
        assert_eq!(genre_key(""), "");
    }

    #[test]
    fn genre_key_is_idempotent() {
        for s in ["Hip-Hop", " R & B ", "ÉLECTRO_pop", "a--b__c  d", ""] {
            assert_eq!(genre_key(&genre_key(s)), genre_key(s), "{s:?}");
        }
    }

    #[test]
    fn rnb_case_variants_merge_but_spaced_ampersand_stays_apart() {
        let same = merge_genres(vec![g("r&b", 1), g("R&B", 1)]);
        assert_eq!(names(&same), ["R&B"]);
        // Only `-`/`_`/blank are separators: "R & B" is a different key than "R&B".
        let apart = merge_genres(vec![g("R&B", 1), g("R & B", 1)]);
        assert_eq!(apart.len(), 2);
        let spaced = merge_genres(vec![g("R & B", 1), g("r  &  b", 1)]);
        assert_eq!(spaced.len(), 1);
    }

    #[test]
    fn unicode_case_merges_and_capital_wins_a_tie() {
        let all = merge_genres(vec![g("électro", 2), g("Électro", 2), g("ÉLECTRO", 1)]);
        assert_eq!(names(&all), ["Électro"]);
        assert_eq!(all[0].album_count, Some(5));
        assert_eq!(all[0].spellings().len(), 3);
    }

    #[test]
    fn lowercase_unicode_name_gets_a_unicode_capital() {
        let all = merge_genres(vec![g("épique", 1)]);
        assert_eq!(all[0].name, "Épique");
    }

    #[test]
    fn empty_and_blank_names_do_not_panic_and_do_not_swallow_each_other() {
        let all = merge_genres(vec![g("", 1), g("  ", 1), g("", 2), g("Pop", 1)]);
        assert_eq!(all.len(), 3);
        assert_eq!(all[0].name, "");
        assert_eq!(all[0].album_count, Some(3));
        assert_eq!(all[2].name, "Pop");
        assert!(merge_genres(vec![]).is_empty());
    }

    #[test]
    fn counts_fall_back_to_tracks_and_sums_keep_missing_as_none() {
        let a = Genre {
            name: "Rock".into(),
            track_count: Some(5),
            ..Genre::default()
        };
        let b = g("rock", 2);
        let all = merge_genres(vec![a, b]);
        assert_eq!(all.len(), 1);
        // Weights: "Rock" 5 (tracks), "rock" 2 (albums).
        assert_eq!(all[0].name, "Rock");
        assert_eq!(all[0].album_count, Some(2));
        assert_eq!(all[0].track_count, Some(5));
        let none = merge_genres(vec![Genre {
            name: "X".into(),
            ..Genre::default()
        }]);
        assert_eq!(none[0].album_count, None);
        assert_eq!(none[0].track_count, None);
    }

    #[test]
    fn repeated_identical_spelling_adds_weight_and_one_variant() {
        let all = merge_genres(vec![g("pop", 1), g("pop", 1), g("Pop", 1)]);
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].name, "Pop");
        assert_eq!(all[0].spellings(), vec!["pop", "Pop"]);
        assert_eq!(all[0].album_count, Some(3));
    }

    #[test]
    fn shown_name_is_trimmed() {
        let all = merge_genres(vec![g("  Hip_Hop ", 3), g("hip hop", 1)]);
        assert_eq!(names(&all), ["Hip_Hop"]);
    }

    #[test]
    fn image_comes_from_the_first_spelling_that_has_one() {
        use crate::model::ImageRef;
        let mut with = g("hip hop", 1);
        with.image = Some(ImageRef::new("img1"));
        let all = merge_genres(vec![g("Hip-Hop", 5), with]);
        assert_eq!(all[0].image.as_ref().map(|i| i.id.as_str()), Some("img1"));
    }

    /// Property: for generated inputs the output keys are distinct, nothing is lost and a second
    /// pass changes nothing.
    #[test]
    fn property_merge_is_lossless_distinct_and_stable() {
        let pool = [
            "Rock", "rock", "ROCK", "Hip-Hop", "hip hop", "Hip  Hop", "hiphop", "R&B", "r&b",
            "R & B", "Électro", "électro", "Jazz", "jazz_", " jazz", "",
        ];
        let mut seed: u64 = 0x9e37_79b9_7f4a_7c15;
        let mut next = move || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        for _ in 0..200 {
            let len = (next() % 12) as usize;
            let input: Vec<Genre> = (0..len)
                .map(|_| {
                    g(
                        pool[(next() % pool.len() as u64) as usize],
                        (next() % 9) as u32,
                    )
                })
                .collect();
            let total: u32 = input.iter().filter_map(|x| x.album_count).sum();
            let out = merge_genres(input.clone());
            assert_eq!(out.iter().filter_map(|x| x.album_count).sum::<u32>(), total);
            let mut keys: Vec<String> = out.iter().map(|x| genre_key(&x.name)).collect();
            let before = keys.len();
            keys.sort();
            keys.dedup();
            // Blank-key genres keep their raw name as key, so only non-empty keys must be unique.
            let non_empty = out
                .iter()
                .filter(|x| !genre_key(&x.name).is_empty())
                .count();
            let distinct_non_empty = keys.iter().filter(|k| !k.is_empty()).count();
            assert_eq!(non_empty, distinct_non_empty);
            assert!(before <= input.len());
            let again = merge_genres(out.clone());
            assert_eq!(names(&again), names(&out));
            assert_eq!(
                again.iter().map(|x| x.album_count).collect::<Vec<_>>(),
                out.iter().map(|x| x.album_count).collect::<Vec<_>>()
            );
        }
    }
}
