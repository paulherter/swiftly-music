//! **`ArtistVm`: one artist page.** Head (photo, name, facts, genres, heart), Top-Songs, Alben and
//! Singles, and a seam for releases the server does not have yet ([`MissingReleases`]; the
//! requests of a Swiftly Engine plug in there, [`crate::RequestsVm`]).
//!
//! The screen is one enum ([`ArtistScreen`]): loading, loaded, error. Top-Songs ask the server
//! for the artist's most played ([`ArtistVm::TOP_SONGS`]); a failing Top-Songs request leaves the
//! section empty, the page still opens. Singles are the albums [`is_single`] says so (the rule of
//! the library: they stand on the artist's page, not in the album list).
//!
//! When the server gives no answer the page shows what the device holds of the artist: the downloaded
//! albums and the loaded songs that are on none of them. "Abspielen" and "Zufall" then play the loaded songs.

use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use swiftly_images::CoverTint;
use swiftly_l10n::{Arg, Locale, Translator};
use swiftly_music::library_order::LibraryEntry;
use swiftly_music::list_state::is_connectivity;
use swiftly_music::model::{Album, AlbumKind, Artist, CollectionRef, ImageRef, Track};
use swiftly_music::release_kind::is_single;
use swiftly_music::source::{ArtistDetail, FavouriteTarget};
use swiftly_music::{MusicError, MusicSource};
use swiftly_net::HttpTransport;
use swiftly_runtime::bell::Changed;

use crate::cell::Cell;
use crate::core::MusicCore;
use crate::downloaded::{ArtistOnDevice, artist_on_device};
use crate::engine_missing::EngineMissing;
use crate::favourites::flip_album;
use crate::network::{Asked, Comeback, Piece};
use crate::play::{
    PlayRequest, PlaySink, enqueue_at, request_song_download, start_song_mix, track_at,
};
use crate::rows::{
    AlbumCard, EntityRow, SongRow, album_card, album_cards, albums_text, entity_row, hide_hearts,
    song_rows, songs_text,
};
use crate::sign_in_text::music_error_text;
use crate::view::{ImageUrls, Now, tint_key};

/// Bits of the parts of [`ArtistVm`].
pub mod artist_part {
    /// The whole page.
    pub const VIEW: u32 = 1;
}

/// A release of the artist that the server does not hold (yet).
#[derive(Debug, Clone, PartialEq)]
pub struct MissingRelease {
    /// What [`ArtistIntent::RequestMissing`] takes; from [`crate::RequestsVm`] it is `album:<mbid>`, the
    /// key of the item's status there.
    pub key: String,
    /// The title.
    pub title: String,
    /// The year, if known.
    pub year: Option<i32>,
    /// How it was released, if known.
    pub kind: Option<AlbumKind>,
    /// The cover's address, if the list has one.
    pub image_url: Option<String>,
    /// The artist's name (what the request sends along).
    pub artist: String,
    /// The `Authorization` value the cover's address wants, if it does.
    pub image_auth: Option<String>,
    /// Where the request for it stands.
    pub phase: RequestPhase,
}

/// The cover the Engine holds for an album the library has without a picture of its own.
#[derive(Debug, Clone, PartialEq)]
pub struct LibraryCover {
    /// The release's title as the Engine knows it.
    pub title: String,
    /// The cover's address.
    pub image_url: String,
    /// The `Authorization` value the address wants.
    pub image_auth: Option<String>,
}

/// **Where the request for one missing release stands**: idle, sending, requested or failed.
/// `Requested` also comes from the server when the person asked for it before.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RequestPhase {
    /// Not asked for.
    #[default]
    Idle,
    /// The request is on its way.
    Sending,
    /// Asked for ("Angefragt").
    Requested,
    /// The request did not go through; a tap tries again.
    Failed,
}

/// Who made the artist's picture (the Engine filled it from Wikimedia Commons).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PhotoCredit {
    /// The photographer, if named.
    pub author: Option<String>,
    /// The licence ("CC BY-SA 4.0").
    pub license: String,
    /// The picture's page at its source.
    pub source_url: String,
}

/// Where the biography comes from (the Engine filled it from Wikipedia).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AboutSource {
    /// The source's name ("Wikipedia").
    pub name: String,
    /// The article.
    pub url: String,
    /// The licence ("CC BY-SA 4.0").
    pub license: String,
}

/// What the Engine knows of the artist beyond the library: a picture and a biography it filled
/// in from open sources, each with its credit (the licences ask for it to be shown).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ArtistProfile {
    /// The picture's address (without a size; the head sizes it).
    pub photo_url: Option<String>,
    /// The `Authorization` value the picture's address wants.
    pub image_auth: Option<String>,
    /// The biography as plain text.
    pub about: Option<String>,
    /// Who made the picture.
    pub photo_credit: Option<PhotoCredit>,
    /// Where the biography comes from.
    pub about_source: Option<AboutSource>,
}

/// What [`MissingReleases::fetch`] brings: the missing releases, the covers of library albums and
/// what the source knows of the artist beyond the library.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Fetched {
    /// The artist's releases that the server does not hold.
    pub missing: Vec<MissingRelease>,
    /// Covers of albums the library holds without a picture.
    pub covers: Vec<LibraryCover>,
    /// The picture and biography the source adds, if any.
    pub profile: Option<ArtistProfile>,
}

/// **The seam for missing releases.** The host (or a later step) brings a list of what the artist
/// released that the server lacks; the page shows it as its own section. Returning an empty list is
/// always fine.
pub trait MissingReleases: Send + Sync {
    /// The artist's releases that the server does not hold.
    fn missing(
        &self,
        artist_id: &str,
        artist_name: &str,
    ) -> Pin<Box<dyn Future<Output = Vec<MissingRelease>> + Send>>;

    /// The missing releases and the covers of albums the library holds without a picture. The covers are
    /// empty by default.
    fn fetch(
        &self,
        artist_id: &str,
        artist_name: &str,
    ) -> Pin<Box<dyn Future<Output = Fetched> + Send>> {
        let missing = self.missing(artist_id, artist_name);
        Box::pin(async move {
            Fetched {
                missing: missing.await,
                ..Fetched::default()
            }
        })
    }

