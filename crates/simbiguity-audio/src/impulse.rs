//! The sound of one clap in a room: its impulse response.
//!
//! Clap once in a hall and what reaches your ear is thousands of echoes,
//! arriving ever closer together and ever quieter, until they blur into a
//! smooth hiss that dies away. That record of a single instant of sound is
//! the room's **impulse response**. Play any dry recording through it (a
//! *convolution*, which a browser's `ConvolverNode` does) and the recording
//! sounds as if it were made in that room.
//!
//! The late part of a real response is very close to random noise whose
//! loudness falls by 60 dB in T60 seconds. Different notes fade at different
//! rates (carpet swallows treble), so this module builds one stream of noise
//! per octave band, filters it to that band, shapes it with that band's
//! decay `e^(−6.91·t/T60)` (6.91 = ln 1000: 60 dB is a factor of 1000 in
//! pressure), and adds the bands together.
//!
//! [`schroeder_decay_db`] and [`measure_rt60`] go the other way: they read
//! a reverberation time back out of a response, the way acousticians
//! measure real rooms (ISO 3382), so a test can check the response really
//! rings for as long as Sabine said.

use alloc::vec;
use alloc::vec::Vec;
use simbiguity_core::rng::Rng;
use simbiguity_math::float::{exp, sin_cos};

use crate::error::{positive, AudioError};
use crate::spatial::db;
use crate::BANDS_HZ;

/// `ln 1000`: a sound has faded by 60 dB when its pressure has fallen by a
/// factor of 1000, so pressure decays as `e^(−DECAY·t/T60)`.
pub const DECAY: f64 = 6.907_755_278_982_137;

/// A second-order band-pass filter (the "constant 0 dB peak" biquad from
/// Robert Bristow-Johnson's *Audio EQ Cookbook*), one octave wide.
struct BandPass {
    b0: f64,
    b2: f64,
    a1: f64,
    a2: f64,
    x1: f64,
    x2: f64,
    y1: f64,
    y2: f64,
}

impl BandPass {
    fn new(centre: f64, sample_rate: f64) -> BandPass {
        // Q = √2 makes the passband one octave wide.
        let q = core::f64::consts::SQRT_2;
        let w0 = 2.0 * core::f64::consts::PI * centre / sample_rate;
        let (s, c) = sin_cos(w0);
        let alpha = s / (2.0 * q);
        let a0 = 1.0 + alpha;
        BandPass {
            b0: alpha / a0,
            b2: -alpha / a0,
            a1: -2.0 * c / a0,
            a2: (1.0 - alpha) / a0,
            x1: 0.0,
            x2: 0.0,
            y1: 0.0,
            y2: 0.0,
        }
    }

    fn step(&mut self, x: f64) -> f64 {
        let y = self.b0 * x + self.b2 * self.x2 - self.a1 * self.y1 - self.a2 * self.y2;
        self.x2 = self.x1;
        self.x1 = x;
        self.y2 = self.y1;
        self.y1 = y;
        y
    }
}

/// A room's impulse response at `sample_rate`, from its reverberation time
/// in each octave band (`rt60`, seconds, indexed like [`BANDS_HZ`]).
///
/// The response lasts as long as the slowest band takes to fade by 60 dB,
/// but no longer than `max_seconds`. Its loudest sample is scaled to 1. The
/// noise comes from `seed`, so the same inputs always give the same samples.
pub fn impulse_response(
    rt60: &[f64; 6],
    sample_rate: f64,
    max_seconds: f64,
    seed: u64,
) -> Result<Vec<f32>, AudioError> {
    let sr = positive(sample_rate, "sample rate")?;
    let cap = positive(max_seconds, "response length")?;
    let mut longest: f64 = 0.0;
    for t in rt60 {
        longest = longest.max(positive(*t, "reverberation time")?);
    }
    let n = ((longest.min(cap) * sr) as usize).max(1);
    let mut out = vec![0.0_f64; n];
    let mut rng = Rng::new(seed);
    for (band, &centre) in BANDS_HZ.iter().enumerate() {
        let mut filter = BandPass::new(centre, sr);
        // Per-sample decay factor, so the envelope is one multiply a sample.
        let k = exp(-DECAY / (rt60[band] * sr));
        let mut envelope = 1.0;
        for o in out.iter_mut() {
            *o += filter.step(rng.range(-1.0, 1.0)) * envelope;
            envelope *= k;
        }
    }
    let peak = out.iter().fold(0.0_f64, |m, x| m.max(x.abs()));
    let scale = if peak > 0.0 { 1.0 / peak } else { 0.0 };
    Ok(out.iter().map(|x| (x * scale) as f32).collect())
}

/// Schroeder's backward-integrated decay curve of `response`, in dB below
/// its start: at each sample, the energy still to come.
///
/// Squaring a noisy response and summing from the end backwards smooths
/// away the noise and leaves the room's decay as an almost straight line
/// (Schroeder, *New Method of Measuring Reverberation Time*, 1965).
pub fn schroeder_decay_db(response: &[f32]) -> Vec<f64> {
    let mut remaining = vec![0.0; response.len()];
    let mut sum = 0.0;
    for (r, x) in remaining.iter_mut().zip(response).rev() {
        sum += f64::from(*x) * f64::from(*x);
        *r = sum;
    }
    let total = sum;
    remaining.iter().map(|e| db(e / total)).collect()
}

