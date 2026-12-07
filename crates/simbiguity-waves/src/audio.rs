//! Listening to a simulation: recording samples and finding the notes in them.
//!
//! Every 1D wave in this crate steps once per audio sample, so recording a
//! sound is just reading one number per step: the string's displacement at
//! a pickup, or the pressure a pipe radiates. At [`SAMPLE_RATE`] (44 100
//! samples per second, the CD rate) that stream can be handed straight to a
//! sound card.
//!
//! To check the *physics* of a sound, we need to know which frequencies are
//! in it. [`amplitude_at`] measures one frequency with the **Goertzel
//! algorithm**, a single bin of a discrete Fourier transform, after a
//! **Hann window** tapers the ends of the recording (so a note that does not
//! fit a whole number of cycles does not smear into its neighbours).
//! [`peak_frequency`] hunts for the loudest frequency in a band, and
//! [`spectrum`] lays out a whole range for a chart.

use alloc::vec::Vec;
use simbiguity_math::float;

/// The CD audio sample rate, in samples per second.
pub const SAMPLE_RATE: f64 = 44_100.0;

/// The Hann window weight for sample `i` of `n`: 0 at the ends, 1 in the middle.
fn hann(i: usize, n: usize) -> f64 {
    if n < 2 {
        return 1.0;
    }
    let (s, _) = float::sin_cos(core::f64::consts::PI * i as f64 / (n - 1) as f64);
    s * s
}

/// The amplitude of the `frequency` Hz component of `samples`.
///
/// A pure sine of amplitude `A` at exactly that frequency reports about
/// `A`; a frequency that is absent reports close to zero. The estimate uses
/// a Hann window and the Goertzel recurrence `s = x + 2cos(ω)·s₁ − s₂`.
pub fn amplitude_at(samples: &[f64], sample_rate: f64, frequency: f64) -> f64 {
    let n = samples.len();
    // Written so that a NaN rate also counts as unusable.
    let usable = sample_rate > 0.0;
    if n == 0 || !usable {
        return 0.0;
    }
    let omega = 2.0 * core::f64::consts::PI * frequency / sample_rate;
    let (sin_w, cos_w) = float::sin_cos(omega);
    let coeff = 2.0 * cos_w;
    let (mut s1, mut s2) = (0.0, 0.0);
    let mut weight = 0.0;
    for (i, x) in samples.iter().enumerate() {
        let w = hann(i, n);
        weight += w;
        let s = x * w + coeff * s1 - s2;
        s2 = s1;
        s1 = s;
    }
    let re = s1 - s2 * cos_w;
    let im = s2 * sin_w;
    if weight == 0.0 {
        return 0.0;
    }
    2.0 * float::sqrt(re * re + im * im) / weight
}

/// The loudest frequency between `low` and `high` Hz, to a small fraction
/// of a hertz.
///
/// It scans the band in steps of a quarter of the recording's resolution
/// (`rate / samples`), then narrows in on the best step with a golden-section
/// search. Returns `None` for an empty recording or an empty band.
pub fn peak_frequency(samples: &[f64], sample_rate: f64, low: f64, high: f64) -> Option<f64> {
    // Each comparison is false for NaN, so NaN inputs make the band unusable.
    let usable = high > low && low >= 0.0 && sample_rate > 0.0;
    if samples.is_empty() || !usable {
        return None;
    }
    let resolution = sample_rate / samples.len() as f64;
    let step = resolution / 4.0;
    let mut best = low;
    let mut best_amp = -1.0;
    let mut f = low;
    while f <= high {
        let a = amplitude_at(samples, sample_rate, f);
        if a > best_amp {
            best_amp = a;
            best = f;
        }
        f += step;
    }
    // Golden-section search for the maximum on [best − step, best + step].
    let ratio = (float::sqrt(5.0) - 1.0) / 2.0;
    let (mut a, mut b) = ((best - step).max(low), (best + step).min(high));
    for _ in 0..40 {
        let c = b - ratio * (b - a);
        let d = a + ratio * (b - a);
        if amplitude_at(samples, sample_rate, c) > amplitude_at(samples, sample_rate, d) {
            b = d;
        } else {
            a = c;
        }
    }
    Some(0.5 * (a + b))
}

/// The amplitudes of `bins` evenly spaced frequencies from 0 to `max_frequency`
/// (bin `k` is `k·max_frequency/bins` Hz): a picture of the harmonics.
pub fn spectrum(samples: &[f64], sample_rate: f64, max_frequency: f64, bins: usize) -> Vec<f64> {
    (0..bins)
        .map(|k| amplitude_at(samples, sample_rate, k as f64 * max_frequency / bins as f64))
        .collect()
}

