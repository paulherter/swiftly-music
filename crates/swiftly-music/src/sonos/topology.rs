//! Groups, speakers and what a speaker is (`SonosTopologie`, `SonosBeschreibung`, `Sonoszeile`).
//! Finding speakers is the host's job (Bonjour `_sonos._tcp` on Apple); the host reports each one
//! as a [`SpeakerFound`] and the core asks any of them for the whole household.

use std::cmp::Ordering;
use std::collections::BTreeMap;

use swiftly_net::Url;

use super::xml::Node;

/// The port every Sonos speaker answers on.
pub const PORT: u16 = 1400;

/// A speaker as the group list has it: its id (`RINCON_...`, also what `x-rincon:` needs), the
/// room name and where it answers.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Speaker {
    /// `RINCON_000E58...01400`.
    pub id: String,
    /// The room name.
    pub name: String,
    /// `http://192.168.1.20:1400`.
    pub base: Url,
}

/// What the host's discovery reports: an address that answered as a Sonos speaker. The core asks
/// it for its description and the groups; it never searches the network itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpeakerFound {
    /// `http://ip:1400`.
    pub base: Url,
}

/// **A group of speakers**, a single one is one too. The coordinator plays, the others listen to
/// it; every playback command goes to it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Group {
    /// `RINCON_...:1234`, changes whenever the group is formed anew.
    pub id: String,
    /// The one that plays.
    pub coordinator: Speaker,
    /// The coordinator first, then the others by name.
    pub members: Vec<Speaker>,
}

impl Group {
    /// "Living room", "Living room + 2", as in the Sonos app.
    pub fn name(&self) -> String {
        if self.members.len() <= 1 {
            self.coordinator.name.clone()
        } else {
            format!("{} + {}", self.coordinator.name, self.members.len() - 1)
        }
    }

    /// Whether the speaker is a member.
    pub fn contains(&self, id: &str) -> bool {
        self.members.iter().any(|m| m.id == id)
    }
}

/// Finder-like order of names: case, accents and numbers in the text are read the way a person
/// reads them (`localizedStandardCompare`).
pub fn name_order(a: &str, b: &str) -> Ordering {
    fn key(s: &str) -> Vec<(bool, String)> {
        let mut parts: Vec<(bool, String)> = Vec::new();
        for c in s.chars() {
            let digit = c.is_ascii_digit();
            let folded: String = match c.to_lowercase().next().unwrap_or(c) {
                'ä' | 'á' | 'à' | 'â' => "a".into(),
                'ö' | 'ó' | 'ò' | 'ô' => "o".into(),
                'ü' | 'ú' | 'ù' | 'û' => "u".into(),
                'é' | 'è' | 'ê' => "e".into(),
                'í' | 'ì' | 'î' => "i".into(),
                'ß' => "ss".into(),
                other => other.to_string(),
            };
            match parts.last_mut() {
                Some((d, text)) if *d == digit => text.push_str(&folded),
                _ => parts.push((digit, folded)),
            }
        }
        parts
    }
    let (ka, kb) = (key(a), key(b));
    for (x, y) in ka.iter().zip(&kb) {
        let order = if x.0 && y.0 {
            let (nx, ny) = (x.1.trim_start_matches('0'), y.1.trim_start_matches('0'));
            nx.len().cmp(&ny.len()).then_with(|| nx.cmp(ny))
        } else {
            x.1.cmp(&y.1)
        };
        if order != Ordering::Equal {
            return order;
        }
    }
    ka.len().cmp(&kb.len())
}

/// `http://192.168.1.20:1400/xml/device_description.xml` to `http://192.168.1.20:1400`.
pub fn base_of(location: &str) -> Option<Url> {
    let url = Url::parse(location).ok()?;
    let host = url.host_str()?;
    Url::parse(&format!(
        "{}://{}:{}",
        url.scheme(),
        host,
        url.port().unwrap_or(PORT)
    ))
    .ok()
}