/// The reverberation time of `response` measured the way ISO 3382 does:
/// fit a straight line to the Schroeder decay between −5 and −35 dB (the
/// "T30") and extend it to −60 dB.
///
/// Fails with [`AudioError::InvalidParameter`] if the response never fades
/// by 35 dB, so there is nothing to fit.
pub fn measure_rt60(response: &[f32], sample_rate: f64) -> Result<f64, AudioError> {
    let sr = positive(sample_rate, "sample rate")?;
    let curve = schroeder_decay_db(response);
    let start = curve.iter().position(|&d| d <= -5.0);
    let end = curve.iter().position(|&d| d <= -35.0);
    let (Some(start), Some(end)) = (start, end) else {
        return Err(AudioError::InvalidParameter(
            "response too short to fade 35 dB",
        ));
    };
    // Least-squares slope (dB per sample) through the points in range.
    let pts = &curve[start..=end];
    let n = pts.len() as f64;
    let mean_x = (pts.len() - 1) as f64 / 2.0;
    let mean_y = pts.iter().sum::<f64>() / n;
    let (mut sxy, mut sxx) = (0.0, 0.0);
    for (i, y) in pts.iter().enumerate() {
        let dx = i as f64 - mean_x;
        sxy += dx * (y - mean_y);
        sxx += dx * dx;
    }
    let slope = sxy / sxx;
    if slope.is_nan() || slope >= 0.0 {
        return Err(AudioError::InvalidParameter("response does not decay"));
    }
    Ok(-60.0 / slope / sr)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::SAMPLE_RATE;

    /// The textbook classroom rings for 0.161 × 320 / 40.6 = 1.269 s.
    const CLASSROOM_RT60: f64 = 0.161 * 320.0 / 40.6;

    /// The plan's target check: build the classroom's impulse response from
    /// its T60 of 1.27 s, then measure it back the way an acoustician would
    /// (Schroeder decay, T30 fit). The measurement lands within 5%, so the
    /// noise really does fade as fast as Sabine predicted.
    #[test]
    fn impulse_response_decay_matches_rt60() {
        let ir = impulse_response(&[CLASSROOM_RT60; 6], SAMPLE_RATE, 5.0, 7).unwrap();
        let measured = measure_rt60(&ir, SAMPLE_RATE).unwrap();
        assert!((measured - 1.27).abs() / 1.27 < 0.05, "measured {measured}");
    }

    /// Determinism: the same room and the same seed give bit-identical
    /// samples, so replays and tests always hear exactly the same reverb. A
    /// different seed gives different noise.
    #[test]
    fn the_same_seed_gives_the_same_response() {
        let rt = [0.5; 6];
        let a = impulse_response(&rt, SAMPLE_RATE, 1.0, 3).unwrap();
        let b = impulse_response(&rt, SAMPLE_RATE, 1.0, 3).unwrap();
        let c = impulse_response(&rt, SAMPLE_RATE, 1.0, 4).unwrap();
        assert_eq!(a, b);
        assert_ne!(a, c);
    }

    /// The response lasts as long as the slowest band's T60 (here 0.8 s at
    /// 125 Hz), capped at `max_seconds`, and its loudest sample is exactly 1.
    #[test]
    fn length_follows_the_slowest_band_and_the_cap() {
        let rt = [0.8, 0.6, 0.5, 0.4, 0.3, 0.2];
        let ir = impulse_response(&rt, 1000.0, 5.0, 1).unwrap();
        assert_eq!(ir.len(), 800);
        let peak = ir.iter().fold(0.0_f32, |m, x| m.max(x.abs()));
        assert_eq!(peak, 1.0);
        assert_eq!(impulse_response(&rt, 1000.0, 0.25, 1).unwrap().len(), 250);
    }

    /// A reverberation time of zero or less is not a room, and is refused.
    #[test]
    fn non_positive_reverberation_is_refused() {
        assert!(impulse_response(&[0.0; 6], SAMPLE_RATE, 1.0, 1).is_err());
        assert!(impulse_response(&[1.0; 6], 0.0, 1.0, 1).is_err());
    }

    /// A pure exponential whose energy halves every sample-step ratio of
    /// 10^(−60/(10·T60·sr)) has an exact T60; the measurement reads it back
    /// to within a tenth of a percent.
    #[test]
    fn measure_rt60_reads_back_an_exact_exponential() {
        let sr = 1000.0;
        let t60 = 0.5;
        let k = exp(-DECAY / (t60 * sr));
        let ir: Vec<f32> = (0..2000).map(|i| (k.powi(i)) as f32).collect();
        let measured = measure_rt60(&ir, sr).unwrap();
        assert!((measured - t60).abs() / t60 < 0.001, "measured {measured}");
    }

    /// Schroeder's curve starts at 0 dB (all the energy is still to come)
    /// and only ever falls.
    #[test]
    fn schroeder_curve_starts_at_zero_and_falls() {
        let ir = impulse_response(&[0.3; 6], 8000.0, 1.0, 9).unwrap();
        let curve = schroeder_decay_db(&ir);
        assert!(curve[0].abs() < 1e-9);
        assert!(curve.windows(2).all(|w| w[1] <= w[0] + 1e-9));
    }

    /// A response too short to fade by 35 dB cannot be measured, and a flat
    /// one does not decay at all; both are refused rather than guessed.
    #[test]
    fn unmeasurable_responses_are_refused() {
        assert!(measure_rt60(&[1.0, 0.5], 1000.0).is_err());
        assert!(measure_rt60(&[], 1000.0).is_err());
    }
}
