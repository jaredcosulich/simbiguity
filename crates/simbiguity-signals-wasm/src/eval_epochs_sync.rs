//! Pure-Rust trial-averaging and synchrony evaluators for the signals WASM bridge.

use alloc::vec::Vec;
use core::f64::consts::{PI, TAU};

use simbiguity_core::Rng;
use simbiguity_math::float;
use simbiguity_signals::{
    average_epochs, baseline_correct, coherence, cross_correlation, instantaneous_phase,
    phase_locking_value, rms, SignalError,
};

/// Evaluates event-locked trial averaging of an evoked bump buried in white
/// noise, packing 1-trial, 10-trial, and N-trial averages plus the empirical
/// `1 / sqrt(N)` noise-shrinkage curve.
pub(crate) fn eval_epochs(
    num_trials: u32,
    noise_amp: f64,
    seed: u32,
) -> Result<Vec<f64>, SignalError> {
    let n_trials = (num_trials as usize).clamp(1, 200);
    let sigma = noise_amp.clamp(0.1, 6.0);
    let rate = 200.0;
    let baseline_len = 40usize; // -0.2 s .. 0.0 s
    let epoch_len = 160usize; // -0.2 s .. +0.6 s

    // Evoked response: N100 dip (-0.35 at 0.12 s) + P300 bump (+1.0 at 0.30 s).
    let mut true_erp = Vec::with_capacity(epoch_len);
    for i in 0..epoch_len {
        let t = ((i as isize) - (baseline_len as isize)) as f64 / rate;
        let erp = if t <= 0.0 {
            0.0
        } else {
            let n100 = -0.35 * float::exp(-((t - 0.12) * (t - 0.12)) / (2.0 * 0.022 * 0.022));
            let p300 = 1.0 * float::exp(-((t - 0.30) * (t - 0.30)) / (2.0 * 0.055 * 0.055));
            n100 + p300
        };
        true_erp.push(erp);
    }

    let max_k = 200usize;
    let mut rng = Rng::new((seed as u64).wrapping_add(0xE90C_0001));
    let mut trials = Vec::with_capacity(max_k);
    let mut noise_trials = Vec::with_capacity(max_k);
    for _ in 0..max_k {
        let dc_offset = rng.normal() * 0.8;
        let mut raw_trial = Vec::with_capacity(epoch_len);
        let mut raw_noise = Vec::with_capacity(epoch_len);
        for &erp_val in &true_erp {
            let n = rng.normal() * sigma;
            raw_trial.push(erp_val + n + dc_offset);
            raw_noise.push(n);
        }
        let corrected = baseline_correct(&raw_trial, baseline_len)?;
        trials.push(corrected);
        noise_trials.push(raw_noise);
    }

    let trial_1 = trials[0].clone();
    let avg_10 = average_epochs(&trials[..10])?;
    let avg_n = average_epochs(&trials[..n_trials])?;

    let noise_1_rms = rms(&noise_trials[0]).unwrap_or(0.0);
    let noise_10 = average_epochs(&noise_trials[..10]).unwrap_or_default();
    let noise_10_rms = rms(&noise_10).unwrap_or(0.0);
    let noise_n = average_epochs(&noise_trials[..n_trials]).unwrap_or_default();
    let noise_n_rms = rms(&noise_n).unwrap_or(0.0);
    let theoretical_rms = sigma / float::sqrt(n_trials as f64);

    let peak_signal = 1.0_f64;
    let single_snr = if noise_1_rms > 1e-12 {
        peak_signal / noise_1_rms
    } else {
        0.0
    };
    let avg_snr = if noise_n_rms > 1e-12 {
        peak_signal / noise_n_rms
    } else {
        0.0
    };

    let ks = [1usize, 2, 5, 10, 20, 50, 100, 200];
    let mut curve = Vec::with_capacity(ks.len() * 3);
    for &k in &ks {
        let avg_noise_k = average_epochs(&noise_trials[..k])?;
        let measured = rms(&avg_noise_k).unwrap_or(0.0);
        let theory = sigma / float::sqrt(k as f64);
        curve.push(k as f64);
        curve.push(measured);
        curve.push(theory);
    }

    let mut out = Vec::with_capacity(10 + 4 * epoch_len + curve.len());
    out.push(epoch_len as f64);
    out.push(baseline_len as f64);
    out.push(n_trials as f64);
    out.push(sigma);
    out.push(noise_1_rms);
    out.push(noise_10_rms);
    out.push(noise_n_rms);
    out.push(theoretical_rms);
    out.push(single_snr);
    out.push(avg_snr);

    out.extend_from_slice(&true_erp);
    out.extend_from_slice(&trial_1);
    out.extend_from_slice(&avg_10);
    out.extend_from_slice(&avg_n);
    out.extend_from_slice(&curve);
    Ok(out)
}

