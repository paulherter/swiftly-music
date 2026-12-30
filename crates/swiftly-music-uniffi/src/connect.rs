//! Connect (one music session across the devices of an account) and the settings, as objects.

use std::sync::Arc;

use swiftly_music_vm as vm;
pub use swiftly_music_vm::{DeviceKind, LyricsMessage};
pub use swiftly_queue::equalizer::EqPreset;

use crate::error::CoreError;
use crate::records::{
    ArtistRef, Change, ConnectionCheck, ImageUrls, LyricsState, PositionAnchor, Repeat, RowPlace,
};
use crate::transport::CoreTransport;

/// Phone, tablet, computer, TV.
#[uniffi::remote(Enum)]
pub enum DeviceKind {
    Phone,
    Tablet,
    Computer,
    Tv,
    Unknown,
}

/// The socket to the server, brought by the host (a web socket client). Results come back through
/// `ConnectVm::socket_message` and `ConnectVm::socket_lost`.
#[uniffi::export(with_foreign)]
pub trait ConnectSocket: Send + Sync {
    /// Opens the line to `url` (a broken one first).
    fn connect_to(&self, url: String);
    /// Closes the line.
    fn close(&self);
    /// Sends a text message.
    fn send(&self, text: String);
}

struct SocketBridge(Arc<dyn ConnectSocket>);

impl vm::ConnectSocket for SocketBridge {
    fn open(&self, url: &str) {
        self.0.connect_to(url.to_owned());
    }
    fn close(&self) {
        self.0.close();
    }
    fn send(&self, text: &str) {
        self.0.send(text.to_owned());
    }
}

/// What the server allows between devices.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum ControlKind {
    /// Jellyfin: play on other devices, control them, be controlled.
    Full,
    /// Navidrome: only the saved queue goes from device to device; hide remote control.
    SharedQueue,
    /// No server.
    None,
}

impl From<vm::ControlKind> for ControlKind {
    fn from(k: vm::ControlKind) -> Self {
        match k {
            vm::ControlKind::Full => Self::Full,
            vm::ControlKind::SharedQueue => Self::SharedQueue,
            vm::ControlKind::None => Self::None,
        }
    }
}

/// What a row of the device list is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum DeviceRole {
    /// This device.
    ThisDevice,
    /// Another Swiftly Music.
    SwiftlyMusic,
    /// A browser or another music app.
    Other,
    /// A Sonos group; `session` is `sonos:<coordinator id>`, `kind` is `Unknown`.
    Sonos,
}

/// One row of the device list.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct DeviceRow {
    /// The session id; empty for this device.
    pub session: String,
    /// What the row says ("Jellyfin Web · Firefox").
    pub label: String,
    /// The role.
    pub role: DeviceRole,
    /// Phone, tablet, computer, TV.
    pub kind: DeviceKind,
    /// The sound comes out here.
    pub active: bool,
    /// A song plays there now.
    pub playing: bool,
    /// The title of the song there.
    pub song: Option<String>,
    /// Its artists, if known.
    #[uniffi(default = None)]
    pub artist: Option<String>,
    /// Its cover, if known.
    #[uniffi(default = None)]
    pub cover: Option<ImageUrls>,
}

/// Another device's saved queue (Navidrome).
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct SavedQueueOffer {
    /// Title of the song it stands at.
    pub song: String,
    /// How many songs.
    pub count: u32,
    /// Seconds into the song.
    pub position: f64,
}

/// A song another client of the account plays now (Navidrome).
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct ElsewherePlaying {
    /// The client's name, "" if it gave none.
    pub client: String,
    /// Title of the song.
    pub song: String,
    /// Minutes since the server last heard from it.
    pub minutes_ago: u32,
}

/// The `devices` part.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct DevicesPart {
    /// What the server allows.
    pub control: ControlKind,
    /// This device first.
    pub devices: Vec<DeviceRow>,
    /// Navidrome: a queue another device saved.
    pub saved_queue: Option<SavedQueueOffer>,
    /// Navidrome: other clients of the account that play a song now.
    pub playing_elsewhere: Vec<ElsewherePlaying>,
    /// The server does not answer, so the list is not known (show the error state, not an empty
    /// list). A good answer clears it.
    pub unreachable: bool,
}

