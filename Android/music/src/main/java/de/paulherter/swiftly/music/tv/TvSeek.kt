package de.paulherter.swiftly.music.tv

import android.os.SystemClock
import android.view.KeyEvent
import androidx.compose.foundation.background
import androidx.compose.foundation.focusable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.BasicText
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableDoubleStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.unit.dp
import de.paulherter.swiftly.design.SwiftlyTokens
import de.paulherter.swiftly.design.parts.SwiftlyRemoteState
import de.paulherter.swiftly.design.parts.SwiftlyTimeSlider
import de.paulherter.swiftly.design.parts.SwiftlyTimeSliderMode
import de.paulherter.swiftly.music.MusicSession
import de.paulherter.swiftly.music.clock
import de.paulherter.swiftly.music.control
import de.paulherter.swiftly.music.core.PlayerIntent
import de.paulherter.swiftly.music.shown
import de.paulherter.swiftly.shared.translated
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch

/** What the seek does something with. */
internal interface SeekSong {
    val length: Double
    val position: Double
    val playing: Boolean
    fun seek(to: Double)
    fun toggle()
}

/**
 * **Moving through a song with the remote, by the rules of the Player's film bar** (`MusicTVSeek`).
 *
 * One press left or right jumps at once, fast presses collect and jump once when they rest. Holding runs a [marker], faster the longer, and
 * jumps on release; while it runs the song waits. OK confirms a marker, Back drops it.
 */
@Stable
internal class TvSeek(private val scope: CoroutineScope, private val song: SeekSong, private val clock: () -> Long = SystemClock::uptimeMillis) {
    /** Where the song will go on; null while nobody looks for a place. */
    var marker: Double? by mutableStateOf(null)
        private set
    /** Where it was sent, until the player says so itself: the bar never falls back in between. */
    var landed: Double? by mutableStateOf(null)
        private set

    private var lastStep = Long.MIN_VALUE / 2
    private var pressed = 0
    /** The held key has done its work, or none: its release means nothing any more. */
    private var spent = false
    private var runs = false
    /** The song ran before the search began and goes on afterwards. */
    private var ranBefore = false
    private var collecting: Job? = null
    private var holding: Job? = null

    private val from: Double get() = marker ?: landed ?: song.position

    /** The key goes down: a hold begins, or a step on its release. [way]: -1 or 1. [again]: the held key only repeats itself. */
    fun press(way: Int, again: Boolean = false) {
        if (again && pressed == way) return
        holding?.cancel()
        pressed = way
        spent = false
        if (song.length <= 0) return
        holding = scope.launch {
            delay(HOLD_MS)
            runs = true
            collecting?.cancel()
            if (marker == null) marker = clamped(from)
            if (song.playing && !ranBefore) { ranBefore = true; song.toggle() }
            val begun = clock()
            while (isActive) {
                marker = clamped(from + way * holdSpeed(clock() - begun) * HOLD_STEP_MS / 1000.0)
                delay(HOLD_STEP_MS)
            }
        }
    }

    /** The key comes up. */
    fun release(way: Int) {
        if (pressed != way) return
        pressed = 0
        holding?.cancel()
        if (spent) return
        if (runs) marker?.let(::commit) else step(way)
    }

    private fun step(way: Int) {
        if (song.length <= 0) return
        val since = clock() - lastStep
        lastStep = clock()
        val target = clamped(from + if (way > 0) FORWARD else -BACK)
        collecting?.cancel()
        if (marker == null && since > FAST_MS) return commit(target)
        marker = target
        collecting = scope.launch { delay(COLLECT_MS); marker?.let(::commit) }
    }

    /** OK: confirms the marker, else pauses or goes on. */
    fun click() { marker?.let { spent = true; commit(it) } ?: song.toggle() }

    /** The playback key while a marker stands: back to where the song was, and it goes on if it ran. */
    fun playPause() {
        val goesOn = ranBefore
        discard()
        if (!goesOn) song.toggle()
    }

    /** Nothing happens to the song: it goes on where it was. */
    fun discard() {
        val goesOn = ranBefore
        spent = true
        clear()
        if (goesOn && !song.playing) song.toggle()
    }

    /** The next song began: the marker belonged to the last one. */
    fun songChanged() { spent = true; clear(); landed = null }

    /** The player says where it stands now. */
    fun arrived() { landed = null }

