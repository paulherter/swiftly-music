package de.paulherter.swiftly.music

import de.paulherter.swiftly.music.ServiceTurn.Act
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/** When the service that keeps the downloads going starts, ends and stays away. */
class ServiceTurnTest {
    private val turn = ServiceTurn()

    private fun runs() {
        assertEquals(Act.Start, turn.next(loads = true, changed = true))
        turn.started()
        assertTrue(turn.arrived(front = true))
    }

    @Test fun itRunsWhileSomethingLoads() {
        runs()
        assertEquals(Act.Nothing, turn.next(loads = true, changed = false))
        assertEquals(Act.Card, turn.next(loads = true, changed = true))
        assertEquals(Act.Stop, turn.next(loads = false, changed = true))
        assertEquals(Act.Nothing, turn.next(loads = false, changed = false))
        assertEquals("the next download", Act.Start, turn.next(loads = true, changed = true))
    }

    @Test fun aStartOnItsWayIsNeverStopped() {
        turn.next(loads = true, changed = true)
        turn.started()
        assertEquals(Act.Nothing, turn.next(loads = true, changed = true))
        assertEquals(Act.Nothing, turn.next(loads = false, changed = false))
        assertFalse("it ends as soon as it arrives", turn.arrived(front = true))
    }

    @Test fun afterTheDaysTimeItWaitsForTheApp() {
        runs()
        turn.refused()
        repeat(3) { assertEquals(Act.Nothing, turn.next(loads = true, changed = true)) }
        assertEquals(Act.Nothing, turn.next(loads = false, changed = false))
        assertEquals("a new download does not ask again", Act.Nothing, turn.next(loads = true, changed = true))
        turn.allowed()
        runs()
    }

    @Test fun notInTheForegroundItEndsAndWaits() {
        turn.next(loads = true, changed = true)
        turn.started()
        assertFalse(turn.arrived(front = false))
        assertEquals(Act.Nothing, turn.next(loads = true, changed = true))
        turn.allowed()
        assertEquals(Act.Start, turn.next(loads = true, changed = true))
    }
}