/// Scales `samples` so the loudest one has magnitude `peak`, and converts to
/// the `f32`s a sound card wants. Silence stays silent.
pub fn normalized(samples: &[f64], peak: f64) -> Vec<f32> {
    let loudest = samples.iter().fold(0.0_f64, |m, x| m.max(x.abs()));
    let gain = if loudest > 0.0 { peak / loudest } else { 0.0 };
    samples.iter().map(|x| (x * gain) as f32).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `seconds` of `amplitude·sin(2π·frequency·t)` sampled at [`SAMPLE_RATE`].
    fn tone(frequency: f64, amplitude: f64, seconds: f64) -> Vec<f64> {
        let n = (seconds * SAMPLE_RATE) as usize;
        (0..n)
            .map(|i| {
                let t = i as f64 / SAMPLE_RATE;
                amplitude * float::sin(2.0 * core::f64::consts::PI * frequency * t)
            })
            .collect()
    }

    /// A pure 440 Hz tone (concert A) of height 0.5 should measure as an
    /// amplitude of about 0.5 at 440 Hz. This is the Goertzel algorithm doing
    /// one bin of a Fourier transform: it asks "how much 440 Hz is in here?".
    #[test]
    fn amplitude_at_reads_back_a_pure_tone() {
        let a = amplitude_at(&tone(440.0, 0.5, 0.5), SAMPLE_RATE, 440.0);
        assert!((a - 0.5).abs() < 0.01, "measured {a}");
    }

    /// The same 440 Hz tone holds almost no 660 Hz. The Hann window keeps a
    /// note from leaking into frequencies far from it, which is what lets the
    /// pipe tests say "this harmonic is missing".
    #[test]
    fn amplitude_at_finds_nothing_at_an_absent_frequency() {
        let a = amplitude_at(&tone(440.0, 0.5, 0.5), SAMPLE_RATE, 660.0);
        assert!(a < 1e-3, "measured {a}");
    }

    /// Two notes mixed together are measured separately: 220 Hz at 1.0 and
    /// 330 Hz at 0.25 read back as 1.0 and 0.25. Sound adds linearly, so a
    /// spectrum can pull a chord apart into its notes.
    #[test]
    fn amplitude_at_separates_a_chord() {
        let a: Vec<f64> = tone(220.0, 1.0, 0.5);
        let b: Vec<f64> = tone(330.0, 0.25, 0.5);
        let mix: Vec<f64> = a.iter().zip(&b).map(|(x, y)| x + y).collect();
        assert!((amplitude_at(&mix, SAMPLE_RATE, 220.0) - 1.0).abs() < 0.02);
        assert!((amplitude_at(&mix, SAMPLE_RATE, 330.0) - 0.25).abs() < 0.01);
    }

    /// An empty recording or a nonsense sample rate measures zero rather than
    /// dividing by zero.
    #[test]
    fn amplitude_at_is_zero_for_nothing_to_measure() {
        assert_eq!(amplitude_at(&[], SAMPLE_RATE, 440.0), 0.0);
        assert_eq!(amplitude_at(&[1.0, 2.0], 0.0, 440.0), 0.0);
    }

    /// The loudest frequency between 400 and 500 Hz in a 437.3 Hz tone is
    /// found to within 0.05 Hz, far finer than the recording's 2 Hz bins,
    /// because the search narrows in between bins.
    #[test]
    fn peak_frequency_finds_a_tone_between_bins() {
        let f = peak_frequency(&tone(437.3, 1.0, 0.5), SAMPLE_RATE, 400.0, 500.0);
        let f = f.unwrap_or(f64::NAN);
        assert!((f - 437.3).abs() < 0.05, "found {f}");
    }

    /// Asking for a peak in an empty recording, or in a band whose top is
    /// below its bottom, has no answer.
    #[test]
    fn peak_frequency_refuses_an_empty_band() {
        assert_eq!(peak_frequency(&[], SAMPLE_RATE, 100.0, 200.0), None);
        assert_eq!(peak_frequency(&[0.0; 64], SAMPLE_RATE, 200.0, 100.0), None);
    }

    /// A 100-bin spectrum up to 1000 Hz has bins every 10 Hz, so a 300 Hz
    /// tone lights up bin 30 and nothing far from it.
    #[test]
    fn spectrum_puts_a_tone_in_its_bin() {
        let s = spectrum(&tone(300.0, 1.0, 0.25), SAMPLE_RATE, 1000.0, 100);
        assert_eq!(s.len(), 100);
        let loudest = (0..s.len()).fold(0, |best, k| if s[k] > s[best] { k } else { best });
        assert_eq!(loudest, 30);
        assert!(s[60] < 0.01);
    }

    /// Normalising [0.5, −2, 1] to a peak of 0.8 scales by 0.4, giving
    /// [0.2, −0.8, 0.4]: the loudest sample just reaches the peak. Silence
    /// stays silent instead of dividing by zero.
    #[test]
    fn normalized_scales_the_loudest_sample_to_the_peak() {
        let out = normalized(&[0.5, -2.0, 1.0], 0.8);
        let want = [0.2_f32, -0.8, 0.4];
        for (o, w) in out.iter().zip(want) {
            assert!((o - w).abs() < 1e-6, "{out:?}");
        }
        assert_eq!(normalized(&[0.0, 0.0], 0.8), [0.0_f32, 0.0]);
    }
}
