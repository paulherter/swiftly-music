//! The records of the view model parts and intents.
//!
//! Types whose fields UniFFI can carry as they are are declared once in their own crate and only
//! shaped here (`#[uniffi::remote]`; a mismatch does not compile). Types with fields it cannot carry
//! (`usize`, byte arrays), with unnamed variant fields (the generated Kotlin gets `v1`), or that
//! contain such a type, are mirrored here with a conversion.

use swiftly_images::CoverTint as CoreTint;
pub use swiftly_music::connection::ConnectionCheck;
pub use swiftly_music::model::{
    AlbumKind, ArtistRef, CollectionKind, CollectionRef, ImageRef, SourceKind,
};
pub use swiftly_music::offline::DownloadState;
pub use swiftly_music::start_rules::MixSuggestionTarget;
use swiftly_music_vm as vm;
use swiftly_music_vm::AlbumCard;
pub use swiftly_music_vm::{
    AccountRow, AccountsPart, Badge, BadgeKind, Connection, GridKind, ImageUrls, LyricsLine,
    LyricsOrigin, LyricsState, MusicService, OutputTarget, OwnHeader, PersonRow, PlayContext,
    PositionAnchor, QueueRow, QuickConnectView, RailKind, Repeat, RowPlace, ServiceRow,
    SignInIntent, SignInStep, SignInView, SleepChoice, SleepMenu, SleepOption, SleepPart,
    StartStatus,
};
pub use swiftly_runtime::bell::Change;

use crate::engine::FailKind;

// ---- declared in other crates, shaped here

/// Which kind of server is behind an account.
#[uniffi::remote(Enum)]
pub enum SourceKind {
    Jellyfin,
    Subsonic,
}

/// How an album was released.
#[uniffi::remote(Enum)]
pub enum AlbumKind {
    Album,
    Ep,
    Single,
    Live,
    Compilation,
}

/// Where a download stands: the one enum behind the download button of an album, a playlist and
/// a song ("Laden", the ring, "Geladen"). `Loading` counts bytes for a song and tracks for a
/// collection.
#[uniffi::remote(Enum)]
pub enum DownloadState {
    NotLoaded,
    Waiting,
    Loading { done: u64, total: u64 },
    Loaded,
    Failed,
}

/// What a collection is.
#[uniffi::remote(Enum)]
pub enum CollectionKind {
    Album,
    Artist,
    Playlist,
    Audiobook,
}

/// A picture on the server.
#[uniffi::remote(Record)]
pub struct ImageRef {
    pub id: String,
    #[uniffi(default = None)]
    pub tag: Option<String>,
    #[uniffi(default = false)]
    pub backdrop: bool,
}

/// A reference to a collection, small enough to store.
#[uniffi::remote(Record)]
pub struct CollectionRef {
    pub kind: CollectionKind,
    pub id: String,
    pub title: String,
    pub image: Option<ImageRef>,
    pub time: Option<i64>,
    pub album_kind: Option<AlbumKind>,
    #[uniffi(default = [])]
    pub artists: Vec<String>,
}

/// What a suggested mix is for.
#[uniffi::remote(Enum)]
pub enum MixSuggestionTarget {
    Artist { id: String, name: String },
    Genre(String),
}

/// The addresses of one picture at every size the apps ask for.
#[uniffi::remote(Record)]
pub struct ImageUrls {
    pub px120: Option<String>,
    pub px300: Option<String>,
    pub px600: Option<String>,
    pub px1000: Option<String>,
    pub px1200: Option<String>,
}

/// What `changed` answers: the new version and the bit mask of the parts that changed.
#[uniffi::remote(Record)]
pub struct Change {
    pub version: u64,
    pub parts: u32,
}

#[uniffi::remote(Enum)]
pub enum RailKind {
    Mixes,
    Recent,
    NewReleases,
    Similar,
    Added,
    Frequent,
    Playlists,
    Random,
    Genres,
    Rediscover,
    FavouriteAlbums,
    Unheard,
    Decade { from: i32 },
    GenreAlbums { name: String },
    Discover,
    AllAlbums,
}

#[uniffi::remote(Enum)]
pub enum GridKind {
    Album,
    Artist,
    Playlist,
    Favourites,
    Mix,
}

#[uniffi::remote(Enum)]
pub enum BadgeKind {
    New,
}

#[uniffi::remote(Record)]
pub struct Badge {
    pub kind: BadgeKind,
    pub text: String,
}

#[uniffi::remote(Enum)]
pub enum StartStatus {
    SignedOut,
    Loading,
    Content {
        refreshing: bool,
        outdated: bool,
    },
    Empty {
        title: String,
        hint: String,
    },
    Offline {
        title: String,
        retry_label: String,
        downloaded_label: Option<String>,
    },
    Failed {
        message: String,
        retry_label: String,
    },
}

#[uniffi::remote(Enum)]
pub enum SignInStep {
    Address,
    Detecting,
    Moved,
    Credentials,
    SigningIn,
    QuickConnect,
    SignedIn,
}

/// The services the app signs in to.
#[uniffi::remote(Enum)]
pub enum MusicService {
    Engine,
    Jellyfin,
    Navidrome,
}

#[uniffi::remote(Record)]
pub struct ServiceRow {
    pub service: MusicService,
    pub name: String,
}

/// The Quick Connect screen.
#[uniffi::remote(Record)]
pub struct QuickConnectView {
    pub code: Option<String>,
    pub title: String,
    pub expired: bool,
    pub hint: String,
    pub wait_line: Option<String>,
    pub left: Option<f32>,
    pub error: Option<String>,
    pub new_code_label: Option<String>,
    pub password_label: String,
}

/// One of the user's own request headers for a server behind a gateway. The value is a secret: never log it.
#[uniffi::remote(Record)]
pub struct OwnHeader {
    pub name: String,
    pub value: String,
}

