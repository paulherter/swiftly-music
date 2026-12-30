//! **Sonos in `ConnectVm`.** The speakers the host finds (Bonjour `_sonos._tcp` on Apple) are
//! reported with [`ConnectVm::sonos_found`] and [`ConnectVm::sonos_lost`]; the core reads the
//! groups from any of them and lists **one device per group** in the device list
//! (`DeviceRole::Sonos`, session `sonos:<coordinator id>`).
//!
//! **A Sonos group is an audio engine.** `PlayOn` on such a row hands the running queue to the group
//! (`swiftly_music::sonos::Control`: the window of 200 songs lies in the Sonos queue, the speaker
//! plays it through by itself) and swaps the player's engine for a [`SonosEngine`]: the player machine
//! stays the owner of queue, shuffle, repeat, reports and the buttons, and its eight engine calls go
//! to the coordinator. What the speaker does comes back as `AudioEvent`s from the poll loop (1 s in
//! front, 5 s behind). Everything goes through one job queue, one call at a time.
//!
//! **Ending.** `PlayHere` pauses the speaker and takes queue and position back to the phone, paused
//! if the speaker was paused. If the speaker does not answer 3 times, or plays something else twice
//! in a row (somebody took over in the Sonos app), the session ends the same way with a
//! [`ConnectNotice`].

use std::collections::{BTreeMap, VecDeque};
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Weak};

use swiftly_music::sonos::control::{Control, Event as SonosEvent, Loss, Notice, Take, Track};
use swiftly_music::sonos::rules::{SongInfo, Transport, Verdict, didl, window_range};
use swiftly_music::sonos::topology::{Group, SpeakerFound, name_order, speakers};
use swiftly_music::sonos::volume::{clamp, stepped};
use swiftly_music::sonos::watch::{TOPOLOGY_EVERY, poll_every};
use swiftly_music::sonos::{SonosClient, drive};
use swiftly_net::{ErrorKind, HttpRequest, HttpResponse, HttpTransport, Url};
use swiftly_queue::player::Intent;
use swiftly_queue::queue::EntryId;

use super::{ConnectNotice, ConnectVm, Shell};
use crate::player::{AudioEngine, AudioEvent, OutputTarget, SonosView};

/// The prefix of a Sonos row's session id.
pub const SESSION_PREFIX: &str = "sonos:";

/// One line to the speakers that does not name the transport type: the shared transport of the
/// core in the app, a fake household in a test.
pub(crate) trait SonosLine: Send + Sync {
    fn send(
        &self,
        request: HttpRequest,
    ) -> Pin<Box<dyn Future<Output = Result<HttpResponse, ErrorKind>> + Send>>;
}

struct Line<S>(Arc<S>);

impl<S: HttpTransport + 'static> SonosLine for Line<S> {
    fn send(
        &self,
        request: HttpRequest,
    ) -> Pin<Box<dyn Future<Output = Result<HttpResponse, ErrorKind>> + Send>> {
        let transport = Arc::clone(&self.0);
        Box::pin(async move { transport.send(request).await })
    }
}

/// [`SonosLine`] as an [`HttpTransport`], for the calls of the Sonos module.
pub(crate) struct DynLine(Arc<dyn SonosLine>);

impl HttpTransport for DynLine {
    fn send(
        &self,
        request: HttpRequest,
    ) -> impl Future<Output = Result<HttpResponse, ErrorKind>> + Send {
        self.0.send(request)
    }
}

pub(super) fn line_of<S: HttpTransport + 'static>(transport: Arc<S>) -> Arc<DynLine> {
    Arc::new(DynLine(Arc::new(Line(transport))))
}

/// A step of work on the speaker; one at a time, in the order they came.
enum Job {
    /// Hand the queue to the group: seconds into the running song, and whether it plays.
    Take {
        position: f64,
        play: bool,
    },
    /// The machine loads a song: go to it.
    Load {
        position: f64,
    },
    Play,
    Pause,
    Stop,
    Seek(f64),
    Poll,
    /// Match what comes after the running song to our queue.
    Follow,
    /// Groups and volume.
    Refresh,
    /// Pause the speaker and take the music back here; then maybe tap another device.
    Back {
        then: Option<String>,
    },
}

