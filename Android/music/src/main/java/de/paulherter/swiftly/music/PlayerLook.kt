package de.paulherter.swiftly.music

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.text.BasicText
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.BlendMode
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.CompositingStrategy
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import de.paulherter.swiftly.design.MotionToken
import de.paulherter.swiftly.design.SwiftlyTokens
import de.paulherter.swiftly.design.SwiftlyType
import de.paulherter.swiftly.design.TypeWeight
import de.paulherter.swiftly.design.parts.SwiftlyButton
import de.paulherter.swiftly.design.parts.SwiftlyButtonMode
import de.paulherter.swiftly.design.parts.SwiftlyButtonStyle
import de.paulherter.swiftly.design.swiftlyText
import de.paulherter.swiftly.shared.Glyph

/** What stands on the player's ground is white, whatever the ground (iOS `PlayerInk`). */
internal object PlayerInk {
    val white = SwiftlyTokens.Colors.textOnGlass.color
    val quiet = white.copy(alpha = 0.75f)
}

/** The player's own springs; the shared roles have none of them (iOS `SwiftlyMotion.Stage`). */
internal object PlayerStage {
    /** The big cover to its small place beside the title and back. */
    val swap = MotionToken(0.3f, 1f)
    /** The cover sinks when the music pauses and comes forward when it plays. */
    val pause = MotionToken(0.4f, 1f)
    val play = MotionToken(0.45f, 0.7f)
}

/** The player's type does not grow with the system's: its rows have fixed heights. */
@Composable
internal fun fixed(size: Float, weight: TypeWeight): TextStyle = SwiftlyType.plain(size, weight, fixed = true, density = LocalDensity.current)

/** The soft edges of the panes (iOS `PaneEdge`). */
internal object PaneEdge {
    val top = 28.dp
    val bottom = 56.dp
    private const val STEPS = 8

    /** Smoothstep: other than a plain ramp it has no kink where it ends, which reads as a line. */
    private fun stops(rising: Boolean) = Array(STEPS + 1) { i ->
        val t = i / STEPS.toFloat()
        val x = if (rising) t else 1f - t
        t to Color.Black.copy(alpha = x * x * (3 - 2 * x))
    }

    val rise = stops(rising = true)
    val fall = stops(rising = false)
}

/**
 * Lines run out softly at both ends. [from]: over it nothing shows, then they come in over [rise]. They are gone at [until] (from the top;
 * null: the lower edge), and go out over [fall] before it. Both in px and read while drawing: only the mask moves, never the lines.
 */
internal fun Modifier.softEdges(rise: Dp, fall: Dp, from: () -> Float = { 0f }, until: () -> Float? = { null }): Modifier =
    graphicsLayer { compositingStrategy = CompositingStrategy.Offscreen }.drawWithContent {
        drawContent()
        val begin = from()
        val end = until() ?: size.height
        val riseBy = rise.toPx()
        val fallBy = fall.toPx()
        if (begin > 0f) drawRect(Color.Black, Offset.Zero, Size(size.width, begin), blendMode = BlendMode.Clear)
        if (riseBy > 0f) drawRect(Brush.verticalGradient(*PaneEdge.rise, startY = begin, endY = begin + riseBy), Offset(0f, begin), Size(size.width, riseBy), blendMode = BlendMode.DstIn)
        if (fallBy > 0f) drawRect(Brush.verticalGradient(*PaneEdge.fall, startY = end - fallBy, endY = end), Offset(0f, end - fallBy), Size(size.width, fallBy), blendMode = BlendMode.DstIn)
        if (end < size.height) drawRect(Color.Black, Offset(0f, end), Size(size.width, size.height - end), blendMode = BlendMode.Clear)
    }

/** The measures of a pane without lines (iOS `PaneStatus`). */
private object Status {
    val above = 111.dp
    val glyph = 34.dp
    val glyphGap = 15.dp
    val lineGap = 6.dp
    val width = 300.dp
}

/** **A pane that has nothing to list** on the phone: glyph, title, one sentence, at most one button. */
@Composable
internal fun PaneStatus(title: String, text: String?, glyph: Glyph? = null, modifier: Modifier = Modifier, action: String? = null, above: Dp = Status.above, perform: () -> Unit = {}) =
    Column(modifier.fillMaxSize(), horizontalAlignment = Alignment.CenterHorizontally) {
        Spacer(Modifier.weight(1f, fill = false).height(above))
        if (glyph != null) Box(Modifier.padding(bottom = Status.glyphGap).size(Status.glyph), contentAlignment = Alignment.Center) {
            Symbol(glyph, Status.glyph, color = PlayerInk.white.copy(alpha = 0.8f), filled = false)
        }
        BasicText(title, Modifier.widthIn(max = Status.width).semantics { heading() }, swiftlyText(SwiftlyTokens.TypeScale.headingState).copy(color = PlayerInk.white, textAlign = TextAlign.Center))
        if (text != null) BasicText(text, Modifier.widthIn(max = Status.width).padding(top = Status.lineGap), swiftlyText(SwiftlyTokens.TypeScale.bodyDefault).copy(color = PlayerInk.quiet, textAlign = TextAlign.Center))
        if (action != null) Box(Modifier.padding(top = Status.lineGap).heightIn(min = SwiftlyTokens.Size.controlHeight.dp).tap(action = perform), contentAlignment = Alignment.Center) {
            BasicText(action, style = swiftlyText(SwiftlyTokens.TypeScale.labelButton).copy(color = PlayerInk.white))
        }
    }

/** **An empty pane in one line** on the tablet: the words in the middle, at most one button under them. */
@Composable
internal fun PaneLine(title: String, modifier: Modifier = Modifier, action: String? = null, perform: () -> Unit = {}) =
    Column(modifier.fillMaxSize().padding(horizontal = SwiftlyTokens.Spacing.page.dp), Arrangement.spacedBy(SwiftlyTokens.Spacing.md.dp, Alignment.CenterVertically), Alignment.CenterHorizontally) {
        BasicText(title, Modifier.semantics { heading() }, swiftlyText(SwiftlyTokens.TypeScale.headingCategory).copy(color = PlayerInk.white, textAlign = TextAlign.Center))
        if (action != null) SwiftlyButton(action, SwiftlyButtonStyle(SwiftlyButtonMode.Secondary, stretches = false), perform)
    }
