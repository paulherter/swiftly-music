package de.paulherter.swiftly.music.audio

import de.paulherter.swiftly.music.audio.SinkLoop.Command
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** The loop with a scripted engine, a track that plays with the test's clock, and time as a number. */
class SinkLoopTest {
    private class Item(val rate: Int, val value: Float, var frames: Int, val channels: Int = 2)

    private class Engine(vararg items: Item) : PcmSource {
        override var epoch = 1L
        var items = items.toMutableList()
        /** A block of the generation before that comes first. */
        var late: Item? = null
        override fun pull(maxFrames: Int): PcmBlock {
            late?.let {
                late = null
                return PcmBlock(Shaping.toBytes(FloatArray(it.frames * it.channels) { _ -> it.value }), it.frames, it.rate, it.channels, epoch - 1, true)
            }
            while (items.firstOrNull()?.frames == 0) items.removeAt(0)
            val item = items.firstOrNull() ?: return PcmBlock(ByteArray(0), 0, 0, 0, epoch, false)
            val n = minOf(maxFrames, item.frames)
            item.frames -= n
            return PcmBlock(Shaping.toBytes(FloatArray(n * item.channels) { item.value }), n, item.rate, item.channels, epoch, true)
        }
    }

    private inner class FakeTrack(val plan: TrackPlan) : Track {
        private val buffer = ArrayDeque<Float>()
        private val room = plan.rate / 2
        private var played = 0
        private var playing = false
        private var ending = false
        var dead = false
        var gone = false
        override fun write(data: ByteArray, from: Int, size: Int): Int {
            if (dead) return -6
            val frames = minOf(size / plan.frameBytes, room - buffer.size)
            val floats = Shaping.toFloats(data.copyOfRange(from, from + frames * plan.frameBytes))
            for (f in 0 until frames) buffer.addLast(floats[f * plan.channels])
            return frames * plan.frameBytes
        }
        override fun play() { playing = true; ending = false }
        override fun pause() { playing = false }
        override fun flush() { if (!playing || ending) { buffer.clear(); played = 0; playing = false } }
        override fun stop() { ending = true }
        override fun release() { gone = true; playing = false }
        override fun volume(volume: Float) {}
        override fun head() = if (ending) 0 else played
        override fun stamp(): Pair<Long, Long>? = null
        fun run(ms: Int) {
            if (!playing || dead) return
            repeat(minOf(plan.rate * ms / 1000, buffer.size)) { heard += buffer.removeFirst(); played++ }
        }
    }

    private val heard = mutableListOf<Float>()
    private val tracks = mutableListOf<FakeTrack>()
    private val states = mutableListOf<OutputState>()
    private var refuse: (TrackPlan) -> Boolean = { false }
    private var now = 1_000_000_000L
    private val loop = SinkLoop({ plan -> if (refuse(plan)) null else FakeTrack(plan).also { tracks += it } }) { states += it }

    private fun send(command: Command) = loop.handle(command, now)
    private fun start(engine: Engine) { send(Command.Start(engine)); send(Command.Playing(true)) }
    private fun run(ms: Int) = repeat(ms / 10) { loop.step(now); now += 10_000_000; tracks.lastOrNull()?.run(10) }
    private fun count(value: Float) = heard.count { it == value }

    @Test fun songsOfOneFormatShareATrackWithoutAGap() {
        start(Engine(Item(44_100, 0.25f, 10_000), Item(44_100, 0.5f, 10_000)))
        run(1000)
        assertEquals(1, tracks.size)
        assertEquals(List(10_000) { 0.25f } + List(10_000) { 0.5f }, heard)
    }

    @Test fun anotherRateGetsItsOwnTrackAfterTheOldSong() {
        start(Engine(Item(44_100, 0.25f, 22_050), Item(96_000, 0.5f, 48_000)))
        run(2000)
        assertEquals(listOf(44_100, 96_000), tracks.map { it.plan.rate })
        assertTrue(tracks[0].gone)
        assertEquals(22_050, count(0.25f)); assertEquals(48_000, count(0.5f))
    }

    @Test fun pauseHoldsAndPlayGoesOn() {
        start(Engine(Item(48_000, 0.5f, 48_000)))
        run(300)
        send(Command.Playing(false))
        val before = heard.size
        run(1000)
        assertEquals(before, heard.size)
        send(Command.Playing(true))
        run(1500)
        assertEquals(48_000, heard.size); assertEquals(1, tracks.size)
    }

    @Test fun aLongPauseReleasesTheTrackAndKeepsTheSound() {
        start(Engine(Item(48_000, 0.5f, 48_000)))
        run(300)
        send(Command.Playing(false))
        run(11_000)
        assertTrue(tracks[0].gone); assertEquals(OutputState.IDLE, states.last())
        send(Command.Playing(true))
        run(1500)
        assertEquals(48_000, heard.size); assertEquals(2, tracks.size)
    }

