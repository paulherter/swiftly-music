//! **The sign-in flow as one state machine** (`Anmeldemodell.swift` of the old app).
//!
//! address entry, detecting, credentials, signing in, signed in, with the failure kept in the state
//! it came from. Every transition is [`reduce`]: a pure function from state and event to the next
//! state and the one effect to run (detect a server, sign in). The view model only runs effects and
//! feeds their results back as events; a result of a run that was left (reset, new address) is
//! dropped. The password is never part of a state or a snapshot: it travels inside the effect.
//!
//! Detecting: a Subsonic `ping` that answers inside `subsonic-response` is Subsonic (also with an
//! error: the envelope gives it away); otherwise the Swiftly Engine's own question, then Jellyfin's
//! `System/Info/Public`. An address typed without a scheme that does not connect on `https` is tried once on `http`.
//!
//! A server that was led on to another address is taken there without a word under the same name; for another name the
//! user is asked first ([`SignInState::Moved`]), before a password is typed for it.
//!
//! Quick Connect (Swiftly Engine and Jellyfin, where the server has it switched on): one effect fetches the code, waits
//! for the approval and signs in. Its secret stays inside that effect.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use swiftly_jellyfin::{
    ClientConfig, JellyfinClient, OwnHeader, QuickConnectDeadline, QuickConnectState, ServerKind,
    WaitClock, WaitEvent,
};
use swiftly_l10n::{Locale, Translator};
use swiftly_music::jellyfin_source::JellyfinMusic;
use swiftly_music::{MusicError, MusicSource, SourceKind, SubsonicMusic};
use swiftly_net::{ErrorKind, HttpTransport, ServerMove, Url};
use swiftly_runtime::Clock;
use swiftly_runtime::bell::{Bell, Changed};
use swiftly_subsonic::{Credentials, SubsonicClient, SubsonicError};

use crate::account::MusicAccount;
use crate::address::{host_of, http_twin, normalize_address, typed_scheme};
use crate::core::{Inner, MusicCore};
use crate::host::{Shared, Sleeper};
use crate::sign_in_text::{SignInView, view_of};

/// Bits of the parts of [`SignInVm`].
pub mod part {
    /// The one part: what the screen shows.
    pub const VIEW: u32 = 1;
}

/// The services the app signs in to, in the order the app shows them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MusicService {
    /// The Swiftly Engine: signs in like Jellyfin and can request missing music.
    Engine,
    /// Jellyfin.
    Jellyfin,
    /// Navidrome and every other Subsonic server.
    Navidrome,
}

impl MusicService {
    /// All of them, in order.
    pub const ALL: [Self; 3] = [Self::Engine, Self::Jellyfin, Self::Navidrome];

    /// The product name (the same in every language).
    pub fn name(self) -> &'static str {
        match self {
            Self::Engine => "Swiftly Engine",
            Self::Jellyfin => "Jellyfin",
            Self::Navidrome => "Navidrome",
        }
    }
}

/// A server that answered, as detection found it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Detected {
    /// The address that worked (normalised, with the scheme that connected).
    pub address: String,
    /// Which kind of server.
    pub kind: SourceKind,
    /// Which service: the Engine speaks Jellyfin's language, `kind` alone does not tell it.
    pub service: MusicService,
    /// What the server calls itself, or its host.
    pub name: String,
    /// "Navidrome 0.64.0", "Jellyfin 10.10.3", "Swiftly Engine 1.2".
    pub description: String,
}

/// What an address check ends with, when something answered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Answer {
    /// A server to sign in to.
    Server(Detected),
    /// The address leads to another name.
    Moved {
        name: String,
        from: String,
        to: String,
    },
}

/// Where a Quick Connect sign-in is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QuickPhase {
    /// Asking the server for a code.
    Fetching,
    /// The code is shown and waits for its approval on another device.
    Waiting {
        /// The code to type there.
        code: String,
        /// How long this device goes on asking.
        seconds_left: i64,
    },
    /// Approved; signing in with it.
    SigningIn,
    /// Over without a sign-in.
    Ended(QuickEnd),
}

/// Why a Quick Connect sign-in ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QuickEnd {
    /// Nobody approved the code in time.
    Expired,
    /// The server stopped answering while the code waited.
    Lost,
    /// No code, or the server refused the sign-in after the approval.
    Failed(SignInFailure),
}

