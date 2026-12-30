package de.paulherter.swiftly.music.audio

/**
 * How many frames of a track have been heard. The playback head counts what the mixer has taken; a timestamp says when a
 * frame really left the device (Bluetooth adds a lot in between) and is carried on with the clock until the next one.
 * Both counters are 32 bits wide and wrap after a day at 48 kHz.
 */
class PlayedClock(private val rate: Int) {
    private var head = 0L
    private var stampFrames = -1L
    private var stampNanos = 0L

    /** A new count begins (`flush`). */
    fun reset() { head = 0; stampFrames = -1 }

    /** The timestamp no longer tells the time (paused, resumed). */
    fun forgetStamp() { stampFrames = -1 }

    val hasStamp: Boolean get() = stampFrames >= 0

    fun onHead(raw: Int) {
        val next = widen(raw, head)
        if (next > head) head = next
    }

    /** `frames` were heard at `nanos` (System.nanoTime). */
    fun onStamp(frames: Long, nanos: Long) {
        val wide = widen(frames.toInt(), head)
        // A stamp from before the flush lies ahead of the head.
        if (wide in 0..head) { stampFrames = wide; stampNanos = nanos }
    }

    /** Frames heard at `nanos`, never more than the mixer has taken. */
    fun heard(nanos: Long): Long {
        if (stampFrames < 0) return head
        val since = (nanos - stampNanos).coerceAtLeast(0)
        return (stampFrames + since * rate / 1_000_000_000L).coerceAtMost(head)
    }

    /** The count nearest to `near` whose low 32 bits are `raw`. */
    private fun widen(raw: Int, near: Long): Long = near + (raw - near.toInt())
}
