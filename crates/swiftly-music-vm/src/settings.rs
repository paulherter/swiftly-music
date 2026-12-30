//! **`MusicSettingsVm`: the settings of Swiftly Music in the core.** The app keeps no setting of
//! its own (no `UserDefaults`): every switch reads and writes the typed keys of `swiftly-settings`
//! over the host's key-value store, and everyone who depends on a setting (the player: quality,
//! loudness, scrobble; the pages: lyrics, cover tint) is told when it changes.
//!
//! Same pattern as the other view models: `part()` is an `Arc` snapshot, `send(intent)` changes a
//! setting, `version()` and `changed(seen)` tell the host when to read again. Keys (see
//! `swiftly_settings::keys`): `quality.wifi_kbps`, `quality.cellular_kbps`, `quality.download_kbps`, `offline.wifi_only`
//! (this device only), `smart.budget_gb` and `smart.favourites|recent|frequent|new` (smart downloads, this
//! device only), `playback.loudness_levelling`, `playback.autoplay_similar` (the radio: on by
//! default, the player reads it), `library.downloaded_only` (the library shows only downloaded content, synced), `playback.lyrics`, `playback.scrobble`,
//! `playback.crossfade_s`, `playback.eq_preset` and `playback.eq_custom` (this device only: the sound depends on the
//! speakers), `appearance.cover_tint` (synced with the account). After a sync the host sends
//! [`MusicSettingsIntent::Reload`].

use std::sync::{Arc, Mutex, PoisonError};

use swiftly_music::offline::{SmartBudget, SmartKind, SmartKinds, SmartSettings};
use swiftly_queue::crossfade::clamp_seconds;
use swiftly_queue::equalizer::{
    EQ_BANDS, EqGains, EqPreset, EqSettings, clamp_gain, encode_gains, parse_gains,
};
use swiftly_queue::network::Connection;
use swiftly_runtime::bell::Changed;
use swiftly_settings::keys::{
    APPEARANCE_COVER_TINT, LIBRARY_DOWNLOADED_ONLY, OFFLINE_WIFI_ONLY, PLAYBACK_AUTOPLAY_SIMILAR,
    PLAYBACK_CROSSFADE_S, PLAYBACK_EQ_CUSTOM, PLAYBACK_EQ_PRESET, PLAYBACK_LOUDNESS_LEVELLING,
    PLAYBACK_LYRICS, PLAYBACK_LYRICS_ONLINE, PLAYBACK_SCROBBLE, QUALITY_CELLULAR_KBPS,
    QUALITY_DOWNLOAD_KBPS, QUALITY_WIFI_KBPS, REQUESTS_WANTED, SMART_BUDGET_GB, SMART_FAVOURITES,
    SMART_FREQUENT, SMART_NEW, SMART_RECENT, START_ASK_WHO, SWIFTLY_CONNECT,
};
use swiftly_settings::{KeyValueStore, Settings, StoreError, Value};

use crate::cell::Cell;

/// Bits of the parts of [`MusicSettingsVm`].
pub mod part {
    /// All settings.
    pub const SETTINGS: u32 = 1;
}

/// The qualities the screen offers in kbit/s (Wi-Fi, mobile, downloads); 0 is the original file.
pub const QUALITY_LEVELS: [u32; 5] = [0, 320, 256, 192, 128];