#[uniffi::remote(Record)]
pub struct SignInView {
    pub step: SignInStep,
    pub title: String,
    pub subtitle: String,
    pub address: String,
    pub address_label: String,
    pub address_placeholder: String,
    pub name_label: String,
    pub password_label: String,
    pub primary_label: String,
    pub change_address_label: Option<String>,
    pub busy: bool,
    pub error: Option<String>,
    pub server_kind: Option<SourceKind>,
    pub services: Vec<ServiceRow>,
    pub service: Option<MusicService>,
    pub server_name: Option<String>,
    pub user_name: Option<String>,
    pub people_title: Option<String>,
    pub people: Vec<PersonRow>,
    pub chosen_name: Option<String>,
    pub quick_connect_label: Option<String>,
    pub quick_connect: Option<QuickConnectView>,
}

/// One person of "Wer hört?" (Jellyfin's public users).
#[uniffi::remote(Record)]
pub struct PersonRow {
    pub id: String,
    pub name: String,
    pub image_url: Option<String>,
    pub chosen: bool,
}

/// The answer of "Verbindung prüfen".
#[uniffi::remote(Enum)]
pub enum ConnectionCheck {
    /// The server answered and takes the sign-in.
    Ok { ms: u64, server_version: String },
    /// The server refused the sign-in.
    Unauthorized,
    /// The request did not get through.
    Unreachable,
    /// Something else; the text is for the log.
    Error { text: String },
}

#[uniffi::remote(Enum)]
pub enum SignInIntent {
    SubmitAddress {
        address: String,
        headers: Vec<OwnHeader>,
    },
    AnswerMove {
        take: bool,
    },
    StartQuickConnect,
    CancelQuickConnect,
    SubmitCredentials {
        name: String,
        password: String,
    },
    ChoosePerson {
        id: String,
    },
    ChangeAddress,
    Reset,
}

#[uniffi::remote(Record)]
pub struct AccountRow {
    pub key: String,
    pub user_name: String,
    pub server_name: String,
    pub server_description: String,
    pub kind: SourceKind,
    pub service: MusicService,
    pub active: bool,
    pub image_url: Option<String>,
    #[uniffi(default = false)]
    pub expired: bool,
}

#[uniffi::remote(Record)]
pub struct AccountsPart {
    pub rows: Vec<AccountRow>,
}

#[uniffi::remote(Enum)]
pub enum Connection {
    Wifi,
    Cellular,
    None,
}

#[uniffi::remote(Enum)]
pub enum Repeat {
    Off,
    All,
    One,
}

#[uniffi::remote(Enum)]
pub enum RowPlace {
    Played,
    Current,
    Upcoming,
}

/// What the lyrics view shows.
#[uniffi::remote(Enum)]
pub enum LyricsState {
    Disabled,
    Missing,
    Loading,
    Synced,
    Plain,
    Failed,
}

/// Who delivered the lyrics.
#[uniffi::remote(Enum)]
pub enum LyricsOrigin {
    Server,
    LrcLib,
}

/// One line of lyrics.
#[uniffi::remote(Record)]
pub struct LyricsLine {
    pub text: String,
    pub start_ms: u64,
}

/// One artist of a song or an album; one with an id opens its page.
#[uniffi::remote(Record)]
pub struct ArtistRef {
    pub name: String,
    pub id: Option<String>,
}

#[uniffi::remote(Record)]
pub struct QueueRow {
    pub entry: u64,
    pub track_id: String,
    pub title: String,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub duration: Option<f64>,
    pub cover: Option<ImageUrls>,
    pub place: RowPlace,
    #[uniffi(default = [])]
    pub artists: Vec<ArtistRef>,
    #[uniffi(default = false)]
    pub by_itself: bool,
}

/// What the queue was started from. `caption` is "Playlist", "Album" ...; a tap opens `reference`.
#[uniffi::remote(Record)]
pub struct PlayContext {
    pub caption: Option<String>,
    pub title: String,
    pub reference: Option<CollectionRef>,
}

#[uniffi::remote(Record)]
pub struct PositionAnchor {
    pub pos: f64,
    pub rate: f64,
    pub mono_at: f64,
}

#[uniffi::remote(Enum)]
pub enum OutputTarget {
    ThisDevice,
    Remote { session: String, name: String },
}

// ---- mirrored

/// One colour (sRGB).
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
pub struct Rgb {
    /// Red.
    pub r: u8,
    /// Green.
    pub g: u8,
    /// Blue.
    pub b: u8,
}

impl From<[u8; 3]> for Rgb {
    fn from([r, g, b]: [u8; 3]) -> Self {
        Self { r, g, b }
    }
}

/// The tint of one cover.
#[derive(Debug, Clone, Copy, PartialEq, uniffi::Record)]
pub struct CoverTint {
    /// Dominant hue in degrees, 0..360.
    pub hue: f64,
    /// Dominant chroma.
    pub chroma: f64,
    /// Mean chroma of all pixels.
    pub colourfulness: f64,
    /// Album header top, now-playing top.
    pub header_top: Rgb,
    /// Now-playing bottom.
    pub deep: Rgb,
    /// Mini player fill.
    pub mini: Rgb,
    /// Start card caption.
    pub card: Rgb,
}

impl From<CoreTint> for CoverTint {
    fn from(t: CoreTint) -> Self {
        Self {
            hue: t.hue,
            chroma: t.chroma,
            colourfulness: t.colourfulness,
            header_top: t.header_top.into(),
            deep: t.deep.into(),
            mini: t.mini.into(),
            card: t.card.into(),
        }
    }
}

pub(crate) fn index_out(index: usize) -> u32 {
    u32::try_from(index).unwrap_or(u32::MAX)
}

fn index_in(index: u32) -> usize {
    usize::try_from(index).unwrap_or(usize::MAX)
}