/// Where the sound comes out.
#[derive(Debug, Clone, PartialEq, uniffi::Enum)]
pub enum OutputState {
    /// Here.
    ThisDevice,
    /// The queue is on its way to a device.
    Switching {
        /// Its name.
        name: String,
    },
    /// Another device plays and is mirrored.
    Remote {
        /// The session id.
        session: String,
        /// Its label.
        name: String,
        /// The kind of device.
        kind: DeviceKind,
    },
    /// The music comes back here.
    TakingBack {
        /// The device it comes from.
        name: String,
    },
    /// A Sonos group plays; the player's buttons and the volume steer it.
    Sonos {
        /// `sonos:<coordinator id>`.
        session: String,
        /// The group's name ("Living room + 1").
        name: String,
        /// How many speakers it has.
        speakers: u32,
    },
}

/// The `output` part.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct OutputPart {
    /// Where it plays.
    pub state: OutputState,
    /// This device's name.
    pub this_device: String,
    /// What the server allows.
    pub control: ControlKind,
    /// While Sonos plays: the group volume, 0 to 100, once it is read.
    pub volume: Option<i32>,
}

/// Playback over there.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum RemotePhase {
    /// A song runs.
    Playing,
    /// Paused.
    Paused,
    /// No song reported; the last one stands.
    Stopped,
}

/// The song over there.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct RemoteSong {
    /// Track id.
    pub track_id: String,
    /// Title.
    pub title: String,
    /// Artists.
    pub artist: Option<String>,
    /// Album.
    pub album: Option<String>,
    /// Seconds.
    pub duration: Option<f64>,
    /// The cover, once the track is known.
    pub cover: Option<ImageUrls>,
    /// The song has a heart (known once the track is loaded).
    pub favourite: bool,
    /// The album's id, once the track is loaded.
    #[uniffi(default = None)]
    pub album_id: Option<String>,
    /// Every artist; one with an id opens its page. Empty until the track is loaded.
    #[uniffi(default = [])]
    pub artists: Vec<ArtistRef>,
}

/// One row of the queue over there.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct RemoteRow {
    /// Track id.
    pub track_id: String,
    /// Title ("" until loaded).
    pub title: String,
    /// Artists.
    pub artist: Option<String>,
    /// Album, when known.
    pub album: Option<String>,
    /// Seconds, when known.
    pub duration: Option<f64>,
    /// The cover, once the track is loaded.
    pub cover: Option<ImageUrls>,
    /// Played, current or upcoming.
    pub place: RowPlace,
}

/// The `remote` part.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct RemotePart {
    /// The session id.
    pub session: String,
    /// Its label.
    pub device: String,
    /// Kind of device.
    pub kind: DeviceKind,
    /// Playing, paused, stopped.
    pub phase: RemotePhase,
    /// The song.
    pub song: Option<RemoteSong>,
    /// Position now = `pos + rate * (mono_now() - mono_at)`.
    pub anchor: PositionAnchor,
    /// The queue over there.
    pub queue: Vec<RemoteRow>,
    /// Where the song stands in it.
    pub current: Option<u32>,
    /// Repeat mode.
    pub repeat: Repeat,
    /// Shuffled.
    pub shuffle: bool,
    /// Volume 0..1.
    pub volume: Option<f64>,
}

/// What stands in the place of the lyrics.
#[uniffi::remote(Record)]
pub struct LyricsMessage {
    pub title: String,
    pub text: String,
    pub retry_label: Option<String>,
}

/// The sentences of states that carry no text of their own, in one language.
#[derive(uniffi::Object)]
pub struct MusicWords {
    words: vm::MusicWords,
}

#[uniffi::export]
impl MusicWords {
    /// The words in `locale` (`de`, `en`, `ru`).
    #[uniffi::constructor]
    pub fn new(locale: String) -> Arc<Self> {
        Arc::new(Self {
            words: vm::MusicWords::new(swiftly_l10n::Locale::parse(&locale)),
        })
    }

    /// The sentence of `ConnectVm::notice`.
    pub fn connect_notice(&self, notice: ConnectNotice) -> String {
        self.words.connect_notice(&notice.into())
    }

    /// The answer of "Verbindung prüfen"; `online`: the device has a network.
    pub fn connection_check(&self, check: ConnectionCheck, online: bool) -> String {
        self.words.connection_check(&check, online)
    }