struct Active {
    group: Group,
    /// Away while a job runs.
    control: Option<Control>,
    /// The engine that played before; it comes back at the end.
    local: Arc<dyn AudioEngine>,
    /// The entry the speaker runs.
    at: Option<EntryId>,
    /// What the machine was last told: plays or not.
    shown: Option<bool>,
    /// The last position seen over there.
    position: f64,
}

/// The Sonos part of [`super::Live`].
pub(super) struct SonosLive {
    line: Arc<DynLine>,
    bases: BTreeMap<String, Url>,
    groups: Vec<Group>,
    active: Option<Active>,
    jobs: VecDeque<Job>,
    driving: bool,
    epoch: u64,
    topo_gen: u64,
    volume: Option<i32>,
}

impl SonosLive {
    pub(super) fn new(line: Arc<DynLine>) -> Self {
        Self {
            line,
            bases: BTreeMap::new(),
            groups: Vec::new(),
            active: None,
            jobs: VecDeque::new(),
            driving: false,
            epoch: 0,
            topo_gen: 0,
            volume: None,
        }
    }

    /// The row of the device list, and which group (by coordinator) is the output.
    pub(super) fn rows(&self) -> Vec<SonosRow> {
        self.groups
            .iter()
            .map(|g| SonosRow {
                session: format!("{SESSION_PREFIX}{}", g.coordinator.id),
                label: g.name(),
                active: self
                    .active
                    .as_ref()
                    .is_some_and(|a| a.group.coordinator.id == g.coordinator.id),
                playing: self.active.as_ref().is_some_and(|a| {
                    a.group.coordinator.id == g.coordinator.id && a.shown == Some(true)
                }),
            })
            .collect()
    }

    /// The group that is the output: its coordinator id, name and speaker count.
    pub(super) fn output(&self) -> Option<(String, String, usize)> {
        self.active.as_ref().map(|a| {
            (
                a.group.coordinator.id.clone(),
                a.group.name(),
                a.group.members.len(),
            )
        })
    }

    /// The group volume, 0 to 100, while Sonos is the output.
    pub(super) fn volume(&self) -> Option<i32> {
        self.active.as_ref().and(self.volume)
    }

    pub(super) fn is_active(&self) -> bool {
        self.active.is_some()
    }
}

/// One group in the list.
pub(super) struct SonosRow {
    pub session: String,
    pub label: String,
    pub active: bool,
    pub playing: bool,
}

/// The engine of the player while a Sonos group is the output: every call becomes a job.
pub(super) struct SonosEngine<T: swiftly_net::HttpTransport + 'static> {
    shell: Weak<Shell<T>>,
}

impl<T: HttpTransport + 'static> SonosEngine<T> {
    fn job(&self, job: Job) {
        if let Some(shell) = self.shell.upgrade() {
            ConnectVm { shell }.sonos_push(job);
        }
    }
}

impl<T: HttpTransport + 'static> AudioEngine for SonosEngine<T> {
    fn load(&self, _url: &str, start_s: f64, _gain: f32) {
        // The phone's address is of no use here: the speaker gets its own, from the queue.
        self.job(Job::Load { position: start_s });
    }
    fn preload_next(&self, _url: &str, _gain: f32) {
        self.job(Job::Follow);
    }
    fn clear_preload(&self) {
        self.job(Job::Follow);
    }
    fn play(&self) {
        self.job(Job::Play);
    }
    fn pause(&self) {
        self.job(Job::Pause);
    }
    fn seek(&self, seconds: f64) {
        self.job(Job::Seek(seconds));
    }
    fn set_gain(&self, _gain: f32) {}
    fn stop(&self) {
        self.job(Job::Stop);
    }
}

fn base_url(host: &str, port: u16) -> Option<Url> {
    let host = if host.contains(':') && !host.starts_with('[') {
        format!("[{host}]")
    } else {
        host.to_owned()
    };
    Url::parse(&format!("http://{host}:{port}")).ok()
}

