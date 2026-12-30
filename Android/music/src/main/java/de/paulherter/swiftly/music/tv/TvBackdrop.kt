package de.paulherter.swiftly.music.tv

import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.Animatable
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.size
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.drawscope.scale
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.unit.dp
import de.paulherter.swiftly.design.parts.SwiftlyBackdropFade
import de.paulherter.swiftly.design.parts.swiftlyBackdropFade
import de.paulherter.swiftly.music.Covers
import de.paulherter.swiftly.music.HeartColors
import de.paulherter.swiftly.music.ServerReturn
import de.paulherter.swiftly.shared.Motion
import de.paulherter.swiftly.shared.Theme
import kotlin.coroutines.coroutineContext
import kotlinx.coroutines.ensureActive

// **The ground stands** (`MusicTVBackdrop.swift`). All pages lie over one and the same ground: a page brings none along that would move or
// fade with it, it only says which colours it wants, and these pass over. Until a page knows its colours, the ones before it stay.

/** What the ground shows. */
internal sealed interface TvLook {
    /** Start: a dark tone from the top, the cover's colours at the right. */
    data class Start(val tone: Color, val ground: ImageBitmap?) : TvLook
    /** The pages with a list: a glow at the top. */
    data class Glow(val tone: Color) : TvLook
    /** The detail pages: the cover's colours all over, a cover that is missing, the heart's own. */
    data class Cover(val ground: ImageBitmap) : TvLook
    data object Bare : TvLook
    data object Heart : TvLook

    /** The same picture, at most in another tone: it changes in place instead of being laid over. */
    fun isPictureOf(other: TvLook): Boolean = when {
        this is Start && other is Start -> ground === other.ground
        this is Glow && other is Glow -> true
        else -> this == other
    }
}

/** One picture of the ground; each lies over the one before it. */
internal class TvScene(val turn: Int, look: TvLook) { var look by mutableStateOf(look) }

@Stable
internal class TvStage {
    val scenes = mutableStateListOf<TvScene>()
    private var turns = 0

    fun show(look: TvLook) {
        val top = scenes.lastOrNull()
        if (top != null && look.isPictureOf(top.look)) top.look = look else scenes += TvScene(++turns, look)
    }

    /** The scene covers everything under it. */
    fun stands(scene: TvScene) { scenes.removeAll { it.turn < scene.turn } }
}

internal val LocalTvStage = compositionLocalOf { TvStage() }

/** Tells the ground what this page wants, whenever it is in front. Null: not known yet, the ground stays as it is. */
@Composable
internal fun TvSays(look: TvLook?) {
    val stage = LocalTvStage.current
    val front = LocalTvFront.current
    LaunchedEffect(look, front) { if (front && look != null) stage.show(look) }
}

@Composable
internal fun TvGround(stage: TvStage) = Box(Modifier.fillMaxSize().background(Theme.reason)) {
    for (scene in stage.scenes) key(scene.turn) {
        // The new one fades in over the old one, which stays until then: no dip into the dark between two.
        val share = remember { Animatable(0f) }
        LaunchedEffect(Unit) { share.animateTo(1f, Motion.change()); stage.stands(scene) }
        Box(Modifier.fillMaxSize().graphicsLayer { alpha = share.value }.background(Theme.reason)) { Scene(scene.look) }
    }
}

@Composable
private fun Scene(look: TvLook) = when (look) {
    is TvLook.Start -> StartGround(look)
    is TvLook.Glow -> Glow(look.tone)
    is TvLook.Cover -> CoverWash(look.ground, false, TvSpec.albumShade)
    is TvLook.Bare -> CoverWash(null, true, TvSpec.albumShade)
    is TvLook.Heart -> Box(Modifier.fillMaxSize().drawBehind { drawRect(Brush.linearGradient(HeartColors, Offset(size.width * 0.1f, 0f), Offset(size.width * 0.9f, size.height))) }.background(Theme.reason.copy(alpha = TvSpec.albumShade)))
}

@Composable
private fun StartGround(look: TvLook.Start) = Box(Modifier.fillMaxSize()) {
    val tone by animateColorAsState(look.tone, Motion.change(), label = "tone")
    Box(Modifier.fillMaxSize().drawBehind { drawRect(Brush.verticalGradient(listOf(tone, tone.copy(alpha = 0f)))) })
    look.ground?.let { Image(it, null, Modifier.align(Alignment.TopEnd).size(TvSpec.washWidth, TvSpec.washHeight).swiftlyBackdropFade(SwiftlyBackdropFade.Side), contentScale = ContentScale.FillBounds) }
}

private val GlowHeight = 270.dp
private const val GLOW_REACH = 0.7f

/** The dark tone behind the head of a list page: brightest in the middle, half as bright at the sides. */
@Composable
private fun Glow(wanted: Color) {
    val tone by animateColorAsState(wanted, Motion.change(), label = "glow")
    Box(Modifier.fillMaxSize().drawBehind {
        val high = GlowHeight.toPx()
        val top = Offset(size.width / 2, 0f)
        scale(size.width * GLOW_REACH / high, 1f, top) { drawCircle(Brush.radialGradient(listOf(tone, tone.copy(alpha = 0f)), top, high), high, top) }
    })
}

/** **The ground of album and player**: the cover's own soft colours, darkened so white text reads on a white cover too. */
@Composable
internal fun CoverWash(ground: ImageBitmap?, missing: Boolean, shade: Float) = Box(Modifier.fillMaxSize().background(Theme.reason)) {
    if (missing) Box(Modifier.fillMaxSize().background(Brush.verticalGradient(listOf(TvSpec.noCoverTop, Theme.reason))))
    else if (ground != null) Image(ground, null, Modifier.fillMaxSize(), contentScale = ContentScale.FillBounds)
    Box(Modifier.fillMaxSize().background(Theme.reason.copy(alpha = shade)))
}

/** **One cover as pixels**, for the large sleeve and the ground made from it. The old ones stay until the next are ready. */
@Stable
internal class TvArt {
    var image: ImageBitmap? by mutableStateOf(null)
        private set
    var ground: ImageBitmap? by mutableStateOf(null)
        private set
    /** There is none, or it did not come. */
    var missing by mutableStateOf(false)
        private set
    private var loaded: String? = null

    val look: TvLook? get() = if (missing) TvLook.Bare else ground?.let { TvLook.Cover(it) }

    suspend fun load(covers: Covers, url: String?) {
        if (url != null && url == loaded) return
        val round = ServerReturn.round
        val first = if (url == null) null else covers.bitmap(url)
        coroutineContext.ensureActive()
        if (first == null) { image = null; ground = null; missing = true; loaded = null }
        if (url == null) return
        // It did not come: once more when the server is back.
        val picture = first ?: run { ServerReturn.after(round); covers.awaited(url) }
        coroutineContext.ensureActive()
        missing = false
        image = picture.asImageBitmap()
        val next = covers.ground(url)
        coroutineContext.ensureActive()
        ground = next
        loaded = url
    }
}

/** A cover's own hue, very dark. */
internal fun darkTone(color: Color, value: Float): Color {
    val hsv = FloatArray(3)
    android.graphics.Color.colorToHSV(color.toArgb(), hsv)
    return Color.hsv(hsv[0], hsv[1], value)
}
