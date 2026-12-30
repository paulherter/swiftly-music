@file:OptIn(ExperimentalComposeUiApi::class)

package de.paulherter.swiftly.music.tv

import androidx.activity.compose.BackHandler
import androidx.compose.animation.core.CubicBezierEasing
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.focusGroup
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.text.BasicText
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.ExperimentalComposeUiApi
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.focus.FocusDirection
import androidx.compose.ui.focus.focusProperties
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.unit.dp
import de.paulherter.swiftly.design.SwiftlyMotion
import de.paulherter.swiftly.design.SwiftlyTokens
import de.paulherter.swiftly.design.TypeWeight
import de.paulherter.swiftly.design.motion
import de.paulherter.swiftly.design.parts.LaunchGroundImage
import de.paulherter.swiftly.design.parts.SwiftlyDevice
import de.paulherter.swiftly.design.parts.SwiftlySwitchGlyph
import de.paulherter.swiftly.design.parts.SwiftlyTvLook
import de.paulherter.swiftly.design.smoothRoundedShape
import de.paulherter.swiftly.music.MusicProof
import de.paulherter.swiftly.music.MusicSession
import de.paulherter.swiftly.music.asHeading
import de.paulherter.swiftly.music.asks
import de.paulherter.swiftly.music.core.AccountRow
import de.paulherter.swiftly.music.core.MusicSettingsIntent
import de.paulherter.swiftly.shared.Theme
import de.paulherter.swiftly.shared.motionReduced
import de.paulherter.swiftly.shared.translated
import kotlinx.coroutines.delay

/** Once per process, in the first frame, and never when music already plays: the phone's rule. */
internal fun tvAsksWho(session: MusicSession): Boolean = MusicProof["MusicProofTv"] == "who" || asks(session)

/** The people of the question: who listened last comes first, and the same name on two servers gets the server's name under it. */
internal fun tvListeners(accounts: List<AccountRow>): List<TvPerson> = accounts.sortedByDescending { it.active }.map { row ->
    TvPerson(row.key, row.userName, row.imageUrl, row.serverName.takeIf { accounts.count { it.userName == row.userName } > 1 })
}

private data object TvWhoAlways

/** **"Wer hört?"** when the app opens with more than one account (`MusicTVWho`): the faces in one row, "Immer fragen" in the corner. Back stays with the last one. */
@Composable
internal fun TvWho(session: MusicSession, close: () -> Unit) {
    // As the accounts stood when the question came: a switch must not reorder the faces.
    val people = remember { tvListeners(session.accounts) }
    var person by remember { mutableStateOf<Any?>(people.firstOrNull()?.let { TvPersonPlace(it.id) }) }
    val places = remember { TvPlaces { if (it is TvPersonPlace) person = it } }
    val front = LocalTvFront.current
    // The switch stays out of reach at first, so the focus begins on the faces.
    var ready by remember { mutableStateOf(false) }
    LaunchedEffect(Unit) { delay(READY_MS); ready = true }
    BackHandler(front, close)
    people.firstOrNull()?.let { TvHolds(places, TvPersonPlace(it.id)) }
    Box(Modifier.fillMaxSize().background(Theme.reason)) {
        Ground()
        Box(Modifier.fillMaxWidth().padding(top = TitleTop), contentAlignment = Alignment.TopCenter) { BasicText(translated("Wer hört?"), Modifier.asHeading(), TvType.pageTitle) }
        // The switch stands far below in the corner, where the way down from the middle would not find it.
        Box(Modifier.padding(top = PicturesTop - TvFormSpec.peopleAir).focusProperties {
            onExit = { if (requestedFocusDirection == FocusDirection.Down) { if (ready) runCatching { places.door(TvWhoAlways).requestFocus() } else cancelFocusChange() } }
        }.focusGroup()) {
            TvPeople(places, people) { key ->
                if (key != session.active?.key) session.switchTo(key)
                close()
            }
        }
        val asks = session.settings.askWho
        TvFront(front && ready) {
            TvPress(places, TvWhoAlways, { session.send(MusicSettingsIntent.SetAskWho(!asks)) }, Modifier.align(Alignment.BottomStart).padding(start = TvSpec.edge, bottom = TvSpec.barTop).focusProperties {
                onExit = {
                    if (requestedFocusDirection == FocusDirection.Up) person?.let { runCatching { places.door(it).requestFocus() } }
                    else if (requestedFocusDirection == FocusDirection.Down || requestedFocusDirection == FocusDirection.Left || requestedFocusDirection == FocusDirection.Right) cancelFocusChange()
                }
            }.focusGroup(),
                    label = translated("Immer fragen"), value = translated(if (asks) "An" else "Aus"), scale = 1f) { focused ->
                Row(Modifier.height(AlwaysHeight).then(if (focused) Modifier.background(FocusWhite, smoothRoundedShape(SwiftlyTvLook.row.dp)) else Modifier).padding(horizontal = AlwaysInset),
                    Arrangement.spacedBy(SwiftlyTokens.TV.Spacing.md.dp), Alignment.CenterVertically) {
                    BasicText(translated("Immer fragen"), style = tvText(ALWAYS_SIZE, TypeWeight.Medium).copy(color = if (focused) Theme.reason else Theme.fontQuiet))
                    SwiftlySwitchGlyph(asks, Theme.accent, size = SwiftlyDevice.Tv, focused = focused)
                }
            }
        }
    }
}

