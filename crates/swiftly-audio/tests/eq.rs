//! The equalizer on its own: bypass is bit-exact, every band peaks where it should, the rate
//! change recalculates, and the auto headroom keeps a full-scale sine inside full scale.

#![allow(clippy::expect_used, clippy::unwrap_used)]

use proptest::prelude::*;
use swiftly_audio::eq::Equalizer;
use swiftly_queue::equalizer::{EQ_BANDS, EQ_FREQS_HZ, EqGains};

fn sine(rate: u32, ch: usize, freq: f64, amp: f64, frames: usize) -> Vec<f32> {
    let mut out = Vec::with_capacity(frames * ch);
    for n in 0..frames {
        let v =
            (amp * (2.0 * std::f64::consts::PI * freq * n as f64 / f64::from(rate)).sin()) as f32;
        for _ in 0..ch {
            out.push(v);
        }
    }
    out
}

fn rms(buf: &[f32], ch: usize) -> f64 {
    let n = buf.len() / ch;
    let sum: f64 = buf.chunks_exact(ch).map(|f| f64::from(f[0]).powi(2)).sum();
    (sum / n as f64).sqrt()
}

/// Level change in dB of a sine through the equalizer, measured on the second half.
fn response_db(eq: &mut Equalizer, rate: u32, freq: f64) -> f64 {
    let ch = 2;
    let frames = rate as usize; // 1 s
    let input = sine(rate, ch, freq, 0.5, frames);
    let mut out = input.clone();
    for part in out.chunks_mut(1024 * ch) {
        eq.process(part);
    }
    let half = frames / 2 * ch;
    20.0 * (rms(&out[half..], ch) / rms(&input[half..], ch)).log10()
}

fn one_band(band: usize, db: f32) -> EqGains {
    let mut g = [0.0; EQ_BANDS];
    g[band] = db;
    g
}

fn noise(n: usize) -> Vec<f32> {
    let mut x = 0x2545_F491_4F6C_DD1Du64;
    (0..n)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            ((x >> 11) as f64 / (1u64 << 53) as f64 * 2.0 - 1.0) as f32
        })
        .collect()
}

#[test]
fn off_is_bit_identical_also_after_it_was_on() {
    for rate in [44_100u32, 96_000] {
        let mut eq = Equalizer::new();
        let input = noise(rate as usize * 2);
        let mut out = input.clone();
        eq.configure(&[0.0; EQ_BANDS], rate, 2);
        for part in out.chunks_mut(2048) {
            eq.process(part);
        }
        assert!(
            input
                .iter()
                .zip(&out)
                .all(|(a, b)| a.to_bits() == b.to_bits()),
            "never configured with a curve: untouched at {rate}"
        );
        // On for a while, then off: after the 10 ms blend the samples are untouched again.
        eq.configure(&one_band(3, 9.0), rate, 2);
        let mut loud = noise(rate as usize / 2);
        eq.process(&mut loud);
        eq.configure(&[0.0; EQ_BANDS], rate, 2);
        let mut blend = noise(rate as usize / 10);
        eq.process(&mut blend); // 100 ms: the blend (10 ms) is long over
        assert!(!eq.active());
        let mut after = input.clone();
        eq.process(&mut after);
        assert!(
            input
                .iter()
                .zip(&after)
                .all(|(a, b)| a.to_bits() == b.to_bits()),
            "off again: bit-identical at {rate}"
        );
    }
}

#[test]
fn every_band_peaks_at_its_centre_and_leaves_far_bands_alone() {
    for rate in [44_100u32, 96_000] {
        for (band, freq) in EQ_FREQS_HZ.iter().enumerate() {
            let freq = f64::from(*freq);
            // A boost: the auto headroom takes the boost off again (about -0.1 dB at the centre).
            let mut eq = Equalizer::new();
            eq.configure(&one_band(band, 6.0), rate, 2);
            let head = eq.headroom_db();
            assert!(
                (-6.6..=-5.9).contains(&head),
                "headroom {head} dB for +6 dB at band {band}, {rate} Hz"
            );
            let got = response_db(&mut eq, rate, freq);
            assert!(
                (got - (6.0 + head)).abs() < 0.5,
                "band {band} ({freq} Hz, {rate}): {got:.2} dB, expected {:.2}",
                6.0 + head
            );
            // A cut needs no headroom.
            let mut eq = Equalizer::new();
            eq.configure(&one_band(band, -6.0), rate, 2);
            assert!(eq.headroom_db().abs() < 1e-9);
            let got = response_db(&mut eq, rate, freq);
            assert!(
                (got + 6.0).abs() < 0.5,
                "cut at band {band} ({freq} Hz, {rate}): {got:.2} dB"
            );
            // Five octaves away only the headroom is heard.
            let far = EQ_FREQS_HZ[(band + 5) % EQ_BANDS];
            let mut eq = Equalizer::new();
            eq.configure(&one_band(band, 12.0), rate, 2);
            let got = response_db(&mut eq, rate, f64::from(far));
            assert!(
                (got - eq.headroom_db()).abs() < 0.5,
                "band {band} at {far} Hz: {got:.2} dB vs headroom {:.2}",
                eq.headroom_db()
            );
        }
    }
}

