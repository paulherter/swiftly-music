//! **The Swiftly Engine behind the active account**, and what the artist page takes from it: the
//! Engine's MusicBrainz discography of the artist minus what the library holds, the covers and the
//! picture and biography it filled in, and the request for a missing album.
//!
//! Only an Engine answers. The account is a Jellyfin sign-in (the Engine speaks Jellyfin); the first
//! ask of a server address is `GET /swiftly/v1/system`, and the answer is remembered in the core.
//! Without an Engine (Jellyfin, Navidrome) nothing is asked after that and the page has no missing
//! releases.

use std::collections::HashSet;
use std::sync::Arc;

use swiftly_engine_music::{
    AlbumHit, CoverSize, EngineMusic, EngineMusicError, LibraryArtist, NewRequest, RequestKind,
    RequestState, split_releases,
};
use swiftly_music::AccountEntry;
use swiftly_music::model::AlbumKind;
use swiftly_music::source::plain_biography;
use swiftly_net::HttpTransport;

use crate::account::MusicAccount;
use crate::artist::{
    AboutSource, ArtistProfile, Fetched, LibraryCover, MissingRelease, MissingReleases,
    PhotoCredit, RequestPhase,
};
use crate::core::MusicCore;
use crate::host::Shared;
use crate::outside::BoxFuture;

/// The active account's server, asked over the Engine's own interface.
pub(crate) struct EngineLink<T: HttpTransport + 'static> {
    core: MusicCore<T>,
    server: String,
    /// The key of the account the link belongs to.
    pub(crate) account: String,
    pub(crate) api: EngineMusic<Shared<T>>,
}

impl<T: HttpTransport + 'static> EngineLink<T> {
    /// The link of the active account; `None` for a Subsonic account or when nobody is signed in.
    pub(crate) fn for_active(core: &MusicCore<T>) -> Option<Arc<Self>> {
        let list = core.account_list()?;
        let account = list.active();
        let MusicAccount::Jellyfin { server, token, .. } = account else {
            return None;
        };
        Some(Arc::new(Self {
            core: core.clone(),
            server: server.clone(),
            account: account.account_key().key(),
            api: EngineMusic::new(core.inner().transport.clone(), server, token)?,
        }))
    }

    /// Whether the server is an Engine. An answer is remembered; a server that did not answer is not
    /// judged and gets asked again next time.
    pub(crate) async fn is_engine(&self) -> Result<bool, EngineMusicError> {
        if let Some(known) = self.core.engine_known(&self.server) {
            return Ok(known);
        }
        let found = match self.api.system().await {
            Ok(system) => system.is_engine(),
            Err(EngineMusicError::NotFound) => false,
            Err(error) => return Err(error),
        };
        self.core.set_engine_known(&self.server, found);
        Ok(found)
    }

    /// The address of a cover path the Engine sent.
    pub(crate) fn cover(&self, path: Option<&str>, size: CoverSize) -> Option<String> {
        let mut url = self.api.picture(path?)?;
        url.query_pairs_mut().append_pair("size", size.pixels());
        Some(url.to_string())
    }
}

/// The Engine of the active account, as the source of missing releases.
pub(crate) struct EngineMissing<T: HttpTransport + 'static> {
    link: Arc<EngineLink<T>>,
}

impl<T: HttpTransport + 'static> EngineMissing<T> {
    /// The source for the active account; `None` for a Subsonic account or when nobody is signed in.
    pub(crate) fn for_active(core: &MusicCore<T>) -> Option<Self> {
        EngineLink::for_active(core).map(|link| Self { link })
    }
}

/// What the page says about the artist beyond the discography; `None` when it says nothing.
fn profile<T: HttpTransport + 'static>(
    link: &EngineLink<T>,
    page: &LibraryArtist,
) -> Option<ArtistProfile> {
    let photo_url = page
        .picture()
        .map(|(id, tag)| link.api.item_picture(id, tag).to_string());
    let about = page.overview.as_deref().and_then(plain_biography);
    let profile = ArtistProfile {
        image_auth: photo_url.as_ref().map(|_| link.api.authorization()),
        photo_url,
        about,
        about_source: page.overview_source.as_ref().map(|s| AboutSource {
            name: s.name.clone(),
            url: s.url.clone(),
            license: s.license.clone(),
        }),
        photo_credit: page.picture_credit.as_ref().map(|c| PhotoCredit {
            author: c.author.clone(),
            license: c.license.clone(),
            source_url: c.source_url.clone(),
        }),
    };
    (profile.photo_url.is_some() || profile.about.is_some()).then_some(profile)
}

