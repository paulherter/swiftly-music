package de.paulherter.swiftly.music.tv

import android.app.Application
import android.graphics.Bitmap
import android.os.Looper
import android.os.SystemClock
import android.view.KeyEvent
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asImageBitmap
import de.paulherter.swiftly.music.core.LyricsState
import java.time.Duration
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.cancel
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config

/** The rules of the TV pages that need no screen. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34], application = Application::class)
class TvRulesTest {
    private val scope = CoroutineScope(Dispatchers.Main)
    @After fun end() = scope.cancel()

    private class Song : SeekSong {
        override var length = 200.0
        override var position = 100.0
        override var playing = true
        val jumps = mutableListOf<Double>()
        var toggles = 0
        override fun seek(to: Double) { jumps += to; position = to }
        override fun toggle() { toggles++; playing = !playing }
    }
    private val song = Song()
    private val seek = TvSeek(scope, song)
    private fun pass(ms: Long) = shadowOf(Looper.getMainLooper()).idleFor(Duration.ofMillis(ms))
    private fun tap(way: Int) { seek.press(way); pass(40); seek.release(way); pass(40) }

    @Test fun onePressJumpsAtOnce() {
        pass(1000); tap(1)
        assertEquals(listOf(130.0), song.jumps)
        assertNull(seek.marker)
        assertEquals(130.0, seek.landed)
        pass(1000); tap(-1)
        assertEquals(listOf(130.0, 120.0), song.jumps)
    }

    @Test fun fastPressesCollectAndJumpOnce() {
        pass(1000); tap(1); tap(1); tap(-1)
        assertEquals("the first one jumps, the others wait", listOf(130.0), song.jumps)
        assertEquals(150.0, seek.marker)
        pass(400)
        assertEquals(listOf(130.0, 150.0), song.jumps)
        assertNull(seek.marker)
    }

    @Test fun holdingRunsAMarkerWhileTheSongWaits() {
        pass(1000); seek.press(1); pass(450)
        assertTrue(song.playing)
        pass(1050)
        assertFalse("the song waits", song.playing)
        assertTrue("about ten seconds in one", seek.marker!! in 109.0..113.0)
        seek.release(1)
        assertEquals(1, song.jumps.size)
        assertNull(seek.marker)
        assertTrue("it goes on", song.playing)
        pass(2000)
        assertEquals(1, song.jumps.size)
    }

    @Test fun backDropsTheMarker() {
        pass(1000); seek.press(-1); pass(1500)
        seek.discard()
        assertNull(seek.marker)
        assertEquals(emptyList<Double>(), song.jumps)
        assertTrue(song.playing)
        seek.release(-1); pass(1000)
        assertEquals("the key's release is no step", emptyList<Double>(), song.jumps)
    }

    @Test fun afterOkTheHeldKeyIsOver() {
        pass(1000); seek.press(1); pass(1500); seek.click()
        assertEquals(1, song.jumps.size)
        seek.press(1, again = true); seek.release(1); pass(1000)
        assertEquals("its release is no step", 1, song.jumps.size)
        tap(1)
        assertEquals("the next press counts", 2, song.jumps.size)
    }

    @Test fun okConfirmsAMarkerElsePauses() {
        pass(1000); seek.click()
        assertFalse(song.playing)
        tap(1); tap(1); seek.click()
        assertEquals(listOf(130.0, 160.0), song.jumps)
        assertFalse("it was paused and stays so", song.playing)
    }

    @Test fun holdingGetsFaster() = assertEquals(listOf(10, 10, 30, 90), listOf(0L, 1_999L, 2_000L, 4_000L).map(TvSeek::holdSpeed))

    @Test fun neverOutOfTheSong() {
        pass(1000); song.position = 190.0; tap(1)
        pass(1000); song.position = 5.0; seek.arrived(); tap(-1)
        assertEquals(listOf(200.0, 0.0), song.jumps)
    }

    @Test fun lyricsOnTheirWayChangeNothing() {
        assertEquals(TvWords.None, wordsAfter(TvWords.None, LyricsState.LOADING))
        assertEquals(TvWords.Some, wordsAfter(TvWords.None, LyricsState.PLAIN))
        assertEquals(TvWords.Failed, wordsAfter(TvWords.Some, LyricsState.FAILED))
    }

    @Test fun backClosesOneThingAtATimeInThePlayer() {
        assertEquals("the marker first", TvBackStep.Marker, backStep(marker = true, beside = true, resting = false, spoken = false))
        assertEquals("then lyrics or queue", TvBackStep.Beside, backStep(marker = false, beside = true, resting = false, spoken = false))
        assertEquals("also at rest", TvBackStep.Beside, backStep(marker = false, beside = true, resting = true, spoken = false))
        assertEquals("then the buttons", TvBackStep.Hide, backStep(marker = false, beside = false, resting = false, spoken = false))
        assertEquals("then the player", TvBackStep.Leave, backStep(marker = false, beside = false, resting = true, spoken = false))
        assertEquals("with TalkBack the buttons never go", TvBackStep.Leave, backStep(marker = false, beside = false, resting = false, spoken = true))
    }

    @Test fun onlyALongListFadesAtTheBottom() {
        assertFalse(TvListFade(TvSpec.songTop, TvSpec.songPitch, 8).runsOn)
        val long = TvListFade(TvSpec.songTop, TvSpec.songPitch, 9)
        assertTrue(long.runsOn)
        assertEquals("the last two whole rows and what is under them", 272f, long.bottom.value, 0.01f)
        assertEquals(0f, discRoom(0), 0f)
        assertEquals("the first heading stands above the first row", 32f, discRoom(1), 0.01f)
    }

    @Test fun aListMovesAsLittleAsItCan() {
        assertEquals(0f, nudge(100f, 252f, 1920f, 80f, 80f), 0f)
        assertEquals(-60f, nudge(20f, 252f, 1920f, 80f, 80f), 0f)
        assertEquals(172f, nudge(1760f, 252f, 1920f, 80f, 80f), 0f)
        assertEquals("a row of Start stands at its place", 475f, pinned(566f, 91f), 0f)
    }

    private fun picture() = Bitmap.createBitmap(1, 1, Bitmap.Config.ARGB_8888).asImageBitmap()

    @Test fun theGroundPassesOverOnlyToAnotherPicture() {
        val stage = TvStage()
        val one = picture()
        stage.show(TvLook.Start(Color.Red, one))
        stage.show(TvLook.Start(Color.Blue, one))
        assertEquals("another tone changes in place", 1, stage.scenes.size)
        stage.show(TvLook.Cover(picture()))
        assertEquals("the old picture stays under the new one", 2, stage.scenes.size)
        stage.stands(stage.scenes.last())
        assertEquals(1, stage.scenes.size)
    }

    private fun key(action: Int, repeat: Int = 0) = KeyEvent(0, SystemClock.uptimeMillis(), action, KeyEvent.KEYCODE_DPAD_CENTER, repeat)

    @Test fun afterALongPressTheRestOfItIsNobodys() {
        assertFalse(KeysLock.check(key(KeyEvent.ACTION_DOWN)))
        assertFalse(KeysLock.check(key(KeyEvent.ACTION_DOWN, 1)))
        KeysLock.afterLongPress()
        assertTrue(KeysLock.check(key(KeyEvent.ACTION_DOWN, 2)))
        assertTrue(KeysLock.check(key(KeyEvent.ACTION_UP)))
        assertFalse("the next press counts again", KeysLock.check(key(KeyEvent.ACTION_DOWN)))
        assertFalse(KeysLock.check(key(KeyEvent.ACTION_UP)))
    }

    @Test fun aShelfRestsWithAHeadingAtItsTop() {
        val window = (TvSpec.screenHeight - TvSpec.artistShelfTop).value
        val songs = (TvSpec.topSongsTitle + TvSpec.artistSongPitch * TvSpec.topSongs + TvSpec.topSongsAfter).value
        val rail = TvSpec.railBlock.value
        val heights = listOf(songs, rail, rail, rail)
        val places = shelfPlaces(heights, window, 16f)
        assertEquals("the last two rows share a place, both are on the screen", listOf(0f, 500f, 958f, 958f), places)
        assertEquals("four points are missing below for it", 4f, shelfAir(heights, places, window), 0f)
        assertEquals("only rows of tiles", listOf(0f, 458f, 458f), shelfPlaces(listOf(rail, rail, rail), window, 16f))
        assertEquals("the last block goes no further than it needs", listOf(0f, 180f), shelfPlaces(listOf(600f, 500f), window, 16f))
        assertEquals("all of it is on the screen", listOf(0f, 0f), shelfPlaces(listOf(rail, 400f), window, 16f))
        assertEquals("nothing there", emptyList<Float>(), shelfPlaces(emptyList(), window, 16f))
    }

    @Test fun aMenuStandsNextToItsThingAndOnTheScreen() {
        assertEquals("right of a tile", 80 + 252 + 14, besideX(80, 332, 560, 1920, 80, 14))
        assertEquals("left where the right is full", 1588 - 14 - 560, besideX(1588, 1840, 560, 1920, 80, 14))
        assertEquals("over the end of a row as wide as the page", 1840 - 560, besideX(80, 1840, 560, 1920, 80, 14))
    }

    @Test fun theLibraryCountsItsTiles() {
        assertEquals(5, libraryCount(4u, heart = true))
        assertEquals(4, libraryCount(4u, heart = false))
        assertNull("not known yet", libraryCount(null, heart = true))
        assertNull(libraryCount(0u, heart = false))
    }

    @Test fun longNumbersGetMoreRoom() {
        assertEquals(TvSpec.songNumber, numberWidth(999))
        assertEquals(TvSpec.coverRowNumberWide, numberWidth(1000))
    }
}
