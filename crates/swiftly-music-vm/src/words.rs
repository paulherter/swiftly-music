//! **`MusicWords`: the sentences of states that carry no text of their own** (a notice about another
//! device, the connection check, the empty states of the lyrics, the names of the equalizer
//! presets). Every app shows the same ones.

use swiftly_l10n::{Arg, Locale, Translator};
use swiftly_music::connection::ConnectionCheck;
use swiftly_queue::equalizer::EqPreset;

use crate::connect::ConnectNotice;
use crate::lyrics_part::LyricsState;

/// What stands in the place of the lyrics.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LyricsMessage {
    /// "Kein Songtext".
    pub title: String,
    /// Why.
    pub text: String,
    /// "Erneut versuchen", where that can help (`PlayerIntent::RetryLyrics`).
    pub retry_label: Option<String>,
}

/// The words of one language; cheap to keep.
pub struct MusicWords {
    translator: Translator,
}

impl MusicWords {
    /// The words in `locale`.
    pub fn new(locale: Locale) -> Self {
        Self {
            translator: Translator::new(locale),
        }
    }

    /// The sentence of a short notice about another device.
    pub fn connect_notice(&self, notice: &ConnectNotice) -> String {
        let say =
            |key: &str, device: &String| self.translator.t_args(key, &[Arg::Str(device.clone())]);
        match notice {
            ConnectNotice::NotResponding(d) => say("%@ antwortet nicht.", d),
            ConnectNotice::PlaysHere(d) => say("%@ antwortet nicht. Die Musik spielt hier.", d),
            ConnectNotice::GoneQueueReady(d) => say("%@ ist weg. Die Musik wartet hier.", d),
            ConnectNotice::QueueNotLoaded(d) => say("Die Warteschlange von %@ ging nicht auf.", d),
            ConnectNotice::TakenOver(d) => say(
                "Auf %@ läuft jetzt etwas anderes. Deine Musik wartet hier.",
                d,
            ),
            ConnectNotice::ServerNotReachable(d) => say("%@ kommt nicht an deinen Server.", d),
            ConnectNotice::NothingToPlay(d) => {
                say("Spiel zuerst etwas, dann geht es auf %@ weiter.", d)
            }
            ConnectNotice::SonosNotPossible(d) => say("Mit dieser Anmeldung geht %@ nicht.", d),
        }
    }

    /// The answer of "Verbindung prüfen"; `online`: the device has a network.
    pub fn connection_check(&self, check: &ConnectionCheck, online: bool) -> String {
        let tr = &self.translator;
        match check {
            ConnectionCheck::Ok { ms, .. } => format!("{ms} ms"),
            ConnectionCheck::Unauthorized => tr.t("Nicht angemeldet"),
            ConnectionCheck::Unreachable if !online => tr.t("Kein Netz"),
            ConnectionCheck::Unreachable | ConnectionCheck::Error { .. } => {
                tr.t("Der Server antwortet nicht.")
            }
        }
    }

    /// What stands in the place of the lyrics; `None` while there are lines or they still load.
    /// Lyrics that load for more than twelve seconds count as `Failed`.
    pub fn lyrics(&self, state: LyricsState, online: bool) -> Option<LyricsMessage> {
        let tr = &self.translator;
        let (title, text, retry) = match state {
            LyricsState::Synced | LyricsState::Plain | LyricsState::Loading => return None,
            LyricsState::Missing => (
                tr.t("Kein Songtext"),
                tr.t("Zu diesem Song gibt es keinen Text."),
                false,
            ),
            LyricsState::Disabled => (
                tr.t("Kein Songtext"),
                tr.t("Songtexte sind in den Einstellungen ausgeschaltet."),
                false,
            ),
            LyricsState::Failed if online => (
                tr.t("Text nicht geladen"),
                tr.t("Der Songtext ließ sich gerade nicht laden."),
                true,
            ),
            LyricsState::Failed => (tr.t("Text nicht geladen"), tr.t("Du bist offline."), true),
        };
        Some(LyricsMessage {
            title,
            text,
            retry_label: retry.then(|| tr.t("Erneut versuchen")),
        })
    }

    /// The name of an equalizer preset.
    pub fn eq_preset(&self, preset: EqPreset) -> String {
        let tr = &self.translator;
        match preset {
            EqPreset::Off => tr.t("Aus"),
            EqPreset::Bass => tr.t("Bass"),
            EqPreset::Treble => tr.t("Höhen"),
            EqPreset::Vocal => tr.t("Stimme"),
            EqPreset::Acoustic => tr.t("Akustisch"),
            EqPreset::Electronic => tr.t("Elektronisch"),
            EqPreset::Headphones => tr.t("Kopfhörer"),
            EqPreset::Custom => tr.t("Eigene"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words() -> MusicWords {
        MusicWords::new(Locale::parse("de"))
    }

    #[test]
    fn a_notice_names_the_device() {
        let said = words().connect_notice(&ConnectNotice::GoneQueueReady("Küche".into()));
        assert_eq!(said, "Küche ist weg. Die Musik wartet hier.");
        let english = MusicWords::new(Locale::parse("en"));
        let said = english.connect_notice(&ConnectNotice::NotResponding("Küche".into()));
        assert!(
            said.contains("Küche") && !said.contains("antwortet"),
            "{said}"
        );
    }

    #[test]
    fn the_connection_check_tells_no_network_from_a_silent_server() {
        let w = words();
        let ok = ConnectionCheck::Ok {
            ms: 12,
            server_version: String::new(),
        };
        assert_eq!(w.connection_check(&ok, true), "12 ms");
        let gone = ConnectionCheck::Unreachable;
        assert_eq!(w.connection_check(&gone, false), "Kein Netz");
        assert_eq!(
            w.connection_check(&gone, true),
            "Der Server antwortet nicht."
        );
    }

    #[test]
    fn lyrics_offer_another_try_only_where_it_can_help() {
        let w = words();
        assert_eq!(w.lyrics(LyricsState::Synced, true), None);
        assert_eq!(w.lyrics(LyricsState::Loading, true), None);
        let missing = w.lyrics(LyricsState::Missing, true).expect("a message");
        assert_eq!(missing.title, "Kein Songtext");
        assert_eq!(missing.retry_label, None);
        let failed = w.lyrics(LyricsState::Failed, false).expect("a message");
        assert_eq!(failed.text, "Du bist offline.");
        assert!(failed.retry_label.is_some());
    }
}
