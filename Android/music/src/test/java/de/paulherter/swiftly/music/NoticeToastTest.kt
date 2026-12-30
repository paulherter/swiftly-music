package de.paulherter.swiftly.music

import android.app.Application
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import de.paulherter.swiftly.design.parts.SwiftlyToastAction
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** The way back in a notice: whoever taps it while it is just fading out still gets the song back. */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [34], application = Application::class, qualifiers = "w411dp-h891dp-xhdpi")
class NoticeToastTest {
    @get:Rule val rule = createComposeRule()

    @Test fun theButtonWorksUntilTheNoticeIsGone() {
        var text by mutableStateOf<String?>("2 Songs entfernt")
        var back = 0
        rule.setContent { NoticeToast(text, if (text == null) null else SwiftlyToastAction("Rückgängig") { back++ }) { text = null } }
        rule.onNodeWithText("Rückgängig").assertIsDisplayed()
        rule.mainClock.autoAdvance = false
        rule.runOnIdle { text = null }
        rule.mainClock.advanceTimeByFrame()
        rule.mainClock.advanceTimeByFrame()
        rule.onNodeWithText("Rückgängig").performClick()
        assertEquals(1, back)
        rule.mainClock.autoAdvance = true
        rule.waitForIdle()
        rule.onNodeWithText("Rückgängig").assertDoesNotExist()
    }

    @Test fun aLongTitleKeepsTheWordAtItsEnd() {
        val long = "„1. Satz: Ein sehr langer Liedtitel über das Meer, den Wind und die Heimkehr im Herbst und im Winter“ entfernt"
        rule.setContent { NoticeToast(long, SwiftlyToastAction("Rückgängig") {}) {} }
        rule.onNodeWithText("Rückgängig").assertIsDisplayed()
        val shown = rule.onNodeWithContentDescription(long).fetchSemanticsNode().config[SemanticsProperties.Text].single().text
        assertTrue(shown, shown.startsWith("„1. Satz") && "…" in shown && shown.endsWith("“ entfernt"))
    }
}