/// What a tap on a tile opens or starts.
#[derive(Debug, Clone, PartialEq, uniffi::Enum)]
pub enum TileTarget {
    /// An album, artist, playlist or audiobook.
    Collection {
        /// Which.
        collection: CollectionRef,
    },
    /// The favourite songs.
    Favourites,
    /// A genre.
    Genre {
        /// Its name.
        name: String,
    },
    /// An instant mix for an artist or a genre.
    Mix {
        /// For what.
        target: MixSuggestionTarget,
    },
    /// Something outside the library (a new release): the page of `key`.
    Outside {
        /// `album:<mbid>`.
        key: String,
    },
}

impl From<vm::TileTarget> for TileTarget {
    fn from(t: vm::TileTarget) -> Self {
        match t {
            vm::TileTarget::Collection(collection) => Self::Collection { collection },
            vm::TileTarget::Favourites => Self::Favourites,
            vm::TileTarget::Genre(name) => Self::Genre { name },
            vm::TileTarget::Mix(target) => Self::Mix { target },
            vm::TileTarget::Outside(key) => Self::Outside { key },
        }
    }
}

/// One tile of a rail.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct Tile {
    /// The id of what the tile shows.
    pub id: String,
    /// Unique within its list: the id, for a repeat (an album that moved onto the next page) `id#2`.
    pub row_key: String,
    /// What a tap opens.
    pub target: TileTarget,
    /// Title.
    pub title: String,
    /// The line under it.
    pub line: Option<String>,
    /// The picture at every size.
    pub images: Option<ImageUrls>,
    /// Four pictures for the mix cards.
    pub mosaic: Vec<ImageUrls>,
    /// "NEU".
    pub badge: Option<Badge>,
    /// The key the cover tint is remembered under (`MusicCore::cover_seen`).
    pub tint_key: Option<String>,
    /// For an album: its number of tracks, if known (1 = a single the host plays on a tap).
    pub track_count: Option<u32>,
    /// On this device whole: the small filled mark.
    pub downloaded: bool,
    /// For an album: its (first) artist, if the server says.
    #[uniffi(default = None)]
    pub artist_id: Option<String>,
    /// The album or playlist has a heart; `None`: this tile has none to show.
    #[uniffi(default = None)]
    pub favourite: Option<bool>,
}

impl From<vm::Tile> for Tile {
    fn from(t: vm::Tile) -> Self {
        Self {
            row_key: t.id.clone(),
            id: t.id,
            target: t.target.into(),
            title: t.title,
            line: t.line,
            images: t.images,
            mosaic: t.mosaic,
            badge: t.badge,
            tint_key: t.tint_key,
            track_count: t.track_count,
            downloaded: t.downloaded,
            artist_id: t.artist_id,
            favourite: t.favourite,
        }
    }
}

/// The tiles of one list, each with its own `row_key`. Every list of tiles goes through here.
pub(crate) fn tile_list(tiles: &[vm::Tile]) -> Vec<Tile> {
    let keys = swiftly_rules::row_keys::unique_keys(tiles.iter().map(|t| t.id.clone()).collect());
    tiles
        .iter()
        .cloned()
        .zip(keys)
        .map(|(t, row_key)| Tile {
            row_key,
            ..Tile::from(t)
        })
        .collect()
}

/// One item of the grid on top of the start page.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct StartGridItem {
    /// Stable id (`album:<id>`, `playlist:favourites` ...); never twice in the grid.
    pub id: String,
    /// What a tap opens.
    pub target: TileTarget,
    /// What it is (picks the placeholder).
    pub kind: GridKind,
    /// The title.
    pub title: String,
    /// The second line, for a page with room for one: the artists of an album, else what it is
    /// ("Künstler", "12 Songs", "Genre-Mix"). `None` when nothing is known.
    #[uniffi(default = None)]
    pub line: Option<String>,
    /// The picture at every size; `None`: draw the placeholder of `kind`.
    pub image: Option<ImageUrls>,
    /// The key the cover tint is remembered under (`MusicCore::cover_seen`).
    pub tint_key: Option<String>,
    /// For an album: its number of tracks, if known (1 = a single the host plays on a tap).
    pub track_count: Option<u32>,
    /// For an album: its (first) artist, if known.
    #[uniffi(default = None)]
    pub artist_id: Option<String>,
    /// The album, playlist or artist has a heart; `None`: not known, or it has none to show.
    #[uniffi(default = None)]
    pub favourite: Option<bool>,
}

impl From<vm::StartGridItem> for StartGridItem {
    fn from(g: vm::StartGridItem) -> Self {
        Self {
            id: g.id,
            target: g.target.into(),
            kind: g.kind,
            title: g.title,
            line: g.line,
            image: g.image,
            tint_key: g.tint_key,
            track_count: g.track_count,
            artist_id: g.artist_id,
            favourite: g.favourite,
        }
    }
}

/// One rail of the start page.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct Rail {
    /// Which rail.
    pub kind: RailKind,
    /// Its title.
    pub title: String,
    /// The tiles.
    pub tiles: Vec<Tile>,
}

/// The `rails` part.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct RailsPart {
    /// The grid on top: up to eight items, newest first (empty without any history).
    pub grid: Vec<StartGridItem>,
    /// The rails that show something.
    pub rails: Vec<Rail>,
    /// Why the page shows only what was remembered, in words: the last refresh got no answer.
    pub outage: Option<String>,
}

impl From<&vm::RailsPart> for RailsPart {
    fn from(p: &vm::RailsPart) -> Self {
        Self {
            grid: p.grid.iter().cloned().map(StartGridItem::from).collect(),
            rails: p
                .rails
                .iter()
                .map(|r| Rail {
                    kind: r.kind.clone(),
                    title: r.title.clone(),
                    tiles: tile_list(&r.tiles),
                })
                .collect(),
            outage: p.outage.clone(),
        }
    }
}

