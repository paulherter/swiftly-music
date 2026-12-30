//! Direct or transcode, and what the badge says. Port of `Abspielregel.swift` plus the types it
//! reads from `Modelle.swift` / `Musikquelle.swift` (`Tonformat`, `Umwandlung`, `Abspielweg`).
//!
//! Swiftly's promise holds here too: the file plays as it is whenever the device can play it.
//! Only what the engine does not decode (WMA, APE, DSD, AC-3 ...) is
//! transcoded, and then the badge says so, quietly.
//!
//! The container and codec lists are what the engine of `swiftly-audio` decodes (Symphonia plus
//! libopus), the same on every platform. The decimal separator of the kHz figure comes in as a
//! `char` (Swift took a `Locale`): `','` for German, `'.'` for English.

/// Which server is behind it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ServerKind {
    Jellyfin,
    Subsonic,
}

/// The format of a file, as far as the server says.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AudioFormat {
    /// `flac`, `mp3`, `aac`, `alac`, `opus`, `vorbis`, `pcm_s16le` ...
    pub codec: Option<String>,
    /// File extension / container: `flac`, `mp3`, `m4a`, `ogg`, `wav` ...
    pub container: Option<String>,
    /// kbit/s.
    pub bitrate: Option<i64>,
    pub bit_depth: Option<i64>,
    /// Hz.
    pub sample_rate: Option<i64>,
    pub channels: Option<i64>,
    /// The media type as the server gives it (`audio/flac`).
    pub mime: Option<String>,
}

impl AudioFormat {
    pub fn new(codec: Option<&str>, container: Option<&str>) -> Self {
        Self {
            codec: codec.map(str::to_owned),
            container: container.map(str::to_owned),
            ..Self::default()
        }
    }
}

/// Where the server converts to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Conversion {
    pub codec: String,
    /// kbit/s.
    pub bitrate: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlayKind {
    /// The file plays as it lies on the server.
    Direct,
    /// The server converts because the device does not play the format.
    Converted,
}

/// How a song gets onto the device: address, kind, and what the badge says about it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlayPath {
    /// The address as text (`https://...` or `file:///...`).
    pub url: String,
    pub mime: Option<String>,
    pub kind: PlayKind,
    /// The format of the file on the server.
    pub format: Option<AudioFormat>,
    /// When converting: the target.
    pub conversion: Option<Conversion>,
    /// Jellyfin's `PlaySessionId`; `None` for Subsonic.
    pub session: Option<String>,
}

impl PlayPath {
    pub fn new(url: &str, kind: PlayKind) -> Self {
        Self {
            url: url.to_owned(),
            mime: None,
            kind,
            format: None,
            conversion: None,
            session: None,
        }
    }

    /// A file on the device (Swift: `URL.isFileURL`).
    pub fn is_file_url(&self) -> bool {
        self.url
            .get(..5)
            .is_some_and(|s| s.eq_ignore_ascii_case("file:"))
    }

    /// The extension of the last path component, query and fragment cut off (Swift:
    /// `URL.pathExtension`); empty when there is none.
    pub fn path_extension(&self) -> String {
        let no_fragment = self.url.split('#').next().unwrap_or("");
        let no_query = no_fragment.split('?').next().unwrap_or("");
        let path = match no_query.split_once("://") {
            Some((_, rest)) => rest.find('/').map_or("", |i| &rest[i..]),
            None => no_query.strip_prefix("file:").unwrap_or(no_query),
        };
        let last = path.rsplit('/').next().unwrap_or("");
        match last.rfind('.') {
            Some(i) if i > 0 => last[i + 1..].to_owned(),
            _ => String::new(),
        }
    }
}

/// Containers the engine opens (Symphonia: FLAC, MP3, MP4/M4A, WAV, AIFF, Ogg, Matroska/WebM).
const CONTAINERS: [&str; 20] = [
    "mp3", "mpeg", "mpga", "m4a", "m4b", "mp4", "aac", "adts", "flac", "wav", "wave", "aif",
    "aiff", "aifc", "alac", "ogg", "oga", "opus", "webm", "mka",
];