    /// Asks for one release ("Album holen"); whether the server took it. Never by default.
    fn request(&self, _release: MissingRelease) -> Pin<Box<dyn Future<Output = bool> + Send>> {
        Box::pin(async { false })
    }
}

/// The head of the page.
#[derive(Debug, Clone, PartialEq)]
pub struct ArtistHead {
    /// The artist's name.
    pub name: String,
    /// The wide picture (the server's backdrop, else the photo).
    pub hero: Option<ImageUrls>,
    /// The round photo, if the server has one.
    pub photo: Option<ImageUrls>,
    /// The key of the tint: of the photo, else of the hero. The rows and tiles of the artist show the
    /// photo, so the page has their colour.
    pub tint_key: Option<String>,
    /// "7 Alben \u{b7} 40 Songs": the parts the server knows.
    pub facts: String,
    /// The artist's genres, most frequent first.
    pub genres: Vec<String>,
    /// The artist's heart; `None` where the server has no artist hearts.
    pub favourite: Option<bool>,
    /// The biography as plain text; `None` where the server has none.
    pub about: Option<String>,
    /// The `Authorization` value the picture's addresses want (a picture the Engine filled in).
    pub image_auth: Option<String>,
    /// "Foto: Autor · Lizenz" and "Text: Wikipedia · Lizenz", one per line: the credits of the
    /// picture and the biography; `None` where nothing was filled in from an open source.
    pub credit: Option<String>,
    /// Where the credit leads: the picture's source page, else the biography's article.
    pub credit_url: Option<String>,
    /// Without a picture (`hero` is `None`): the cover of the newest release, else of the newest album
    /// the artist appears on. A cover, no portrait.
    pub stand_in: Option<ImageUrls>,
    /// The key of the tint of `stand_in`.
    pub stand_in_tint_key: Option<String>,
}

/// The screen as one enum.
// One value per page: boxing the loaded page would only add indirection for the host.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, PartialEq)]
pub enum ArtistScreen {
    /// Placeholders.
    Loading,
    /// The page.
    Loaded {
        /// The head.
        head: ArtistHead,
        /// The most played songs (may be empty).
        top_songs: Vec<SongRow>,
        /// Albums, newest year first.
        albums: Vec<AlbumCard>,
        /// Singles.
        singles: Vec<AlbumCard>,
        /// Releases the server lacks (empty without a [`MissingReleases`] source).
        missing: Vec<MissingRelease>,
        /// Artists the server finds similar (up to [`ArtistVm::SIMILAR`]; empty if it has none or
        /// the request failed).
        similar: Vec<EntityRow>,
        /// Albums of other artists the artist appears on ("Erscheint auf"); empty if none.
        appears_on: Vec<AlbumCard>,
    },
    /// Loading failed.
    Error {
        /// What went wrong, in words.
        message: String,
        /// The button.
        retry_label: String,
    },
}

/// The one part of [`ArtistVm`].
#[derive(Debug, Clone, PartialEq)]
pub struct ArtistView {
    /// The screen.
    pub screen: ArtistScreen,
    /// A heart or a play that failed, in words, until the next intent.
    pub notice: Option<String>,
    /// The play button.
    pub play_label: String,
    /// The shuffle button.
    pub shuffle_label: String,
    /// "Top-Songs"; "Songs" while the page shows only what is on the device.
    pub top_songs_title: String,
    /// "Alben".
    pub albums_title: String,
    /// "Singles".
    pub singles_title: String,
    /// "Über <name>": the heading of the biography (the plain "Über" before the page is loaded).
    pub about_title: String,
    /// "Ähnliche Künstler": the heading of the similar artists.
    pub similar_title: String,
    /// "Erscheint auf": the heading of the albums the artist appears on.
    pub appears_title: String,
    /// "Fehlt noch": the heading of the missing releases.
    pub missing_title: String,
    /// "Alle holen": the pill over the missing releases.
    pub get_all_label: String,
    /// Why the page shows only what is on the device, in words: the server gave no answer. `None`
    /// as soon as it does.
    pub outage: Option<String>,
}

/// What the screen can ask of [`ArtistVm`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ArtistIntent {
    /// The page appears: loads (once).
    Load,
    /// "Erneut versuchen".
    Retry,
    /// "Abspielen": the Top-Songs in order.
    PlayTop,
    /// "Zufall": all the artist's songs, shuffled.
    Shuffle,
    /// A tap on a Top-Songs row.
    PlayFrom {
        /// The row's `index`.
        index: u32,
    },
    /// **Play next** on a Top-Songs row: the song goes right behind the running one.
    SongPlayNext {
        /// The row's `index`.
        index: u32,
    },
    /// **Add to queue** on a Top-Songs row: the song goes to the end of the queue.
    SongAddToQueue {
        /// The row's `index`.
        index: u32,
    },
    /// **"Mix zu diesem Song"** on a Top-Songs row: a mix of songs like that one.
    SongMix {
        /// The row's `index`.
        index: u32,
    },
    /// **"Laden"** on a Top-Songs row: only that song.
    DownloadSong {
        /// The row's `index`.
        index: u32,
    },
    /// **"Download entfernen"** on a Top-Songs row.
    RemoveSongDownload {
        /// The row's `index`.
        index: u32,
    },
    /// A tap on the heart of a Top-Songs row.
    ToggleSongHeart {
        /// The row's `index`.
        index: u32,
    },
    /// A tap on the artist's heart.
    ToggleArtistHeart,
    /// "Alle holen": asks for every missing release in one batch.
    GetAllMissing,
    /// **"Album holen"** on a missing release (its `key`): idle or failed becomes sending, then
    /// requested or failed. Anything already sending or requested is left alone.
    RequestMissing {
        /// The release's `key`.
        key: String,
    },
    /// The notice was read.
    DismissNotice,
    /// The player's current track changed.
    SetPlaying {
        /// The track's id.
        track_id: Option<String>,
    },
}

/// What one load brings: the page, the Top-Songs, the similar artists, the songs the artist appears on
/// with the albums those songs sit on (without the artist's own), the missing releases with the covers
/// and the profile. Every piece but the page may fail on its own.
struct LoadedParts {
    detail: ArtistDetail,
    top: Piece<Vec<Track>>,
    similar: Piece<Vec<Artist>>,
    appears: Piece<(Vec<Track>, Vec<Album>)>,
    beyond: Piece<(Vec<MissingRelease>, Vec<LibraryCover>)>,
    profile: Piece<Option<ArtistProfile>>,
}

