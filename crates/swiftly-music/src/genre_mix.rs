//! **The songs of a genre, under every name the server has for it.** A genre the apps show is often part
//! of longer server names ("J-Pop" also in "Holiday, J-Pop"), and a server only answers to its own.

use std::collections::HashSet;

use crate::genre_merge::genre_key;
use crate::genre_split::split_genres;
use crate::model::{Genre, Track};
use crate::source::{MusicError, MusicSource};

/// One request names at most this many genres, and at most this many bytes of them: servers and
/// proxies limit the length of an address.
const NAMES_PER_REQUEST: usize = 100;
const BYTES_PER_REQUEST: usize = 1800;

/// Every server name under which songs of `name` stand. A text of several genres gives the names of
/// all of them; a genre the list does not know is asked for as it is.
pub fn server_names(genres: &[Genre], name: &str) -> Vec<String> {
    let of = |wanted: &str| {
        let key = genre_key(wanted);
        genres.iter().find(|g| genre_key(&g.name) == key)
    };
    let parts: Vec<&Genre> = match of(name) {
        Some(genre) => vec![genre],
        None => split_genres(name).iter().filter_map(|p| of(p)).collect(),
    };
    let mut seen = HashSet::new();
    let names: Vec<String> = parts
        .into_iter()
        .flat_map(Genre::spellings)
        .filter(|n| seen.insert(n.clone()))
        .collect();
    if names.is_empty() {
        vec![name.to_owned()]
    } else {
        names
    }
}

/// **The genre mix**: random songs of the genre `name`, at most `count`.
pub async fn genre_mix(
    source: &dyn MusicSource,
    name: &str,
    count: usize,
) -> Result<Vec<Track>, MusicError> {
    // Without the list the name itself still finds the songs that carry exactly it.
    let genres = source.genres().await.unwrap_or_default();
    source
        .genre_songs(&server_names(&genres, name), count)
        .await
}

/// One song of each answer in turn, no doubles, at most `count`. An answer that failed is skipped
/// while another came; when all failed, the last error is the result.
pub(crate) fn in_turns(
    answers: Vec<Result<Vec<Track>, MusicError>>,
    count: usize,
) -> Result<Vec<Track>, MusicError> {
    let mut lists = Vec::new();
    let mut last_error = None;
    for answer in answers {
        match answer {
            Ok(songs) => lists.push(songs.into_iter()),
            Err(error) => last_error = Some(error),
        }
    }
    if lists.is_empty()
        && let Some(error) = last_error
    {
        return Err(error);
    }
    let mut seen = HashSet::new();
    let mut mix = Vec::new();
    loop {
        let turn: Vec<Track> = lists.iter_mut().filter_map(Iterator::next).collect();
        if turn.is_empty() || mix.len() >= count {
            break;
        }
        mix.extend(turn.into_iter().filter(|t| seen.insert(t.id.clone())));
    }
    mix.truncate(count);
    Ok(mix)
}

/// The names as `a|b|c` (the list form of Jellyfin's `Genres`), in as few requests as fit.
pub(crate) fn piped(names: &[String]) -> Vec<String> {
    let mut requests: Vec<(usize, String)> = Vec::new();
    for name in names {
        match requests.last_mut() {
            Some((n, text))
                if *n < NAMES_PER_REQUEST && text.len() + name.len() < BYTES_PER_REQUEST =>
            {
                *n += 1;
                text.push('|');
                text.push_str(name);
            }
            _ => requests.push((1, name.clone())),
        }
    }
    requests.into_iter().map(|(_, text)| text).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::genre_merge::merge_genres;

    fn genres(names: &[&str]) -> Vec<Genre> {
        merge_genres(
            names
                .iter()
                .map(|n| Genre {
                    name: (*n).into(),
                    ..Genre::default()
                })
                .collect(),
        )
    }

    fn songs(ids: &[&str]) -> Vec<Track> {
        ids.iter().map(|id| Track::new(*id, *id)).collect()
    }

    #[test]
    fn a_genre_is_asked_for_under_every_server_name_that_holds_it() {
        let all = genres(&["J-Pop", "Holiday, J-Pop", "j pop; Rock", "Pop"]);
        assert_eq!(
            server_names(&all, "J-Pop"),
            ["J-Pop", "Holiday, J-Pop", "j pop; Rock"]
        );
        assert_eq!(server_names(&all, "pop"), ["Pop"]);
        assert_eq!(server_names(&all, "Jazz"), ["Jazz"], "unknown: as it is");
        // A text remembered before genres were taken apart.
        assert_eq!(
            server_names(&all, "Holiday, Pop"),
            ["Holiday, J-Pop", "Pop"]
        );
    }

    #[test]
    fn the_answers_take_turns_without_doubles() {
        let mix = in_turns(
            vec![
                Ok(songs(&["a", "b", "c"])),
                Err(MusicError::NotFound),
                Ok(songs(&["a", "d"])),
            ],
            3,
        )
        .expect("two answered");
        let ids: Vec<&str> = mix.iter().map(|t| t.id.as_str()).collect();
        assert_eq!(ids, ["a", "b", "d"]);
        assert_eq!(
            in_turns(vec![Err(MusicError::NotFound)], 3),
            Err(MusicError::NotFound)
        );
        assert_eq!(in_turns(Vec::new(), 3), Ok(Vec::new()));
    }

    #[test]
    fn many_names_are_spread_over_requests_and_none_is_lost() {
        let names: Vec<String> = (0..350).map(|i| format!("Genre {i}, Pop")).collect();
        let requests = piped(&names);
        assert!(requests.len() > 1);
        assert!(requests.iter().all(|r| r.len() <= BYTES_PER_REQUEST));
        let back: Vec<&str> = requests.iter().flat_map(|r| r.split('|')).collect();
        assert_eq!(back, names);
        assert!(piped(&[]).is_empty());
    }
}