/// One of the people a Jellyfin server lists before sign-in ("Wer hört?").
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PublicPerson {
    /// The user's id on the server.
    pub id: String,
    /// The name to sign in with.
    pub name: String,
    /// The profile picture, ready to load (180 px); `None` when the user has none.
    pub image_url: Option<String>,
}

/// What the server offers before a password: the "Wer hört?" row (the people it lists and the one the user tapped) and
/// Quick Connect. Empty on Subsonic, which has neither, and on a server that turned them off.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct People {
    /// Who the server lists.
    pub list: Vec<PublicPerson>,
    /// The id of the person tapped; the name field shows their name.
    pub chosen: Option<String>,
    /// Whether the server offers Quick Connect.
    pub quick_connect: bool,
    /// Whether the server has said if it offers Quick Connect. It is asked once more after a failed sign-in until it has.
    pub quick_connect_known: bool,
}

impl People {
    /// The tapped person.
    pub fn chosen_person(&self) -> Option<&PublicPerson> {
        let id = self.chosen.as_deref()?;
        self.list.iter().find(|p| p.id == id)
    }
}

/// Why a step failed. Text comes later ([`SignInView`]), so the state stays comparable.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SignInFailure {
    /// The text is no server address.
    InvalidAddress,
    /// The address answers, but neither Jellyfin nor Subsonic runs there.
    NoServer,
    /// The request did not get through, or the server refused with this status.
    Net(ErrorKind),
    /// The sign-in was refused or failed.
    Music(MusicError),
}

/// Where the sign-in is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SignInState {
    /// The address field. `typed` is what the user wrote (or the last address).
    Address {
        /// The text of the field.
        typed: String,
        /// Why the last try failed.
        failure: Option<SignInFailure>,
    },
    /// Asking the server who it is.
    Detecting {
        /// The address being asked.
        typed: String,
    },
    /// The address leads to a server under another name: take it, or go back? Nothing has been typed for it yet.
    Moved {
        /// What the other server calls itself.
        name: String,
        /// The address that was asked.
        from: String,
        /// The address that answered.
        to: String,
    },
    /// Name and password for the server that was found.
    Credentials {
        /// The server.
        server: Detected,
        /// Why the last sign-in failed.
        failure: Option<SignInFailure>,
        /// "Wer hört?": the public users of a Jellyfin server.
        people: People,
    },
    /// Signing in.
    SigningIn {
        /// The server.
        server: Detected,
        /// The user name that is being signed in.
        name: String,
        /// "Wer hört?", kept for a failed sign-in.
        people: People,
    },
    /// Signing in with a code that another device approves.
    QuickConnect {
        /// The server.
        server: Detected,
        /// Kept for the way back.
        people: People,
        /// Where it is.
        phase: QuickPhase,
    },
    /// Done; the account is in the [`MusicCore`].
    SignedIn {
        /// The user's name as the server knows it.
        user_name: String,
        /// The server.
        server: Detected,
    },
}

/// What the view sends.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SignInIntent {
    /// The address field is done.
    SubmitAddress {
        /// The text of the field.
        address: String,
        /// The user's own headers for this server ("Erweitert"); empty for almost everyone. A server somebody is signed in
        /// at already keeps the ones it has when this is empty.
        headers: Vec<OwnHeader>,
    },
    /// The answer to [`SignInState::Moved`]: `true` checks the new address, `false` goes back to the address field.
    AnswerMove {
        /// Whether to take it.
        take: bool,
    },
    /// Sign in with a Quick Connect code, or ask for a new one after the last ran out.
    StartQuickConnect,
    /// Back to name and password.
    CancelQuickConnect,
    /// Name and password are done. The password is used once and not kept.
    SubmitCredentials {
        /// The user name.
        name: String,
        /// The password.
        password: String,
    },
    /// A tap on a person of "Wer hört?" (the id from the view); a second tap lets go. The view
    /// then names the person in `chosen_name`, for the name field.
    ChoosePerson {
        /// The person's id.
        id: String,
    },
    /// Back to the address field, keeping the address.
    ChangeAddress,
    /// Back to an empty address field (also stops what runs).
    Reset,
}

