//! What Jellyfin says about a song when it is shown the device profile
//! (`POST /Items/{id}/PlaybackInfo`). Port of `Aushandeln.swift` (`Serverentscheid`,
//! `Geraeteprofil`).
//!
//! The own rule ([`crate::play_rule`]) knows only the device. The server also knows what the
//! admin allows: whether an account may play directly at all, and a top rate for connections
//! from outside. Both are in the answer: `SupportsDirectPlay` / `SupportsDirectStream` and the
//! rate in the `TranscodingUrl`.
//!
//! Not ported: `Entscheidungen`, the lock-guarded cache of decisions per song. That is shell
//! state (a `Mutex<HashMap<String, ServerDecision>>` where the source adapter lives).

use serde_json::{Value, json};

use crate::play_rule::{
    AudioFormat, Conversion, ServerKind, codecs_sorted, containers_sorted, conversion_for,
    conversion_with_limit,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ServerDecision {
    /// The server leaves the file as it is.
    pub direct: bool,
    /// Top rate in kbit/s that the server prescribes for converting.
    pub max_rate: Option<i64>,
}

impl ServerDecision {
    /// From the answer of `PlaybackInfo`; `None` when it says nothing.
    pub fn read(body: &[u8]) -> Option<ServerDecision> {
        let root: Value = serde_json::from_slice(body).ok()?;
        let source = root.get("MediaSources")?.as_array()?.first()?;
        Some(Self::from_media_source(
            source.get("SupportsDirectPlay").and_then(Value::as_bool),
            source.get("SupportsDirectStream").and_then(Value::as_bool),
            source.get("TranscodingUrl").and_then(Value::as_str),
        ))
    }

    /// From the fields of the first media source. Direct when direct play is allowed (default:
    /// yes) or direct stream is (default: no). The rate is the smallest of `audiobitrate` and
    /// `maxstreamingbitrate` in the transcoding URL, in kbit/s.
    pub fn from_media_source(
        supports_direct_play: Option<bool>,
        supports_direct_stream: Option<bool>,
        transcoding_url: Option<&str>,
    ) -> ServerDecision {
        let direct =
            supports_direct_play.unwrap_or(true) || supports_direct_stream.unwrap_or(false);
        let mut rate: Option<i64> = None;
        if let Some(url) = transcoding_url
            && let Some((_, query)) = url.split_once('?')
        {
            let query = query.split('#').next().unwrap_or("");
            for pair in query.split('&') {
                let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
                let name = name.to_lowercase();
                if (name == "audiobitrate" || name == "maxstreamingbitrate")
                    && let Ok(value) = value.parse::<i64>()
                    && value > 0
                {
                    rate = Some(rate.unwrap_or(i64::MAX).min(value / 1000));
                }
            }
        }
        ServerDecision {
            direct,
            max_rate: rate,
        }
    }
}

/// The conversion when the own rule and the server come together; `None` means direct. The
/// stricter limit applies; if the server forbids direct play, it is converted, even what the
/// device could play.
pub fn conversion(
    format: Option<&AudioFormat>,
    at_most: Option<i64>,
    server: Option<&ServerDecision>,
) -> Option<Conversion> {
    let limit = [at_most, server.and_then(|s| s.max_rate)]
        .into_iter()
        .flatten()
        .min();
    if let Some(c) = conversion_with_limit(format, limit) {
        return Some(c);
    }
    let server = server?;
    if server.direct {
        return None;
    }
    let full = conversion_for(ServerKind::Jellyfin);
    Some(Conversion {
        bitrate: full.bitrate.min(limit.unwrap_or(full.bitrate)),
        codec: full.codec,
    })
}

/// The device profile that Jellyfin is shown: the same containers and codecs as
/// [`crate::play_rule`], converted to MP3. Numbers in bit/s as in Jellyfin's schema.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceProfile {
    pub max_streaming_bitrate: i64,
    pub max_static_bitrate: i64,
    pub music_streaming_transcoding_bitrate: i64,
    /// Comma separated, sorted.
    pub direct_play_containers: String,
    /// Comma separated: the sorted codecs, then the PCM variants.
    pub direct_play_codecs: String,
}

impl DeviceProfile {
    /// `at_most` in kbit/s; without a limit 100 000 kbit/s.
    pub fn new(at_most: Option<i64>) -> Self {
        let rate = at_most.unwrap_or(100_000) * 1000;
        let mut codecs = codecs_sorted();
        codecs.extend(["pcm_s16le", "pcm_s24le", "pcm_f32le"]);
        Self {
            max_streaming_bitrate: rate,
            max_static_bitrate: rate,
            music_streaming_transcoding_bitrate: rate.min(320_000),
            direct_play_containers: containers_sorted().join(","),
            direct_play_codecs: codecs.join(","),
        }
    }

