//! Window functions, Welch power spectral density (`welch_psd`), band power,
//! and peak-frequency estimation.

use alloc::vec;
use alloc::vec::Vec;
use core::f64::consts::TAU;

use simbiguity_math::{float, Complex, FftPlan};

use crate::error::{validate_rate, validate_samples, SignalError};

/// Taper window applied to each segment prior to FFT spectral estimation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Window {
    /// Uniform weights (`w[n] = 1`).
    Rectangular,
    /// Periodic Hann (raised cosine) window.
    Hann,
    /// Periodic Hamming window (`0.54 - 0.46 cos(2π n / N)`).
    Hamming,
    /// Periodic Blackman window (`0.42 - 0.5 cos(2π n / N) + 0.08 cos(4π n / N)`).
    Blackman,
}

/// Generates `len` periodic window weights for spectral analysis.
pub fn window_weights(kind: Window, len: usize) -> Result<Vec<f64>, SignalError> {
    if len == 0 {
        return Err(SignalError::InvalidWindowSize(0));
    }
    let mut w = Vec::with_capacity(len);
    let inv_n = 1.0 / (len as f64);
    for n in 0..len {
        let phase = TAU * (n as f64) * inv_n;
        let val = match kind {
            Window::Rectangular => 1.0,
            Window::Hann => 0.5 * (1.0 - float::cos(phase)),
            Window::Hamming => 0.54 - 0.46 * float::cos(phase),
            Window::Blackman => 0.42 - 0.5 * float::cos(phase) + 0.08 * float::cos(2.0 * phase),
        };
        w.push(val);
    }
    Ok(w)
}

/// One-sided power spectral density estimated over `[0, rate_hz / 2]`.
///
/// Units of `power` are `(signal unit)² / Hz`, normalised so that
/// `sum(power) * df_hz` equals the signal's mean square (Parseval's theorem).
#[derive(Debug, Clone, PartialEq)]
pub struct Psd {
    /// Bin centre frequencies in hertz (`0, df_hz, 2*df_hz, …, rate_hz / 2`).
    pub frequencies_hz: Vec<f64>,
    /// One-sided power spectral density in `units² / Hz` at each bin.
    pub power: Vec<f64>,
    /// Frequency spacing between consecutive bins (`rate_hz / segment_len`) in Hz.
    pub df_hz: f64,
}

/// Chooses a default power-of-two Welch segment length for `sample_count`
/// samples.
///
/// For `sample_count >= 512`, returns half of the largest power of two not
/// exceeding `sample_count` so 50%-overlapping Welch averaging spans at least
/// three segments; for shorter traces, returns the largest power of two not
/// exceeding `sample_count` (or `0` when `sample_count == 0`).
pub fn default_welch_segment_len(sample_count: usize) -> usize {
    if sample_count == 0 {
        return 0;
    }
    let pow2 = 1usize << (usize::BITS - 1 - sample_count.leading_zeros());
    if pow2 >= 512 {
        pow2 / 2
    } else {
        pow2
    }
}

/// Estimates the one-sided power spectral density using Welch's method with a
/// Hann window and 50% segment overlap.
///
/// `segment_len` must be a power of two (`>= 2`) and no larger than
/// `samples.len()`.
pub fn welch_psd(samples: &[f64], rate_hz: f64, segment_len: usize) -> Result<Psd, SignalError> {
    let overlap = segment_len / 2;
    welch_psd_with_window(samples, rate_hz, segment_len, overlap, Window::Hann)
}