/** **The ground of the question** (`LaunchGround`): the app's colours as one soft wall that drifts slowly, under a dark veil and the look's glow. */
@Composable
private fun Ground() {
    val colours = listOf(Theme.accent, SwiftlyTokens.Colors.launchField1.color, SwiftlyTokens.Colors.launchField2.color, SwiftlyTokens.Colors.launchField3.color)
    val wall = remember(colours) { LaunchGroundImage.fields(colours).asImageBitmap() }
    var entered by remember { mutableStateOf(false) }
    LaunchedEffect(Unit) { entered = true }
    val share by animateFloatAsState(if (entered) 1f else 0f, motion(SwiftlyMotion.Role.Sheet), label = "ground")
    val drift = if (motionReduced()) null else {
        val run = rememberInfiniteTransition(label = "wall")
        run.animateFloat(-DRIFT, DRIFT, infiniteRepeatable(tween(DRIFT_ACROSS_MS, easing = DriftEasing), RepeatMode.Reverse), label = "across") to
            run.animateFloat(-DRIFT, DRIFT, infiniteRepeatable(tween(DRIFT_DOWN_MS, easing = DriftEasing), RepeatMode.Reverse), label = "down")
    }
    val veil = SwiftlyTokens.Colors.scrimMenu
    Box(Modifier.fillMaxSize().clipToBounds()) {
        Image(wall, null, Modifier.fillMaxSize().graphicsLayer {
            alpha = share.coerceIn(0f, 1f) * LaunchGroundImage.wallOpacity
            scaleX = WALL_SCALE; scaleY = WALL_SCALE
            translationX = (drift?.first?.value ?: 0f) * size.width
            translationY = (drift?.second?.value ?: 0f) * size.height
        }, contentScale = ContentScale.Crop)
        Box(Modifier.fillMaxSize().background(veil.color(alpha = veil.alpha * VEIL)))
        Box(Modifier.fillMaxSize().graphicsLayer { alpha = share.coerceIn(0f, 1f) * GLOW }) { TvFormGlow() }
    }
}

/** The wall is 30 % larger than the screen: room for the drift on every side. */
private const val WALL_SCALE = 1.3f
private const val DRIFT = 0.11f
private const val DRIFT_ACROSS_MS = 38_000
private const val DRIFT_DOWN_MS = 52_000
private val DriftEasing = CubicBezierEasing(0.42f, 0f, 0.58f, 1f)
private const val VEIL = 0.55f
private const val GLOW = 0.5f

private val TitleTop = 300.dp
private val PicturesTop = 418.dp
private val AlwaysHeight = 84.dp
private val AlwaysInset = 26.dp
private const val READY_MS = 900L
private const val ALWAYS_SIZE = 30f