/// **The groups from `GetZoneGroupState`.** The value comes as escaped XML in the SOAP answer;
/// newer firmware wraps `<ZoneGroups>` in `<ZoneGroupState>`, older does not, both work.
///
/// Left out is what one cannot address alone: invisible members (the second box of a stereo pair,
/// `Invisible="1"`) and bridges and boosts (`IsZoneBridge="1"`). The rears and the sub of a home
/// theatre stand as `Satellite` under their main device and do not occur at all.
pub fn parse_groups(state: &str) -> Vec<Group> {
    let Some(tree) = Node::parse(state) else {
        return Vec::new();
    };
    let Some(list) = tree.find("ZoneGroups") else {
        return Vec::new();
    };
    let mut groups = Vec::new();
    for g in list.children_named("ZoneGroup") {
        let (Some(coordinator_id), Some(group_id)) = (g.attr("Coordinator"), g.attr("ID")) else {
            continue;
        };
        let all: Vec<Speaker> = g
            .children_named("ZoneGroupMember")
            .filter_map(|m| {
                if m.attr("Invisible") == Some("1") || m.attr("IsZoneBridge") == Some("1") {
                    return None;
                }
                Some(Speaker {
                    id: m.attr("UUID")?.to_owned(),
                    name: m.attr("ZoneName")?.to_owned(),
                    base: base_of(m.attr("Location")?)?,
                })
            })
            .collect();
        let Some(coordinator) = all.iter().find(|s| s.id == coordinator_id).cloned() else {
            continue;
        };
        let mut others: Vec<Speaker> = all.into_iter().filter(|s| s.id != coordinator_id).collect();
        others.sort_by(|a, b| name_order(&a.name, &b.name));
        let mut members = vec![coordinator.clone()];
        members.extend(others);
        groups.push(Group {
            id: group_id.to_owned(),
            coordinator,
            members,
        });
    }
    groups.sort_by(|a, b| name_order(&a.name(), &b.name()));
    groups
}

/// All speakers of all groups, by name.
pub fn speakers(groups: &[Group]) -> Vec<Speaker> {
    let mut all: Vec<Speaker> = groups.iter().flat_map(|g| g.members.clone()).collect();
    all.sort_by(|a, b| name_order(&a.name, &b.name));
    all
}

/// What kind of device a speaker is, from its model name. The host picks the picture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpeakerKind {
    /// Soundbar (Arc, Beam, Ray, Playbar, Playbase).
    Soundbar,
    /// Amplifier or source box (Port, Amp, Connect, ZP80 to ZP120).
    Amplifier,
    /// Portable (Roam, Move).
    Portable,
    /// A standing speaker, and anything unknown.
    Standing,
}

impl SpeakerKind {
    /// From `modelName` of the description.
    pub fn from_model(model: Option<&str>) -> Self {
        let m = model.unwrap_or("").to_lowercase();
        let any = |names: &[&str]| names.iter().any(|n| m.contains(n));
        if any(&["arc", "beam", "ray", "playbar", "playbase"]) {
            Self::Soundbar
        } else if any(&["port", "amp", "connect", "zp80", "zp90", "zp100", "zp120"]) {
            Self::Amplifier
        } else if any(&["roam", "move"]) {
            Self::Portable
        } else {
            Self::Standing
        }
    }
}

/// What `device_description.xml` says about a speaker.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Description {
    /// Without the `uuid:` in front.
    pub id: String,
    /// The room.
    pub room: String,
    /// The model name.
    pub model: Option<String>,
}

impl Description {
    /// Reads the document; the first `device` is the speaker, the ones below are its sub services.
    pub fn parse(bytes: &[u8]) -> Option<Self> {
        let tree = Node::parse_bytes(bytes)?;
        let device = tree.find("device")?;
        let udn = device.child("UDN")?.text.trim().to_owned();
        if udn.is_empty() {
            return None;
        }
        let id = udn.strip_prefix("uuid:").unwrap_or(&udn).to_owned();
        let room = device
            .child("roomName")
            .or_else(|| device.child("friendlyName"))
            .map_or_else(|| id.clone(), |n| n.text.trim().to_owned());
        Some(Self {
            id,
            room,
            model: device.child("modelName").map(|n| n.text.clone()),
        })
    }
}

