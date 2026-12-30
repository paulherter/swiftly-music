//! **What the sign-in screen shows**, every text ready in the user's language
//! (German wording is the key of `swiftly-l10n`), so the platform UI decides nothing.

use swiftly_jellyfin::QuickConnectDeadline;
use swiftly_l10n::error_text::readable_error;
use swiftly_l10n::{Arg, Translator};
use swiftly_music::{MusicError, SourceKind};
use swiftly_net::{CertificateReason, ErrorKind};

use crate::sign_in::{MusicService, People, QuickEnd, QuickPhase, SignInFailure, SignInState};

/// Which screen of the flow.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignInStep {
    /// The address field.
    Address,
    /// Waiting for the server to say who it is.
    Detecting,
    /// The address leads to another server: take it, or go back?
    Moved,
    /// Name and password.
    Credentials,
    /// Waiting for the sign-in.
    SigningIn,
    /// Signing in with a Quick Connect code ([`SignInView::quick_connect`]).
    QuickConnect,
    /// Done.
    SignedIn,
}

/// One person of "Wer hört?".
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PersonRow {
    /// The id for [`SignInIntent::ChoosePerson`](crate::SignInIntent).
    pub id: String,
    /// The name under the picture.
    pub name: String,
    /// The profile picture (180 px wide); without one the screen draws the initial.
    pub image_url: Option<String>,
    /// The person the user tapped.
    pub chosen: bool,
}

/// One service of the address screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServiceRow {
    /// Which one; the app has its mark.
    pub service: MusicService,
    /// Its name.
    pub name: String,
}

/// The Quick Connect screen.
#[derive(Debug, Clone, PartialEq)]
pub struct QuickConnectView {
    /// The code, large; `None` while it is fetched and when it is over.
    pub code: Option<String>,
    /// "Dein Code"; when it is over "Code abgelaufen" or "Hat nicht geklappt".
    pub title: String,
    /// The code ran out unapproved (the old one can stay on screen, dimmed).
    pub expired: bool,
    /// Where to type it.
    pub hint: String,
    /// "Warte auf Freigabe · noch 4:32", "Code wird geholt", "Anmelden…"; `None` when it is over.
    pub wait_line: Option<String>,
    /// How much of the time is left (1 to 0), for a ring; `None` without a code.
    pub left: Option<f32>,
    /// Why it ended.
    pub error: Option<String>,
    /// The button for a new code, when it ended.
    pub new_code_label: Option<String>,
    /// The way back to name and password.
    pub password_label: String,
}

/// The one part of [`SignInVm`](crate::SignInVm): the whole screen.
#[derive(Debug, Clone, PartialEq)]
pub struct SignInView {
    /// Which screen.
    pub step: SignInStep,
    /// The heading.
    pub title: String,
    /// The line under it.
    pub subtitle: String,
    /// The address (the field's text on the address screen, the server's address afterwards).
    pub address: String,
    /// Label of the address field.
    pub address_label: String,
    /// Grey example text of the address field (an address, not translated).
    pub address_placeholder: String,
    /// Label of the name field.
    pub name_label: String,
    /// Label of the password field.
    pub password_label: String,
    /// The main button.
    pub primary_label: String,
    /// The button back to the address field, on the credentials screen and for an address that leads elsewhere.
    pub change_address_label: Option<String>,
    /// A request is running: the button shows it, the fields rest.
    pub busy: bool,
    /// The last failure in words.
    pub error: Option<String>,
    /// Jellyfin or Subsonic, once detected.
    pub server_kind: Option<SourceKind>,
    /// The services the app signs in to, in order (the tiles or the line over the address field).
    pub services: Vec<ServiceRow>,
    /// Which service was detected.
    pub service: Option<MusicService>,
    /// What the server calls itself, once detected.
    pub server_name: Option<String>,
    /// The user's name, once signed in.
    pub user_name: Option<String>,
    /// "Wer hört?": the heading of the row of people, only when the server lists some.
    pub people_title: Option<String>,
    /// The people the server lists (Jellyfin; always empty for Subsonic), shown above the name
    /// field.
    pub people: Vec<PersonRow>,
    /// The name of the person tapped: the name field takes it. The user may still change it.
    pub chosen_name: Option<String>,
    /// The button for Quick Connect, where the server offers it.
    pub quick_connect_label: Option<String>,
    /// The Quick Connect screen, on that step only.
    pub quick_connect: Option<QuickConnectView>,
}