    /// What stands in the place of the lyrics; `None` while there are lines or they still load.
    pub fn lyrics(&self, state: LyricsState, online: bool) -> Option<LyricsMessage> {
        self.words.lyrics(state, online)
    }

    /// The name of an equalizer preset.
    pub fn eq_preset(&self, preset: EqPreset) -> String {
        self.words.eq_preset(preset)
    }
}

impl From<ConnectNotice> for vm::ConnectNotice {
    fn from(notice: ConnectNotice) -> Self {
        match notice {
            ConnectNotice::NotResponding { device } => Self::NotResponding(device),
            ConnectNotice::PlaysHere { device } => Self::PlaysHere(device),
            ConnectNotice::GoneQueueReady { device } => Self::GoneQueueReady(device),
            ConnectNotice::QueueNotLoaded { device } => Self::QueueNotLoaded(device),
            ConnectNotice::TakenOver { device } => Self::TakenOver(device),
            ConnectNotice::ServerNotReachable { device } => Self::ServerNotReachable(device),
            ConnectNotice::NothingToPlay { device } => Self::NothingToPlay(device),
            ConnectNotice::SonosNotPossible { device } => Self::SonosNotPossible(device),
        }
    }
}

/// A short message ([`MusicWords::connect_notice`] says it).
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum ConnectNotice {
    /// The device did not react.
    NotResponding {
        /// Its name.
        device: String,
    },
    /// The chosen device did not take what was started on it; it plays here.
    PlaysHere {
        /// Its name.
        device: String,
    },
    /// The device is gone; the music stands ready here.
    GoneQueueReady {
        /// Its name.
        device: String,
    },
    /// The queue of the device could not be loaded.
    QueueNotLoaded {
        /// Its name.
        device: String,
    },
    /// Sonos: something else plays on the group now; the music stands ready here.
    TakenOver {
        /// Its name.
        device: String,
    },
    /// Sonos: the speaker does not reach the server (it fetches the music itself).
    ServerNotReachable {
        /// Its name.
        device: String,
    },
    /// Sonos: nothing plays here yet that could go there.
    NothingToPlay {
        /// Its name.
        device: String,
    },
    /// Sonos: this login cannot give the speaker an address.
    SonosNotPossible {
        /// Its name.
        device: String,
    },
}

/// The buttons while another device plays.
#[derive(Debug, Clone, Copy, PartialEq, uniffi::Enum)]
pub enum RemoteControl {
    /// Continue.
    Play,
    /// Pause.
    Pause,
    /// Play or pause by what is shown.
    Toggle,
    /// Next song.
    Next,
    /// Previous song.
    Previous,
    /// Jump to a second.
    Seek {
        /// Seconds.
        seconds: f64,
    },
    /// Volume 0..1.
    SetVolume {
        /// The volume.
        volume: f64,
    },
    /// Shuffle.
    SetShuffle {
        /// On or off.
        on: bool,
    },
    /// Repeat mode.
    SetRepeat {
        /// The mode.
        repeat: Repeat,
    },
}

/// What screens and host send.
#[derive(Debug, Clone, PartialEq, uniffi::Enum)]
pub enum ConnectIntent {
    /// Once at launch, after sign-in and the player's `Restore`.
    Start,
    /// Signed out or the account changed.
    Stop,
    /// The app came to the front or went to the background.
    Foreground {
        /// In front.
        front: bool,
    },
    /// The "Abspielen auf" sheet opened or closed.
    SheetOpen {
        /// Open.
        open: bool,
    },
    /// "Auf X abspielen".
    PlayOn {
        /// The session id.
        session: String,
    },
    /// "Hier abspielen".
    PlayHere,
    /// Let go of the other device without stopping it.
    Release,
    /// A button while another device plays.
    Remote {
        /// The button.
        control: RemoteControl,
    },
    /// A tap on a row of `RemotePart.queue`: the other device plays its queue from that row. If
    /// the queue moved meanwhile, the first row with `track_id` counts; nothing is sent if it is
    /// gone.
    PlayRemoteRow {
        /// The row's place in `RemotePart.queue`.
        index: u32,
        /// The song the row showed.
        track_id: String,
    },
    /// Read the saved queue again (Navidrome).
    RefreshSavedQueue,
    /// Continue the queue another device saved (Navidrome).
    TakeOverSavedQueue,
    /// Save the queue here on the server (Navidrome). The core also saves by itself on pause, on
    /// a new song and every 30 s while playing; send it too when the app leaves the front.
    SaveQueue,
    /// The heart of the mirrored song: server and every screen.
    ToggleRemoteFavourite,
    /// Look at the other devices again after "the server does not answer".
    RetryDevices,
    /// Clear the notice.
    DismissNotice,
    /// Sonos: the volume of the group, 0 to 100.
    SonosVolume { value: i32 },
    /// Sonos: one step louder (`1`) or quieter (`-1`): the volume keys.
    SonosVolumeStep { direction: i32 },
}

