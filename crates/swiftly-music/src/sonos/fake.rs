//! A Sonos household for tests (`ScheinSonos`): one fake speaker per name behind the
//! [`HttpTransport`] seam, addressed by port. It takes SOAP and keeps its state: what is loaded,
//! whether it plays, the position, the volume, the queue, who is grouped with whom. Rebuilt after
//! what the Sonos API docs and SoCo say about the interface, not after a real device.

#![allow(
    clippy::expect_used,
    clippy::unwrap_used,
    clippy::indexing_slicing,
    clippy::panic,
    missing_docs
)]

use std::collections::BTreeMap;
use std::sync::Mutex;

use swiftly_net::{
    ErrorKind, HttpRequest, HttpResponse, HttpTransport, Method, TransportReason, Url,
};

use super::soap::parse_time;
use super::topology::Speaker;
use super::xml::{Node, escape};

#[derive(Debug, Clone)]
pub struct Spk {
    pub id: String,
    pub name: String,
    pub port: u16,
    pub group: String,
    pub state: String,
    pub url: String,
    pub meta: String,
    pub next: String,
    pub next_meta: String,
    pub pos: f64,
    pub volume: i32,
    pub queue: Vec<(String, String)>,
    pub number: usize,
    pub mode: String,
}

impl Spk {
    fn in_queue(&self) -> bool {
        self.url.starts_with("x-rincon-queue:")
    }

    fn track(&self) -> String {
        if self.in_queue() {
            self.number
                .checked_sub(1)
                .and_then(|i| self.queue.get(i))
                .map(|q| q.0.clone())
                .unwrap_or_default()
        } else {
            self.url.clone()
        }
    }

    fn track_meta(&self) -> String {
        if self.in_queue() {
            self.number
                .checked_sub(1)
                .and_then(|i| self.queue.get(i))
                .map(|q| q.1.clone())
                .unwrap_or_default()
        } else {
            self.meta.clone()
        }
    }
}

struct Inner {
    spk: Vec<Spk>,
    log: Vec<(String, String)>,
    no_queue: bool,
}

pub struct Fake {
    inner: Mutex<Inner>,
}

impl Fake {
    pub fn new(names: &[&str]) -> Self {
        let spk = names
            .iter()
            .enumerate()
            .map(|(i, n)| {
                let id = format!("RINCON_{}", n.to_uppercase());
                Spk {
                    group: id.clone(),
                    id,
                    name: (*n).to_owned(),
                    port: 2000 + i as u16,
                    state: "STOPPED".into(),
                    url: String::new(),
                    meta: String::new(),
                    next: String::new(),
                    next_meta: String::new(),
                    pos: 0.0,
                    volume: 20,
                    queue: Vec::new(),
                    number: 0,
                    mode: "NORMAL".into(),
                }
            })
            .collect();
        Self {
            inner: Mutex::new(Inner {
                spk,
                log: Vec::new(),
                no_queue: false,
            }),
        }
    }

    fn with<R>(&self, f: impl FnOnce(&mut Inner) -> R) -> R {
        f(&mut self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner))
    }

    pub fn id(&self, name: &str) -> String {
        self.state(name).id
    }

    pub fn speaker(&self, name: &str) -> Speaker {
        let s = self.state(name);
        Speaker {
            id: s.id,
            name: s.name,
            base: Url::parse(&format!("http://127.0.0.1:{}", s.port)).expect("url"),
        }
    }

    pub fn state(&self, name: &str) -> Spk {
        self.with(|i| {
            i.spk
                .iter()
                .find(|s| s.name == name)
                .expect("speaker")
                .clone()
        })
    }

    /// Every accepted action in order, with the name of the speaker it went to.
    pub fn log(&self) -> Vec<(String, String)> {
        self.with(|i| i.log.clone())
    }

    pub fn actions(&self) -> Vec<String> {
        self.log().into_iter().map(|(_, a)| a).collect()
    }

    pub fn without_queue(&self) {
        self.with(|i| i.no_queue = true);
    }

    /// The running song is over: the next moves up, from the queue or the set next one.
    pub fn song_ends(&self, name: &str) {
        self.with(|i| {
            let g = i.spk.iter_mut().find(|s| s.name == name).expect("speaker");
            if g.in_queue() {
                g.pos = 0.0;
                if g.mode == "REPEAT_ONE" {
                } else if g.number < g.queue.len() {
                    g.number += 1;
                } else if g.mode == "REPEAT_ALL" {
                    g.number = 1;
                } else {
                    g.state = "STOPPED".into();
                }
                return;
            }
            g.url = std::mem::take(&mut g.next);
            g.meta = std::mem::take(&mut g.next_meta);
            g.pos = 0.0;
            g.state = if g.url.is_empty() {
                "STOPPED"
            } else {
                "PLAYING"
            }
            .into();
        });
    }

    /// Someone plays something else in the Sonos app.
    pub fn foreign_play(&self, name: &str) {
        self.with(|i| {
            let g = i.spk.iter_mut().find(|s| s.name == name).expect("speaker");
            g.url = "x-sonos-spotify:spotify%3atrack%3a123".into();
            g.next.clear();
            g.state = "PLAYING".into();
        });
    }

    pub fn run_on(&self, name: &str, seconds: f64) {
        self.with(|i| {
            i.spk
                .iter_mut()
                .find(|s| s.name == name)
                .expect("speaker")
                .pos += seconds
        });
    }

    fn fault(code: u32) -> HttpResponse {
        HttpResponse::new(
            500,
            format!(
                "<?xml version=\"1.0\"?><s:Envelope xmlns:s=\"http://schemas.xmlsoap.org/soap/envelope/\"><s:Body>\
                 <s:Fault><faultcode>s:Client</faultcode><faultstring>UPnPError</faultstring><detail>\
                 <UPnPError xmlns=\"urn:schemas-upnp-org:control-1-0\"><errorCode>{code}</errorCode></UPnPError>\
                 </detail></s:Fault></s:Body></s:Envelope>"
            ),
        )
    }
}

