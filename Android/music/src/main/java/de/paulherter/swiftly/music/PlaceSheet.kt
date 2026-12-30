package de.paulherter.swiftly.music

import androidx.activity.compose.BackHandler
import androidx.compose.animation.core.Animatable
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.Orientation
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.gestures.draggable
import androidx.compose.foundation.gestures.rememberDraggableState
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.saveable.rememberSaveableStateHolder
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.nestedscroll.NestedScrollConnection
import androidx.compose.ui.input.nestedscroll.NestedScrollSource
import androidx.compose.ui.input.nestedscroll.nestedScroll
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.Velocity
import androidx.compose.ui.unit.dp
import de.paulherter.swiftly.design.LocalReduceMotion
import de.paulherter.swiftly.design.SwiftlyMotion
import de.paulherter.swiftly.design.SwiftlyTokens
import de.paulherter.swiftly.design.parts.SwiftlyCloseButton
import de.paulherter.swiftly.design.parts.SwiftlyHeaderCompact
import de.paulherter.swiftly.design.parts.SwiftlyHeaderMode
import de.paulherter.swiftly.design.parts.SwiftlyHeaderTitle
import de.paulherter.swiftly.design.parts.SwiftlyHeaderTitleStyle
import de.paulherter.swiftly.design.parts.SwiftlyPageHeader
import de.paulherter.swiftly.design.parts.partDrawnText
import de.paulherter.swiftly.design.smoothRoundedShape
import de.paulherter.swiftly.shared.Theme
import de.paulherter.swiftly.shared.motionReduced
import de.paulherter.swiftly.shared.translated
import kotlinx.coroutines.launch

// The profile on the phone (iOS `SettingsSheetHost`): a large sheet from below with pages of its own, as the player's `PlaceSheet`.

/** Inside the phone's profile sheet: how it closes, and whether the page is its first one. */
internal class PlaceFrame(val first: Boolean, val close: () -> Unit)

internal val LocalPlaceFrame = compositionLocalOf<PlaceFrame?> { null }

private object Place {
    /** The row of the X under the sheet's edge (iOS `placeSheetTop`). */
    val top = SwiftlyTokens.Spacing.lg.dp
    /** Under the row of a deeper page. */
    val headerBottom = 18.dp
    /** The edge a finger pulls the sheet down by. */
    val grab = 28.dp
    /** Pulled this much of its height, or thrown this fast (px a second), it closes. */
    const val CLOSE_SHARE = 0.2f
    const val FLICK = 1800f
}

/** The profile's pages in their sheet. */
@Composable
internal fun ProfileSheet(shell: Shell) {
    val navigation = shell.navigation
    val stack = navigation.place
    val close = { navigation.placeOpen = false }
    PlaceSheet(navigation.placeOpen, close, onGone = stack::clear) {
        stack.holder = rememberSaveableStateHolder()
        stack.reduce = motionReduced()
        // No tab bar and no mini player in here.
        val inside = Shell(shell.session, navigation, navigationBar() + SwiftlyTokens.Spacing.lg.dp, shell.wide, shell.signInAgain, shell.addAccount)
        MusicStackView(stack) { page ->
            CompositionLocalProvider(LocalPlaceFrame provides PlaceFrame(page.route == null, close)) {
                when (val route = page.route) {
                    is MusicRoute.License -> LicensePage(inside, route.id, route.name)
                    else -> SettingsRoute(inside, (route as? MusicRoute.Settings)?.page ?: navigation.placeRoot)
                }
            }
        }
    }
}