/// What the start page can be asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum StartIntent {
    /// The page appears, or the account changed.
    Load,
    /// Pull to refresh, or the app came back to the foreground.
    Refresh,
    /// "Erneut versuchen".
    Retry,
    /// The device's network state.
    SetOnline {
        /// Whether there is a network.
        online: bool,
    },
    /// 12 s passed without an answer.
    TimeoutPassed,
    /// Something was played: the recent rail follows the device list.
    RecentChanged,
    /// The requests of a Swiftly Engine became available or went away, or something came into the
    /// library: the new releases are read again.
    OutsideChanged,
}

impl From<StartIntent> for vm::StartIntent {
    fn from(i: StartIntent) -> Self {
        match i {
            StartIntent::Load => Self::Load,
            StartIntent::Refresh => Self::Refresh,
            StartIntent::Retry => Self::Retry,
            StartIntent::SetOnline { online } => Self::SetOnline(online),
            StartIntent::TimeoutPassed => Self::TimeoutPassed,
            StartIntent::RecentChanged => Self::RecentChanged,
            StartIntent::OutsideChanged => Self::OutsideChanged,
        }
    }
}

/// The album page's head.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct AlbumHead {
    /// Title.
    pub title: String,
    /// The artists in one line.
    pub artist_line: Option<String>,
    /// "2023 · 3 Songs · 41 Min.".
    pub facts: String,
    /// The cover at every size.
    pub cover: Option<ImageUrls>,
    /// The key the cover tint is remembered under.
    pub tint_key: Option<String>,
    /// The tint, when the cover was seen before.
    pub tint: Option<CoverTint>,
    /// The album's heart.
    pub favourite: bool,
    /// Whether the server said so; without it draw no heart button.
    pub favourite_known: bool,
    /// The (first) artist's id.
    pub artist_id: Option<String>,
    /// The download button.
    pub download: DownloadState,
    /// "12. März 2024"; `None` without a full date.
    pub release_date: Option<String>,
    /// Number of tracks.
    pub track_count: Option<u32>,
    /// Length in seconds.
    pub duration_secs: Option<f64>,
    /// "14 Songs, 48 Minuten".
    pub summary: Option<String>,
    /// The record label.
    pub label: Option<String>,
    /// "Mehr von <Künstler>": the other releases of the artist.
    pub more_by: Option<MoreBy>,
    /// Every artist of `artist_line`; one with an id opens its page.
    pub artists: Vec<ArtistRef>,
}

/// The rail under the end of an album page.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct MoreBy {
    /// "Mehr von <Künstler>".
    pub title: String,
    /// The artist's id.
    pub artist_id: String,
    /// The releases, newest first.
    pub albums: Vec<AlbumCard>,
}

impl From<&vm::MoreBy> for MoreBy {
    fn from(m: &vm::MoreBy) -> Self {
        Self {
            title: m.title.clone(),
            artist_id: m.artist_id.clone(),
            albums: m.albums.clone(),
        }
    }
}

impl From<&vm::AlbumHead> for AlbumHead {
    fn from(h: &vm::AlbumHead) -> Self {
        Self {
            title: h.title.clone(),
            artist_line: h.artist_line.clone(),
            facts: h.facts.clone(),
            cover: h.cover.clone(),
            tint_key: h.tint_key.clone(),
            tint: h.tint.map(CoverTint::from),
            favourite: h.favourite,
            favourite_known: h.favourite_known,
            artist_id: h.artist_id.clone(),
            download: h.download,
            release_date: h.release_date.clone(),
            track_count: h.track_count,
            duration_secs: h.duration_secs,
            summary: h.summary.clone(),
            label: h.label.clone(),
            more_by: h.more_by.as_ref().map(MoreBy::from),
            artists: h.artists.clone(),
        }
    }
}

/// One track row.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct TrackRow {
    /// The track's id.
    pub id: String,
    /// Place in the list (what `PlayFrom` takes).
    pub index: u32,
    /// The number shown.
    pub number: u32,
    /// Title.
    pub title: String,
    /// Further artists.
    pub extra_artists: Option<String>,
    /// "3:41".
    pub duration: Option<String>,
    /// It plays now.
    pub playing: bool,
    /// Its heart.
    pub favourite: bool,
    /// Its own (first) artist, if known.
    pub artist_id: Option<String>,
    /// Where its download stands ("Laden" / "Geladen" in the row's menu).
    pub download: DownloadState,
    /// Every artist of the song; one with an id opens its page.
    pub artists: Vec<ArtistRef>,
    /// The disc the song is on; `None` on an album with one disc.
    #[uniffi(default = None)]
    pub disc: Option<u32>,
    /// "CD 2" above the first song of every disc; `None` on the other rows and on an album with
    /// one disc.
    #[uniffi(default = None)]
    pub disc_title: Option<String>,
}

impl From<&vm::TrackRow> for TrackRow {
    fn from(r: &vm::TrackRow) -> Self {
        Self {
            id: r.id.clone(),
            index: index_out(r.index),
            number: r.number,
            title: r.title.clone(),
            extra_artists: r.extra_artists.clone(),
            duration: r.duration.clone(),
            playing: r.playing,
            favourite: r.favourite,
            artist_id: r.artist_id.clone(),
            download: r.download,
            artists: r.artists.clone(),
            disc: r.disc,
            disc_title: r.disc_title.clone(),
        }
    }
}

/// The album screen as one enum.
#[derive(Debug, Clone, PartialEq, uniffi::Enum)]
pub enum AlbumScreen {
    /// Placeholders.
    Loading,
    /// Head and rows.
    Loaded {
        /// The head.
        head: AlbumHead,
        /// The tracks in order.
        rows: Vec<TrackRow>,
    },
    /// The album has no tracks.
    Empty {
        /// The head.
        head: AlbumHead,
        /// "Hier ist noch nichts".
        title: String,
    },
    /// Loading failed.
    Error {
        /// What went wrong.
        message: String,
        /// The button.
        retry_label: String,
    },
}

