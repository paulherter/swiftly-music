//! **`ConnectVm`: one music session across the devices of an account** (Spotify-Connect-like).
//!
//! It runs the pure machines of `swiftly_music::connect` ([`Connect`]: taps, hand-over, control,
//! take-back, orders from outside; [`Channel`]: the socket's life) over the account's source and the
//! [`PlayerVm`], and shows the result as parts:
//!
//! * `devices`: this device, the other Swiftly Music devices and the browsers / other apps of the
//!   account that play **music now** (labels like "Jellyfin Web · Firefox"). A video, and the Swiftly
//!   Player, never show up. `control` says what the server allows: [`ControlKind::Full`] (Jellyfin:
//!   play on others, control them), [`ControlKind::SharedQueue`] (Navidrome: only the saved queue, so
//!   the UI hides remote control) or [`ControlKind::None`].
//! * `output`: where the sound comes out ([`OutputState`]).
//! * `remote`: while another device plays, its song, position anchor and queue, so the mini player and
//!   the full player can mirror it. The local engine stands meanwhile, one device plays at a time.
//! * `notice`: a short-lived message ("X did not react").
//!
//! **Behaviour.** On [`ConnectIntent::Start`] this device announces itself (client "Swiftly Music",
//! `PlayableMediaTypes` Audio, media control), opens the socket (others can play on it, pause it, ...)
//! and looks once at the other sessions: if one plays a song and nothing plays here, it is mirrored.
//! [`ConnectIntent::PlayOn`] sends the queue (at most 200 around the current song, with the start
//! position) when something plays here, else only controls what plays over there;
//! [`ConnectIntent::PlayHere`] takes queue and position and stops the other device. While mirrored,
//! [`ConnectIntent::Remote`] sends the buttons to it. A play request of a screen here ends the
//! remote control first.
//!
//! **One device per profile.** When music starts here, by whatever way, the other Swiftly devices of the
//! profile that play are paused; while nothing plays here, the one that plays is mirrored. The switch
//! "Swiftly Connect" ([`crate::MusicSettingsPart::swiftly_connect`]) turns all of it off for this device: it
//! shows no other one and tells the server that nobody may control it. What plays here plays on.
//!
//! **Host.** Brings a [`ConnectSocket`] (a web socket client) and calls [`ConnectVm::socket_message`]
//! and [`ConnectVm::socket_lost`]; time comes from the same clocks as the player's.

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::task::{Poll, Waker};

use swiftly_music::MusicSource;
use swiftly_music::connect::channel::{Command as ChannelCommand, Event as ChannelEvent};
use swiftly_music::connect::controller::{Command, Event, Hint, Purpose, SendKind, Start};
use swiftly_music::connect::devices::{MAX_QUEUE, window};
use swiftly_music::connect::{
    Channel, Connect, DeviceKind, Phase, RemoteAction, Session, Song, State as ConnectState,
};
use swiftly_music::model::{ArtistRef, SourceKind, Track};
use swiftly_music::source::{MixTarget, ServerQueue};
use swiftly_net::HttpTransport;
use swiftly_queue::item::QueueItem;
use swiftly_queue::player::Intent;
use swiftly_queue::poll_watchdog::State as WatchdogState;
use swiftly_queue::queue::{Repeat, ShuffleRng, SystemRandom};
use swiftly_queue::server_queue::{SavedServerQueue, offer_worthwhile, save_arguments};
use swiftly_runtime::bell::{Bell, Changed};

mod sonos;

use crate::core::MusicCore;
use crate::host::Sleeper;
use crate::play::PlayRequest;
use crate::player::{OutputTarget, PlayerVm, PositionAnchor, RowPlace};
use crate::sign_in::MusicService;
use crate::view::{ImageUrls, Now};

/// Bits of the parts of [`ConnectVm`].
pub mod connect_part {
    /// The device list.
    pub const DEVICES: u32 = 1;
    /// Where the sound comes out.
    pub const OUTPUT: u32 = 2;
    /// The mirror of the other device.
    pub const REMOTE: u32 = 4;
    /// The notice.
    pub const NOTICE: u32 = 8;
}

/// Navidrome: how often the server is read while the device sheet is open.
const SHARED_POLL_SECS: f64 = 5.0;
/// Navidrome: how often the queue is saved while playing.
const SAVE_EVERY_SECS: f64 = 30.0;

/// The program name Swiftly Music announces itself with.
pub const PROGRAM: &str = swiftly_music::jellyfin_source::PROGRAM;

/// The socket to the server, brought by the host (`wss://…/socket`).
pub trait ConnectSocket: Send + Sync {
    /// Opens the line to `url` (a closed or broken one first). Results come back through
    /// [`ConnectVm::socket_message`] and [`ConnectVm::socket_lost`].
    fn open(&self, url: &str);
    /// Closes the line.
    fn close(&self);
    /// Sends a text message.
    fn send(&self, text: &str);
}

/// What the account's server allows between devices.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ControlKind {
    /// Jellyfin: play on other devices, control them, be controlled.
    Full,
    /// Navidrome: no control of other clients; only the saved queue goes from device to device.
    SharedQueue,
    /// No server.
    None,
}

/// What a row of the device list is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeviceRole {
    /// This device.
    ThisDevice,
    /// Another Swiftly Music.
    SwiftlyMusic,
    /// A browser or another music app that plays a song.
    Other,
    /// A Sonos group (one row per group); `session` is `sonos:<coordinator id>`.
    Sonos,
}

/// One row of the device list.
#[derive(Debug, Clone, PartialEq)]
pub struct DeviceRow {
    /// The session id; empty for this device.
    pub session: String,
    /// What the row says ("Paul's iPhone", "Jellyfin Web · Firefox").
    pub label: String,
    /// Which role.
    pub role: DeviceRole,
    /// Phone, tablet, computer, TV.
    pub kind: DeviceKind,
    /// The sound comes out here.
    pub active: bool,
    /// A song plays there now.
    pub playing: bool,
    /// The title of the song there, if any.
    pub song: Option<String>,
    /// Its artists, if known.
    pub artist: Option<String>,
    /// Its cover, if known. Like `song`, `None` for this device and the Sonos groups.
    pub cover: Option<ImageUrls>,
}

/// The saved queue of another device (Navidrome): "continue here".
#[derive(Debug, Clone, PartialEq)]
pub struct SavedQueueOffer {
    /// The title of the song it stands at.
    pub song: String,
    /// How many songs.
    pub count: usize,
    /// Seconds into the song.
    pub position: f64,
}

/// A song another client of the account plays now (Navidrome `getNowPlaying`): it cannot be
/// steered, but its saved queue can be taken over.
#[derive(Debug, Clone, PartialEq)]
pub struct ElsewherePlaying {
    /// The client's name ("Feishin"), "" if it gave none.
    pub client: String,
    /// The title of the song.
    pub song: String,
    /// Minutes since the server last heard from it.
    pub minutes_ago: u32,
}

/// The `devices` part.
#[derive(Debug, Clone, PartialEq)]
pub struct DevicesPart {
    /// What the server allows.
    pub control: ControlKind,
    /// This device first, then what plays, then by last activity.
    pub devices: Vec<DeviceRow>,
    /// Navidrome: another device saved its queue after this one.
    pub saved_queue: Option<SavedQueueOffer>,
    /// Navidrome: other clients of the account that play a song now (not this device).
    pub playing_elsewhere: Vec<ElsewherePlaying>,
    /// The server does not answer (the list could not be read): the UI says "the other devices are
    /// not reachable because your server does not answer" instead of an empty list. A good answer
    /// clears it.
    pub unreachable: bool,
}

