package de.paulherter.swiftly.music

import org.junit.Assert.assertEquals
import org.junit.Test

/** What the core hears of the speakers in the network. */
class SonosSpeakersTest {
    private val asked = mutableListOf<String>()
    private val told = mutableListOf<String>()
    private val speakers = SonosSpeakers({ asked += it }, { host, name -> told += "+$host $name" }, { told += "-$it" })

    @Test fun oneQuestionAtATime() {
        speakers.seen("Kitchen")
        speakers.seen("Bath")
        speakers.seen("Bath")
        assertEquals(listOf("Kitchen"), asked)
        speakers.answered("Kitchen", "10.0.0.2")
        speakers.answered("Bath", null)
        assertEquals(listOf("Kitchen", "Bath"), asked)
        assertEquals(listOf("+10.0.0.2 Kitchen"), told)
        speakers.seen("Kitchen")
        speakers.seen("Bath")
        assertEquals("only the one without an address is asked about again", listOf("Kitchen", "Bath", "Bath"), asked)
    }

    @Test fun whoLeavesIsForgottenUnderItsAddress() {
        speakers.seen("Kitchen")
        speakers.answered("Kitchen", "10.0.0.2")
        speakers.gone("Kitchen")
        speakers.gone("Kitchen")
        assertEquals(listOf("+10.0.0.2 Kitchen", "-10.0.0.2"), told)
    }

    @Test fun whoLeavesWhileAskedIsNeverReported() {
        speakers.seen("Kitchen")
        speakers.gone("Kitchen")
        speakers.answered("Kitchen", "10.0.0.2")
        assertEquals(emptyList<String>(), told)
        speakers.seen("Kitchen")
        speakers.gone("Kitchen")
        speakers.seen("Kitchen")
        speakers.answered("Kitchen", "10.0.0.2")
        assertEquals("gone and back", listOf("+10.0.0.2 Kitchen"), told)
    }

    @Test fun theEndTakesAllBack() {
        speakers.seen("Kitchen")
        speakers.answered("Kitchen", "10.0.0.2")
        speakers.seen("Bath")
        speakers.end()
        speakers.answered("Bath", "10.0.0.3")
        assertEquals(listOf("+10.0.0.2 Kitchen", "-10.0.0.2"), told)
    }
}