/// Every setting, as the screen reads it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MusicSettingsPart {
    /// Highest stream quality on Wi-Fi in kbit/s, 0 = original (one of [`QUALITY_LEVELS`]).
    pub quality_wifi_kbps: u32,
    /// The same on a mobile network.
    pub quality_cellular_kbps: u32,
    /// Level the loudness of the songs.
    pub loudness_levelling: bool,
    /// Seconds of crossfade between songs, 0 = off (exact gapless), at most 12.
    pub crossfade_s: u32,
    /// The equalizer preset (`Off` passes the sound untouched).
    pub eq_preset: EqPreset,
    /// The user's own curve in whole dB per band (31 Hz to 16 kHz), kept when another preset is chosen.
    pub eq_custom: [i32; EQ_BANDS],
    /// Show lyrics.
    pub lyrics: bool,
    /// Songtexte aus dem Netz (LrcLib): ask lrclib.net when the server has no lyrics.
    pub lyrics_online: bool,
    /// Report plays to the server (scrobble).
    pub scrobble: bool,
    /// Keep playing similar songs (the server's mix) when the queue runs out. On by default.
    pub autoplay_similar: bool,
    /// Colour the pages from the cover.
    pub cover_tint: bool,
    /// Download only over Wi-Fi.
    pub wifi_only_downloads: bool,
    /// The library shows only what is downloaded, also with network ("Nur Heruntergeladenes"). Off by default.
    pub downloaded_only: bool,
    /// Smart downloads: how much, and which kinds of songs.
    pub smart: SmartSettings,
    /// Highest quality of downloaded songs in kbit/s, 0 = original. Holds for what loads from now on; files on the
    /// device stay as they are.
    pub quality_download_kbps: u32,
    /// "Anfragen": show what asks the server for missing music (where it can be asked at all). On by default.
    pub requests: bool,
    /// "Beim Start fragen": ask who listens at a cold start when several accounts are signed in. On by default.
    pub ask_who: bool,
    /// "Swiftly Connect": this device shows what plays on the others and is shown to them. Off: it plays for itself.
    /// On by default, this device only.
    pub swiftly_connect: bool,
}

impl MusicSettingsPart {
    /// The equalizer curve that plays now in dB (all zero = bypassed).
    pub fn eq_gains(&self) -> EqGains {
        EqSettings {
            preset: self.eq_preset,
            custom: self.eq_custom.map(|g| g as f32),
        }
        .gains()
    }

    /// The highest rate for the network the device is in; `None` = the original file. Without a
    /// network the Wi-Fi rate applies (the answer is only used when something can load).
    pub fn max_kbps(&self, connection: Connection) -> Option<u32> {
        let kbps = match connection {
            Connection::Cellular => self.quality_cellular_kbps,
            Connection::Wifi | Connection::None => self.quality_wifi_kbps,
        };
        (kbps > 0).then_some(kbps)
    }

    /// The highest rate for a download, whatever the network; `None` = the original file.
    pub fn download_kbps(&self) -> Option<u32> {
        (self.quality_download_kbps > 0).then_some(self.quality_download_kbps)
    }
}

/// What the settings screen sends.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MusicSettingsIntent {
    /// Quality on Wi-Fi; anything else than a level snaps to the nearest one.
    SetQualityWifi(u32),
    /// Quality on a mobile network.
    SetQualityCellular(u32),
    /// Quality of downloaded songs.
    SetQualityDownload(u32),
    /// Loudness levelling.
    SetLoudnessLevelling(bool),
    /// Crossfade length in seconds (0 = off, clamped to 12).
    SetCrossfade(u32),
    /// Equalizer preset.
    SetEqPreset(EqPreset),
    /// One band of the user's own curve (`band` 0 = 31 Hz … 9 = 16 kHz, `db` clamped to -12..12). When a
    /// fixed preset is on, its curve is copied into the custom one first and the preset becomes `Custom`.
    SetEqBand {
        /// The band, 0 to 9.
        band: u32,
        /// The gain in dB.
        db: i32,
    },
    /// Lyrics.
    SetLyrics(bool),
    /// Songtexte aus dem Netz (LrcLib).
    SetLyricsOnline(bool),
    /// Scrobbling.
    SetScrobble(bool),
    /// Keep playing similar songs when the queue runs out (the radio).
    SetAutoplaySimilar(bool),
    /// Cover tint.
    SetCoverTint(bool),
    /// Downloads only over Wi-Fi.
    SetWifiOnlyDownloads(bool),
    /// The library shows only downloaded content, also with network.
    SetDownloadedOnly(bool),
    /// Smart downloads: how much may stay on the device (anything else than a level snaps to the
    /// nearest one, 0 is off).
    SetSmartBudget(SmartBudget),
    /// Smart downloads: one kind of songs on or off.
    SetSmartKind(SmartKind, bool),
    /// "Anfragen".
    SetRequests(bool),
    /// "Beim Start fragen".
    SetAskWho(bool),
    /// "Swiftly Connect".
    SetSwiftlyConnect(bool),
    /// Read the store again (after a sync brought other values).
    Reload,
}

/// The nearest offered level.
fn snap(kbps: i64) -> u32 {
    let kbps = u32::try_from(kbps.max(0)).unwrap_or(u32::MAX);
    if kbps == 0 {
        return 0;
    }
    QUALITY_LEVELS
        .iter()
        .copied()
        .filter(|l| *l > 0)
        .min_by_key(|l| l.abs_diff(kbps))
        .unwrap_or(0)
}

