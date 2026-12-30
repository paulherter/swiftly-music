//! The calls to a speaker, one function each (`SonosClient`). All of them only build the
//! [`Request`]; sending is the job of [`super::client`] or of the host that carries out the
//! commands of the control machine.

use swiftly_queue::queue::Repeat;

use super::rules::play_mode;
use super::soap::{Request, Service, format_time};

fn avt(action: &str, args: &[(&str, &str)]) -> Request {
    Request::new(Service::AvTransport, action, args)
}

fn avt0(action: &str) -> Request {
    avt(action, &[("InstanceID", "0")])
}

/// `SetAVTransportURI`: load one address as the current song.
pub fn load(url: &str, didl: &str) -> Request {
    avt(
        "SetAVTransportURI",
        &[
            ("InstanceID", "0"),
            ("CurrentURI", url),
            ("CurrentURIMetaData", didl),
        ],
    )
}

/// `SetNextAVTransportURI`: the song after this one; an empty address takes it away.
pub fn set_next(url: &str, didl: &str) -> Request {
    avt(
        "SetNextAVTransportURI",
        &[
            ("InstanceID", "0"),
            ("NextURI", url),
            ("NextURIMetaData", didl),
        ],
    )
}

/// `Play`.
pub fn play() -> Request {
    avt("Play", &[("InstanceID", "0"), ("Speed", "1")])
}

/// `Pause`.
pub fn pause() -> Request {
    // l10n:keep (Sonos action name)
    avt0("Pause")
}

/// `Stop`.
pub fn stop() -> Request {
    avt0("Stop")
}

/// `Seek` to a position in the running song.
pub fn seek_time(seconds: f64) -> Request {
    avt(
        "Seek",
        &[
            ("InstanceID", "0"),
            ("Unit", "REL_TIME"),
            ("Target", &format_time(seconds)),
        ],
    )
}

/// `Seek` to track `number` (1-based) of the queue.
pub fn seek_track(number: usize) -> Request {
    avt(
        "Seek",
        &[
            ("InstanceID", "0"),
            ("Unit", "TRACK_NR"),
            ("Target", &number.to_string()),
        ],
    )
}

/// `SetPlayMode`: repeating is done by Sonos itself, so it goes on without the phone. Shuffle is
/// not: the order is already ours.
pub fn set_play_mode(repeat: Repeat) -> Request {
    avt(
        "SetPlayMode",
        &[("InstanceID", "0"), ("NewPlayMode", play_mode(repeat))],
    )
}

/// `GetTransportInfo`.
pub fn transport_info() -> Request {
    avt0("GetTransportInfo")
}

/// `GetPositionInfo`.
pub fn position_info() -> Request {
    avt0("GetPositionInfo")
}

/// `GetMediaInfo`.
pub fn media_info() -> Request {
    avt0("GetMediaInfo")
}

/// `RemoveAllTracksFromQueue`.
pub fn clear_queue() -> Request {
    avt0("RemoveAllTracksFromQueue")
}

/// `AddMultipleURIsToQueue` for one batch (at most 16): addresses and metadata each joined by a
/// space in one field, as SoCo sends it.
pub fn add_multiple(items: &[(String, String)]) -> Request {
    let urls = items
        .iter()
        .map(|(u, _)| u.as_str())
        .collect::<Vec<_>>()
        .join(" ");
    let metas = items
        .iter()
        .map(|(_, m)| m.as_str())
        .collect::<Vec<_>>()
        .join(" ");
    avt(
        "AddMultipleURIsToQueue",
        &[
            ("InstanceID", "0"),
            ("UpdateID", "0"),
            ("NumberOfURIs", &items.len().to_string()),
            ("EnqueuedURIs", &urls),
            ("EnqueuedURIsMetaData", &metas),
            ("ContainerURI", ""),
            ("ContainerMetaData", ""),
            ("DesiredFirstTrackNumberEnqueued", "0"),
            ("EnqueueAsNext", "0"),
        ],
    )
}

/// `AddURIToQueue`: the fallback when a batch is refused.
pub fn add_one(url: &str, didl: &str) -> Request {
    avt(
        "AddURIToQueue",
        &[
            ("InstanceID", "0"),
            ("EnqueuedURI", url),
            ("EnqueuedURIMetaData", didl),
            ("DesiredFirstTrackNumberEnqueued", "0"),
            ("EnqueueAsNext", "0"),
        ],
    )
}

/// `RemoveTrackRangeFromQueue`: `count` songs from number `from` (1-based).
pub fn remove_range(from: usize, count: usize) -> Request {
    avt(
        "RemoveTrackRangeFromQueue",
        &[
            ("InstanceID", "0"),
            ("UpdateID", "0"),
            ("StartingIndex", &from.to_string()),
            ("NumberOfTracks", &count.to_string()),
        ],
    )
}

/// The queue of `coordinator` as the source: the speaker then plays it through on its own.
pub fn select_queue(coordinator: &str) -> Request {
    load(&format!("x-rincon-queue:{coordinator}#0"), "")
}

/// Bring this speaker into the group of `coordinator`.
pub fn join(coordinator: &str) -> Request {
    load(&format!("x-rincon:{coordinator}"), "")
}

/// **Hand the group to `new`**, only at the coordinator. Queue, song and position go along, the
/// group plays on without a pause. `RejoinGroup=0`: this speaker stands alone and quiet after.
pub fn delegate(new: &str) -> Request {
    avt(
        "DelegateGroupCoordinationTo",
        &[
            ("InstanceID", "0"),
            ("NewCoordinator", new),
            ("RejoinGroup", "0"),
        ],
    )
}

/// Leave the group; the speaker stands alone and quiet.
pub fn standalone() -> Request {
    avt0("BecomeCoordinatorOfStandaloneGroup")
}

/// `GetZoneGroupState`.
pub fn zone_group_state() -> Request {
    Request::new(Service::ZoneGroupTopology, "GetZoneGroupState", &[])
}

/// `GetVolume` of one speaker.
pub fn get_volume() -> Request {
    Request::new(
        Service::RenderingControl,
        "GetVolume",
        &[("InstanceID", "0"), ("Channel", "Master")],
    )
}

/// `SetVolume` of one speaker, clamped to 0 to 100.
pub fn set_volume(value: i32) -> Request {
    Request::new(
        Service::RenderingControl,
        "SetVolume",
        &[
            ("InstanceID", "0"),
            ("Channel", "Master"),
            ("DesiredVolume", &value.clamp(0, 100).to_string()),
        ],
    )
}

/// `GetGroupVolume`, only at the coordinator.
pub fn get_group_volume() -> Request {
    Request::new(
        Service::GroupRenderingControl,
        "GetGroupVolume",
        &[("InstanceID", "0")],
    )
}

/// **A snapshot first**, or Sonos does not spread the change in proportion to the single volumes.
pub fn snapshot_group_volume() -> Request {
    Request::new(
        Service::GroupRenderingControl,
        "SnapshotGroupVolume",
        &[("InstanceID", "0")],
    )
}

/// `SetGroupVolume`, clamped to 0 to 100; send [`snapshot_group_volume`] before.
pub fn set_group_volume(value: i32) -> Request {
    Request::new(
        Service::GroupRenderingControl,
        "SetGroupVolume",
        &[
            ("InstanceID", "0"),
            ("DesiredVolume", &value.clamp(0, 100).to_string()),
        ],
    )
}
