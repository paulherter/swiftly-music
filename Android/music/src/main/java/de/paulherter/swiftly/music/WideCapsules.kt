package de.paulherter.swiftly.music

import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.rememberCoroutineScope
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
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import de.paulherter.swiftly.design.LocalReduceMotion
import de.paulherter.swiftly.design.SwiftlyMotion
import de.paulherter.swiftly.design.SwiftlyTokens
import de.paulherter.swiftly.design.parts.SwiftlyChip
import de.paulherter.swiftly.music.core.CapsuleChip
import de.paulherter.swiftly.music.core.LibraryCapsule
import de.paulherter.swiftly.shared.Glyph
import kotlinx.coroutines.launch

/** The soft edge, as wide as the arrow's field; the capsules are gone at 0.6 of it. */
private val RunOut = SwiftlyTokens.Size.controlHeight.dp
private const val GONE = 0.6f
private val Arrow = 14.dp

/**
 * **The library's filters in the width they get** (iOS `WideCapsules`). With long words they scroll, and a mouse cannot swipe: where more of
 * them stand past an edge, an arrow there leads to them.
 */
@Composable
internal fun WideCapsules(capsules: List<CapsuleChip>, margin: Dp, modifier: Modifier = Modifier, tap: (LibraryCapsule) -> Unit) {
    val scroll = rememberScrollState()
    val scope = rememberCoroutineScope()
    val still = LocalReduceMotion.current
    val go = { to: Int -> scope.launch { if (still) scroll.scrollTo(to) else scroll.animateScrollTo(to, SwiftlyMotion.spec(SwiftlyMotion.Role.Standard)) }; Unit }
    val before = scroll.canScrollBackward
    val after = scroll.canScrollForward
    Box(modifier.height(SwiftlyTokens.Size.controlHeight.dp), contentAlignment = Alignment.CenterStart) {
        Row(Modifier.graphicsLayer { compositingStrategy = if (before || after) CompositingStrategy.Offscreen else CompositingStrategy.Auto }.drawWithContent {
            drawContent()
            val wide = RunOut.toPx()
            if (before) drawRect(Brush.horizontalGradient(1f - GONE to Color.Transparent, 1f to Color.Black, startX = 0f, endX = wide), Offset.Zero, Size(wide, size.height), blendMode = BlendMode.DstIn)
            if (after) drawRect(Brush.horizontalGradient(0f to Color.Black, GONE to Color.Transparent, startX = size.width - wide, endX = size.width), Offset(size.width - wide, 0f), Size(wide, size.height), blendMode = BlendMode.DstIn)
        }.horizontalScroll(scroll).padding(horizontal = margin), Arrangement.spacedBy(SwiftlyTokens.Spacing.sm.dp), Alignment.CenterVertically) {
            for (chip in capsules) SwiftlyChip(chip.label, { tap(chip.capsule) }, selected = chip.selected)
        }
        if (before) ArrowField(Glyph.AngleLeft, Modifier.align(Alignment.CenterStart)) { go(0) }
        if (after) ArrowField(Glyph.AngleRight, Modifier.align(Alignment.CenterEnd)) { go(scroll.maxValue) }
    }
}

/** For the finger and the mouse alone: a screen reader walks through the capsules themselves. */
@Composable
private fun ArrowField(glyph: Glyph, modifier: Modifier, go: () -> Unit) =
    Box(modifier.width(RunOut / 2).height(SwiftlyTokens.Size.controlHeight.dp).clearAndSetSemantics { }.tap(action = go), contentAlignment = Alignment.Center) { Symbol(glyph, Arrow) }
