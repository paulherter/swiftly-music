//! **The seam to the player.** A screen that starts music (the album page now, artist, playlist and
//! the mixes later) sends a [`PlayRequest`] to a [`PlaySink`]; the player view model implements
//! the sink and turns the request into a queue.

use std::sync::Arc;

use swiftly_l10n::{Arg, Translator};
use swiftly_music::MusicSource;
use swiftly_music::model::{CollectionKind, CollectionRef, Track};
use swiftly_net::HttpTransport;

use crate::core::{DownloadRequest, MusicCore};
use crate::sign_in_text::music_error_text;

/// "Play this".
#[derive(Debug, Clone, PartialEq)]
pub struct PlayRequest {
    /// What is played: the player remembers it as the context of the queue and the recent list
    /// holds it.
    pub collection: CollectionRef,
    /// The tracks in play order, as the screen shows them.
    pub tracks: Vec<Track>,
    /// The index in `tracks` to start with (0 for "play all" and for "shuffle").
    pub start: usize,
    /// Play in random order: the player shuffles `tracks`.
    pub shuffle: bool,
}

/// Who plays a [`PlayRequest`].
pub trait PlaySink: Send + Sync {
    /// Takes the request; must not block.
    fn play(&self, request: PlayRequest);

    /// Puts the tracks behind the song that plays (`next`) or at the end of the queue; on an
    /// empty queue they start playing. Must not block.
    fn enqueue(&self, _tracks: Vec<swiftly_music::model::Track>, _next: bool) {}
}

/// **One song joins the queue** (the swipe and menu actions "Als Nächstes" / "Zur Warteschlange"
/// on every song row): the track at `index` of `tracks`, behind the song that plays (`next`) or at
/// the end. An index past the list does nothing. Every page that lists songs goes through this.
pub(crate) fn enqueue_at(sink: &dyn PlaySink, tracks: &[Track], index: usize, next: bool) {
    if let Some(track) = tracks.get(index) {
        sink.enqueue(vec![track.clone()], next);
    }
}

/// Like [`enqueue_at`], for a row that names its song by id (search hits and the library's songs
/// list, where the row's place is not the place in one list). An unknown id does nothing.
pub(crate) fn enqueue_by_id<'a>(
    sink: &dyn PlaySink,
    tracks: impl IntoIterator<Item = &'a Track>,
    id: &str,
    next: bool,
) {
    if let Some(track) = tracks.into_iter().find(|t| t.id == id) {
        sink.enqueue(vec![track.clone()], next);
    }
}

/// **"Laden" / "Download entfernen" on one song row**: only that song, for every page that lists
/// songs. Call it outside the page's lock (the answer rings the page back).
pub(crate) fn request_song_download<T: HttpTransport + 'static>(
    core: &MusicCore<T>,
    track: Option<Track>,
    on: bool,
) {
    let Some(track) = track else {
        return;
    };
    core.request_download(if on {
        DownloadRequest::Song { track }
    } else {
        DownloadRequest::RemoveSong { id: track.id }
    });
}

/// Whether a collection id names a mix no page of the app can open again (`mix:t:` to a song,
/// `mix:a:` to an album, `mix:p:` to a playlist). A genre mix has its page.
pub(crate) fn is_passing_mix(id: &str) -> bool {
    id.starts_with("mix:") && !id.starts_with(crate::start::GENRE_MIX_PREFIX)
}

/// What a mix to something named `name` is played from; `id` is `<kind>:<id of the server>`.
pub(crate) fn passing_mix(tr: &Translator, id: &str, name: &str) -> CollectionRef {
    CollectionRef::new(
        CollectionKind::Playlist,
        format!("mix:{id}"),
        tr.t_args("Mix zu %@", &[Arg::Str(name.to_owned())]),
    )
}

/// How many songs "Mix zu diesem Song" holds, the song itself included.
pub(crate) const SONG_MIX_SIZE: usize = 50;

/// What a mix to `track` is played from.
pub(crate) fn song_mix_of(tr: &Translator, track: &Track) -> CollectionRef {
    passing_mix(tr, &format!("t:{}", track.id), &track.title)
}

/// **"Mix zu diesem Song"** (the per-song intent of every page that lists songs): asks the source
/// for songs like `track` and plays the answer, the song first, as a mix named after the song.
/// The call runs on the host's spawner. When the server has no mix or refuses, the song that plays
/// goes on and `failed` gets the sentence for the page's notice (call it outside the page's
/// lock). No source or an unknown song does nothing.
pub(crate) fn start_song_mix<T: HttpTransport + 'static>(
    core: &MusicCore<T>,
    source: Option<Arc<dyn MusicSource>>,
    sink: Arc<dyn PlaySink>,
    translator: &Translator,
    track: Option<Track>,
    failed: impl FnOnce(String) + Send + 'static,
) {
    let (Some(source), Some(track)) = (source, track) else {
        return;
    };
    let collection = song_mix_of(translator, &track);
    let translator = translator.clone();
    let (me, wish) = (core.clone(), core.wish_play());
    core.inner().host.spawner.spawn(Box::pin(async move {
        let answer = source.similar_songs(&track, SONG_MIX_SIZE).await;
        if !me.still_wished(&wish) {
            return;
        }
        match answer {
            Ok(tracks) if !tracks.is_empty() => sink.play(PlayRequest {
                collection,
                tracks,
                start: 0,
                shuffle: false,
            }),
            Ok(_) => failed(translator.t("Zu diesem Song gibt es keinen Mix.")),
            Err(error) => failed(music_error_text(&translator, &error)),
        }
    }));
}

/// The track at `index`, for a row that names its song by place.
pub(crate) fn track_at(tracks: &[Track], index: usize) -> Option<Track> {
    tracks.get(index).cloned()
}

/// The track with `id`, for a row that names its song by id.
pub(crate) fn track_by_id<'a>(
    tracks: impl IntoIterator<Item = &'a Track>,
    id: &str,
) -> Option<Track> {
    tracks.into_iter().find(|t| t.id == id).cloned()
}
