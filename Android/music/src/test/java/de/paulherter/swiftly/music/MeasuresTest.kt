package de.paulherter.swiftly.music

import org.junit.Assert.assertEquals
import org.junit.Test

class MeasuresTest {
    /** The clock's lower edge to the page: 21 as on the iPhone, also under the lowest bar Android has. */
    @Test fun theTitleKeepsItsRoomUnderTheClock() {
        assertEquals(16f, clockRoom(24f))
        assertEquals(12f, clockRoom(32f))
        assertEquals(0f, clockRoom(56f))
        assertEquals(0f, clockRoom(63f))
        for (bar in 24..56) assertEquals("bar $bar", 21f, bar / 2f - 7f + clockRoom(bar.toFloat()), 0f)
    }

    @Test fun threeServicesReachOverTheForm() {
        assertEquals(552f, tilesWidth(1280f))
        // Too narrow for more than the form.
        assertEquals(420f, tilesWidth(460f))
    }
}
