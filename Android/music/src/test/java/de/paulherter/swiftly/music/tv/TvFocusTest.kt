@file:OptIn(ExperimentalFoundationApi::class, ExperimentalTestApi::class)

package de.paulherter.swiftly.music.tv

import android.app.Application
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.gestures.LocalBringIntoViewSpec
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.test.ExperimentalTestApi
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performKeyInput
import androidx.compose.ui.test.pressKey
import androidx.compose.ui.unit.dp
import de.paulherter.swiftly.music.MusicRoute
import de.paulherter.swiftly.music.MusicStack
import de.paulherter.swiftly.music.SettingsPage
import de.paulherter.swiftly.music.route
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/** The way of the remote, with the parts the pages are built from: where the focus lands, and where it comes back to. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34], application = Application::class, qualifiers = "w1920dp-h1080dp-television-mdpi")
class TvFocusTest {
    @get:Rule val rule = createComposeRule()
    private val places = TvPlaces()
    private val other = TvPlaces()
    private var covered by mutableStateOf(false)

    @Composable
    private fun Rows() = CompositionLocalProvider(LocalBringIntoViewSpec provides rememberPinned(91.dp)) {
        LazyColumn(Modifier.height(546.dp)) {
            items((0..3).toList(), key = { it }) { row ->
                Box(Modifier.height(475.dp)) {
                    val list = rememberLazyListState()
                    CompositionLocalProvider(LocalBringIntoViewSpec provides rememberKept(80.dp, 80.dp)) {
                        LazyRow(Modifier.tileRow(places) { list.layoutInfo.visibleItemsInfo.firstOrNull { it.offset >= -1 }?.let { TvMark("$row", it.key as String) } }, list, horizontalArrangement = Arrangement.spacedBy(52.dp)) {
                            items((0..9).map { "$it" }, key = { it }) { tile -> TvPress(places, TvMark("$row", tile), { covered = true }) { Box(Modifier.size(252.dp)) } }
                        }
                    }
                }
            }
        }
    }

    private fun page() = rule.setContent {
        Box(Modifier.fillMaxSize()) {
            TvFront(!covered) {
                Column {
                    TvPress(places, "tab", { }) { Box(Modifier.size(100.dp)) }
                    Rows()
                }
                TvHolds(places, TvMark("0", "0"))
            }
            if (covered) TvFront(true) {
                TvPress(other, "play", { }) { Box(Modifier.size(100.dp)) }
                TvHolds(other, "play")
            }
        }
    }

    private fun press(keys: List<Key>) { for (key in keys) { rule.onRoot().performKeyInput { pressKey(key) }; rule.waitForIdle() } }

    @Test fun anotherRowBeginsUnderItsHeading() {
        page()
        rule.waitForIdle()
        assertEquals(TvMark("0", "0"), places.at)
        press(listOf(Key.DirectionRight, Key.DirectionRight, Key.DirectionDown))
        assertEquals(TvMark("1", "0"), places.at)
        press(listOf(Key.DirectionUp, Key.DirectionUp))
        assertEquals("tab", places.at)
    }

    @Test fun leftNeverLeavesTheRow() {
        page()
        rule.waitForIdle()
        press(listOf(Key.DirectionDown, Key.DirectionLeft))
        assertEquals(TvMark("1", "0"), places.at)
    }

    @Test fun backLandsOnTheTileThatOpenedThePage() {
        page()
        rule.waitForIdle()
        press(listOf(Key.DirectionDown, Key.DirectionRight, Key.DirectionRight, Key.DirectionCenter))
        assertEquals("the new page has the focus", "play", other.at)
        rule.runOnIdle { covered = false }
        rule.waitForIdle()
        assertEquals(TvMark("1", "2"), places.at)
    }

    @Test fun aPageThatIsGoneBeforeItTookTheFocusLeavesItWhereItWas() {
        page()
        rule.waitForIdle()
        press(listOf(Key.DirectionRight))
        rule.runOnIdle { covered = true }
        rule.runOnIdle { covered = false }
        rule.waitForIdle()
        assertEquals(TvMark("0", "1"), places.at)
    }

    private val over = TvOver()

    @Test fun aMenuHoldsTheRemoteAndGivesTheFocusBack() {
        var chosen = ""
        rule.setContent {
            TvFront(over.open == null) {
                TvPress(places, "sort", { over.menu(TvPlace.Middle) { listOf(TvMenuRow("a") { chosen = "a" }, TvMenuRow("b", selected = true) { chosen = "b" }, TvMenuRow("c") { chosen = "c" }) } }) { Box(Modifier.size(100.dp)) }
                TvHolds(places, "sort")
            }
            TvOverLayer(over)
        }
        rule.waitForIdle()
        press(listOf(Key.DirectionCenter))
        assertEquals("the page is out of reach", null, places.at)
        press(listOf(Key.DirectionDown, Key.DirectionDown, Key.DirectionDown, Key.DirectionCenter))
        assertEquals("it began on the chosen row and ended on the last", "c", chosen)
        assertEquals("sort", places.at)
    }

    @Test fun aPageMayNotTakeTheFocusFromTheBar() {
        rule.setContent {
            Column {
                TvPress(other, "tab", { }) { Box(Modifier.size(100.dp)) }
                TvPress(places, "capsule", { }) { Box(Modifier.size(100.dp)) }
                TvHolds(places, "capsule", mayTake = { false })
            }
        }
        rule.waitForIdle()
        // The bar never holds on to the focus, it only got it.
        rule.runOnIdle { other.ask("tab") }
        rule.waitForIdle()
        assertEquals("tab", other.at)
        press(listOf(Key.DirectionDown))
        assertEquals("capsule", places.at)
    }

    /** The server is gone while a page loads: its button goes, "Erneut versuchen" comes and has the focus. It must also look like it. */
    @Test fun whatTakesOverTheFocusInTheSameFrameIsLit() {
        var failed by mutableStateOf(false)
        var lit = false
        rule.setContent {
            TvFront(true) {
                TvHolds(places, if (failed) TvRetry else "play", again = failed)
                if (failed) TvPress(places, TvRetry, { }) { lit = it; Box(Modifier.size(100.dp)) } else TvPress(places, "play", { }) { Box(Modifier.size(100.dp)) }
            }
        }
        rule.waitForIdle()
        assertEquals("play", places.at)
        rule.runOnIdle { failed = true }
        rule.waitForIdle()
        assertEquals(TvRetry, places.at)
        assertEquals("the button that has the focus shows it", true, lit)
    }

    /** The avatar at the top right of an album: up from its button reaches it, the page still begins on the button, and back from the profile is on the avatar. */
    @Test fun theProfileOpenedFromAPageGivesTheFocusBackToTheAvatar() {
        rule.setContent {
            TvFront(!covered) {
                Box(Modifier.fillMaxSize()) {
                    TvHolds(places, "play")
                    Box(Modifier.offset(80.dp, 760.dp).upTo(places) { TvAvatarPlace }) { TvPress(places, "play", { }) { Box(Modifier.size(500.dp, 88.dp)) } }
                    Box(Modifier.offset(1768.dp, 60.dp)) { TvPress(places, TvAvatarPlace, { covered = true }) { Box(Modifier.size(72.dp)) } }
                }
            }
            if (covered) TvFront(true) {
                TvPress(other, "account", { }) { Box(Modifier.size(100.dp)) }
                TvHolds(other, "account")
            }
        }
        rule.waitForIdle()
        assertEquals("play", places.at)
        press(listOf(Key.DirectionUp))
        assertEquals(TvAvatarPlace, places.at)
        press(listOf(Key.DirectionCenter))
        assertEquals("account", other.at)
        rule.runOnIdle { covered = false }
        rule.waitForIdle()
        assertEquals(TvAvatarPlace, places.at)
    }

    /** The account changed in a profile that was opened from an album: the album was the other account's. */
    @Test fun onlyThePageInViewStays() {
        val stack = MusicStack("start", kotlinx.coroutines.CoroutineScope(androidx.compose.runtime.BroadcastFrameClock()))
        stack.push(MusicRoute.Album("a"))
        stack.push(MusicRoute.Settings(SettingsPage.Profile))
        stack.keepTop()
        assertEquals(listOf<MusicRoute?>(MusicRoute.Settings(SettingsPage.Profile)), stack.pages.map { it.route })
    }
}
