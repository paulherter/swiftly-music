package de.paulherter.swiftly.music.audio

/**
 * What was written to the track and not heard yet. A track that dies (the audio server restarted, the output was taken away)
 * or that is released during a long pause takes its buffer with it; the next one is filled from here.
 */
class Replay(private val frameBytes: Int) {
    private class Part(val start: Long, val data: ByteArray, val from: Int, val size: Int)
    private val parts = ArrayDeque<Part>()

    fun clear() = parts.clear()

    /** `size` bytes of `data` (whole frames, not changed afterwards) were written as frame `start` and on. */
    fun wrote(start: Long, data: ByteArray, from: Int, size: Int) { if (size > 0) parts.addLast(Part(start, data, from, size)) }

    fun heard(frame: Long) {
        while (parts.firstOrNull()?.let { it.start + it.size / frameBytes <= frame } == true) parts.removeFirst()
    }

    /** Everything from `frame` on. */
    fun rest(frame: Long): ByteArray {
        heard(frame)
        val first = parts.firstOrNull() ?: return ByteArray(0)
        val skip = ((frame - first.start).coerceAtLeast(0) * frameBytes).toInt()
        val out = ByteArray(parts.sumOf { it.size } - skip)
        var at = 0
        for (p in parts) {
            val lead = if (p === first) skip else 0
            p.data.copyInto(out, at, p.from + lead, p.from + p.size)
            at += p.size - lead
        }
        return out
    }
}