impl From<ConnectIntent> for vm::ConnectIntent {
    fn from(i: ConnectIntent) -> Self {
        match i {
            ConnectIntent::Start => Self::Start,
            ConnectIntent::Stop => Self::Stop,
            ConnectIntent::Foreground { front } => Self::Foreground(front),
            ConnectIntent::SheetOpen { open } => Self::SheetOpen(open),
            ConnectIntent::PlayOn { session } => Self::PlayOn { session },
            ConnectIntent::PlayHere => Self::PlayHere,
            ConnectIntent::Release => Self::Release,
            ConnectIntent::Remote { control } => Self::Remote(match control {
                RemoteControl::Play => vm::RemoteControl::Play,
                RemoteControl::Pause => vm::RemoteControl::Pause,
                RemoteControl::Toggle => vm::RemoteControl::Toggle,
                RemoteControl::Next => vm::RemoteControl::Next,
                RemoteControl::Previous => vm::RemoteControl::Previous,
                RemoteControl::Seek { seconds } => vm::RemoteControl::Seek(seconds),
                RemoteControl::SetVolume { volume } => vm::RemoteControl::SetVolume(volume),
                RemoteControl::SetShuffle { on } => vm::RemoteControl::SetShuffle(on),
                RemoteControl::SetRepeat { repeat } => vm::RemoteControl::SetRepeat(repeat),
            }),
            ConnectIntent::PlayRemoteRow { index, track_id } => Self::PlayRemoteRow {
                index: index as usize,
                track_id,
            },
            ConnectIntent::RefreshSavedQueue => Self::RefreshSavedQueue,
            ConnectIntent::TakeOverSavedQueue => Self::TakeOverSavedQueue,
            ConnectIntent::SaveQueue => Self::SaveQueue,
            ConnectIntent::ToggleRemoteFavourite => Self::ToggleRemoteFavourite,
            ConnectIntent::RetryDevices => Self::RetryDevices,
            ConnectIntent::DismissNotice => Self::DismissNotice,
            ConnectIntent::SonosVolume { value } => Self::SonosVolume(value),
            ConnectIntent::SonosVolumeStep { direction } => Self::SonosVolumeStep(direction),
        }
    }
}

impl From<&vm::DevicesPart> for DevicesPart {
    fn from(p: &vm::DevicesPart) -> Self {
        Self {
            control: p.control.into(),
            devices: p
                .devices
                .iter()
                .map(|d| DeviceRow {
                    session: d.session.clone(),
                    label: d.label.clone(),
                    role: match d.role {
                        vm::DeviceRole::ThisDevice => DeviceRole::ThisDevice,
                        vm::DeviceRole::SwiftlyMusic => DeviceRole::SwiftlyMusic,
                        vm::DeviceRole::Other => DeviceRole::Other,
                        vm::DeviceRole::Sonos => DeviceRole::Sonos,
                    },
                    kind: d.kind,
                    active: d.active,
                    playing: d.playing,
                    song: d.song.clone(),
                    artist: d.artist.clone(),
                    cover: d.cover.clone(),
                })
                .collect(),
            saved_queue: p.saved_queue.as_ref().map(|s| SavedQueueOffer {
                song: s.song.clone(),
                count: u32::try_from(s.count).unwrap_or(u32::MAX),
                position: s.position,
            }),
            playing_elsewhere: p
                .playing_elsewhere
                .iter()
                .map(|e| ElsewherePlaying {
                    client: e.client.clone(),
                    song: e.song.clone(),
                    minutes_ago: e.minutes_ago,
                })
                .collect(),
            unreachable: p.unreachable,
        }
    }
}

