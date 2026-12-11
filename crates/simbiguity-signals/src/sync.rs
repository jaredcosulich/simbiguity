//! Synchrony between two signals: normalised cross-correlation,
//! magnitude-squared coherence, FFT-based Hilbert analytic signal, and the
//! phase-locking value (Lachaux et al. 1999).

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_math::{float, Complex, FftPlan};

use crate::error::{validate_rate, validate_samples, SignalError};
use crate::spectrum::{window_weights, Window};

/// Computes the normalised cross-correlation `r(lag)` for integer lags
/// `-max_lag..=max_lag` between equal-length signals `a` and `b`.
///
/// Positive lag `k` correlates `a[i]` with `b[i + k]`. Both signals are
/// mean-centred and normalised by `√(E_a · E_b)` so identical non-constant
/// signals yield `r(0) = 1.0` and `|r(lag)| ≤ 1.0`.
pub fn cross_correlation(
    a: &[f64],
    b: &[f64],
    max_lag: usize,
) -> Result<Vec<(isize, f64)>, SignalError> {
    validate_pair(a, b)?;
    let n = a.len();
    if max_lag >= n {
        return Err(SignalError::InvalidParameter(
            "max_lag must be strictly less than signal length",
        ));
    }

    let inv_n = 1.0 / (n as f64);
    let mean_a = a.iter().sum::<f64>() * inv_n;
    let mean_b = b.iter().sum::<f64>() * inv_n;

    let mut energy_a = 0.0;
    let mut energy_b = 0.0;
    for (&xa, &xb) in a.iter().zip(b.iter()) {
        let da = xa - mean_a;
        let db = xb - mean_b;
        energy_a += da * da;
        energy_b += db * db;
    }
    let denom = float::sqrt(energy_a * energy_b);

    let max_l = max_lag as isize;
    let mut out = Vec::with_capacity(2 * max_lag + 1);
    for lag in -max_l..=max_l {
        if denom <= 1e-30 {
            out.push((lag, 0.0));
            continue;
        }
        let mut dot = 0.0;
        if lag >= 0 {
            let k = lag as usize;
            for i in 0..(n - k) {
                dot += (a[i] - mean_a) * (b[i + k] - mean_b);
            }
        } else {
            let k = (-lag) as usize;
            for i in 0..(n - k) {
                dot += (a[i + k] - mean_a) * (b[i] - mean_b);
            }
        }
        out.push((lag, (dot / denom).clamp(-1.0, 1.0)));
    }
    Ok(out)
}

/// One-sided magnitude-squared coherence `C_xy(f) ∈ [0, 1]` over `[0, fs / 2]`.
#[derive(Debug, Clone, PartialEq)]
pub struct Coherence {
    /// Bin centre frequencies in hertz.
    pub frequencies_hz: Vec<f64>,
    /// Magnitude-squared coherence `|P_xy(f)|² / (P_xx(f) P_yy(f))` in `[0, 1]`.
    pub values: Vec<f64>,
    /// Frequency spacing `rate_hz / segment_len` in hertz.
    pub df_hz: f64,
}

/// Estimates the magnitude-squared coherence between `a` and `b` using Welch's
/// method with a Hann window and 50% segment overlap.
pub fn coherence(
    a: &[f64],
    b: &[f64],
    rate_hz: f64,
    segment_len: usize,
) -> Result<Coherence, SignalError> {
    validate_pair(a, b)?;
    let _nyq = validate_rate(rate_hz)?;
    if segment_len < 2 || !segment_len.is_power_of_two() || segment_len > a.len() {
        return Err(SignalError::InvalidWindowSize(segment_len));
    }

    let weights = window_weights(Window::Hann, segment_len)?;
    let plan =
        FftPlan::new(segment_len).map_err(|_| SignalError::InvalidWindowSize(segment_len))?;
    let step = segment_len / 2;
    let bins = segment_len / 2 + 1;

    let mut pxx = vec![0.0_f64; bins];
    let mut pyy = vec![0.0_f64; bins];
    let mut pxy = vec![Complex::ZERO; bins];
    let mut buf_a = vec![Complex::ZERO; segment_len];
    let mut buf_b = vec![Complex::ZERO; segment_len];

    let mut start = 0usize;
    while start + segment_len <= a.len() {
        for i in 0..segment_len {
            let w = weights[i];
            buf_a[i] = Complex::new(a[start + i] * w, 0.0);
            buf_b[i] = Complex::new(b[start + i] * w, 0.0);
        }
        plan.fft(&mut buf_a)
            .map_err(|_| SignalError::InvalidWindowSize(segment_len))?;
        plan.fft(&mut buf_b)
            .map_err(|_| SignalError::InvalidWindowSize(segment_len))?;
        for k in 0..bins {
            pxx[k] += buf_a[k].norm_sq();
            pyy[k] += buf_b[k].norm_sq();
            pxy[k] += buf_a[k].conj() * buf_b[k];
        }
        start += step;
    }

    let mut values = Vec::with_capacity(bins);
    for k in 0..bins {
        let denom = pxx[k] * pyy[k];
        if denom <= 1e-30 {
            values.push(0.0);
        } else {
            values.push((pxy[k].norm_sq() / denom).clamp(0.0, 1.0));
        }
    }

    let df_hz = rate_hz / (segment_len as f64);
    let frequencies_hz = (0..bins).map(|k| (k as f64) * df_hz).collect();

    Ok(Coherence {
        frequencies_hz,
        values,
        df_hz,
    })
}