/// The host's store behind a typed [`Settings`].
pub(crate) struct Shared(pub(crate) Arc<dyn KeyValueStore>);

impl KeyValueStore for Shared {
    fn get(&self, key: &str) -> Option<Value> {
        self.0.get(key)
    }
    fn set(&self, key: &str, value: Value) -> Result<(), StoreError> {
        self.0.set(key, value)
    }
    fn remove(&self, key: &str) -> Result<(), StoreError> {
        self.0.remove(key)
    }
    fn keys(&self) -> Vec<String> {
        self.0.keys()
    }
    fn is_unreadable(&self, key: &str) -> bool {
        self.0.is_unreadable(key)
    }
}

type Listener = Box<dyn Fn(&MusicSettingsPart) -> bool + Send + Sync>;

struct Inner {
    settings: Settings<Shared>,
    cell: Cell<MusicSettingsPart>,
    /// Anyone who depends on a setting: told the new snapshot, answers whether it is still alive.
    listeners: Mutex<Vec<Listener>>,
    /// Writes and reloads are serialised, so two threads cannot publish the older read last.
    write: Mutex<()>,
}

/// The settings view model. Cheap to clone; clones share everything.
#[derive(Clone)]
pub struct MusicSettingsVm {
    inner: Arc<Inner>,
}

fn read(settings: &Settings<Shared>) -> MusicSettingsPart {
    MusicSettingsPart {
        quality_wifi_kbps: snap(settings.get(&QUALITY_WIFI_KBPS)),
        quality_cellular_kbps: snap(settings.get(&QUALITY_CELLULAR_KBPS)),
        loudness_levelling: settings.get(&PLAYBACK_LOUDNESS_LEVELLING),
        crossfade_s: clamp_seconds(settings.get(&PLAYBACK_CROSSFADE_S)),
        eq_preset: EqPreset::from_id(&settings.get(&PLAYBACK_EQ_PRESET)),
        eq_custom: parse_gains(&settings.get(&PLAYBACK_EQ_CUSTOM)).map(|g| g.round() as i32),
        lyrics: settings.get(&PLAYBACK_LYRICS),
        lyrics_online: settings.get(&PLAYBACK_LYRICS_ONLINE),
        scrobble: settings.get(&PLAYBACK_SCROBBLE),
        autoplay_similar: settings.get(&PLAYBACK_AUTOPLAY_SIMILAR),
        cover_tint: settings.get(&APPEARANCE_COVER_TINT),
        wifi_only_downloads: settings.get(&OFFLINE_WIFI_ONLY),
        downloaded_only: settings.get(&LIBRARY_DOWNLOADED_ONLY),
        smart: SmartSettings {
            budget: SmartBudget::from_gb(settings.get(&SMART_BUDGET_GB)),
            kinds: SmartKinds {
                favourites: settings.get(&SMART_FAVOURITES),
                recent: settings.get(&SMART_RECENT),
                frequent: settings.get(&SMART_FREQUENT),
                new: settings.get(&SMART_NEW),
            },
        },
        quality_download_kbps: snap(settings.get(&QUALITY_DOWNLOAD_KBPS)),
        requests: settings.get(&REQUESTS_WANTED),
        ask_who: settings.get(&START_ASK_WHO),
        swiftly_connect: settings.get(&SWIFTLY_CONNECT),
    }
}

impl MusicSettingsVm {
    /// Over the host's key-value store.
    pub fn new(store: Arc<dyn KeyValueStore>) -> Self {
        let settings = Settings::new(Shared(store));
        let part = read(&settings);
        Self {
            inner: Arc::new(Inner {
                settings,
                cell: Cell::new(part),
                listeners: Mutex::new(Vec::new()),
                write: Mutex::new(()),
            }),
        }
    }

    /// All settings now.
    pub fn part(&self) -> Arc<MusicSettingsPart> {
        self.inner.cell.get()
    }

    /// The version; moves when a setting changed.
    pub fn version(&self) -> u64 {
        self.inner.cell.version()
    }

    /// Waits until the version is newer than `seen`; the answer names the part ([`part`]).
    pub fn changed(&self, seen: u64) -> Changed {
        self.inner.cell.changed(seen)
    }

