package de.paulherter.swiftly.music

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.Stable
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clipToBounds
import de.paulherter.swiftly.design.parts.SwiftlyPageStack
import de.paulherter.swiftly.design.parts.SwiftlyPageStackView
import de.paulherter.swiftly.design.parts.SwiftlyStackPage
import de.paulherter.swiftly.design.parts.SwiftlyZoomPick
import de.paulherter.swiftly.design.parts.SwiftlyZoomSlot
import kotlinx.coroutines.CoroutineScope

// The pages of one place and their motion are the shared part (`Android/design` PageStack.kt), the same the player has: a page grows out of
// the tile that opened it and goes back into it, any other slides in from the right, and the back gesture drags it with the finger.

/** One opened page; its [route] is null for a place's own first page. Opened again it is a new one, with its own scroll position. */
typealias OpenPage = SwiftlyStackPage<MusicRoute>

val OpenPage.route: MusicRoute? get() = target

val LocalPage = compositionLocalOf<OpenPage> { error("outside of a page") }

/** Something the opened page holds until it is closed, by [name]. */
@Composable
fun <T : Any> kept(name: String, make: () -> T): T {
    val page = LocalPage.current
    @Suppress("UNCHECKED_CAST")
    return remember(page, name) { page.held.getOrPut(name, make) as T }
}

/** The pages of one place. [pick]: the tiles they grow out of, on the phone; without it every page slides. */
@Stable
class MusicStack(name: String, scope: CoroutineScope, pick: SwiftlyZoomPick? = null) : SwiftlyPageStack<MusicRoute>(name, scope, pick) {
    /** The page that stands on top already is not laid over itself. */
    override fun push(target: MusicRoute, from: SwiftlyZoomSlot?, fromSidebar: Boolean) {
        if (pages.lastOrNull()?.target != target) super.push(target, from, fromSidebar)
    }

    /** What the first page held goes too. */
    override fun clear() { super.clear(); forget(root) }
}

/** Draws [stack]: the top page and, during a motion, the ones below. */
@Composable
fun MusicStackView(stack: MusicStack, page: @Composable (OpenPage) -> Unit) =
    // On the tablet the page below would slide out over the sidebar.
    SwiftlyPageStackView(stack, Modifier.clipToBounds()) { one ->
        // The page ends before the column, its ground goes on behind it.
        Box(Modifier.fillMaxSize().padding(end = LocalColumnRoom.current)) { CompositionLocalProvider(LocalPage provides one) { page(one) } }
    }
