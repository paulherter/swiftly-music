//! Asking for music the library lacks: what a page may do with an item, and the words and colours of where it stands.
//!
//! The requests themselves are the core's ([`vm::RequestsVm`]); without a server that takes them nothing of this shows.

use swiftly_l10n::{Arg, plural, t_args, tr};
use swiftly_music::model::AlbumKind;
use swiftly_music_vm as vm;
use vm::{RequestStatus, RequestsPart};

/// The switch "Anfragen" of this computer; on until it is turned off.
pub const WANTED: &str = "music.requests.wanted";
/// A card about music that arrived stands this long (ms).
pub const ARRIVAL_MS: f64 = 6_000.0;

const ALBUM: &str = "album:";
const ARTIST: &str = "artist:";

/// Whether something outside the library is an album; anything else with a page is an artist.
pub fn is_album(key: &str) -> bool {
    key.starts_with(ALBUM)
}

/// Whether something outside the library has a page of its own. A song has none.
pub fn has_page(key: &str) -> bool {
    is_album(key) || key.starts_with(ARTIST)
}

/// Whether an address lies below the one the pictures of the server stand under. What opens them goes nowhere else.
pub fn is_below(address: &str, base: &str) -> bool {
    !base.is_empty()
        && address.strip_prefix(base).is_some_and(|rest| {
            base.ends_with('/') || rest.is_empty() || rest.starts_with(['/', '?'])
        })
}

/// The short word on a cover; `None`: nothing was asked for, a plus stands there.
pub fn word(status: &RequestStatus) -> Option<&'static str> {
    use RequestStatus as S;
    match status {
        S::Idle | S::QuotaReached => None,
        S::Sending | S::Approved | S::AskedByOther => Some(tr("angefragt")),
        S::Pending => Some(tr("wartet")),
        S::Processing | S::PartiallyAvailable => Some(tr("lädt")),
        S::Available => Some(tr("fertig")),
        S::Declined { .. } => Some(tr("abgelehnt")),
        S::Failed { .. } => Some(tr("fehlgeschlagen")),
    }
}

/// What the dot beside the word says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dot {
    /// Somebody or something is still waited for.
    Waits,
    /// It comes in.
    Runs,
    /// It is there.
    There,
    /// A no or a failure.
    Refused,
}

/// The dot of a status.
pub fn dot(status: &RequestStatus) -> Dot {
    use RequestStatus as S;
    match status {
        S::Pending | S::Sending | S::Approved | S::AskedByOther | S::QuotaReached => Dot::Waits,
        S::Processing | S::PartiallyAvailable => Dot::Runs,
        S::Idle | S::Available => Dot::There,
        S::Declined { .. } | S::Failed { .. } => Dot::Refused,
    }
}

/// The one button of a page outside the library.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    /// The library has it: its own page.
    Open,
    /// "Album holen", "Alle holen".
    Ask,
    /// The request is on its way.
    Sending,
    /// No request is left: the button stands dimmed.
    Full,
    /// "Nochmal anfragen".
    Again,
    /// "Zurückziehen".
    Withdraw {
        /// The request.
        id: String,
        /// It is being taken back.
        busy: bool,
    },
    /// There is nothing to do.
    Nothing,
}

fn state<'a>(part: &'a RequestsPart, key: &str) -> Option<&'a vm::RequestItemState> {
    part.states.iter().find(|s| s.key == key)
}

/// Whether a click may ask for `key`.
pub fn can_ask(part: &RequestsPart, key: &str) -> bool {
    state(part, key).is_none_or(|s| s.can_request)
}

/// What the button of the page of `key` does; `known`: the library has a page of it.
pub fn step(part: &RequestsPart, key: &str, known: bool) -> Step {
    use RequestStatus as S;
    if known {
        return Step::Open;
    }
    match part.state_of(key) {
        S::Idle => Step::Ask,
        S::Sending => Step::Sending,
        S::QuotaReached => Step::Full,
        S::Declined { .. } | S::Failed { .. } if can_ask(part, key) => Step::Again,
        S::Declined { .. } | S::Failed { .. } => Step::Nothing,
        _ => mine(part)
            .iter()
            .find(|r| r.key == key && r.can_withdraw)
            .map_or(Step::Nothing, |r| Step::Withdraw {
                id: r.id.clone(),
                busy: r.busy,
            }),
    }
}