/// Where the sound comes out.
#[derive(Debug, Clone, PartialEq)]
pub enum OutputState {
    /// Here.
    ThisDevice,
    /// The queue is on its way to a device (or its session is being read).
    Switching {
        /// Its name.
        name: String,
    },
    /// Another device plays and is mirrored here.
    Remote {
        /// The session id.
        session: String,
        /// Its label.
        name: String,
        /// The kind of device.
        kind: DeviceKind,
    },
    /// A Sonos group plays; this device is its remote. The player's buttons steer it.
    Sonos {
        /// `sonos:<coordinator id>`.
        session: String,
        /// The group's name ("Living room + 1").
        name: String,
        /// How many speakers it has.
        speakers: usize,
    },
    /// The music comes back here.
    TakingBack {
        /// The device it comes from.
        name: String,
    },
}

/// The `output` part.
#[derive(Debug, Clone, PartialEq)]
pub struct OutputPart {
    /// Where it plays.
    pub state: OutputState,
    /// This device's name.
    pub this_device: String,
    /// What the server allows.
    pub control: ControlKind,
    /// While Sonos plays: the group volume, 0 to 100 (`None` until it is read).
    pub volume: Option<i32>,
}

/// Playback over there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RemotePhase {
    /// A song runs.
    Playing,
    /// Paused.
    Paused,
    /// The device reports no song; the last one stands.
    Stopped,
}

/// The song over there.
#[derive(Debug, Clone, PartialEq)]
pub struct RemoteSong {
    /// The track id.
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
    /// The song has a heart (known once the track is loaded; the heart button of the mirror).
    pub favourite: bool,
    /// The album's id ("Zum Album"), once the track is loaded.
    pub album_id: Option<String>,
    /// Every artist ("Zum Künstler"); one with an id opens its page. Empty until the track is loaded.
    pub artists: Vec<ArtistRef>,
}

/// One row of the queue over there.
#[derive(Debug, Clone, PartialEq)]
pub struct RemoteRow {
    /// The track id.
    pub track_id: String,
    /// Title ("" until it is loaded).
    pub title: String,
    /// Artists.
    pub artist: Option<String>,
    /// Album (once the track or the server's queue songs are loaded).
    pub album: Option<String>,
    /// Seconds, when known.
    pub duration: Option<f64>,
    /// The cover, once the track is loaded.
    pub cover: Option<ImageUrls>,
    /// Played, current or upcoming.
    pub place: RowPlace,
}

/// The `remote` part: the other device as a player.
#[derive(Debug, Clone, PartialEq)]
pub struct RemotePart {
    /// The session id.
    pub session: String,
    /// Its label.
    pub device: String,
    /// The kind of device.
    pub kind: DeviceKind,
    /// Playing, paused, stopped.
    pub phase: RemotePhase,
    /// The song.
    pub song: Option<RemoteSong>,
    /// Position now = `pos + rate * (mono_now() - mono_at)`; `mono_now` of the [`ConnectVm`] runs on
    /// the player's clock.
    pub anchor: PositionAnchor,
    /// The queue over there.
    pub queue: Vec<RemoteRow>,
    /// Where the song stands in it.
    pub current: Option<usize>,
    /// Repeat mode.
    pub repeat: Repeat,
    /// Shuffled.
    pub shuffle: bool,
    /// Volume 0..1 as the device reported it.
    pub volume: Option<f64>,
}

/// A short message for the user (the host words it).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConnectNotice {
    /// The device did not react.
    NotResponding(String),
    /// The chosen device did not take what was started on it; it plays here.
    PlaysHere(String),
    /// The device is gone; the music stands ready here.
    GoneQueueReady(String),
    /// The queue of the device could not be loaded.
    QueueNotLoaded(String),
    /// Sonos: something else plays there now (somebody took over); the music stands ready here.
    TakenOver(String),
    /// Sonos: the speaker does not reach the server (it fetches the music itself).
    ServerNotReachable(String),
    /// Sonos: nothing plays here yet that could go there.
    NothingToPlay(String),
    /// Sonos: this login cannot give the speaker an address (Navidrome with the password in it).
    SonosNotPossible(String),
}

/// The buttons while another device plays.
#[derive(Debug, Clone, Copy, PartialEq)]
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
    Seek(f64),
    /// Volume 0..1.
    SetVolume(f64),
    /// Shuffle.
    SetShuffle(bool),
    /// Repeat mode.
    SetRepeat(Repeat),
}

/// What the screens and the host send.
#[derive(Debug, Clone, PartialEq)]
pub enum ConnectIntent {
    /// Once at launch, after sign-in and the player's `Restore`.
    Start,
    /// Signed out or the account changed: everything off.
    Stop,
    /// The app came to the front (true) or went to the background.
    Foreground(bool),
    /// The "Abspielen auf" sheet opened or closed (the list is polled while it is open).
    SheetOpen(bool),
    /// "Auf X abspielen": send the queue there when something plays here, else mirror it.
    PlayOn {
        /// The session id.
        session: String,
    },
    /// "Hier abspielen": take queue and position here and stop the other device.
    PlayHere,
    /// Let go of the other device without stopping it.
    Release,
    /// A button while another device plays.
    Remote(RemoteControl),
    /// A tap on a row of [`RemotePart::queue`]: the other device plays its queue from that row.
    /// `index` is the row's place in the list, `track_id` the song it showed; if the queue moved
    /// meanwhile, the first row with that song counts, and nothing is sent if it is gone.
    /// Jellyfin only (a Navidrome or Sonos output has no remote queue).
    PlayRemoteRow {
        /// The row's place in [`RemotePart::queue`].
        index: usize,
        /// The song the row showed.
        track_id: String,
    },
    /// Read the saved queue of the server again (Navidrome).
    RefreshSavedQueue,
    /// Continue the queue another device saved (Navidrome), paused at its place.
    TakeOverSavedQueue,
    /// Save the queue here on the server (Navidrome). The core also saves by itself on pause, on a
    /// new song and every 30 s while playing; the host adds it when the app leaves the front.
    SaveQueue,
    /// The heart of the mirrored song: sets or clears the favourite on the server and in every
    /// screen (the shared favourite store). Does nothing while no song is mirrored.
    ToggleRemoteFavourite,
    /// Look at the other devices again after "the server does not answer".
    RetryDevices,
    /// Clear the notice.
    DismissNotice,
    /// Sonos: the volume of the group, 0 to 100.
    SonosVolume(i32),
    /// Sonos: one step louder (`+1`) or quieter (`-1`), for the volume keys.
    SonosVolumeStep(i32),
}

// Short-lived messages, built and consumed at once.
#[allow(clippy::large_enum_variant)]
enum Input {
    Connect(Event),
    Channel(ChannelEvent),
}

#[allow(clippy::large_enum_variant)]
enum Step {
    Connect(Vec<Command>),
    Channel(Vec<ChannelCommand>),
}

