package de.paulherter.swiftly.music.audio

import android.annotation.SuppressLint
import android.app.Notification
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.graphics.Bitmap
import android.graphics.drawable.Icon
import android.media.AudioFocusRequest
import android.media.AudioManager
import android.media.MediaMetadata
import android.media.VolumeProvider
import android.media.session.MediaSession
import android.media.session.PlaybackState
import android.net.wifi.WifiManager
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.os.PowerManager
import android.os.SystemClock
import androidx.core.content.ContextCompat
import kotlin.math.roundToInt

/** What the system's buttons do to the player. Called on the main thread. */
interface PlayerPort {
    fun play()
    fun pause()
    fun next()
    fun previous()
    fun stop()
    fun seek(seconds: Double)
    fun toggleFavourite()
    /** The volume of the other device the music plays on, 0 to 1. */
    fun setVolume(volume: Double) {}
    fun interruptionBegan()
    fun interruptionEnded(resume: Boolean)
    /** Headphones pulled, Bluetooth gone. */
    fun outputLost()
}

/** The song as the lock screen, the notification and the TV home screen show it. */
data class NowCard(
    val trackId: String,
    val title: String,
    val artist: String?,
    val album: String?,
    val seconds: Double?,
    /** Position now, in seconds. */
    val position: Double,
    /** Sound runs or is about to. */
    val playing: Boolean,
    /** Playing, but waiting for data. */
    val waiting: Boolean = false,
    val favourite: Boolean = false,
    /** Another device plays this: it is shown and its buttons work, but there is no sound here. */
    val elsewhere: Boolean = false,
    /** That device's volume, 0 to 1; null when it is not known. */
    val volume: Double? = null,
    /** This app leads what plays there (a speaker without a player of its own): it must not fall asleep. */
    val led: Boolean = false,
) {
    /** The sound comes out of this device. */
    internal val sounds: Boolean get() = playing && !elsewhere
    internal val awake: Boolean get() = playing && (!elsewhere || led)
}

/** The words on the notification, in the language of the app. */
data class PlaybackTexts(val channel: String, val play: String, val pause: String, val next: String, val previous: String, val favourite: String)

/**
 * **Everything around the sound on Android:** media session (lock screen, headset and TV remote keys), the foreground service
 * that lets it play with the screen off, audio focus, pulled headphones, and keeping the processor and Wi-Fi awake. The app
 * calls [show] whenever the player's `now` changes. Main thread only.
 */