/// Codecs the engine decodes itself (`swiftly-audio`): MP3, AAC-LC, ALAC, FLAC, PCM, Vorbis in
/// pure Rust and Opus through libopus. Not decoded, so converted by the server: MP2, AC-3/E-AC-3,
/// WMA, APE, DSD. (HE-AAC and LATM stay on the list from the old platform decoder; Symphonia plays
/// only the core of HE-AAC.) Every engine that plays Opus needs the `opus` feature of
/// `swiftly-audio`; today that is the Apple build, other targets must enable it before they ship.
const CODECS: [&str; 10] = [
    "mp3", "mpeg", "aac", "he-aac", "heaac", "aac_latm", "alac", "flac", "vorbis", "opus",
];

/// Containers that carry Vorbis and Opus for the engine: Ogg, Opus files and WebM/Matroska. The
/// same codec inside MP4 is not opened.
const FREE_CODEC_CONTAINERS: [&str; 6] = ["ogg", "oga", "opus", "webm", "mka", ""];

/// The containers, sorted, for the device profile shown to Jellyfin.
pub fn containers_sorted() -> Vec<&'static str> {
    let mut v = CONTAINERS.to_vec();
    v.sort_unstable();
    v
}

/// The codecs, sorted, for the device profile shown to Jellyfin.
pub fn codecs_sorted() -> Vec<&'static str> {
    let mut v = CODECS.to_vec();
    v.sort_unstable();
    v
}

/// Can the device play the file as it is?
///
/// Without information: yes. The player then tries directly, and only an error would say
/// otherwise; converting on suspicion would be the worse mistake.
pub fn can_play_direct(format: Option<&AudioFormat>) -> bool {
    let Some(format) = format else { return true };
    if let Some(b) = format.container.as_deref().map(str::to_lowercase)
        && !b.is_empty()
        && !CONTAINERS.contains(&b.as_str())
    {
        return false;
    }
    if let Some(c) = format.codec.as_deref().map(str::to_lowercase)
        && !c.is_empty()
        && !codec_ok(&c)
    {
        return false;
    }
    if matches!(
        format.codec.as_deref().map(str::to_lowercase).as_deref(),
        Some("vorbis" | "opus")
    ) && !FREE_CODEC_CONTAINERS.contains(
        &format
            .container
            .as_deref()
            .unwrap_or("")
            .to_lowercase()
            .as_str(),
    ) {
        return false;
    }
    if format.container.is_none()
        && format.codec.is_none()
        && let Some(mime) = format.mime.as_deref().map(str::to_lowercase)
    {
        return mime_ok(&mime);
    }
    true
}

fn codec_ok(codec: &str) -> bool {
    // PCM in all spellings: pcm_s16le, pcm_s24be, pcm_f32le ...
    CODECS.contains(&codec) || codec.starts_with("pcm")
}

fn mime_ok(mime: &str) -> bool {
    [
        "audio/mpeg",
        "audio/mp3",
        "audio/ogg",
        "audio/opus",
        "audio/webm",
        "audio/mp4",
        "audio/x-m4a",
        "audio/aac",
        "audio/flac",
        "audio/x-flac",
        "audio/wav",
        "audio/x-wav",
        "audio/aiff",
        "audio/x-aiff",
    ]
    .contains(&mime)
}

/// Where it is converted to: MP3 at 320 kbit/s, continuous. The same for both servers and on
/// purpose no HLS: one address that carries the access token, and no follow-up addresses.
pub fn conversion_for(_server: ServerKind) -> Conversion {
    Conversion {
        codec: "mp3".to_owned(),
        bitrate: 320,
    }
}

