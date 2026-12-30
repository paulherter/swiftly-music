package de.paulherter.swiftly.music

import android.app.Application
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.GridItemSpan
import androidx.compose.foundation.lazy.grid.LazyGridState
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.text.BasicText
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/** The sentence about an outage comes in above the first row: at the top it is seen, further down nothing moves. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34], application = Application::class, qualifiers = "w411dp-h891dp-xhdpi")
class OutageInSightTest {
    @get:Rule val rule = createComposeRule()

    private var outage by mutableStateOf<String?>(null)
    private val list = LazyListState()

    private fun page() = rule.setContent {
        // Like the pages: the composition reads the value once and the list gets that value.
        val now = outage
        OutageInSight(list, now)
        LazyColumn(state = list) {
            now?.let { item("outage") { BasicText(it, Modifier.height(40.dp)) } }
            items(40, key = { "row$it" }) { BasicText("Reihe $it", Modifier.height(100.dp)) }
        }
    }

    /** The genre's grid keeps the same rule. */
    @Test fun atTheTopOfAGridItIsSeen() {
        val grid = LazyGridState()
        rule.setContent {
            val now = outage
            OutageInSight(grid, now)
            LazyVerticalGrid(GridCells.Fixed(2), state = grid) {
                now?.let { item("outage", { GridItemSpan(maxLineSpan) }) { BasicText(it, Modifier.height(40.dp)) } }
                items(40, key = { "tile$it" }) { BasicText("Kachel $it", Modifier.height(100.dp)) }
            }
        }
        rule.runOnIdle { outage = "Kein Server" }
        assertEquals("outage", rule.runOnIdle { grid.layoutInfo.visibleItemsInfo.first { it.offset.y + it.size.height > 0 }.key })
    }

    private fun first(): Any = rule.runOnIdle { list.layoutInfo.visibleItemsInfo.first { it.offset + it.size > 0 }.key }

    @Test fun atTheTopItIsSeen() {
        page()
        rule.runOnIdle { outage = "Kein Server" }
        assertEquals("outage", first())
        rule.runOnIdle { outage = null }
        assertEquals("row0", first())
    }

    @Test fun furtherDownNothingMoves() {
        page()
        rule.runOnIdle { runBlocking { list.scrollToItem(7) } }
        assertEquals("row7", first())
        rule.runOnIdle { outage = "Kein Server" }
        assertEquals("row7", first())
    }
}
