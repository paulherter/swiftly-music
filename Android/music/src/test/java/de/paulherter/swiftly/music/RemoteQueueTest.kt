package de.paulherter.swiftly.music

import de.paulherter.swiftly.music.core.DeviceKind
import de.paulherter.swiftly.music.core.PositionAnchor
import de.paulherter.swiftly.music.core.RemotePart
import de.paulherter.swiftly.music.core.RemotePhase
import de.paulherter.swiftly.music.core.Repeat
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** The queue pane while another device plays. */
class RemoteQueueTest {
    @Test fun itsShuffleAndRepeatShowButNoSongs() {
        val remote = RemotePart(session = "a", device = "Desk", kind = DeviceKind.COMPUTER, phase = RemotePhase.PLAYING, song = null, anchor = PositionAnchor(0.0, 1.0, 0.0),
                                queue = emptyList(), current = 3u, repeat = Repeat.ONE, shuffle = true, volume = null)
        val queue = queueElsewhere(remote)
        assertEquals(Repeat.ONE, queue.repeat)
        assertTrue(queue.shuffle)
        assertTrue(queue.rows.isEmpty())
        assertNull(queue.current)
        assertNull("nothing of this device can be put back there", queue.undoTitle)
    }
}
