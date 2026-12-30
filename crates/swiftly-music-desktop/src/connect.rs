//! "Abspielen auf": the line on which the server tells what other devices do, the song of the device that plays, and the
//! rows of the list. The rules are the core's (`vm::ConnectVm`).

use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::sync::{Arc, Mutex, PoisonError, Weak};

use swiftly_desktop::together_socket::Link;
use swiftly_l10n::{Arg, plural, t_args, tr};
use swiftly_music_vm as vm;
use swiftly_net::TlsOptions;

use crate::net::MusicTransport;

/// The name of the feature, the same in every language.
pub const NAME: &str = "Swiftly Connect";
/// So long nothing says that the list is still searched for, and after this long it counts as empty.
pub const SEARCH_AFTER_MS: f64 = 400.0;
/// See [`SEARCH_AFTER_MS`].
pub const GIVE_UP_MS: f64 = 2_500.0;
/// The list stays this long after the sound has moved, so that one sees where it went.
pub const LANDED_MS: f64 = 450.0;

/// The place of the song of another device in the queue here: it has none.
const THEIRS: u64 = u64::MAX;

type Vm = vm::ConnectVm<MusicTransport>;

/// Where the line finds the view model it reports to.
pub(crate) type Slot = Arc<Mutex<Option<Vm>>>;

// ---- the line ------------------------------------------------------------------------------------------------------

/// What the line has to say.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Said {
    /// A message of the server.
    Text(String),
    /// It broke, or never came about. The core asks for another one when it is time.
    Lost,
}

/// Follows one line until it breaks or `orders` ends. The address carries the sign-in: it is never logged.
pub fn follow(url: &str, orders: &Receiver<String>, say: &dyn Fn(Said)) {
    // Nobody waits for a line that was given up while it was still being opened.
    let given_up = || loop {
        match orders.try_recv() {
            Ok(_) => {}
            Err(TryRecvError::Empty) => return false,
            Err(TryRecvError::Disconnected) => return true,
        }
    };
    let Ok(mut link) = Link::connect(url, &TlsOptions::default()) else {
        if !given_up() {
            say(Said::Lost);
        }
        return;
    };
    loop {
        loop {
            match orders.try_recv() {
                Ok(text) => {
                    if link.send(&text).is_err() {
                        say(Said::Lost);
                        return;
                    }
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    link.close();
                    return;
                }
            }
        }
        match link.read() {
            Ok(Some(text)) => say(Said::Text(text)),
            Ok(None) => {}
            Err(_) => {
                if !given_up() {
                    say(Said::Lost);
                }
                return;
            }
        }
    }
}

/// The socket of the core: every line has a thread of its own, which ends when its sender goes.
pub(crate) struct Socket {
    back: Weak<Mutex<Option<Vm>>>,
    line: Mutex<Option<Sender<String>>>,
}

impl Socket {
    pub(crate) fn new(back: &Slot) -> Self {
        Self {
            back: Arc::downgrade(back),
            line: Mutex::new(None),
        }
    }

    fn put(&self, line: Option<Sender<String>>) {
        *self.line.lock().unwrap_or_else(PoisonError::into_inner) = line;
    }
}

fn report(back: &Weak<Mutex<Option<Vm>>>, said: Said) {
    let vm = back
        .upgrade()
        .and_then(|slot| slot.lock().unwrap_or_else(PoisonError::into_inner).clone());
    match (vm, said) {
        (Some(vm), Said::Text(text)) => vm.socket_message(&text),
        (Some(vm), Said::Lost) => vm.socket_lost(),
        (None, _) => {}
    }
}

impl vm::ConnectSocket for Socket {
    fn open(&self, url: &str) {
        let (orders, line) = mpsc::channel();
        self.put(Some(orders));
        let (url, back) = (url.to_owned(), Weak::clone(&self.back));
        let run = std::thread::Builder::new()
            .name("swiftly-music-connect".to_owned())
            .spawn(move || follow(&url, &line, &|said| report(&back, said)));
        if run.is_err() {
            self.put(None);
            report(&self.back, Said::Lost);
        }
    }

    fn close(&self) {
        self.put(None);
    }