/// The answer as a piece: empty when the request failed.
fn piece<V: Default>(answer: Result<V, MusicError>) -> Piece<V> {
    Piece {
        whole: answer.is_ok(),
        value: answer.unwrap_or_default(),
    }
}

#[allow(clippy::large_enum_variant)]
enum Data {
    Loading,
    Loaded {
        detail: ArtistDetail,
        top: Vec<Track>,
        missing: Vec<MissingRelease>,
        similar: Vec<Artist>,
        /// The songs of the artist on other artists' albums (samplers, features).
        appears: Vec<Track>,
        /// The albums those songs are on.
        appears_on: Vec<Album>,
        /// Covers the Engine holds for albums the library has without a picture.
        covers: Vec<LibraryCover>,
        /// The picture and biography the Engine filled in.
        profile: Option<ArtistProfile>,
    },
    Failed(MusicError),
}

struct Live {
    data: Data,
    /// The artist's loaded songs, while the page shows only what is on the device: the server gave no answer.
    on_device: Option<Vec<Track>>,
    /// Why the server gave no answer, for [`ArtistView::outage`]; read only with `on_device`.
    unreached: Option<MusicError>,
    loading: bool,
    /// What the request on its way has to respect.
    asked: Asked,
    run: u64,
    playing: Option<String>,
    notice: Option<String>,
    heart_in_flight: bool,
    /// What the person asked for on this page, by release key.
    phases: HashMap<String, RequestPhase>,
}

impl Live {
    /// A request for the page leaves now.
    fn asked_now(&mut self) {
        let own = match &self.data {
            Data::Loaded { detail, .. } if !self.heart_in_flight => Some(detail.artist.favourite),
            _ => None,
        };
        self.asked.start(own);
    }

    /// Without an answer of the server: what the device holds of the artist.
    fn show_device(&mut self, kept: ArtistOnDevice, hearts: impl Fn(&mut [Track])) {
        let ArtistOnDevice {
            artist,
            albums,
            appears_on,
            mut songs,
            mut loose,
        } = kept;
        hearts(&mut songs);
        hearts(&mut loose);
        self.data = Data::Loaded {
            detail: ArtistDetail {
                artist,
                albums,
                track_count: u32::try_from(songs.len()).ok(),
                genres: Vec::new(),
                about: None,
            },
            top: loose,
            missing: Vec::new(),
            similar: Vec::new(),
            appears: Vec::new(),
            appears_on,
            covers: Vec::new(),
            profile: None,
        };
        self.on_device = Some(songs);
    }

    /// Puts the answer on the page. What is shown stays where a request of the answer failed.
    fn take_parts(&mut self, parts: LoadedParts) {
        let LoadedParts {
            mut detail,
            top,
            similar,
            appears,
            beyond,
            profile,
        } = parts;
        if self.on_device.take().is_some() {
            // Songs from the device are no Top-Songs: a piece that failed must not keep them.
            self.data = Data::Loading;
        }
        let shown = match std::mem::replace(&mut self.data, Data::Loading) {
            Data::Loaded {
                detail,
                top,
                missing,
                similar,
                appears,
                appears_on,
                covers,
                profile,
            } => Some((
                detail.artist.favourite,
                top,
                similar,
                (appears, appears_on),
                (missing, covers),
                profile,
            )),
            Data::Loading | Data::Failed(_) => None,
        };
        let (old_top, old_similar, old_appears, old_beyond, old_profile) = match shown {
            Some((favourite, top, similar, appears, beyond, profile)) => {
                detail.artist.favourite =
                    self.asked
                        .own_heart(favourite, detail.artist.favourite, self.heart_in_flight);
                (
                    Some(top),
                    Some(similar),
                    Some(appears),
                    Some(beyond),
                    Some(profile),
                )
            }
            None => (None, None, None, None, None),
        };
        let (appears, appears_on) = appears.over(old_appears);
        let mut top = top.over(old_top);
        // A page without albums of its own shows the songs it is on as its Top-Songs.
        if top.is_empty() && detail.albums.is_empty() {
            top = appears.iter().take(TOP_SONGS).cloned().collect();
        }
        let (mut missing, covers) = beyond.over(old_beyond);
        // The catalogue may know a release the library holds under the same title already.
        missing.retain(|m| {
            !detail
                .albums
                .iter()
                .any(|a| swiftly_engine_music::names_match(&a.title, &m.title))
        });
        self.data = Data::Loaded {
            detail,
            top,
            missing,
            similar: similar.over(old_similar),
            appears,
            appears_on,
            covers,
            profile: profile.over(old_profile),
        };
    }
}

/// How many Top-Songs the page asks for.
const TOP_SONGS: usize = 5;

struct Shell<T: HttpTransport + 'static> {
    core: MusicCore<T>,
    source: Option<Arc<dyn MusicSource>>,
    artist_id: String,
    sink: Arc<dyn PlaySink>,
    translator: Translator,
    locale: String,
    now: Now,
    missing: Mutex<Option<Arc<dyn MissingReleases>>>,
    live: Mutex<Live>,
    comeback: Comeback,
    cell: Cell<ArtistView>,
}

/// One artist page's view model.
pub struct ArtistVm<T: HttpTransport + 'static> {
    shell: Arc<Shell<T>>,
}

impl<T: HttpTransport + 'static> Clone for ArtistVm<T> {
    fn clone(&self) -> Self {
        Self {
            shell: Arc::clone(&self.shell),
        }
    }
}

