package de.paulherter.swiftly.music.audio

import de.paulherter.swiftly.music.audio.FocusRules.Act
import de.paulherter.swiftly.music.audio.FocusRules.Change
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class FocusRulesTest {
    private val rules = FocusRules().apply { granted() }

    @Test fun aCallInterruptsAndTheMusicComesBack() {
        assertEquals(Act.INTERRUPT, rules.change(Change.LOSS_SHORT, playing = true))
        assertFalse("play during the call asks again", rules.held)
        assertEquals(Act.RESUME, rules.change(Change.GAIN, playing = false))
        assertNull(rules.change(Change.GAIN, playing = true))
    }

    @Test fun aPausedPlayerStaysPausedAfterACall() {
        assertNull(rules.change(Change.LOSS_SHORT, playing = false))
        assertNull(rules.change(Change.GAIN, playing = false))
    }

    @Test fun whoPausesDuringTheCallKeepsThePause() {
        rules.change(Change.LOSS_SHORT, playing = true)
        assertTrue(rules.interrupted)
        rules.userChose()
        assertFalse(rules.interrupted)
        assertNull(rules.change(Change.GAIN, playing = false))
    }

    @Test fun anotherPlayerEndsIt() {
        assertEquals(Act.PAUSE, rules.change(Change.LOSS, playing = true))
        assertFalse(rules.held)
        assertNull(rules.change(Change.GAIN, playing = false))
        assertNull(FocusRules().change(Change.DUCK, playing = true))
    }
}
