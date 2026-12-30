package de.paulherter.swiftly.music

import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.InteractionSource
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.PressInteraction
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.drawOutline
import androidx.compose.ui.graphics.drawscope.translate
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import de.paulherter.swiftly.design.SwiftlyCorner
import de.paulherter.swiftly.design.SwiftlyMotion
import de.paulherter.swiftly.design.SwiftlyTokens
import de.paulherter.swiftly.design.motion
import de.paulherter.swiftly.design.smoothRoundedShape
import de.paulherter.swiftly.shared.Theme
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

/** In a list the system itself waits 100 ms before it calls a finger a press; with these a resting finger gets the wash after 150. */
private const val REST_MS = 50L
/** A quick tap shows it on its way out. */
private const val FLASH_MS = 50L
private const val WASH = 0.06f

/**
 * **A row's surface under the finger** (iOS `SongSwipe`, `PressRow`): 8 wider than what the row holds. A scroll that starts a little slowly
 * marks no row, and once the list takes the finger the wash lets go.
 */
@Composable
fun Modifier.rowWash(source: InteractionSource, inset: Dp = Theme.edgeSpacing - SwiftlyTokens.Spacing.sm.dp): Modifier {
    var shown by remember { mutableStateOf(false) }
    LaunchedEffect(source) {
        var next: Job? = null
        source.interactions.collect { touch ->
            when (touch) {
                is PressInteraction.Press -> { next?.cancel(); next = launch { delay(REST_MS); shown = true } }
                is PressInteraction.Release -> { next?.cancel(); next = launch { if (!shown) { shown = true; delay(FLASH_MS) }; shown = false } }
                is PressInteraction.Cancel -> { next?.cancel(); shown = false }
            }
        }
    }
    val wash = animateFloatAsState(if (shown) WASH else 0f, motion(if (shown) SwiftlyMotion.Role.Instant else SwiftlyMotion.Role.Press), label = "rowWash")
    val shape = smoothRoundedShape(SwiftlyCorner.control.dp)
    val tone = Theme.font
    return drawBehind {
        val share = wash.value.coerceIn(0f, 1f)
        val side = inset.toPx()
        if (share > 0f && size.width > 2 * side) translate(left = side) {
            drawOutline(shape.createOutline(Size(size.width - 2 * side, size.height), layoutDirection, this), tone, alpha = share)
        }
    }
}

/** A whole row to tap: it keeps its size and shows the wash. */
@Composable
fun Modifier.rowTap(enabled: Boolean = true, action: () -> Unit): Modifier {
    val source = remember { MutableInteractionSource() }
    return rowWash(source).clickable(source, indication = null, enabled = enabled, role = Role.Button, onClick = action)
}
