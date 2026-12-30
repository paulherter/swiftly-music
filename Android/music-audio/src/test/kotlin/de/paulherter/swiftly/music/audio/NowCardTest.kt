package de.paulherter.swiftly.music.audio

import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class NowCardTest {
    private val here = NowCard("1", "Song", null, null, 200.0, 0.0, playing = true)

    @Test fun theProcessorStaysAwakeForWhatThisAppPlaysOrLeads() {
        assertTrue(here.awake)
        assertFalse(here.copy(playing = false).awake)
        assertFalse("another player looks after itself", here.copy(elsewhere = true).awake)
        val speaker = here.copy(elsewhere = true, led = true)
        assertTrue(speaker.awake)
        assertFalse("no sound here, so no focus either", speaker.sounds)
        assertFalse(speaker.copy(playing = false).awake)
    }
}
