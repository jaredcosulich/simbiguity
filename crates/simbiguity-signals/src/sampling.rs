//! Sampling, Nyquist frequency, aliasing, and windowed-sinc resampling.

use alloc::vec::Vec;
use core::f64::consts::{PI, TAU};

use simbiguity_math::float;

use crate::error::{validate_rate, validate_samples, SignalError};

/// Half-width (in input samples / zero crossings) of the windowed-sinc kernel.
const SINC_HALF_WIDTH: usize = 16;

/// Returns the Nyquist frequency (`rate_hz / 2`) for a uniform sampling rate.
pub fn nyquist_hz(rate_hz: f64) -> Result<f64, SignalError> {
    validate_rate(rate_hz)
}

/// Returns the apparent frequency in `[0, rate_hz / 2]` of a pure sinusoid at
/// `freq_hz` sampled uniformly at `rate_hz`.
///
/// A frequency above Nyquist folds back into the baseband: for example, a
/// 130 Hz tone sampled at 200 Hz aliases to 70 Hz.
pub fn alias_frequency(freq_hz: f64, rate_hz: f64) -> Result<f64, SignalError> {
    let _nyq = validate_rate(rate_hz)?;
    if !freq_hz.is_finite() {
        return Err(SignalError::InvalidParameter("frequency must be finite"));
    }
    let f = float::abs(freq_hz);
    let k = float::round(f / rate_hz);
    Ok(float::abs(f - k * rate_hz))
}

/// Generates `count` samples of `amplitude * sin(2π * freq_hz * t + phase_rad)`
/// sampled at `rate_hz`.
pub fn sample_sine(
    freq_hz: f64,
    amplitude: f64,
    phase_rad: f64,
    rate_hz: f64,
    count: usize,
) -> Result<Vec<f64>, SignalError> {
    let _nyq = validate_rate(rate_hz)?;
    if !freq_hz.is_finite() || !amplitude.is_finite() || !phase_rad.is_finite() {
        return Err(SignalError::InvalidParameter(
            "sine parameters must be finite",
        ));
    }
    if count == 0 {
        return Err(SignalError::EmptySignal);
    }
    let step = TAU * freq_hz / rate_hz;
    let mut out = Vec::with_capacity(count);
    for n in 0..count {
        out.push(amplitude * float::sin(step * (n as f64) + phase_rad));
    }
    Ok(out)
}

/// Resamples a uniformly sampled signal from `from_rate_hz` to `to_rate_hz`
/// using an anti-aliased Hann-windowed sinc interpolation kernel.
///
/// When downsampling (`to_rate_hz < from_rate_hz`), the sinc lobe widens by
/// `from_rate_hz / to_rate_hz` to attenuate frequencies above the new Nyquist
/// limit before decimation. Each output sample's weights are normalised so
/// constant (DC) signals are preserved exactly.
pub fn resample(
    samples: &[f64],
    from_rate_hz: f64,
    to_rate_hz: f64,
) -> Result<Vec<f64>, SignalError> {
    validate_samples(samples)?;
    let _ = validate_rate(from_rate_hz)?;
    let _ = validate_rate(to_rate_hz)?;

    if float::abs(from_rate_hz - to_rate_hz) <= 1e-12 * from_rate_hz {
        return Ok(samples.to_vec());
    }

    let n_in = samples.len();
    let ratio = to_rate_hz / from_rate_hz;
    let n_out = (float::round((n_in as f64) * ratio) as usize).max(1);
    if n_in == 1 {
        return Ok(alloc::vec![samples[0]; n_out]);
    }

    // Anti-aliasing bandwidth scale: 1.0 when upsampling, < 1.0 when downsampling.
    let cutoff = if ratio < 1.0 { ratio } else { 1.0 };
    let support = (SINC_HALF_WIDTH as f64) / cutoff;
    let inv_ratio = from_rate_hz / to_rate_hz;
    let max_idx = (n_in - 1) as isize;

    let mut out = Vec::with_capacity(n_out);
    for m in 0..n_out {
        let center = (m as f64) * inv_ratio;
        let left = float::floor(center - support) as isize;
        let right = float::floor(center + support) as isize + 1;

        let mut acc = 0.0;
        let mut weight_sum = 0.0;
        for idx in left..=right {
            let d = center - (idx as f64);
            if float::abs(d) > support {
                continue;
            }
            let x = d * cutoff;
            let sinc = if float::abs(x) < 1e-12 {
                1.0
            } else {
                let px = PI * x;
                float::sin(px) / px
            };
            // Hann window over [-support, +support].
            let win = 0.5 * (1.0 + float::cos(PI * d / support));
            let w = sinc * win;
            let clamped = idx.clamp(0, max_idx) as usize;
            acc += w * samples[clamped];
            weight_sum += w;
        }
        if float::abs(weight_sum) > 1e-15 {
            out.push(acc / weight_sum);
        } else {
            let nearest = (float::round(center) as isize).clamp(0, max_idx) as usize;
            out.push(samples[nearest]);
        }
    }
    Ok(out)
}
