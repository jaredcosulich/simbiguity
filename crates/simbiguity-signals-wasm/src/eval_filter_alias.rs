//! Pure-Rust filter/Welch and sampling/aliasing evaluators for the signals WASM bridge.

use alloc::vec::Vec;
use core::f64::consts::TAU;

use simbiguity_core::Rng;
use simbiguity_math::float;
use simbiguity_signals::{
    alias_frequency, band_power, filtfilt, nyquist_hz, peak_frequency, robust_scale, total_power,
    welch_psd, Biquad, Cascade, SignalError,
};

/// Largest power of two `<= n` (at least 2).
pub(crate) fn largest_pow2_le(n: usize) -> usize {
    let mut p = 2usize;
    while p * 2 <= n {
        p *= 2;
    }
    p
}

/// Zero-lag Pearson correlation between equal-length slices.
pub(crate) fn pearson_r(a: &[f64], b: &[f64]) -> f64 {
    if a.is_empty() || a.len() != b.len() {
        return 0.0;
    }
    let inv_n = 1.0 / (a.len() as f64);
    let ma = a.iter().sum::<f64>() * inv_n;
    let mb = b.iter().sum::<f64>() * inv_n;
    let mut num = 0.0;
    let mut da2 = 0.0;
    let mut db2 = 0.0;
    for (&x, &y) in a.iter().zip(b.iter()) {
        let dx = x - ma;
        let dy = y - mb;
        num += dx * dy;
        da2 += dx * dx;
        db2 += dy * dy;
    }
    let den = float::sqrt(da2 * db2);
    if den <= 1e-30 {
        0.0
    } else {
        (num / den).clamp(-1.0, 1.0)
    }
}

/// Evaluates the synthetic 10 Hz alpha + 50 Hz mains hum + white noise
/// preprocessing pipeline and Welch PSDs, packing the flat `f64` output buffer.
#[allow(clippy::too_many_arguments)]
pub(crate) fn eval_filter(
    rate_hz: f64,
    hum_amp: f64,
    noise_amp: f64,
    notch_on: bool,
    notch_q: f64,
    bandpass_on: bool,
    bp_low_hz: f64,
    bp_high_hz: f64,
    zero_phase: bool,
    robust_scale_on: bool,
) -> Result<Vec<f64>, SignalError> {
    let rate = rate_hz.clamp(120.0, 500.0);
    let nyq = nyquist_hz(rate)?;
    let n_total = (float::round(4.0 * rate) as usize).clamp(512, 2048);
    let mut rng = Rng::new(0x516A_1A01);

    let mut clean = Vec::with_capacity(n_total);
    let mut raw = Vec::with_capacity(n_total);
    for i in 0..n_total {
        let t = (i as f64) / rate;
        let alpha = float::sin(TAU * 10.0 * t);
        let hum = hum_amp * float::sin(TAU * 50.0 * t + 0.4);
        let noise = if noise_amp > 0.0 {
            rng.normal() * noise_amp
        } else {
            0.0
        };
        clean.push(alpha);
        raw.push(alpha + hum + noise);
    }

    let mut stages = Vec::new();
    let mut notch_50_gain = 1.0;
    if notch_on && 50.0 < nyq {
        let q = notch_q.clamp(2.0, 60.0);
        let notch = Biquad::notch(rate, 50.0, q)?;
        notch_50_gain = notch.gain_at(50.0, rate).unwrap_or(0.0);
        stages.push(notch);
    }
    if bandpass_on {
        let lo = simbiguity_math::clamp_f64(bp_low_hz, 0.5, nyq - 2.0);
        let hi = simbiguity_math::clamp_f64(bp_high_hz, lo + 1.0, nyq - 0.5);
        let bp = Cascade::butterworth_band_pass(rate, lo, hi, 2)?;
        stages.extend(bp.stages().iter().cloned());
    }

    let cascade = Cascade::new(stages);
    let mut filtered = if cascade.stages().is_empty() {
        raw.clone()
    } else if zero_phase {
        filtfilt(&cascade, &raw)?
    } else {
        cascade.apply(&raw)?
    };

    if robust_scale_on {
        filtered = robust_scale(&filtered, Some(20.0))?;
    }

    let seg_len = largest_pow2_le((n_total / 2).min(256));
    let raw_psd = welch_psd(&raw, rate, seg_len)?;
    let filt_psd = welch_psd(&filtered, rate, seg_len)?;

    // Inspect the settled interior window (t in [1.5 s, 2.5 s]) for time-domain plot & correlation.
    let win_start = (float::round(1.5 * rate) as usize).min(n_total.saturating_sub(2));
    let win_len = (float::round(1.0 * rate) as usize)
        .min(n_total - win_start)
        .max(2);
    let win_end = win_start + win_len;

    let corr_raw = pearson_r(&clean[win_start..win_end], &raw[win_start..win_end]);
    let corr_filt = pearson_r(&clean[win_start..win_end], &filtered[win_start..win_end]);

    let raw_peak_hz = peak_frequency(&raw_psd).map_or(0.0, |(f, _)| f);
    let filt_peak_hz = peak_frequency(&filt_psd).map_or(0.0, |(f, _)| f);
    let raw_alpha_pwr = band_power(&raw_psd, 8.0, 12.0).unwrap_or(0.0);
    let filt_alpha_pwr = band_power(&filt_psd, 8.0, 12.0).unwrap_or(0.0);
    let raw_hum_pwr = band_power(&raw_psd, 48.0, 52.0).unwrap_or(0.0);
    let filt_hum_pwr = band_power(&filt_psd, 48.0, 52.0).unwrap_or(0.0);
    let raw_total_pwr = total_power(&raw_psd);
    let filt_total_pwr = total_power(&filt_psd);

    let n_bins = raw_psd.frequencies_hz.len();
    let mut out = Vec::with_capacity(14 + 3 * win_len + 3 * n_bins);
    out.push(win_len as f64);
    out.push(n_bins as f64);
    out.push(rate);
    out.push(raw_peak_hz);
    out.push(filt_peak_hz);
    out.push(raw_alpha_pwr);
    out.push(filt_alpha_pwr);
    out.push(raw_hum_pwr);
    out.push(filt_hum_pwr);
    out.push(corr_raw);
    out.push(corr_filt);
    out.push(raw_total_pwr);
    out.push(filt_total_pwr);
    out.push(notch_50_gain);

    out.extend_from_slice(&clean[win_start..win_end]);
    out.extend_from_slice(&raw[win_start..win_end]);
    out.extend_from_slice(&filtered[win_start..win_end]);
    out.extend_from_slice(&raw_psd.frequencies_hz);
    out.extend_from_slice(&raw_psd.power);
    out.extend_from_slice(&filt_psd.power);
    Ok(out)
}

