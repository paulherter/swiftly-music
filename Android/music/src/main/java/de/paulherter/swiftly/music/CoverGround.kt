package de.paulherter.swiftly.music

import android.graphics.Bitmap
import kotlin.math.PI
import kotlin.math.abs
import kotlin.math.atan2
import kotlin.math.cbrt
import kotlin.math.cos
import kotlin.math.exp
import kotlin.math.floor
import kotlin.math.hypot
import kotlin.math.max
import kotlin.math.min
import kotlin.math.pow
import kotlin.math.sin
import kotlin.math.tanh

/**
 * **The big player's ground, made from the cover itself**: twin of `CoverGround.swift`, the same steps with the same numbers (the
 * reasons stand there). Works in OKLab, so mixed colours stay colours. Runs once per cover, off the main thread.
 */
object CoverGround {
    /** The copy the ground is computed from is `SIDE` x `SIDE` pixels; the middle 48 columns are shown. */
    private const val SIDE = 64
    private const val LEFT = 8
    private const val COLUMNS = 48
    private const val SIGMA = 6.6
    private const val GAIN = 1.45
    private const val CAP = 0.12
    private const val N = SIDE * SIDE
    private const val ENLARGE = 4

    /** The finished ground of [cover], 192 x 256. */
    fun image(cover: Bitmap): Bitmap {
        val plain = cover.readable()
        val pixels = IntArray(plain.width * plain.height)
        plain.getPixels(pixels, 0, plain.width, 0, 0, plain.width, plain.height)
        val out = enlarged(paint(copy(pixels, plain.width, plain.height)))
        fun byte(x: Double) = Math.round(x * 255).toInt()
        val packed = IntArray(out.size / 3) { i ->
            (0xFF shl 24) or (byte(out[i * 3]) shl 16) or (byte(out[i * 3 + 1]) shl 8) or byte(out[i * 3 + 2])
        }
        return Bitmap.createBitmap(packed, COLUMNS * ENLARGE, SIDE * ENLARGE, Bitmap.Config.ARGB_8888)
    }

    private class Tap(val from: Int, val shares: DoubleArray)

    /** Step 1's copy: the middle square of a picture as `SIDE` x `SIDE` sRGB values (Lanczos). */
    private fun copy(px: IntArray, width: Int, height: Int): DoubleArray {
        val edge = min(width, height)
        val left = (width - edge) / 2
        val top = (height - edge) / 2
        val scale = edge.toDouble() / SIDE
        val reach = 3 * max(scale, 1.0)
        fun lanczos(x: Double): Double {
            if (x == 0.0) return 1.0
            if (abs(x) >= 3) return 0.0
            val p = x * PI
            return 3 * sin(p) * sin(p / 3) / (p * p)
        }
        val taps = Array(SIDE) { target ->
            val at = (target + 0.5) * scale
            val from = max((at - reach + 0.5).toInt(), 0)
            val until = min((at + reach + 0.5).toInt(), edge)
            val v = DoubleArray(until - from) { lanczos((from + it + 0.5 - at) / max(scale, 1.0)) }
            val sum = v.sum()
            Tap(from, DoubleArray(v.size) { v[it] / sum })
        }
        val slim = DoubleArray(SIDE * edge * 3)
        for (y in 0 until edge) for (x in 0 until SIDE) {
            val tap = taps[x]
            var r = 0.0
            var g = 0.0
            var b = 0.0
            var at = (y + top) * width + left + tap.from
            for (share in tap.shares) {
                val c = px[at++]
                r += share * ((c shr 16) and 0xFF)
                g += share * ((c shr 8) and 0xFF)
                b += share * (c and 0xFF)
            }
            val to = (y * SIDE + x) * 3
            slim[to] = r
            slim[to + 1] = g
            slim[to + 2] = b
        }
        val out = DoubleArray(N * 3)
        for (y in 0 until SIDE) {
            val tap = taps[y]
            for (k in tap.shares.indices) for (i in 0 until SIDE * 3) {
                out[y * SIDE * 3 + i] += tap.shares[k] * slim[(tap.from + k) * SIDE * 3 + i]
            }
        }
        return DoubleArray(out.size) { clamp(out[it] / 255) }
    }