impl From<&vm::OutputPart> for OutputPart {
    fn from(p: &vm::OutputPart) -> Self {
        Self {
            state: match &p.state {
                vm::OutputState::ThisDevice => OutputState::ThisDevice,
                vm::OutputState::Switching { name } => {
                    OutputState::Switching { name: name.clone() }
                }
                vm::OutputState::Remote {
                    session,
                    name,
                    kind,
                } => OutputState::Remote {
                    session: session.clone(),
                    name: name.clone(),
                    kind: *kind,
                },
                vm::OutputState::TakingBack { name } => {
                    OutputState::TakingBack { name: name.clone() }
                }
                vm::OutputState::Sonos {
                    session,
                    name,
                    speakers,
                } => OutputState::Sonos {
                    session: session.clone(),
                    name: name.clone(),
                    speakers: u32::try_from(*speakers).unwrap_or(u32::MAX),
                },
            },
            this_device: p.this_device.clone(),
            control: p.control.into(),
            volume: p.volume,
        }
    }
}

impl From<&vm::RemotePart> for RemotePart {
    fn from(p: &vm::RemotePart) -> Self {
        Self {
            session: p.session.clone(),
            device: p.device.clone(),
            kind: p.kind,
            phase: match p.phase {
                vm::RemotePhase::Playing => RemotePhase::Playing,
                vm::RemotePhase::Paused => RemotePhase::Paused,
                vm::RemotePhase::Stopped => RemotePhase::Stopped,
            },
            song: p.song.as_ref().map(|s| RemoteSong {
                track_id: s.track_id.clone(),
                title: s.title.clone(),
                artist: s.artist.clone(),
                album: s.album.clone(),
                duration: s.duration,
                cover: s.cover.clone(),
                favourite: s.favourite,
                album_id: s.album_id.clone(),
                artists: s.artists.clone(),
            }),
            anchor: p.anchor,
            queue: p
                .queue
                .iter()
                .map(|r| RemoteRow {
                    track_id: r.track_id.clone(),
                    title: r.title.clone(),
                    artist: r.artist.clone(),
                    album: r.album.clone(),
                    duration: r.duration,
                    cover: r.cover.clone(),
                    place: r.place,
                })
                .collect(),
            current: p.current.and_then(|c| u32::try_from(c).ok()),
            repeat: p.repeat,
            shuffle: p.shuffle,
            volume: p.volume,
        }
    }
}

/// Connect: see the other devices, play on them, take the music back, be controlled.
#[derive(uniffi::Object)]
pub struct ConnectVm {
    vm: vm::ConnectVm<CoreTransport>,
}

impl ConnectVm {
    pub(crate) fn wrap(vm: vm::ConnectVm<CoreTransport>) -> Arc<Self> {
        Arc::new(Self { vm })
    }
}

pub(crate) fn socket(host: Arc<dyn ConnectSocket>) -> Arc<dyn vm::ConnectSocket> {
    Arc::new(SocketBridge(host))
}

#[uniffi::export]
impl ConnectVm {
    /// The device list.
    pub fn devices(&self) -> DevicesPart {
        DevicesPart::from(&*self.vm.devices())
    }

    /// Where the sound comes out.
    pub fn output(&self) -> OutputPart {
        OutputPart::from(&*self.vm.output())
    }

    /// The other device as a player; `None` while this device plays.
    pub fn remote(&self) -> Option<RemotePart> {
        self.vm.remote().map(|r| RemotePart::from(&*r))
    }

    /// The notice, if there is one.
    pub fn notice(&self) -> Option<ConnectNotice> {
        self.vm.notice().map(|n| match n {
            vm::ConnectNotice::NotResponding(device) => ConnectNotice::NotResponding { device },
            vm::ConnectNotice::PlaysHere(device) => ConnectNotice::PlaysHere { device },
            vm::ConnectNotice::GoneQueueReady(device) => ConnectNotice::GoneQueueReady { device },
            vm::ConnectNotice::QueueNotLoaded(device) => ConnectNotice::QueueNotLoaded { device },
            vm::ConnectNotice::TakenOver(device) => ConnectNotice::TakenOver { device },
            vm::ConnectNotice::ServerNotReachable(device) => {
                ConnectNotice::ServerNotReachable { device }
            }
            vm::ConnectNotice::NothingToPlay(device) => ConnectNotice::NothingToPlay { device },
            vm::ConnectNotice::SonosNotPossible(device) => {
                ConnectNotice::SonosNotPossible { device }
            }
        })
    }

