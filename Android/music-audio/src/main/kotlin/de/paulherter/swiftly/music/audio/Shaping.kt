package de.paulherter.swiftly.music.audio

import java.nio.ByteBuffer
import java.nio.ByteOrder
import kotlin.math.PI
import kotlin.math.abs
import kotlin.math.sin
import kotlin.math.sqrt

/**
 * From the engine's samples to those of the track. For nearly every file nothing happens here and the array goes through
 * untouched; see [TrackPlan] for the exceptions.
 */
class Shaping(private val plan: TrackPlan) {
    private val fold = if (plan.channels < plan.sourceChannels) foldGains(plan.sourceChannels) else null
    private val lowPass = if (plan.keepEvery > 1) LowPass(plan.keepEvery, plan.channels) else null
    /** 6.1: the decoder's order is FL FR FC LFE BC SL SR, the track's FL FR FC LFE BL BR BC. */
    private val reorder = if (plan.channels == 7) intArrayOf(0, 1, 2, 3, 5, 6, 4) else null

    val untouched: Boolean get() = fold == null && lowPass == null && reorder == null

    fun process(samples: ByteArray): ByteArray {
        if (untouched) return samples
        var floats = toFloats(samples)
        if (fold != null) floats = foldToStereo(floats, fold)
        if (reorder != null) floats = FloatArray(floats.size) { i -> floats[i / 7 * 7 + reorder[i % 7]] }
        if (lowPass != null) floats = lowPass.process(floats)
        return toBytes(floats)
    }

    /** The end of the file: what is still inside the filter. */
    fun finish(): ByteArray = lowPass?.let { toBytes(it.finish()) } ?: ByteArray(0)

    fun reset() { lowPass?.reset() }

    private fun foldToStereo(input: FloatArray, gains: Array<FloatArray>): FloatArray {
        val from = plan.sourceChannels
        val out = FloatArray(input.size / from * 2)
        for (frame in 0 until input.size / from) for (side in 0..1) {
            var sum = 0f
            for (c in 0 until minOf(from, gains[side].size)) sum += gains[side][c] * input[frame * from + c]
            out[frame * 2 + side] = sum
        }
        return out
    }

    companion object {
        fun toFloats(bytes: ByteArray): FloatArray {
            val out = FloatArray(bytes.size / 4)
            ByteBuffer.wrap(bytes).order(ByteOrder.LITTLE_ENDIAN).asFloatBuffer().get(out)
            return out
        }

        fun toBytes(floats: FloatArray): ByteArray {
            val out = ByteArray(floats.size * 4)
            ByteBuffer.wrap(out).order(ByteOrder.LITTLE_ENDIAN).asFloatBuffer().put(floats)
            return out
        }

        /**
         * Gains of every channel (decoder order) for left and right: centre and surrounds at -3 dB, the bass effect channel
         * left out, scaled as a whole so that nothing clips.
         */
        fun foldGains(channels: Int): Array<FloatArray> {
            val half = sqrt(0.5f)
            val left = 1f to 0f; val right = 0f to 1f
            val centre = half to half; val bass = 0f to 0f; val back = 0.5f to 0.5f
            val sideLeft = half to 0f; val sideRight = 0f to half
            val all = when (channels) {
                3 -> listOf(left, right, centre)
                4 -> listOf(left, right, sideLeft, sideRight)
                5 -> listOf(left, right, centre, sideLeft, sideRight)
                6 -> listOf(left, right, centre, bass, sideLeft, sideRight)
                7 -> listOf(left, right, centre, bass, back, sideLeft, sideRight)
                else -> listOf(left, right, centre, bass, sideLeft, sideRight, sideLeft, sideRight)
            }
            val sum = all.fold(0f) { s, g -> s + g.first }
            return arrayOf(FloatArray(all.size) { all[it].first / sum }, FloatArray(all.size) { all[it].second / sum })
        }
    }
}

/** Keeps every `factor`-th frame after a windowed-sinc low pass (files above 192 kHz). Output frame 0 sits on input frame 0. */
internal class LowPass(private val factor: Int, private val channels: Int) {
    private val half = 48 * factor
    private val filter: FloatArray
    /** Input frames later output still needs, from `at` on. */
    private var history = FloatArray(0)
    private var at = 0
    private var framesIn = 0L
    private var framesOut = 0L

    init {
        val cutoff = 0.92 / factor
        val taps = DoubleArray(2 * half + 1) { k ->
            val d = (k - half).toDouble()
            val x = PI * cutoff * d
            val sinc = if (abs(d) < 1e-9) 1.0 else sin(x) / x
            sinc * bessel(8.0 * sqrt((1 - (d / half) * (d / half)).coerceAtLeast(0.0)))
        }
        val sum = taps.sum()
        filter = FloatArray(taps.size) { (taps[it] / sum).toFloat() }
        reset()
    }

    fun reset() { history = FloatArray(half * channels); at = 0; framesIn = 0; framesOut = 0 }

    fun process(input: FloatArray): FloatArray { framesIn += input.size / channels; return run(input, Long.MAX_VALUE) }

    fun finish(): FloatArray = run(FloatArray(half * channels), (framesIn + factor - 1) / factor).also { reset() }

    private fun run(input: FloatArray, limit: Long): FloatArray {
        val data = history + input
        val frames = data.size / channels
        val count = if (frames - at < filter.size) 0 else (frames - at - filter.size) / factor + 1
        val n = minOf(count.toLong(), limit - framesOut).toInt()
        val out = FloatArray(n * channels)
        for (i in 0 until n) for (c in 0 until channels) {
            var sum = 0.0
            var s = (at + i * factor) * channels + c
            for (g in filter) { sum += g * data[s]; s += channels }
            out[i * channels + c] = sum.toFloat()
        }
        framesOut += n
        at += n * factor
        val done = minOf(at, frames)
        history = data.copyOfRange(done * channels, data.size)
        at -= done
        return out
    }

    private fun bessel(x: Double): Double {
        var sum = 1.0; var term = 1.0; var k = 1.0
        while (term > sum * 1e-16) { term *= (x / (2 * k)) * (x / (2 * k)); sum += term; k++ }
        return sum
    }
}