/// Direct or convert, with a top rate; `None` means direct.
///
/// Without a limit the promise from above applies: only what the device does not play is
/// converted. With a limit (a setting per network) also what lies above it is converted:
/// lossless files always, lossy ones when their rate is higher or unknown. Under the limit the
/// file stays as it is.
pub fn conversion_with_limit(
    format: Option<&AudioFormat>,
    limit: Option<i64>,
) -> Option<Conversion> {
    let full = conversion_for(ServerKind::Jellyfin);
    if !can_play_direct(format) {
        return Some(Conversion {
            bitrate: full.bitrate.min(limit.unwrap_or(full.bitrate)),
            codec: full.codec,
        });
    }
    let limit = limit.filter(|l| *l > 0)?;
    if let Some(format) = format
        && !is_lossless(format)
        && let Some(rate) = format.bitrate
        && rate <= limit
    {
        return None;
    }
    Some(Conversion {
        bitrate: full.bitrate.min(limit),
        codec: full.codec,
    })
}

/// The item needs the exact time access (`AVURLAssetPreferPreciseDurationAndTimingKey`).
///
/// Measured on 25.09. (sound recorded in a tap, frequency vs second): in a FLAC file the
/// decoder without this key seeks by an **estimated bit rate**: `seek(58)` reports 58.0 s, 67.5 s
/// was heard; 90 became 116.6 s. A SEEKTABLE changes nothing, a file on the device neither; AAC
/// in M4A lands exactly (58.02 s). With the key FLAC lands at 58.02 s.
///
/// The price: over the network the decoder loads the **whole file** before the item is ready
/// (11.5 MB at 1.5 MB/s: 8.5 s). So only where it counts:
/// - a downloaded file on the device (costs almost nothing, every seek is exact);
/// - a song that **starts in the middle** (back from Sonos, after a restart, an audiobook).
///
/// Converted songs come as MP3 with a fixed rate; there the estimate is right.
pub fn exact_access(path: &PlayPath, start_in_middle: bool) -> bool {
    if path.kind != PlayKind::Direct || !is_flac_file(path) {
        return false;
    }
    path.is_file_url() || start_in_middle
}

/// A FLAC file, not FLAC in MP4: that one has a time index.
pub fn is_flac_file(path: &PlayPath) -> bool {
    if path.path_extension().to_lowercase() == "flac" {
        return true;
    }
    if let Some(b) = path
        .format
        .as_ref()
        .and_then(|f| f.container.as_deref())
        .map(str::to_lowercase)
        && !b.is_empty()
    {
        return b == "flac";
    }
    if let Some(m) = path.mime.as_deref().map(str::to_lowercase) {
        return m == "audio/flac" || m == "audio/x-flac";
    }
    false
}

/// The media type for an extension, if the server names none.
pub fn mime_for_container(container: Option<&str>) -> Option<&'static str> {
    match container?.to_lowercase().as_str() {
        "mp3" | "mpeg" | "mpga" => Some("audio/mpeg"),
        "m4a" | "m4b" | "mp4" | "alac" => Some("audio/mp4"),
        "aac" | "adts" => Some("audio/aac"),
        "flac" => Some("audio/flac"),
        "wav" | "wave" => Some("audio/wav"),
        "aif" | "aiff" | "aifc" => Some("audio/aiff"),
        "caf" => Some("audio/x-caf"),
        _ => None,
    }
}

// MARK: badge

/// The format line of the badge: "FLAC 24/96" for lossless files (bit depth and sample rate),
/// "MP3 320" for lossy ones (bit rate). If the number is missing only the name stands.
pub fn format_label(format: Option<&AudioFormat>, decimal: char) -> Option<String> {
    let format = format?;
    let name = format_name(format)?;
    if is_lossless(format) {
        if let (Some(depth), Some(rate)) = (format.bit_depth, format.sample_rate) {
            return Some(format!("{name} {depth}/{}", kilohertz(rate, decimal)));
        }
        return Some(name);
    }
    if let Some(bitrate) = format.bitrate
        && bitrate > 0
    {
        return Some(format!("{name} {bitrate}"));
    }
    Some(name)
}