    fn send(&self, text: &str) {
        if let Some(line) = &*self.line.lock().unwrap_or_else(PoisonError::into_inner) {
            // A line that has just ended reports that itself.
            let _ = line.send(text.to_owned());
        }
    }
}

// ---- the song that is heard ----------------------------------------------------------------------------------------

/// The device that has the sound instead of this one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Elsewhere {
    /// Its name.
    pub name: String,
    /// Its glyph.
    pub glyph: &'static str,
    /// It plays a song of its own; else the queue here goes on and only the sound is there.
    pub mirrored: bool,
}

/// What the player shows: the song here, or the one of the device that is controlled.
#[derive(Clone, Debug)]
pub struct Heard {
    /// The song.
    pub now: Arc<vm::NowPart>,
    /// Where it plays, unless here.
    pub elsewhere: Option<Elsewhere>,
}

impl Heard {
    /// Whether the song is another device's own.
    pub fn mirrored(&self) -> bool {
        self.elsewhere.as_ref().is_some_and(|e| e.mirrored)
    }
}

fn glyph_of(kind: vm::DeviceKind) -> &'static str {
    match kind {
        vm::DeviceKind::Phone => "device-mobile",
        vm::DeviceKind::Tablet => "device-tablet",
        vm::DeviceKind::Tv => "television",
        vm::DeviceKind::Computer | vm::DeviceKind::Unknown => "monitor",
    }
}

/// The song the player shows. Of another device's song only what the server tells is known: its album and artists have their pages,
/// but there are no lyrics and no download.
pub fn heard(
    own: Arc<vm::NowPart>,
    remote: Option<&vm::RemotePart>,
    output: &vm::OutputState,
) -> Heard {
    let there = remote.and_then(|r| r.song.as_ref().map(|song| (r, song)));
    let Some((remote, song)) = there else {
        let elsewhere = match output {
            vm::OutputState::Sonos { name, .. } => Some(Elsewhere {
                name: name.clone(),
                glyph: "speaker-high",
                mirrored: false,
            }),
            _ => None,
        };
        return Heard {
            now: own,
            elsewhere,
        };
    };
    let cover = song.cover.clone();
    let tint_key = cover.as_ref().and_then(|c| {
        [&c.px300, &c.px600, &c.px120]
            .into_iter()
            .find_map(Clone::clone)
    });
    let now = vm::NowPart {
        entry: Some(THEIRS),
        track_id: Some(song.track_id.clone()),
        album_id: song.album_id.clone(),
        artist_id: song.artists.first().and_then(|a| a.id.clone()),
        title: song.title.clone(),
        artist: song.artist.clone(),
        album: song.album.clone(),
        cover,
        tint_key,
        tint: None,
        duration: song.duration,
        anchor: remote.anchor,
        playing: remote.phase == vm::RemotePhase::Playing,
        loading_visible: false,
        favourite: song.favourite,
        repeat: remote.repeat,
        shuffle: remote.shuffle,
        step: None,
        artists: song.artists.clone(),
        error: None,
        notice: None,
        download: None,
        quality: None,
        context: None,
        ..(*own).clone()
    };
    Heard {
        now: Arc::new(now),
        elsewhere: Some(Elsewhere {
            name: remote.device.clone(),
            glyph: glyph_of(remote.kind),
            mirrored: true,
        }),
    }
}

/// Where a wish for the player goes while another device plays.
#[derive(Clone, Debug, PartialEq)]
pub enum Way {
    /// To the player here.
    Here,
    /// To the other device.
    There(vm::ConnectIntent),
    /// Nowhere: it is about the queue here, which is not what one hears.
    Nowhere,
}

