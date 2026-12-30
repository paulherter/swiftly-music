package de.paulherter.swiftly.music

import android.app.Application
import androidx.compose.runtime.Composable
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsNode
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.junit4.createComposeRule
import de.paulherter.swiftly.music.core.DownloadState
import de.paulherter.swiftly.shared.Theme
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/** What TalkBack stops at and says, in its order. The texts are the German keys: no language is loaded here. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34], application = Application::class, qualifiers = "w411dp-h891dp-xhdpi")
class SpokenTest {
    @get:Rule val rule = createComposeRule()
    private val deeds = SongDeeds({}, {}, {}, {}, {}, {})
    @After fun phone() { Theme.windowWide.value = false }

    @Composable
    private fun Song(playing: Boolean = false, favourite: Boolean = false, download: DownloadState = DownloadState.NotLoaded) =
        SongLine("Static 1", "Finn Aster", null, playing, favourite, download, "0:40", { emptyList() }, deeds, number = SongNumber(3, WideSong.numberColumn(9))) {}

    private fun stops(): List<SemanticsNode> = rule.onAllNodes(SemanticsMatcher.keyIsDefined(SemanticsActions.OnClick)).fetchSemanticsNodes()
    private val SemanticsNode.says get() = config.getOrNull(SemanticsProperties.ContentDescription)?.joinToString().orEmpty()

    @Test fun aSongIsOneSentenceThenItsMenu() {
        rule.setContent { Song(favourite = true, download = DownloadState.Loaded) }
        assertEquals(listOf("Static 1, Finn Aster, In Lieblingssongs, Geladen, 0:40", "Mehr"), stops().map { it.says })
    }

    @Test fun theTabletSaysTheSame() {
        Theme.windowWide.value = true
        rule.setContent { Song(favourite = true) }
        assertEquals(listOf("Static 1, Finn Aster, In Lieblingssongs, 0:40", "Mehr"), stops().map { it.says })
    }

    @Test fun theSongThatPlaysIsTheSelectedOne() {
        rule.setContent { Song(playing = true) }
        assertEquals(listOf(true, null), stops().map { it.config.getOrNull(SemanticsProperties.Selected) })
    }

    @Test fun headingsAreHeadings() {
        rule.setContent { RailTitle("Oft gehört", all = {}) }
        assertEquals(1, rule.onAllNodes(SemanticsMatcher.keyIsDefined(SemanticsProperties.Heading)).fetchSemanticsNodes().size)
    }
}
