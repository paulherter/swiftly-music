package de.paulherter.swiftly.music

import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import kotlin.math.max
import kotlin.math.min

/** The measures of the phone's player (iOS `SheetGeometry`, `SheetSpacing.phone`). */
internal object SheetSize {
    val inset = 28.dp
    /** The widest column, for a window that is no phone's but too narrow for the tablet's player. */
    val columnMost = 520.dp
    /** The clock and the row of the two buttons on top. */
    const val TOP_ROW = 48f
    const val INFO = 54f
    const val SEEK = 48f
    const val TRANSPORT = 78f
    const val ACTIONS = 48f
    /** The small cover beside the title: its edge, and its top from the player's. */
    val headCover = 60.dp
    val headTop = 60.dp
    /** Small cover to the pane under it. */
    val paneGap = 8.dp
    /** The player starts this much over the clock's lower edge, but never higher than [topLeast]. */
    val topRise = 4.dp
    val topLeast = 24.dp
}

/**
 * **The rows of the phone's player** in one window, as tops from the player's own top in dp (iOS `SheetRows`). Room that is left goes into
 * the gaps; what is missing comes out of the gaps first, then out of the cover too. The rows never overlap.
 */
internal class SheetRows(height: Float, column: Float, bottomInset: Float) {
    val cover: Float
    val coverTop: Float
    val infoTop: Float
    val seekTop: Float
    val transportTop: Float
    val actionsTop: Float

    init {
        val fixed = SheetSize.TOP_ROW + SheetSize.INFO + SheetSize.SEEK + SheetSize.TRANSPORT + SheetSize.ACTIONS + if (bottomInset > 0f) bottomInset - OVER_INDICATOR else FLAT
        val spare = height - fixed - column - gap.sum()
        val give = gap.sum() - snug.sum()
        var side = column
        var gaps = gap
        if (spare >= 0f) {
            gaps = gap.zip(weight) { room, share -> room + spare * share / weight.sum() }
        } else if (-spare <= give) {
            gaps = between(gap, snug, -spare / give)
        } else {
            val coverGive = max(column - COVER_FLOOR, 0f)
            val share = min((-spare - give) / (snug.sum() - least.sum() + coverGive), 1f)
            side = column - coverGive * share
            gaps = between(snug, least, share)
            val over = fixed + side + gaps.sum() - height
            if (over > 0f) {
                // Shorter than any phone: the gaps close, then the cover.
                val shrink = max(1f - over / least.sum(), 0f)
                gaps = gaps.map { it * shrink }
                side = min(side, max(height - fixed - gaps.sum(), 0f))
            }
        }
        cover = side
        coverTop = SheetSize.TOP_ROW + gaps[0]
        infoTop = coverTop + side + gaps[1]
        seekTop = infoTop + SheetSize.INFO + gaps[2]
        transportTop = seekTop + SheetSize.SEEK + gaps[3]
        actionsTop = transportTop + SheetSize.TRANSPORT + gaps[4]
    }

    private companion object {
        /** Over the cover, the title, the bar, the transport, the bottom row. */
        val gap = listOf(44f, 66f, 9f, 8f, 35f)
        val snug = listOf(24f, 30f, 5f, 4f, 19f)
        val least = listOf(12f, 16f, 2f, 1f, 11f)
        val weight = listOf(3f, 3f, 1f, 1f, 1f)
        /** The bottom row may stand this far in the system's own edge; without one it keeps [FLAT]. */
        const val OVER_INDICATOR = 8f
        const val FLAT = 16f
        const val COVER_FLOOR = 200f

        fun between(from: List<Float>, to: List<Float>, share: Float) = from.zip(to) { a, b -> a + (b - a) * share }
    }
}

/** The player of one window: the rows, and where the column stands. */
internal class SheetFrame(val width: Dp, val height: Dp, clock: Dp, val bottomInset: Dp) {
    val top: Dp = maxOf(clock - SheetSize.topRise, SheetSize.topLeast)
    val column: Dp = minOf(width - SheetSize.inset * 2, SheetSize.columnMost).coerceAtLeast(0.dp)
    val left: Dp = (width - column) / 2
    private val rows = SheetRows((height - top).value, column.value, bottomInset.value)
    val cover = rows.cover.dp
    val coverTop = top + rows.coverTop.dp
    val infoTop = top + rows.infoTop.dp
    val seekTop = top + rows.seekTop.dp
    val transportTop = top + rows.transportTop.dp
    val actionsTop = top + rows.actionsTop.dp
    val headTop = top + SheetSize.headTop
    val paneTop = headTop + SheetSize.headCover + SheetSize.paneGap
}