/// What happened, for [`reduce`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Event {
    Intent(SignInIntent),
    Detected(Result<Answer, SignInFailure>),
    People(Vec<PublicPerson>),
    /// Whether the server offers Quick Connect.
    QuickConnectOffered(bool),
    QuickCode(String),
    QuickRest(i64),
    QuickReleased,
    QuickEnded(QuickEnd),
    SignedIn(Result<String, SignInFailure>),
}

/// What [`reduce`] asks the view model to run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Effect {
    None,
    Detect {
        address: String,
        scheme_typed: bool,
        headers: Vec<OwnHeader>,
    },
    LoadPeople {
        address: String,
    },
    QuickConnect {
        server: Detected,
    },
    SignIn {
        server: Detected,
        name: String,
        password: String,
    },
}

impl SignInState {
    /// The first state.
    pub fn start() -> Self {
        Self::Address {
            typed: String::new(),
            failure: None,
        }
    }

    /// Whether a request is running.
    pub fn is_busy(&self) -> bool {
        matches!(
            self,
            Self::Detecting { .. }
                | Self::SigningIn { .. }
                | Self::QuickConnect {
                    phase: QuickPhase::Fetching | QuickPhase::SigningIn,
                    ..
                }
        )
    }
}

/// **The one place where the state changes.** An event that does not fit the state (a result of a
/// run that was left, an intent while busy) changes nothing.
pub(crate) fn reduce(state: &SignInState, event: Event) -> (SignInState, Effect) {
    use SignInState as S;
    let same = || (state.clone(), Effect::None);
    match (state, event) {
        (_, Event::Intent(SignInIntent::Reset)) => (S::start(), Effect::None),
        (S::Address { .. }, Event::Intent(SignInIntent::SubmitAddress { address, headers })) => {
            if address.trim().is_empty() {
                return same();
            }
            match normalize_address(&address) {
                None => (
                    S::Address {
                        typed: address,
                        failure: Some(SignInFailure::InvalidAddress),
                    },
                    Effect::None,
                ),
                Some(normal) => (
                    S::Detecting {
                        typed: normal.clone(),
                    },
                    Effect::Detect {
                        address: normal,
                        scheme_typed: typed_scheme(&address),
                        headers,
                    },
                ),
            }
        }
        (S::Detecting { typed }, Event::Detected(Err(failure))) => (
            S::Address {
                typed: typed.clone(),
                failure: Some(failure),
            },
            Effect::None,
        ),
        (S::Detecting { .. }, Event::Detected(Ok(Answer::Moved { name, from, to }))) => {
            (S::Moved { name, from, to }, Effect::None)
        }
        (
            S::Moved { from, to, .. },
            Event::Intent(answer @ (SignInIntent::AnswerMove { .. } | SignInIntent::ChangeAddress)),
        ) => {
            if answer == (SignInIntent::AnswerMove { take: true }) {
                (
                    S::Detecting { typed: to.clone() },
                    // The headers typed for the old address stay behind: this is another server.
                    Effect::Detect {
                        address: to.clone(),
                        scheme_typed: true,
                        headers: Vec::new(),
                    },
                )
            } else {
                (
                    S::Address {
                        typed: from.clone(),
                        failure: None,
                    },
                    Effect::None,
                )
            }
        }
        (S::Detecting { .. }, Event::Detected(Ok(Answer::Server(server)))) => {
            let effect = offers_of(&server);
            (
                S::Credentials {
                    server,
                    failure: None,
                    people: People::default(),
                },
                effect,
            )
        }
        (
            S::Credentials {
                server,
                failure,
                people,
            },
            // A second question that got no answer does not take the people away again.
            Event::People(list),
        ) if !list.is_empty() => (
            S::Credentials {
                server: server.clone(),
                failure: failure.clone(),
                people: People {
                    chosen: people
                        .chosen
                        .clone()
                        .filter(|id| list.iter().any(|p| p.id == *id)),
                    list,
                    ..people.clone()
                },
            },
            Effect::None,
        ),
        (
            S::Credentials {
                server,
                failure,
                people,
            },
            Event::QuickConnectOffered(on),
        ) => (
            S::Credentials {
                server: server.clone(),
                failure: failure.clone(),
                people: People {
                    quick_connect: on,
                    quick_connect_known: true,
                    ..people.clone()
                },
            },
            Effect::None,
        ),
        (
            S::Credentials {
                server,
                failure,
                people,
            },
            Event::Intent(SignInIntent::ChoosePerson { id }),
        ) => {
            if !people.list.iter().any(|p| p.id == id) {
                return same();
            }
            let chosen = if people.chosen.as_deref() == Some(id.as_str()) {
                None
            } else {
                Some(id)
            };
            (
                S::Credentials {
                    server: server.clone(),
                    failure: failure.clone(),
                    people: People {
                        chosen,
                        ..people.clone()
                    },
                },
                Effect::None,
            )
        }
        (
            S::Credentials { server, people, .. },
            Event::Intent(SignInIntent::SubmitCredentials { name, password }),
        ) => {
            let name = name.trim().to_owned();
            if name.is_empty() {
                return same();
            }
            (
                S::SigningIn {
                    server: server.clone(),
                    name: name.clone(),
                    people: people.clone(),
                },
                Effect::SignIn {
                    server: server.clone(),
                    name,
                    password,
                },
            )
        }
        (S::SigningIn { server, people, .. }, Event::SignedIn(Err(failure))) => (
            S::Credentials {
                server: server.clone(),
                failure: Some(failure),
                people: people.clone(),
            },
            // A quick user signs in before the server has said what it offers.
            if people.quick_connect_known {
                Effect::None
            } else {
                offers_of(server)
            },
        ),
        (S::QuickConnect { server, people, .. }, Event::SignedIn(Err(failure))) => {
            quick(server, people, QuickPhase::Ended(QuickEnd::Failed(failure)))
        }
        (
            S::SigningIn { server, .. } | S::QuickConnect { server, .. },
            Event::SignedIn(Ok(user_name)),
        ) => (
            S::SignedIn {
                user_name,
                server: server.clone(),
            },
            Effect::None,
        ),
        (
            S::Credentials { server, .. } | S::QuickConnect { server, .. },
            Event::Intent(SignInIntent::ChangeAddress),
        ) => (
            S::Address {
                typed: server.address.clone(),
                failure: None,
            },
            Effect::None,
        ),
        (S::Credentials { server, people, .. }, Event::Intent(SignInIntent::StartQuickConnect))
            if people.quick_connect =>
        {
            (
                quick(server, people, QuickPhase::Fetching).0,
                Effect::QuickConnect {
                    server: server.clone(),
                },
            )
        }
        (
            S::QuickConnect {
                server,
                people,
                phase: QuickPhase::Ended(_),
            },
            Event::Intent(SignInIntent::StartQuickConnect),
        ) => (
            quick(server, people, QuickPhase::Fetching).0,
            Effect::QuickConnect {
                server: server.clone(),
            },
        ),
        (
            S::QuickConnect { server, people, .. },
            Event::Intent(SignInIntent::CancelQuickConnect),
        ) => (
            S::Credentials {
                server: server.clone(),
                failure: None,
                people: people.clone(),
            },
            Effect::None,
        ),
        (
            S::QuickConnect {
                server,
                people,
                phase: QuickPhase::Fetching,
            },
            Event::QuickCode(code),
        ) => quick(
            server,
            people,
            QuickPhase::Waiting {
                code,
                seconds_left: QuickConnectDeadline::SECONDS.cast_signed(),
            },
        ),
        (
            S::QuickConnect {
                server,
                people,
                phase: QuickPhase::Waiting { code, .. },
            },
            Event::QuickRest(seconds_left),
        ) => quick(
            server,
            people,
            QuickPhase::Waiting {
                code: code.clone(),
                seconds_left,
            },
        ),
        (S::QuickConnect { server, people, .. }, Event::QuickReleased) => {
            quick(server, people, QuickPhase::SigningIn)
        }
        (S::QuickConnect { server, people, .. }, Event::QuickEnded(end)) => {
            quick(server, people, QuickPhase::Ended(end))
        }
        _ => same(),
    }
}