/// **One row of the "Play on" sheet**: a speaker in the group it stands in. The rows of a group
/// stand together with the coordinator first; the group with our music is on top.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    /// The speaker.
    pub speaker: Speaker,
    /// Its group.
    pub group: Group,
    /// The last row of its group: the card ends there.
    pub end: bool,
    /// In the group that plays our music.
    pub ours: bool,
}

impl Row {
    /// The first row of its group: the coordinator.
    pub fn head(&self) -> bool {
        self.group.coordinator.id == self.speaker.id
    }

    /// **The rows as they should stand now**, with what was just tapped and is not confirmed yet
    /// (`pending`: speaker is to be in the group of `target`). When the coordinator goes, the next
    /// of the group leads, as with a coordinator change. `target` may already be the new
    /// coordinator before the groups know it.
    pub fn rows(
        groups: &[Group],
        target: Option<&str>,
        pending: &BTreeMap<String, bool>,
    ) -> Vec<Row> {
        let mut list: Vec<(String, Vec<Speaker>)> = groups
            .iter()
            .map(|g| (g.id.clone(), g.members.clone()))
            .collect();
        let ours_index =
            target.and_then(|t| list.iter().position(|(_, m)| m.iter().any(|s| s.id == t)));
        let ours = ours_index.map(|i| list[i].0.clone());
        if let Some(zi) = ours_index {
            let all: Vec<&Speaker> = groups.iter().flat_map(|g| &g.members).collect();
            for (id, want_in) in pending {
                let Some(speaker) = all.iter().find(|s| &s.id == id).map(|s| (*s).clone()) else {
                    continue;
                };
                let inside = list[zi].1.iter().any(|s| &s.id == id);
                if *want_in == inside {
                    continue;
                }
                for (_, members) in &mut list {
                    members.retain(|s| &s.id != id);
                }
                if *want_in {
                    list[zi].1.push(speaker);
                } else {
                    list.push((format!("allein:{id}"), vec![speaker]));
                }
            }
        }
        let mut sorted: Vec<Group> = list
            .into_iter()
            .filter_map(|(id, members)| {
                let head = members.first()?.clone();
                let mut others: Vec<Speaker> = members.into_iter().skip(1).collect();
                others.sort_by(|a, b| name_order(&a.name, &b.name));
                let mut all = vec![head.clone()];
                all.extend(others);
                Some(Group {
                    id,
                    coordinator: head,
                    members: all,
                })
            })
            .collect();
        sorted.sort_by(|a, b| name_order(&a.name(), &b.name()));
        // Where our music plays stands on top, as in the Sonos app.
        sorted.sort_by_key(|g| Some(&g.id) != ours.as_ref());
        sorted
            .into_iter()
            .flat_map(|g| {
                let last = g.members.len().saturating_sub(1);
                let is_ours = Some(&g.id) == ours.as_ref();
                g.members
                    .clone()
                    .into_iter()
                    .enumerate()
                    .map(move |(i, speaker)| Row {
                        speaker,
                        group: g.clone(),
                        end: i == last,
                        ours: is_ours,
                    })
            })
            .collect()
    }
}

/// What to do when `leaving` goes out of a group that plays our music.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LeavePlan {
    /// The coordinator goes: **hand the group over first** to this speaker, so queue and position
    /// move along. Without it the leaving speaker took the queue with it and the rest played a
    /// different song.
    Delegate(Speaker),
    /// A member goes (or the only one): it just stands alone.
    Standalone,
}

/// How a speaker leaves its group.
pub fn leave_plan(group: &Group, leaving: &str) -> LeavePlan {
    if group.coordinator.id == leaving
        && let Some(next) = group.members.iter().find(|m| m.id != leaving)
    {
        return LeavePlan::Delegate(next.clone());
    }
    LeavePlan::Standalone
}
