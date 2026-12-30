package de.paulherter.swiftly.music

import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.requiredSize
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.unit.Dp
import de.paulherter.swiftly.shared.Theme
import de.paulherter.swiftly.shared.motionReduced
import kotlin.math.PI
import kotlin.math.sin

/** Whether music is heard right now: the waves of the running song move only then. */
val LocalSongRuns = staticCompositionLocalOf<() -> Boolean> { { false } }

/** One line of `audio-lines` on its grid of 24: where it stands, its length at rest, and how it moves. The numbers are the same on every system. */
internal class WaveLine(val x: Float, val middle: Float, val rest: Float, private val low: Float, private val high: Float, private val period: Float, private val phase: Float) {
    /** The length at [seconds]; [moving] 0 is the symbol at rest, 1 the full movement. */
    fun length(seconds: Float, moving: Float): Float {
        val wave = low + (high - low) * (0.5f + 0.5f * sin(2 * PI.toFloat() * seconds / period + phase))
        return rest + (wave - rest) * moving
    }
}

internal val WaveLines = listOf(
    WaveLine(2f, 11.5f, 3f, 2f, 7f, 0.90f, 0f),
    WaveLine(6f, 11.5f, 11f, 5f, 14f, 1.10f, 2.1f),
    WaveLine(10f, 12f, 18f, 8f, 18f, 0.82f, 4.0f),
    WaveLine(14f, 11.5f, 7f, 4f, 13f, 1.02f, 1.0f),
    WaveLine(18f, 11.5f, 13f, 6f, 16f, 0.88f, 5.1f),
    WaveLine(22f, 11.5f, 3f, 2f, 7f, 1.16f, 3.0f),
)

private const val GRID = 24f
private const val STROKE = 1.9f
private const val BLEND_MS = 300
/** At most thirty pictures a second. */
private const val FRAME_NANOS = 33_000_000L

/** **The song that plays**: the app's waves. They move while music is heard and rest as the plain symbol otherwise. [size] as for a [Symbol]. */
@Composable
fun PlayingWaves(size: Dp, modifier: Modifier = Modifier, color: Color = Theme.accent) {
    val runs = LocalSongRuns.current() && !motionReduced()
    val moving by animateFloatAsState(if (runs) 1f else 0f, tween(BLEND_MS), label = "waves")
    var seconds by remember { mutableFloatStateOf(0f) }
    // Still moving while they come to rest; the frame clock stands when the app is not in front.
    val alive = runs || moving > 0f
    LaunchedEffect(alive) {
        var last = 0L
        while (alive) withFrameNanos { now ->
            if (last == 0L) last = now
            else if (now - last >= FRAME_NANOS) { seconds += (now - last) / 1e9f; last = now }
        }
    }
    Canvas(modifier.requiredSize(size * 1.2f).clearAndSetSemantics { }) {
        val unit = this.size.width / GRID
        for (line in WaveLines) {
            val half = line.length(seconds, moving) / 2
            drawLine(color, Offset(line.x * unit, (line.middle - half) * unit), Offset(line.x * unit, (line.middle + half) * unit), STROKE * unit, StrokeCap.Round)
        }
    }
}