/// Estimates the one-sided power spectral density using Welch's method with a
/// caller-chosen window and segment overlap (`overlap < segment_len`).
pub fn welch_psd_with_window(
    samples: &[f64],
    rate_hz: f64,
    segment_len: usize,
    overlap: usize,
    window: Window,
) -> Result<Psd, SignalError> {
    validate_samples(samples)?;
    let _nyq = validate_rate(rate_hz)?;
    if segment_len < 2 || !segment_len.is_power_of_two() || segment_len > samples.len() {
        return Err(SignalError::InvalidWindowSize(segment_len));
    }
    if overlap >= segment_len {
        return Err(SignalError::InvalidParameter(
            "overlap must be strictly less than segment_len",
        ));
    }

    let weights = window_weights(window, segment_len)?;
    let window_power: f64 = weights.iter().map(|&w| w * w).sum();
    if window_power <= 1e-30 {
        return Err(SignalError::InvalidWindowSize(segment_len));
    }

    let plan =
        FftPlan::new(segment_len).map_err(|_| SignalError::InvalidWindowSize(segment_len))?;
    let step = segment_len - overlap;
    let bins = segment_len / 2 + 1;
    let mut accum = vec![0.0_f64; bins];
    let mut buf = vec![Complex::ZERO; segment_len];

    let mut num_segments = 0usize;
    let mut start = 0usize;
    while start + segment_len <= samples.len() {
        for i in 0..segment_len {
            buf[i] = Complex::new(samples[start + i] * weights[i], 0.0);
        }
        plan.fft(&mut buf)
            .map_err(|_| SignalError::InvalidWindowSize(segment_len))?;
        for (k, slot) in accum.iter_mut().enumerate() {
            *slot += buf[k].norm_sq();
        }
        num_segments += 1;
        start += step;
    }

    let scale = 1.0 / ((num_segments as f64) * rate_hz * window_power);
    let mut power = Vec::with_capacity(bins);
    for (k, &sum_sq) in accum.iter().enumerate() {
        let two_sided = sum_sq * scale;
        let one_sided = if k == 0 || k == bins - 1 {
            two_sided
        } else {
            2.0 * two_sided
        };
        power.push(one_sided);
    }

    let df_hz = rate_hz / (segment_len as f64);
    let frequencies_hz = (0..bins).map(|k| (k as f64) * df_hz).collect();

    Ok(Psd {
        frequencies_hz,
        power,
        df_hz,
    })
}

/// Integrates the full power spectral density (`Σ P[k] * df`), which equals the
/// signal's mean square by Parseval's theorem.
pub fn total_power(psd: &Psd) -> f64 {
    psd.power.iter().sum::<f64>() * psd.df_hz
}

/// Integrates the power spectral density over the closed frequency band
/// `[low_hz, high_hz]`.
pub fn band_power(psd: &Psd, low_hz: f64, high_hz: f64) -> Result<f64, SignalError> {
    if psd.frequencies_hz.len() != psd.power.len() {
        return Err(SignalError::LengthMismatch {
            expected: psd.frequencies_hz.len(),
            got: psd.power.len(),
        });
    }
    let nyq = psd.frequencies_hz.last().copied().unwrap_or(0.0);
    if !low_hz.is_finite() || !high_hz.is_finite() || low_hz < 0.0 || low_hz > high_hz {
        return Err(SignalError::InvalidBand {
            low_hz,
            high_hz,
            nyquist_hz: nyq,
        });
    }
    let mut sum = 0.0;
    for (&f, &p) in psd.frequencies_hz.iter().zip(psd.power.iter()) {
        if f >= low_hz && f <= high_hz {
            sum += p;
        }
    }
    Ok(sum * psd.df_hz)
}

/// Returns `(frequency_hz, psd_value)` of the highest spectral peak across all
/// bins, or `None` if the PSD is empty.
pub fn peak_frequency(psd: &Psd) -> Option<(f64, f64)> {
    psd.frequencies_hz
        .iter()
        .zip(psd.power.iter())
        .max_by(|a, b| a.1.total_cmp(b.1))
        .map(|(&f, &p)| (f, p))
}

/// Returns `(frequency_hz, psd_value)` of the highest spectral peak within
/// `[low_hz, high_hz]`, or `None` if no bin lies in that band.
pub fn peak_frequency_in_band(
    psd: &Psd,
    low_hz: f64,
    high_hz: f64,
) -> Result<Option<(f64, f64)>, SignalError> {
    let nyq = psd.frequencies_hz.last().copied().unwrap_or(0.0);
    if !low_hz.is_finite() || !high_hz.is_finite() || low_hz < 0.0 || low_hz > high_hz {
        return Err(SignalError::InvalidBand {
            low_hz,
            high_hz,
            nyquist_hz: nyq,
        });
    }
    let best = psd
        .frequencies_hz
        .iter()
        .zip(psd.power.iter())
        .filter(|&(&f, _)| f >= low_hz && f <= high_hz)
        .max_by(|a, b| a.1.total_cmp(b.1))
        .map(|(&f, &p)| (f, p));
    Ok(best)
}