/// The line for the target of a conversion, such as "AAC 256".
pub fn conversion_label(conversion: &Conversion) -> String {
    format!("{} {}", conversion.codec.to_uppercase(), conversion.bitrate)
}

/// What the badge of a song says.
pub fn label(path: &PlayPath, decimal: char) -> Option<String> {
    match path.kind {
        PlayKind::Direct => format_label(path.format.as_ref(), decimal),
        PlayKind::Converted => path.conversion.as_ref().map(conversion_label),
    }
}

pub fn is_lossless(format: &AudioFormat) -> bool {
    let c = format.codec.as_deref().unwrap_or("").to_lowercase();
    let b = format.container.as_deref().unwrap_or("").to_lowercase();
    if [
        "flac", "alac", "ape", "wavpack", "wv", "tta", "dsd", "dsf", "dff",
    ]
    .contains(&c.as_str())
    {
        return true;
    }
    if c.starts_with("pcm") {
        return true;
    }
    c.is_empty()
        && [
            "flac", "wav", "wave", "aif", "aiff", "aifc", "ape", "wv", "dsf", "dff",
        ]
        .contains(&b.as_str())
}

/// What the format is called: by the codec, else by the container.
pub fn format_name(format: &AudioFormat) -> Option<String> {
    let c = format.codec.as_deref().unwrap_or("").to_lowercase();
    let b = format.container.as_deref().unwrap_or("").to_lowercase();
    if c.starts_with("pcm") || (c.is_empty() && ["wav", "wave"].contains(&b.as_str())) {
        return Some(if ["aif", "aiff", "aifc"].contains(&b.as_str()) {
            "AIFF".to_owned()
        } else {
            "WAV".to_owned()
        });
    }
    match c.as_str() {
        "" => {}
        "vorbis" => return Some("Vorbis".to_owned()),
        "opus" => return Some("Opus".to_owned()),
        "wmav1" | "wmav2" | "wmapro" | "wmalossless" => return Some("WMA".to_owned()),
        "he-aac" | "heaac" | "aac_latm" => return Some("AAC".to_owned()),
        "mp2" => return Some("MP2".to_owned()),
        "dsd" | "dsd_lsbf" | "dsd_msbf" => return Some("DSD".to_owned()),
        other => return Some(other.to_uppercase()),
    }
    match b.as_str() {
        "" => None,
        "m4a" | "m4b" | "mp4" => Some("AAC".to_owned()),
        "ogg" | "oga" => Some("Vorbis".to_owned()),
        "aif" | "aiff" | "aifc" => Some("AIFF".to_owned()),
        "dsf" | "dff" => Some("DSD".to_owned()),
        "wma" => Some("WMA".to_owned()),
        other => Some(other.to_uppercase()),
    }
}

/// 96000 -> "96", 44100 -> "44,1" (or "44.1"): at most one decimal, no grouping.
pub fn kilohertz(hertz: i64, decimal: char) -> String {
    let tenths = (hertz as f64 / 100.0).round() as i64;
    let (whole, fraction) = (tenths / 10, (tenths % 10).abs());
    if fraction == 0 {
        whole.to_string()
    } else {
        format!("{whole}{decimal}{fraction}")
    }
}

// MARK: a whole album

/// What stands above an album.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AlbumLabel {
    /// Everything plays direct; the label when all songs have the same format.
    Direct(Option<String>),
    /// Everything is converted, to this target.
    Converted(String),
    /// Some direct, some not.
    Mixed,
}