/// Whether the server already has a request that covers the release.
fn is_requested(album: &AlbumHit) -> bool {
    album
        .requested
        .as_ref()
        .is_some_and(|r| !matches!(r.state, Some(RequestState::Declined | RequestState::Failed)))
}

fn missing_release<T: HttpTransport + 'static>(
    link: &EngineLink<T>,
    album: AlbumHit,
) -> MissingRelease {
    MissingRelease {
        phase: if is_requested(&album) {
            RequestPhase::Requested
        } else {
            RequestPhase::Idle
        },
        image_url: link.cover(album.cover_url.as_deref(), CoverSize::Large),
        image_auth: Some(link.api.authorization()),
        kind: Some(match album.primary_type.as_deref() {
            Some("EP") => AlbumKind::Ep,
            Some("Single") => AlbumKind::Single,
            _ => AlbumKind::Album,
        }),
        key: album.mbid,
        title: album.title,
        artist: album.artist.unwrap_or_default(),
        year: album.year,
    }
}

/// What the Engine knows of the artist: the picture and biography it filled in (with their
/// credits), the releases the library lacks, and the covers of those it has (for albums the
/// server has no picture of). With it comes the whole discography, for the statuses in it.
pub(crate) async fn artist_beyond_library<T: HttpTransport + 'static>(
    link: &EngineLink<T>,
    artist_id: &str,
) -> (Fetched, Vec<AlbumHit>) {
    if !link.is_engine().await.unwrap_or(false) {
        return Default::default();
    }
    let Ok(page) = link.api.library_artist(artist_id).await else {
        return Default::default();
    };
    let profile = profile(link, &page);
    let Some(mbid) = page.mbid() else {
        let fetched = Fetched {
            profile,
            ..Fetched::default()
        };
        return (fetched, Vec::new());
    };
    let releases = link
        .api
        .artist(mbid)
        .await
        .map(|d| d.albums)
        .unwrap_or_default();
    let covers: Vec<LibraryCover> = releases
        .iter()
        .filter(|e| e.in_library)
        .filter_map(|e| {
            Some(LibraryCover {
                title: e.title.clone(),
                image_url: link.api.picture(e.cover_url.as_deref()?)?.to_string(),
                image_auth: Some(link.api.authorization()),
            })
        })
        .collect();
    let groups = split_releases(mbid, releases.clone());
    let mut missing: Vec<MissingRelease> = groups
        .albums
        .into_iter()
        .chain(groups.singles)
        .filter(|e| !e.in_library)
        .map(|e| missing_release(link, e))
        .collect();
    // The Engine reads the catalogue page by page: a release can come twice.
    let mut seen = HashSet::new();
    missing.retain(|m| seen.insert(m.key.clone()));
    missing.sort_by_key(|m| std::cmp::Reverse(m.year.unwrap_or(i32::MIN)));
    let fetched = Fetched {
        missing,
        covers,
        profile,
    };
    (fetched, releases)
}

impl<T: HttpTransport + 'static> MissingReleases for EngineMissing<T> {
    fn missing(&self, artist_id: &str, artist_name: &str) -> BoxFuture<Vec<MissingRelease>> {
        let fetched = self.fetch(artist_id, artist_name);
        Box::pin(async move { fetched.await.missing })
    }

    fn fetch(&self, artist_id: &str, _artist_name: &str) -> BoxFuture<Fetched> {
        let link = Arc::clone(&self.link);
        let id = artist_id.to_owned();
        Box::pin(async move { artist_beyond_library(&link, &id).await.0 })
    }

    fn request(&self, release: MissingRelease) -> BoxFuture<bool> {
        let link = Arc::clone(&self.link);
        Box::pin(async move {
            let new = NewRequest {
                kind: RequestKind::Album,
                mbid: release.key,
                title: release.title,
                artist: Some(release.artist).filter(|a| !a.is_empty()),
            };
            // "Not found" says that somebody else asked for it already.
            matches!(
                link.api.request(&new).await,
                Ok(_) | Err(EngineMusicError::NotFound)
            )
        })
    }
}