/// Computes the discrete-time analytic signal `z[n] = x[n] + i · H{x}[n]` via
/// the FFT Hilbert transform.
///
/// If `samples.len()` is not a power of two, the buffer is zero-padded to the
/// next power of two for the radix-2 FFT and truncated back to `samples.len()`.
pub fn analytic_signal(samples: &[f64]) -> Result<Vec<Complex>, SignalError> {
    validate_samples(samples)?;
    let n = samples.len();
    let n_fft = n.next_power_of_two();
    let plan = FftPlan::new(n_fft).map_err(|_| SignalError::InvalidWindowSize(n_fft))?;

    let mut buf = vec![Complex::ZERO; n_fft];
    for (i, &x) in samples.iter().enumerate() {
        buf[i] = Complex::new(x, 0.0);
    }
    plan.fft(&mut buf)
        .map_err(|_| SignalError::InvalidWindowSize(n_fft))?;

    if n_fft >= 2 {
        let half = n_fft / 2;
        // Double positive frequencies 1..half; zero negative frequencies (half+1)..n_fft.
        for c in &mut buf[1..half] {
            c.re *= 2.0;
            c.im *= 2.0;
        }
        for c in &mut buf[(half + 1)..n_fft] {
            *c = Complex::ZERO;
        }
    }

    plan.ifft(&mut buf)
        .map_err(|_| SignalError::InvalidWindowSize(n_fft))?;
    buf.truncate(n);
    Ok(buf)
}

/// Extracts the instantaneous phase `arg(z[n]) ∈ [-π, π]` from the Hilbert
/// analytic signal.
pub fn instantaneous_phase(samples: &[f64]) -> Result<Vec<f64>, SignalError> {
    let z = analytic_signal(samples)?;
    Ok(z.into_iter().map(|c| float::atan2(c.im, c.re)).collect())
}

/// Extracts the instantaneous amplitude envelope `|z[n]|` from the Hilbert
/// analytic signal.
pub fn instantaneous_amplitude(samples: &[f64]) -> Result<Vec<f64>, SignalError> {
    let z = analytic_signal(samples)?;
    Ok(z.into_iter().map(Complex::norm).collect())
}

/// Computes the Phase-Locking Value (PLV, Lachaux et al. 1999) directly from
/// two phase series (in radians):
///
/// ```text
/// PLV = |(1 / N) Σ exp(i (φ_a[n] − φ_b[n]))| ∈ [0, 1]
/// ```
pub fn plv_from_phases(phase_a: &[f64], phase_b: &[f64]) -> Result<f64, SignalError> {
    validate_pair(phase_a, phase_b)?;
    let mut sum_c = 0.0;
    let mut sum_s = 0.0;
    for (&pa, &pb) in phase_a.iter().zip(phase_b.iter()) {
        let (s, c) = float::sin_cos(pa - pb);
        sum_c += c;
        sum_s += s;
    }
    let n = phase_a.len() as f64;
    Ok((float::sqrt(sum_c * sum_c + sum_s * sum_s) / n).clamp(0.0, 1.0))
}

/// Computes the Phase-Locking Value (PLV, Lachaux et al. 1999) between two
/// real-valued signals via their FFT Hilbert analytic signals.
///
/// Returns `1.0` for identical signals or signals with a constant phase offset,
/// and approaches `0.0` as their relative phase drifts uniformly around the
/// circle.
pub fn phase_locking_value(a: &[f64], b: &[f64]) -> Result<f64, SignalError> {
    validate_pair(a, b)?;
    let phase_a = instantaneous_phase(a)?;
    let phase_b = instantaneous_phase(b)?;
    plv_from_phases(&phase_a, &phase_b)
}

fn validate_pair(a: &[f64], b: &[f64]) -> Result<(), SignalError> {
    validate_samples(a)?;
    validate_samples(b)?;
    if a.len() != b.len() {
        return Err(SignalError::LengthMismatch {
            expected: a.len(),
            got: b.len(),
        });
    }
    Ok(())
}