/// The one part of the album view model.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct AlbumView {
    /// The screen.
    pub screen: AlbumScreen,
    /// A heart the server refused, in words, until the next intent.
    pub notice: Option<String>,
    /// The play button.
    pub play_label: String,
    /// The shuffle button.
    pub shuffle_label: String,
    /// "Laden": the download button and the song menu while not loaded.
    pub download_label: String,
    /// "Download entfernen": the button and the menu once loaded.
    pub remove_download_label: String,
    /// Why the page shows the copy on the device, in words: the server gave no answer.
    #[uniffi(default = None)]
    pub outage: Option<String>,
}

impl From<&vm::AlbumView> for AlbumView {
    fn from(v: &vm::AlbumView) -> Self {
        let screen = match &v.screen {
            vm::AlbumScreen::Loading => AlbumScreen::Loading,
            vm::AlbumScreen::Loaded { head, rows } => AlbumScreen::Loaded {
                head: head.into(),
                rows: rows.iter().map(TrackRow::from).collect(),
            },
            vm::AlbumScreen::Empty { head, title } => AlbumScreen::Empty {
                head: head.into(),
                title: title.clone(),
            },
            vm::AlbumScreen::Error {
                message,
                retry_label,
            } => AlbumScreen::Error {
                message: message.clone(),
                retry_label: retry_label.clone(),
            },
        };
        Self {
            screen,
            notice: v.notice.clone(),
            play_label: v.play_label.clone(),
            shuffle_label: v.shuffle_label.clone(),
            download_label: v.download_label.clone(),
            remove_download_label: v.remove_download_label.clone(),
            outage: v.outage.clone(),
        }
    }
}

/// Which heart.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum Heart {
    /// The album's.
    Album,
    /// The track at this index.
    Track {
        /// Its index (`TrackRow.index`).
        index: u32,
    },
}

/// What the album page can be asked.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum AlbumIntent {
    /// The page appears.
    Load,
    /// "Erneut versuchen".
    Retry,
    /// "Abspielen".
    PlayAll,
    /// "Zufällig abspielen".
    Shuffle,
    /// A tap on the row at this index.
    PlayFrom {
        /// `TrackRow.index`.
        index: u32,
    },
    /// "Play next" in the menu.
    PlayNext,
    /// "Add to queue" in the menu.
    AddToQueue,
    /// "Als Nächstes" on one row (swipe or row menu): only that song.
    SongPlayNext {
        /// `TrackRow.index`.
        index: u32,
    },
    /// "Zur Warteschlange" on one row: only that song.
    SongAddToQueue {
        /// `TrackRow.index`.
        index: u32,
    },
    /// "Mix zu diesem Song" on one row: a mix of songs like that one starts.
    SongMix {
        /// `TrackRow.index`.
        index: u32,
    },
    /// A tap on a heart.
    ToggleFavourite {
        /// Which.
        heart: Heart,
    },
    /// "Laden": the whole album onto the device (also the retry after `Failed`).
    Download,
    /// "Download entfernen": the album leaves the device.
    RemoveDownload,
    /// "Laden" on one row: only that song.
    DownloadSong {
        /// `TrackRow.index`.
        index: u32,
    },
    /// "Download entfernen" on one row.
    RemoveSongDownload {
        /// `TrackRow.index`.
        index: u32,
    },
    /// The notice was read.
    DismissNotice,
    /// The player's current track changed (`None`: nothing plays).
    SetPlaying {
        /// The track's id.
        track_id: Option<String>,
    },
}

impl From<AlbumIntent> for vm::AlbumIntent {
    fn from(i: AlbumIntent) -> Self {
        match i {
            AlbumIntent::Load => Self::Load,
            AlbumIntent::Retry => Self::Retry,
            AlbumIntent::PlayAll => Self::PlayAll,
            AlbumIntent::Shuffle => Self::Shuffle,
            AlbumIntent::PlayFrom { index } => Self::PlayFrom(index_in(index)),
            AlbumIntent::PlayNext => Self::PlayNext,
            AlbumIntent::AddToQueue => Self::AddToQueue,
            AlbumIntent::SongPlayNext { index } => Self::SongPlayNext(index_in(index)),
            AlbumIntent::SongAddToQueue { index } => Self::SongAddToQueue(index_in(index)),
            AlbumIntent::SongMix { index } => Self::SongMix(index_in(index)),
            AlbumIntent::ToggleFavourite { heart } => Self::ToggleFavourite(match heart {
                Heart::Album => vm::Heart::Album,
                Heart::Track { index } => vm::Heart::Track(index_in(index)),
            }),
            AlbumIntent::Download => Self::Download,
            AlbumIntent::RemoveDownload => Self::RemoveDownload,
            AlbumIntent::DownloadSong { index } => Self::DownloadSong(index_in(index)),
            AlbumIntent::RemoveSongDownload { index } => Self::RemoveSongDownload(index_in(index)),
            AlbumIntent::DismissNotice => Self::DismissNotice,
            AlbumIntent::SetPlaying { track_id } => Self::SetPlaying(track_id),
        }
    }
}

/// Why the player stands in `Failed`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FailReason {
    /// No network and nothing playable left in the queue.
    Offline,
    /// The source has no way to play this song.
    Unplayable,
    /// The engine failed three times in a row, or on the last song.
    Engine {
        /// Why.
        kind: FailKind,
    },
}

/// Where the player is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum PlayState {
    /// Nothing in the queue.
    Idle,
    /// The running entry is being resolved or loaded.
    Loading {
        /// It plays as soon as it is ready.
        autoplay: bool,
    },
    /// Sound runs.
    Playing,
    /// Held.
    Paused,
    /// Playing, but the engine waits for data.
    Buffering,
    /// The queue played to its end.
    Ended,
    /// Cannot go on.
    Failed {
        /// Why.
        reason: FailReason,
    },
}