/// See [`Way`]; `repeat` is how the other device repeats now.
pub fn way(intent: &vm::PlayerIntent, repeat: vm::Repeat) -> Way {
    use vm::PlayerIntent as P;
    use vm::RemoteControl as R;
    let control = match intent {
        P::Play => R::Play,
        P::Pause => R::Pause,
        P::Toggle => R::Toggle,
        P::Next => R::Next,
        P::Previous => R::Previous,
        P::Seek(to) => R::Seek(*to),
        P::SetShuffle(on) => R::SetShuffle(*on),
        P::SetRepeat(repeat) => R::SetRepeat(*repeat),
        P::CycleRepeat => R::SetRepeat(match repeat {
            vm::Repeat::Off => vm::Repeat::All,
            vm::Repeat::All => vm::Repeat::One,
            vm::Repeat::One => vm::Repeat::Off,
        }),
        P::ToggleFavourite => return Way::There(vm::ConnectIntent::ToggleRemoteFavourite),
        // The core follows the song over there with its lyrics, and leads a tapped line to it.
        P::SeekToLyric(_)
        | P::DismissNotice
        | P::DismissUndo
        | P::SetVolume(_)
        | P::SetMuted(_) => return Way::Here,
        _ => return Way::Nowhere,
    };
    Way::There(vm::ConnectIntent::Remote(control))
}

/// What the core has to say about the other devices.
pub fn words(notice: &vm::ConnectNotice) -> String {
    use vm::ConnectNotice as N;
    let name = |device: &String| [Arg::Str(device.clone())];
    match notice {
        N::NotResponding(d) => t_args("„%@“ antwortet nicht.", &name(d)),
        N::PlaysHere(d) => t_args("%@ antwortet nicht. Die Musik spielt hier.", &name(d)),
        N::GoneQueueReady(d) => t_args("%@ ist weg. Die Musik wartet hier.", &name(d)),
        N::QueueNotLoaded(d) => t_args("Die Warteschlange von %@ ging nicht auf.", &name(d)),
        N::TakenOver(d) => t_args(
            "Auf %@ läuft jetzt etwas anderes. Deine Musik wartet hier.",
            &name(d),
        ),
        N::ServerNotReachable(d) => t_args("%@ kommt nicht an deinen Server.", &name(d)),
        N::NothingToPlay(d) => t_args("Spiel zuerst etwas, dann geht es auf %@ weiter.", &name(d)),
        N::SonosNotPossible(d) => t_args("Mit dieser Anmeldung geht %@ nicht.", &name(d)),
    }
}

// ---- the list ------------------------------------------------------------------------------------------------------

/// What a row of the list does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Act {
    /// It only says something.
    Nothing,
    /// The sound is there already: the list closes.
    Close,
    /// The music comes back to this computer.
    Here,
    /// The music goes on over there.
    On(String),
    /// The queue another device left on the server goes on here.
    TakeOver,
    /// The devices are looked for once more.
    Again,
}

/// A row of the list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    /// Tells it from the others.
    pub key: String,
    /// The device, or what there is to say.
    pub label: String,
    /// What it is, or what it plays.
    pub detail: Option<String>,
    /// Its glyph.
    pub glyph: Option<&'static str>,
    /// The sound is there.
    pub active: bool,
    /// The sound is on its way there.
    pub busy: bool,
    /// What a click does.
    pub act: Act,
}

/// How far the look for other devices is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    /// There is a network.
    pub online: bool,
    /// The server has answered since the list was opened.
    pub answered: bool,
    /// So long the list is open.
    pub open_ms: f64,
    /// Swiftly Connect is switched on; without it the list is this computer and the speakers in the house.
    pub connect: bool,
}

/// Whether the sound is on its way from one device to another.
pub fn moving(state: &vm::OutputState) -> bool {
    matches!(
        state,
        vm::OutputState::Switching { .. } | vm::OutputState::TakingBack { .. }
    )
}

fn saying(key: &str, label: &str) -> Row {
    Row {
        key: key.to_owned(),
        label: label.to_owned(),
        detail: None,
        glyph: None,
        active: false,
        busy: false,
        act: Act::Nothing,
    }
}

fn plays(song: Option<&str>) -> String {
    song.map_or_else(
        || tr("Spielt gerade").to_owned(),
        |song| t_args("Spielt gerade · %@", &[Arg::Str(song.to_owned())]),
    )
}