struct Live {
    connect: Connect,
    channel: Channel,
    inbox: VecDeque<Input>,
    pumping: bool,
    armed: Option<f64>,
    timer_gen: u64,
    started: bool,
    /// Swiftly Connect as it was last acted on.
    connected: bool,
    /// Tracks of other devices' queues, resolved for titles, covers and take-over.
    known: HashMap<String, Track>,
    asked: HashSet<String>,
    saved: Option<ServerQueue>,
    /// Navidrome: what other clients of the account play.
    elsewhere: Vec<ElsewherePlaying>,
    /// Navidrome: the last read of the server's queue failed.
    shared_failed: bool,
    /// The sheet is open and the app is in front (Navidrome polls the server then).
    sheet_open: bool,
    front: bool,
    /// Generation of the Navidrome sheet poll and of the auto-save watcher; a task of an older
    /// generation ends.
    shared_gen: u64,
    save_gen: u64,
    /// Wakes the auto-save watcher: it waits on the player and would hold it forever after [`ConnectIntent::Stop`].
    save_wake: Option<Waker>,
    /// Generation of the instant mix on its way; whatever plays after it was asked for (another
    /// order, a screen here, sign-out) moves it on, and the late mix is dropped.
    mix_gen: u64,
    /// What was last started on the chosen device, should it have to play here after all.
    start: Option<PlayRequest>,
    last_backup: Option<f64>,
    notice: Option<ConnectNotice>,
    /// The notice the bell rang for last.
    notice_seen: Option<ConnectNotice>,
    devices: Arc<DevicesPart>,
    output: Arc<OutputPart>,
    remote: Option<Arc<RemotePart>>,
    target: OutputTarget,
    sonos: sonos::SonosLive,
}

struct Shell<T: HttpTransport + 'static> {
    core: MusicCore<T>,
    player: PlayerVm<T>,
    socket: Arc<dyn ConnectSocket>,
    sleeper: Arc<dyn Sleeper>,
    now: Now,
    bell: Arc<Bell>,
    device_id: String,
    live: Mutex<Live>,
}

/// What goes over of a play request: at most [`MAX_QUEUE`] songs. A shuffled one begins with the chosen song (the first row: with any),
/// and of a longer list it is a selection of the whole, not the songs around the first.
fn start_of(request: &PlayRequest) -> Start {
    let mut rng = SystemRandom::new();
    let count = request.tracks.len();
    let mut at = request.start.min(count.saturating_sub(1));
    if request.shuffle && at == 0 && count > 0 {
        at = rng.below(count);
    }
    let mut songs: Vec<Song> = request
        .tracks
        .iter()
        .map(|t| Song {
            id: t.id.clone(),
            title: t.title.clone(),
            artist: t.artist.clone(),
            album: t.album.clone(),
            duration: t.duration_secs,
            image: t.image.clone(),
        })
        .collect();
    if request.shuffle && count > MAX_QUEUE {
        songs.swap(0, at);
        for i in 1..MAX_QUEUE {
            let j = i + rng.below(count - i);
            songs.swap(i, j);
        }
        songs.truncate(MAX_QUEUE);
        at = 0;
    } else {
        let ids: Vec<String> = songs.iter().map(|s| s.id.clone()).collect();
        let (part, start) = window(&ids, at, MAX_QUEUE);
        songs = songs
            .into_iter()
            .skip(at - start)
            .take(part.len())
            .collect();
        at = start;
    }
    // An audiobook part continues where the server saved its place.
    let position = request
        .tracks
        .iter()
        .find(|t| songs.get(at).is_some_and(|s| s.id == t.id))
        .filter(|t| t.is_audiobook_part && !request.shuffle)
        .and_then(|t| t.resume_secs)
        .unwrap_or(0.0);
    Start {
        songs,
        at,
        position,
        shuffle: request.shuffle,
    }
}

/// The Connect view model. Cheap to clone; clones share everything.
pub struct ConnectVm<T: HttpTransport + 'static> {
    shell: Arc<Shell<T>>,
}

impl<T: HttpTransport + 'static> Clone for ConnectVm<T> {
    fn clone(&self) -> Self {
        Self {
            shell: Arc::clone(&self.shell),
        }
    }
}

fn song_title(s: &Session) -> Option<String> {
    s.song.as_ref().map(|song| song.title.clone())
}