/// Asks what the server offers before a password. Only Jellyfin's side (the Engine too) has anything.
fn offers_of(server: &Detected) -> Effect {
    if server.kind == SourceKind::Jellyfin {
        Effect::LoadPeople {
            address: server.address.clone(),
        }
    } else {
        Effect::None
    }
}

fn quick(server: &Detected, people: &People, phase: QuickPhase) -> (SignInState, Effect) {
    (
        SignInState::QuickConnect {
            server: server.clone(),
            people: people.clone(),
            phase,
        },
        Effect::None,
    )
}

// ---------------------------------------------------------------- detecting

type Found = (Detected, Option<ServerMove>);

/// Who answers at `address`: Subsonic first, then the Swiftly Engine, then Jellyfin. The Engine answers the ping too, but
/// refuses the Subsonic token sign-in: when the ping names it (type "Swiftly") and it answers as a media server, that wins.
async fn detect_at<T: HttpTransport>(
    transport: &Shared<T>,
    config: &ClientConfig,
    address: &str,
) -> Result<Found, SignInFailure> {
    match SubsonicClient::detect_moved(transport, address).await {
        Ok((info, moved)) => {
            let engine = info
                .server_type
                .as_deref()
                .is_some_and(|t| t.eq_ignore_ascii_case("swiftly"));
            if engine && let Ok(media) = detect_media(transport, config, address).await {
                return Ok(media);
            }
            let found = Detected {
                address: address.to_owned(),
                kind: SourceKind::Subsonic,
                service: MusicService::Navidrome,
                name: host_of(moved.as_ref().map_or(address, |m| &m.to)),
                description: info.display_name(),
            };
            return Ok((found, moved));
        }
        Err(SubsonicError::Transport(kind)) => return Err(SignInFailure::Net(kind)),
        Err(SubsonicError::Address) => return Err(SignInFailure::InvalidAddress),
        // Anything else is an answer that is no Subsonic: a media server may still live here.
        Err(_) => {}
    }
    detect_media(transport, config, address).await
}

