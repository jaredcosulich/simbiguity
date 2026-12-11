//! Cortical column (Jansen–Rit) and population (Wilson–Cowan) WASM exports.

use simbiguity_core::{Seconds, Simulation};
use simbiguity_rhythms::{
    peak_frequency_hz, power_spectrum, JansenRit, JansenRitParams, RhythmsError, WilsonCowan,
    WilsonCowanParams,
};

use crate::{set_error, write_out_buf};

/// Simulates the Jansen–Rit cortical column (warm-up + recording window) and
/// computes its EEG trace (mV) and one-sided FFT power spectrum up to 40 Hz.
///
/// Output layout in `OUT_BUF`:
/// - `[0..5]`: `[peak_freq_hz, alpha_band_share, v_min_mv, v_max_mv, v_mean_mv]`
/// - `[5]`: `trace_len`
/// - next `trace_len * 2`: interleaved `[t_s, v_mv]`
/// - next `1`: `psd_len`
/// - next `psd_len * 2`: interleaved `[freq_hz, power]`
#[no_mangle]
pub unsafe extern "C" fn rhythms_cortex_eval(
    input_mean: f64,
    input_noise: f64,
    warmup_s: f64,
    duration_s: f64,
    sample_rate_hz: f64,
    seed: u64,
) -> i32 {
    if !warmup_s.is_finite() || warmup_s < 0.0 {
        return set_error(RhythmsError::InvalidParameter {
            name: "warmup_s",
            value: warmup_s,
        });
    }
    if !duration_s.is_finite() || duration_s <= 0.0 {
        return set_error(RhythmsError::InvalidParameter {
            name: "duration_s",
            value: duration_s,
        });
    }
    if !sample_rate_hz.is_finite() || sample_rate_hz <= 0.0 {
        return set_error(RhythmsError::InvalidParameter {
            name: "sample_rate_hz",
            value: sample_rate_hz,
        });
    }
    let mut params = JansenRitParams::alpha_1995();
    params.input_mean = input_mean;
    params.input_noise = input_noise;
    let mut col = match JansenRit::new(params, seed) {
        Ok(c) => c,
        Err(e) => return set_error(e),
    };

    let dt = 1.0 / sample_rate_hz;
    let warm_steps = ((warmup_s * sample_rate_hz).round().max(0.0) as usize).min(10_000);
    for _ in 0..warm_steps {
        col.step(Seconds(dt));
    }

    let n_samples = ((duration_s * sample_rate_hz).round() as usize).clamp(64, 4096);
    let mut samples = Vec::with_capacity(n_samples);
    let mut v_min = f64::INFINITY;
    let mut v_max = f64::NEG_INFINITY;
    let mut v_sum = 0.0;
    for _ in 0..n_samples {
        col.step(Seconds(dt));
        let v = col.eeg_mv();
        samples.push(v);
        if v < v_min {
            v_min = v;
        }
        if v > v_max {
            v_max = v;
        }
        v_sum += v;
    }
    let v_mean = v_sum / (n_samples as f64);

    let psd = match power_spectrum(&samples, sample_rate_hz) {
        Ok(p) => p,
        Err(e) => return set_error(e),
    };
    let peak_hz = match peak_frequency_hz(&samples, sample_rate_hz) {
        Ok(f) => f,
        Err(e) => return set_error(e),
    };

    let mut total_power = 0.0;
    let mut alpha_power = 0.0;
    let psd_display: Vec<(f64, f64)> = psd
        .into_iter()
        .filter(|&(f, _)| f <= 40.0)
        .inspect(|&(f, p)| {
            if f >= 1.0 {
                total_power += p;
                if (8.0..=12.0).contains(&f) {
                    alpha_power += p;
                }
            }
        })
        .collect();
    let alpha_share = if total_power > 1e-18 {
        alpha_power / total_power
    } else {
        0.0
    };

    // Keep up to 512 trace points for smooth 2 s+ plotting.
    let stride = (n_samples / 512).max(1);
    let mut trace = Vec::with_capacity(514);
    for (i, &v) in samples.iter().enumerate() {
        if i % stride == 0 || i + 1 == n_samples {
            trace.push((i as f64 * dt, v));
        }
    }

    let mut out = Vec::with_capacity(7 + 2 * trace.len() + 2 * psd_display.len());
    out.extend_from_slice(&[
        peak_hz,
        alpha_share,
        v_min,
        v_max,
        v_mean,
        trace.len() as f64,
    ]);
    for (t, v) in trace {
        out.push(t);
        out.push(v);
    }
    out.push(psd_display.len() as f64);
    for (f, p) in psd_display {
        out.push(f);
        out.push(p);
    }
    write_out_buf(out)
}

/// Simulates the Wilson–Cowan excitatory–inhibitory population for `duration_s`
/// seconds at step `dt`, returning `[e_final, i_final, e_min, e_max, trace_len,
/// (t, e, i)...]` in `OUT_BUF`.
#[no_mangle]
pub unsafe extern "C" fn rhythms_wilson_cowan_eval(
    p_ext: f64,
    q_ext: f64,
    duration_s: f64,
    dt: f64,
    seed: u64,
) -> i32 {
    if !duration_s.is_finite() || duration_s <= 0.0 {
        return set_error(RhythmsError::InvalidParameter {
            name: "duration_s",
            value: duration_s,
        });
    }
    if !dt.is_finite() || dt <= 0.0 {
        return set_error(RhythmsError::NonPositiveStep(dt));
    }
    let mut params = WilsonCowanParams::oscillatory();
    params.p_ext = p_ext;
    params.q_ext = q_ext;
    let mut wc = match WilsonCowan::new(params, seed) {
        Ok(w) => w,
        Err(e) => return set_error(e),
    };
    let steps = ((duration_s / dt).round() as usize).clamp(1, 20_000);
    let stride = (steps / 256).max(1);
    let mut trace = Vec::with_capacity(258);
    let mut e_min = f64::INFINITY;
    let mut e_max = f64::NEG_INFINITY;
    for step in 0..=steps {
        if step > 0 {
            wc.step(Seconds(dt));
        }
        let s = wc.state();
        if s.excitatory < e_min {
            e_min = s.excitatory;
        }
        if s.excitatory > e_max {
            e_max = s.excitatory;
        }
        if step % stride == 0 || step == steps {
            trace.push([s.time, s.excitatory, s.inhibitory]);
        }
    }
    let s = wc.state();
    let mut out = Vec::with_capacity(5 + 3 * trace.len());
    out.extend_from_slice(&[s.excitatory, s.inhibitory, e_min, e_max, trace.len() as f64]);
    for row in trace {
        out.extend_from_slice(&row);
    }
    write_out_buf(out)
}
