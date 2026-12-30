package de.paulherter.swiftly.music

import android.app.Application
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.test.junit4.createComposeRule
import de.paulherter.swiftly.shared.Theme
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/** A page knows from its first frame on whether it stands in a wide window. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34], application = Application::class)
class WidthTest {
    @get:Rule val rule = createComposeRule()
    @After fun phone() { Theme.windowWide.value = false }

    @Test fun aPageNeverStartsWithTheOtherWidth() {
        var wide by mutableStateOf(true)
        val seen = mutableListOf<Pair<Boolean, Boolean>>()
        rule.setContent { tellWidth(wide); seen += wide to Theme.windowWide.value }
        rule.waitForIdle()
        rule.runOnIdle { wide = false }
        rule.waitForIdle()
        assertEquals(setOf(true to true, false to false), seen.toSet())
    }
}
