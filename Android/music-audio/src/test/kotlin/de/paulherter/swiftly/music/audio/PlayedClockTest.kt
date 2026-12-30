package de.paulherter.swiftly.music.audio

import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Test

class PlayedClockTest {
    @Test fun theHeadCountsUntilAStampTellsWhatWasHeard() {
        val c = PlayedClock(48_000)
        c.onHead(4_800)
        assertEquals(4_800L, c.heard(0))
        c.onStamp(2_400, 1_000_000_000)
        assertEquals(2_400L, c.heard(1_000_000_000))
        c.onHead(9_600)
        assertEquals(2_880L, c.heard(1_010_000_000))
        assertEquals("never more than the mixer took", 9_600L, c.heard(9_000_000_000))
    }

    @Test fun aStampFromBeforeTheFlushIsIgnored() {
        val c = PlayedClock(48_000)
        c.onHead(100)
        c.onStamp(900_000, 0)
        assertFalse(c.hasStamp)
    }

    @Test fun theCounterMayWrap() {
        val c = PlayedClock(48_000)
        c.onHead(Int.MAX_VALUE - 10)
        c.onHead(Int.MIN_VALUE + 10)
        assertEquals(Int.MAX_VALUE.toLong() + 11, c.heard(0))
        c.onHead(-5); c.onHead(20)
        assertEquals((1L shl 32) + 20, c.heard(0))
        c.onStamp(((1L shl 32) + 15).toInt().toLong(), 0)
        assertEquals((1L shl 32) + 15, c.heard(0))
    }

    @Test fun replayGivesWhatWasNotHeard() {
        val r = Replay(2)
        r.wrote(0, byteArrayOf(0, 0, 1, 1, 2, 2), 0, 6)
        r.wrote(3, byteArrayOf(9, 9, 3, 3, 4, 4), 2, 4)
        assertArrayEquals(byteArrayOf(2, 2, 3, 3, 4, 4), r.rest(2))
        assertArrayEquals(byteArrayOf(4, 4), r.rest(4))
        assertArrayEquals(ByteArray(0), r.rest(5))
    }
}