fn index(i: &Inner, id: &str) -> Option<usize> {
    i.spk.iter().position(|s| s.id == id)
}

fn zone_state(i: &Inner) -> String {
    let mut xml = String::from("<ZoneGroupState><ZoneGroups>");
    for k in i.spk.iter().filter(|s| s.group == s.id) {
        xml.push_str(&format!(
            "<ZoneGroup Coordinator=\"{0}\" ID=\"{0}:1\">",
            k.id
        ));
        for m in i.spk.iter().filter(|s| s.group == k.id) {
            xml.push_str(&format!(
                "<ZoneGroupMember UUID=\"{}\" Location=\"http://127.0.0.1:{}/xml/device_description.xml\" ZoneName=\"{}\"/>",
                m.id, m.port, m.name
            ));
        }
        xml.push_str("</ZoneGroup>");
    }
    xml.push_str("</ZoneGroups></ZoneGroupState>");
    xml
}

type Out = Vec<(&'static str, String)>;

fn call(i: &mut Inner, me: usize, action: &str, a: &BTreeMap<String, String>) -> Result<Out, u32> {
    let id = i.spk[me].id.clone();
    let name = i.spk[me].name.clone();
    i.log.push((name, action.to_owned()));
    let arg = |k: &str| a.get(k).cloned().unwrap_or_default();
    let mut out: Out = Vec::new();
    match action {
        "SetAVTransportURI" => {
            let uri = arg("CurrentURI");
            if uri.starts_with("x-rincon-queue:") {
                let g = &mut i.spk[me];
                g.group = id;
                g.url = uri;
                g.next.clear();
                g.state = "STOPPED".into();
                g.number = usize::from(!g.queue.is_empty());
                g.pos = 0.0;
            } else if let Some(target) = uri.strip_prefix("x-rincon:") {
                let k = index(i, target).ok_or(701u32)?;
                let group = i.spk[k].group.clone();
                let g = &mut i.spk[me];
                g.group = group;
                g.state = "PLAYING".into();
            } else {
                let g = &mut i.spk[me];
                g.group = id;
                g.url = uri;
                g.meta = arg("CurrentURIMetaData");
                g.next.clear();
                g.state = "STOPPED".into();
                g.pos = 0.0;
            }
        }
        "RemoveAllTracksFromQueue" => {
            i.spk[me].queue.clear();
            i.spk[me].number = 0;
        }
        "AddURIToQueue" => {
            if i.no_queue {
                return Err(800);
            }
            let g = &mut i.spk[me];
            g.queue
                .push((arg("EnqueuedURI"), arg("EnqueuedURIMetaData")));
            out = vec![
                ("FirstTrackNumberEnqueued", g.queue.len().to_string()),
                ("NumTracksAdded", "1".into()),
                ("NewQueueLength", g.queue.len().to_string()),
            ];
        }
        "AddMultipleURIsToQueue" => {
            if i.no_queue {
                return Err(800);
            }
            let n: usize = arg("NumberOfURIs").parse().unwrap_or(0);
            let uris: Vec<String> = arg("EnqueuedURIs")
                .split(' ')
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .collect();
            // The metadata stand one behind the other with a space; it is cut at the end of each DIDL-Lite.
            let end = "</DIDL-Lite>";
            let metas: Vec<String> = arg("EnqueuedURIsMetaData")
                .split(&format!("{end} "))
                .map(|m| {
                    if m.ends_with(end) {
                        m.to_owned()
                    } else {
                        format!("{m}{end}")
                    }
                })
                .collect();
            if uris.len() != n || metas.len() != n {
                return Err(402);
            }
            let g = &mut i.spk[me];
            let first = g.queue.len() + 1;
            g.queue.extend(uris.into_iter().zip(metas));
            out = vec![
                ("FirstTrackNumberEnqueued", first.to_string()),
                ("NumTracksAdded", n.to_string()),
                ("NewQueueLength", g.queue.len().to_string()),
                ("NewUpdateID", "1".into()),
            ];
        }
        "RemoveTrackRangeFromQueue" => {
            let from = arg("StartingIndex").parse::<usize>().unwrap_or(0);
            let n: usize = arg("NumberOfTracks").parse().unwrap_or(0);
            let g = &mut i.spk[me];
            if from < 1 || from - 1 + n > g.queue.len() {
                return Err(701);
            }
            g.queue.drain(from - 1..from - 1 + n);
            // Songs removed in front of the running one move its number down.
            if g.number >= from + n {
                g.number -= n;
            }
            out = vec![("NewUpdateID", "2".into())];
        }
        "SetNextAVTransportURI" => {
            i.spk[me].next = arg("NextURI");
            i.spk[me].next_meta = arg("NextURIMetaData");
        }
        "Play" => {
            let g = &mut i.spk[me];
            if g.group != id {
                return Err(800);
            }
            if g.track().is_empty() {
                return Err(701);
            }
            // An address it cannot reach: it tries and stands.
            g.state = if g.track().contains("unerreichbar") {
                "STOPPED"
            } else {
                "PLAYING"
            }
            .into();
        }
        "Pause" => i.spk[me].state = "PAUSED_PLAYBACK".into(),
        "Stop" => i.spk[me].state = "STOPPED".into(),
        "Seek" if a.get("Unit").map(String::as_str) == Some("TRACK_NR") => {
            let g = &mut i.spk[me];
            let n: usize = arg("Target").parse().unwrap_or(0);
            if !g.in_queue() || n < 1 || n > g.queue.len() {
                return Err(701);
            }
            g.number = n;
            g.pos = 0.0;
        }
        "Seek" => {
            let g = &mut i.spk[me];
            let s = parse_time(Some(&arg("Target"))).ok_or(701u32)?;
            if g.url.is_empty() {
                return Err(701);
            }
            g.pos = s;
        }
        "SetPlayMode" => i.spk[me].mode = arg("NewPlayMode"),
        "GetTransportInfo" => {
            out = vec![
                ("CurrentTransportState", i.spk[me].state.clone()),
                ("CurrentTransportStatus", "OK".into()),
                ("CurrentSpeed", "1".into()),
            ];
        }
        "GetPositionInfo" => {
            let g = &i.spk[me];
            out = vec![
                ("Track", if g.in_queue() { g.number } else { 1 }.to_string()),
                ("TrackDuration", "0:03:00".into()),
                ("TrackMetaData", g.track_meta()),
                ("TrackURI", g.track()),
                ("RelTime", super::soap::format_time(g.pos)),
                ("AbsTime", "NOT_IMPLEMENTED".into()),
            ];
        }
        "GetMediaInfo" => {
            let g = &i.spk[me];
            out = vec![
                (
                    "NrTracks",
                    if g.in_queue() { g.queue.len() } else { 1 }.to_string(),
                ),
                ("CurrentURI", g.url.clone()),
                ("CurrentURIMetaData", g.meta.clone()),
                ("NextURI", g.next.clone()),
                ("NextURIMetaData", g.next_meta.clone()),
            ];
        }
        "DelegateGroupCoordinationTo" => {
            let neu = arg("NewCoordinator");
            let n = index(i, &neu).ok_or(800u32)?;
            if i.spk[me].group != id || i.spk[n].group != id {
                return Err(800);
            }
            let g = i.spk[me].clone();
            for m in i.spk.iter_mut().filter(|s| s.group == id) {
                m.group = neu.clone();
            }
            let t = &mut i.spk[n];
            t.url = if g.in_queue() {
                format!("x-rincon-queue:{neu}#0")
            } else {
                g.url.clone()
            };
            t.meta = g.meta.clone();
            t.next = g.next.clone();
            t.next_meta = g.next_meta.clone();
            t.state = g.state.clone();
            t.pos = g.pos;
            t.queue = g.queue.clone();
            t.number = g.number;
            t.mode = g.mode.clone();
            let me_s = &mut i.spk[me];
            if arg("RejoinGroup") == "1" {
                me_s.group = neu.clone();
                me_s.url = format!("x-rincon:{neu}");
            } else {
                // Alone and quiet, and with an empty queue that still reports `Track` 1, like a real one.
                me_s.group = id.clone();
                me_s.url = format!("x-rincon-queue:{id}#0");
                me_s.queue.clear();
                me_s.number = 1;
                me_s.state = "STOPPED".into();
                me_s.pos = 0.0;
            }
        }
        "BecomeCoordinatorOfStandaloneGroup" => {
            let group = i.spk[me].group.clone();
            let others: Vec<usize> = (0..i.spk.len())
                .filter(|k| *k != me && i.spk[*k].group == group)
                .collect();
            if group == id && !others.is_empty() {
                // The coordinator goes: the group plays on at the next one.
                let neu = i.spk[others[0]].id.clone();
                let g = i.spk[me].clone();
                for k in &others {
                    i.spk[*k].group = neu.clone();
                }
                let t = &mut i.spk[others[0]];
                t.url = if g.in_queue() {
                    format!("x-rincon-queue:{neu}#0")
                } else {
                    g.url.clone()
                };
                t.meta = g.meta.clone();
                t.next = g.next.clone();
                t.next_meta = g.next_meta.clone();
                t.state = g.state.clone();
                t.pos = g.pos;
                t.queue = g.queue.clone();
                t.number = g.number;
                let m = &mut i.spk[me];
                m.url.clear();
                m.next.clear();
                m.state = "STOPPED".into();
                out = vec![
                    ("DelegatedGroupCoordinatorID", neu),
                    ("NewGroupID", format!("{id}:9")),
                ];
            } else {
                out = vec![
                    ("DelegatedGroupCoordinatorID", String::new()),
                    ("NewGroupID", format!("{id}:9")),
                ];
            }
            i.spk[me].group = id;
        }
        "GetVolume" => out = vec![("CurrentVolume", i.spk[me].volume.to_string())],
        "SetVolume" => i.spk[me].volume = arg("DesiredVolume").parse().unwrap_or(i.spk[me].volume),
        "GetGroupVolume" => {
            let group = i.spk[me].group.clone();
            let v: Vec<i32> = i
                .spk
                .iter()
                .filter(|s| s.group == group)
                .map(|s| s.volume)
                .collect();
            out = vec![(
                "CurrentVolume",
                (v.iter().sum::<i32>() / v.len().max(1) as i32).to_string(),
            )];
        }
        "SnapshotGroupVolume" => {}
        "SetGroupVolume" => {
            let group = i.spk[me].group.clone();
            let w = arg("DesiredVolume").parse().unwrap_or(0);
            for s in i.spk.iter_mut().filter(|s| s.group == group) {
                s.volume = w;
            }
        }
        "GetZoneGroupState" => out = vec![("ZoneGroupState", zone_state(i))],
        _ => return Err(401),
    }
    Ok(out)
}

impl HttpTransport for Fake {
    async fn send(&self, request: HttpRequest) -> Result<HttpResponse, ErrorKind> {
        let port = request.url.port().unwrap_or(0);
        self.with(|i| {
            let Some(me) = i.spk.iter().position(|s| s.port == port) else {
                return Err(ErrorKind::Transport(TransportReason::Other("no speaker there".into())));
            };
            if request.method == Method::Get {
                let g = &i.spk[me];
                return Ok(HttpResponse::new(
                    200,
                    format!(
                        "<?xml version=\"1.0\"?><root><device><roomName>{}</roomName><modelName>Fake</modelName><UDN>uuid:{}</UDN></device></root>",
                        g.name, g.id
                    ),
                ));
            }
            let soap = request.header("SOAPACTION").unwrap_or("").replace('"', "");
            let (urn, action) = soap.split_once('#').unwrap_or(("", ""));
            let body = String::from_utf8_lossy(request.body.as_deref().unwrap_or(&[])).into_owned();
            let Some(node) = Node::parse(&body).and_then(|t| t.find(action).cloned()) else {
                return Ok(Fake::fault(402));
            };
            let args: BTreeMap<String, String> = node.children.iter().map(|c| (c.name.clone(), c.text.clone())).collect();
            match call(i, me, action, &args) {
                Err(code) => Ok(Fake::fault(code)),
                Ok(out) => {
                    let values: String = out.iter().map(|(k, v)| format!("<{k}>{}</{k}>", escape(v))).collect();
                    Ok(HttpResponse::new(
                        200,
                        format!(
                            "<?xml version=\"1.0\"?><s:Envelope xmlns:s=\"http://schemas.xmlsoap.org/soap/envelope/\"><s:Body>\
                             <u:{action}Response xmlns:u=\"{urn}\">{values}</u:{action}Response></s:Body></s:Envelope>"
                        ),
                    ))
                }
            }
        })
    }
}