/// The album label from the formats of its songs (`None` entries are songs without a format).
pub fn album_label(
    formats: &[Option<AudioFormat>],
    server: ServerKind,
    decimal: char,
) -> Option<AlbumLabel> {
    if formats.is_empty() {
        return None;
    }
    let direct = formats
        .iter()
        .filter(|f| can_play_direct(f.as_ref()))
        .count();
    if direct == formats.len() {
        let mut labels: Vec<String> = formats
            .iter()
            .map(|f| format_label(f.as_ref(), decimal).unwrap_or_default())
            .collect();
        labels.sort();
        labels.dedup();
        if labels.len() == 1 && !labels[0].is_empty() {
            return Some(AlbumLabel::Direct(labels.pop()));
        }
        return Some(AlbumLabel::Direct(None));
    }
    if direct == 0 {
        return Some(AlbumLabel::Converted(conversion_label(&conversion_for(
            server,
        ))));
    }
    Some(AlbumLabel::Mixed)
}

#[cfg(test)]
mod tests {
    use super::*;

    const DE: char = ',';
    const EN: char = '.';

    fn f(codec: Option<&str>, container: Option<&str>) -> AudioFormat {
        AudioFormat::new(codec, container)
    }

    fn mime_only(m: &str) -> AudioFormat {
        AudioFormat {
            mime: Some(m.into()),
            ..AudioFormat::default()
        }
    }

    fn full(
        codec: &str,
        container: Option<&str>,
        depth: Option<i64>,
        rate: Option<i64>,
        bitrate: Option<i64>,
    ) -> AudioFormat {
        AudioFormat {
            codec: Some(codec.into()),
            container: container.map(str::to_owned),
            bit_depth: depth,
            sample_rate: rate,
            bitrate,
            ..AudioFormat::default()
        }
    }

    #[test]
    fn what_the_phone_can_plays_direct() {
        let cases = [
            f(Some("flac"), Some("flac")),
            f(Some("mp3"), Some("mp3")),
            f(Some("aac"), Some("m4a")),
            f(Some("alac"), Some("m4a")),
            f(Some("vorbis"), Some("ogg")),
            f(Some("opus"), Some("ogg")),
            f(Some("opus"), Some("opus")),
            f(Some("opus"), Some("webm")),
            f(Some("pcm_s24le"), Some("wav")),
            f(None, Some("aiff")),
            mime_only("audio/flac"),
            mime_only("audio/ogg"),
        ];
        for c in &cases {
            assert!(can_play_direct(Some(c)), "{c:?}");
        }
    }

    #[test]
    fn what_it_cannot_is_converted() {
        let cases = [
            f(Some("opus"), Some("m4a")),
            f(Some("vorbis"), Some("mp4")),
            f(Some("wmav2"), Some("wma")),
            f(Some("ape"), Some("ape")),
            f(Some("ac3"), None),
            f(Some("eac3"), None),
            f(Some("mp2"), None),
            f(None, Some("dsf")),
            mime_only("audio/x-ms-wma"),
        ];
        for c in &cases {
            assert!(!can_play_direct(Some(c)), "{c:?}");
        }
    }

    /// Without information it is tried directly: converting on suspicion would be the worse
    /// mistake.
    #[test]
    fn without_information_direct() {
        assert!(can_play_direct(None));
        assert!(can_play_direct(Some(&AudioFormat::default())));
    }

