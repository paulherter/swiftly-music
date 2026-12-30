package de.paulherter.swiftly.music

import android.app.Application
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithText
import de.paulherter.swiftly.design.parts.SwiftlySheet
import de.paulherter.swiftly.music.core.SleepChoice
import de.paulherter.swiftly.music.core.SleepOption
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import java.io.File

/**
 * A sheet scrolls its content itself. A second vertical scroller in there is measured without an upper limit and throws ("Vertically
 * scrollable component was measured with an infinity maximum height"): "Abspielen auf" and the sleep timer closed the app (26.12.).
 */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34], application = Application::class, qualifiers = "w411dp-h891dp-xhdpi")
class SheetContentTest {
    @get:Rule val rule = createComposeRule()

    @Test fun abspielenAufStandsInItsSheet() {
        val rows = listOf(DeviceEntry("own", "Dieses Telefon", "iphone", chosen = true, run = null), DeviceEntry("other", "Wohnzimmer", "hifispeaker") {})
        rule.setContent { SwiftlySheet(true, {}) { DeviceEntries(DeviceRows(rows, searching = false, note = null, retry = null)) {} } }
        rule.onNodeWithText("Wohnzimmer", useUnmergedTree = true).assertIsDisplayed()
    }

    @Test fun theSleepTimerStandsInItsSheet() {
        rule.setContent { SwiftlySheet(true, {}) { SleepEntries(listOf(SleepOption(SleepChoice.Off, "Ausgeschaltet", true)), null) {} } }
        rule.onNodeWithText("Ausgeschaltet", useUnmergedTree = true).assertIsDisplayed()
    }

    /** Whoever fills a sheet has no scroller of its own in that file; pages that scroll stand in others. */
    @Test fun noFileThatFillsASheetScrolls() {
        val scroller = Regex("""\bverticalScroll\(|\bLazyColumn\(|\bLazyVerticalGrid\(""")
        val fills = File("src/main/java").walkTopDown().filter { it.extension == "kt" }.associate { it.name to it.readText() }.filterValues { "SwiftlySheet(" in it }
        assertTrue("PlayerSheets.kt" in fills)
        val found = fills.flatMap { (name, text) -> text.lines().withIndex().filter { scroller.containsMatchIn(it.value) }.map { "$name:${it.index + 1}" } }
        assertEquals(emptyList<String>(), found)
    }
}