#[test]
fn a_new_sample_rate_recalculates_the_filters() {
    let mut eq = Equalizer::new();
    let gains = one_band(5, 6.0); // 1 kHz
    eq.configure(&gains, 44_100, 2);
    let at_44 = response_db(&mut eq, 44_100, 1000.0);
    eq.configure(&gains, 96_000, 2);
    let at_96 = response_db(&mut eq, 96_000, 1000.0);
    let head = eq.headroom_db();
    assert!(
        (at_44 - at_96).abs() < 0.5 && (at_96 - (6.0 + head)).abs() < 0.5,
        "1 kHz keeps its +6 dB at both rates: {at_44:.2} / {at_96:.2}"
    );
}

#[test]
fn bands_near_nyquist_are_left_out_at_low_rates() {
    // 16 kHz is not a band at 22.05 kHz (Nyquist 11 kHz): no boost, no crash, no clipping.
    let mut eq = Equalizer::new();
    eq.configure(&one_band(9, 12.0), 22_050, 2);
    assert!(eq.headroom_db().abs() < 1e-9, "nothing is boosted there");
    let got = response_db(&mut eq, 22_050, 1000.0);
    assert!(got.abs() < 0.2, "{got}");
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// Whatever curve the user draws, a full-scale sine stays inside full scale with the auto headroom,
    /// and the last-resort clamp hardly ever has to act.
    #[test]
    fn output_never_exceeds_full_scale_with_auto_headroom(
        gains in proptest::array::uniform10(-12.0f32..=12.0),
        freq in 25.0f64..15_000.0,
        high_rate in any::<bool>(),
    ) {
        let rate = if high_rate { 96_000 } else { 44_100 };
        let mut eq = Equalizer::new();
        eq.configure(&gains, rate, 2);
        let mut buf = sine(rate, 2, freq, 1.0, rate as usize / 2);
        for part in buf.chunks_mut(1024) {
            eq.process(part);
        }
        prop_assert!(buf.iter().all(|s| s.abs() <= 1.0));
        prop_assert!(
            eq.clipped() * 500 <= buf.len() as u64,
            "clamp held {} of {} samples (headroom {:.2} dB)",
            eq.clipped(),
            buf.len(),
            eq.headroom_db()
        );
    }
}

/// CPU per second of audio. Run with
/// `cargo test -p swiftly-audio --release --test eq cpu_per_second_of_audio -- --ignored --nocapture`.
#[test]
#[ignore = "benchmark"]
fn cpu_per_second_of_audio() {
    for rate in [44_100u32, 96_000] {
        let mut eq = Equalizer::new();
        eq.configure(
            &[3.0, 2.0, 1.0, -1.0, 2.0, 3.0, -2.0, 1.0, 4.0, 2.0],
            rate,
            2,
        );
        let mut buf = noise(rate as usize * 2);
        for part in buf.chunks_mut(2048) {
            eq.process(part); // warm up
        }
        let seconds = 20;
        let start = std::time::Instant::now();
        for _ in 0..seconds {
            let mut one = noise(rate as usize * 2);
            for part in one.chunks_mut(2048) {
                eq.process(part);
            }
        }
        let total = start.elapsed();
        // The noise generation is part of the loop; measure it alone and subtract.
        let start = std::time::Instant::now();
        for _ in 0..seconds {
            std::hint::black_box(noise(rate as usize * 2));
        }
        let base = start.elapsed();
        let per = total.saturating_sub(base).as_secs_f64() / f64::from(seconds);
        println!(
            "EQ 10 bands, stereo, {rate} Hz: {:.2} ms CPU per second of audio ({:.3} % of one core)",
            per * 1000.0,
            per * 100.0
        );
    }
}