    #[test]
    fn badge_lossless_with_depth_and_rate_lossy_with_bitrate() {
        let flac_24_96 = full("flac", Some("flac"), Some(24), Some(96000), None);
        assert_eq!(
            format_label(Some(&flac_24_96), DE).as_deref(),
            Some("FLAC 24/96")
        );
        let flac_16_44 = full("flac", None, Some(16), Some(44100), None);
        assert_eq!(
            format_label(Some(&flac_16_44), DE).as_deref(),
            Some("FLAC 16/44,1")
        );
        assert_eq!(
            format_label(Some(&flac_16_44), EN).as_deref(),
            Some("FLAC 16/44.1")
        );
        let alac = full("alac", Some("m4a"), Some(24), Some(48000), None);
        assert_eq!(format_label(Some(&alac), DE).as_deref(), Some("ALAC 24/48"));
        let mp3 = full("mp3", None, None, None, Some(320));
        assert_eq!(format_label(Some(&mp3), DE).as_deref(), Some("MP3 320"));
        let aac = full("aac", Some("m4a"), None, None, Some(256));
        assert_eq!(format_label(Some(&aac), DE).as_deref(), Some("AAC 256"));
        assert_eq!(
            format_label(Some(&f(Some("flac"), None)), DE).as_deref(),
            Some("FLAC")
        );
        let pcm = full("pcm_s16le", Some("wav"), Some(16), Some(44100), None);
        assert_eq!(format_label(Some(&pcm), EN).as_deref(), Some("WAV 16/44.1"));
        let m4a = AudioFormat {
            container: Some("m4a".into()),
            bitrate: Some(256),
            ..AudioFormat::default()
        };
        assert_eq!(format_label(Some(&m4a), DE).as_deref(), Some("AAC 256"));
        let vorbis = full("vorbis", Some("ogg"), None, None, Some(192));
        assert_eq!(
            format_label(Some(&vorbis), DE).as_deref(),
            Some("Vorbis 192")
        );
        assert_eq!(format_label(None, DE), None);
    }

    #[test]
    fn converted_goes_to_mp3_320() {
        assert_eq!(
            conversion_label(&conversion_for(ServerKind::Jellyfin)),
            "MP3 320"
        );
        assert_eq!(
            conversion_label(&conversion_for(ServerKind::Subsonic)),
            "MP3 320"
        );
    }

    #[test]
    fn kilohertz_has_at_most_one_decimal_and_no_grouping() {
        assert_eq!(kilohertz(96000, DE), "96");
        assert_eq!(kilohertz(44100, DE), "44,1");
        assert_eq!(kilohertz(48000, EN), "48");
        assert_eq!(kilohertz(88200, EN), "88.2");
        assert_eq!(kilohertz(176400, EN), "176.4");
        assert_eq!(kilohertz(192000, EN), "192");
    }

    #[test]
    fn an_album_one_format_several_or_partly_converted() {
        let flac = Some(AudioFormat {
            codec: Some("flac".into()),
            bit_depth: Some(24),
            sample_rate: Some(96000),
            ..AudioFormat::default()
        });
        let mp3 = Some(full("mp3", None, None, None, Some(320)));
        let ogg = Some(f(Some("wmav2"), Some("wma")));
        use AlbumLabel::*;
        let label = |v: Vec<Option<AudioFormat>>, s| album_label(&v, s, DE);
        assert_eq!(
            label(vec![flac.clone(), flac.clone()], ServerKind::Jellyfin),
            Some(Direct(Some("FLAC 24/96".into())))
        );
        assert_eq!(
            label(vec![flac.clone(), mp3], ServerKind::Jellyfin),
            Some(Direct(None))
        );
        assert_eq!(
            label(vec![ogg.clone(), ogg.clone()], ServerKind::Subsonic),
            Some(Converted("MP3 320".into()))
        );
        assert_eq!(label(vec![flac, ogg], ServerKind::Subsonic), Some(Mixed));
        assert_eq!(album_label(&[], ServerKind::Subsonic, DE), None);
    }

    // Exact time access for FLAC (Swift: GenauerZugriffTests).

    fn path(url: &str) -> PlayPath {
        PlayPath::new(url, PlayKind::Direct)
    }

    fn flac_format() -> Option<AudioFormat> {
        Some(f(Some("flac"), Some("flac")))
    }

    #[test]
    fn flac_from_the_server_only_when_it_starts_in_the_middle() {
        let mut w = path("https://s/Audio/1/stream.flac?static=true");
        w.format = flac_format();
        assert!(exact_access(&w, true));
        assert!(!exact_access(&w, false));
    }

    #[test]
    fn flac_on_the_device_always() {
        let w = path("file:///ablage/1.flac");
        assert!(exact_access(&w, false));
    }