/** **A sheet as tall as the screen under the status bar.** A pull at its edge or on a list at its top takes it down, back and the ground beside it close it. */
@Composable
internal fun PlaceSheet(opened: Boolean, close: () -> Unit, onGone: () -> Unit, content: @Composable () -> Unit) {
    // Back from the sign-in it stands there already.
    val rise = remember { Animatable(if (opened) 1f else 0f) }
    val drag = remember { Animatable(0f) }
    val scope = rememberCoroutineScope()
    val still = LocalReduceMotion.current
    val shut by rememberUpdatedState(close)
    val gone by rememberUpdatedState(onGone)
    // Every opening starts at the top of its page. Counted while composing: counted in an effect, the page was built twice, and the first one,
    // gone at once, had taken the scanned link with it.
    val turns = remember { intArrayOf(0) }
    val opening = remember(opened) { if (opened) turns[0]++; turns[0] }
    val height = remember { floatArrayOf(1f) }
    /** The finger's speed when it let go, px a second: the sheet goes on with it. */
    val thrown = remember { floatArrayOf(0f) }
    LaunchedEffect(opened) {
        fun spec(exit: Boolean) = if (still) SwiftlyMotion.reducedFade() else SwiftlyMotion.spec<Float>(SwiftlyMotion.Role.Sheet, exit = exit, visibilityThreshold = 0.25f / height[0])
        if (opened) {
            drag.snapTo(0f)
            rise.animateTo(1f, spec(false))
        } else if (rise.value > 0f) {
            val speed = thrown[0].also { thrown[0] = 0f }
            rise.animateTo(0f, spec(true), initialVelocity = if (still) 0f else -speed / height[0])
            drag.snapTo(0f)
            gone()
        }
    }
    if (!opened && rise.value == 0f && !rise.isRunning) return
    // Only once the sheet is there: the last handler to come answers first, before the pages under it.
    BackHandler(opened) { close() }
    BoxWithConstraints(Modifier.fillMaxSize()) {
        val tall = constraints.maxHeight.toFloat().coerceAtLeast(1f).also { height[0] = it }
        Box(Modifier.fillMaxSize().graphicsLayer { alpha = rise.value.coerceIn(0f, 1f) * (1f - (drag.value / tall).coerceIn(0f, 1f)) }
            .background(SwiftlyTokens.Colors.surfaceOverlay.color).pointerInput(Unit) { detectTapGestures { shut() } })
        fun release(speed: Float) {
            if (drag.value > tall * Place.CLOSE_SHARE || speed > Place.FLICK) { thrown[0] = speed.coerceAtLeast(0f); shut() }
            else scope.launch { drag.animateTo(0f, SwiftlyMotion.spec(SwiftlyMotion.Role.Sheet), initialVelocity = speed) }
        }
        val pull = remember(tall) { object : NestedScrollConnection {
            // Pushed up again, the sheet comes back before the list scrolls.
            override fun onPreScroll(available: Offset, source: NestedScrollSource): Offset {
                if (source != NestedScrollSource.UserInput || available.y >= 0f || drag.value <= 0f) return Offset.Zero
                val taken = maxOf(available.y, -drag.value)
                scope.launch { drag.snapTo(drag.value + taken) }
                return Offset(0f, taken)
            }
            // What a list at its top leaves over moves the sheet.
            override fun onPostScroll(consumed: Offset, available: Offset, source: NestedScrollSource): Offset {
                if (source != NestedScrollSource.UserInput || available.y <= 0f) return Offset.Zero
                scope.launch { drag.snapTo(drag.value + available.y) }
                return Offset(0f, available.y)
            }
            override suspend fun onPreFling(available: Velocity): Velocity {
                if (drag.value <= 0f) return Velocity.Zero
                release(available.y)
                return available
            }
        } }
        Box(Modifier.fillMaxSize().padding(top = systemTop())
            .graphicsLayer { if (still) alpha = rise.value else translationY = (1f - rise.value) * tall + drag.value }
            .clip(smoothRoundedShape(topStart = Theme.cornerSheet, topEnd = Theme.cornerSheet)).background(Theme.reason).nestedScroll(pull)) {
            key(opening) { content() }
            Box(Modifier.fillMaxWidth().height(Place.grab).draggable(
                rememberDraggableState { delta -> scope.launch { drag.snapTo((drag.value + delta).coerceAtLeast(0f)) } }, Orientation.Vertical, onDragStopped = { speed -> release(speed) }))
        }
    }
}

/** **A page in the sheet**: the first one has its big title on the line of the X, one behind it a single row with the way back, its small title and the X. */
@Composable
internal fun PlacePage(place: PlaceFrame, title: String, offset: () -> Float, back: () -> Unit, content: @Composable (top: Dp) -> Unit) = HeadedPage(content) { modifier ->
    val shut: @Composable () -> Unit = { Box(Modifier.size(SwiftlyTokens.Size.controlHeight.dp), Alignment.Center) { SwiftlyCloseButton(translated("Schließen"), PlayerIcon, place.close) } }
    // A title too long for the big line stands in the small row, as on a deeper page; nothing lies behind it to go back to.
    val big = rememberTextMeasurer().measure(title, SwiftlyTokens.TypeScale.titleTab.let { partDrawnText(it.size, it.weight) }, softWrap = false, maxLines = 1).size.width / LocalDensity.current.density
    val fits = big <= LocalConfiguration.current.screenWidthDp - Theme.edgeSpacing.value - Theme.backInset.value - SwiftlyTokens.Size.controlHeight - SwiftlyTokens.Spacing.sm
    // The sheet stands below the status bar already.
    if (place.first && fits) SwiftlyPageHeader(SwiftlyHeaderMode.Tab, leadingInset = Theme.edgeSpacing, trailingInset = Theme.backInset, modifier = modifier, scrolled = offset(),
                                               compact = SwiftlyHeaderCompact(title), top = Place.top, underStatusBar = false, trail = shut) { SwiftlyHeaderTitle(title) }
    else SwiftlyPageHeader(SwiftlyHeaderMode.Pushed, leadingInset = Theme.backInset, trailingInset = Theme.backInset, modifier = modifier, scrolled = offset(), pinned = true,
                           compact = SwiftlyHeaderCompact(title), top = Place.top, bottom = Place.headerBottom, underStatusBar = false,
                           lead = { if (!place.first) BackButton(back = back) }, trail = shut) { SwiftlyHeaderTitle(title, SwiftlyHeaderTitleStyle.Subpage) }
}
