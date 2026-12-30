package de.paulherter.swiftly.music

import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class TimeAwayTest {
    @Test fun aShortLookElsewhereAsksNothing() {
        val away = TimeAway()
        assertFalse("the first start", away.stale(5_000))
        away.left(10_000)
        assertFalse(away.stale(39_999))
    }

    @Test fun halfAMinuteAwayReadsAgainOnce() {
        val away = TimeAway()
        away.left(10_000)
        assertTrue(away.stale(40_000))
        assertFalse("counted once", away.stale(90_000))
    }
}