/// The Swiftly Engine or Jellyfin. Anything else that speaks the same language (Emby) is no server for this app.
async fn detect_media<T: HttpTransport>(
    transport: &Shared<T>,
    config: &ClientConfig,
    address: &str,
) -> Result<Found, SignInFailure> {
    let client = jellyfin_client_for(transport, config, address)?;
    match client.detect_moved().await {
        Ok((media, moved)) => {
            let service = match media.kind() {
                ServerKind::Swiftly => MusicService::Engine,
                ServerKind::Jellyfin => MusicService::Jellyfin,
                _ => return Err(SignInFailure::NoServer),
            };
            let info = media.public_info();
            let name = info
                .server_name
                .filter(|n| !n.is_empty())
                .unwrap_or_else(|| host_of(moved.as_ref().map_or(address, |m| &m.to)));
            // l10n:keep (product name and version, the same in every language)
            let description = format!("{} {}", service.name(), info.version.unwrap_or_default())
                .trim()
                .to_owned();
            let found = Detected {
                address: address.to_owned(),
                kind: SourceKind::Jellyfin,
                service,
                name,
                description,
            };
            Ok((found, moved))
        }
        Err(
            kind
            @ (ErrorKind::Network { .. } | ErrorKind::Certificate(_) | ErrorKind::Transport(_)),
        ) => Err(SignInFailure::Net(kind)),
        Err(ErrorKind::InvalidServerUrl) => Err(SignInFailure::InvalidAddress),
        // The right server, only not up yet: the address is no mistake.
        Err(kind) if swiftly_net::is_starting(&kind) => Err(SignInFailure::Net(kind)),
        Err(_) => Err(SignInFailure::NoServer),
    }
}

fn jellyfin_client_for<T: HttpTransport>(
    transport: &Shared<T>,
    config: &ClientConfig,
    address: &str,
) -> Result<JellyfinClient<Shared<T>>, SignInFailure> {
    JellyfinClient::new(transport.clone(), address, config.clone())
        .map_err(|_| SignInFailure::InvalidAddress)
}

