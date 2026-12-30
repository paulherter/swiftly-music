package de.paulherter.swiftly.music

import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.size
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.State
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawWithCache
import androidx.compose.ui.graphics.drawscope.drawIntoCanvas
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.nativeCanvas
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.lerp
import coil3.compose.AsyncImage
import coil3.compose.AsyncImagePainter
import de.paulherter.swiftly.design.LocalReduceMotion
import de.paulherter.swiftly.design.SwiftlyCorner
import de.paulherter.swiftly.design.SwiftlyMotion
import de.paulherter.swiftly.design.SwiftlyTokens
import de.paulherter.swiftly.design.motion
import de.paulherter.swiftly.design.smoothRoundedShape
import de.paulherter.swiftly.design.withReducedFadeSeen
import de.paulherter.swiftly.music.core.NowPart
import de.paulherter.swiftly.shared.Glyph
import kotlin.math.abs
import kotlinx.coroutines.flow.first

/** How far the cover steps back while the music rests. */
private const val REST_BY = 0.2f
private const val PLATE = 0.1f
private const val SHADOW = 0.45f
private const val SHADOW_REST = 0.444f
private val ShadowBlur = 24.dp
private val ShadowDrop = 12.dp

/** From [a] to [b] by [share]. */
internal fun mix(a: Float, b: Float, share: Float): Float = a + (b - a) * share

/** The straight part of [value] between [from] and [until], 0 to 1. */
internal fun ramp(value: Float, from: Float, until: Float): Float = ((value - from) / (until - from)).coerceIn(0f, 1f)

/** 1 while the music plays or loads, 0 while it rests: a song that loads was not paused. */
@Composable
internal fun rememberLift(now: NowPart): State<Float> {
    val up = now.playing || now.loadingVisible || LocalReduceMotion.current
    return animateFloatAsState(if (up) 1f else 0f, (if (up) PlayerStage.play else PlayerStage.pause).spec(), label = "lift")
}

/** While the music rests the big cover steps back. */
@Composable
internal fun Modifier.resting(now: NowPart, may: Boolean = true): Modifier {
    val scale = rememberRestScale(rememberLift(now), may)
    return graphicsLayer { scale().let { scaleX = it; scaleY = it } }
}

/** The big cover's size: [lift] 1 while the music plays, 0 while it rests. Beside a pane ([may] false) it never steps back, and glides there with its place. */
@Composable
internal fun rememberRestScale(lift: State<Float>, may: Boolean): () -> Float {
    val share = animateFloatAsState(if (may) 1f else 0f, motion(SwiftlyMotion.Role.Standard), label = "resting")
    return { 1f - REST_BY * (1f - lift.value) * share.value }
}

/**
 * **What flies between the big cover's page and the small row over a pane** (iOS `HeadPosition`): 0 is the page of the cover, 1 the small
 * row. With reduced motion nothing flies: it goes out at one place and comes in at the other.
 */
@Stable
internal class HeadFlight(private val share: State<Float>, private val still: Boolean) {
    val at: Float get() = if (!still) share.value else if (share.value < 0.5f) 0f else 1f
    val alpha: Float get() = if (!still) 1f else abs(1f - 2f * share.value).coerceIn(0f, 1f)
}

/**
 * **The cover on its way** (iOS `CoverFlight`): laid out once at its large size, only moved and scaled. The next song's fades in over the
 * last one's, which stays whole under it, so nothing shows through.
 */
@Composable
internal fun FlyingCover(now: NowPart, frame: SheetFrame, head: HeadFlight, press: State<Float>, modifier: Modifier = Modifier) {
    val lift = rememberLift(now)
    fun share() = mix(1f, SheetSize.headCover / frame.cover.coerceAtLeast(1.dp), head.at)
    fun Modifier.fly() = graphicsLayer {
        val at = head.at
        val scale = share() * (1f - REST_BY * (1f - lift.value) * (1f - at)) * mix(1f, press.value, at)
        val half = lerp(frame.cover, SheetSize.headCover, at) / 2
        translationX = (lerp(frame.left + (frame.column - frame.cover) / 2, frame.left, at) + half - frame.cover / 2).toPx()
        translationY = (lerp(frame.coverTop, frame.headTop, at) + half - frame.cover / 2).toPx()
        scaleX = scale
        scaleY = scale
        alpha = head.alpha
    }
    Box(modifier.size(frame.cover).fly().coverShadow { SHADOW * (1f - SHADOW_REST * (1f - lift.value)) * ramp(1f - head.at, 0.4f, 1f) }) {
        Box(Modifier.fillMaxSize().graphicsLayer {
            // The corner is the one seen, whatever the scale.
            val corner = mix(SwiftlyCorner.tileWide, SwiftlyCorner.coverMini, head.at) / share()
            shape = smoothRoundedShape(corner.dp)
            clip = true
        }) { SongPicture(now.cover?.full, Modifier.fillMaxSize()) }
    }
}

