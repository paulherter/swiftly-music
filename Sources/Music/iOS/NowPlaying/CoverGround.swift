import Foundation

/// **The big player's ground, made from the cover itself** (template: `ABGLEICH.md`, "Hintergrund aus dem Cover", level
/// "mittel"; the numbered steps below are its steps). Works in OKLab, so mixed colours stay colours: red and blue meet in
/// violet, not in brown.
///
/// Plain numbers in and out, no picture types: `CoverWash` draws the 64 x 64 copy, calls this once per cover off the main
/// thread and keeps the small result; the screen only scales it up.
nonisolated enum CoverGround {
    /// The copy the ground is computed from is `side` x `side` pixels.
    static let side = 64
    /// The columns that are shown (step 13): the middle 48.
    static let columns = 8 ..< 56

    /// How soft the ground is, how much colour it gains, the brightest luminance it may have (white text stays readable).
    private static let sigma = 6.6, gain = 1.45, cap = 0.12

    /// Step 1's copy: the middle square of a picture (8 bit, four bytes a pixel, rows packed) as `side` x `side` sRGB values.
    /// Its own Lanczos filter: the system's high quality scaling moved single colours of the finished ground by up to 6 of 255.
    static func copy(_ bytes: [UInt8], width: Int, height: Int) -> [Double] {
        let edge = min(width, height), left = (width - edge) / 2, top = (height - edge) / 2
        let scale = Double(edge) / Double(side), reach = 3 * max(scale, 1)
        func lanczos(_ x: Double) -> Double {
            if x == 0 { return 1 }
            guard abs(x) < 3 else { return 0 }
            let p = x * .pi
            return 3 * sin(p) * sin(p / 3) / (p * p)
        }
        let taps = (0 ..< side).map { target -> (Int, [Double]) in
            let at = (Double(target) + 0.5) * scale
            let from = max(Int(at - reach + 0.5), 0), until = min(Int(at + reach + 0.5), edge)
            let v = (from ..< until).map { lanczos((Double($0) + 0.5 - at) / max(scale, 1)) }
            let sum = v.reduce(0, +)
            return (from, v.map { $0 / sum })
        }
        var slim = [Double](repeating: 0, count: side * edge * 3)
        bytes.withUnsafeBufferPointer { px in
            for y in 0 ..< edge {
                for x in 0 ..< side {
                    let (from, v) = taps[x]
                    var r = 0.0, g = 0.0, b = 0.0
                    var at = ((y + top) * width + left + from) * 4
                    for share in v {
                        r += share * Double(px[at]); g += share * Double(px[at + 1]); b += share * Double(px[at + 2])
                        at += 4
                    }
                    let to = (y * side + x) * 3
                    slim[to] = r; slim[to + 1] = g; slim[to + 2] = b
                }
            }
        }
        var out = [Double](repeating: 0, count: side * side * 3)
        for y in 0 ..< side {
            let (from, v) = taps[y]
            for (k, share) in v.enumerated() {
                for i in 0 ..< side * 3 { out[y * side * 3 + i] += share * slim[(from + k) * side * 3 + i] }
            }
        }
        return out.map { clamp($0 / 255) }
    }

    /// Steps 1 to 13 before the cut: sRGB (0...1, three values a pixel, rows from the top) in, the same layout out.
    static func paint(_ pixels: [Double]) -> [Double] {
        let n = side * side
        precondition(pixels.count == n * 3)

        // 1. OKLab, colourfulness and hue.
        var light = [Double](repeating: 0, count: n), a = light, b = light, c = light, yellow = light
        for i in 0 ..< n {
            let lab = oklab(linear(pixels[i * 3]), linear(pixels[i * 3 + 1]), linear(pixels[i * 3 + 2]))
            light[i] = lab.0; a[i] = lab.1; b[i] = lab.2
            c[i] = hypot(lab.1, lab.2)
            // 2. How yellow the pixel is.
            yellow[i] = bell(atan2(lab.2, lab.1), at: 1.75, width: 0.42)
        }

        // 3. How golden the whole cover is: 0 a small yellow light at most, 1 gold carries the picture.
        let t = clamp((mean((0 ..< n).map { yellow[$0] * clamp(c[$0] / 0.08) }) - 0.24) / 0.09)
        let gold = t * t * (3 - 2 * t)

        // 4. Yellow moves towards amber unless the cover is golden. 5. Strong colours count more than pale paper.
        var weight = [Double](repeating: 0, count: n)
        for i in 0 ..< n {
            let h0 = atan2(b[i], a[i])
            let h = h0 - yellow[i] * clamp(h0 - 1.13) * 0.9 * (1 - gold)
            a[i] = c[i] * cos(h); b[i] = c[i] * sin(h)
            weight[i] = pow(c[i], 1.15) * (1 - 0.8 * yellow[i]) + 0.0015
        }

        // 6. Soft, weighted.
        let softWeight = blur(weight, sigma)
        func soft(_ x: [Double]) -> [Double] {
            let s = blur((0 ..< n).map { x[$0] * weight[$0] }, sigma)
            return (0 ..< n).map { s[$0] / softWeight[$0] }
        }
        var A = soft(a), B = soft(b)
        let around = soft(c)
        // 7. Give the colour back that hues took from each other, softly limited. 8. Gold a little calmer.
        let softLight = soft(light)
        var perLight = [Double](repeating: 0, count: n)
        let grey = 1 + 1.4 * exp(-pow(mean(c) / 0.02, 2))
        for i in 0 ..< n {
            let c0 = hypot(A[i], B[i]) + 1e-6
            let kept = pow(clamp(c0 / (around[i] + 1e-6)), 0.4)
            // 8b. The colour per lightness on the cover, before the limit.
            perLight[i] = around[i] / max(softLight[i], 0.05) * kept * 0.92
            var strength = around[i] * kept * gain * grey
            strength = 0.17 * tanh(strength / 0.17)
            strength *= 1 - 0.3 * gold * bell(atan2(B[i], A[i]), at: 1.6, width: 0.4)
            A[i] *= strength / c0; B[i] *= strength / c0
        }

        // 8b. How much of the cover is pure colour (a flat red, blue, violet): such a ground keeps the purity instead of fading
        // while it is lightened. Orange is darkened anyway and stays as it is.
        var pure = [Double](repeating: 0, count: n)
        if c.max()! > 0.02 {
            let clean = (0 ..< n).reduce(0) { $0 + clamp((c[$1] / max(light[$1], 0.05) - 0.2) / 0.1) * clamp((c[$1] - 0.09) / 0.05) }
            let u = clamp((clean / c.reduce(0) { $0 + clamp($1 / 0.06) } - 0.12) / 0.2)
            for i in 0 ..< n { pure[i] = u * u * (3 - 2 * u) * (1 - bell(atan2(B[i], A[i]), at: 0.95, width: 0.25)) }
        }
        let ownLight = soft((0 ..< n).map { luminance((linear(pixels[$0 * 3]), linear(pixels[$0 * 3 + 1]), linear(pixels[$0 * 3 + 2]))) })

        // 9. The light of the picture, spread out: a moon stays a glow.
        var l = blur(light, sigma * 0.9)
        let middle = mean(l)
        let spread = max(0.9, min(4, 0.34 / max(l.max()! - l.min()!, 0.02)))
        l = l.map { middle + ($0 - middle) * spread }

        // 11. Luminance per pixel, bent softly below the allowed one (10.).
        let cubes = l.map { pow(min(max($0, 0.02), 1.2), 3) }
        let m = mean(cubes)
        let level = min(0.95 * cap, max(0.27 * cap, 1.6 * m)) / m
        var out = [Double](repeating: 0, count: n * 3)
        for row in 0 ..< side {
            // 10. What a row may have at most, from the top (0) to the bottom (1).
            let f = Double(row) / Double(side - 1)
            let allowed = cap * (1 + 0.2 * gold) * (1 - 0.68 * pow(clamp((f - 0.25) / 0.75), 0.9))
            for i in row * side ..< (row + 1) * side {
                var y = max(0.006, allowed * (1 - exp(-1.5 * cubes[i] * level / cap)))
                // A pure cover's ground is never much brighter than the colour on the cover.
                y = y * (1 - pure[i]) + pure[i] * min(y, max(1.25 * ownLight[i], 0.02))
                let own = perLight[i] / max(hypot(A[i], B[i]), 1e-6)
                // 12. The lightness that gives exactly this luminance with this colour.
                var low = 0.0, high = 1.0
                for _ in 0 ..< 24 {
                    let q = (low + high) / 2
                    if luminance(shade(q, A[i], B[i], pure[i], own)) < y { low = q } else { high = q }
                }
                let rgb = shade((low + high) / 2, A[i], B[i], pure[i], own)
                // 13. Back to sRGB.
                out[i * 3] = gamma(rgb.0); out[i * 3 + 1] = gamma(rgb.1); out[i * 3 + 2] = gamma(rgb.2)
            }
        }
        return out
    }

    /// The shown columns, `factor` times larger with a bicubic curve: the last stretch to the screen is the GPU's straight
    /// one, whose kinks would show as lines on so smooth a ground.
    static func enlarged(_ painted: [Double], factor: Int) -> (pixels: [Double], width: Int, height: Int) {
        let w = columns.count
        var cut: [Double] = []
        cut.reserveCapacity(w * side * 3)
        for row in 0 ..< side { cut += painted[(row * side + columns.lowerBound) * 3 ..< (row * side + columns.upperBound) * 3] }
        let across = taps(w, factor), down = taps(side, factor)
        let W = w * factor, H = side * factor
        var wide = [Double](repeating: 0, count: W * side * 3)
        for y in 0 ..< side {
            for x in 0 ..< W {
                for (k, v) in across[x] { for ch in 0 ..< 3 { wide[(y * W + x) * 3 + ch] += cut[(y * w + k) * 3 + ch] * v } }
            }
        }
        var out = [Double](repeating: 0, count: W * H * 3)
        for y in 0 ..< H {
            for (k, v) in down[y] { for i in 0 ..< W * 3 { out[y * W * 3 + i] += wide[k * W * 3 + i] * v } }
        }
        return (out.map(clamp), W, H)
    }

    // MARK: Parts

    private static func clamp(_ x: Double) -> Double { min(max(x, 0), 1) }
    private static func mean(_ x: [Double]) -> Double { x.reduce(0, +) / Double(x.count) }
    private static func bell(_ x: Double, at middle: Double, width: Double) -> Double { exp(-pow((x - middle) / width, 2)) }

    static func linear(_ x: Double) -> Double { x <= 0.04045 ? x / 12.92 : pow((x + 0.055) / 1.055, 2.4) }
    static func gamma(_ x: Double) -> Double { x <= 0.0031308 ? x * 12.92 : 1.055 * pow(x, 1 / 2.4) - 0.055 }
    static func luminance(_ c: (Double, Double, Double)) -> Double { 0.2126 * c.0 + 0.7152 * c.1 + 0.0722 * c.2 }

    private static func oklab(_ r: Double, _ g: Double, _ b: Double) -> (Double, Double, Double) {
        let l = cbrt(0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b)
        let m = cbrt(0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b)
        let s = cbrt(0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b)
        return (0.2104542553 * l + 0.7936177850 * m - 0.0040720468 * s,
                1.9779984951 * l - 2.4285922050 * m + 0.4505937099 * s,
                0.0259040371 * l + 0.7827717662 * m - 0.8086757660 * s)
    }

    /// The linear colour at a lightness; dark tones carry less of the colour, a pure cover's as much as on the cover (`own`).
    private static func shade(_ q: Double, _ a: Double, _ b: Double, _ pure: Double, _ own: Double) -> (Double, Double, Double) {
        let quiet = min(1, 0.35 + 1.3 * q), k = quiet * (1 - pure) + pure * max(quiet, q * own), a = a * k, b = b * k
        let l0 = q + 0.3963377774 * a + 0.2158037573 * b
        let m0 = q - 0.1055613458 * a - 0.0638541728 * b
        let s0 = q - 0.0894841775 * a - 1.2914855480 * b
        let l = l0 * l0 * l0, m = m0 * m0 * m0, s = s0 * s0 * s0
        return (clamp(4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s),
                clamp(-1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s),
                clamp(-0.0041960863 * l - 0.7034186147 * m + 1.7076147010 * s))
    }

    /// Gaussian over rows and columns, mirrored at the edges: nothing dark comes in from outside.
    private static func blur(_ x: [Double], _ sigma: Double) -> [Double] {
        let reach = Int(sigma * 3)
        var g = (-reach ... reach).map { exp(-Double($0 * $0) / (2 * sigma * sigma)) }
        let sum = g.reduce(0, +)
        g = g.map { $0 / sum }
        func mirrored(_ i: Int) -> Int { i < 0 ? -i - 1 : (i >= side ? 2 * side - 1 - i : i) }
        func pass(_ x: [Double], step: Int, line: Int) -> [Double] {
            var out = x
            for row in 0 ..< side {
                for i in 0 ..< side {
                    var v = 0.0
                    for k in -reach ... reach { v += g[k + reach] * x[row * line + mirrored(i + k) * step] }
                    out[row * line + i * step] = v
                }
            }
            return out
        }
        return pass(pass(x, step: side, line: 1), step: 1, line: side)
    }

    /// Per target pixel the source pixels and their share (cubic, a = -0.5), cut off and evened out at the edges.
    private static func taps(_ n: Int, _ factor: Int) -> [[(Int, Double)]] {
        func cubic(_ d: Double) -> Double {
            let x = abs(d)
            return x < 1 ? (1.5 * x - 2.5) * x * x + 1 : (x < 2 ? ((-0.5 * x + 2.5) * x - 4) * x + 2 : 0)
        }
        return (0 ..< n * factor).map { target in
            let at = (Double(target) + 0.5) / Double(factor) - 0.5
            let near = Int(at.rounded(.down))
            let found = (near - 1 ... near + 2).filter { (0 ..< n).contains($0) }.map { ($0, cubic(at - Double($0))) }
            let sum = found.reduce(0) { $0 + $1.1 }
            return found.map { ($0.0, $0.1 / sum) }
        }
    }
}
