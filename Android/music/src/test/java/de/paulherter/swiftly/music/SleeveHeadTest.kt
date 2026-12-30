package de.paulherter.swiftly.music

import android.app.Application
import android.graphics.Bitmap
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asAndroidBitmap
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.test.captureToImage
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.unit.dp
import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** The head of a content page, drawn on the JVM: the pictures lie in `build/outputs/heads`, the shadow under the cover is measured. */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [34], application = Application::class, qualifiers = "w412dp-h700dp-port-night-420dpi")
class SleeveHeadTest {
    @get:Rule val rule = createComposeRule()
    private val scale = 2.625f

    private fun shot(name: String, content: @Composable () -> Unit): Bitmap {
        rule.setContent { Box(Modifier.fillMaxSize().background(Ground).testTag("scene").padding(top = Top.dp), Alignment.TopCenter) { content() } }
        rule.waitForIdle()
        val picture = rule.onNodeWithTag("scene").captureToImage().asAndroidBitmap()
        File("build/outputs/heads").apply { mkdirs() }.resolve("$name.png").outputStream().use { picture.compress(Bitmap.CompressFormat.PNG, 100, it) }
        return picture
    }

    /** How bright the ground is [below] dp under the cover, in its middle. */
    private fun Bitmap.under(below: Float): Int = android.graphics.Color.green(getPixel(width / 2, ((Top + Sleeve.cover.value + below) * scale).toInt()))

    @Test fun aPlaylistWithItsLineOver() {
        val picture = shot("playlist") {
            SleeveHead("Sonntagmorgen", null, "24 Songs · 24 Min.", { PageActions("Abspielen", {}, listOf(shuffleField("Zufall") {}, heartField(true) {}, moreField {})) },
                       over = "Dein Mix") { Box(it.background(Color(0xFFD9763A))) }
        }
        assertTrue("a shadow lies under the cover", picture.under(6f) < GREY - 25)
        assertEquals("far from it the ground is untouched", GREY, android.graphics.Color.green(picture.getPixel(4, 4)))
    }

    @Test fun anArtistIsRound() {
        val picture = shot("artist") {
            SleeveHead("Alba Marin", null, "4 Alben · 31 Songs", { PageActions("Abspielen", {}, listOf(shuffleField("Zufall") {}, heartField(false) {})) }, round = true) {
                Box(it.background(Color(0xFF3A76D9)))
            }
        }
        val corner = picture.getPixel(((412 - Sleeve.cover.value) / 2 * scale).toInt() + 4, (Top * scale).toInt() + 4)
        assertTrue("no picture in the corner of the round one", android.graphics.Color.blue(corner) <= GREY)
    }

    private companion object {
        const val GREY = 0x80
        const val Top = 40
        val Ground = Color(0xFF808080)
    }
}