/// The screen for a state.
pub(crate) fn view_of(state: &SignInState, tr: &Translator) -> SignInView {
    let mut view = SignInView {
        step: SignInStep::Address,
        title: tr.t("Wo läuft dein Musikserver?"),
        subtitle: tr
            .t("Swiftly Engine, Jellyfin oder Navidrome, die App erkennt es selbst. https:// kannst du weglassen."),
        address: String::new(),
        address_label: tr.t("Adresse"),
        address_placeholder: "musik.beispiel.de".to_owned(),
        name_label: tr.t("Benutzername"),
        password_label: tr.t("Passwort"),
        primary_label: tr.t("Weiter"),
        change_address_label: None,
        busy: false,
        error: None,
        server_kind: None,
        services: MusicService::ALL
            .map(|service| ServiceRow {
                service,
                name: service.name().to_owned(),
            })
            .to_vec(),
        service: None,
        server_name: None,
        user_name: None,
        people_title: None,
        people: Vec::new(),
        chosen_name: None,
        quick_connect_label: None,
        quick_connect: None,
    };
    match state {
        SignInState::Address { typed, failure } => {
            view.address.clone_from(typed);
            view.error = failure.as_ref().map(|f| failure_text(tr, f));
        }
        SignInState::Detecting { typed } => {
            view.step = SignInStep::Detecting;
            view.address.clone_from(typed);
            view.primary_label = tr.t("Verbinde…");
            view.busy = true;
        }
        SignInState::Moved { name, from, to } => {
            view.step = SignInStep::Moved;
            view.title = tr.t("Dein Server antwortet unter einer anderen Adresse");
            view.subtitle = tr.t_args(
                "%1$@ führt zu %2$@. Melde dich dort nur an, wenn du die Adresse kennst.",
                &[Arg::Str(from.clone()), Arg::Str(to.clone())],
            );
            view.address.clone_from(to);
            view.server_name = Some(name.clone());
            view.primary_label = tr.t("Weiter");
            view.change_address_label = Some(tr.t("Adresse ändern"));
        }
        SignInState::Credentials {
            server,
            failure,
            people,
        } => {
            view.step = SignInStep::Credentials;
            credentials_head(&mut view, server);
            people_rows(&mut view, tr, people);
            view.primary_label = tr.t("Anmelden");
            view.change_address_label = Some(tr.t("Adresse ändern"));
            view.quick_connect_label = people
                .quick_connect
                .then(|| tr.t("Mit Quick Connect anmelden"));
            view.error = failure.as_ref().map(|f| failure_text(tr, f));
        }
        SignInState::QuickConnect { server, phase, .. } => {
            view.step = SignInStep::QuickConnect;
            credentials_head(&mut view, server);
            view.title = tr.t("Quick Connect");
            view.subtitle.clone_from(&server.description);
            view.busy = state.is_busy();
            view.quick_connect = Some(quick_view(tr, server.service, phase));
        }
        SignInState::SigningIn {
            server,
            name,
            people,
        } => {
            view.step = SignInStep::SigningIn;
            credentials_head(&mut view, server);
            people_rows(&mut view, tr, people);
            view.primary_label = tr.t("Anmelden…");
            view.busy = true;
            view.user_name = Some(name.clone());
        }
        SignInState::SignedIn { user_name, server } => {
            view.step = SignInStep::SignedIn;
            credentials_head(&mut view, server);
            view.title = tr.t_args("Angemeldet als %@", &[Arg::Str(user_name.clone())]);
            view.subtitle = server.description.clone();
            view.user_name = Some(user_name.clone());
        }
    }
    view
}

fn quick_view(tr: &Translator, service: MusicService, phase: &QuickPhase) -> QuickConnectView {
    let expired = matches!(phase, QuickPhase::Ended(QuickEnd::Expired));
    let mut view = QuickConnectView {
        code: None,
        title: tr.t(match phase {
            _ if expired => "Code abgelaufen",
            QuickPhase::Ended(_) => "Hat nicht geklappt",
            _ => "Dein Code",
        }),
        expired,
        hint: match service {
            MusicService::Engine => tr.t(
                "Gib diesen Code in Swiftly auf einem Gerät ein, an dem du schon angemeldet bist.",
            ),
            _ => tr.t(
                "Gib diesen Code in Jellyfin auf einem Gerät ein, an dem du schon angemeldet bist.",
            ),
        },
        wait_line: None,
        left: None,
        error: None,
        new_code_label: None,
        password_label: tr.t("Lieber Name und Passwort"),
    };
    match phase {
        QuickPhase::Fetching => view.wait_line = Some(tr.t("Code wird geholt")),
        QuickPhase::Waiting { code, seconds_left } => {
            let left = (*seconds_left).max(0);
            view.code = Some(code.clone());
            view.wait_line = Some(tr.t_args(
                "Warte auf Freigabe · noch %lld:%@",
                &[Arg::Int(left / 60), Arg::Str(format!("{:02}", left % 60))],
            ));
            view.left = Some(QuickConnectDeadline::fraction(left.unsigned_abs()));
        }
        QuickPhase::SigningIn => view.wait_line = Some(tr.t("Anmelden…")),
        QuickPhase::Ended(end) => {
            view.error = Some(match end {
                QuickEnd::Expired => {
                    tr.t("Der Code war zu lange offen. Hol dir einfach einen neuen.")
                }
                QuickEnd::Lost => readable_error(
                    tr,
                    &ErrorKind::Network {
                        code: swiftly_net::url_error::TIMED_OUT,
                    },
                ),
                QuickEnd::Failed(failure) => failure_text(tr, failure),
            });
            view.new_code_label = Some(tr.t("Neuen Code holen"));
        }
    }
    view
}