impl<T: HttpTransport + 'static> ConnectVm<T> {
    /// Over the active account of `core` and its `player` (whose monotonic clock the position anchors
    /// use); `now` is the wall clock (unix milliseconds).
    pub fn new(
        core: MusicCore<T>,
        player: PlayerVm<T>,
        socket: Arc<dyn ConnectSocket>,
        sleeper: Arc<dyn Sleeper>,
        now: Now,
    ) -> Self {
        let device_id = format!("swiftly-music-{}", core.inner().host.install_id);
        let user_id = core
            .active_source()
            .map(|s| s.account().user_id)
            .unwrap_or_default();
        let this_device = core.inner().host.device_name.clone();
        let live = Live {
            connect: Connect::new(&device_id, &user_id),
            channel: Channel::new(),
            inbox: VecDeque::new(),
            pumping: false,
            armed: None,
            timer_gen: 0,
            started: false,
            connected: true,
            known: HashMap::new(),
            asked: HashSet::new(),
            saved: None,
            elsewhere: Vec::new(),
            shared_failed: false,
            sheet_open: false,
            front: true,
            shared_gen: 0,
            save_gen: 0,
            save_wake: None,
            mix_gen: 0,
            start: None,
            last_backup: None,
            notice: None,
            notice_seen: None,
            devices: Arc::new(DevicesPart {
                control: ControlKind::None,
                devices: Vec::new(),
                saved_queue: None,
                playing_elsewhere: Vec::new(),
                unreachable: false,
            }),
            output: Arc::new(OutputPart {
                state: OutputState::ThisDevice,
                this_device,
                control: ControlKind::None,
                volume: None,
            }),
            remote: None,
            target: OutputTarget::ThisDevice,
            sonos: sonos::SonosLive::new(sonos::line_of(Arc::clone(&core.inner().host.transport))),
        };
        let vm = Self {
            shell: Arc::new(Shell {
                core,
                player,
                socket,
                sleeper,
                now,
                bell: Bell::new(),
                device_id,
                live: Mutex::new(live),
            }),
        };
        // A play request from a screen goes to the chosen device: one device plays at a time.
        let weak = Arc::downgrade(&vm.shell);
        vm.shell.player.on_play(Arc::new(move |request| {
            weak.upgrade()
                .is_some_and(|shell| Self { shell }.starts_there(request))
        }));
        // A tapped line of the mirrored song's lyrics.
        let weak = Arc::downgrade(&vm.shell);
        vm.shell.player.on_mirror_seek(Arc::new(move |seconds| {
            if let Some(shell) = weak.upgrade() {
                Self { shell }.feed(Input::Connect(Event::Button(RemoteAction::Seek(seconds))));
            }
        }));
        let weak = Arc::downgrade(&vm.shell);
        vm.shell.player.on_enqueue(Arc::new(move |tracks, next| {
            weak.upgrade()
                .is_some_and(|shell| Self { shell }.enqueue_there(tracks, next))
        }));
        let weak = Arc::downgrade(&vm.shell);
        vm.shell.player.on_plays(Arc::new(move |on| {
            if let Some(shell) = weak.upgrade() {
                Self { shell }.feed(Input::Connect(Event::Plays(on)));
            }
        }));
        let weak = Arc::downgrade(&vm.shell);
        vm.shell.core.settings().listen(move |part| {
            weak.upgrade().is_some_and(|shell| {
                Self { shell }.switched(part.swiftly_connect);
                true
            })
        });
        // A heart changed on any screen: the mirrored song shows it too.
        let weak = Arc::downgrade(&vm.shell);
        vm.shell.core.listen_hearts(move |id, on| {
            weak.upgrade().is_some_and(|shell| {
                Self { shell }.heart_elsewhere(id, on);
                true
            })
        });
        vm
    }

    fn live(&self) -> MutexGuard<'_, Live> {
        self.shell
            .live
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    fn wall(&self) -> f64 {
        (self.shell.now)() as f64 / 1000.0
    }

    /// The monotonic time (seconds) the position anchors are measured on (the player's clock).
    pub fn mono_now(&self) -> f64 {
        self.shell.player.mono_now()
    }

    fn source(&self) -> Option<Arc<dyn MusicSource>> {
        self.shell.core.active_source()
    }

    /// Whether Swiftly Connect is on for this device.
    fn switched_on(&self) -> bool {
        self.shell.core.settings().part().swiftly_connect
    }

    /// Whether the active account is on a Swiftly Engine.
    fn on_engine(&self) -> bool {
        self.shell
            .core
            .accounts()
            .rows
            .iter()
            .any(|a| a.active && a.service == MusicService::Engine)
    }

    fn control_kind(&self) -> ControlKind {
        if !self.switched_on() {
            return ControlKind::None;
        }
        match self.source().map(|s| s.kind()) {
            Some(SourceKind::Jellyfin) => ControlKind::Full,
            Some(SourceKind::Subsonic) => ControlKind::SharedQueue,
            None => ControlKind::None,
        }
    }

    // ---- reading

    /// The device list.
    pub fn devices(&self) -> Arc<DevicesPart> {
        Arc::clone(&self.live().devices)
    }

    /// Where the sound comes out.
    pub fn output(&self) -> Arc<OutputPart> {
        Arc::clone(&self.live().output)
    }

    /// The other device as a player; `None` while this device plays.
    pub fn remote(&self) -> Option<Arc<RemotePart>> {
        self.live().remote.clone()
    }

    /// The notice, if there is one.
    pub fn notice(&self) -> Option<ConnectNotice> {
        self.live().notice.clone()
    }

    /// The version of the view model.
    pub fn version(&self) -> u64 {
        self.shell.bell.version()
    }

    /// Waits until the version is newer than `seen`; the answer names the parts ([`connect_part`]).
    pub fn changed(&self, seen: u64) -> Changed {
        self.shell.bell.changed(seen)
    }

    // ---- inputs

    /// An intent of a screen or the host. Never blocks.
    pub fn send(&self, intent: ConnectIntent) {
        match intent {
            ConnectIntent::Start => self.start(),
            ConnectIntent::Stop => self.stop(),
            ConnectIntent::Foreground(front) => {
                self.live().front = front;
                self.feed(Input::Connect(Event::Foreground(front)));
                self.shared_poll_changed();
            }
            ConnectIntent::SheetOpen(open) => {
                self.sonos_sheet(open);
                self.live().sheet_open = open;
                self.feed(Input::Connect(Event::SheetOpen(open)));
                self.shared_poll_changed();
            }
            ConnectIntent::RetryDevices => {
                // A fresh look: the machine restarts its watchdog on a closed -> open change.
                let open = self.live().sheet_open;
                self.feed(Input::Connect(Event::SheetOpen(false)));
                self.feed(Input::Connect(Event::SheetOpen(true)));
                if !open {
                    self.feed(Input::Connect(Event::SheetOpen(false)));
                }
                self.refresh_saved_queue();
            }
            ConnectIntent::ToggleRemoteFavourite => self.toggle_remote_favourite(),
            ConnectIntent::PlayOn { session } => {
                if self.sonos_tap(&session) {
                    return;
                }
                // Another kind of device while Sonos plays: Sonos lets go first, then it goes on.
                if self.live().sonos.is_active() {
                    self.sonos_push_back_then(session);
                    return;
                }
                let local = self.shell.player.local_view();
                self.feed(Input::Connect(Event::Tap {
                    device: session,
                    local,
                }));
            }
            ConnectIntent::PlayHere => {
                if !self.sonos_back() {
                    self.feed(Input::Connect(Event::TakeBack));
                }
            }
            ConnectIntent::Release => {
                if !self.sonos_release() {
                    self.feed(Input::Connect(Event::Release));
                }
            }
            ConnectIntent::SonosVolume(v) => self.sonos_volume(v),
            ConnectIntent::SonosVolumeStep(d) => self.sonos_volume_step(d),
            ConnectIntent::Remote(control) => {
                let action = match control {
                    RemoteControl::Play => RemoteAction::Proceed,
                    RemoteControl::Pause => RemoteAction::Pause,
                    RemoteControl::Toggle => RemoteAction::Toggle,
                    RemoteControl::Next => RemoteAction::Next,
                    RemoteControl::Previous => RemoteAction::Previous,
                    RemoteControl::Seek(s) => RemoteAction::Seek(s.max(0.0)),
                    RemoteControl::SetVolume(v) => {
                        RemoteAction::Volume((v.clamp(0.0, 1.0) * 100.0).round() as i64)
                    }
                    RemoteControl::SetShuffle(on) => RemoteAction::Shuffle(on),
                    RemoteControl::SetRepeat(r) => RemoteAction::Repeat(r),
                };
                self.feed(Input::Connect(Event::Button(action)));
            }
            ConnectIntent::PlayRemoteRow { index, track_id } => {
                self.feed(Input::Connect(Event::Jump {
                    at: index,
                    track_id,
                }));
            }
            ConnectIntent::RefreshSavedQueue => self.refresh_saved_queue(),
            ConnectIntent::TakeOverSavedQueue => self.take_over_saved_queue(),
            ConnectIntent::SaveQueue => self.save_queue(),
            ConnectIntent::DismissNotice => {
                self.live().notice = None;
                self.publish_now();
            }
        }
    }

    /// A text message of the socket.
    pub fn socket_message(&self, text: &str) {
        self.feed(Input::Channel(ChannelEvent::Message(text.to_owned())));
    }

    /// The socket broke or could not be opened (the machine waits 2, 4, 8, 16, 30 s and asks the
    /// host to open it again).
    pub fn socket_lost(&self) {
        self.feed(Input::Channel(ChannelEvent::Lost));
    }

    fn start(&self) {
        if self.live().started {
            return;
        }
        let kind = self.control_kind();
        // The machine knows the account it was made for: rebuild it if the account changed since.
        let user_id = self
            .source()
            .map(|s| s.account().user_id)
            .unwrap_or_default();
        {
            let mut live = self.live();
            live.started = true;
            live.connected = self.switched_on();
            live.connect = Connect::new(&self.shell.device_id, &user_id);
            live.channel = Channel::new();
        }
        self.connect(kind);
        // The queue is kept for later even while this device plays for itself.
        self.watch_for_saving();
        self.publish_now();
    }

    fn connect(&self, kind: ControlKind) {
        match kind {
            ControlKind::Full => {
                let local = self.shell.player.local_view();
                let plays = local.plays;
                self.feed(Input::Connect(Event::SignedIn));
                self.feed(Input::Channel(ChannelEvent::Start));
                self.feed(Input::Connect(Event::Launch { local }));
                self.feed(Input::Connect(Event::Plays(plays)));
            }
            ControlKind::SharedQueue => self.refresh_saved_queue(),
            // The server still knows this device from before.
            ControlKind::None => self.announce(false),
        }
    }

    /// The switch "Swiftly Connect" was turned. The music here plays on; another device that is
    /// mirrored is let go, not stopped.
    fn switched(&self, on: bool) {
        {
            let mut live = self.live();
            if !live.started || live.connected == on {
                return;
            }
            live.connected = on;
            if !on {
                live.saved = None;
                live.elsewhere.clear();
                live.shared_failed = false;
                // Ends the look at the server's queue while the sheet is open.
                live.shared_gen += 1;
            }
        }
        if on {
            self.connect(self.control_kind());
        } else {
            self.feed(Input::Connect(Event::SignedOut));
            self.feed(Input::Channel(ChannelEvent::Stop));
            self.announce(false);
        }
        self.shared_poll_changed();
        self.publish_now();
    }

    /// Tells the server whether other devices may control this one.
    fn announce(&self, connected: bool) {
        let Some(source) = self.source() else { return };
        self.spawn(async move {
            let _ = source.connect_capabilities(connected).await;
        });
    }

    fn stop(&self) {
        self.sonos_signed_out();
        let watcher = {
            let mut live = self.live();
            live.started = false;
            live.saved = None;
            live.elsewhere.clear();
            live.shared_failed = false;
            live.shared_gen += 1;
            live.save_gen += 1;
            live.mix_gen += 1;
            live.notice = None;
            live.known.clear();
            live.asked.clear();
            live.save_wake.take()
        };
        if let Some(watcher) = watcher {
            watcher.wake();
        }
        self.feed(Input::Connect(Event::SignedOut));
        self.feed(Input::Channel(ChannelEvent::Stop));
    }

    /// **A screen here starts music.** `true`: another device is chosen, it plays there (and comes back through
    /// [`Command::StartHere`] if that device does not take it). `false`: it plays here.
    fn starts_there(&self, request: &PlayRequest) -> bool {
        let there = {
            let mut live = self.live();
            live.mix_gen += 1;
            let there = matches!(
                live.connect.state(),
                ConnectState::Controlling(_)
                    | ConnectState::Resolving(_)
                    | ConnectState::Handing(_)
            );
            if there {
                for track in &request.tracks {
                    live.known.insert(track.id.clone(), track.clone());
                }
                live.start = Some(request.clone());
            }
            there
        };
        self.feed(Input::Connect(if there {
            Event::Start(start_of(request))
        } else {
            Event::LocalPlay
        }));
        there
    }

    /// "Play next" / "Add to queue" while another device is mirrored: the songs belong to the queue that is shown, the
    /// one over there. `false`: nothing is mirrored, they go into the queue here.
    fn enqueue_there(&self, tracks: &[Track], next: bool) -> bool {
        {
            let mut live = self.live();
            if !matches!(live.connect.state(), ConnectState::Controlling(_)) {
                return false;
            }
            for track in tracks {
                live.known.insert(track.id.clone(), track.clone());
            }
        }
        let ids = tracks.iter().map(|t| t.id.clone()).collect();
        self.feed(Input::Connect(Event::Button(if next {
            RemoteAction::PlayNext(ids)
        } else {
            RemoteAction::PlayLast(ids)
        })));
        true
    }

    // ---- the one door

    fn feed(&self, input: Input) {
        {
            let mut live = self.live();
            live.inbox.push_back(input);
            if live.pumping {
                return;
            }
            live.pumping = true;
        }
        loop {
            let step = {
                let mut live = self.live();
                match live.inbox.pop_front() {
                    None => {
                        // A poll that is due right now (launch, the sheet opened) starts at once,
                        // not after a timer's floor.
                        let wall = self.wall();
                        if live.connect.next_deadline().is_some_and(|d| d <= wall) {
                            live.inbox.push_back(Input::Connect(Event::Tick));
                            continue;
                        }
                        let publish = self.publish(&mut live);
                        live.pumping = false;
                        drop(live);
                        self.finish(publish);
                        return;
                    }
                    Some(Input::Connect(event)) => {
                        let wall = self.wall();
                        Step::Connect(live.connect.handle(event, wall))
                    }
                    Some(Input::Channel(event)) => {
                        let mono = self.mono_now();
                        Step::Channel(live.channel.handle(event, mono))
                    }
                }
            };
            match step {
                Step::Connect(commands) => {
                    for command in commands {
                        self.run(command);
                    }
                }
                Step::Channel(commands) => {
                    for command in commands {
                        self.run_channel(command);
                    }
                }
            }
        }
    }

    fn run_channel(&self, command: ChannelCommand) {
        match command {
            ChannelCommand::Open => {
                let url = self
                    .source()
                    .and_then(|s| s.connect_socket_url(&self.shell.device_id));
                match url {
                    Some(url) => self.shell.socket.open(&url),
                    // No address (signed out meanwhile): treat it as a broken line, the back-off
                    // paces the next try.
                    None => self.feed(Input::Channel(ChannelEvent::Lost)),
                }
            }
            ChannelCommand::Close => self.shell.socket.close(),
            ChannelCommand::Send(text) => self.shell.socket.send(text),
            ChannelCommand::Deliver(order) => {
                let local = self.shell.player.local_view();
                self.feed(Input::Connect(Event::Incoming { order, local }));
            }
        }
    }

    fn spawn(&self, task: impl std::future::Future<Output = ()> + Send + 'static) {
        self.shell.core.inner().host.spawner.spawn(Box::pin(task));
    }

    fn run(&self, command: Command) {
        match command {
            Command::ReportCapabilities => self.announce(true),
            Command::FindOthers => {
                let me = self.clone();
                self.spawn(async move {
                    let all = me.sessions().await;
                    me.feed(Input::Connect(Event::Others(all)));
                });
            }
            Command::Poll => {
                let me = self.clone();
                self.spawn(async move {
                    let event = match me.sessions().await {
                        Some(all) => Event::Polled(all),
                        None => Event::PollFailed { cancelled: false },
                    };
                    me.feed(Input::Connect(event));
                });
            }
            Command::FetchSession { id, after } => {
                let me = self.clone();
                self.spawn(async move {
                    if after > 0.0 {
                        me.shell.sleeper.sleep(after).await;
                    }
                    let found = me
                        .sessions()
                        .await
                        .and_then(|all| all.into_iter().find(|s| s.id == id));
                    me.feed(Input::Connect(Event::Here(me.shell.player.local_view())));
                    me.feed(Input::Connect(Event::FreshSession(found)));
                });
            }
            Command::FetchSessions => {
                let me = self.clone();
                self.spawn(async move {
                    let all = me.sessions().await;
                    me.feed(Input::Connect(Event::FreshSessions(all)));
                });
            }
            Command::Remote {
                session,
                action,
                send,
            } => self.spawn_send(session, action, Some(send)),
            Command::ResolveSongs { ids, purpose } => self.resolve_songs(ids, purpose),
            Command::Player(intent) => self.player_intent(intent),
            Command::StartInstantMix { seed } => self.instant_mix(seed),
            Command::Mirror => self.wanted_tracks(),
            Command::StartHere => {
                let request = self.live().start.take();
                if let Some(request) = request {
                    self.shell.player.play_here(request);
                }
            }
            Command::Hint(hint) => {
                self.live().notice = Some(match hint {
                    Hint::NotResponding(d) => ConnectNotice::NotResponding(d),
                    Hint::PlaysHere(d) => ConnectNotice::PlaysHere(d),
                    Hint::GoneQueueReady(d) => ConnectNotice::GoneQueueReady(d),
                    Hint::QueueNotLoaded(d) => ConnectNotice::QueueNotLoaded(d),
                });
            }
        }
    }

    /// `GET Sessions` as sessions of the machine; `None` if it failed.
    async fn sessions(&self) -> Option<Vec<Session>> {
        let source = self.source()?;
        let raw = source.connect_sessions().await.ok()?;
        let exact_position = self.on_engine();
        let wall = self.wall();
        Some(
            raw.iter()
                .map(|s| Session {
                    exact_position,
                    ..Session::from_jellyfin(s, wall)
                })
                .collect(),
        )
    }

    fn spawn_send(&self, session: String, action: RemoteAction, answer: Option<SendKind>) {
        let Some(source) = self.source() else {
            if let Some(send) = answer {
                self.feed(Input::Connect(Event::Sent { send, ok: false }));
            }
            return;
        };
        let me = self.clone();
        self.spawn(async move {
            let ok = source.connect_send(&action.request(&session)).await.is_ok();
            if let Some(send) = answer {
                me.feed(Input::Connect(Event::Sent { send, ok }));
            }
        });
    }

    fn resolve_songs(&self, ids: Vec<String>, purpose: Purpose) {
        let Some(source) = self.source() else {
            self.feed(Input::Connect(Event::SongsResolved {
                purpose,
                items: None,
            }));
            return;
        };
        let me = self.clone();
        self.spawn(async move {
            let items = match source.tracks_by_ids(&ids).await {
                Ok(mut tracks) if !tracks.is_empty() => {
                    me.shell.core.heart_overlay(&mut tracks);
                    let account = source.account();
                    let items = tracks.iter().map(|t| t.queue_item(&account)).collect();
                    let mut live = me.live();
                    for t in tracks {
                        live.known.insert(t.id.clone(), t);
                    }
                    Some(items)
                }
                _ => None,
            };
            me.feed(Input::Connect(Event::SongsResolved { purpose, items }));
        });
    }

    fn player_intent(&self, intent: Intent) {
        // The metadata of the songs goes to the player first: it draws them.
        let (ids, replace): (Vec<String>, bool) = match &intent {
            Intent::PlayQueue { items, .. } => (items.iter().map(|i| i.id.clone()).collect(), true),
            Intent::PlayNext(items) | Intent::AddToEnd(items) => {
                (items.iter().map(|i| i.id.clone()).collect(), false)
            }
            _ => (Vec::new(), false),
        };
        if !ids.is_empty() {
            let tracks: Vec<Track> = {
                let mut live = self.live();
                live.mix_gen += 1;
                ids.iter()
                    .filter_map(|id| live.known.get(id).cloned())
                    .collect()
            };
            self.shell.player.remember_tracks(&tracks, replace);
        }
        self.shell.player.machine_intent(intent);
    }

    fn instant_mix(&self, seed: QueueItem) {
        let (Some(source), Some(track)) = (self.source(), self.live().known.get(&seed.id).cloned())
        else {
            return;
        };
        let generation = {
            let mut live = self.live();
            live.mix_gen += 1;
            live.mix_gen
        };
        let me = self.clone();
        self.spawn(async move {
            let mut tracks = vec![track.clone()];
            if let Ok(mix) = source.instant_mix(&MixTarget::Track(track), 50).await {
                tracks.extend(mix);
            }
            if me.live().mix_gen != generation {
                return;
            }
            let account = source.account();
            let items: Vec<QueueItem> = tracks.iter().map(|t| t.queue_item(&account)).collect();
            me.shell.player.remember_tracks(&tracks, true);
            me.shell.player.machine_intent(Intent::PlayQueue {
                items,
                start: Some(0),
                shuffle: false,
                album: false,
                start_at: None,
                origin: None,
            });
        });
    }

    /// Titles and covers of the other device's queue: loaded once, then shown.
    fn wanted_tracks(&self) {
        let ids: Vec<String> = {
            let live = self.live();
            let Some(view) = live.connect.remote() else {
                return;
            };
            let (queue, _) = view.queue();
            let mut ids: Vec<String> = queue.to_vec();
            if let Some(song) = view.song() {
                ids.push(song.id.clone());
            }
            let missing: Vec<String> = ids
                .into_iter()
                .filter(|id| !live.known.contains_key(id) && !live.asked.contains(id))
                .take(200)
                .collect();
            missing
        };
        if ids.is_empty() {
            return;
        }
        let Some(source) = self.source() else {
            return;
        };
        // Asked = on its way or answered; a failed lookup is forgotten, so the next look at the
        // mirror tries again instead of leaving the rows blank until sign-out.
        self.live().asked.extend(ids.iter().cloned());
        let me = self.clone();
        self.spawn(async move {
            match source.tracks_by_ids(&ids).await {
                Ok(mut tracks) => {
                    me.shell.core.heart_overlay(&mut tracks);
                    {
                        let mut live = me.live();
                        for t in tracks {
                            live.known.insert(t.id.clone(), t);
                        }
                    }
                    me.publish_now();
                }
                Err(_) => {
                    let mut live = me.live();
                    for id in &ids {
                        live.asked.remove(id);
                    }
                }
            }
        });
    }

    // ---- Navidrome: the saved queue

    fn refresh_saved_queue(&self) {
        let Some(source) = self.source() else {
            return;
        };
        if !source.capabilities().server_queue || !self.switched_on() {
            return;
        }
        let me = self.clone();
        self.spawn(async move {
            me.read_shared(source).await;
            me.publish_now();
        });
    }

    /// Navidrome: reads the saved queue and what the other clients play. A refused queue read means
    /// the server does not answer; `getNowPlaying` is only extra (an old server may lack it).
    async fn read_shared(&self, source: Arc<dyn MusicSource>) {
        let queue = source.server_queue().await;
        let playing = source.now_playing().await;
        let account_user = source.user_name();
        let here_plays = self.shell.player.now().playing;
        let mut live = self.live();
        live.shared_failed = queue.is_err();
        if let Ok(queue) = queue {
            live.saved = queue;
        }
        if let Ok(all) = playing {
            live.elsewhere = all
                .into_iter()
                .filter(|p| p.user.as_deref().is_none_or(|u| u == account_user))
                // This device's own "playing now" report is not another device.
                .filter(|p| !(here_plays && p.client.as_deref() == Some(PROGRAM)))
                .map(|p| ElsewherePlaying {
                    client: p.client.unwrap_or_default(),
                    song: p.track.title,
                    minutes_ago: p.minutes_ago,
                })
                .collect();
        }
    }

    /// Navidrome: while the sheet is open and the app in front, the server is read every
    /// [`SHARED_POLL_SECS`]; the loop ends when either stops or a new generation starts.
    fn shared_poll_changed(&self) {
        if self.control_kind() != ControlKind::SharedQueue {
            return;
        }
        let (run, generation) = {
            let mut live = self.live();
            live.shared_gen += 1;
            (
                live.started && live.sheet_open && live.front,
                live.shared_gen,
            )
        };
        if !run {
            return;
        }
        let me = self.clone();
        self.spawn(async move {
            loop {
                let Some(source) = me.source() else { return };
                me.read_shared(source).await;
                me.publish_now();
                me.shell.sleeper.sleep(SHARED_POLL_SECS).await;
                if me.live().shared_gen != generation {
                    return;
                }
            }
        });
    }

    // ---- Navidrome: saving the queue by itself

    /// Saves the queue when playing stops, when another song starts and every [`SAVE_EVERY_SECS`]
    /// while playing, so another Swiftly Music can take over. A restored or taken-over queue that
    /// only stands there is not saved: it must not replace a newer queue of another device.
    fn watch_for_saving(&self) {
        let Some(source) = self.source() else { return };
        if !source.capabilities().server_queue {
            return;
        }
        let generation = {
            let mut live = self.live();
            live.save_gen += 1;
            live.save_gen
        };
        let me = self.clone();
        self.spawn(async move {
            let player = me.shell.player.clone();
            let mut seen = player.version();
            let now = player.now();
            let (mut playing, mut track) = (now.playing, now.track_id.clone());
            let mut due = playing.then(|| me.mono_now() + SAVE_EVERY_SECS);
            loop {
                let mut changed = Box::pin(player.changed(seen));
                let mut timer = due.map(|d| me.shell.sleeper.sleep((d - me.mono_now()).max(0.05)));
                let woke_by_timer = std::future::poll_fn(|cx| {
                    {
                        let mut live = me.live();
                        if live.save_gen != generation {
                            return Poll::Ready(false);
                        }
                        live.save_wake = Some(cx.waker().clone());
                    }
                    if let Poll::Ready(change) = changed.as_mut().poll(cx) {
                        seen = change.version;
                        return Poll::Ready(false);
                    }
                    if let Some(timer) = timer.as_mut()
                        && timer.as_mut().poll(cx).is_ready()
                    {
                        return Poll::Ready(true);
                    }
                    Poll::Pending
                })
                .await;
                if me.live().save_gen != generation {
                    return;
                }
                let now = player.now();
                let mirrored = me.live().connect.remote().is_some();
                let save;
                if woke_by_timer {
                    save = now.playing;
                    due = now.playing.then(|| me.mono_now() + SAVE_EVERY_SECS);
                } else {
                    // Playing stopped, or another song is on while playing.
                    save = (playing && !now.playing)
                        || (now.playing && now.track_id.is_some() && now.track_id != track);
                    if now.playing != playing {
                        due = now.playing.then(|| me.mono_now() + SAVE_EVERY_SECS);
                    }
                }
                playing = now.playing;
                track = now.track_id.clone();
                if save && !mirrored {
                    me.save_queue();
                }
            }
        });
    }

    // ---- the heart of the mirrored song

    fn toggle_remote_favourite(&self) {
        let Some(source) = self.source() else { return };
        let (id, on) = {
            let live = self.live();
            let Some(song) = live.connect.remote().and_then(|v| v.song()) else {
                return;
            };
            let Some(track) = live.known.get(&song.id) else {
                return;
            };
            (song.id.clone(), !track.favourite)
        };
        // Announces to every screen (this vm's listener included) and asks the server; a refusal
        // announces the old value again.
        self.shell.core.toggle_track_heart(source, &id, on, |_| {});
    }

    /// Any screen changed the heart of a track: the one the mirror holds follows.
    fn heart_elsewhere(&self, id: &str, on: bool) {
        let changed = {
            let mut live = self.live();
            live.known
                .get_mut(id)
                .filter(|t| t.favourite != on)
                .map(|t| t.favourite = on)
                .is_some()
        };
        if changed {
            self.publish_now();
        }
    }

    fn take_over_saved_queue(&self) {
        let Some(source) = self.source() else {
            return;
        };
        let Some(saved) = self.live().saved.clone() else {
            return;
        };
        if saved.tracks.is_empty() {
            return;
        }
        let account = source.account();
        let items: Vec<QueueItem> = saved
            .tracks
            .iter()
            .map(|t| t.queue_item(&account))
            .collect();
        let start = saved
            .current
            .as_deref()
            .and_then(|id| items.iter().position(|i| i.id == id))
            .unwrap_or(0);
        self.shell.player.remember_tracks(&saved.tracks, true);
        self.shell.player.machine_intent(Intent::PlayQueue {
            items,
            start: Some(start),
            shuffle: false,
            album: false,
            start_at: Some(saved.position_ms as f64 / 1000.0),
            origin: None,
        });
        // Continue here, paused: the person decides when the sound starts.
        self.shell.player.machine_intent(Intent::Pause);
        self.live().saved = None;
        self.publish_now();
    }

    fn save_queue(&self) {
        let Some(source) = self.source() else {
            return;
        };
        if !source.capabilities().server_queue {
            return;
        }
        let queue = self.shell.player.queue();
        let ids: Vec<String> = queue.rows.iter().map(|r| r.track_id.clone()).collect();
        let current = queue.current.and_then(|i| ids.get(i).cloned());
        if ids.is_empty() {
            return;
        }
        let position = self.shell.player.local_view().position;
        let (part, ms) = save_arguments(&ids, current.as_deref(), position);
        let wall = self.wall();
        let me = self.clone();
        self.spawn(async move {
            if source
                .save_server_queue(&part, current.as_deref(), u64::try_from(ms).unwrap_or(0))
                .await
                .is_ok()
            {
                me.live().last_backup = Some(wall);
            }
        });
    }

    // ---- parts

    fn publish_now(&self) {
        let publish = {
            let mut live = self.live();
            self.publish(&mut live)
        };
        self.finish(publish);
    }

    /// Rebuilds the parts; returns what rang and the target for the player.
    fn publish(&self, live: &mut Live) -> Publish {
        let control = self.control_kind();
        let this_device = self.shell.core.inner().host.device_name.clone();
        let wall = self.wall();
        let mono = self.mono_now();

        // output
        let state = match live.connect.state() {
            ConnectState::Idle => OutputState::ThisDevice,
            ConnectState::Resolving(_) | ConnectState::Handing(_) => OutputState::Switching {
                name: live.connect.switching_to().unwrap_or_default().to_owned(),
            },
            ConnectState::Controlling(h) => OutputState::Remote {
                session: h.view.session_id.clone(),
                name: h.view.device_name.clone(),
                kind: h.view.kind,
            },
            ConnectState::TakeBack(_) => OutputState::TakingBack {
                name: live
                    .connect
                    .remote()
                    .map(|v| v.device_name.clone())
                    .unwrap_or_default(),
            },
        };
        let sonos_output = live.sonos.output();
        let target = match live.connect.remote() {
            Some(view) => OutputTarget::Remote {
                session: view.session_id.clone(),
                name: view.device_name.clone(),
            },
            None => OutputTarget::ThisDevice,
        };
        let state = match &sonos_output {
            Some((id, name, speakers)) => OutputState::Sonos {
                session: format!("{}{id}", sonos::SESSION_PREFIX),
                name: name.clone(),
                speakers: *speakers,
            },
            None => state,
        };
        let active = match &state {
            OutputState::Remote { session, .. } => Some(session.clone()),
            _ => None,
        };
        let output = OutputPart {
            state,
            this_device: this_device.clone(),
            control,
            volume: live.sonos.volume(),
        };

        // devices
        let mut rows = vec![DeviceRow {
            session: String::new(),
            label: this_device,
            role: DeviceRole::ThisDevice,
            kind: DeviceKind::Unknown,
            active: active.is_none() && sonos_output.is_none(),
            playing: false,
            song: None,
            artist: None,
            cover: None,
        }];
        for s in live.connect.devices() {
            let song = s.song.as_ref();
            let known = song.and_then(|song| live.known.get(&song.id));
            let image = known
                .and_then(|t| t.image.as_ref())
                .or_else(|| song.and_then(|song| song.image.as_ref()));
            rows.push(DeviceRow {
                session: s.id.clone(),
                label: s.label(),
                role: if s.program.as_deref() == Some(PROGRAM) {
                    DeviceRole::SwiftlyMusic
                } else {
                    DeviceRole::Other
                },
                kind: s.kind(),
                active: active.as_deref() == Some(s.id.as_str()),
                playing: s.playing(),
                song: song_title(s),
                artist: song
                    .and_then(|song| song.artist.clone())
                    .or_else(|| known.and_then(|t| t.artist.clone())),
                cover: image.and_then(|image| self.source().map(|src| ImageUrls::of(&*src, image))),
            });
        }
        for row in live.sonos.rows() {
            rows.push(DeviceRow {
                session: row.session,
                label: row.label,
                role: DeviceRole::Sonos,
                kind: DeviceKind::Unknown,
                active: row.active,
                playing: row.playing,
                song: None,
                artist: None,
                cover: None,
            });
        }
        let saved_queue = live.saved.as_ref().and_then(|q| {
            let items: Vec<QueueItem> = q
                .tracks
                .iter()
                .map(|t| QueueItem::new(String::new(), t.id.clone()))
                .collect();
            let server = SavedServerQueue::from_server(
                items,
                q.current.as_deref(),
                i64::try_from(q.position_ms).unwrap_or(0),
                q.changed.map(|ms| ms as f64 / 1000.0),
                q.changed_by.clone(),
            );
            let here = self.shell.player.local_view();
            let here_id = here
                .at
                .and_then(|i| here.queue.get(i))
                .map(|s| s.id.clone());
            let worthwhile = offer_worthwhile(
                &server,
                live.last_backup,
                here_id.as_deref().map(|id| (id, here.position)),
                here.plays,
            );
            worthwhile.then(|| SavedQueueOffer {
                song: server
                    .item()
                    .and_then(|i| q.tracks.iter().find(|t| t.id == i.id))
                    .map(|t| t.title.clone())
                    .unwrap_or_default(),
                count: q.tracks.len(),
                position: server.position_secs,
            })
        });
        let unreachable = match control {
            ControlKind::Full => live.connect.watchdog_state() == WatchdogState::Disturbed,
            ControlKind::SharedQueue => live.shared_failed,
            ControlKind::None => false,
        };
        let devices = DevicesPart {
            control,
            devices: rows,
            saved_queue,
            playing_elsewhere: live.elsewhere.clone(),
            unreachable,
        };

        // remote
        let remote = live.connect.remote().map(|view| {
            let queue_ids = view.queue().0;
            let current = view.queue().1;
            let full = view.queue_songs();
            let rows = queue_ids
                .iter()
                .enumerate()
                .map(|(i, id)| {
                    let known = live.known.get(id);
                    let from_full = full.iter().find(|s| s.id == *id);
                    RemoteRow {
                        track_id: id.clone(),
                        title: known
                            .map(|t| t.title.clone())
                            .or_else(|| from_full.map(|s| s.title.clone()))
                            .unwrap_or_default(),
                        artist: known
                            .and_then(|t| t.artist.clone())
                            .or_else(|| from_full.and_then(|s| s.artist.clone())),
                        album: known
                            .and_then(|t| t.album.clone())
                            .or_else(|| from_full.and_then(|s| s.album.clone())),
                        duration: known
                            .and_then(|t| t.duration_secs)
                            .or_else(|| from_full.and_then(|s| s.duration)),
                        cover: known.and_then(|t| t.image.as_ref()).and_then(|image| {
                            self.source().map(|src| ImageUrls::of(src.as_ref(), image))
                        }),
                        place: match current {
                            Some(c) if i == c => RowPlace::Current,
                            Some(c) if i < c => RowPlace::Played,
                            _ => RowPlace::Upcoming,
                        },
                    }
                })
                .collect();
            let song = view.song().map(|s| {
                let known = live.known.get(&s.id);
                // Right after a row tap the core knows only the song's id: the loaded track fills in.
                RemoteSong {
                    track_id: s.id.clone(),
                    title: if s.title.is_empty() {
                        known.map(|t| t.title.clone()).unwrap_or_default()
                    } else {
                        s.title.clone()
                    },
                    artist: s
                        .artist
                        .clone()
                        .or_else(|| known.and_then(|t| t.artist.clone())),
                    album: s
                        .album
                        .clone()
                        .or_else(|| known.and_then(|t| t.album.clone())),
                    duration: s.duration.or_else(|| known.and_then(|t| t.duration_secs)),
                    favourite: known.is_some_and(|t| t.favourite),
                    album_id: known.and_then(|t| t.album_id.clone()),
                    artists: known.map(|t| t.artist_links()).unwrap_or_default(),
                    cover: known.and_then(|t| t.image.as_ref()).and_then(|image| {
                        self.source().map(|src| ImageUrls::of(src.as_ref(), image))
                    }),
                }
            });
            let volume = live
                .connect
                .devices()
                .iter()
                .find(|d| d.id == view.session_id)
                .and_then(|d| d.volume)
                .map(|v| v.clamp(0, 100) as f64 / 100.0);
            Arc::new(RemotePart {
                session: view.session_id.clone(),
                device: view.device_name.clone(),
                kind: view.kind,
                phase: match view.phase() {
                    Phase::Playing => RemotePhase::Playing,
                    Phase::Paused => RemotePhase::Paused,
                    Phase::Stopped { .. } => RemotePhase::Stopped,
                },
                song,
                anchor: PositionAnchor {
                    pos: view.position(wall),
                    rate: if view.plays() { 1.0 } else { 0.0 },
                    mono_at: mono,
                },
                queue: rows,
                current,
                repeat: view.repeat(),
                shuffle: view.shuffled(),
                volume,
            })
        });

        // Another device that plays on along the same line is not a change.
        let remote = remote.map(|mut part: Arc<RemotePart>| {
            if let Some(old) = live.remote.as_ref()
                && old.session == part.session
            {
                let anchor = old.anchor.or_same_line(part.anchor);
                Arc::make_mut(&mut part).anchor = anchor;
            }
            part
        });
        let mut rung = Vec::new();
        if *live.devices != devices {
            live.devices = Arc::new(devices);
            rung.push(0);
        }
        if *live.output != output {
            live.output = Arc::new(output);
            rung.push(1);
        }
        if live.remote.as_deref() != remote.as_deref() {
            live.remote = remote;
            rung.push(2);
        }
        if live.notice != live.notice_seen {
            live.notice_seen = live.notice.clone();
            rung.push(3);
        }
        // The lyrics follow the song that is shown: over there, once its track is loaded.
        let mirror = live.remote.as_ref().map(|part| {
            let track = part.song.as_ref().and_then(|s| live.known.get(&s.track_id));
            crate::player::Mirror {
                track: track.cloned(),
                anchor: part.anchor,
            }
        });
        let retarget = (live.target != target).then(|| target.clone());
        live.target = target;
        self.arm(live);
        Publish {
            rung,
            retarget,
            mirror,
        }
    }

    fn finish(&self, publish: Publish) {
        if let Some(target) = publish.retarget {
            self.shell.player.set_target(target);
        }
        self.shell.player.set_mirror(publish.mirror);
        if !publish.rung.is_empty() {
            self.shell.bell.bump(&publish.rung);
        }
    }

    // ---- timers

    fn arm(&self, live: &mut Live) {
        let wall = self.wall();
        let mono = self.mono_now();
        let connect = live.connect.next_deadline().map(|d| (d - wall).max(0.0));
        let channel = live.channel.next_deadline().map(|d| (d - mono).max(0.0));
        let wait = match (connect, channel) {
            (Some(a), Some(b)) => a.min(b),
            (Some(a), None) | (None, Some(a)) => a,
            (None, None) => {
                live.armed = None;
                live.timer_gen += 1;
                return;
            }
        };
        // A floor: a deadline that stays due must not spin the host.
        let wait = wait.max(0.05);
        let due = mono + wait;
        if live.armed.is_some_and(|a| (a - due).abs() < 0.001) {
            return;
        }
        live.armed = Some(due);
        live.timer_gen += 1;
        let generation = live.timer_gen;
        let sleep = self.shell.sleeper.sleep(wait);
        let me = self.clone();
        self.spawn(async move {
            sleep.await;
            {
                let mut live = me.live();
                if live.timer_gen != generation {
                    return;
                }
                live.armed = None;
            }
            me.feed(Input::Connect(Event::Tick));
            me.feed(Input::Channel(ChannelEvent::Tick));
        });
    }
}

struct Publish {
    rung: Vec<usize>,
    retarget: Option<OutputTarget>,
    /// The song over there, for the lyrics.
    mirror: Option<crate::player::Mirror>,
}