impl<T: HttpTransport + 'static> ArtistVm<T> {
    /// How many Top-Songs the page asks for.
    pub const TOP_SONGS: usize = TOP_SONGS;

    /// How many songs the page asks for that the artist is on beyond the own albums.
    pub const APPEARS: usize = 100;

    /// How many albums "Erscheint auf" shows at most.
    pub const APPEARS_ALBUMS: usize = 20;

    /// How many similar artists the page asks for.
    pub const SIMILAR: usize = 12;

    /// The page of `artist_id` on the core's active account. Send [`ArtistIntent::Load`] when it
    /// appears.
    pub fn new(
        core: MusicCore<T>,
        locale: Locale,
        artist_id: impl Into<String>,
        sink: Arc<dyn PlaySink>,
        now: Now,
    ) -> Self {
        let source = core.active_source();
        let shell = Shell {
            core,
            source,
            artist_id: artist_id.into(),
            sink,
            locale: locale.tag(),
            translator: Translator::new(locale),
            now,
            missing: Mutex::new(None),
            live: Mutex::new(Live {
                data: Data::Loading,
                on_device: None,
                unreached: None,
                loading: false,
                asked: Asked::default(),
                run: 0,
                playing: None,
                notice: None,
                heart_in_flight: false,
                phases: HashMap::new(),
            }),
            comeback: Comeback::default(),
            cell: Cell::new(ArtistView {
                screen: ArtistScreen::Loading,
                notice: None,
                play_label: String::new(),
                shuffle_label: String::new(),
                top_songs_title: String::new(),
                albums_title: String::new(),
                singles_title: String::new(),
                about_title: String::new(),
                similar_title: String::new(),
                appears_title: String::new(),
                missing_title: String::new(),
                get_all_label: String::new(),
                outage: None,
            }),
        };
        let vm = Self {
            shell: Arc::new(shell),
        };
        vm.rebuild();
        let weak = Arc::downgrade(&vm.shell);
        vm.shell.core.listen_hearts(move |id, on| {
            weak.upgrade().is_some_and(|shell| {
                Self { shell }.heart_elsewhere(id, on);
                true
            })
        });
        let weak = Arc::downgrade(&vm.shell);
        vm.shell.core.listen_downloads(move || {
            weak.upgrade().is_some_and(|shell| {
                Self { shell }.rebuild();
                true
            })
        });
        let weak = Arc::downgrade(&vm.shell);
        vm.shell.core.listen_collection_hearts(move |target, on| {
            weak.upgrade().is_some_and(|shell| {
                Self { shell }.collection_heart(target, on);
                true
            })
        });
        let weak = Arc::downgrade(&vm.shell);
        vm.shell.core.listen_network(move || {
            weak.upgrade().is_some_and(|shell| {
                Self { shell }.network_back();
                true
            })
        });
        vm
    }

    /// Plugs in the list of missing releases (before `Load`).
    pub fn set_missing_releases(&self, source: Arc<dyn MissingReleases>) {
        *self
            .shell
            .missing
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(source);
    }

    fn live(&self) -> MutexGuard<'_, Live> {
        self.shell
            .live
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// What the page shows now.
    pub fn view(&self) -> Arc<ArtistView> {
        self.shell.cell.get()
    }

    /// The version of the view model.
    pub fn version(&self) -> u64 {
        self.shell.cell.version()
    }

    /// Waits until the view model is newer than `seen`. While somebody waits here the page counts as
    /// looked at: it follows the network's return.
    pub fn changed(&self, seen: u64) -> Changed {
        let changed = self.shell.cell.changed(seen);
        self.catch_up();
        changed
    }

    /// **The photo (without one, the hero) was decoded**: computes its tint once under the head's `tint_key`.
    pub fn cover_seen(&self, rgba: &[u8], width: usize, height: usize) -> Option<CoverTint> {
        let key = match &self.view().screen {
            ArtistScreen::Loaded { head, .. } => head.tint_key.clone(),
            _ => None,
        }?;
        self.shell.core.cover_seen(&key, rgba, width, height)
    }

    /// An intent from the screen. Never blocks.
    pub fn send(&self, intent: ArtistIntent) {
        match intent {
            ArtistIntent::Load => self.load(false),
            ArtistIntent::Retry => self.load(true),
            ArtistIntent::PlayTop => {
                if !self.play_device(false) {
                    self.play_top(0);
                }
            }
            ArtistIntent::PlayFrom { index } => self.play_top(index as usize),
            ArtistIntent::SongPlayNext { index } => self.enqueue_top(index as usize, true),
            ArtistIntent::SongAddToQueue { index } => self.enqueue_top(index as usize, false),
            ArtistIntent::DownloadSong { index } => {
                request_song_download(&self.shell.core, self.top_song(index), true);
            }
            ArtistIntent::RemoveSongDownload { index } => {
                request_song_download(&self.shell.core, self.top_song(index), false);
            }
            ArtistIntent::SongMix { index } => self.song_mix(index),
            ArtistIntent::Shuffle => {
                if !self.play_device(true) {
                    self.play_everything(true);
                }
            }
            ArtistIntent::ToggleSongHeart { index } => self.toggle_song(index as usize),
            ArtistIntent::ToggleArtistHeart => self.toggle_artist(),
            ArtistIntent::GetAllMissing => self.get_all_missing(),
            ArtistIntent::RequestMissing { key } => self.request_missing(&key),
            ArtistIntent::DismissNotice => {
                self.live().notice = None;
                self.rebuild();
            }
            ArtistIntent::SetPlaying { track_id } => {
                self.live().playing = track_id;
                self.rebuild();
            }
        }
    }

    fn heart_elsewhere(&self, id: &str, on: bool) {
        let changed = {
            let mut live = self.live();
            if live.loading {
                live.asked.heart(id, on);
            }
            match &mut live.data {
                Data::Loaded { top, .. } => {
                    let mut any = false;
                    for t in top.iter_mut().filter(|t| t.id == id && t.favourite != on) {
                        t.favourite = on;
                        any = true;
                    }
                    any
                }
                _ => false,
            }
        };
        if changed {
            self.rebuild();
        }
    }

    /// The heart of the artist or of an album on the page changed, here or on another screen.
    fn collection_heart(&self, target: &FavouriteTarget, on: bool) {
        let changed = {
            let mut live = self.live();
            let Data::Loaded {
                detail, appears_on, ..
            } = &mut live.data
            else {
                return;
            };
            let artist = &mut detail.artist;
            let own = matches!(target, FavouriteTarget::Artist(id) if *id == artist.id)
                && std::mem::replace(&mut artist.favourite, on) != on;
            let albums = flip_album(&mut detail.albums, target, on);
            let others = flip_album(appears_on, target, on);
            own || albums || others
        };
        if changed {
            self.rebuild();
        }
    }

    // ---- loading

    fn load(&self, retry: bool) {
        let run = {
            let mut live = self.live();
            let wanted = match live.data {
                Data::Loading => !live.loading,
                Data::Failed(_) => retry,
                Data::Loaded { .. } => live.on_device.is_some() && !live.loading,
            };
            if !wanted {
                return;
            }
            live.loading = true;
            live.run += 1;
            if live.on_device.is_none() {
                live.data = Data::Loading;
            }
            live.asked_now();
            live.run
        };
        self.rebuild();
        self.ask(run);
    }

    /// The network is back: asks again now when somebody looks at the page, else once somebody does.
    fn network_back(&self) {
        self.shell.comeback.note();
        self.catch_up();
    }

    /// Asks again if the page is behind and somebody looks at it.
    fn catch_up(&self) {
        if self.shell.cell.watched() && self.shell.comeback.take(&self.shell.core) {
            self.ask_again();
        }
    }

    /// The server's page again. What is shown stays until the answer is there.
    fn ask_again(&self) {
        let run = {
            let mut live = self.live();
            if live.loading {
                live.asked.again = true;
                return;
            }
            match &live.data {
                Data::Loaded { .. } => {
                    live.loading = true;
                    live.asked_now();
                    Some(live.run)
                }
                Data::Failed(error) if is_connectivity(error) => None,
                Data::Loading | Data::Failed(_) => return,
            }
        };
        match run {
            Some(run) => self.ask(run),
            None => self.load(true),
        }
    }

    /// Asks the server for the page and everything on it.
    fn ask(&self, run: u64) {
        let since = self.shell.core.heart_moment();
        let Some(source) = self.shell.source.clone() else {
            self.loaded(run, since, Err(MusicError::NotSignedIn));
            return;
        };
        let me = self.clone();
        let id = self.shell.artist_id.clone();
        let missing = self.missing_source();
        self.shell
            .core
            .inner()
            .host
            .spawner
            .spawn(Box::pin(async move {
                let result = async {
                    let detail = source.artist(&id).await?;
                    let top = piece(source.top_tracks(&detail.artist, Self::TOP_SONGS).await);
                    let similar = piece(
                        source
                            .similar_artists(&detail.artist.id, Self::SIMILAR)
                            .await,
                    );
                    let appears = piece(source.appearances(&detail.artist, Self::APPEARS).await);
                    // The albums of those songs that are not the artist's own, one page each.
                    let mut ids: Vec<String> = Vec::new();
                    for track in &appears.value {
                        if let Some(album_id) = &track.album_id {
                            let own = detail.albums.iter().any(|a| &a.id == album_id);
                            if !own && !ids.contains(album_id) && ids.len() < Self::APPEARS_ALBUMS {
                                ids.push(album_id.clone());
                            }
                        }
                    }
                    let answers =
                        futures_util::future::join_all(ids.iter().map(|id| source.album(id))).await;
                    let appears = Piece {
                        // An album that is gone is an answer too.
                        whole: appears.whole
                            && answers
                                .iter()
                                .all(|r| matches!(r, Ok(_) | Err(MusicError::NotFound))),
                        value: (
                            appears.value,
                            answers
                                .into_iter()
                                .filter_map(|r| r.ok().map(|d| d.album))
                                .collect(),
                        ),
                    };
                    let Fetched {
                        missing,
                        covers,
                        profile,
                    } = match missing {
                        Some(list) => list.fetch(&detail.artist.id, &detail.artist.name).await,
                        None => Fetched::default(),
                    };
                    // No picture of the artist on the server: the page uses the newest cover. Pictures come only from
                    // the signed-in service; free sources are the Engine's job, never a call from the app.
                    // The Engine does not say when it failed: nothing at all counts as no answer.
                    Ok::<_, MusicError>(LoadedParts {
                        detail,
                        top,
                        similar,
                        appears,
                        beyond: Piece {
                            whole: !(missing.is_empty() && covers.is_empty()),
                            value: (missing, covers),
                        },
                        profile: Piece {
                            whole: profile.is_some(),
                            value: profile,
                        },
                    })
                }
                .await;
                me.loaded(run, since, result);
            }));
    }

    /// The recent list kept the artist's picture from the last play: it takes today's.
    fn keep_picture(&self, artist: &Artist) {
        let core = &self.shell.core;
        let account = |source: &Arc<dyn MusicSource>| source.account();
        if core.active_source().as_ref().map(account) != self.shell.source.as_ref().map(account) {
            return;
        }
        let entry = CollectionRef::from_artist(artist, None);
        if core
            .active_store()
            .is_some_and(|store| store.refresh_recent(&[entry]))
        {
            core.announce_recent();
        }
    }

    /// `since`: when the request left ([`MusicCore::heart_moment`]).
    fn loaded(&self, run: u64, since: u64, result: Result<LoadedParts, MusicError>) {
        if let Some(source) = &self.shell.source {
            self.shell.core.login_seen(source, result.as_ref().err());
        }
        if let Ok(parts) = &result {
            self.keep_picture(&parts.detail.artist);
        }
        let again = {
            let mut live = self.live();
            if live.run != run {
                return;
            }
            live.loading = false;
            let again = live.asked.again && result.is_err();
            match result {
                Ok(parts) => {
                    let live = &mut *live;
                    live.take_parts(parts);
                    if let Data::Loaded {
                        detail,
                        top,
                        appears_on,
                        ..
                    } = &mut live.data
                    {
                        let hearts = self.shell.core.hearts_since(since);
                        let artist = &mut detail.artist;
                        artist.favourite = hearts.of(
                            &FavouriteTarget::Artist(artist.id.clone()),
                            artist.favourite,
                        );
                        hearts.onto_albums(&mut detail.albums);
                        hearts.onto_albums(appears_on);
                        live.asked.keep_hearts(top);
                        self.shell.core.heart_overlay(top);
                    }
                }
                // What the server said before stays.
                Err(_) if matches!(live.data, Data::Loaded { .. }) => {}
                Err(error) => {
                    let kept = is_connectivity(&error)
                        .then(|| artist_on_device(&self.shell.core, &self.shell.artist_id))
                        .flatten();
                    match kept {
                        Some(kept) => {
                            live.show_device(kept, |t| self.shell.core.heart_overlay(t));
                            live.unreached = Some(error);
                        }
                        None => live.data = Data::Failed(error),
                    }
                }
            }
            again
        };
        if again {
            self.network_back();
        }
        self.rebuild();
    }

    // ---- playing

    /// Plays the artist's loaded songs when the page shows only the device; whether it does.
    fn play_device(&self, shuffle: bool) -> bool {
        let Some(artist) = self.artist() else {
            return false;
        };
        let Some(tracks) = self.live().on_device.clone() else {
            return false;
        };
        self.live().notice = None;
        self.rebuild();
        self.shell.sink.play(PlayRequest {
            collection: CollectionRef::from_artist(&artist, None),
            tracks,
            start: 0,
            shuffle,
        });
        true
    }

    fn play_top(&self, start: usize) {
        let request = {
            let live = self.live();
            let Data::Loaded { detail, top, .. } = &live.data else {
                return;
            };
            if top.is_empty() && start == 0 {
                // Nothing was heard of this artist yet: "Abspielen" plays the albums.
                drop(live);
                self.play_everything(false);
                return;
            }
            if start >= top.len() {
                return;
            }
            PlayRequest {
                collection: CollectionRef::from_artist(&detail.artist, None),
                tracks: top.clone(),
                start,
                shuffle: false,
            }
        };
        self.live().notice = None;
        self.rebuild();
        self.shell.sink.play(request);
    }

    fn enqueue_top(&self, index: usize, next: bool) {
        let live = self.live();
        let Data::Loaded { top, .. } = &live.data else {
            return;
        };
        enqueue_at(&*self.shell.sink, top, index, next);
    }

    /// The Top-Song at this row.
    fn top_song(&self, index: u32) -> Option<Track> {
        match &self.live().data {
            Data::Loaded { top, .. } => track_at(top, index as usize),
            _ => None,
        }
    }

    fn song_mix(&self, index: u32) {
        let track = self.top_song(index);
        self.live().notice = None;
        self.rebuild();
        let me = self.clone();
        start_song_mix(
            &self.shell.core,
            self.shell.source.clone(),
            Arc::clone(&self.shell.sink),
            &self.shell.translator,
            track,
            move |notice| {
                me.live().notice = Some(notice);
                me.rebuild();
            },
        );
    }

    /// Every song of the artist's albums, in their order or shuffled.
    fn play_everything(&self, shuffle: bool) {
        let (Some(source), artist) = (self.shell.source.clone(), self.artist()) else {
            return;
        };
        let Some(artist) = artist else {
            return;
        };
        // An artist with no album of their own (a sampler's guest) plays the songs they are on.
        let appears = match &self.live().data {
            Data::Loaded { appears, .. } => appears.clone(),
            _ => Vec::new(),
        };
        self.live().notice = None;
        self.rebuild();
        let me = self.clone();
        let wish = self.shell.core.wish_play();
        self.shell
            .core
            .inner()
            .host
            .spawner
            .spawn(Box::pin(async move {
                let found = source.all_tracks(&artist).await;
                if !me.shell.core.still_wished(&wish) {
                    return;
                }
                let found = match found {
                    Ok(tracks) if tracks.is_empty() => Ok(appears),
                    other => other,
                };
                match found {
                    Ok(tracks) if !tracks.is_empty() => {
                        let collection = CollectionRef::from_artist(&artist, None);
                        if let Some(store) = me.shell.core.active_store() {
                            store.remember_recent(collection.clone(), (me.shell.now)());
                        }
                        me.shell.sink.play(PlayRequest {
                            collection,
                            tracks,
                            start: 0,
                            shuffle,
                        });
                    }
                    Ok(_) => {
                        me.live().notice = Some(me.shell.translator.t("Hier ist noch nichts"));
                        me.rebuild();
                    }
                    Err(error) => {
                        me.live().notice = Some(music_error_text(&me.shell.translator, &error));
                        me.rebuild();
                    }
                }
            }));
    }

    fn artist(&self) -> Option<Artist> {
        match &self.live().data {
            Data::Loaded { detail, .. } => Some(detail.artist.clone()),
            _ => None,
        }
    }

    // ---- hearts

    fn toggle_song(&self, index: usize) {
        let Some(source) = self.shell.source.clone() else {
            return;
        };
        let (id, on) = {
            let live = self.live();
            let Data::Loaded { top, .. } = &live.data else {
                return;
            };
            let Some(track) = top.get(index) else {
                return;
            };
            (track.id.clone(), !track.favourite)
        };
        self.live().notice = None;
        let me = self.clone();
        self.shell
            .core
            .toggle_track_heart(source, &id, on, move |error| {
                me.live().notice = Some(music_error_text(&me.shell.translator, &error));
                me.rebuild();
            });
    }

    fn toggle_artist(&self) {
        let Some(source) = self.shell.source.clone() else {
            return;
        };
        if !source.capabilities().artist_favourites {
            return;
        }
        let (target, on) = {
            let mut live = self.live();
            // The device does not know whether the heart is on.
            if live.heart_in_flight || live.on_device.is_some() {
                return;
            }
            let Data::Loaded { detail, .. } = &mut live.data else {
                return;
            };
            let on = !detail.artist.favourite;
            let target = FavouriteTarget::Artist(detail.artist.id.clone());
            if !self.shell.core.begin_collection_heart(&target, on) {
                return;
            }
            detail.artist.favourite = on;
            live.heart_in_flight = true;
            live.notice = None;
            (target, on)
        };
        self.rebuild();
        let me = self.clone();
        self.shell
            .core
            .set_heart_remote(source, target, on, move |result| {
                {
                    let mut live = me.live();
                    live.heart_in_flight = false;
                    if let Err(error) = result {
                        if let Data::Loaded { detail, .. } = &mut live.data {
                            detail.artist.favourite = !on;
                        }
                        live.notice = Some(music_error_text(&me.shell.translator, &error));
                    }
                }
                me.rebuild();
            });
    }

    // ---- view

    /// The plugged-in source, else the Engine of the active account (none for Jellyfin or Navidrome).
    fn missing_source(&self) -> Option<Arc<dyn MissingReleases>> {
        let plugged = self
            .shell
            .missing
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        plugged.or_else(|| {
            let engine = EngineMissing::for_active(&self.shell.core)?;
            Some(Arc::new(engine) as Arc<dyn MissingReleases>)
        })
    }

    /// "Album holen": one release, idle/failed to sending to requested/failed.
    fn request_missing(&self, key: &str) {
        let Some(release) = self.take_missing(key) else {
            return;
        };
        let me = self.clone();
        self.shell
            .core
            .inner()
            .host
            .spawner
            .spawn(Box::pin(async move {
                me.send_missing(release).await;
            }));
    }

    /// Marks one release as on its way; `None` when there is nothing to send (asked for already, or no
    /// longer on the page).
    fn take_missing(&self, key: &str) -> Option<MissingRelease> {
        let release = {
            let mut live = self.live();
            let Data::Loaded { missing, .. } = &live.data else {
                return None;
            };
            let release = missing.iter().find(|m| m.key == key).cloned()?;
            let now = live.phases.get(key).copied().unwrap_or(release.phase);
            if matches!(now, RequestPhase::Sending | RequestPhase::Requested) {
                return None;
            }
            live.phases.insert(key.to_owned(), RequestPhase::Sending);
            release
        };
        self.rebuild();
        Some(release)
    }

    /// Sends the request for a release [`Self::take_missing`] gave out. Whether it is asked for now.
    async fn send_missing(&self, release: MissingRelease) -> bool {
        let key = release.key.clone();
        let taken = match self.missing_source() {
            Some(source) => source.request(release).await,
            None => false,
        };
        self.finish_request(&key, taken);
        taken
    }

    fn finish_request(&self, key: &str, taken: bool) {
        let phase = if taken {
            RequestPhase::Requested
        } else {
            RequestPhase::Failed
        };
        self.live().phases.insert(key.to_owned(), phase);
        self.rebuild();
    }

    /// "Alle holen": asks for every missing release that was not asked for yet, one after the other. Two
    /// refusals in a row (the quota is used up, the server is gone) end it.
    fn get_all_missing(&self) {
        let keys: Vec<String> = match &self.live().data {
            Data::Loaded { missing, .. } => missing.iter().map(|m| m.key.clone()).collect(),
            _ => return,
        };
        let me = self.clone();
        self.shell
            .core
            .inner()
            .host
            .spawner
            .spawn(Box::pin(async move {
                let mut refused = 0;
                for key in keys {
                    let Some(release) = me.take_missing(&key) else {
                        continue;
                    };
                    if me.send_missing(release).await {
                        refused = 0;
                    } else {
                        refused += 1;
                    }
                    if refused == 2 {
                        return;
                    }
                }
            }));
    }

    fn rebuild(&self) {
        let live = self.live();
        let view = build_view(&self.shell, &live);
        self.shell.cell.put(view);
    }
}

