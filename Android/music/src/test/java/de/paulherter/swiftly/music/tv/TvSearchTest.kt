@file:OptIn(ExperimentalTestApi::class)

package de.paulherter.swiftly.music.tv

import android.app.Application
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.size
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.test.ExperimentalTestApi
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performKeyInput
import androidx.compose.ui.test.pressKey
import androidx.compose.ui.unit.dp
import de.paulherter.swiftly.music.asksFor
import de.paulherter.swiftly.music.core.RequestItemState
import de.paulherter.swiftly.music.core.RequestStatus
import de.paulherter.swiftly.music.core.SearchIntent
import de.paulherter.swiftly.music.core.SearchScreen
import de.paulherter.swiftly.music.core.SearchView
import de.paulherter.swiftly.music.pauseBefore
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/** The keys of the search, what it does without a server, the menus and the requests. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34], application = Application::class, qualifiers = "w1920dp-h1080dp-television-mdpi")
class TvSearchTest {
    @get:Rule val rule = createComposeRule()

    @Test fun wordsBeginWithACapital() {
        val typed = "TATORT".fold("") { words, one -> TvKeys.typed(one.toString(), words) }
        assertEquals("Tatort", typed)
        assertEquals("Tatort M", TvKeys.typed("M", TvKeys.withSpace(typed)))
        assertEquals("Ac-D", TvKeys.typed("D", "Ac-"))
        assertEquals("the sharp s has no capital of one letter", "ß", TvKeys.typed("ß", ""))
    }

    @Test fun aSpaceNeedsALetterBefore() {
        assertEquals("", TvKeys.withSpace(""))
        assertEquals("a ", TvKeys.withSpace(TvKeys.withSpace("a")))
    }

    @Test fun deleteTakesOneCharacter() {
        assertEquals("a", TvKeys.withoutLast("ab"))
        assertEquals("a", TvKeys.withoutLast("a\uD83C\uDFB5"))
        assertEquals("", TvKeys.withoutLast(""))
    }

    @Test fun everyLanguageHasItsKeysInRowsOfSix() {
        for (language in listOf("de", "en", "ru")) {
            val rows = TvKeys.rows(language)
            assertTrue(rows.all { row -> row.sumOf { it.span } <= TvSpec.keyColumns })
            val places = rows.flatten().map { it.place }
            assertEquals("no key twice", places.size, places.toSet().size)
            assertEquals(TvKeyKind.Delete, rows.last().single().kind)
        }
        assertTrue(TvKeys.letters("de").containsAll(listOf("Ä", "Ö", "Ü", "ß")))
    }

    private fun view(screen: SearchScreen, outage: String? = null) = SearchView(text = "", chips = emptyList(), selected = null, note = null, screen = screen, notice = null, outage = outage)
    private fun idle() = SearchScreen.Idle("", "", emptyList(), "", emptyList(), false)

    @Test fun withoutAServerTheSearchAsksAgain() {
        assertEquals(SearchIntent.Retry, asksFor(view(SearchScreen.Failed("a", "", ""))))
        assertEquals(SearchIntent.Load, asksFor(view(idle(), outage = "away")))
        assertNull("a library without genres", asksFor(view(idle())))
        assertNull(asksFor(view(SearchScreen.NoResults("a", ""))))
        assertEquals(listOf(3_000L, 6_000L, 12_000L, 24_000L, 30_000L, 30_000L), (0..5).map(::pauseBefore))
    }

    @Test fun theMessageStaysWhileTheSameTermIsAskedAgain() {
        val failed = view(SearchScreen.Failed("a", "", ""))
        assertTrue(asksAgain(failed, view(SearchScreen.Searching("a", null))))
        assertFalse("another term", asksAgain(failed, view(SearchScreen.Searching("ab", null))))
        assertFalse(asksAgain(view(idle()), view(SearchScreen.Searching("a", null))))
    }

    @Test fun rightFromTheKeysHasAlwaysAGoalOrNone() {
        val face = { view: SearchView -> TvSearchFace(view, false) { error("nothing from outside") } }
        assertNull(face(view(idle())).first)
        assertEquals(TvRetry, face(view(SearchScreen.Offline("a", "", ""))).first)
        val recents = face(view(SearchScreen.Idle("", "", listOf("one", "two"), "", emptyList(), false)))
        assertTrue(recents.first in recents.places)
        assertEquals("both words and the way to forget them", 3, recents.places.size)
    }

    @Test fun oneButtonForEveryStateOfARequest() {
        fun state(status: RequestStatus, can: Boolean = false) = RequestItemState("album:1", status, "", null, can)
        assertEquals(AskAct.Ask, askAct(null, own = false, library = false))
        assertEquals(AskAct.Library, askAct(state(RequestStatus.Available), own = false, library = true))
        assertEquals(AskAct.Limit, askAct(state(RequestStatus.QuotaReached), own = false, library = false))
        assertEquals(AskAct.Again, askAct(state(RequestStatus.Failed(null), can = true), own = false, library = false))
        assertEquals(AskAct.None, askAct(state(RequestStatus.Failed(null)), own = false, library = false))
        assertEquals(AskAct.Withdraw, askAct(state(RequestStatus.Pending), own = true, library = false))
        assertEquals(AskAct.None, askAct(state(RequestStatus.Pending), own = false, library = false))
    }

    @Test fun theNextRequestTakesTheFocusOfTheOneThatGoes() {
        assertEquals("c", nextRow(listOf("a", "b", "c"), listOf("a", "c"), "b"))
        assertEquals("b", nextRow(listOf("a", "b", "c"), listOf("a", "b"), "c"))
        assertNull(nextRow(listOf("a"), emptyList(), "a"))
    }

    // Menus

    private val over = TvOver()
    private val places = TvPlaces()
    private var chosen = ""

    private fun page() {
        rule.setContent {
            Box(Modifier.fillMaxSize().onPreviewKeyEvent { KeysLock.check(it.nativeKeyEvent) }) {
                TvFront(over.open == null) {
                    TvPress(places, "tile", { chosen = "pressed" }, menu = over.beside { listOf(TvMenuRow("a") { chosen = "a" }, TvMenuRow("b") { chosen = "b" }) }) { Box(Modifier.size(100.dp)) }
                    TvHolds(places, "tile")
                }
                TvOverLayer(over)
            }
        }
        rule.waitForIdle()
    }

    private fun press(key: Key) { rule.onRoot().performKeyInput { pressKey(key) }; rule.waitForIdle() }

    @Test fun holdingOpensTheMenuAndPressesNothing() {
        page()
        rule.onRoot().performKeyInput { keyDown(Key.DirectionCenter); advanceEventTime(1_500); keyUp(Key.DirectionCenter) }
        rule.waitForIdle()
        assertTrue(over.open != null)
        assertEquals("neither the tile nor the first row", "", chosen)
        press(Key.DirectionDown)
        press(Key.DirectionCenter)
        assertEquals("b", chosen)
        assertNull(over.open)
        assertEquals("tile", places.at)
    }

    @Test fun theMenuKeyOpensItToo() {
        page()
        press(Key.Menu)
        assertTrue(over.open != null)
        press(Key.DirectionCenter)
        assertEquals("a", chosen)
    }

    @Test fun backGoesOneLevelAtATime() {
        var level by mutableStateOf(0)
        rule.setContent {
            TvFront(over.open == null) { TvPress(places, "more", { }) { Box(Modifier.size(100.dp)) }; TvHolds(places, "more") }
            TvOverLayer(over)
        }
        rule.runOnIdle {
            level = 1
            over.show(TvPanel(TvPlace.Middle, 600.dp, back = { (level == 1).also { level = 0 } }) { own -> TvMenuList(own, null, listOf(TvMenuRow("level $level") { })) { } })
        }
        rule.waitForIdle()
        rule.runOnIdle { over.back() }
        rule.waitForIdle()
        assertTrue("the first level is still open", over.open != null)
        assertEquals(0, level)
        rule.runOnIdle { over.back() }
        rule.waitForIdle()
        assertNull(over.open)
        assertEquals("more", places.at)
    }

    @Test fun theKeysTypeAndHoldingDeleteClears() {
        var words by mutableStateOf("")
        rule.setContent {
            val start = remember { TvKeys.start("en") }
            Box(Modifier.fillMaxSize().onPreviewKeyEvent { KeysLock.check(it.nativeKeyEvent) }) {
                TvKeyboard(places, words, "") { edit -> words = edit(words) }
                TvHolds(places, start)
            }
        }
        rule.waitForIdle()
        press(Key.DirectionCenter)
        press(Key.DirectionRight)
        press(Key.DirectionCenter)
        assertEquals("Ab", words)
        rule.runOnIdle { places.ask(TvKeyPlace(TvKeyKind.Delete.name)) }
        press(Key.DirectionCenter)
        assertEquals("A", words)
        rule.onRoot().performKeyInput { keyDown(Key.DirectionCenter); advanceEventTime(1_500); keyUp(Key.DirectionCenter) }
        rule.waitForIdle()
        assertEquals("", words)
    }
}
