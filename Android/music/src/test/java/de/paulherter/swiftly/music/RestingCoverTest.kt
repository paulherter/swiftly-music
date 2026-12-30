package de.paulherter.swiftly.music

import android.app.Application
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshots.Snapshot
import androidx.compose.ui.test.junit4.createComposeRule
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/** The tablet's big cover while the music rests: a pane that opens lets it glide to its full size, never jump. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34], application = Application::class)
class RestingCoverTest {
    @get:Rule val rule = createComposeRule()

    @Test fun aPaneOpenedWhilePausedLetsTheCoverGlide() {
        var alone by mutableStateOf(true)
        val paused = mutableFloatStateOf(0f)
        lateinit var scale: () -> Float
        rule.setContent { scale = rememberRestScale(paused, alone) }
        rule.waitForIdle()
        assertEquals(0.8f, scale(), 0.001f)
        rule.mainClock.autoAdvance = false
        // With the clock held nobody else tells the composition about the write.
        rule.runOnUiThread { alone = false; Snapshot.sendApplyNotifications() }
        val way = mutableListOf(scale())
        repeat(120) { rule.mainClock.advanceTimeByFrame(); way += scale() }
        val step = way.zipWithNext { a, b -> b - a }
        assertTrue("on its way: $way", way.count { it > 0.801f && it < 0.999f } >= 4)
        assertTrue("no jump: $way", step.all { it in -0.001f..0.08f })
        rule.mainClock.autoAdvance = true
        rule.waitForIdle()
        assertEquals(1f, scale(), 0.001f)
    }
}