fn build_view<T: HttpTransport + 'static>(shell: &Shell<T>, live: &Live) -> ArtistView {
    let tr = &shell.translator;
    let screen = match (&live.data, &shell.source) {
        (Data::Loading, _) => ArtistScreen::Loading,
        (Data::Failed(error), _) => ArtistScreen::Error {
            message: music_error_text(tr, error),
            retry_label: tr.t("Erneut versuchen"),
        },
        (Data::Loaded { .. }, None) => ArtistScreen::Loading,
        (
            Data::Loaded {
                detail,
                top,
                missing,
                similar,
                appears_on,
                covers,
                profile,
                ..
            },
            Some(source),
        ) => {
            let source = &**source;
            let locale = shell.locale.as_str();
            let (singles, albums): (Vec<&Album>, Vec<&Album>) =
                detail.albums.iter().partition(|a| is_single(a));
            let mut albums = albums;
            albums.sort_by_key(|a| std::cmp::Reverse(a.year.unwrap_or(i32::MIN)));
            let mut head = head_of(shell, source, detail, profile.as_ref(), appears_on);
            let mut albums = cards_with_cover(source, locale, &albums, covers);
            let mut singles = cards_with_cover(source, locale, &singles, covers);
            let mut appears_on = album_cards(source, locale, appears_on, true);
            if live.on_device.is_some() {
                head.favourite = None;
                for cards in [&mut albums, &mut singles, &mut appears_on] {
                    hide_hearts(cards);
                }
            }
            ArtistScreen::Loaded {
                head,
                top_songs: song_rows(
                    source,
                    locale,
                    top,
                    live.playing.as_deref(),
                    &shell.core.downloads(),
                ),
                albums,
                singles,
                missing: missing
                    .iter()
                    .map(|m| MissingRelease {
                        phase: live.phases.get(&m.key).copied().unwrap_or(m.phase),
                        ..m.clone()
                    })
                    .collect(),
                similar: similar
                    .iter()
                    .map(|a| entity_row(source, tr, locale, &LibraryEntry::Artist(a.clone())))
                    .collect(),
                appears_on,
            }
        }
    };
    ArtistView {
        screen,
        notice: live.notice.clone(),
        play_label: tr.t("Abspielen (Musik)"),
        shuffle_label: tr.t("Zufall"),
        top_songs_title: tr.t(if live.on_device.is_some() {
            "Songs"
        } else {
            "Top-Songs"
        }),
        albums_title: tr.t("Alben"),
        singles_title: tr.t("Singles"),
        about_title: match &live.data {
            Data::Loaded { detail, .. } => {
                tr.t_args("Über %@", &[Arg::Str(detail.artist.name.clone())])
            }
            _ => String::new(),
        },
        similar_title: tr.t("Ähnliche Künstler"),
        appears_title: tr.t("Erscheint auf"),
        missing_title: tr.t("Fehlt noch"),
        get_all_label: tr.t("Alle holen"),
        outage: live
            .unreached
            .as_ref()
            .filter(|_| live.on_device.is_some())
            .map(|e| music_error_text(tr, e))
            .filter(|text| !text.is_empty()),
    }
}