/** The one soft shadow of the player: under the big cover. [strength] is read while drawing. */
private fun Modifier.coverShadow(strength: () -> Float) = drawWithCache {
    val inset = 1.dp.toPx()   // the caster hides under the cover
    val corner = SwiftlyCorner.tileWide.dp.toPx()
    val paint = android.graphics.Paint(android.graphics.Paint.ANTI_ALIAS_FLAG)
    val black = SwiftlyTokens.Colors.baseBlack.color
    onDrawBehind {
        val alpha = strength()
        if (alpha <= 0f) return@onDrawBehind
        paint.color = black.toArgb()
        // A shadow layer's radius is wider than the soft edge it draws: edge = 0.57735 x radius + 0.5.
        paint.setShadowLayer((ShadowBlur.toPx() - 0.5f) / 0.57735f, 0f, ShadowDrop.toPx(), black.copy(alpha = alpha).toArgb())
        drawIntoCanvas { it.nativeCanvas.drawRoundRect(inset, inset, size.width - inset, size.height - inset, corner, corner, paint) }
    }
}

/** One song's picture in the stack of [SongPicture]. */
private class SongSleeve(val url: String?, shown: Float) {
    val shown = Animatable(shown)
    /** The picture is there, or it is certain that none comes. */
    var ready by mutableStateOf(url == null)
}

/** **The cover of the song that plays**: the next one fades in over the last once it is loaded. A missing one is a quiet plate with a wave. */
@Composable
internal fun SongPicture(url: String?, modifier: Modifier = Modifier, glyph: Dp = 96.dp) {
    val sleeves = remember { mutableStateListOf(SongSleeve(url, 1f)) }
    val still = LocalReduceMotion.current
    val fade = motion<Float>(SwiftlyMotion.Role.Select)
    LaunchedEffect(url) {
        if (sleeves.last().url != url) sleeves += SongSleeve(url, 0f)
        val top = sleeves.last()
        snapshotFlow { top.ready }.first { it }
        withReducedFadeSeen(still) { top.shown.animateTo(1f, fade) }
        sleeves.removeAll { it !== top }
    }
    Box(modifier) { for (sleeve in sleeves) key(sleeve) { SleevePicture(sleeve, glyph) } }
}

@Composable
private fun SleevePicture(sleeve: SongSleeve, glyph: Dp) {
    var missing by remember { mutableStateOf(sleeve.url == null) }
    var tries by remember { mutableIntStateOf(0) }
    Box(Modifier.fillMaxSize().graphicsLayer { alpha = sleeve.shown.value }, contentAlignment = Alignment.Center) {
        if (missing) {
            Box(Modifier.fillMaxSize().background(PlayerInk.white.copy(alpha = PLATE)), contentAlignment = Alignment.Center) {
                Symbol(Glyph.Waveform, glyph, color = PlayerInk.white.copy(alpha = if (glyph < 40.dp) 0.6f else 0.35f))
            }
            // It did not come: once more when the server is back.
            if (sleeve.url != null) LaunchedEffect(tries) { ServerReturn.after(ServerReturn.round); tries++ }
        }
        if (sleeve.url != null) key(tries) {
            AsyncImage(sleeve.url, null, Modifier.fillMaxSize(), contentScale = ContentScale.Crop, onState = { state ->
                missing = state is AsyncImagePainter.State.Error
                if (missing || state is AsyncImagePainter.State.Success) sleeve.ready = true
            })
        }
    }
}