/// What stands under the button.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Under {
    /// Where the request is, and why where the answer was no.
    State {
        /// The dot.
        dot: Dot,
        /// The words.
        label: String,
        /// The reason.
        why: Option<String>,
    },
    /// Why nothing can be asked for.
    Limit(String),
}

/// What stands under the button of the page of `key`; nothing where nothing was asked for.
pub fn under(part: &RequestsPart, key: &str) -> Option<Under> {
    use RequestStatus as S;
    let state = state(part, key)?;
    match &state.status {
        S::Idle | S::Sending => None,
        S::QuotaReached => Some(Under::Limit(
            state.detail.clone().unwrap_or_else(|| state.label.clone()),
        )),
        status => Some(Under::State {
            dot: dot(status),
            label: state.label.clone(),
            why: state.detail.clone().filter(|_| dot(status) == Dot::Refused),
        }),
    }
}

/// The account's own requests, once they were read.
pub fn mine(part: &RequestsPart) -> &[vm::RequestRow] {
    match &part.lists {
        vm::RequestLists::Loaded { mine, .. } => mine,
        _ => &[],
    }
}

/// "Album · 2024 · 9 Songs".
pub fn album_facts(album: &vm::OutsideAlbum) -> String {
    let songs = album.tracks.len();
    let songs = (songs > 0).then(|| plural("%lld Songs", songs as i64, &[]));
    let year = album.year.map(|y| y.to_string());
    joined([album.kind_label.clone(), year, songs])
}

/// "Album · 2024" under a release the artist's page lacks.
pub fn release_line(release: &vm::MissingRelease) -> Option<String> {
    let kind = match release.kind {
        Some(AlbumKind::Album) => Some(tr("Album").to_owned()),
        Some(AlbumKind::Ep) => Some("EP".to_owned()),
        Some(AlbumKind::Single) => Some(tr("Single").to_owned()),
        _ => None,
    };
    Some(joined([kind, release.year.map(|y| y.to_string())])).filter(|l| !l.is_empty())
}

/// The parts that say something, with dots between them.
pub(crate) fn joined(parts: impl IntoIterator<Item = Option<String>>) -> String {
    let parts: Vec<String> = parts
        .into_iter()
        .flatten()
        .filter(|p| !p.is_empty())
        .collect();
    parts.join(" · ")
}

// ---- the requests page

/// Whether the account may decide about the requests of everybody.
pub fn manages(part: &RequestsPart) -> bool {
    matches!(
        part.availability,
        vm::RequestsAvailability::On { manage: true, .. }
    )
}

/// "Freigeben 3".
pub fn approve_word(part: &RequestsPart) -> String {
    match &part.lists {
        vm::RequestLists::Loaded { waiting, .. } if !waiting.is_empty() => {
            format!("{} {}", part.approve_label, waiting.len())
        }
        _ => part.approve_label.clone(),
    }
}

/// "Marlene Voss · Album"; who asked stands there only for the one who decides.
pub fn request_line(row: &vm::RequestRow, deciding: bool) -> String {
    let kind = match row.kind {
        vm::OutsideKind::Artist => tr("Künstler"),
        vm::OutsideKind::Album => tr("Album"),
        vm::OutsideKind::Single => tr("Single"),
        // The same word in every language of the app.
        vm::OutsideKind::Song => "Song",
    };
    let person = (row.person.as_ref())
        .filter(|_| deciding)
        .map(|p| t_args("von %@", &[Arg::Str(p.clone())]));
    joined([row.line.clone(), Some(kind.to_owned()), person])
}

/// Where a request stands; a no or a failure also says why.
pub fn request_said(row: &vm::RequestRow) -> String {
    let why = (row.detail.clone()).filter(|_| dot(&row.status) == Dot::Refused);
    joined([Some(row.label.clone()), why])
}