    /// The monotonic time the position anchors are measured on (same as the player's).
    pub fn mono_now(&self) -> f64 {
        self.vm.mono_now()
    }

    /// The version of the view model.
    pub fn version(&self) -> u64 {
        self.vm.version()
    }

    /// An intent. Never blocks.
    pub fn send(&self, intent: ConnectIntent) {
        self.vm.send(intent.into());
    }

    /// A text message arrived on the socket.
    pub fn socket_message(&self, text: String) {
        self.vm.socket_message(&text);
    }

    /// The socket broke or could not be opened.
    pub fn socket_lost(&self) {
        self.vm.socket_lost();
    }

    /// **A Sonos speaker was found** (Bonjour `_sonos._tcp`): its address (`host` as resolved,
    /// `port` normally 1400) and the service name for the host's own log. The core reads the
    /// groups from it and lists one device per group.
    pub fn sonos_found(&self, host: String, port: u16, name: String) {
        self.vm.sonos_found(&host, port, &name);
    }

    /// **A Sonos speaker went away** (the Bonjour service was removed).
    pub fn sonos_lost(&self, host: String, port: u16) {
        self.vm.sonos_lost(&host, port);
    }

    /// Returns at once when the view model is newer than `seen`, else waits; the answer names the
    /// parts (`part_connect_*`) that changed.
    #[uniffi::method(async_runtime = "tokio")]
    pub async fn changed(&self, seen: u64) -> Result<Change, CoreError> {
        Ok(self.vm.changed(seen).await)
    }
}

/// Bit of `Change.parts` of `ConnectVm::changed`: the device list.
#[uniffi::export]
pub fn part_connect_devices() -> u32 {
    vm::connect_part::DEVICES
}

/// Bit of `Change.parts` of `ConnectVm::changed`: where the sound comes out.
#[uniffi::export]
pub fn part_connect_output() -> u32 {
    vm::connect_part::OUTPUT
}

/// Bit of `Change.parts` of `ConnectVm::changed`: the other device as a player.
#[uniffi::export]
pub fn part_connect_remote() -> u32 {
    vm::connect_part::REMOTE
}

/// Bit of `Change.parts` of `ConnectVm::changed`: the notice.
#[uniffi::export]
pub fn part_connect_notice() -> u32 {
    vm::connect_part::NOTICE
}

// ---------------------------------------------------------------- settings

/// The equalizer presets, in the order the screen lists them (`Off` bypasses, `Custom` is the user's own curve).
#[uniffi::remote(Enum)]
pub enum EqPreset {
    Off,
    Bass,
    Treble,
    Vocal,
    Acoustic,
    Electronic,
    Headphones,
    Custom,
}

/// Every music setting, as the screen reads it.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct MusicSettingsPart {
    /// Highest quality on Wi-Fi in kbit/s, 0 = original.
    pub quality_wifi_kbps: u32,
    /// The same on a mobile network.
    pub quality_cellular_kbps: u32,
    /// Level the loudness.
    pub loudness_levelling: bool,
    /// Seconds of crossfade between songs, 0 = off (exact gapless), 1 to 12. Songs that follow each other on one
    /// album never fade.
    pub crossfade_s: u32,
    /// The equalizer preset.
    pub eq_preset: EqPreset,
    /// The user's own curve in whole dB for the ten bands (`eq_band_frequencies`), -12 to 12.
    pub eq_custom: Vec<i32>,
    /// The curve that plays now in dB for the ten bands (all zero when off).
    pub eq_gains: Vec<f32>,
    /// Show lyrics.
    pub lyrics: bool,
    /// "Songtexte aus dem Netz (LrcLib)": ask lrclib.net when the server has no lyrics (default on).
    pub lyrics_online: bool,
    /// Report plays to the server.
    pub scrobble: bool,
    /// Keep playing similar songs (the server's mix) when the queue runs out; on by default.
    pub autoplay_similar: bool,
    /// Colour the pages from the cover.
    pub cover_tint: bool,
    /// Download only over Wi-Fi.
    pub wifi_only_downloads: bool,
    /// The library shows only what is downloaded, also with network.
    pub downloaded_only: bool,
    /// Smart downloads: the size (`Off` or 5 to 100 GB) and the kinds of songs.
    pub smart: crate::smart::SmartSettings,
    /// Highest quality of downloaded songs in kbit/s, 0 = original; for what loads from now on.
    pub quality_download_kbps: u32,
    /// "Anfragen": show what asks the server for missing music; on by default.
    #[uniffi(default = true)]
    pub requests: bool,
    /// "Beim Start fragen": ask who listens at a cold start; on by default.
    #[uniffi(default = true)]
    pub ask_who: bool,
    /// "Swiftly Connect": this device shows what plays on the others and is shown to them; on by default.
    #[uniffi(default = true)]
    pub swiftly_connect: bool,
}