/// The cover of the newest album that has one; the first of a year wins.
fn newest_cover(albums: &[Album]) -> Option<&ImageRef> {
    albums
        .iter()
        .filter(|a| a.image.is_some())
        .rev()
        .max_by_key(|a| a.year)
        .and_then(|a| a.image.as_ref())
}

fn head_of<T: HttpTransport + 'static>(
    shell: &Shell<T>,
    source: &dyn MusicSource,
    detail: &ArtistDetail,
    profile: Option<&ArtistProfile>,
    appears_on: &[Album],
) -> ArtistHead {
    let tr = &shell.translator;
    let artist = &detail.artist;
    let hero = artist.hero_image.as_ref().or(artist.image.as_ref());
    // No picture of its own on the server: the one the Engine filled in stands in the head.
    let engine_photo = profile
        .filter(|_| hero.is_none())
        .and_then(|p| p.photo_url.as_deref())
        .map(|url| {
            let tier = |edge: u32| Some(sized_square(url, edge));
            ImageUrls {
                px120: tier(120),
                px300: tier(300),
                px600: tier(600),
                px1000: tier(1000),
                px1200: tier(1200),
            }
        });
    let stand_in = if hero.is_none() && engine_photo.is_none() {
        newest_cover(&detail.albums).or_else(|| newest_cover(appears_on))
    } else {
        None
    };
    let albums = artist
        .album_count
        .map(|n| n as usize)
        .filter(|n| *n > 0)
        .unwrap_or(detail.albums.len());
    let mut facts = Vec::new();
    if albums > 0 {
        facts.push(albums_text(tr, albums));
    }
    if let Some(n) = detail.track_count.filter(|n| *n > 0) {
        facts.push(songs_text(tr, n as usize));
    }
    ArtistHead {
        name: artist.name.clone(),
        hero: hero
            .map(|i| ImageUrls::of(source, i))
            .or_else(|| engine_photo.clone()),
        tint_key: artist
            .image
            .as_ref()
            .or(hero)
            .and_then(|i| tint_key(source, i))
            .or_else(|| engine_photo.as_ref().and_then(|p| p.px300.clone())),
        photo: artist
            .image
            .as_ref()
            .map(|i| ImageUrls::of(source, i))
            .or(engine_photo),
        facts: facts.join(" \u{b7} "),
        genres: detail.genres.clone(),
        favourite: source
            .capabilities()
            .artist_favourites
            .then_some(artist.favourite),
        about: detail
            .about
            .clone()
            .or_else(|| profile.and_then(|p| p.about.clone())),
        image_auth: profile
            .filter(|_| hero.is_none())
            .and_then(|p| p.image_auth.clone()),
        credit: profile.and_then(|p| credit_text(tr, p)),
        credit_url: profile.and_then(|p| {
            p.photo_credit
                .as_ref()
                .map(|c| c.source_url.clone())
                .or_else(|| p.about_source.as_ref().map(|s| s.url.clone()))
        }),
        stand_in: stand_in.map(|i| ImageUrls::of(source, i)),
        stand_in_tint_key: stand_in.and_then(|i| tint_key(source, i)),
    }
}