/// Evaluates synchrony between two 10 Hz oscillations with configurable
/// frequency detune, static phase offset, slow phase drift, and independent
/// noise, packing PLV, phase differences, Welch coherence, and cross-correlation.
pub(crate) fn eval_sync(
    detune_hz: f64,
    phase_offset_deg: f64,
    noise_amp: f64,
    drift_strength: f64,
) -> Result<Vec<f64>, SignalError> {
    let rate = 200.0;
    let n = 512usize; // power of two -> exact Hilbert analytic signal without zero-pad seam
    let detune = detune_hz.clamp(-2.0, 2.0);
    let offset_rad = phase_offset_deg.clamp(-180.0, 180.0) * (PI / 180.0);
    let sigma = noise_amp.clamp(0.0, 2.0);
    let drift = drift_strength.clamp(0.0, 4.0);

    let mut rng = Rng::new(0x516A_57AC);
    let mut a = Vec::with_capacity(n);
    let mut b = Vec::with_capacity(n);
    for i in 0..n {
        let t = (i as f64) / rate;
        let na = if sigma > 0.0 {
            rng.normal() * sigma
        } else {
            0.0
        };
        let nb = if sigma > 0.0 {
            rng.normal() * sigma
        } else {
            0.0
        };
        let phi_drift = drift * float::sin(TAU * 0.45 * t);
        a.push(float::sin(TAU * 10.0 * t) + na);
        b.push(float::sin(TAU * (10.0 + detune) * t + offset_rad + phi_drift) + nb);
    }

    let plv = phase_locking_value(&a, &b)?;
    let phase_a = instantaneous_phase(&a)?;
    let phase_b = instantaneous_phase(&b)?;

    // Collect 96 interior phase-difference angles and their circular mean.
    let mut dphis = Vec::with_capacity(96);
    let mut sum_c = 0.0;
    let mut sum_s = 0.0;
    for i in (32..416).step_by(4) {
        let d = phase_b[i] - phase_a[i];
        let (s, c) = float::sin_cos(d);
        sum_c += c;
        sum_s += s;
        dphis.push(float::atan2(s, c));
    }
    let mean_dphi_deg = float::atan2(sum_s, sum_c) * (180.0 / PI);

    let coh = coherence(&a, &b, rate, 128)?;
    let coh_at_10hz = coh
        .frequencies_hz
        .iter()
        .zip(coh.values.iter())
        .min_by(|(fa, _), (fb, _)| float::abs(**fa - 10.0).total_cmp(&float::abs(**fb - 10.0)))
        .map_or(0.0, |(_, &v)| v);

    let xcorr = cross_correlation(&a, &b, 20)?;
    let (best_lag, best_corr) = xcorr
        .iter()
        .copied()
        .max_by(|(_, r1), (_, r2)| r1.total_cmp(r2))
        .unwrap_or((0, 0.0));
    let best_lag_ms = (best_lag as f64) * 1000.0 / rate;

    let n_trace = 200usize; // 1.0 s display window
    let n_phase = dphis.len();
    let n_coh = coh.frequencies_hz.len();
    let n_xcorr = xcorr.len();

    let mut out = Vec::with_capacity(10 + 2 * n_trace + n_phase + 2 * n_coh + 2 * n_xcorr);
    out.push(n_trace as f64);
    out.push(n_phase as f64);
    out.push(n_coh as f64);
    out.push(n_xcorr as f64);
    out.push(plv);
    out.push(coh_at_10hz);
    out.push(best_corr);
    out.push(best_lag_ms);
    out.push(mean_dphi_deg);
    out.push(rate);

    out.extend_from_slice(&a[..n_trace]);
    out.extend_from_slice(&b[..n_trace]);
    out.extend_from_slice(&dphis);
    out.extend_from_slice(&coh.frequencies_hz);
    out.extend_from_slice(&coh.values);
    for (lag, r) in xcorr {
        out.push((lag as f64) * 1000.0 / rate);
        out.push(r);
    }
    Ok(out)
}