impl From<vm::PlayState> for PlayState {
    fn from(s: vm::PlayState) -> Self {
        match s {
            vm::PlayState::Idle => Self::Idle,
            vm::PlayState::Loading { autoplay } => Self::Loading { autoplay },
            vm::PlayState::Playing => Self::Playing,
            vm::PlayState::Paused => Self::Paused,
            vm::PlayState::Buffering => Self::Buffering,
            vm::PlayState::Ended => Self::Ended,
            vm::PlayState::Failed(reason) => Self::Failed {
                reason: match reason {
                    vm::FailReason::Offline => FailReason::Offline,
                    vm::FailReason::Unplayable => FailReason::Unplayable,
                    vm::FailReason::Engine(kind) => FailReason::Engine { kind: kind.into() },
                },
            },
        }
    }
}

/// What plays now (mini player and full player).
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct NowPart {
    /// The queue entry that plays.
    pub entry: Option<u64>,
    /// The track's id.
    pub track_id: Option<String>,
    /// Its album.
    pub album_id: Option<String>,
    /// Its artist.
    pub artist_id: Option<String>,
    /// Title.
    pub title: String,
    /// Artist line.
    pub artist: Option<String>,
    /// Album title.
    pub album: Option<String>,
    /// The cover at every size.
    pub cover: Option<ImageUrls>,
    /// The key the cover tint is remembered under (`PlayerVm::cover_seen`).
    pub tint_key: Option<String>,
    /// The tint, when the cover was seen before.
    pub tint: Option<CoverTint>,
    /// Length in seconds.
    pub duration: Option<f64>,
    /// The position clock: now is `pos + rate * (mono_now() - mono_at)`.
    pub anchor: PositionAnchor,
    /// Where the player is.
    pub state: PlayState,
    /// Sound runs (or is about to).
    pub playing: bool,
    /// The loading indicator shows.
    pub loading_visible: bool,
    /// The track's heart.
    pub favourite: bool,
    /// Repeat mode.
    pub repeat: Repeat,
    /// Shuffle is on.
    pub shuffle: bool,
    /// Carousel direction of the last song change: positive = the new song comes from the right.
    pub step: Option<i32>,
    /// Where the sound comes out.
    pub output: OutputTarget,
    /// Every artist of the song; one with an id opens its page.
    pub artists: Vec<ArtistRef>,
    /// Why nothing plays, in words, while `state` is `Failed`; `None` otherwise.
    #[uniffi(default = None)]
    pub error: Option<String>,
    /// A heart the server refused, in words, until `DismissNotice`, the next heart or the next song.
    #[uniffi(default = None)]
    pub notice: Option<String>,
    /// Where the download of the running song stands; `None` while nothing plays.
    #[uniffi(default = None)]
    pub download: Option<DownloadState>,
    /// How the running song sounds: "FLAC 24/96"; `None` until that is known.
    #[uniffi(default = None)]
    pub quality: Option<String>,
    /// What the queue was started from; `None` for single songs and for a song the player added.
    #[uniffi(default = None)]
    pub context: Option<PlayContext>,
}

impl From<&vm::NowPart> for NowPart {
    fn from(n: &vm::NowPart) -> Self {
        Self {
            entry: n.entry,
            track_id: n.track_id.clone(),
            album_id: n.album_id.clone(),
            artist_id: n.artist_id.clone(),
            title: n.title.clone(),
            artist: n.artist.clone(),
            album: n.album.clone(),
            cover: n.cover.clone(),
            tint_key: n.tint_key.clone(),
            tint: n.tint.map(CoverTint::from),
            duration: n.duration,
            anchor: n.anchor,
            state: n.state.into(),
            playing: n.playing,
            loading_visible: n.loading_visible,
            favourite: n.favourite,
            repeat: n.repeat,
            shuffle: n.shuffle,
            step: n.step,
            output: n.output.clone(),
            artists: n.artists.clone(),
            error: n.error.clone(),
            notice: n.notice.clone(),
            download: n.download,
            quality: n.quality.clone(),
            context: n.context.clone(),
        }
    }
}

/// How loud this device plays, for a slider.
#[derive(Debug, Clone, Copy, PartialEq, uniffi::Record)]
pub struct VolumePart {
    /// 0..1, what the listener chose; stays while muted.
    pub volume: f64,
    /// Muted.
    pub muted: bool,
}

impl From<vm::VolumePart> for VolumePart {
    fn from(p: vm::VolumePart) -> Self {
        Self {
            volume: p.volume,
            muted: p.muted,
        }
    }
}

/// The queue in play order.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct QueuePart {
    /// The rows.
    pub rows: Vec<QueueRow>,
    /// The index of the running row.
    pub current: Option<u32>,
    /// Repeat mode.
    pub repeat: Repeat,
    /// Shuffle is on.
    pub shuffle: bool,
    /// The title of the song the last removal took out while it can still be put back
    /// (`RestoreRemoved`); empty when unknown, `None` when there is nothing to undo.
    pub undo_title: Option<String>,
    /// How many songs `RestoreRemoved` puts back: 1 after a removal, all of them after
    /// `ClearUpcoming` (`undo_title` is then the first), 0 when there is nothing to undo.
    #[uniffi(default = 0)]
    pub undo_count: u32,
}

/// The lyrics of the running song.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct LyricsPart {
    /// The song they belong to; `None` when nothing plays.
    pub track_id: Option<String>,
    /// What to show.
    pub state: LyricsState,
    /// The lines (empty unless `Synced` or `Plain`); `start_ms` is 0 in a plain text.
    pub lines: Vec<LyricsLine>,
    /// The line that is sung now (`Synced` only; `None` before the first line).
    pub current: Option<u32>,
    /// Who delivered the text (`Synced` and `Plain` only): the account's server or LrcLib.
    #[uniffi(default = None)]
    pub source: Option<LyricsOrigin>,
}

impl From<&vm::LyricsPart> for LyricsPart {
    fn from(l: &vm::LyricsPart) -> Self {
        Self {
            track_id: l.track_id.clone(),
            state: l.state,
            lines: l.lines.as_ref().clone(),
            current: l.current.map(index_out),
            source: l.source,
        }
    }
}