    private fun commit(target: Double) {
        val goesOn = ranBefore
        landed = target
        song.seek(target)
        clear()
        if (goesOn && !song.playing) song.toggle()
    }

    private fun clamped(place: Double) = place.coerceIn(0.0, song.length.coerceAtLeast(0.0))

    private fun clear() {
        collecting?.cancel(); collecting = null
        holding?.cancel(); holding = null
        runs = false
        ranBefore = false
        marker = null
    }

    internal companion object {
        const val BACK = 10.0
        const val FORWARD = 30.0
        const val HOLD_MS = 500L
        const val HOLD_STEP_MS = 100L
        /** Presses closer than this belong together. */
        const val FAST_MS = 450L
        const val COLLECT_MS = 350L

        /** Seconds of the song per second of holding. */
        fun holdSpeed(held: Long): Int = if (held < 2_000) 10 else if (held < 4_000) 30 else 90
    }
}

@Composable
internal fun rememberTvSeek(session: MusicSession): TvSeek {
    val scope = rememberCoroutineScope()
    val seek = remember(session) {
        TvSeek(scope, object : SeekSong {
            override val length get() = session.shown.duration ?: 0.0
            override val position get() = session.position(session.shown)
            override val playing get() = session.shown.playing
            override fun seek(to: Double) = session.control(PlayerIntent.Seek(to))
            override fun toggle() = session.control(PlayerIntent.Toggle)
        })
    }
    LaunchedEffect(session.shown.trackId) { seek.songChanged() }
    LaunchedEffect(session.shown.anchor) { seek.arrived() }
    return seek
}

/**
 * **The time bar with the two times outside it**, and the field the focus stands on. Only this view reads the position, so a tick redraws
 * nothing else. In focus left and right are always steps, never a way to a neighbour.
 */
@Composable
internal fun TvTimeBar(session: MusicSession, seek: TvSeek, places: TvPlaces, key: Any, modifier: Modifier) {
    val now = session.shown
    val length = now.duration ?: 0.0
    var at by remember(now.trackId) { mutableDoubleStateOf(session.position(now)) }
    LaunchedEffect(now) { while (true) { at = session.position(now); if (now.anchor.rate == 0.0) break; delay(TICK_MS) } }
    val stands = seek.landed ?: at
    // While a place is looked for the times are the place's.
    val shown = seek.marker ?: stands
    val focused = places.at == key
    DisposableEffect(focused) { onDispose { if (focused) seek.discard() } }
    Box(modifier.place(places, key).onPreviewKeyEvent { event ->
        val pressed = event.nativeKeyEvent
        val way = when (pressed.keyCode) { KeyEvent.KEYCODE_DPAD_LEFT -> -1; KeyEvent.KEYCODE_DPAD_RIGHT -> 1; else -> 0 }
        val down = pressed.action == KeyEvent.ACTION_DOWN
        when {
            way != 0 -> { if (down) seek.press(way, again = pressed.repeatCount > 0) else seek.release(way); true }
            isOk(pressed.keyCode) -> { if (down && pressed.repeatCount == 0) seek.click(); true }
            seek.marker != null && isPlayKey(pressed.keyCode) -> { if (down && pressed.repeatCount == 0) seek.playPause(); true }
            else -> false
        }
    }.focusable().semantics { contentDescription = translated("Position"); stateDescription = translated("%1\$s von %2\$s", clock(shown), clock(length)) }.height(TvSpec.barField), contentAlignment = Alignment.Center) {
        SwiftlyTimeSlider(position = stands, duration = length, mode = SwiftlyTimeSliderMode.Remote, label = "", spokenValue = "",
            mask = { shape -> Box(Modifier.fillMaxSize(), contentAlignment = Alignment.CenterStart) { Box(Modifier.fillMaxWidth().height(shape.thin.dp).background(Color.Black, CircleShape)) } }, onCommit = { }, modifier = Modifier.width(TvSpec.timeBarWidth).clearAndSetSemantics { },
            height = SwiftlyTokens.TV.Size.trackTv, remote = SwiftlyRemoteState(marker = seek.marker, focused = focused))
        val times = TvType.time.digits()
        Row(Modifier.fillMaxWidth().clearAndSetSemantics { }) {
            BasicText(clock(shown), Modifier.weight(1f), times, maxLines = 1)
            BasicText("\u2212" + clock((length - shown).coerceAtLeast(0.0)), style = times, maxLines = 1)
        }
    }
}

private const val TICK_MS = 250L