/// Evaluates sampling and aliasing of a pure `tone_hz` sinusoid sampled at
/// `rate_hz`, packing the continuous true wave, aliased ghost wave, sample
/// dots, and Welch PSD.
pub(crate) fn eval_alias(tone_hz: f64, rate_hz: f64) -> Result<Vec<f64>, SignalError> {
    let tone = tone_hz.clamp(5.0, 240.0);
    let rate = rate_hz.clamp(60.0, 500.0);
    let nyq = nyquist_hz(rate)?;
    let alias_hz = alias_frequency(tone, rate)?;

    // Signed folded frequency so sin(2pi * signed_alias * t) matches every sample dot identically.
    let signed_alias = tone - float::round(tone / rate) * rate;
    let window_s = 0.10_f64;
    let n_dense = 400usize;

    let mut dense_true = Vec::with_capacity(n_dense);
    let mut dense_ghost = Vec::with_capacity(n_dense);
    for i in 0..n_dense {
        let t = window_s * (i as f64) / ((n_dense - 1) as f64);
        dense_true.push(float::sin(TAU * tone * t));
        dense_ghost.push(float::sin(TAU * signed_alias * t));
    }

    // Long sampled trace (2.0 s) for a crisp Welch spectrum.
    let n_total = (float::round(2.0 * rate) as usize).clamp(128, 2048);
    let mut sampled = Vec::with_capacity(n_total);
    let mut dots = Vec::new();
    for i in 0..n_total {
        let t = (i as f64) / rate;
        let y = float::sin(TAU * tone * t);
        sampled.push(y);
        if t <= window_s + 1e-12 {
            dots.push((t, y));
        }
    }

    let seg_len = largest_pow2_le((n_total / 2).min(256));
    let psd = welch_psd(&sampled, rate, seg_len)?;
    let psd_peak_hz = peak_frequency(&psd).map_or(0.0, |(f, _)| f);

    let n_dots = dots.len();
    let n_bins = psd.frequencies_hz.len();
    let mut out = Vec::with_capacity(8 + 2 * n_dense + 2 * n_dots + 2 * n_bins);
    out.push(n_dense as f64);
    out.push(n_dots as f64);
    out.push(n_bins as f64);
    out.push(tone);
    out.push(rate);
    out.push(nyq);
    out.push(alias_hz);
    out.push(psd_peak_hz);

    out.extend_from_slice(&dense_true);
    out.extend_from_slice(&dense_ghost);
    for (t, y) in dots {
        out.push(t);
        out.push(y);
    }
    out.extend_from_slice(&psd.frequencies_hz);
    out.extend_from_slice(&psd.power);
    Ok(out)
}