    /** Steps 1 to 13 before the cut: sRGB (0...1, three values a pixel, rows from the top) in, the same layout out. */
    private fun paint(pixels: DoubleArray): DoubleArray {
        // 1. OKLab, colourfulness and hue. 2. How yellow the pixel is.
        val light = DoubleArray(N)
        val a = DoubleArray(N)
        val b = DoubleArray(N)
        val c = DoubleArray(N)
        val yellow = DoubleArray(N)
        val lab = DoubleArray(3)
        for (i in 0 until N) {
            oklab(linear(pixels[i * 3]), linear(pixels[i * 3 + 1]), linear(pixels[i * 3 + 2]), lab)
            light[i] = lab[0]
            a[i] = lab[1]
            b[i] = lab[2]
            c[i] = hypot(lab[1], lab[2])
            yellow[i] = bell(atan2(lab[2], lab[1]), 1.75, 0.42)
        }
        // 3. How golden the whole cover is.
        val t = clamp((DoubleArray(N) { yellow[it] * clamp(c[it] / 0.08) }.average() - 0.24) / 0.09)
        val gold = t * t * (3 - 2 * t)
        // 4. Yellow moves towards amber unless the cover is golden. 5. Strong colours count more than pale paper.
        val weight = DoubleArray(N)
        for (i in 0 until N) {
            val h0 = atan2(b[i], a[i])
            val h = h0 - yellow[i] * clamp(h0 - 1.13) * 0.9 * (1 - gold)
            a[i] = c[i] * cos(h)
            b[i] = c[i] * sin(h)
            weight[i] = c[i].pow(1.15) * (1 - 0.8 * yellow[i]) + 0.0015
        }
        // 6. Soft, weighted.
        val softWeight = blur(weight, SIGMA)
        fun soft(x: DoubleArray): DoubleArray {
            val s = blur(DoubleArray(N) { x[it] * weight[it] }, SIGMA)
            return DoubleArray(N) { s[it] / softWeight[it] }
        }
        val softA = soft(a)
        val softB = soft(b)
        val around = soft(c)
        // 7. Give the colour back that hues took from each other, softly limited. 8. Gold a little calmer.
        val softLight = soft(light)
        val perLight = DoubleArray(N)
        val grey = 1 + 1.4 * exp(-(c.average() / 0.02).pow(2))
        for (i in 0 until N) {
            val c0 = hypot(softA[i], softB[i]) + 1e-6
            val kept = clamp(c0 / (around[i] + 1e-6)).pow(0.4)
            perLight[i] = around[i] / max(softLight[i], 0.05) * kept * 0.92
            var strength = around[i] * kept * GAIN * grey
            strength = 0.17 * tanh(strength / 0.17)
            strength *= 1 - 0.3 * gold * bell(atan2(softB[i], softA[i]), 1.6, 0.4)
            softA[i] *= strength / c0
            softB[i] *= strength / c0
        }
        // 8b. How much of the cover is pure colour: such a ground keeps the purity instead of fading while it is lightened.
        val pure = DoubleArray(N)
        if (c.max() > 0.02) {
            var clean = 0.0
            var coloured = 0.0
            for (i in 0 until N) {
                clean += clamp((c[i] / max(light[i], 0.05) - 0.2) / 0.1) * clamp((c[i] - 0.09) / 0.05)
                coloured += clamp(c[i] / 0.06)
            }
            val u = clamp((clean / coloured - 0.12) / 0.2)
            for (i in 0 until N) pure[i] = u * u * (3 - 2 * u) * (1 - bell(atan2(softB[i], softA[i]), 0.95, 0.25))
        }
        val ownLight = soft(DoubleArray(N) { luminance(linear(pixels[it * 3]), linear(pixels[it * 3 + 1]), linear(pixels[it * 3 + 2])) })
        // 9. The light of the picture, spread out: a moon stays a glow.
        val l = blur(light, SIGMA * 0.9)
        val middle = l.average()
        val spread = max(0.9, min(4.0, 0.34 / max(l.max() - l.min(), 0.02)))
        // 11. Luminance per pixel, bent softly below the allowed one (10.).
        val cubes = DoubleArray(N) { min(max(middle + (l[it] - middle) * spread, 0.02), 1.2).pow(3) }
        val m = cubes.average()
        val level = min(0.95 * CAP, max(0.27 * CAP, 1.6 * m)) / m
        val out = DoubleArray(N * 3)
        val rgb = DoubleArray(3)
        for (row in 0 until SIDE) {
            // 10. What a row may have at most, from the top (0) to the bottom (1).
            val f = row.toDouble() / (SIDE - 1)
            val allowed = CAP * (1 + 0.2 * gold) * (1 - 0.68 * clamp((f - 0.25) / 0.75).pow(0.9))
            for (i in row * SIDE until (row + 1) * SIDE) {
                var y = max(0.006, allowed * (1 - exp(-1.5 * cubes[i] * level / CAP)))
                // A pure cover's ground is never much brighter than the colour on the cover.
                y = y * (1 - pure[i]) + pure[i] * min(y, max(1.25 * ownLight[i], 0.02))
                val own = perLight[i] / max(hypot(softA[i], softB[i]), 1e-6)
                // 12. The lightness that gives exactly this luminance with this colour.
                var low = 0.0
                var high = 1.0
                for (step in 0 until 24) {
                    val q = (low + high) / 2
                    shade(q, softA[i], softB[i], pure[i], own, rgb)
                    if (luminance(rgb[0], rgb[1], rgb[2]) < y) low = q else high = q
                }
                shade((low + high) / 2, softA[i], softB[i], pure[i], own, rgb)
                // 13. Back to sRGB.
                for (ch in 0..2) out[i * 3 + ch] = gamma(rgb[ch])
            }
        }
        return out
    }

