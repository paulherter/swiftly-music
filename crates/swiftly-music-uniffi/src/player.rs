//! The audio player as an object.

use std::sync::{Arc, Mutex};

use swiftly_music_vm as vm;

use crate::engine::AudioEvent;
use crate::error::CoreError;
use crate::records::{
    Change, CoverTint, LyricsPart, LyricsUpdate, NowPart, PlayerIntent, PlayerSettings, QueuePart,
    QueueUpdate, SleepMenu, SleepPart, VolumePart, index_out,
};
use crate::transport::CoreTransport;

/// The player: `send` intents, feed `engine_event`, read `now` and `queue`, wait on `changed`.
#[derive(uniffi::Object)]
pub struct PlayerVm {
    vm: vm::PlayerVm<CoreTransport>,
    /// The engine's events find the view model through this slot (weakly), so the view model does not
    /// own itself through the engine.
    _slot: Arc<Mutex<Option<vm::PlayerVm<CoreTransport>>>>,
}

impl PlayerVm {
    pub(crate) fn wrap(
        vm: vm::PlayerVm<CoreTransport>,
        slot: Arc<Mutex<Option<vm::PlayerVm<CoreTransport>>>>,
    ) -> Arc<Self> {
        Arc::new(Self { vm, _slot: slot })
    }

    pub(crate) fn vm(&self) -> vm::PlayerVm<CoreTransport> {
        self.vm.clone()
    }

    /// What an album page hands its play requests to.
    pub(crate) fn sink(&self) -> Arc<dyn vm::PlaySink> {
        Arc::new(self.vm.clone())
    }
}

#[uniffi::export]
impl PlayerVm {
    /// What plays now.
    pub fn now(&self) -> NowPart {
        NowPart::from(&*self.vm.now())
    }

    /// The queue in play order.
    pub fn queue(&self) -> QueuePart {
        QueuePart::from(&*self.vm.queue())
    }

    /// The lyrics of the running song: moves only when the state, the lines or the current line
    /// change (`part_player_lyrics`).
    pub fn lyrics(&self) -> LyricsPart {
        LyricsPart::from(&*self.vm.lyrics())
    }

    /// The queue for a screen that has the rows of version `seen` (`None`: has none): a song change
    /// brings the new index, not thousands of rows. Call it off the UI thread, the first answer of a
    /// long queue is big.
    pub fn queue_since(&self, seen: Option<u64>) -> QueueUpdate {
        QueueUpdate::since(&self.vm.queue(), seen)
    }

    /// The lyrics for a screen that has the text of version `seen` (`None`: has none): while a song
    /// is sung this is one number per line.
    pub fn lyrics_since(&self, seen: Option<u64>) -> LyricsUpdate {
        LyricsUpdate::since(&self.vm.lyrics(), seen)
    }

    /// The lyrics line sung at `position_ms` (milliseconds into the song): a binary search over the
    /// start times with the same short lead as `LyricsPart.current`. `None` before the first line
    /// and unless the state is `Synced`. For a scrub that previews the line under the thumb.
    pub fn lyrics_line_at(&self, position_ms: u64) -> Option<u32> {
        self.vm.lyrics_line_at(position_ms).map(index_out)
    }

    /// The sleep timer: what is picked, when it ends, whether the sound fades (`part_player_sleep`).
    pub fn sleep(&self) -> SleepPart {
        *self.vm.sleep()
    }

    /// How loud this device plays (`part_player_volume`). While Sonos or another device plays, its
    /// own volume counts (`ConnectView`).
    pub fn volume(&self) -> VolumePart {
        self.vm.volume().into()
    }

    /// The language (`de`, `en`, `ru`) of `NowPart.error` and `NowPart.notice`; set it once after
    /// the player was made.
    pub fn set_locale(&self, locale: String) {
        self.vm.set_locale(swiftly_l10n::Locale::parse(&locale));
    }

    /// The sleep timer menu in `locale` (`de`, `en`, `ru`), the running choice marked.
    pub fn sleep_menu(&self, locale: String) -> SleepMenu {
        self.vm.sleep_menu(swiftly_l10n::Locale::parse(&locale))
    }

    /// The monotonic time (seconds) that `PositionAnchor.mono_at` is measured on: the position now
    /// is `pos + rate * (mono_now() - mono_at)`.
    pub fn mono_now(&self) -> f64 {
        self.vm.mono_now()
    }

    /// The version of the view model.
    pub fn version(&self) -> u64 {
        self.vm.version()
    }

    /// The id of the track that plays (what the album page marks with `SetPlaying`).
    pub fn playing_track_id(&self) -> Option<String> {
        self.vm.playing_track_id()
    }

    /// An intent from a screen or the system. Never blocks.
    pub fn send(&self, intent: PlayerIntent) {
        self.vm.send(intent.into());
    }

    /// What the engine did; any thread, never blocks.
    pub fn engine_event(&self, event: AudioEvent) {
        self.vm.engine_event(event.into());
    }

    /// A cover was decoded (`width * height` RGBA pixels): computes its tint and remembers it under
    /// `key`, the `tint_key` the image was loaded for (never the key of whatever plays now).
    pub fn cover_seen(
        &self,
        key: String,
        rgba: Vec<u8>,
        width: u32,
        height: u32,
    ) -> Option<CoverTint> {
        self.vm
            .cover_seen(
                &key,
                &rgba,
                usize::try_from(width).ok()?,
                usize::try_from(height).ok()?,
            )
            .map(CoverTint::from)
    }

    /// New settings of the machine (loudness, data saver, radio).
    pub fn set_settings(&self, settings: PlayerSettings) {
        self.vm.set_settings(settings.settings());
    }

    /// Returns at once when the view model is newer than `seen`, else waits; the answer names the
    /// parts (`part_player_now`, `part_player_queue`, `part_player_lyrics`,
    /// `part_player_sleep`, `part_player_volume`) that changed. Cancelling the Swift `Task`
    /// drops this future.
    #[uniffi::method(async_runtime = "tokio")]
    pub async fn changed(&self, seen: u64) -> Result<Change, CoreError> {
        Ok(self.vm.changed(seen).await)
    }
}
