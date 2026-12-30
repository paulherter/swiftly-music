//! Sonos speakers in "Abspielen auf": finds them in the network and tells the core, which does the rest. On Apple Bonjour
//! finds them (`SonosDiscovery.swift`); here the question every Sonos speaker answers as well (SSDP), which needs no
//! service of the system. The volume of the player is theirs while they play.

use std::cell::Cell;
use std::collections::HashMap;
use std::net::{Ipv4Addr, SocketAddr, UdpSocket};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use swiftly_music::sonos::topology;
use swiftly_music_vm as vm;
use swiftly_net::Url;

use crate::net::MusicTransport;
use crate::wire::Session;

/// Where all devices listen that answer such a question.
const EVERYBODY: (Ipv4Addr, u16) = (Ipv4Addr::new(239, 255, 255, 250), 1900);
/// Asked twice: a single packet gets lost easily.
const ASKED: u32 = 2;
/// The speakers spread their answers over the second that `MX` names.
const PATIENCE: Duration = Duration::from_millis(1_800);
/// So many looks in a row without an answer, and a speaker is gone.
const MISSED: u8 = 2;
/// How loud it gets again when nobody knows how loud it was.
const LOUD: i32 = 20;

const QUESTION: &str = "M-SEARCH * HTTP/1.1\r\n\
    HOST: 239.255.255.250:1900\r\n\
    MAN: \"ssdp:discover\"\r\n\
    MX: 1\r\n\
    ST: urn:schemas-upnp-org:device:ZonePlayer:1\r\n\r\n";

/// The address of the speaker that sent `answer` from `from`; `None` for anything that is not a Sonos speaker speaking
/// for itself.
pub fn speaker(answer: &str, from: Ipv4Addr) -> Option<Url> {
    let field = |name: &str| {
        answer.lines().find_map(|line| {
            let (key, value) = line.split_once(':')?;
            key.trim().eq_ignore_ascii_case(name).then(|| value.trim())
        })
    };
    if !field("ST")?.contains(":ZonePlayer:") {
        return None;
    }
    let base = topology::base_of(field("LOCATION")?)?;
    let own = base.scheme() == "http" && base.host_str() == Some(from.to_string().as_str());
    own.then_some(base)
}

/// Counts a look: who of `known` did not answer often enough is gone and returned.
pub fn missing(known: &mut HashMap<Url, u8>, answered: &[Url]) -> Vec<Url> {
    for url in answered {
        known.insert(url.clone(), 0);
    }
    let mut gone = Vec::new();
    known.retain(|url, missed| {
        if !answered.contains(url) {
            *missed += 1;
        }
        let stays = *missed < MISSED;
        if !stays {
            gone.push(url.clone());
        }
        stays
    });
    gone
}

/// The speakers that were found, and one look for them at a time.
#[derive(Default)]
pub(crate) struct Speakers {
    known: Arc<Mutex<HashMap<Url, u8>>>,
    /// The volume before the loudspeaker button took it to nothing.
    before: Cell<Option<i32>>,
}

impl Speakers {
    /// Looks for speakers, on a thread of its own. A test or a proof never finds the ones of the house.
    pub(crate) fn look(&self, connect: &vm::ConnectVm<MusicTransport>) {
        if swiftly_desktop::own_dir::is_required() {
            return;
        }
        let (known, connect) = (Arc::clone(&self.known), connect.clone());
        // Without a thread there is no look: the list shows the other devices.
        let _ = std::thread::Builder::new()
            .name("swiftly-music-speakers".to_owned())
            .spawn(move || {
                let mut answered = Vec::new();
                let looked = ask(&mut |url| {
                    if !answered.contains(&url) {
                        connect.sonos_found(host(&url), port(&url), "");
                        answered.push(url);
                    }
                });
                // Without a network nobody can answer: that says nothing about the speakers.
                if looked.is_ok() {
                    let mut known = known.lock().unwrap_or_else(PoisonError::into_inner);
                    for url in missing(&mut known, &answered) {
                        connect.sonos_lost(host(&url), port(&url));
                    }
                }
            });
    }
}

fn host(url: &Url) -> &str {
    url.host_str().unwrap_or_default()
}

fn port(url: &Url) -> u16 {
    url.port_or_known_default().unwrap_or_default()
}

/// Asks everybody in the network and hands on each speaker that answers in time.
fn ask(found: &mut dyn FnMut(Url)) -> std::io::Result<()> {
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))?;
    for _ in 0..ASKED {
        socket.send_to(QUESTION.as_bytes(), EVERYBODY)?;
    }
    let end = Instant::now() + PATIENCE;
    let mut bytes = [0_u8; 2048];
    loop {
        let left = end.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Ok(());
        }
        socket.set_read_timeout(Some(left))?;
        // Time is up, or a device refused the question: the clock above ends the look either way.
        let Ok((length, SocketAddr::V4(from))) = socket.recv_from(&mut bytes) else {
            continue;
        };
        let answer = String::from_utf8_lossy(&bytes[..length]);
        if let Some(url) = speaker(&answer, *from.ip()) {
            found(url);
        }
    }
}

impl Session {
    /// Whether a Sonos group plays: the player's volume is its volume then.
    fn on_sonos(&self) -> bool {
        let output = self.connect.output();
        matches!(output.state, vm::OutputState::Sonos { .. })
    }

    /// The volume of what one hears.
    pub(crate) fn volume(&self) -> vm::VolumePart {
        match self.connect.output().volume {
            Some(there) if self.on_sonos() => vm::VolumePart {
                volume: f64::from(there) / 100.0,
                muted: there == 0,
            },
            _ => self.player.volume(),
        }
    }

    /// The slider: `share` of the full volume.
    pub(crate) fn set_volume(&self, share: f64) {
        if self.on_sonos() {
            let wanted = (share * 100.0).round() as i32;
            // Every step is a call to the speaker: only a new one is sent.
            if self.connect.output().volume != Some(wanted) {
                self.connect.send(vm::ConnectIntent::SonosVolume(wanted));
            }
            return;
        }
        if self.player.volume().muted {
            self.player.send(vm::PlayerIntent::SetMuted(false));
        }
        self.player.send(vm::PlayerIntent::SetVolume(share));
    }

    /// The loudspeaker: silent, and as loud as before.
    pub(crate) fn toggle_mute(&self) {
        if self.on_sonos() {
            let now = self.connect.output().volume.unwrap_or(0);
            let next = if now > 0 {
                self.speakers.before.set(Some(now));
                0
            } else {
                self.speakers.before.take().unwrap_or(LOUD)
            };
            self.connect.send(vm::ConnectIntent::SonosVolume(next));
            return;
        }
        let muted = self.player.volume().muted;
        self.player.send(vm::PlayerIntent::SetMuted(!muted));
    }
}