    /** The shown columns, [ENLARGE] times larger with a bicubic curve: the last stretch to the screen is the GPU's straight one. */
    private fun enlarged(painted: DoubleArray): DoubleArray {
        val across = cubicTaps(COLUMNS)
        val down = cubicTaps(SIDE)
        val columns = COLUMNS * ENLARGE
        val rows = SIDE * ENLARGE
        val wide = DoubleArray(columns * SIDE * 3)
        for (y in 0 until SIDE) for (x in 0 until columns) {
            val tap = across[x]
            for (k in tap.shares.indices) for (ch in 0..2) {
                wide[(y * columns + x) * 3 + ch] += painted[(y * SIDE + LEFT + tap.from + k) * 3 + ch] * tap.shares[k]
            }
        }
        val out = DoubleArray(columns * rows * 3)
        for (y in 0 until rows) {
            val tap = down[y]
            for (k in tap.shares.indices) for (i in 0 until columns * 3) {
                out[y * columns * 3 + i] += wide[(tap.from + k) * columns * 3 + i] * tap.shares[k]
            }
        }
        for (i in out.indices) out[i] = clamp(out[i])
        return out
    }

    // MARK: Parts

    private fun clamp(x: Double): Double = min(max(x, 0.0), 1.0)
    private fun bell(x: Double, middle: Double, width: Double): Double = exp(-((x - middle) / width).pow(2))
    private fun linear(x: Double): Double = if (x <= 0.04045) x / 12.92 else ((x + 0.055) / 1.055).pow(2.4)
    private fun gamma(x: Double): Double = if (x <= 0.0031308) x * 12.92 else 1.055 * x.pow(1 / 2.4) - 0.055
    private fun luminance(r: Double, g: Double, b: Double): Double = 0.2126 * r + 0.7152 * g + 0.0722 * b

    private fun oklab(r: Double, g: Double, b: Double, out: DoubleArray) {
        val l = cbrt(0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b)
        val m = cbrt(0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b)
        val s = cbrt(0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b)
        out[0] = 0.2104542553 * l + 0.7936177850 * m - 0.0040720468 * s
        out[1] = 1.9779984951 * l - 2.4285922050 * m + 0.4505937099 * s
        out[2] = 0.0259040371 * l + 0.7827717662 * m - 0.8086757660 * s
    }

    /** The linear colour at a lightness; dark tones carry less of the colour, a pure cover's as much as on the cover ([own]). */
    private fun shade(q: Double, a0: Double, b0: Double, pure: Double, own: Double, out: DoubleArray) {
        val quiet = min(1.0, 0.35 + 1.3 * q)
        val k = quiet * (1 - pure) + pure * max(quiet, q * own)
        val a = a0 * k
        val b = b0 * k
        val l0 = q + 0.3963377774 * a + 0.2158037573 * b
        val m0 = q - 0.1055613458 * a - 0.0638541728 * b
        val s0 = q - 0.0894841775 * a - 1.2914855480 * b
        val l = l0 * l0 * l0
        val m = m0 * m0 * m0
        val s = s0 * s0 * s0
        out[0] = clamp(4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s)
        out[1] = clamp(-1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s)
        out[2] = clamp(-0.0041960863 * l - 0.7034186147 * m + 1.7076147010 * s)
    }

    /** Gaussian over rows and columns, mirrored at the edges: nothing dark comes in from outside. */
    private fun blur(x: DoubleArray, sigma: Double): DoubleArray {
        val reach = (sigma * 3).toInt()
        val raw = DoubleArray(2 * reach + 1) { exp(-((it - reach) * (it - reach)).toDouble() / (2 * sigma * sigma)) }
        val sum = raw.sum()
        val g = DoubleArray(raw.size) { raw[it] / sum }
        fun mirrored(i: Int) = if (i < 0) -i - 1 else if (i >= SIDE) 2 * SIDE - 1 - i else i
        fun pass(source: DoubleArray, step: Int, line: Int): DoubleArray {
            val out = DoubleArray(source.size)
            for (row in 0 until SIDE) for (i in 0 until SIDE) {
                var v = 0.0
                for (k in -reach..reach) v += g[k + reach] * source[row * line + mirrored(i + k) * step]
                out[row * line + i * step] = v
            }
            return out
        }
        return pass(pass(x, step = SIDE, line = 1), step = 1, line = SIDE)
    }

    /** Per target pixel the source pixels and their share (cubic, a = -0.5), cut off and evened out at the edges. */
    private fun cubicTaps(n: Int): Array<Tap> {
        fun cubic(d: Double): Double {
            val x = abs(d)
            return if (x < 1) (1.5 * x - 2.5) * x * x + 1 else if (x < 2) ((-0.5 * x + 2.5) * x - 4) * x + 2 else 0.0
        }
        return Array(n * ENLARGE) { target ->
            val at = (target + 0.5) / ENLARGE - 0.5
            val near = floor(at).toInt()
            val from = max(near - 1, 0)
            val shares = DoubleArray(min(near + 2, n - 1) - from + 1) { cubic(at - (from + it)) }
            val sum = shares.sum()
            Tap(from, DoubleArray(shares.size) { shares[it] / sum })
        }
    }
}
