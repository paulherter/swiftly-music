package de.paulherter.swiftly.music.audio

import kotlin.math.PI
import kotlin.math.abs
import kotlin.math.sin
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Test

class ShapingTest {
    private fun run(plan: TrackPlan, vararg blocks: FloatArray): FloatArray {
        val s = Shaping(plan)
        val out = blocks.fold(FloatArray(0)) { all, b -> all + Shaping.toFloats(s.process(Shaping.toBytes(b))) }
        return out + Shaping.toFloats(s.finish())
    }

    @Test fun usualFilesKeepTheirRateAndGoThroughUntouched() {
        for (rate in listOf(44_100, 48_000, 88_200, 96_000, 192_000)) for (channels in listOf(1, 2, 6, 8)) {
            val plan = TrackPlan.of(rate, channels)
            assertEquals(TrackPlan(rate, channels, 1, channels), plan)
            val bytes = ByteArray(64)
            assertSame(bytes, Shaping(plan).process(bytes))
        }
    }

    @Test fun ratesATrackCannotTakeAreDivided() {
        assertEquals(176_400, TrackPlan.of(352_800, 2).rate)
        assertEquals(192_000, TrackPlan.of(384_000, 2).rate)
        assertEquals(192_000, TrackPlan.of(768_000, 2).rate)
    }

    @Test fun aHighRateToneKeepsPlaceLevelAndLength() {
        val rate = 384_000
        val tone = FloatArray(38_401) { (0.5 * sin(2 * PI * 1000 * it / rate)).toFloat() }
        val out = run(TrackPlan.of(rate, 1), tone.copyOfRange(0, 777), tone.copyOfRange(777, tone.size))
        assertEquals(19_201, out.size)
        for (n in 100 until out.size - 100) assertTrue(abs(out[n] - tone[n * 2]) < 1e-4)
    }

    @Test fun whatTheLowerRateCannotHoldIsRemoved() {
        val tone = FloatArray(20_000) { (0.5 * sin(2 * PI * 150_000 * it / 384_000)).toFloat() }
        val out = run(TrackPlan.of(384_000, 1), tone)
        assertTrue((100 until out.size - 100).all { abs(out[it]) < 1e-3 })
    }

    @Test fun surroundFoldsToStereoWithoutClipping() {
        for (channels in 3..8) {
            val out = run(TrackPlan.of(48_000, channels, stereoOnly = true), FloatArray(channels) { 1f })
            assertArrayEquals(floatArrayOf(1f, 1f), out, 1e-6f)
        }
        // Only the left surround of 5.1: left.
        val left = run(TrackPlan.of(48_000, 6, stereoOnly = true), floatArrayOf(0f, 0f, 0f, 0f, 1f, 0f))
        assertTrue(left[0] > 0.2f && left[1] == 0f)
    }

    @Test fun moreThanEightChannelsBecomeStereo() {
        val plan = TrackPlan.of(48_000, 10)
        assertEquals(2, plan.channels)
        assertArrayEquals(floatArrayOf(1f, 1f), run(plan, FloatArray(10) { 1f }), 1e-6f)
    }

    @Test fun sixPointOneIsPutIntoTheTracksOrder() {
        val out = run(TrackPlan.of(48_000, 7), floatArrayOf(1f, 2f, 3f, 4f, 5f, 6f, 7f))
        assertArrayEquals(floatArrayOf(1f, 2f, 3f, 4f, 6f, 7f, 5f), out, 0f)
    }
}