impl From<&vm::QueuePart> for QueuePart {
    fn from(q: &vm::QueuePart) -> Self {
        Self {
            rows: q.rows.iter().map(|r| QueueRow::clone(r)).collect(),
            current: q.current.map(index_out),
            repeat: q.repeat,
            shuffle: q.shuffle,
            undo_title: q.undo_title.clone(),
            undo_count: index_out(q.undo_count),
        }
    }
}

/// The queue against the rows a screen already has (`PlayerVm::queue_since`).
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct QueueUpdate {
    /// Hand it in the next time.
    pub version: u64,
    /// All rows, or `None`: the rows of the version handed in still hold. Then only `place` may be
    /// out of date, and it follows from `current`: before it `Played`, after it `Upcoming`.
    pub rows: Option<Vec<QueueRow>>,
    /// The index of the running row.
    pub current: Option<u32>,
    /// Repeat mode.
    pub repeat: Repeat,
    /// Shuffle is on.
    pub shuffle: bool,
    /// As in `QueuePart.undo_title`.
    pub undo_title: Option<String>,
    /// How many songs `RestoreRemoved` puts back: 1 after a removal, all of them after
    /// `ClearUpcoming` (`undo_title` is then the first), 0 when there is nothing to undo.
    #[uniffi(default = 0)]
    pub undo_count: u32,
}

impl QueueUpdate {
    pub(crate) fn since(q: &vm::QueuePart, seen: Option<u64>) -> Self {
        let all = (seen != Some(q.version)).then(|| QueuePart::from(q).rows);
        Self {
            version: q.version,
            rows: all,
            current: q.current.map(index_out),
            repeat: q.repeat,
            shuffle: q.shuffle,
            undo_title: q.undo_title.clone(),
            undo_count: index_out(q.undo_count),
        }
    }
}

/// The lyrics against the text a screen already has (`PlayerVm::lyrics_since`).
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct LyricsUpdate {
    /// Hand it in the next time.
    pub version: u64,
    /// Everything, or `None`: the part of the version handed in still holds but for `current`.
    pub part: Option<LyricsPart>,
    /// The line that is sung now.
    pub current: Option<u32>,
}

impl LyricsUpdate {
    pub(crate) fn since(l: &vm::LyricsPart, seen: Option<u64>) -> Self {
        Self {
            version: l.text,
            part: (seen != Some(l.text)).then(|| LyricsPart::from(l)),
            current: l.current.map(index_out),
        }
    }
}

/// What the sleep timer is set to.
#[uniffi::remote(Enum)]
pub enum SleepChoice {
    Off,
    Minutes { minutes: u32 },
    EndOfSong,
}

/// The sleep timer as the screen shows it (`PlayerVm::sleep`, `part_player_sleep`).
#[uniffi::remote(Record)]
pub struct SleepPart {
    pub choice: SleepChoice,
    pub ends_at: Option<f64>,
    pub fading: bool,
}

/// One row of the sleep timer menu.
#[uniffi::remote(Record)]
pub struct SleepOption {
    pub choice: SleepChoice,
    pub label: String,
    pub selected: bool,
}

/// The sleep timer menu, every text ready.
#[uniffi::remote(Record)]
pub struct SleepMenu {
    pub title: String,
    pub options: Vec<SleepOption>,
}

/// What the screens and the system can ask of the player.
#[derive(Debug, Clone, PartialEq, uniffi::Enum)]
pub enum PlayerIntent {
    /// Play or resume.
    Play,
    /// Hold.
    Pause,
    /// Play or pause.
    Toggle,
    /// Stop and empty the player.
    Stop,
    /// Next song.
    Next,
    /// Previous song (or the start of this one).
    Previous,
    /// Seek in the running song.
    Seek {
        /// Seconds.
        seconds: f64,
    },
    /// Shuffle on or off.
    SetShuffle {
        /// The new state.
        on: bool,
    },
    /// Repeat mode.
    SetRepeat {
        /// The new mode.
        repeat: Repeat,
    },
    /// The repeat button.
    CycleRepeat,
    /// The heart of the running song.
    ToggleFavourite,
    /// "Laden": the running song onto the device.
    Download,
    /// "Download entfernen" for the running song.
    RemoveDownload,
    /// "Mix zu diesem Song": the running song goes on, songs like it replace what came after it.
    SongMix,
    /// A tap on a queue row.
    PlayFromQueue {
        /// `QueueRow.entry`.
        entry: u64,
    },
    /// Remove a queue row.
    RemoveFromQueue {
        /// `QueueRow.entry`.
        entry: u64,
    },
    /// Empty what follows the running song.
    ClearUpcoming,
    /// Move an upcoming queue row: the row at `from` ends up on row `to` (indices into
    /// `QueuePart.rows`, `to` counted in the new order; SwiftUI `onMove` passes `before - 1`
    /// when `before > from`). Rows at or before the running one do not move.
    MoveInQueue {
        /// The row's index now.
        from: u32,
        /// The row's index afterwards.
        to: u32,
    },
    /// Put the last removed song back where it stood (`QueuePart.undo_title` is `Some`).
    RestoreRemoved,
    /// The undo offer went away (the toast timed out).
    DismissUndo,
    /// A tap on lyrics line `index`: seek to its start (`LyricsState::Synced` only).
    SeekToLyric {
        /// The line's index in `LyricsPart.lines`.
        index: u32,
    },
    /// "Erneut versuchen" after `LyricsState::Failed`.
    RetryLyrics,
    /// The volume (0..1).
    SetVolume {
        /// The volume.
        volume: f64,
    },
    /// Mute.
    SetMuted {
        /// The new state.
        muted: bool,
    },
    /// Top the queue up with similar songs.
    SetRadio {
        /// The new state.
        on: bool,
    },
    /// The sleep timer: off, 5 / 15 / 30 / 45 / 60 minutes, or the end of the running song.
    /// The sound fades out over the last 10 s, then the player pauses.
    SetSleepTimer {
        /// The choice.
        choice: SleepChoice,
    },
    /// The device's network changed.
    NetworkChanged {
        /// The connection now.
        connection: Connection,
    },
    /// The system interrupted (a call).
    InterruptionBegan,
    /// The interruption ended.
    InterruptionEnded {
        /// The system says to go on.
        should_resume: bool,
    },
    /// The output went away (headphones pulled).
    OutputLost,
    /// Put the saved queue back (once after sign-in).
    Restore,
    /// The active account changed.
    AccountChanged,
    /// `NowPart.notice` was read.
    DismissNotice,
}

