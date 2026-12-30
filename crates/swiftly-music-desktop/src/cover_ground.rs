//! The ground of a page, made from its cover: the same maths as on the Mac
//! (`Sources/Music/iOS/NowPlaying/CoverGround.swift`, whose step numbers stand here too), so the same cover gives the same
//! ground on both. It works in OKLab, so mixed colours stay colours.
//!
//! Plain numbers in and out. It runs off the window's thread, once per cover; the window only draws the small result larger.

use std::f64::consts::PI;

/// The ground is computed from a copy of this many pixels a side.
const SIDE: usize = 64;
/// The columns that are shown (step 13).
const FIRST: usize = 8;
const COLUMNS: usize = 48;
/// How much larger than that the kept picture is: enough that the last scaling shows no grid.
const FACTOR: usize = 4;

/// Width of a finished ground in pixels.
pub const WIDTH: usize = COLUMNS * FACTOR;
/// Height of a finished ground in pixels.
pub const HEIGHT: usize = SIDE * FACTOR;

/// How soft the ground is, how much colour it gains, and the brightest luminance it may have (white text stays readable).
const SIGMA: f64 = 6.6;
const GAIN: f64 = 1.45;
const CAP: f64 = 0.12;

type Rgb = [f64; 3];

/// A cover as it was loaded: eight bits, four bytes a pixel, rows packed.
#[derive(Clone, Copy)]
pub struct Cover<'a> {
    /// The bytes.
    pub rgba: &'a [u8],
    /// Pixels in a row.
    pub width: usize,
    /// Rows.
    pub height: usize,
}