impl<T: HttpTransport + 'static> ConnectVm<T> {
    // ---- what the host reports

    /// **A speaker was found** (Bonjour `_sonos._tcp`): its address. The core asks it for the
    /// groups at once. `name` is only for the host's own log; the room names come from Sonos.
    pub fn sonos_found(&self, host: &str, port: u16, name: &str) {
        let _ = name;
        let Some(base) = base_url(host, port) else {
            return;
        };
        let new = {
            let mut live = self.live();
            live.sonos.bases.insert(base.to_string(), base).is_none()
        };
        if new {
            self.sonos_push(Job::Refresh);
        }
    }

    /// **A speaker went away.** Its group stays in the list until the next look at the household
    /// no longer has it; a session on it ends after three calls that stay unanswered.
    pub fn sonos_lost(&self, host: &str, port: u16) {
        let Some(base) = base_url(host, port) else {
            return;
        };
        {
            let mut live = self.live();
            live.sonos.bases.remove(&base.to_string());
            if live.sonos.bases.is_empty() && !live.sonos.is_active() {
                live.sonos.groups.clear();
            }
        }
        self.publish_now();
    }

    /// Swaps the line to the speakers (a test brings its fake household).
    pub fn use_sonos_line<S: HttpTransport + 'static>(&self, transport: Arc<S>) {
        self.live().sonos.line = line_of(transport);
    }

    // ---- intents

    /// `PlayOn` on a Sonos row. Returns whether it was one.
    pub(super) fn sonos_tap(&self, session: &str) -> bool {
        let Some(id) = session.strip_prefix(SESSION_PREFIX) else {
            return false;
        };
        let (group, other_active) = {
            let live = self.live();
            let group = live
                .sonos
                .groups
                .iter()
                .find(|g| g.coordinator.id == id)
                .cloned();
            let other = live
                .sonos
                .active
                .as_ref()
                .is_some_and(|a| a.group.coordinator.id != id);
            (group, other)
        };
        let Some(group) = group else {
            return true;
        };
        if other_active {
            // From one group to the next: the first lets go, the music comes back here, then the
            // second takes it from there.
            self.sonos_push(Job::Back {
                then: Some(session.to_owned()),
            });
            return true;
        }
        if self.live().sonos.is_active() {
            return true;
        }
        self.sonos_select(group);
        true
    }

    fn sonos_select(&self, group: Group) {
        let name = group.name();
        let view = self.shell.player.sonos_view();
        let Some(source) = view.source.clone() else {
            return;
        };
        let first = view
            .at
            .and_then(|i| view.entries.get(i))
            .and_then(|(_, _, t)| t.clone());
        let Some(first) = first else {
            self.live().notice = Some(ConnectNotice::NothingToPlay(name));
            self.publish_now();
            return;
        };
        if source.sonos_route(&first).is_none() {
            self.live().notice = Some(ConnectNotice::SonosNotPossible(name));
            self.publish_now();
            return;
        }
        let local = self.shell.player.local_view();
        let local_engine = self.shell.player.engine();
        let session = format!("{SESSION_PREFIX}{}", group.coordinator.id);
        {
            let mut live = self.live();
            live.sonos.epoch += 1;
            live.sonos.volume = None;
            live.sonos.jobs.clear();
            live.sonos.active = Some(Active {
                group: group.clone(),
                control: Some(Control::new()),
                local: local_engine,
                at: None,
                shown: Some(local.plays),
                position: local.position,
            });
        }
        // Silent here at once, not only when the speaker answers.
        self.shell.player.set_output(
            Arc::new(SonosEngine {
                shell: Arc::downgrade(&self.shell),
            }),
            OutputTarget::Remote {
                session,
                name: group.name(),
            },
        );
        self.sonos_push(Job::Take {
            position: local.position,
            play: local.plays,
        });
        self.sonos_poll_loop();
        self.publish_now();
    }

    /// Another device was tapped while Sonos plays: let go of Sonos first, then tap it.
    pub(super) fn sonos_push_back_then(&self, session: String) {
        self.sonos_push(Job::Back {
            then: Some(session),
        });
    }

    /// `Release` while Sonos is the output: this device lets go, the speaker plays on.
    pub(super) fn sonos_release(&self) -> bool {
        let Some((position, _)) = self
            .live()
            .sonos
            .active
            .as_ref()
            .map(|a| (a.position, a.shown))
        else {
            return false;
        };
        self.sonos_leave(position, false, None);
        true
    }

    /// `PlayHere` while Sonos is the output.
    pub(super) fn sonos_back(&self) -> bool {
        if !self.live().sonos.is_active() {
            return false;
        }
        self.sonos_push(Job::Back { then: None });
        true
    }

    /// Volume of the group, 0 to 100 (a slider).
    pub(super) fn sonos_volume(&self, value: i32) {
        let value = clamp(value);
        let (line, group) = {
            let mut live = self.live();
            let Some(group) = live.sonos.active.as_ref().map(|a| a.group.clone()) else {
                return;
            };
            live.sonos.volume = Some(value);
            (Arc::clone(&live.sonos.line), group)
        };
        self.publish_now();
        self.spawn(async move {
            let client = SonosClient::new(line, group.coordinator.base.clone());
            let _ = if group.members.len() > 1 {
                client.set_group_volume(value).await
            } else {
                client.set_volume(value).await
            };
        });
    }

    /// One step louder (`+1`) or quieter (`-1`): the volume keys.
    pub(super) fn sonos_volume_step(&self, direction: i32) {
        let Some(now) = self.live().sonos.volume() else {
            return;
        };
        self.sonos_volume(stepped(now, direction));
    }

    /// The sheet opened or closed: the groups are read every 2.5 s while it is open.
    pub(super) fn sonos_sheet(&self, open: bool) {
        let generation = {
            let mut live = self.live();
            live.sonos.topo_gen += 1;
            live.sonos.topo_gen
        };
        if !open {
            return;
        }
        let me = self.clone();
        self.spawn(async move {
            loop {
                me.sonos_push(Job::Refresh);
                me.shell.sleeper.sleep(TOPOLOGY_EVERY).await;
                if me.live().sonos.topo_gen != generation {
                    return;
                }
            }
        });
    }

    /// Signed out: the speaker pauses and the session ends.
    pub(super) fn sonos_signed_out(&self) {
        let ended = {
            let mut live = self.live();
            live.sonos.epoch += 1;
            live.sonos.topo_gen += 1;
            live.sonos.jobs.clear();
            live.sonos.groups.clear();
            live.sonos.bases.clear();
            live.sonos.active.take()
        };
        if let Some(active) = ended {
            let line = Arc::clone(&self.live().sonos.line);
            let base = active.group.coordinator.base.clone();
            self.spawn(async move {
                let client = SonosClient::new(line, base);
                let _ = client.call(&swiftly_music::sonos::calls::pause()).await;
            });
            self.shell
                .player
                .set_output(active.local, OutputTarget::ThisDevice);
        }
    }

    // ---- the job queue

    fn sonos_push(&self, job: Job) {
        let start = {
            let mut live = self.live();
            if live.sonos.active.is_none() && !matches!(job, Job::Refresh) {
                return;
            }
            live.sonos.jobs.push_back(job);
            !std::mem::replace(&mut live.sonos.driving, true)
        };
        if start {
            let me = self.clone();
            self.spawn(async move { me.sonos_run().await });
        }
    }

    fn sonos_poll_loop(&self) {
        let generation = self.live().sonos.epoch;
        let me = self.clone();
        self.spawn(async move {
            let mut count = 0u32;
            loop {
                let front = me.live().front;
                me.shell.sleeper.sleep(poll_every(front)).await;
                {
                    let live = me.live();
                    if live.sonos.epoch != generation || live.sonos.active.is_none() {
                        return;
                    }
                }
                count += 1;
                me.sonos_push(Job::Poll);
                if count.is_multiple_of(5) {
                    me.sonos_push(Job::Refresh);
                }
            }
        });
    }

    async fn sonos_run(&self) {
        loop {
            let step = {
                let mut live = self.live();
                let line = Arc::clone(&live.sonos.line);
                let next = live.sonos.jobs.pop_front();
                match next {
                    None => {
                        live.sonos.driving = false;
                        return;
                    }
                    Some(Job::Refresh) => Some((Job::Refresh, None, line)),
                    Some(job) => match live.sonos.active.as_mut() {
                        Some(active) => {
                            let control = active.control.take().unwrap_or_default();
                            Some((job, Some(control), line))
                        }
                        None => None,
                    },
                }
            };
            let Some((job, control, line)) = step else {
                continue;
            };
            match (job, control) {
                (Job::Refresh, _) => self.sonos_refresh(&line).await,
                (job, Some(mut control)) => {
                    self.sonos_job(job, &mut control, &line).await;
                    let mut live = self.live();
                    if let Some(active) = live.sonos.active.as_mut() {
                        active.control = Some(control);
                    }
                }
                _ => {}
            }
            self.publish_now();
        }
    }

    async fn sonos_job(&self, job: Job, control: &mut Control, line: &DynLine) {
        let now = self.mono_now();
        match job {
            Job::Play => {
                self.sonos_shown(true);
                let n = drive(line, control, SonosEvent::Play { now }, now).await;
                self.sonos_notices(n);
            }
            Job::Pause => {
                self.sonos_shown(false);
                let n = drive(line, control, SonosEvent::Pause, now).await;
                self.sonos_notices(n);
            }
            Job::Stop => {
                self.sonos_shown(false);
                let n = drive(line, control, SonosEvent::Stop, now).await;
                self.sonos_notices(n);
            }
            Job::Seek(s) => {
                let n = drive(line, control, SonosEvent::Seek(s), now).await;
                self.sonos_notices(n);
            }
            Job::Poll => {
                let n = drive(line, control, SonosEvent::Poll { now }, now).await;
                self.sonos_notices(n);
            }
            Job::Follow => {
                if let Some(event) = self.sonos_follow() {
                    let n = drive(line, control, event, now).await;
                    self.sonos_notices(n);
                }
            }
            Job::Take { position, play } => {
                let n = self.sonos_take(line, control, position, play).await;
                self.sonos_notices(n);
            }
            Job::Load { position } => {
                let view = self.shell.player.sonos_view();
                let Some(entry) = view.at.and_then(|i| view.entries.get(i)).map(|e| e.0) else {
                    return;
                };
                let (here, play) = {
                    let live = self.live();
                    live.sonos
                        .active
                        .as_ref()
                        .map_or((None, false), |a| (a.at, a.shown == Some(true)))
                };
                // The speaker already runs it (it went on by itself): nothing to load.
                if here != Some(entry) {
                    let mut n = drive(
                        line,
                        control,
                        SonosEvent::Jump {
                            entry,
                            position,
                            play,
                        },
                        now,
                    )
                    .await;
                    if n.iter().any(|n| matches!(n, Notice::NotInQueue(_))) {
                        n = self.sonos_take(line, control, position, play).await;
                    }
                    self.sonos_notices(n);
                    if let Some(a) = self.live().sonos.active.as_mut() {
                        a.at = Some(entry);
                    }
                }
                let duration = view
                    .at
                    .and_then(|i| view.entries.get(i))
                    .and_then(|e| e.2.as_ref())
                    .and_then(|t| t.duration_secs);
                self.shell
                    .player
                    .engine_event(AudioEvent::Loaded { duration });
            }
            Job::Back { then } => {
                let n = drive(line, control, SonosEvent::HandBack, now).await;
                let (remembered, was_playing) = {
                    let live = self.live();
                    live.sonos
                        .active
                        .as_ref()
                        .map_or((0.0, false), |a| (a.position, a.shown == Some(true)))
                };
                let (position, playing) = n
                    .iter()
                    .find_map(|n| match n {
                        Notice::HandedBack {
                            position,
                            was_playing,
                            ..
                        } => Some((*position, *was_playing)),
                        _ => None,
                    })
                    .unwrap_or((remembered, was_playing));
                self.sonos_leave(position, playing, None);
                if let Some(session) = then {
                    self.send(super::ConnectIntent::PlayOn { session });
                }
            }
            Job::Refresh => {}
        }
    }

    fn sonos_shown(&self, plays: bool) {
        if let Some(a) = self.live().sonos.active.as_mut() {
            a.shown = Some(plays);
        }
    }

    /// The group's tracks for the speaker, from `from` to `to` of the queue, `None` if one has no
    /// address (the signed-in server cannot give one) or no metadata.
    fn sonos_tracks(view: &SonosView, range: std::ops::Range<usize>) -> Option<Vec<Track>> {
        let source = view.source.as_ref()?;
        view.entries[range]
            .iter()
            .map(|(entry, _, track)| {
                let track = track.as_ref()?;
                let route = source.sonos_route(track)?;
                let song = SongInfo {
                    title: track.title.clone(),
                    artist: track.artist.clone(),
                    album: track.album.clone(),
                    duration: track.duration_secs,
                    cover: track.image.as_ref().and_then(|i| source.image_url(i, 600)),
                };
                Some(Track {
                    entry: *entry,
                    didl: didl(&song, &route.address, route.mime.as_deref()),
                    url: route.address,
                })
            })
            .collect()
    }

    async fn sonos_take(
        &self,
        line: &DynLine,
        control: &mut Control,
        position: f64,
        play: bool,
    ) -> Vec<Notice> {
        let view = self.shell.player.sonos_view();
        let coordinator = self
            .live()
            .sonos
            .active
            .as_ref()
            .map(|a| a.group.coordinator.clone());
        let (Some(coordinator), Some(at)) = (coordinator, view.at) else {
            return vec![Notice::Failed(
                swiftly_music::sonos::SonosError::Unreachable,
            )];
        };
        let Some((range, inside)) = window_range(view.entries.len(), at) else {
            return Vec::new();
        };
        let entry = view.entries[at].0;
        let Some(tracks) = Self::sonos_tracks(&view, range) else {
            return vec![Notice::Failed(
                swiftly_music::sonos::SonosError::Unreachable,
            )];
        };
        if let Some(a) = self.live().sonos.active.as_mut() {
            a.at = Some(entry);
        }
        let take = Take::new(coordinator, &tracks, inside, position, play, view.repeat);
        let now = self.mono_now();
        drive(line, control, SonosEvent::Take(take), now).await
    }

    fn sonos_follow(&self) -> Option<SonosEvent> {
        let view = self.shell.player.sonos_view();
        let at = view.at?;
        let current = view.entries.get(at)?.0;
        let (range, inside) = window_range(view.entries.len(), at)?;
        let start = range.start;
        let tracks = Self::sonos_tracks(&view, range)?;
        let upcoming = tracks.get(inside + 1..).unwrap_or(&[]).to_vec();
        let next = view.next.and_then(|id| {
            view.entries
                .iter()
                .position(|e| e.0 == id)
                .and_then(|i| i.checked_sub(start))
                .and_then(|i| tracks.get(i).cloned())
        });
        Some(SonosEvent::Follow {
            current,
            upcoming,
            next,
            repeat: view.repeat,
        })
    }

    /// What the speaker told: the machine hears position and state, and a session that is over
    /// ends.
    fn sonos_notices(&self, notices: Vec<Notice>) {
        let name = self
            .live()
            .sonos
            .active
            .as_ref()
            .map(|a| a.group.name())
            .unwrap_or_default();
        for notice in notices {
            match notice {
                Notice::Polled {
                    status,
                    verdict,
                    entry,
                } => {
                    let plays =
                        matches!(status.state, Transport::Playing | Transport::Transitioning);
                    let (changed, advance) = {
                        let mut live = self.live();
                        let Some(a) = live.sonos.active.as_mut() else {
                            return;
                        };
                        a.position = status.position;
                        let changed = a.shown != Some(plays);
                        a.shown = Some(plays);
                        let advance =
                            verdict == Verdict::Advanced && entry.is_some_and(|e| a.at != Some(e));
                        if let Some(e) = entry {
                            a.at = Some(e);
                        }
                        (changed, advance)
                    };
                    if advance {
                        self.sonos_advanced(entry);
                    }
                    if changed {
                        self.shell.player.engine_event(if plays {
                            AudioEvent::Playing
                        } else {
                            AudioEvent::Paused
                        });
                    }
                    self.shell
                        .player
                        .engine_event(AudioEvent::Position(status.position));
                    if matches!(verdict, Verdict::Same | Verdict::Advanced) {
                        self.sonos_push(Job::Follow);
                    }
                }
                Notice::Failed(_) => {
                    self.live().notice = Some(ConnectNotice::NotResponding(name.clone()));
                }
                Notice::StartFailed => {
                    self.live().notice = Some(ConnectNotice::ServerNotReachable(name.clone()));
                    self.sonos_shown(false);
                    self.shell.player.engine_event(AudioEvent::Paused);
                }
                Notice::CoordinatorChanged(speaker) => {
                    if let Some(a) = self.live().sonos.active.as_mut() {
                        a.group.coordinator = speaker;
                    }
                }
                Notice::Lost(loss) => {
                    let (position, _) = self.sonos_last();
                    let notice = match loss {
                        Loss::Gone => ConnectNotice::GoneQueueReady(name.clone()),
                        Loss::Foreign => ConnectNotice::TakenOver(name.clone()),
                    };
                    self.sonos_leave(position, false, Some(notice));
                    return;
                }
                Notice::TakenOver { .. }
                | Notice::NotInQueue(_)
                | Notice::HandedBack { .. }
                | Notice::NotOurs => {}
            }
        }
    }

    fn sonos_last(&self) -> (f64, bool) {
        self.live()
            .sonos
            .active
            .as_ref()
            .map_or((0.0, false), |a| (a.position, a.shown == Some(true)))
    }

    /// The speaker went on to `entry` by itself: the machine moves along without a sound.
    fn sonos_advanced(&self, entry: Option<EntryId>) {
        let Some(entry) = entry else { return };
        let view = self.shell.player.sonos_view();
        if view.next == Some(entry) {
            self.shell
                .player
                .engine_event(AudioEvent::AdvancedToPreloaded);
        } else if view
            .at
            .and_then(|i| view.entries.get(i))
            .is_none_or(|e| e.0 != entry)
        {
            // Several songs went by (the phone slept): the queue here moves to it. The load that
            // follows finds the speaker there already.
            self.shell.player.machine_intent(Intent::JumpTo(entry));
        }
    }

    /// **The end of a session:** the engine here comes back, queue and position with it, paused
    /// if the speaker was. `notice` tells why, when it was not the person's wish.
    fn sonos_leave(&self, position: f64, playing: bool, notice: Option<ConnectNotice>) {
        let (active, entry) = {
            let mut live = self.live();
            live.sonos.epoch += 1;
            live.sonos.jobs.clear();
            let active = live.sonos.active.take();
            let entry = active.as_ref().and_then(|a| a.at);
            if let Some(n) = notice {
                live.notice = Some(n);
            }
            (active, entry)
        };
        let Some(active) = active else { return };
        self.shell
            .player
            .set_output(active.local, OutputTarget::ThisDevice);
        // The queue stays the very same one: its shuffle, what it was started from, which songs came by themselves.
        self.shell.player.machine_intent(Intent::GoOnHere {
            entry,
            at: position,
            play: playing,
        });
    }

    // ---- groups and volume

    async fn sonos_refresh(&self, line: &Arc<DynLine>) {
        let (bases, coordinator) = {
            let live = self.live();
            let mut bases: Vec<Url> = live.sonos.bases.values().cloned().collect();
            let coordinator = live
                .sonos
                .active
                .as_ref()
                .map(|a| a.group.coordinator.base.clone());
            if let Some(c) = &coordinator {
                bases.insert(0, c.clone());
            }
            (bases, coordinator)
        };
        for base in bases {
            let client = SonosClient::new(Arc::clone(line), base);
            let Ok(mut groups) = client.groups().await else {
                continue;
            };
            if groups.is_empty() {
                continue;
            }
            groups.sort_by(|a, b| name_order(&a.name(), &b.name()));
            let found: Vec<SpeakerFound> = speakers(&groups)
                .into_iter()
                .map(|s| SpeakerFound { base: s.base })
                .collect();
            {
                let mut live = self.live();
                for f in found {
                    live.sonos.bases.insert(f.base.to_string(), f.base);
                }
                if let Some(a) = live.sonos.active.as_mut()
                    && let Some(g) = groups
                        .iter()
                        .find(|g| g.coordinator.id == a.group.coordinator.id)
                {
                    a.group = g.clone();
                }
                live.sonos.groups = groups;
            }
            break;
        }
        // The volume of the group that plays.
        let group = self.live().sonos.active.as_ref().map(|a| a.group.clone());
        if let (Some(group), Some(_)) = (group, coordinator) {
            let client = SonosClient::new(Arc::clone(line), group.coordinator.base.clone());
            let value = if group.members.len() > 1 {
                client.group_volume().await
            } else {
                client.volume().await
            };
            if let Ok(value) = value {
                self.live().sonos.volume = Some(value);
            }
        }
    }
}