/// What the settings screen sends.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum MusicSettingsIntent {
    /// Quality on Wi-Fi (snaps to an offered level).
    SetQualityWifi {
        /// kbit/s, 0 = original.
        kbps: u32,
    },
    /// Quality on a mobile network.
    SetQualityCellular {
        /// kbit/s, 0 = original.
        kbps: u32,
    },
    /// Quality of downloaded songs.
    SetQualityDownload {
        /// kbit/s, 0 = original.
        kbps: u32,
    },
    /// Loudness levelling.
    SetLoudnessLevelling {
        /// On or off.
        on: bool,
    },
    /// Crossfade length.
    SetCrossfade {
        /// Seconds, 0 = off (clamped to 12).
        seconds: u32,
    },
    /// Equalizer preset.
    SetEqPreset {
        /// The preset.
        preset: EqPreset,
    },
    /// One band of the user's own curve; a fixed preset is copied into it first and `Custom` is chosen.
    SetEqBand {
        /// 0 (31 Hz) to 9 (16 kHz).
        band: u32,
        /// Gain in dB, clamped to -12..12.
        db: i32,
    },
    /// Lyrics.
    SetLyrics {
        /// On or off.
        on: bool,
    },
    /// "Songtexte aus dem Netz (LrcLib)".
    SetLyricsOnline {
        /// On or off.
        on: bool,
    },
    /// Scrobbling.
    SetScrobble {
        /// On or off.
        on: bool,
    },
    /// Keep playing similar songs when the queue runs out (the radio).
    SetAutoplaySimilar {
        /// On or off.
        on: bool,
    },
    /// Cover tint.
    SetCoverTint {
        /// On or off.
        on: bool,
    },
    /// The library shows only downloaded content, also with network.
    SetDownloadedOnly {
        /// On or off.
        on: bool,
    },
    /// Downloads only over Wi-Fi.
    SetWifiOnlyDownloads {
        /// On or off.
        on: bool,
    },
    /// Smart downloads: how much may stay on the device.
    SetSmartBudget {
        /// The size.
        budget: crate::smart::SmartBudget,
    },
    /// Smart downloads: one kind of songs on or off.
    SetSmartKind {
        /// The kind.
        kind: crate::smart::SmartKind,
        /// On or off.
        on: bool,
    },
    /// "Anfragen".
    SetRequests {
        /// On or off.
        on: bool,
    },
    /// "Beim Start fragen".
    SetAskWho {
        /// On or off.
        on: bool,
    },
    /// "Swiftly Connect".
    SetSwiftlyConnect {
        /// On or off.
        on: bool,
    },
    /// Read the store again (after a sync).
    Reload,
}

