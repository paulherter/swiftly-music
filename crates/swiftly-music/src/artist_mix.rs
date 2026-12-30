//! **The mix of an artist begins with the artist.** What a server calls similar comes in any order, and
//! often without the one it was asked for; the mix carries that name and shows the first song's cover.

use crate::model::Track;
use crate::source::{MixTarget, MusicError, MusicSource};

/// **The artist mix**: songs like those of the artist `id`, one of the artist's own first, at most
/// `count`.
pub async fn artist_mix(
    source: &dyn MusicSource,
    id: &str,
    name: &str,
    count: usize,
) -> Result<Vec<Track>, MusicError> {
    let target = MixTarget::Artist {
        id: id.to_owned(),
        name: name.to_owned(),
    };
    let mut mix = source.instant_mix(&target, count).await?;
    if mix.is_empty() || leads(&mut mix, id) {
        return Ok(mix);
    }
    // Strangers only: without an own song the mix still plays.
    if let Some(own) = own_song(source, id).await {
        mix.insert(0, own);
        mix.truncate(count);
    }
    Ok(mix)
}

fn is_by(track: &Track, id: &str) -> bool {
    track.artist_id.as_deref() == Some(id)
        || track
            .artist_refs
            .iter()
            .any(|a| a.id.as_deref() == Some(id))
}

/// Puts the first song of the artist to the front, the others keep their order.
fn leads(mix: &mut [Track], id: &str) -> bool {
    let Some(at) = mix.iter().position(|t| is_by(t, id)) else {
        return false;
    };
    mix[..=at].rotate_right(1);
    true
}

async fn own_song(source: &dyn MusicSource, id: &str) -> Option<Track> {
    let albums = source.artist(id).await.ok()?.albums;
    let tracks = source.album(&albums.first()?.id).await.ok()?.tracks;
    tracks.into_iter().find(|t| is_by(t, id))
}

#[cfg(test)]
mod tests {
    use futures_executor::block_on;

    use super::*;
    use crate::ids::AccountKey;
    use crate::mock::MockSource;
    use crate::model::{Album, Artist, SourceKind};

    fn song(id: &str, artist: &str, album: &str) -> Track {
        Track {
            artist_id: Some(artist.into()),
            album_id: Some(album.into()),
            ..Track::new(id, id)
        }
    }

    fn mix(answer: Vec<Track>) -> Vec<String> {
        let album = Album {
            artist_id: Some("k1".into()),
            ..Album::new("a1", "Own")
        };
        let source = MockSource::new(
            SourceKind::Subsonic,
            AccountKey::new("https://music.example.org", "anna"),
            "anna",
        )
        .with_artists(vec![Artist::new("k1", "Karla")])
        .with_albums(vec![album])
        .with_tracks(vec![song("own", "k1", "a1")])
        .with_artist_mix(answer);
        let mix = block_on(artist_mix(&source, "k1", "Karla", 3)).expect("a mix");
        mix.into_iter().map(|t| t.id).collect()
    }

    #[test]
    fn a_song_of_the_artist_leads_its_mix() {
        let stranger = |id: &str| song(id, "k2", "a2");
        assert_eq!(
            mix(vec![stranger("s1"), stranger("s2"), song("t1", "k1", "a1")]),
            ["t1", "s1", "s2"]
        );
        // The server names strangers only: a song from the artist's own albums comes first.
        assert_eq!(
            mix(vec![stranger("s1"), stranger("s2"), stranger("s3")]),
            ["own", "s1", "s2"]
        );
        assert!(mix(Vec::new()).is_empty());
    }
}