impl From<PlayerIntent> for vm::PlayerIntent {
    fn from(i: PlayerIntent) -> Self {
        match i {
            PlayerIntent::Play => Self::Play,
            PlayerIntent::Pause => Self::Pause,
            PlayerIntent::Toggle => Self::Toggle,
            PlayerIntent::Stop => Self::Stop,
            PlayerIntent::Next => Self::Next,
            PlayerIntent::Previous => Self::Previous,
            PlayerIntent::Seek { seconds } => Self::Seek(seconds),
            PlayerIntent::SetShuffle { on } => Self::SetShuffle(on),
            PlayerIntent::SetRepeat { repeat } => Self::SetRepeat(repeat),
            PlayerIntent::CycleRepeat => Self::CycleRepeat,
            PlayerIntent::ToggleFavourite => Self::ToggleFavourite,
            PlayerIntent::Download => Self::Download,
            PlayerIntent::RemoveDownload => Self::RemoveDownload,
            PlayerIntent::SongMix => Self::SongMix,
            PlayerIntent::PlayFromQueue { entry } => Self::PlayFromQueue(entry),
            PlayerIntent::RemoveFromQueue { entry } => Self::RemoveFromQueue(entry),
            PlayerIntent::ClearUpcoming => Self::ClearUpcoming,
            PlayerIntent::MoveInQueue { from, to } => Self::MoveInQueue {
                from: index_in(from),
                to: index_in(to),
            },
            PlayerIntent::RestoreRemoved => Self::RestoreRemoved,
            PlayerIntent::DismissUndo => Self::DismissUndo,
            PlayerIntent::SeekToLyric { index } => Self::SeekToLyric(index_in(index)),
            PlayerIntent::RetryLyrics => Self::RetryLyrics,
            PlayerIntent::SetVolume { volume } => Self::SetVolume(volume),
            PlayerIntent::SetMuted { muted } => Self::SetMuted(muted),
            PlayerIntent::SetRadio { on } => Self::SetRadio(on),
            PlayerIntent::SetSleepTimer { choice } => Self::SetSleepTimer(choice),
            PlayerIntent::NetworkChanged { connection } => Self::NetworkChanged(connection),
            PlayerIntent::InterruptionBegan => Self::InterruptionBegan,
            PlayerIntent::InterruptionEnded { should_resume } => {
                Self::InterruptionEnded { should_resume }
            }
            PlayerIntent::OutputLost => Self::OutputLost,
            PlayerIntent::Restore => Self::Restore,
            PlayerIntent::AccountChanged => Self::AccountChanged,
            PlayerIntent::DismissNotice => Self::DismissNotice,
        }
    }
}

/// What the player machine reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
pub struct PlayerSettings {
    /// Top the queue up with similar songs.
    pub radio: bool,
    /// Level every song (loudness).
    pub level_loudness: bool,
    /// Data saver mode.
    pub saver: bool,
}

impl PlayerSettings {
    pub(crate) fn settings(self) -> swiftly_queue::player::Settings {
        swiftly_queue::player::Settings {
            radio: self.radio,
            level_loudness: self.level_loudness,
            saver: self.saver,
            ..swiftly_queue::player::Settings::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn indexes_cross_as_u32_and_back() {
        let intent = vm::AlbumIntent::from(AlbumIntent::PlayFrom { index: 7 });
        assert_eq!(intent, vm::AlbumIntent::PlayFrom(7));
        let heart = vm::AlbumIntent::from(AlbumIntent::ToggleFavourite {
            heart: Heart::Track { index: 3 },
        });
        assert_eq!(heart, vm::AlbumIntent::ToggleFavourite(vm::Heart::Track(3)));
        assert_eq!(index_out(usize::MAX), u32::MAX);
    }

    #[test]
    fn intents_keep_their_payload() {
        assert_eq!(
            vm::PlayerIntent::from(PlayerIntent::Seek { seconds: 12.5 }),
            vm::PlayerIntent::Seek(12.5)
        );
        assert_eq!(
            vm::PlayerIntent::from(PlayerIntent::InterruptionEnded {
                should_resume: true
            }),
            vm::PlayerIntent::InterruptionEnded {
                should_resume: true
            }
        );
        assert_eq!(
            vm::StartIntent::from(StartIntent::SetOnline { online: false }),
            vm::StartIntent::SetOnline(false)
        );
    }

    #[test]
    fn a_failed_state_carries_its_reason() {
        let state = PlayState::from(vm::PlayState::Failed(vm::FailReason::Engine(
            vm::FailKind::Decode,
        )));
        assert_eq!(
            state,
            PlayState::Failed {
                reason: FailReason::Engine {
                    kind: FailKind::Decode
                }
            }
        );
    }

    #[test]
    fn a_tint_keeps_its_colours() {
        let tint = CoverTint::from(CoreTint {
            hue: 10.0,
            chroma: 1.0,
            colourfulness: 2.0,
            header_top: [1, 2, 3],
            deep: [4, 5, 6],
            mini: [7, 8, 9],
            card: [10, 11, 12],
        });
        assert_eq!(tint.deep, Rgb { r: 4, g: 5, b: 6 });
        assert_eq!(tint.card.b, 12);
    }
}