impl From<MusicSettingsIntent> for vm::MusicSettingsIntent {
    fn from(i: MusicSettingsIntent) -> Self {
        match i {
            MusicSettingsIntent::SetQualityWifi { kbps } => Self::SetQualityWifi(kbps),
            MusicSettingsIntent::SetQualityCellular { kbps } => Self::SetQualityCellular(kbps),
            MusicSettingsIntent::SetQualityDownload { kbps } => Self::SetQualityDownload(kbps),
            MusicSettingsIntent::SetLoudnessLevelling { on } => Self::SetLoudnessLevelling(on),
            MusicSettingsIntent::SetCrossfade { seconds } => Self::SetCrossfade(seconds),
            MusicSettingsIntent::SetEqPreset { preset } => Self::SetEqPreset(preset),
            MusicSettingsIntent::SetEqBand { band, db } => Self::SetEqBand { band, db },
            MusicSettingsIntent::SetLyrics { on } => Self::SetLyrics(on),
            MusicSettingsIntent::SetLyricsOnline { on } => Self::SetLyricsOnline(on),
            MusicSettingsIntent::SetScrobble { on } => Self::SetScrobble(on),
            MusicSettingsIntent::SetAutoplaySimilar { on } => Self::SetAutoplaySimilar(on),
            MusicSettingsIntent::SetCoverTint { on } => Self::SetCoverTint(on),
            MusicSettingsIntent::SetWifiOnlyDownloads { on } => Self::SetWifiOnlyDownloads(on),
            MusicSettingsIntent::SetDownloadedOnly { on } => Self::SetDownloadedOnly(on),
            MusicSettingsIntent::SetSmartBudget { budget } => Self::SetSmartBudget(budget),
            MusicSettingsIntent::SetSmartKind { kind, on } => Self::SetSmartKind(kind, on),
            MusicSettingsIntent::SetRequests { on } => Self::SetRequests(on),
            MusicSettingsIntent::SetAskWho { on } => Self::SetAskWho(on),
            MusicSettingsIntent::SetSwiftlyConnect { on } => Self::SetSwiftlyConnect(on),
            MusicSettingsIntent::Reload => Self::Reload,
        }
    }
}

/// The settings of the music app: the app keeps none of its own.
#[derive(uniffi::Object)]
pub struct MusicSettingsVm {
    vm: vm::MusicSettingsVm,
}

impl MusicSettingsVm {
    pub(crate) fn wrap(vm: vm::MusicSettingsVm) -> Arc<Self> {
        Arc::new(Self { vm })
    }
}

#[uniffi::export]
impl MusicSettingsVm {
    /// All settings now.
    pub fn part(&self) -> MusicSettingsPart {
        let p = self.vm.part();
        MusicSettingsPart {
            quality_wifi_kbps: p.quality_wifi_kbps,
            quality_cellular_kbps: p.quality_cellular_kbps,
            loudness_levelling: p.loudness_levelling,
            crossfade_s: p.crossfade_s,
            eq_preset: p.eq_preset,
            eq_custom: p.eq_custom.to_vec(),
            eq_gains: p.eq_gains().to_vec(),
            lyrics: p.lyrics,
            lyrics_online: p.lyrics_online,
            scrobble: p.scrobble,
            autoplay_similar: p.autoplay_similar,
            cover_tint: p.cover_tint,
            wifi_only_downloads: p.wifi_only_downloads,
            downloaded_only: p.downloaded_only,
            smart: p.smart,
            quality_download_kbps: p.quality_download_kbps,
            requests: p.requests,
            ask_who: p.ask_who,
            swiftly_connect: p.swiftly_connect,
        }
    }

    /// The qualities to offer in kbit/s (0 = original).
    pub fn quality_levels(&self) -> Vec<u32> {
        vm::QUALITY_LEVELS.to_vec()
    }

    /// The crossfade lengths to offer in seconds, 0 = off.
    pub fn crossfade_levels(&self) -> Vec<u32> {
        (0..=swiftly_queue::crossfade::CROSSFADE_MAX_S).collect()
    }

    /// The centre frequencies of the ten equalizer bands in Hz.
    pub fn eq_band_frequencies(&self) -> Vec<f32> {
        swiftly_queue::equalizer::EQ_FREQS_HZ.to_vec()
    }

    /// The equalizer presets in the order to list them.
    pub fn eq_presets(&self) -> Vec<EqPreset> {
        EqPreset::ALL.to_vec()
    }

    /// The curve of a preset in dB for the ten bands (`Custom` is flat here: its curve is `eq_custom`).
    pub fn eq_preset_gains(&self, preset: EqPreset) -> Vec<f32> {
        preset.gains().to_vec()
    }

    /// Changes a setting.
    pub fn send(&self, intent: MusicSettingsIntent) {
        self.vm.send(intent.into());
    }

    /// The version.
    pub fn version(&self) -> u64 {
        self.vm.version()
    }

    /// Returns at once when newer than `seen`, else waits (`part_music_settings`).
    #[uniffi::method(async_runtime = "tokio")]
    pub async fn changed(&self, seen: u64) -> Result<Change, CoreError> {
        Ok(self.vm.changed(seen).await)
    }
}

/// Bit of `Change.parts` of `MusicSettingsVm::changed`.
#[uniffi::export]
pub fn part_music_settings() -> u32 {
    vm::settings_part::SETTINGS
}