/// The whole address check with the headers typed for it. `wanted`: whether the flow still waits for it; the headers of a
/// check that was left go again.
async fn detect<T: HttpTransport + 'static>(
    core: &MusicCore<T>,
    address: &str,
    scheme_typed: bool,
    headers: &[OwnHeader],
    wanted: impl Fn() -> bool,
) -> Result<Answer, SignInFailure> {
    if !wanted() {
        return Err(SignInFailure::NoServer);
    }
    let inner = core.inner();
    let twin = if scheme_typed {
        None
    } else {
        http_twin(address)
    };
    let asked: Vec<&str> = std::iter::once(address).chain(twin.as_deref()).collect();
    let in_use = asked.iter().any(|a| core.uses_server(a));
    let check = core.header_desk().begin(headers, &asked, in_use);
    core.own_headers_changed();

    let mut found = detect_at(&inner.transport, &inner.config, address).await;
    if let (Err(SignInFailure::Net(kind)), Some(twin)) = (&found, &twin)
        && kind.fallback_pays_off()
    {
        let second = detect_at(&inner.transport, &inner.config, twin).await;
        if second.is_ok() {
            found = second;
        }
    }
    if !wanted() {
        // Whatever it found is dropped.
        core.header_desk().refused(check);
        core.own_headers_changed();
        return found.map(|(server, _)| Answer::Server(server));
    }
    let answer = match found {
        Err(failure) => {
            core.header_desk().refused(check);
            Err(failure)
        }
        Ok((server, Some(moved))) if moved.ask => {
            core.header_desk().refused(check);
            Ok(Answer::Moved {
                name: server.name,
                from: moved.from,
                to: moved.to,
            })
        }
        Ok((mut server, moved)) => {
            let address = core
                .header_desk()
                .settled(check, &server.address, moved.as_ref());
            if let Some(address) = address {
                server.address = address;
            }
            Ok(Answer::Server(server))
        }
    };
    core.own_headers_changed();
    answer
}

// ---------------------------------------------------------------- who listens

/// Width of a profile picture in pixels (60 pt at 3x).
const PERSON_IMAGE_PX: i64 = 180;

/// The public users of a Jellyfin server (`Users/Public`), the way the sign-in screen shows them.
/// A server that turned the list off, or does not answer, gives an empty list: the user types
/// the name then.
async fn load_people<T: HttpTransport>(
    transport: &Shared<T>,
    config: &ClientConfig,
    address: &str,
) -> Vec<PublicPerson> {
    let Ok(client) = jellyfin_client_for(transport, config, address) else {
        return Vec::new();
    };
    let users = client.public_users().await.unwrap_or_default();
    users
        .into_iter()
        .filter(|u| !u.name.trim().is_empty())
        .map(|u| PublicPerson {
            image_url: client
                .user_image(&u, PERSON_IMAGE_PX)
                .map(|url| url.to_string()),
            id: u.id,
            name: u.name,
        })
        .collect()
}

// ---------------------------------------------------------------- signing in

type SignedIn = (MusicAccount, Arc<dyn MusicSource>);

/// The account of a fresh session on a Jellyfin or an Engine.
fn media_account<T: HttpTransport + 'static>(
    server: &Detected,
    source: JellyfinMusic<Shared<T>>,
) -> Result<SignedIn, SignInFailure> {
    let session = source
        .session()
        .ok_or(SignInFailure::Music(MusicError::NotSignedIn))?;
    let account = MusicAccount::Jellyfin {
        server: session.server_url,
        user_id: session.user_id,
        user_name: session.user_name,
        token: session.access_token,
        server_name: server.name.clone(),
        server_description: server.description.clone(),
    };
    Ok((account, Arc::new(source)))
}

/// The steady clock and the timer of the host, for the Quick Connect wait.
struct HostClock {
    sleeper: Arc<dyn Sleeper>,
    clock: Arc<dyn Clock>,
}

impl WaitClock for HostClock {
    fn now(&self) -> f64 {
        self.clock.now().as_secs_f64()
    }

    async fn sleep(&self, seconds: f64) {
        self.sleeper.sleep(seconds).await;
    }
}

async fn sign_in<T: HttpTransport + 'static>(
    inner: &Inner<T>,
    server: &Detected,
    name: &str,
    password: &str,
) -> Result<SignedIn, SignInFailure> {
    match server.kind {
        SourceKind::Jellyfin => {
            let source = JellyfinMusic::sign_in(
                inner.transport.clone(),
                &server.address,
                name,
                password,
                inner.config.clone(),
            )
            .await
            .map_err(SignInFailure::Music)?;
            media_account(server, source)
        }
        SourceKind::Subsonic => {
            let credentials = Credentials::new(&server.address, name, password)
                .map_err(|e| SignInFailure::Music(e.into()))?;
            let (client, _info) = SubsonicClient::connect(inner.transport.clone(), credentials)
                .await
                .map_err(|e| SignInFailure::Music(e.into()))?;
            let stored = client.current_credentials();
            let account = MusicAccount::Subsonic {
                server: stored.server.as_str().to_owned(),
                user: stored.user.clone(),
                password: stored.password.expose().to_owned(),
                api_key: None,
                mode: stored.mode.into(),
                server_name: server.name.clone(),
                server_description: server.description.clone(),
            };
            Ok((account, Arc::new(SubsonicMusic::new(client))))
        }
    }
}

