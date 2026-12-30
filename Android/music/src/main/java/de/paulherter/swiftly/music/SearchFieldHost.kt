package de.paulherter.swiftly.music

import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.ime
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.wrapContentHeight
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import de.paulherter.swiftly.design.SwiftlyTokens
import de.paulherter.swiftly.design.parts.LocalSwiftlyGlassVeil
import de.paulherter.swiftly.design.parts.SwiftlyBottomVeil
import de.paulherter.swiftly.design.parts.SwiftlyEdge
import de.paulherter.swiftly.design.parts.SwiftlyGlassVeil
import de.paulherter.swiftly.design.parts.SwiftlySearchField
import de.paulherter.swiftly.design.parts.SwiftlySearchFieldMode
import de.paulherter.swiftly.design.parts.SwiftlyTabBarStripHeight
import de.paulherter.swiftly.music.core.SearchIntent
import de.paulherter.swiftly.shared.Glyph
import de.paulherter.swiftly.shared.Motion
import de.paulherter.swiftly.shared.Theme
import de.paulherter.swiftly.shared.translated

/** What the field takes above the mini player or the bar. */
internal val SearchFieldRoom: Dp = (SwiftlyTokens.Size.searchField + SwiftlyTokens.Spacing.floatGap).dp

/** The search's own first page is in front, on the phone. */
internal val Navigation.showsSearchField: Boolean get() = !wide && region == Region.Search && stack.pages.isEmpty()

/**
 * **The phone's floating search field** (iOS `MusicSearchFieldHost`), drawn by the root over the bar. Inside the page it lay under the bar's
 * veil, which the root draws after every page, and could hardly be seen. A page opened from the search takes it away with its motion.
 * [mini]: what the mini player takes above the bar.
 */
@Composable
internal fun BoxScope.SearchFieldHost(shell: Shell, mini: Dp) {
    val navigation = shell.navigation
    if (shell.wide || navigation.region != Region.Search) return
    val stack = navigation.stack
    val drawn by remember(stack) { derivedStateOf { stack.pages.isEmpty() || stack.seen(stack.root) > 0f } }
    if (!drawn) return
    val density = LocalDensity.current
    val focus = LocalFocusManager.current
    val keyboard = with(density) { WindowInsets.ime.getBottom(this).toDp() }
    val rest = SwiftlyTabBarStripHeight + navigationBar() + mini + SwiftlyTokens.Spacing.floatGap.dp
    val onKeyboard = keyboard + SwiftlyTokens.Spacing.sm.dp
    val rides = onKeyboard > rest
    // On the keyboard the bar's veil is out of sight: the same one stands behind the field, so the page does not show through.
    val behind by animateFloatAsState(if (rides) 1f else 0f, Motion.change(), label = "keyboardVeil")
    // The glass blurs the page without the veil over it, so it takes the veil's tone at its height.
    val edge = LocalWindowInfo.current.containerSize.height + with(density) { (SwiftlyTokens.Size.blurBarBottomDrop.dp - if (rides) keyboard else 0.dp).toPx() }
    val veil = remember(edge) { SwiftlyGlassVeil({ 1f }, { edge }, edge = SwiftlyEdge.Bottom) }
    Box(Modifier.fillMaxSize().graphicsLayer { alpha = stack.seen(stack.root) }) {
        if (behind > 0f) Box(Modifier.align(Alignment.BottomCenter).padding(bottom = keyboard).fillMaxWidth().height(SwiftlyTabBarStripHeight).graphicsLayer { alpha = behind }) {
            Box(Modifier.matchParentSize().wrapContentHeight(Alignment.Bottom, unbounded = true)) { SwiftlyBottomVeil(tone = Theme.reason) }
        }
        CompositionLocalProvider(LocalSwiftlyGlassVeil provides veil) {
            SwiftlySearchField(navigation.searchText, shell::search, translated("Songs, Alben und Künstler"), translated("Eingabe löschen"), slot(Glyph.Magnifier, 17f), slot(Glyph.CrossCircleFilled, 17f),
                Modifier.align(Alignment.BottomCenter).padding(horizontal = Theme.edgeSpacing).padding(bottom = maxOf(rest, onKeyboard)), SwiftlySearchFieldMode.Floating,
                navigation.searchFocused, { navigation.searchFocused = it && stack.pages.isEmpty() }, { shell.session.search.send(SearchIntent.Submit); focus.clearFocus() })
        }
    }
}