    #[test]
    fn subsonic_without_an_extension_recognised_by_format_or_media_type() {
        let mut w = path("https://s/rest/stream.view?id=1");
        w.format = flac_format();
        assert!(exact_access(&w, true));
        let mut w = path("https://s/rest/stream.view?id=1");
        w.mime = Some("audio/x-flac".into());
        assert!(exact_access(&w, true));
    }

    #[test]
    fn never_for_mp4_mp3_aac_or_converted() {
        let mut w = path("https://s/Audio/1/stream.m4a");
        w.format = Some(f(Some("flac"), Some("m4a")));
        assert!(!exact_access(&w, true));
        assert!(!exact_access(&path("https://s/Audio/1/stream.mp3"), true));
        assert!(!exact_access(&path("file:///ablage/1.m4a"), true));
        let mut w = PlayPath::new("https://s/Audio/1/stream.mp3", PlayKind::Converted);
        w.format = flac_format();
        assert!(!exact_access(&w, true));
    }

    // Top rate per network (Swift: HoechstrateTests).

    fn lossless() -> AudioFormat {
        f(Some("flac"), Some("flac"))
    }

    fn mp3_high() -> AudioFormat {
        full("mp3", Some("mp3"), None, None, Some(320))
    }

    fn aac_low() -> AudioFormat {
        full("aac", Some("m4a"), None, None, Some(128))
    }

    fn ogg160() -> AudioFormat {
        full("wmav2", Some("wma"), None, None, Some(160))
    }

    #[test]
    fn without_a_limit_direct_what_the_device_plays_the_rest_at_320() {
        assert_eq!(conversion_with_limit(Some(&lossless()), None), None);
        assert_eq!(conversion_with_limit(Some(&mp3_high()), None), None);
        assert_eq!(
            conversion_with_limit(Some(&ogg160()), None).map(|c| c.bitrate),
            Some(320)
        );
    }

    #[test]
    fn with_a_limit_lossless_and_too_high_rates_are_converted_low_ones_stay() {
        assert_eq!(
            conversion_with_limit(Some(&lossless()), Some(192)),
            Some(Conversion {
                codec: "mp3".into(),
                bitrate: 192
            })
        );
        assert_eq!(
            conversion_with_limit(Some(&mp3_high()), Some(192)).map(|c| c.bitrate),
            Some(192)
        );
        assert_eq!(conversion_with_limit(Some(&aac_low()), Some(192)), None);
        assert_eq!(
            conversion_with_limit(Some(&ogg160()), Some(128)).map(|c| c.bitrate),
            Some(128)
        );
        // Unknown rate: rather convert than give away the data volume.
        assert_eq!(
            conversion_with_limit(None, Some(128)).map(|c| c.bitrate),
            Some(128)
        );
    }

    #[test]
    fn a_zero_limit_means_no_limit() {
        assert_eq!(conversion_with_limit(Some(&lossless()), Some(0)), None);
    }

    #[test]
    fn path_parts() {
        assert_eq!(
            path("https://s/rest/stream.view?id=1&format=raw").path_extension(),
            "view"
        );
        assert_eq!(
            path("https://s/Audio/1/stream.flac?static=true").path_extension(),
            "flac"
        );
        assert_eq!(path("file:///ablage/1.flac").path_extension(), "flac");
        assert_eq!(path("https://s.example/a.b/stream").path_extension(), "");
        assert_eq!(path("https://s.example").path_extension(), "");
        assert!(path("file:///x").is_file_url());
        assert!(!path("https://s/x").is_file_url());
    }

    #[test]
    fn media_type_for_an_extension() {
        assert_eq!(mime_for_container(Some("FLAC")), Some("audio/flac"));
        assert_eq!(mime_for_container(Some("m4b")), Some("audio/mp4"));
        assert_eq!(mime_for_container(Some("ogg")), None);
        assert_eq!(mime_for_container(None), None);
    }
}