fn device(row: &vm::DeviceRow, output: &vm::OutputState) -> Row {
    let busy = matches!(output, vm::OutputState::Switching { name } if *name == row.label);
    let detail = match row.role {
        vm::DeviceRole::SwiftlyMusic => Some(crate::PRODUCT_NAME.to_owned()),
        vm::DeviceRole::Sonos => Some("Sonos".to_owned()),
        // Another music app or a browser stands without a kind.
        _ => (row.playing && !busy).then(|| plays(row.song.as_deref())),
    };
    let glyph = match (row.role, row.kind) {
        (vm::DeviceRole::Sonos, _) => "speaker-high",
        (vm::DeviceRole::SwiftlyMusic, vm::DeviceKind::Computer | vm::DeviceKind::Unknown) => {
            "laptop"
        }
        (_, kind) => glyph_of(kind),
    };
    Row {
        key: row.session.clone(),
        label: row.label.clone(),
        detail,
        glyph: Some(glyph),
        active: row.active && !busy,
        busy,
        act: if row.active {
            Act::Close
        } else {
            Act::On(row.session.clone())
        },
    }
}

/// The rows of the list: this computer first, then the others, then what there is to say about the look for them.
pub fn rows(devices: &vm::DevicesPart, output: &vm::OutputPart, look: Look) -> Vec<Row> {
    let is_other = |r: &&vm::DeviceRow| r.role != vm::DeviceRole::ThisDevice;
    let sonos = |r: &&vm::DeviceRow| r.role == vm::DeviceRole::Sonos;
    let others = devices.devices.iter().filter(is_other).count();
    let back = matches!(output.state, vm::OutputState::TakingBack { .. });
    let active = devices
        .devices
        .iter()
        .find(|r| r.role == vm::DeviceRole::ThisDevice)
        .map_or(output.state == vm::OutputState::ThisDevice, |r| r.active);
    let mut out = vec![Row {
        key: "this".to_owned(),
        label: tr("Dieser Computer").to_owned(),
        detail: None,
        glyph: Some("laptop"),
        active: active && !back,
        busy: back,
        // While no other device is listed there is nothing to take back.
        act: if active || others == 0 {
            Act::Close
        } else {
            Act::Here
        },
    }];
    let speakers: Vec<Row> = devices
        .devices
        .iter()
        .filter(sonos)
        .map(|r| device(r, &output.state))
        .collect();
    if !look.connect {
        out.extend(speakers);
        return out;
    }
    let again = || Row {
        act: Act::Again,
        ..saying("again", tr("Erneut versuchen"))
    };
    if !look.online {
        out.extend([saying("offline", tr("Du bist offline.")), again()]);
        return out;
    }
    if devices.unreachable {
        out.extend([
            saying("unreachable", tr("Der Server antwortet nicht.")),
            again(),
        ]);
        return out;
    }
    let silent = speakers.is_empty();
    match devices.control {
        vm::ControlKind::SharedQueue => {
            out.extend(devices.playing_elsewhere.iter().enumerate().map(|(i, e)| {
                let label = if e.client.is_empty() {
                    tr("Ein anderes Gerät")
                } else {
                    e.client.as_str()
                };
                Row {
                    detail: Some(plays(Some(&e.song))),
                    glyph: Some("monitor"),
                    ..saying(&format!("elsewhere-{i}"), label)
                }
            }));
            out.extend(devices.saved_queue.iter().map(|offer| {
                let count = i64::try_from(offer.count).unwrap_or(i64::MAX);
                Row {
                    detail: Some(format!(
                        "{} · {}",
                        offer.song,
                        plural("%lld Lieder", count, &[])
                    )),
                    glyph: Some("list-music"),
                    act: Act::TakeOver,
                    ..saying("saved", tr("Hier weiterhören"))
                }
            }));
            out.extend(speakers);
            if silent {
                let text = tr("Navidrome gibt nur die Warteschlange weiter.");
                out.push(saying("shared", text));
            }
        }
        vm::ControlKind::Full if others > 0 => {
            out.extend(speakers);
            out.extend(
                devices
                    .devices
                    .iter()
                    .filter(is_other)
                    .filter(|r| !sonos(r))
                    .map(|r| device(r, &output.state)),
            );
        }
        vm::ControlKind::Full if !look.answered && look.open_ms < GIVE_UP_MS => {
            if look.open_ms >= SEARCH_AFTER_MS {
                out.push(saying("searching", tr("Sucht weitere Geräte …")));
            }
        }
        vm::ControlKind::Full | vm::ControlKind::None => {
            out.extend(speakers);
            if silent {
                out.push(saying("none", tr("Keine anderen Geräte gefunden.")));
            }
        }
    }
    out
}