    /// Tells `listener` the new settings after every change. It returns whether it still lives;
    /// a listener that answers `false` is dropped.
    pub fn listen(&self, listener: impl Fn(&MusicSettingsPart) -> bool + Send + Sync + 'static) {
        self.inner
            .listeners
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(Box::new(listener));
    }

    /// Changes a setting (and tells whoever depends on it).
    pub fn send(&self, intent: MusicSettingsIntent) {
        let _guard = self
            .inner
            .write
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let s = &self.inner.settings;
        // A store that refuses leaves the old value: the read below shows what is really kept.
        let _ = match intent {
            MusicSettingsIntent::SetQualityWifi(k) => {
                s.set(&QUALITY_WIFI_KBPS, i64::from(snap(i64::from(k))))
            }
            MusicSettingsIntent::SetQualityCellular(k) => {
                s.set(&QUALITY_CELLULAR_KBPS, i64::from(snap(i64::from(k))))
            }
            MusicSettingsIntent::SetQualityDownload(k) => {
                s.set(&QUALITY_DOWNLOAD_KBPS, i64::from(snap(i64::from(k))))
            }
            MusicSettingsIntent::SetLoudnessLevelling(on) => {
                s.set(&PLAYBACK_LOUDNESS_LEVELLING, on)
            }
            MusicSettingsIntent::SetCrossfade(seconds) => s.set(
                &PLAYBACK_CROSSFADE_S,
                i64::from(clamp_seconds(i64::from(seconds))),
            ),
            MusicSettingsIntent::SetEqPreset(preset) => {
                s.set(&PLAYBACK_EQ_PRESET, preset.id().to_owned())
            }
            MusicSettingsIntent::SetEqBand { band, db } => {
                let band = usize::try_from(band).unwrap_or(EQ_BANDS);
                if band >= EQ_BANDS {
                    Ok(())
                } else {
                    let now = read(s);
                    let mut gains = if now.eq_preset == EqPreset::Custom {
                        now.eq_custom.map(|g| g as f32)
                    } else {
                        now.eq_preset.gains().map(f32::round)
                    };
                    gains[band] = clamp_gain(db as f32);
                    s.set(&PLAYBACK_EQ_CUSTOM, encode_gains(&gains))
                        .and_then(|()| s.set(&PLAYBACK_EQ_PRESET, EqPreset::Custom.id().to_owned()))
                }
            }
            MusicSettingsIntent::SetLyrics(on) => s.set(&PLAYBACK_LYRICS, on),
            MusicSettingsIntent::SetLyricsOnline(on) => s.set(&PLAYBACK_LYRICS_ONLINE, on),
            MusicSettingsIntent::SetScrobble(on) => s.set(&PLAYBACK_SCROBBLE, on),
            MusicSettingsIntent::SetAutoplaySimilar(on) => s.set(&PLAYBACK_AUTOPLAY_SIMILAR, on),
            MusicSettingsIntent::SetCoverTint(on) => s.set(&APPEARANCE_COVER_TINT, on),
            MusicSettingsIntent::SetWifiOnlyDownloads(on) => s.set(&OFFLINE_WIFI_ONLY, on),
            MusicSettingsIntent::SetDownloadedOnly(on) => s.set(&LIBRARY_DOWNLOADED_ONLY, on),
            MusicSettingsIntent::SetSmartBudget(budget) => {
                s.set(&SMART_BUDGET_GB, i64::from(budget.gb()))
            }
            MusicSettingsIntent::SetSmartKind(kind, on) => match kind {
                SmartKind::Favourites => s.set(&SMART_FAVOURITES, on),
                SmartKind::Recent => s.set(&SMART_RECENT, on),
                SmartKind::Frequent => s.set(&SMART_FREQUENT, on),
                SmartKind::New => s.set(&SMART_NEW, on),
            },
            MusicSettingsIntent::SetRequests(on) => s.set(&REQUESTS_WANTED, on),
            MusicSettingsIntent::SetAskWho(on) => s.set(&START_ASK_WHO, on),
            MusicSettingsIntent::SetSwiftlyConnect(on) => s.set(&SWIFTLY_CONNECT, on),
            MusicSettingsIntent::Reload => Ok(()),
        };
        let part = read(s);
        let before = self.inner.cell.get();
        if *before == part {
            return;
        }
        self.inner.cell.put(part.clone());
        let mut listeners = self
            .inner
            .listeners
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        listeners.retain(|l| l(&part));
    }
}
