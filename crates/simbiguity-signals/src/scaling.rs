//! Robust per-channel scaling (median, interquartile range, and clipping),
//! matching the preprocessing pipeline of Meta FAIR's Universal Brain Model.

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_math::float;

use crate::error::{validate_samples, SignalError};

/// Returns the linear-interpolation quantile `q ∈ [0.0, 1.0]` of `samples`
/// (R-7 / NumPy default definition).
pub fn quantile(samples: &[f64], q: f64) -> Result<f64, SignalError> {
    validate_samples(samples)?;
    if !q.is_finite() || !(0.0..=1.0).contains(&q) {
        return Err(SignalError::InvalidParameter(
            "quantile q must lie in [0.0, 1.0]",
        ));
    }
    let mut sorted = samples.to_vec();
    sorted.sort_by(f64::total_cmp);
    Ok(quantile_sorted(&sorted, q))
}

/// Returns the sample median (50th percentile) of `samples`.
pub fn median(samples: &[f64]) -> Result<f64, SignalError> {
    quantile(samples, 0.5)
}

/// Returns the interquartile range (`Q3 − Q1`, 75th minus 25th percentile) of
/// `samples`.
pub fn iqr(samples: &[f64]) -> Result<f64, SignalError> {
    validate_samples(samples)?;
    let mut sorted = samples.to_vec();
    sorted.sort_by(f64::total_cmp);
    Ok(quantile_sorted(&sorted, 0.75) - quantile_sorted(&sorted, 0.25))
}

/// Centres `samples` by their median, divides by their interquartile range
/// (`IQR`), and optionally clips every output sample to `[-limit, +limit]`.
///
/// With `clip_limit = Some(20.0)` this implements the Universal Brain Model's
/// per-channel robust scaler: outlier spikes are clamped to `±20` without
/// pulling the scale of the bulk signal. A constant signal (`IQR == 0`) maps
/// cleanly to zeros.
pub fn robust_scale(samples: &[f64], clip_limit: Option<f64>) -> Result<Vec<f64>, SignalError> {
    validate_samples(samples)?;
    if let Some(limit) = clip_limit {
        if !limit.is_finite() || limit <= 0.0 {
            return Err(SignalError::InvalidParameter(
                "clip_limit must be positive and finite",
            ));
        }
    }

    let mut sorted = samples.to_vec();
    sorted.sort_by(f64::total_cmp);
    let med = quantile_sorted(&sorted, 0.5);
    let scale = quantile_sorted(&sorted, 0.75) - quantile_sorted(&sorted, 0.25);

    if scale <= 1e-12 {
        return Ok(vec![0.0; samples.len()]);
    }

    let inv_scale = 1.0 / scale;
    let mut out = Vec::with_capacity(samples.len());
    for &x in samples {
        let mut v = (x - med) * inv_scale;
        if let Some(limit) = clip_limit {
            v = simbiguity_math::clamp_f64(v, -limit, limit);
        }
        out.push(v);
    }
    Ok(out)
}

fn quantile_sorted(sorted: &[f64], q: f64) -> f64 {
    let n = sorted.len();
    if n == 1 {
        return sorted[0];
    }
    let pos = q * ((n - 1) as f64);
    let lo = float::floor(pos) as usize;
    let hi = (lo + 1).min(n - 1);
    let frac = pos - (lo as f64);
    sorted[lo] + frac * (sorted[hi] - sorted[lo])
}
