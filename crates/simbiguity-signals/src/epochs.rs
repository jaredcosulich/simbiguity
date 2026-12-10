//! Event-locked epoch extraction, baseline correction, and trial averaging.

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_math::float;

use crate::error::{validate_rate, validate_samples, SignalError};

/// Cuts equal-length epochs `[t - pre_s, t + post_s)` around each event time
/// (in seconds) that fits completely inside `samples`.
///
/// Events whose window would extend before sample `0` or past `samples.len()`
/// are skipped; if no valid epoch fits, returns [`SignalError::InvalidEpoch`].
pub fn extract_epochs(
    samples: &[f64],
    rate_hz: f64,
    event_times_s: &[f64],
    pre_s: f64,
    post_s: f64,
) -> Result<Vec<Vec<f64>>, SignalError> {
    validate_samples(samples)?;
    let _nyq = validate_rate(rate_hz)?;
    if !pre_s.is_finite() || !post_s.is_finite() || pre_s < 0.0 || post_s < 0.0 {
        return Err(SignalError::InvalidEpoch {
            reason: "pre_s and post_s must be finite and non-negative",
        });
    }
    let pre_samples = float::round(pre_s * rate_hz) as usize;
    let post_samples = float::round(post_s * rate_hz) as usize;
    if pre_samples + post_samples == 0 {
        return Err(SignalError::InvalidEpoch {
            reason: "epoch length must be at least one sample",
        });
    }
    let mut indices = Vec::with_capacity(event_times_s.len());
    for &t in event_times_s {
        if !t.is_finite() {
            return Err(SignalError::InvalidParameter("event times must be finite"));
        }
        let idx = float::round(t * rate_hz) as isize;
        if idx >= 0 {
            indices.push(idx as usize);
        }
    }
    extract_epochs_samples(samples, &indices, pre_samples, post_samples)
}

/// Cuts equal-length epochs `[idx - pre_samples .. idx + post_samples]` around
/// each sample index that fits completely inside `samples`.
pub fn extract_epochs_samples(
    samples: &[f64],
    event_indices: &[usize],
    pre_samples: usize,
    post_samples: usize,
) -> Result<Vec<Vec<f64>>, SignalError> {
    validate_samples(samples)?;
    let epoch_len = pre_samples.saturating_add(post_samples);
    if epoch_len == 0 {
        return Err(SignalError::InvalidEpoch {
            reason: "epoch length must be at least one sample",
        });
    }
    let n = samples.len();
    let mut out = Vec::new();
    for &idx in event_indices {
        if idx < pre_samples {
            continue;
        }
        let start = idx - pre_samples;
        let end = start.saturating_add(epoch_len);
        if end <= n {
            out.push(samples[start..end].to_vec());
        }
    }
    if out.is_empty() {
        return Err(SignalError::InvalidEpoch {
            reason: "no event window fits inside the signal",
        });
    }
    Ok(out)
}

/// Subtracts the mean of the first `baseline_samples` samples from every
/// sample in `epoch`.
pub fn baseline_correct(epoch: &[f64], baseline_samples: usize) -> Result<Vec<f64>, SignalError> {
    validate_samples(epoch)?;
    if baseline_samples == 0 || baseline_samples > epoch.len() {
        return Err(SignalError::InvalidEpoch {
            reason: "baseline_samples must lie in 1..=epoch.len()",
        });
    }
    let mean = epoch[..baseline_samples].iter().sum::<f64>() / (baseline_samples as f64);
    Ok(epoch.iter().map(|&x| x - mean).collect())
}

/// Computes the sample-wise arithmetic mean across a non-empty slice of
/// equal-length trials.
///
/// For uncorrelated zero-mean noise of standard deviation `σ`, averaging `N`
/// trials shrinks the noise RMS to `σ / √N`.
pub fn average_epochs<S: AsRef<[f64]>>(epochs: &[S]) -> Result<Vec<f64>, SignalError> {
    if epochs.is_empty() {
        return Err(SignalError::EmptySignal);
    }
    let len = epochs[0].as_ref().len();
    if len == 0 {
        return Err(SignalError::EmptySignal);
    }
    let mut acc = vec![0.0_f64; len];
    for epoch in epochs {
        let slice = epoch.as_ref();
        if slice.len() != len {
            return Err(SignalError::LengthMismatch {
                expected: len,
                got: slice.len(),
            });
        }
        validate_samples(slice)?;
        for (slot, &val) in acc.iter_mut().zip(slice.iter()) {
            *slot += val;
        }
    }
    let inv_n = 1.0 / (epochs.len() as f64);
    for slot in &mut acc {
        *slot *= inv_n;
    }
    Ok(acc)
}

/// Root-mean-square amplitude `√(mean(x²))` of a signal.
pub fn rms(samples: &[f64]) -> Result<f64, SignalError> {
    validate_samples(samples)?;
    let sum_sq: f64 = samples.iter().map(|&x| x * x).sum();
    Ok(float::sqrt(sum_sq / (samples.len() as f64)))
}
