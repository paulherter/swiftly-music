package de.paulherter.swiftly.music

import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import de.paulherter.swiftly.design.LocalReduceMotion
import de.paulherter.swiftly.design.SwiftlyMotion
import de.paulherter.swiftly.design.SwiftlyTokens
import de.paulherter.swiftly.design.motion
import de.paulherter.swiftly.shared.Glyph
import de.paulherter.swiftly.shared.Theme
import de.paulherter.swiftly.shared.translated

/**
 * **The plus beside a song** (iOS `MusicPlusPick`): a tap puts it into Lieblingssongs and the plus becomes a tick in the accent. A tap on
 * the tick opens "Zu Playlist hinzufügen", where Lieblingssongs stands first and takes the song out again.
 */
object PlusPick {
    /** Takes the song out of Lieblingssongs; null while the list was not opened by a tick. */
    var remove by mutableStateOf<(() -> Unit)?>(null)
        private set

    fun tap(on: Boolean, toggle: () -> Unit, add: () -> Unit) {
        if (!on) return toggle()
        remove = toggle
        add()
    }

    /** The list is gone. */
    fun over() { remove = null }
}

/** The tick comes from this size and the plus goes to it. */
private const val SMALL = 0.8f
/** The tick's share of its disc. */
private const val IN_DISC = 0.6f
/** The disc is a little larger than the plus it replaces. */
private val DiscMore = 2.dp

/**
 * [on]: the song is in Lieblingssongs. [disc]: the tick stands in a disc, as in the players; alone beside a title the bare tick looked
 * lost. [add] opens the list of playlists, [toggle] puts the song into Lieblingssongs or takes it out.
 */
@Composable
fun PlusButton(on: Boolean, modifier: Modifier = Modifier, glyph: Dp = 22.dp, width: Dp = SwiftlyTokens.Size.controlHeight.dp, ink: Color = SwiftlyTokens.Colors.textOnGlass.color,
               disc: Boolean = false, add: () -> Unit, toggle: () -> Unit) {
    val shown by animateFloatAsState(if (on) 1f else 0f, motion(SwiftlyMotion.Role.Toggle), label = "plus")
    val still = LocalReduceMotion.current
    fun Modifier.at(share: () -> Float) = graphicsLayer {
        alpha = share().coerceIn(0f, 1f)
        if (!still) (SMALL + (1f - SMALL) * share()).let { scaleX = it; scaleY = it }
    }
    Box(modifier.width(width).height(SwiftlyTokens.Size.controlHeight.dp).semantics {
        contentDescription = translated(if (on) "Zu Playlist hinzufügen" else "Zu Lieblingssongs hinzufügen")
        if (on) stateDescription = translated("In Lieblingssongs")
    }.tap { PlusPick.tap(on, toggle, add) }, contentAlignment = Alignment.Center) {
        Symbol(Glyph.Plus, glyph, Modifier.at { 1f - shown }, color = ink)
        if (disc) Box(Modifier.at { shown }.size(glyph + DiscMore).background(Theme.accent, CircleShape), contentAlignment = Alignment.Center) {
            Symbol(Glyph.Checkmark, glyph * IN_DISC, color = Theme.onAccent)
        } else Symbol(Glyph.Checkmark, glyph, Modifier.at { shown }, color = Theme.accent)
    }
}