fn people_rows(view: &mut SignInView, tr: &Translator, people: &People) {
    if people.list.is_empty() {
        return;
    }
    view.people_title = Some(tr.t("Wer hört?"));
    view.people = people
        .list
        .iter()
        .map(|p| PersonRow {
            id: p.id.clone(),
            name: p.name.clone(),
            image_url: p.image_url.clone(),
            chosen: people.chosen.as_deref() == Some(p.id.as_str()),
        })
        .collect();
    view.chosen_name = people.chosen_person().map(|p| p.name.clone());
}

fn credentials_head(view: &mut SignInView, server: &crate::sign_in::Detected) {
    view.title.clone_from(&server.name);
    // The address step's hint does not belong to the fields for name and password.
    view.subtitle.clear();
    view.address.clone_from(&server.address);
    view.server_kind = Some(server.kind);
    view.service = Some(server.service);
    view.server_name = Some(server.name.clone());
}

/// A failure in words: what happened, then what to try.
pub fn failure_text(tr: &Translator, failure: &SignInFailure) -> String {
    match failure {
        SignInFailure::InvalidAddress => tr.t("Das ist keine gültige Adresse."),
        SignInFailure::NoServer | SignInFailure::Music(MusicError::NotSubsonic) => {
            tr.t("Hier läuft weder Jellyfin noch ein Subsonic-Server. Stimmt die Adresse?")
        }
        SignInFailure::Net(ErrorKind::Certificate(reason)) => tr.t(certificate_advice(*reason)),
        SignInFailure::Net(kind) => readable_error(tr, kind),
        SignInFailure::Music(error) => music_error_text(tr, error),
    }
}

/// What is wrong with the certificate and what helps: the sentences of the Player's sign-in.
fn certificate_advice(reason: CertificateReason) -> &'static str {
    match reason {
        CertificateReason::NotTrusted => {
            "Dem Zertifikat des Servers wird nicht vertraut. Meist ist es selbst erstellt. Nimm im WLAN die http-Adresse oder gib dem Server ein echtes Zertifikat, etwa von Let’s Encrypt."
        }
        CertificateReason::Expired => {
            "Das Zertifikat des Servers ist abgelaufen. Erneuere es auf dem Server, dann geht es wieder."
        }
        CertificateReason::AppliesNotYet => {
            "Das Zertifikat des Servers gilt noch nicht. Prüf die Uhrzeit auf dem Server und auf deinem Gerät."
        }
        CertificateReason::OtherAddress => {
            "Das Zertifikat des Servers gehört zu einer anderen Adresse. Nimm die Adresse, für die es ausgestellt ist."
        }
        CertificateReason::Otherwise => {
            "Die sichere Verbindung zum Server kommt nicht zustande. Nimm im WLAN die http-Adresse oder prüf das Zertifikat auf dem Server."
        }
    }
}

pub(crate) fn music_error_text(tr: &Translator, error: &MusicError) -> String {
    match error {
        MusicError::Net(kind) => readable_error(tr, kind),
        MusicError::Http { status } => readable_error(
            tr,
            &ErrorKind::Http {
                status: *status,
                body: None,
            },
        ),
        // Subsonic: 40 is a wrong name or password, 41 a token the server refuses (the password
        // was tried too by then), 44 a wrong API key.
        MusicError::Server {
            code: 40 | 41 | 44, ..
        }
        | MusicError::NotSignedIn => tr.t("Benutzername oder Passwort stimmt nicht."),
        MusicError::Server { code: 50, .. } => tr.t("Dieses Konto darf das nicht."),
        changed if changed.is_playlist_changed() => tr.t(
            "Die Playlist wurde inzwischen woanders geändert. Mach deine Änderung bitte noch mal.",
        ),
        MusicError::Server { .. } | MusicError::Decoding(_) => {
            tr.t("Der Server hat einen Fehler gemeldet.")
        }
        MusicError::NotSubsonic | MusicError::NotFound | MusicError::Unsupported => {
            tr.t("Das gibt es auf dem Server nicht.")
        }
    }
}