/// The credit line(s) the licences ask for: "Foto: Autor · CC BY-SA 4.0", then "Text: Wikipedia ·
/// CC BY-SA 4.0"; `None` when nothing was filled in from an open source.
fn credit_text(tr: &Translator, profile: &ArtistProfile) -> Option<String> {
    let mut lines = Vec::new();
    if let Some(photo) = &profile.photo_credit {
        lines.push(
            match photo
                .author
                .as_deref()
                .map(str::trim)
                .filter(|a| !a.is_empty())
            {
                Some(author) => tr.t_args(
                    "Foto: %1$@ \u{b7} %2$@",
                    &[Arg::Str(author.to_owned()), Arg::Str(photo.license.clone())],
                ),
                None => tr.t_args("Foto: %@", &[Arg::Str(photo.license.clone())]),
            },
        );
    }
    if let Some(about) = &profile.about_source {
        lines.push(tr.t_args(
            "Text: %1$@ \u{b7} %2$@",
            &[
                Arg::Str(about.name.clone()),
                Arg::Str(about.license.clone()),
            ],
        ));
    }
    (!lines.is_empty()).then(|| lines.join("\n"))
}

/// The Engine's picture address at `edge` pixels on both sides (`GET /images/{id}/primary?tag=&w=&h=`).
fn sized_square(url: &str, edge: u32) -> String {
    let joiner = if url.contains('?') { '&' } else { '?' };
    format!("{url}{joiner}w={edge}&h={edge}")
}

