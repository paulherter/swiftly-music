package de.paulherter.swiftly.music

import de.paulherter.swiftly.music.core.FailKind
import de.paulherter.swiftly.music.core.FailReason
import de.paulherter.swiftly.music.core.PlayState
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/** How long a page and the player say that the server is gone. */
class ServerReturnTest {
    @Test fun theServersAnswerTakesTheSentenceBack() {
        val loss = ServerLoss()
        assertFalse(loss.stands("a", false, 0))
        assertTrue(loss.stands("a", true, 3))
        assertTrue("nobody has answered yet", loss.stands("a", true, 3))
        assertFalse(loss.stands("a", true, 4))
        assertFalse("it stays back", loss.stands("a", true, 4))
    }

    @Test fun theNextFailureSaysItAgain() {
        val loss = ServerLoss()
        loss.stands("a", true, 1)
        assertFalse(loss.stands("a", true, 2))
        assertTrue("another song", loss.stands("b", true, 2))
        loss.stands("b", false, 2)
        assertTrue("the same one tried again", loss.stands("b", true, 2))
    }

    @Test fun onlyAMissingServerIsWaitedFor() {
        assertTrue(ServerLoss.stopped(PlayState.Failed(FailReason.Offline)))
        assertTrue(ServerLoss.stopped(PlayState.Failed(FailReason.Engine(FailKind.NETWORK))))
        assertFalse(ServerLoss.stopped(PlayState.Failed(FailReason.Unplayable)))
        assertFalse(ServerLoss.stopped(PlayState.Failed(FailReason.Engine(FailKind.NOT_FOUND))))
        assertFalse(ServerLoss.stopped(PlayState.Paused))
    }

    @Test fun anOutageIsOverWhenThePageStandsOnContent() {
        val memory = OutageMemory()
        assertFalse("there was none", memory.returned(silent = false, loaded = true, online = true))
        assertFalse(memory.returned(silent = true, loaded = false, online = true))
        assertFalse("placeholders", memory.returned(silent = false, loaded = false, online = true))
        assertTrue(memory.returned(silent = false, loaded = true, online = true))
        assertFalse("told once", memory.returned(silent = false, loaded = true, online = true))
        memory.returned(silent = true, loaded = true, online = false)
        assertFalse("only what is on the device", memory.returned(silent = false, loaded = true, online = false))
    }
}