    /// The request body `{"DeviceProfile": {...}}`.
    pub fn body(&self) -> Value {
        json!({ "DeviceProfile": {
            "MaxStreamingBitrate": self.max_streaming_bitrate,
            "MaxStaticBitrate": self.max_static_bitrate,
            "MusicStreamingTranscodingBitrate": self.music_streaming_transcoding_bitrate,
            "DirectPlayProfiles": [{
                // l10n:keep (Jellyfin device profile field names and values (protocol vocabulary))
                "Type": "Audio",
                "Container": self.direct_play_containers,
                "AudioCodec": self.direct_play_codecs,
            }],
            "TranscodingProfiles": [{
                // l10n:keep (Jellyfin device profile field names and values (protocol vocabulary))
                "Type": "Audio", "Container": "mp3", "AudioCodec": "mp3",
                "Protocol": "http", "Context": "Streaming", "MaxAudioChannels": "2",
            }],
            "CodecProfiles": [],
            "SubtitleProfiles": [],
        }})
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // tests/fixtures/jf_playbackinfo.json of the Swift tests, inline.
    const PLAYBACKINFO: &str = r#"{"MediaSources":[{"Id":"l1","Container":"flac","SupportsDirectPlay":false,"SupportsDirectStream":false,"SupportsTranscoding":true,"TranscodingUrl":"/Audio/l1/stream.mp3?DeviceId=g&MediaSourceId=l1&AudioCodec=mp3&AudioBitrate=192000&TranscodingMaxAudioChannels=2"}],"PlaySessionId":"abc"}"#;

    fn flac() -> AudioFormat {
        AudioFormat::new(Some("flac"), Some("flac"))
    }

    fn aac() -> AudioFormat {
        AudioFormat {
            bitrate: Some(128),
            ..AudioFormat::new(Some("aac"), Some("m4a"))
        }
    }

    #[test]
    fn the_answer_no_direct_play_rate_from_the_transcoding_url() {
        let e = ServerDecision::read(PLAYBACKINFO.as_bytes()).unwrap();
        assert!(!e.direct);
        assert_eq!(e.max_rate, Some(192));
        assert_eq!(ServerDecision::read(b"{}"), None);
    }

    #[test]
    fn unreadable_or_empty_answers_say_nothing() {
        assert_eq!(ServerDecision::read(b"not json"), None);
        assert_eq!(ServerDecision::read(br#"{"MediaSources":[]}"#), None);
        assert_eq!(ServerDecision::read(br#"{"MediaSources":"x"}"#), None);
    }

    #[test]
    fn direct_defaults_and_the_smallest_rate() {
        // No fields: direct play is allowed by default.
        let d = ServerDecision::read(br#"{"MediaSources":[{}]}"#).unwrap();
        assert!(d.direct);
        assert_eq!(d.max_rate, None);
        // Only direct stream allowed.
        let d = ServerDecision::from_media_source(Some(false), Some(true), None);
        assert!(d.direct);
        // Both rates: the smaller one wins, case of the names does not matter.
        let d = ServerDecision::from_media_source(
            Some(false),
            None,
            Some("/Audio/1/stream.mp3?MaxStreamingBitrate=256000&audioBitRate=192000&x=1"),
        );
        assert_eq!(d.max_rate, Some(192));
        // A zero or broken value is ignored.
        let d = ServerDecision::from_media_source(
            None,
            None,
            Some("/a?AudioBitrate=0&MaxStreamingBitrate=abc"),
        );
        assert_eq!(d.max_rate, None);
    }

    #[test]
    fn the_stricter_limit_applies_when_the_server_forbids_direct_it_converts() {
        let allowed = ServerDecision {
            direct: true,
            max_rate: None,
        };
        let capped = ServerDecision {
            direct: true,
            max_rate: Some(128),
        };
        let forbidden = ServerDecision {
            direct: false,
            max_rate: None,
        };
        assert_eq!(conversion(Some(&flac()), None, Some(&allowed)), None);
        assert_eq!(
            conversion(Some(&flac()), Some(256), Some(&capped)).map(|c| c.bitrate),
            Some(128)
        );
        assert_eq!(
            conversion(Some(&aac()), None, Some(&forbidden)).map(|c| c.bitrate),
            Some(320)
        );
        assert_eq!(conversion(Some(&aac()), Some(192), None), None);
    }

    #[test]
    fn forbidden_direct_with_a_limit_converts_at_the_limit() {
        let forbidden = ServerDecision {
            direct: false,
            max_rate: None,
        };
        // aac 128 is under the limit 192, so the own rule keeps it; the server still forbids direct.
        assert_eq!(
            conversion(Some(&aac()), Some(192), Some(&forbidden)),
            Some(Conversion {
                codec: "mp3".into(),
                bitrate: 192
            })
        );
    }

    #[test]
    fn the_device_profile_names_the_same_containers_as_the_own_rule() {
        let profile = DeviceProfile::new(Some(192));
        let body = profile.body();
        let p = &body["DeviceProfile"];
        assert_eq!(p["MaxStreamingBitrate"].as_i64(), Some(192_000));
        assert_eq!(
            p["MusicStreamingTranscodingBitrate"].as_i64(),
            Some(192_000)
        );
        let direct = &p["DirectPlayProfiles"][0];
        assert!(direct["Container"].as_str().unwrap().contains("flac"));
        assert!(
            direct["AudioCodec"]
                .as_str()
                .unwrap()
                .ends_with("pcm_s16le,pcm_s24le,pcm_f32le")
        );
        assert_eq!(p["TranscodingProfiles"][0]["Container"], "mp3");
    }

    #[test]
    fn the_profile_without_a_limit_caps_transcoding_at_320() {
        let profile = DeviceProfile::new(None);
        assert_eq!(profile.max_streaming_bitrate, 100_000_000);
        assert_eq!(profile.music_streaming_transcoding_bitrate, 320_000);
    }
}