class MusicPlaybackHost(
    context: Context,
    private val player: PlayerPort,
    texts: PlaybackTexts,
    /** Opens the player when the card is tapped. */
    private val open: PendingIntent?,
) {
    private val context = context.applicationContext
    private val main = Handler(Looper.getMainLooper())
    private val audio = this.context.getSystemService(Context.AUDIO_SERVICE) as AudioManager
    private val focus = FocusRules()
    private var card: NowCard? = null
    private var cover: Bitmap? = null
    private var listening = false
    /** Something has played since the player was empty: before that there is no service and no notification. */
    private var engaged = false

    var texts: PlaybackTexts = texts
        set(value) { field = value; card?.let { publish(it); post() } }

    private val session = MediaSession(this.context, "SwiftlyMusic").apply {
        setCallback(object : MediaSession.Callback() {
            override fun onPlay() { userChose(); player.play() }
            override fun onPause() { userChose(); player.pause() }
            override fun onSkipToNext() = player.next()
            override fun onSkipToPrevious() = player.previous()
            override fun onStop() = player.stop()
            override fun onSeekTo(position: Long) = player.seek(position / 1000.0)
            override fun onCustomAction(action: String, extras: Bundle?) { if (action == FAVOURITE) player.toggleFavourite() }
        }, main)
        setPlaybackToLocal(SystemTracks.ATTRIBUTES)
        open?.let { setSessionActivity(it) }
    }

    val token: MediaSession.Token get() = session.sessionToken

    private val focusRequest = AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN)
        .setAudioAttributes(SystemTracks.ATTRIBUTES)
        .setOnAudioFocusChangeListener({ change -> focusChanged(change) }, main)
        .build()

    private val unplugged = object : BroadcastReceiver() {
        override fun onReceive(context: Context?, intent: Intent?) {
            if (intent?.action == AudioManager.ACTION_AUDIO_BECOMING_NOISY && card?.elsewhere != true) { userChose(); player.outputLost() }
        }
    }

    private val wake = (this.context.getSystemService(Context.POWER_SERVICE) as PowerManager)
        .newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "swiftly:music").apply { setReferenceCounted(false) }

    // Deprecated without a replacement for sound with the screen off: the low-latency lock only holds in the foreground.
    @Suppress("DEPRECATION")
    private val wifi = (this.context.getSystemService(Context.WIFI_SERVICE) as? WifiManager)
        ?.createWifiLock(WifiManager.WIFI_MODE_FULL_HIGH_PERF, "swiftly:music")?.apply { setReferenceCounted(false) }

    /** A long pause: the service lets go, the card can be swiped away. */
    private val settle = Runnable { MusicPlaybackService.leave(this.context, keepCard = true) }

    /** The volume keys while another device plays. */
    private var away: VolumeProvider? = null

    init { MusicPlaybackService.host = this }

    /** The player's state now; null when nothing is loaded. */
    fun show(next: NowCard?) {
        val before = card
        card = next
        if (next == null) { if (before != null) clear(); return }
        if (before?.trackId != next.trackId) cover = null
        if (next.elsewhere && before?.elsewhere != true) giveUpFocus()
        if (next.awake != (before?.awake == true)) stayAwake(next.awake)
        if (next.sounds && before?.sounds != true) begin()
        if (!next.sounds && before?.sounds == true) planSettle()
        if (next.playing) main.removeCallbacks(settle) else if (before?.playing == true) planSettle()
        volume(next)
        publish(next)
        session.isActive = true
        // The words of the card are read when the service posts it; without a change there is nothing to post.
        if (before == null || before.trackId != next.trackId || before.playing != next.playing || before.title != next.title
            || before.artist != next.artist || before.elsewhere != next.elsewhere) post()
    }

    /** With another device's volume the keys and the system's slider turn that one. */
    private fun volume(now: NowCard) {
        val level = now.volume?.takeIf { now.elsewhere }?.let { (it * VOLUME_STEPS).roundToInt().coerceIn(0, VOLUME_STEPS) }
        if (level == null) {
            if (away != null) { away = null; session.setPlaybackToLocal(SystemTracks.ATTRIBUTES) }
            return
        }
        val known = away
        if (known != null) { if (known.currentVolume != level) known.currentVolume = level; return }
        away = object : VolumeProvider(VolumeProvider.VOLUME_CONTROL_ABSOLUTE, VOLUME_STEPS, level) {
            override fun onSetVolumeTo(volume: Int) { main.post { turn(volume) } }
            override fun onAdjustVolume(direction: Int) { if (direction != 0) main.post { turn(currentVolume + direction) } }
            private fun turn(to: Int) { currentVolume = to.coerceIn(0, VOLUME_STEPS); player.setVolume(currentVolume.toDouble() / VOLUME_STEPS) }
        }.also { session.setPlaybackToRemote(it) }
    }

    private fun giveUpFocus() {
        audio.abandonAudioFocusRequest(focusRequest)
        focus.abandoned()
    }

    /**
     * Brings the service or its card up to date. A queue that was restored and never played stays without one, and a paused
     * player whose service has let go only gets its card changed: starting it is for playing.
     */
    private fun post() {
        val now = card ?: return
        if (now.playing) { engaged = true; MusicPlaybackService.enter(context) }
        else if (engaged) MusicPlaybackService.update(context)
    }

    /** The cover of `trackId` has arrived. */
    fun showCover(trackId: String, bitmap: Bitmap?) {
        val now = card ?: return
        if (now.trackId != trackId) return
        cover = bitmap
        publish(now)
        post()
    }

    /** The player is gone for good. */
    fun release() {
        card = null
        clear()
        session.release()
        if (MusicPlaybackService.host === this) MusicPlaybackService.host = null
    }

    @SuppressLint("WakelockTimeout") // Released with every pause, stop and release; a song has no fixed end.
    private fun stayAwake(on: Boolean) {
        if (on) { wake.acquire(); wifi?.acquire(); return }
        if (wake.isHeld) wake.release()
        wifi?.let { if (it.isHeld) it.release() }
    }

    private fun begin() {
        main.removeCallbacks(settle)
        // Playing without the focus is the person's wish, also during a call: `serviceReady` asks for the focus.
        if (!focus.held) focus.userChose()
        if (!listening) {
            listening = true
            ContextCompat.registerReceiver(context, unplugged, IntentFilter(AudioManager.ACTION_AUDIO_BECOMING_NOISY), ContextCompat.RECEIVER_NOT_EXPORTED)
        }
    }

    /** The service lets go after a long pause, but not during a call: from the background it could not come back. */
    private fun planSettle() {
        main.removeCallbacks(settle)
        if (engaged && !focus.interrupted && card?.playing != true) main.postDelayed(settle, SETTLE_MS)
    }

    private fun userChose() {
        if (!focus.interrupted) return
        focus.userChose()
        if (card?.playing != true) planSettle()
    }

    /**
     * The service is in the foreground, or could not get there. Only now is the focus asked for: Android 15 refuses it to an app
     * in the background without a foreground service (play from the headset after a long pause).
     */
    internal fun serviceReady() {
        val now = card
        if (now?.playing != true) { planSettle(); return }
        // The sound is on another device: whatever plays here goes on.
        if (now.elsewhere) return
        // Interrupted: the pause is on its way, the focus comes back by itself.
        if (focus.held || focus.interrupted) return
        if (audio.requestAudioFocus(focusRequest) == AudioManager.AUDIOFOCUS_REQUEST_GRANTED) focus.granted()
        // A call is running: no sound over it.
        else player.pause()
    }

    private fun clear() {
        stayAwake(false)
        main.removeCallbacks(settle)
        if (listening) { listening = false; context.unregisterReceiver(unplugged) }
        giveUpFocus()
        away = null
        session.setPlaybackToLocal(SystemTracks.ATTRIBUTES)
        cover = null
        engaged = false
        session.isActive = false
        session.setPlaybackState(PlaybackState.Builder().setState(PlaybackState.STATE_NONE, 0, 0f).build())
        MusicPlaybackService.leave(context, keepCard = false)
    }

    private fun focusChanged(change: Int) {
        val kind = when (change) {
            AudioManager.AUDIOFOCUS_GAIN -> FocusRules.Change.GAIN
            AudioManager.AUDIOFOCUS_LOSS -> FocusRules.Change.LOSS
            AudioManager.AUDIOFOCUS_LOSS_TRANSIENT -> FocusRules.Change.LOSS_SHORT
            else -> FocusRules.Change.DUCK
        }
        when (focus.change(kind, card?.playing == true)) {
            FocusRules.Act.PAUSE -> player.pause()
            FocusRules.Act.INTERRUPT -> player.interruptionBegan()
            FocusRules.Act.RESUME -> player.interruptionEnded(resume = true)
            null -> {}
        }
        // The interruption is over and nothing comes back by itself.
        if (card?.playing != true) planSettle()
    }

    private fun publish(now: NowCard) {
        session.setMetadata(MediaMetadata.Builder()
            .putString(MediaMetadata.METADATA_KEY_MEDIA_ID, now.trackId)
            .putString(MediaMetadata.METADATA_KEY_TITLE, now.title)
            .putString(MediaMetadata.METADATA_KEY_ARTIST, now.artist)
            .putString(MediaMetadata.METADATA_KEY_ALBUM, now.album)
            .putLong(MediaMetadata.METADATA_KEY_DURATION, now.seconds?.let { (it * 1000).toLong() } ?: -1L)
            .apply { cover?.let { putBitmap(MediaMetadata.METADATA_KEY_ALBUM_ART, it) } }
            .build())
        val state = when {
            now.waiting -> PlaybackState.STATE_BUFFERING
            now.playing -> PlaybackState.STATE_PLAYING
            else -> PlaybackState.STATE_PAUSED
        }
        // The system runs the clock itself from position, speed and time.
        session.setPlaybackState(PlaybackState.Builder()
            .setActions(PlaybackState.ACTION_PLAY or PlaybackState.ACTION_PAUSE or PlaybackState.ACTION_PLAY_PAUSE
                or PlaybackState.ACTION_SKIP_TO_NEXT or PlaybackState.ACTION_SKIP_TO_PREVIOUS
                or PlaybackState.ACTION_SEEK_TO or PlaybackState.ACTION_STOP)
            .addCustomAction(PlaybackState.CustomAction.Builder(FAVOURITE, texts.favourite,
                if (now.favourite) R.drawable.music_heart_fill else R.drawable.music_heart).build())
            .setState(state, (now.position * 1000).toLong(), if (state == PlaybackState.STATE_PLAYING) 1f else 0f, SystemClock.elapsedRealtime())
            .build())
    }

    // ---- for the service

    internal val channelName: String get() = texts.channel
    internal val wanted: Boolean get() = card != null

    /** The card in the notification shade; from Android 13 on the system takes its buttons from the session. */
    internal fun notification(channel: String): Notification {
        val now = card
        fun button(icon: Int, title: String, action: String) =
            Notification.Action.Builder(Icon.createWithResource(context, icon), title, MusicPlaybackService.press(context, action)).build()
        return Notification.Builder(context, channel)
            .setSmallIcon(R.drawable.music_note)
            .setContentTitle(now?.title.orEmpty())
            .setContentText(now?.artist.orEmpty())
            .setLargeIcon(cover)
            .setContentIntent(open)
            .setVisibility(Notification.VISIBILITY_PUBLIC)
            .setShowWhen(false)
            .setOngoing(now?.playing == true)
            .addAction(button(R.drawable.music_previous, texts.previous, MusicPlaybackService.PREVIOUS))
            .addAction(if (now?.playing == true) button(R.drawable.music_pause, texts.pause, MusicPlaybackService.PAUSE)
                       else button(R.drawable.music_play, texts.play, MusicPlaybackService.PLAY))
            .addAction(button(R.drawable.music_next, texts.next, MusicPlaybackService.NEXT))
            .setStyle(Notification.MediaStyle().setMediaSession(token).setShowActionsInCompactView(0, 1, 2))
            .build()
    }

    internal fun taskRemoved() { if (card?.playing != true) player.stop() }

    internal fun pressed(action: String?) {
        when (action) {
            MusicPlaybackService.PLAY -> { userChose(); player.play() }
            MusicPlaybackService.PAUSE -> { userChose(); player.pause() }
            MusicPlaybackService.NEXT -> player.next()
            MusicPlaybackService.PREVIOUS -> player.previous()
        }
    }

    private companion object {
        const val FAVOURITE = "de.paulherter.swiftly.music.FAVOURITE"
        const val VOLUME_STEPS = 20
        const val SETTLE_MS = 10 * 60 * 1000L
    }
}
