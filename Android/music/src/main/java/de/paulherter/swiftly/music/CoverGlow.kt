package de.paulherter.swiftly.music

import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.toArgb
import de.paulherter.swiftly.design.SwiftlyTokens
import de.paulherter.swiftly.design.parts.SwiftlyBackdropGlow
import de.paulherter.swiftly.design.parts.SwiftlyBackdropMode
import de.paulherter.swiftly.design.parts.SwiftlyPageBackdrop
import de.paulherter.swiftly.design.parts.swiftlyRecedesForPage
import de.paulherter.swiftly.design.parts.swiftlyRecedesForPlayer
import de.paulherter.swiftly.music.core.CoverTint
import de.paulherter.swiftly.music.core.EntityRow
import de.paulherter.swiftly.music.core.GridKind
import de.paulherter.swiftly.music.core.ImageUrls
import de.paulherter.swiftly.music.core.RailsPart
import de.paulherter.swiftly.shared.Motion
import de.paulherter.swiftly.shared.Theme
import kotlin.math.roundToInt

/** A cover a page's light may take its colour from: what the core keeps the colour under, and the picture. */
data class GlowCover(val key: String, val url: String?)

fun glowCover(key: String?, images: ImageUrls?): GlowCover? = key?.let { GlowCover(it, images?.small) }

/** The first covers of a list. */
fun glowCovers(rows: List<EntityRow>): List<GlowCover> = rows.take(FIRST).mapNotNull { glowCover(it.tintKey, it.images) }

/** Start's: the grid's top row, else its first cover, else the first of the rails. Lieblingssongs has a heart and no cover. */
fun glowCovers(start: RailsPart): List<GlowCover> {
    val grid = start.grid.map { item -> if (item.kind == GridKind.FAVOURITES || item.image == null) null else glowCover(item.tintKey, item.image) }
    return grid.take(2).filterNotNull().ifEmpty { listOfNotNull(grid.firstNotNullOfOrNull { it }) }
        .ifEmpty { listOfNotNull(start.rails.firstNotNullOfOrNull { rail -> rail.tiles.firstNotNullOfOrNull { if (it.images != null) glowCover(it.tintKey, it.images) else null } }) }
}

/** **The soft light over a page** (iOS `CoverGlow`): in the colour of its [covers], or the fixed [tone] of a genre. It goes up with the content. */
@Composable
fun CoverGlow(session: MusicSession, covers: List<GlowCover>, scrolled: () -> Float, tone: Color? = null, content: @Composable () -> Unit) = Box(Modifier.fillMaxSize()) {
    val tints = remember { mutableStateMapOf<String, CoverTint>() }
    val wanted = if (tone == null && session.settings.coverTint) covers else emptyList()
    LaunchedEffect(wanted) { for (cover in wanted) if (cover.key !in tints) session.tint(cover)?.let { tints[cover.key] = it } }
    val colour = tone?.let(::light) ?: wanted.mapNotNull { tints[it.key] }.maxByOrNull { it.chroma }?.let { light(it.headerTop.color) }
    // On the first page of a place the look has a say: its own colour in place of the covers', or no light at all.
    val look = LocalLookGlow.current?.takeIf { LocalRootPage.current && tone == null }
    val glow = if (look?.dark == true) null else look?.light ?: colour?.let { SwiftlyBackdropGlow(it, null, SwiftlyTokens.Glow.content) }
    val shown by animateColorAsState(glow?.tone?.copy(alpha = 1f) ?: Theme.reason, Motion.change(), label = "coverGlow")
    val strength by animateFloatAsState(glow?.strength ?: SwiftlyTokens.Glow.content, Motion.change(), label = "coverGlowStrength")
    val current by rememberUpdatedState(scrolled)
    // In steps: the light needs no redraw for every pixel.
    val up by remember { derivedStateOf { (current().coerceIn(0f, GLOW_END) / STEP).roundToInt() * STEP } }
    if (glow != null) SwiftlyPageBackdrop(SwiftlyBackdropMode.Home, Modifier.align(Alignment.TopCenter).underColumn(), scrolled = up,
                                            glow = SwiftlyBackdropGlow(shown, glow.tint, strength))
    // The light stands still while the big player opens; what lies on it steps back.
    val page = LocalReceding.current
    DisposableEffect(page) { page?.let { it.inner++ }; onDispose { page?.let { it.inner-- } } }
    Box(Modifier.fillMaxSize().then(if (page != null) Modifier.swiftlyRecedesForPlayer().swiftlyRecedesForPage() else Modifier)) { content() }
}

/** Hue and saturation of the colour at a glow's brightness; a grey cover gives a quiet, near-white light. */
private fun light(color: Color): Color {
    val hsv = FloatArray(3)
    android.graphics.Color.colorToHSV(color.toArgb(), hsv)
    return Color.hsv(hsv[0], hsv[1].coerceAtMost(SATURATION_CAP), 1f)
}

private const val FIRST = 8
private const val SATURATION_CAP = 0.55f
/** By then the light is gone. */
const val GLOW_END = 300f
private const val STEP = 12f