// ---------------------------------------------------------------- the view model

struct Live {
    state: SignInState,
    /// Moves with every effect that starts or is abandoned; a result carries the run it belongs to.
    run: u64,
    view: Arc<SignInView>,
}

struct Shell<T: HttpTransport + 'static> {
    core: MusicCore<T>,
    translator: Translator,
    clock: HostClock,
    live: Mutex<Live>,
    bell: Arc<Bell>,
}

/// The sign-in view model: `send(intent)`, the `view()` snapshot, `version()` and
/// `changed(seen)`, the pattern of the other view models.
pub struct SignInVm<T: HttpTransport + 'static> {
    shell: Arc<Shell<T>>,
}

impl<T: HttpTransport + 'static> Clone for SignInVm<T> {
    fn clone(&self) -> Self {
        Self {
            shell: Arc::clone(&self.shell),
        }
    }
}

impl<T: HttpTransport + 'static> SignInVm<T> {
    /// A flow at its first state, texts in `locale`.
    pub fn new(
        core: MusicCore<T>,
        locale: Locale,
        sleeper: Arc<dyn Sleeper>,
        clock: Arc<dyn Clock>,
    ) -> Self {
        let translator = Translator::new(locale);
        let state = SignInState::start();
        let view = Arc::new(view_of(&state, &translator));
        Self {
            shell: Arc::new(Shell {
                core,
                translator,
                clock: HostClock { sleeper, clock },
                live: Mutex::new(Live {
                    state,
                    run: 0,
                    view,
                }),
                bell: Bell::new(),
            }),
        }
    }

    fn live(&self) -> MutexGuard<'_, Live> {
        self.shell
            .live
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// What the screen shows now: every text ready, nothing left to decide.
    pub fn view(&self) -> Arc<SignInView> {
        Arc::clone(&self.live().view)
    }

    /// The state, for tests and hosts that branch on it.
    pub fn state(&self) -> SignInState {
        self.live().state.clone()
    }

    /// The version of the view model.
    pub fn version(&self) -> u64 {
        self.shell.bell.version()
    }

    /// Waits until the view model is newer than `seen`.
    pub fn changed(&self, seen: u64) -> Changed {
        self.shell.bell.changed(seen)
    }

    /// An intent from the view. Never blocks: a request runs on the host's spawner.
    pub fn send(&self, intent: SignInIntent) {
        self.apply(None, Event::Intent(intent));
    }

    /// Feeds an event through [`reduce`]; `run` is the run a result belongs to (`None` for intents).
    fn apply(&self, run: Option<u64>, event: Event) {
        let gives_up = matches!(
            event,
            Event::Intent(SignInIntent::Reset | SignInIntent::ChangeAddress)
        );
        let effect = {
            let mut live = self.live();
            if run.is_some_and(|r| r != live.run) {
                return;
            }
            let (next, effect) = reduce(&live.state, event);
            if next == live.state {
                return;
            }
            // Leaving a busy state (also by reset) abandons its run. Quick Connect is one run from the code to the sign-in.
            let quick = |s: &SignInState| matches!(s, SignInState::QuickConnect { .. });
            let leaves = if quick(&live.state) {
                !quick(&next)
            } else {
                live.state.is_busy()
            };
            if leaves || !matches!(effect, Effect::None) {
                live.run += 1;
            }
            live.view = Arc::new(view_of(&next, &self.shell.translator));
            live.state = next;
            (effect, live.run)
        };
        // The headers typed for a server nobody signed in to go with the flow.
        if gives_up && self.shell.core.header_desk().leave() {
            self.shell.core.own_headers_changed();
        }
        self.shell.bell.bump(&[0]);
        self.run_effect(effect.0, effect.1);
    }

    /// Whether the flow still waits for this run.
    fn is_wanted(&self, run: u64) -> bool {
        self.live().run == run
    }

    fn run_effect(&self, effect: Effect, run: u64) {
        let me = self.clone();
        let task: std::pin::Pin<Box<dyn Future<Output = ()> + Send>> = match effect {
            Effect::None => return,
            Effect::Detect {
                address,
                scheme_typed,
                headers,
            } => Box::pin(async move {
                let wanted = || me.is_wanted(run);
                let result = detect(&me.shell.core, &address, scheme_typed, &headers, wanted).await;
                me.apply(Some(run), Event::Detected(result));
            }),
            Effect::LoadPeople { address } => Box::pin(async move {
                let inner = me.shell.core.inner();
                let people = load_people(&inner.transport, &inner.config, &address).await;
                me.apply(Some(run), Event::People(people));
                if let Ok(client) = jellyfin_client_for(&inner.transport, &inner.config, &address) {
                    // Without an answer it stays unknown and is asked again after a failed sign-in.
                    if let Some(on) = client.quick_connect_offered().await {
                        me.apply(Some(run), Event::QuickConnectOffered(on));
                    }
                }
            }),
            Effect::QuickConnect { server } => Box::pin(async move {
                me.quick_connect(&server, run).await;
            }),
            Effect::SignIn {
                server,
                name,
                password,
            } => Box::pin(async move {
                let result = sign_in(me.shell.core.inner(), &server, &name, &password).await;
                me.finish(run, &server, result);
            }),
        };
        self.shell.core.inner().host.spawner.spawn(task);
    }

    /// Fetches a code, waits for its approval and signs in with it.
    async fn quick_connect(&self, server: &Detected, run: u64) {
        let inner = self.shell.core.inner();
        let started = match jellyfin_client_for(&inner.transport, &inner.config, &server.address) {
            Ok(client) => match client.quick_connect_start().await {
                Ok(code) => Ok((client, code)),
                Err(kind) => Err(SignInFailure::Net(kind)),
            },
            Err(failure) => Err(failure),
        };
        let (client, code) = match started {
            Ok(started) => started,
            Err(failure) => {
                self.apply(Some(run), Event::QuickEnded(QuickEnd::Failed(failure)));
                return;
            }
        };
        self.apply(Some(run), Event::QuickCode(code.code.clone()));
        let mut approved = false;
        client
            .quick_connect_wait(&code, &self.shell.clock, |event| {
                match event {
                    WaitEvent::Rest(seconds) => self.apply(Some(run), Event::QuickRest(seconds)),
                    WaitEvent::Released => {
                        approved = true;
                        self.apply(Some(run), Event::QuickReleased);
                    }
                    WaitEvent::End(QuickConnectState::Failed) => {
                        self.apply(Some(run), Event::QuickEnded(QuickEnd::Lost));
                    }
                    WaitEvent::End(_) => {
                        self.apply(Some(run), Event::QuickEnded(QuickEnd::Expired));
                    }
                }
                self.is_wanted(run)
            })
            .await;
        // An approved code of a flow that was left signs nobody in.
        if !approved || !self.is_wanted(run) {
            return;
        }
        let source = JellyfinMusic::sign_in_quick_connect(
            inner.transport.clone(),
            &server.address,
            &code,
            inner.config.clone(),
        )
        .await
        .map_err(SignInFailure::Music);
        self.finish(
            run,
            server,
            source.and_then(|source| media_account(server, source)),
        );
    }

    /// Takes the account in, or says why there is none.
    fn finish(&self, run: u64, server: &Detected, result: Result<SignedIn, SignInFailure>) {
        let event = match result {
            Ok((account, source)) => {
                // Only a flow that is still wanted signs the app in. The check and the
                // adoption share one lock, so a reset cannot slip in between them.
                let live = self.live();
                if live.run != run {
                    return;
                }
                let user_name = source.user_name();
                self.shell.core.adopt(account, source);
                self.shell.core.header_desk().keep();
                drop(live);
                if let Ok(url) = Url::parse(&server.address) {
                    self.shell.core.keep_own_headers(&[url]);
                }
                Event::SignedIn(Ok(user_name))
            }
            Err(failure) => Event::SignedIn(Err(failure)),
        };
        self.apply(Some(run), event);
    }
}