    @Test fun aSeekDropsTheOldSound() {
        val engine = Engine(Item(48_000, 0.25f, 480_000))
        start(engine)
        run(300)
        engine.epoch = 2; engine.items = mutableListOf(Item(48_000, 0.5f, 48_000))
        send(Command.Flush)
        assertEquals(0.0, loop.bufferedSeconds, 1e-9)
        val before = count(0.25f)
        run(300)
        assertEquals(before, count(0.25f)); assertTrue(count(0.5f) > 10_000)
    }

    @Test fun theEndPlaysOutAndAStopCuts() {
        val short = Engine(Item(48_000, 0.5f, 9_600))
        start(short)
        run(20)
        send(Command.Stop)
        run(1000)
        assertEquals(9_600, heard.size)

        val engine = Engine(Item(48_000, 0.25f, 48_000))
        start(engine)
        run(100)
        engine.epoch = 2
        send(Command.Stop)
        val before = count(0.25f)
        run(300)
        assertEquals(before, count(0.25f))
    }

    @Test fun aSongStartedDuringTheTailFollowsIt() {
        start(Engine(Item(48_000, 0.5f, 9_600)))
        run(20)
        send(Command.Stop)
        start(Engine(Item(48_000, 0.25f, 9_600)))
        run(1000)
        assertEquals(List(9_600) { 0.5f } + List(9_600) { 0.25f }, heard)
    }

    @Test fun aDeadTrackIsReplacedAndNothingIsLost() {
        start(Engine(Item(48_000, 0.5f, 48_000)))
        run(300)
        tracks[0].dead = true
        run(1500)
        assertEquals(2, tracks.size); assertTrue(tracks[0].gone)
        // What the loop had not measured yet when the track died is heard again, never skipped.
        assertTrue("${heard.size}", heard.size in 48_000..49_000)
    }

    @Test fun aRefusingSystemIsTriedAgain() {
        refuse = { true }
        val engine = Engine(Item(48_000, 0.5f, 48_000))
        start(engine)
        run(1000)
        assertEquals(OutputState.FAILED, states.last()); assertTrue(engine.items[0].frames >= 48_000 - SinkLoop.PULL_FRAMES)
        refuse = { false }
        run(4000)
        assertEquals(OutputState.RUNNING, states.first { it == OutputState.RUNNING }); assertEquals(48_000, heard.size)
    }

    @Test fun withoutASurroundTrackItIsFolded() {
        refuse = { it.channels > 2 }
        start(Engine(Item(48_000, 0.5f, 48_000, channels = 6)))
        run(1500)
        assertEquals(2, tracks.single().plan.channels); assertEquals(48_000, heard.size)
    }

    @Test fun aBusyOutputDoesNotMakeASurroundFileStereo() {
        refuse = { true }
        start(Engine(Item(48_000, 0.5f, 48_000, channels = 6)))
        run(1000)
        assertEquals(OutputState.FAILED, states.last())
        refuse = { false }
        run(4000)
        assertEquals(6, tracks.single().plan.channels); assertEquals(48_000, heard.size)
    }

    @Test fun surroundIsTriedAgainAfterARest() {
        refuse = { it.channels > 2 }
        val engine = Engine(Item(48_000, 0.5f, 480_000, channels = 6))
        start(engine)
        run(300)
        assertEquals(2, tracks.last().plan.channels)
        send(Command.Playing(false))
        run(11_000)
        refuse = { false }
        send(Command.Playing(true))
        run(300)
        assertEquals("the running song stays as it is, without a gap", 2, tracks.last().plan.channels)
        engine.epoch = 2; engine.items = mutableListOf(Item(48_000, 0.25f, 9_600, channels = 6))
        send(Command.Flush)
        run(1000)
        assertEquals(6, tracks.last().plan.channels); assertEquals(9_600, count(0.25f))
    }

    @Test fun aBlockOfTheOldGenerationAfterTheFlushIsDropped() {
        val engine = Engine(Item(48_000, 0.25f, 480_000))
        start(engine)
        run(300)
        engine.epoch = 2; engine.items = mutableListOf(Item(48_000, 0.5f, 9_600)); engine.late = Item(48_000, 0.75f, 1_000)
        send(Command.Flush)
        val before = count(0.25f)
        run(1000)
        assertNull("it was pulled", engine.late)
        assertEquals(0, count(0.75f)); assertEquals(before, count(0.25f)); assertEquals(9_600, count(0.5f))
    }

    @Test fun aBlockOfTheNewGenerationBeforeTheFlushIsKept() {
        val engine = Engine(Item(48_000, 0.25f, 480_000))
        start(engine)
        run(300)
        engine.epoch = 2; engine.items = mutableListOf(Item(48_000, 0.5f, 48_000))
        // The loop sees the new sound on its own; the flush comes late and must not cut it.
        run(200)
        val before = count(0.25f)
        send(Command.Flush)
        run(1500)
        assertEquals(before, count(0.25f)); assertEquals(48_000, count(0.5f))
    }

    @Test fun theBufferIsSubtractedFromThePosition() {
        start(Engine(Item(48_000, 0.5f, 480_000)))
        run(1000)
        // Half a second in the track and the rest of one block in front of it.
        assertTrue("${loop.bufferedSeconds}", loop.bufferedSeconds in 0.45..0.62)
    }
}
