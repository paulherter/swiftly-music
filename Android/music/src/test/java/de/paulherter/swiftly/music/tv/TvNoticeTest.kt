package de.paulherter.swiftly.music.tv

import android.app.Application
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshots.Snapshot
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.unit.dp
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/** What the core keeps saying stands in nobody's way. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34], application = Application::class, qualifiers = "w1920dp-h1080dp-television-mdpi")
class TvNoticeTest {
    @get:Rule val rule = createComposeRule()

    @Test fun aSentenceIsToldOnceUntilItGoes() {
        val once = ToldOnce()
        once.follow("gone")
        assertEquals("gone", once.due("gone"))
        once.said("gone")
        once.follow("gone")
        assertNull(once.due("gone"))
        assertEquals("other words are new", "damaged", once.due("damaged"))
        once.follow(null)
        assertEquals("the next song says the same", "gone", once.due("gone"))
        assertNull(once.due(null))
    }

    /** The clock stands still in this test: what changes is handed on by hand. */
    private fun change(what: () -> Unit) {
        rule.runOnUiThread { what(); Snapshot.sendApplyNotifications() }
        rule.mainClock.advanceTimeByFrame()
    }

    @Test fun aLaterNoticeComesThrough() {
        val once = ToldOnce()
        var error by mutableStateOf<String?>("does not play")
        var later by mutableStateOf<String?>(null)
        rule.mainClock.autoAdvance = false
        rule.setContent {
            LaunchedEffect(error) { once.follow(error) }
            val (words, seen) = once.due(error)?.let { line -> line to { once.said(line) } } ?: (later to { later = null })
            TvNotice(words, 0.dp, seen = seen)
        }
        rule.mainClock.advanceTimeBy(1_000)
        rule.onNodeWithText("does not play").assertExists()
        rule.mainClock.advanceTimeBy(TvSpec.NOTICE_MS + 1_000)
        rule.onNodeWithText("does not play").assertDoesNotExist()
        change { later = "asked for" }
        rule.mainClock.advanceTimeBy(1_000)
        rule.onNodeWithText("asked for").assertExists()
        rule.mainClock.advanceTimeBy(TvSpec.NOTICE_MS + 1_000)
        rule.onNodeWithText("asked for").assertDoesNotExist()
        change { error = null }
        rule.mainClock.advanceTimeBy(100)
        change { error = "does not play" }
        rule.mainClock.advanceTimeBy(1_000)
        rule.onNodeWithText("does not play").assertExists()
    }
}