/// How an Engine title and a library title count as the same album: equal once case, punctuation and
/// brackets are gone, or the library's title is the Engine's followed by more words ("eternal sunshine
/// deluxe brighter days ahead" for "eternal sunshine").
fn same_album(library: &str, engine: &str) -> bool {
    if swiftly_engine_music::names_match(library, engine) {
        return true;
    }
    let plain = |s: &str| -> String {
        s.chars()
            .filter(|c| c.is_alphanumeric())
            .flat_map(char::to_lowercase)
            .collect()
    };
    let (library, engine) = (plain(library), plain(engine));
    engine.chars().count() >= 5 && library.starts_with(&engine)
}

/// The card of `album`; without a cover of its own it takes the Engine's cover of the same title (the
/// longest matching title wins), and the card carries the header that cover's address wants.
fn card_with_cover(
    source: &dyn MusicSource,
    locale: &str,
    album: &Album,
    covers: &[LibraryCover],
) -> AlbumCard {
    let mut card = album_card(source, locale, album, true);
    if card.images.is_some() {
        return card;
    }
    let Some(cover) = covers
        .iter()
        .filter(|c| same_album(&album.title, &c.title))
        .max_by_key(|c| c.title.chars().count())
    else {
        return card;
    };
    let tier = |edge: u32| Some(sized(&cover.image_url, edge));
    card.images = Some(ImageUrls {
        px120: tier(120),
        px300: tier(300),
        px600: tier(600),
        px1000: tier(1000),
        px1200: tier(1200),
    });
    card.tint_key = tier(300);
    card.image_auth.clone_from(&cover.image_auth);
    card
}

/// The cards of one list as [`card_with_cover`] draws them, each with its own `row_key`.
fn cards_with_cover(
    source: &dyn MusicSource,
    locale: &str,
    albums: &[&Album],
    covers: &[LibraryCover],
) -> Vec<AlbumCard> {
    let mut cards = album_cards(source, locale, albums.iter().copied(), true);
    for (card, album) in cards.iter_mut().zip(albums) {
        *card = AlbumCard {
            row_key: std::mem::take(&mut card.row_key),
            ..card_with_cover(source, locale, album, covers)
        };
    }
    cards
}

/// The Engine's cover address at `edge` pixels (the Engine takes `size`).
fn sized(url: &str, edge: u32) -> String {
    let base = url.split('?').next().unwrap_or(url);
    format!("{base}?size={edge}")
}