/// The ground of one cover or of a mosaic's four, as [`WIDTH`] by [`HEIGHT`] opaque RGBA pixels. `None` for any other number
/// of covers and for a picture whose bytes do not match its size.
pub fn bake(covers: &[Cover<'_>]) -> Option<Vec<u8>> {
    if covers
        .iter()
        .any(|c| c.width == 0 || c.height == 0 || c.rgba.len() < c.width * c.height * 4)
    {
        return None;
    }
    let pixels = match covers {
        [one] => copy(one, SIDE),
        [a, b, c, d] => mosaic([a, b, c, d]),
        _ => return None,
    };
    let ground = enlarged(&paint(&pixels));
    Some(
        ground
            .iter()
            .flat_map(|p| {
                let byte = |v: f64| (clamp(v) * 255.0).round() as u8;
                [byte(p[0]), byte(p[1]), byte(p[2]), u8::MAX]
            })
            .collect(),
    )
}

/// The four covers as one picture, row by row.
fn mosaic(four: [&Cover<'_>; 4]) -> Vec<Rgb> {
    const HALF: usize = SIDE / 2;
    let cells = four.map(|c| copy(c, HALF));
    (0..SIDE * SIDE)
        .map(|i| {
            let (x, y) = (i % SIDE, i / SIDE);
            cells[(y / HALF) * 2 + x / HALF][(y % HALF) * HALF + x % HALF]
        })
        .collect()
}

fn lanczos(x: f64) -> f64 {
    if x == 0.0 {
        return 1.0;
    }
    if x.abs() >= 3.0 {
        return 0.0;
    }
    let p = x * PI;
    3.0 * p.sin() * (p / 3.0).sin() / (p * p)
}

/// Step 1's copy: the middle square of the picture as `side` by `side` sRGB values.
fn copy(cover: &Cover<'_>, side: usize) -> Vec<Rgb> {
    let edge = cover.width.min(cover.height);
    let (left, top) = ((cover.width - edge) / 2, (cover.height - edge) / 2);
    let scale = edge as f64 / side as f64;
    let wide = scale.max(1.0);
    let reach = 3.0 * wide;
    let taps: Vec<(usize, Vec<f64>)> = (0..side)
        .map(|target| {
            let at = (target as f64 + 0.5) * scale;
            let from = (at - reach + 0.5).max(0.0) as usize;
            let until = ((at + reach + 0.5) as usize).min(edge);
            let v: Vec<f64> = (from..until)
                .map(|i| lanczos((i as f64 + 0.5 - at) / wide))
                .collect();
            let sum: f64 = v.iter().sum();
            (from, v.into_iter().map(|s| s / sum).collect())
        })
        .collect();
    let mut slim = vec![[0.0; 3]; side * edge];
    for y in 0..edge {
        for (x, (from, shares)) in taps.iter().enumerate() {
            let mut sum = [0.0; 3];
            let start = ((y + top) * cover.width + left + from) * 4;
            for (px, share) in cover.rgba[start..].as_chunks::<4>().0.iter().zip(shares) {
                for (s, v) in sum.iter_mut().zip(px) {
                    *s += share * f64::from(*v);
                }
            }
            slim[y * side + x] = sum;
        }
    }
    let mut out = vec![[0.0; 3]; side * side];
    for (y, (from, shares)) in taps.iter().enumerate() {
        for x in 0..side {
            let mut sum = [0.0; 3];
            for (k, share) in shares.iter().enumerate() {
                for (s, v) in sum.iter_mut().zip(slim[(from + k) * side + x]) {
                    *s += share * v;
                }
            }
            out[y * side + x] = sum.map(|v| clamp(v / 255.0));
        }
    }
    out
}

/// Steps 1 to 13 before the cut.
fn paint(pixels: &[Rgb]) -> Vec<Rgb> {
    let n = pixels.len();
    // 1. OKLab and colourfulness. 2. How yellow a pixel is.
    let own: Vec<Rgb> = pixels.iter().map(|p| p.map(linear)).collect();
    let lab: Vec<Rgb> = own.iter().map(|p| oklab(*p)).collect();
    let light: Vec<f64> = lab.iter().map(|p| p[0]).collect();
    let c: Vec<f64> = lab.iter().map(|p| p[1].hypot(p[2])).collect();
    let yellow: Vec<f64> = lab
        .iter()
        .map(|p| bell(p[2].atan2(p[1]), 1.75, 0.42))
        .collect();

    // 3. How golden the whole cover is: 0 a small yellow light at most, 1 gold carries the picture.
    let t = clamp((mean(yellow.iter().zip(&c).map(|(y, c)| y * clamp(c / 0.08)), n) - 0.24) / 0.09);
    let gold = smooth(t);

    // 4. Yellow moves towards amber unless the cover is golden. 5. Strong colours count more than pale paper.
    let mut a = vec![0.0; n];
    let mut b = vec![0.0; n];
    let mut weight = vec![0.0; n];
    for i in 0..n {
        let h0 = lab[i][2].atan2(lab[i][1]);
        let h = h0 - yellow[i] * clamp(h0 - 1.13) * 0.9 * (1.0 - gold);
        a[i] = c[i] * h.cos();
        b[i] = c[i] * h.sin();
        weight[i] = c[i].powf(1.15) * (1.0 - 0.8 * yellow[i]) + 0.0015;
    }

    // 6. Soft, weighted.
    let soft_weight = blur(&weight, SIGMA);
    let soft = |x: &[f64]| -> Vec<f64> {
        let weighted: Vec<f64> = x.iter().zip(&weight).map(|(x, w)| x * w).collect();
        blur(&weighted, SIGMA)
            .iter()
            .zip(&soft_weight)
            .map(|(s, w)| s / w)
            .collect()
    };
    let (mut a, mut b) = (soft(&a), soft(&b));
    let around = soft(&c);
    // 7. Give the colour back that hues took from each other, softly limited. 8. Gold a little calmer.
    let soft_light = soft(&light);
    let mut per_light = vec![0.0; n];
    let grey = 1.0 + 1.4 * (-(mean(c.iter().copied(), n) / 0.02).powi(2)).exp();
    for i in 0..n {
        let c0 = a[i].hypot(b[i]) + 1e-6;
        let kept = clamp(c0 / (around[i] + 1e-6)).powf(0.4);
        // 8b. The colour per lightness on the cover, before the limit.
        per_light[i] = around[i] / soft_light[i].max(0.05) * kept * 0.92;
        let mut strength = around[i] * kept * GAIN * grey;
        strength = 0.17 * (strength / 0.17).tanh();
        strength *= 1.0 - 0.3 * gold * bell(b[i].atan2(a[i]), 1.6, 0.4);
        a[i] *= strength / c0;
        b[i] *= strength / c0;
    }

    let pure = purity(&c, &light, &a, &b);
    let own_light = soft(&own.iter().map(|p| luminance(*p)).collect::<Vec<_>>());

    // 9. The light of the picture, spread out: a moon stays a glow.
    let blurred = blur(&light, SIGMA * 0.9);
    let middle = mean(blurred.iter().copied(), n);
    let (most, least) = blurred
        .iter()
        .fold((f64::MIN, f64::MAX), |(m, l), v| (m.max(*v), l.min(*v)));
    let spread = (0.34 / (most - least).max(0.02)).clamp(0.9, 4.0);

    // 11. Luminance per pixel, bent softly below the allowed one (10.).
    let cubes: Vec<f64> = blurred
        .iter()
        .map(|l| (middle + (l - middle) * spread).clamp(0.02, 1.2).powi(3))
        .collect();
    let m = mean(cubes.iter().copied(), n);
    let level = (0.95 * CAP).min((0.27 * CAP).max(1.6 * m)) / m;
    (0..n)
        .map(|i| {
            // 10. What a row may have at most, from the top (0) to the bottom (1).
            let f = (i / SIDE) as f64 / (SIDE - 1) as f64;
            let allowed =
                CAP * (1.0 + 0.2 * gold) * (1.0 - 0.68 * clamp((f - 0.25) / 0.75).powf(0.9));
            let mut y = (allowed * (1.0 - (-1.5 * cubes[i] * level / CAP).exp())).max(0.006);
            // A pure cover's ground is never much brighter than the colour on the cover.
            y = y * (1.0 - pure[i]) + pure[i] * y.min((1.25 * own_light[i]).max(0.02));
            let own = per_light[i] / a[i].hypot(b[i]).max(1e-6);
            // 12. The lightness that gives exactly this luminance with this colour.
            let (mut low, mut high) = (0.0, 1.0);
            for _ in 0..24 {
                let q = (low + high) / 2.0;
                if luminance(shade(q, a[i], b[i], pure[i], own)) < y {
                    low = q;
                } else {
                    high = q;
                }
            }
            // 13. Back to sRGB.
            shade((low + high) / 2.0, a[i], b[i], pure[i], own).map(gamma)
        })
        .collect()
}

/// 8b. How much of the cover is pure colour (a flat red, blue, violet): such a ground keeps the purity instead of fading while
/// it is lightened. Orange is darkened anyway and stays as it is.
fn purity(c: &[f64], light: &[f64], a: &[f64], b: &[f64]) -> Vec<f64> {
    if c.iter().copied().fold(0.0, f64::max) <= 0.02 {
        return vec![0.0; c.len()];
    }
    let clean: f64 = c
        .iter()
        .zip(light)
        .map(|(c, l)| clamp((c / l.max(0.05) - 0.2) / 0.1) * clamp((c - 0.09) / 0.05))
        .sum();
    let coloured: f64 = c.iter().map(|c| clamp(c / 0.06)).sum();
    let u = smooth(clamp((clean / coloured - 0.12) / 0.2));
    a.iter()
        .zip(b)
        .map(|(a, b)| u * (1.0 - bell(b.atan2(*a), 0.95, 0.25)))
        .collect()
}

/// The shown columns, [`FACTOR`] times larger with a bicubic curve: the last stretch to the screen is the renderer's straight
/// one, whose kinks would show as lines on so smooth a ground.
fn enlarged(painted: &[Rgb]) -> Vec<Rgb> {
    let (across, down) = (cubic_taps(COLUMNS), cubic_taps(SIDE));
    let mut wide = vec![[0.0; 3]; WIDTH * SIDE];
    for y in 0..SIDE {
        for (x, taps) in across.iter().enumerate() {
            for (k, v) in taps {
                add(&mut wide[y * WIDTH + x], painted[y * SIDE + FIRST + k], *v);
            }
        }
    }
    let mut out = vec![[0.0; 3]; WIDTH * HEIGHT];
    for (y, taps) in down.iter().enumerate() {
        for x in 0..WIDTH {
            for (k, v) in taps {
                add(&mut out[y * WIDTH + x], wide[k * WIDTH + x], *v);
            }
        }
    }
    out
}

fn add(to: &mut Rgb, from: Rgb, share: f64) {
    for (t, f) in to.iter_mut().zip(from) {
        *t += f * share;
    }
}

/// Per target pixel the source pixels and their share (cubic, a = -0.5), cut off and evened out at the edges.
fn cubic_taps(n: usize) -> Vec<Vec<(usize, f64)>> {
    let cubic = |d: f64| {
        let x = d.abs();
        if x < 1.0 {
            (1.5 * x - 2.5) * x * x + 1.0
        } else if x < 2.0 {
            ((-0.5 * x + 2.5) * x - 4.0) * x + 2.0
        } else {
            0.0
        }
    };
    (0..n * FACTOR)
        .map(|target| {
            let at = (target as f64 + 0.5) / FACTOR as f64 - 0.5;
            let near = at.floor() as i64;
            let found: Vec<(usize, f64)> = (near - 1..=near + 2)
                .filter_map(|i| usize::try_from(i).ok().filter(|i| *i < n))
                .map(|i| (i, cubic(at - i as f64)))
                .collect();
            let sum: f64 = found.iter().map(|(_, v)| v).sum();
            found.into_iter().map(|(i, v)| (i, v / sum)).collect()
        })
        .collect()
}

fn clamp(x: f64) -> f64 {
    x.clamp(0.0, 1.0)
}

fn smooth(t: f64) -> f64 {
    t * t * (3.0 - 2.0 * t)
}

fn mean(x: impl Iterator<Item = f64>, n: usize) -> f64 {
    x.sum::<f64>() / n as f64
}

fn bell(x: f64, middle: f64, width: f64) -> f64 {
    (-((x - middle) / width).powi(2)).exp()
}

fn linear(x: f64) -> f64 {
    if x <= 0.040_45 {
        x / 12.92
    } else {
        ((x + 0.055) / 1.055).powf(2.4)
    }
}

fn gamma(x: f64) -> f64 {
    if x <= 0.003_130_8 {
        x * 12.92
    } else {
        1.055 * x.powf(1.0 / 2.4) - 0.055
    }
}

fn luminance([r, g, b]: Rgb) -> f64 {
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

#[allow(clippy::excessive_precision, clippy::unreadable_literal)]
fn oklab([r, g, b]: Rgb) -> Rgb {
    let l = (0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b).cbrt();
    let m = (0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b).cbrt();
    let s = (0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b).cbrt();
    [
        0.2104542553 * l + 0.7936177850 * m - 0.0040720468 * s,
        1.9779984951 * l - 2.4285922050 * m + 0.4505937099 * s,
        0.0259040371 * l + 0.7827717662 * m - 0.8086757660 * s,
    ]
}

/// The linear colour at a lightness; dark tones carry less of the colour, a pure cover's as much as on the cover (`own`).
#[allow(clippy::excessive_precision, clippy::unreadable_literal)]
fn shade(q: f64, a: f64, b: f64, pure: f64, own: f64) -> Rgb {
    let quiet = (0.35 + 1.3 * q).min(1.0);
    let k = quiet * (1.0 - pure) + pure * quiet.max(q * own);
    let (a, b) = (a * k, b * k);
    let l = (q + 0.3963377774 * a + 0.2158037573 * b).powi(3);
    let m = (q - 0.1055613458 * a - 0.0638541728 * b).powi(3);
    let s = (q - 0.0894841775 * a - 1.2914855480 * b).powi(3);
    [
        clamp(4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s),
        clamp(-1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s),
        clamp(-0.0041960863 * l - 0.7034186147 * m + 1.7076147010 * s),
    ]
}

/// Gaussian over rows and columns, mirrored at the edges: nothing dark comes in from outside.
fn blur(x: &[f64], sigma: f64) -> Vec<f64> {
    let reach = (sigma * 3.0) as i64;
    let mut g: Vec<f64> = (-reach..=reach)
        .map(|k| (-((k * k) as f64) / (2.0 * sigma * sigma)).exp())
        .collect();
    let sum: f64 = g.iter().sum();
    for v in &mut g {
        *v /= sum;
    }
    let side = SIDE as i64;
    let mirrored = |i: i64| -> usize {
        let i = if i < 0 {
            -i - 1
        } else if i >= side {
            2 * side - 1 - i
        } else {
            i
        };
        i as usize
    };
    let pass = |x: &[f64], step: usize, line: usize| -> Vec<f64> {
        let mut out = vec![0.0; x.len()];
        for row in 0..SIDE {
            for i in 0..SIDE {
                out[row * line + i * step] = (-reach..=reach)
                    .zip(&g)
                    .map(|(k, v)| v * x[row * line + mirrored(i as i64 + k) * step])
                    .sum();
            }
        }
        out
    };
    pass(&pass(x, SIDE, 1), 1, SIDE)
}
