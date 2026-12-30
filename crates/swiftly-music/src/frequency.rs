//! Values by frequency, ties by the order of their first appearance (`Haeufigkeit.swift`): for the
//! genre of an artist from his albums and the artist who carries a playlist.

use std::collections::HashMap;

/// The distinct non-empty values, most frequent first; equal counts keep their first-seen order.
pub fn rank_by_frequency(values: &[String]) -> Vec<String> {
    let mut count: HashMap<&str, usize> = HashMap::new();
    let mut first: Vec<&str> = Vec::new();
    for value in values.iter().filter(|v| !v.is_empty()) {
        let n = count.entry(value.as_str()).or_insert(0);
        if *n == 0 {
            first.push(value.as_str());
        }
        *n += 1;
    }
    // `first` is in first-seen order, and the sort is stable.
    first.sort_by(|a, b| count[b].cmp(&count[a]));
    first.into_iter().map(str::to_string).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn values(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| (*s).to_string()).collect()
    }

    #[test]
    fn most_frequent_first_ties_by_first_appearance() {
        assert_eq!(
            rank_by_frequency(&values(&["Pop", "Jazz", "Jazz", "Rock", "Pop", "Soul"])),
            ["Pop", "Jazz", "Rock", "Soul"]
        );
        assert_eq!(rank_by_frequency(&values(&["b", "a", "a"])), ["a", "b"]);
    }

    #[test]
    fn empty_values_do_not_count() {
        assert_eq!(rank_by_frequency(&values(&["", "x", ""])), ["x"]);
        assert!(rank_by_frequency(&[]).is_empty());
    }
}

#[cfg(test)]
mod edge_tests {
    use super::*;

    fn values(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| (*s).to_string()).collect()
    }

    #[test]
    fn case_and_unicode_variants_are_distinct_values() {
        assert_eq!(
            rank_by_frequency(&values(&["pop", "Pop", "Pop"])),
            ["Pop", "pop"]
        );
        assert_eq!(rank_by_frequency(&values(&["é", "é", "e"])), ["é", "e"]);
    }

    #[test]
    fn only_empty_values_give_nothing() {
        assert!(rank_by_frequency(&values(&["", ""])).is_empty());
    }

    #[test]
    fn property_distinct_nonincreasing_and_complete() {
        let pool = ["a", "b", "c", "d", "", "é"];
        let mut seed: u32 = 12345;
        for _ in 0..200 {
            let input: Vec<String> = (0..(seed % 15))
                .map(|_| {
                    seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                    pool[(seed >> 16) as usize % pool.len()].to_string()
                })
                .collect();
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let out = rank_by_frequency(&input);
            let count = |v: &String| input.iter().filter(|x| *x == v).count();
            for w in out.windows(2) {
                assert!(count(&w[0]) >= count(&w[1]));
                if count(&w[0]) == count(&w[1]) {
                    let pos = |v: &String| input.iter().position(|x| x == v).unwrap();
                    assert!(pos(&w[0]) < pos(&w[1]));
                }
            }
            let mut uniq: Vec<&String> = input.iter().filter(|v| !v.is_empty()).collect();
            uniq.sort();
            uniq.dedup();
            assert_eq!(out.len(), uniq.len());
        }
    }
}
