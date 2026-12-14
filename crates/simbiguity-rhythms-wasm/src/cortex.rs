//! Cortical column (Jansen–Rit) and population (Wilson–Cowan) WASM exports.

use simbiguity_core::{Seconds, Simulation};
use simbiguity_rhythms::{
    JansenRit, JansenRitParams, RhythmsError, WilsonCowan, WilsonCowanParams,
};
use simbiguity_signals::{default_welch_segment_len, peak_frequency, welch_psd};

use crate::{set_error, write_out_buf};

fn validate_cortex_args(
    warmup_s: f64,
    duration_s: f64,
    sample_rate_hz: f64,
) -> Result<(), RhythmsError> {
    if !warmup_s.is_finite() || warmup_s < 0.0 {
        return Err(RhythmsError::InvalidParameter {
            name: "warmup_s",
            value: warmup_s,
        });
    }
    if !duration_s.is_finite() || duration_s <= 0.0 {
        return Err(RhythmsError::InvalidParameter {
            name: "duration_s",
            value: duration_s,
        });
    }
    if !sample_rate_hz.is_finite() || sample_rate_hz <= 0.0 {
        return Err(RhythmsError::InvalidParameter {
            name: "sample_rate_hz",
            value: sample_rate_hz,
        });
    }
    Ok(())
}

fn record_cortex_trace(
    col: &mut JansenRit,
    warmup_s: f64,
    duration_s: f64,
    sample_rate_hz: f64,
) -> (Vec<f64>, f64, f64, f64) {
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
    (samples, v_min, v_max, v_mean)
}

fn pack_cortex_trace(samples: &[f64], dt: f64, v_min: f64, v_max: f64, v_mean: f64) -> Vec<f64> {
    let n_samples = samples.len();
    let stride = (n_samples / 512).max(1);
    let mut out = Vec::with_capacity(7 + 1028 + 256);
    out.extend_from_slice(&[0.0, 0.0, v_min, v_max, v_mean, 0.0]);
    let mut trace_count = 0usize;
    for (i, &v) in samples.iter().enumerate() {
        if i % stride == 0 || i + 1 == n_samples {
            out.push(i as f64 * dt);
            out.push(v);
            trace_count += 1;
        }
    }
    out[5] = trace_count as f64;
    out
}

fn append_cortex_spectrum(
    out: &mut Vec<f64>,
    samples: &mut [f64],
    v_mean: f64,
    sample_rate_hz: f64,
) -> Result<(), RhythmsError> {
    for v in samples.iter_mut() {
        *v -= v_mean;
    }
    let seg_len = default_welch_segment_len(samples.len());
    let mut psd =
        welch_psd(samples, sample_rate_hz, seg_len).map_err(|_| RhythmsError::EmptyNetwork)?;
    if let Some(dc) = psd.power.first_mut() {
        *dc = 0.0;
    }
    out[0] = peak_frequency(&psd).map_or(0.0, |(f, _)| f);

    let psd_len_idx = out.len();
    out.push(0.0);
    let mut psd_count = 0usize;
    let mut total_power = 0.0;
    let mut alpha_power = 0.0;
    for i in 0..psd.frequencies_hz.len() {
        let f = psd.frequencies_hz[i];
        if f <= 40.0 {
            let p = psd.power[i];
            if f >= 1.0 {
                total_power += p;
                if (8.0..=12.0).contains(&f) {
                    alpha_power += p;
                }
            }
            out.push(f);
            out.push(p);
            psd_count += 1;
        }
    }
    out[1] = if total_power > 1e-18 {
        alpha_power / total_power
    } else {
        0.0
    };
    out[psd_len_idx] = psd_count as f64;
    Ok(())
}

/// Simulates the Jansen–Rit cortical column (warm-up + recording window) and
/// computes its EEG trace (mV) and one-sided Welch power spectrum up to 40 Hz
/// via `simbiguity-signals`.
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
    if let Err(e) = validate_cortex_args(warmup_s, duration_s, sample_rate_hz) {
        return set_error(e);
    }
    let mut params = JansenRitParams::alpha_1995();
    params.input_mean = input_mean;
    params.input_noise = input_noise;
    let mut col = match JansenRit::new(params, seed) {
        Ok(c) => c,
        Err(e) => return set_error(e),
    };

    let (mut samples, v_min, v_max, v_mean) =
        record_cortex_trace(&mut col, warmup_s, duration_s, sample_rate_hz);
    let mut out = pack_cortex_trace(&samples, 1.0 / sample_rate_hz, v_min, v_max, v_mean);
    if let Err(e) = append_cortex_spectrum(&mut out, &mut samples, v_mean, sample_rate_hz) {
        return set_error(e);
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

#[cfg(test)]
mod tests {
    use core::f64::consts::TAU;

    use super::*;

    /// Cortex argument validation rejects negative or non-finite warmups and non-positive durations or sample rates.
    #[test]
    fn cortex_arg_validation_rejects_bad_inputs() {
        assert!(validate_cortex_args(0.0, 2.0, 250.0).is_ok());
        assert!(validate_cortex_args(1.5, 4.096, 250.0).is_ok());
        assert!(matches!(
            validate_cortex_args(-0.1, 2.0, 250.0),
            Err(RhythmsError::InvalidParameter {
                name: "warmup_s",
                ..
            })
        ));
        assert!(matches!(
            validate_cortex_args(f64::NAN, 2.0, 250.0),
            Err(RhythmsError::InvalidParameter {
                name: "warmup_s",
                ..
            })
        ));
        assert!(matches!(
            validate_cortex_args(1.0, 0.0, 250.0),
            Err(RhythmsError::InvalidParameter {
                name: "duration_s",
                ..
            })
        ));
        assert!(matches!(
            validate_cortex_args(1.0, f64::INFINITY, 250.0),
            Err(RhythmsError::InvalidParameter {
                name: "duration_s",
                ..
            })
        ));
        assert!(matches!(
            validate_cortex_args(1.0, 2.0, 0.0),
            Err(RhythmsError::InvalidParameter {
                name: "sample_rate_hz",
                ..
            })
        ));
        assert!(matches!(
            validate_cortex_args(1.0, 2.0, -250.0),
            Err(RhythmsError::InvalidParameter {
                name: "sample_rate_hz",
                ..
            })
        ));
    }

    /// Recording a cortex trace clamps short sample counts to the minimum floor, computes min/mean/max statistics, and advances simulation time.
    #[test]
    fn cortex_trace_recording_bounds_and_stats() {
        let mut col = JansenRit::alpha(42);
        let (samples, v_min, v_max, v_mean) = record_cortex_trace(&mut col, 0.5, 0.05, 250.0);
        assert_eq!(samples.len(), 64);
        assert!(v_min <= v_mean && v_mean <= v_max);
        assert!(v_max > v_min);
        assert!(col.state().time > 0.7);
    }

    /// Packing a cortex trace writes the summary header fields and decimates long recordings to at most 513 points while keeping the final sample.
    #[test]
    fn cortex_trace_packing_header_and_decimation() {
        let samples: Vec<f64> = (0..1024).map(|i| i as f64 * 0.5).collect();
        let out = pack_cortex_trace(&samples, 0.004, 0.0, 511.5, 255.75);
        assert_eq!(out[2], 0.0);
        assert_eq!(out[3], 511.5);
        assert_eq!(out[4], 255.75);
        let count = out[5] as usize;
        assert!((512..=513).contains(&count), "decimated count {count}");
        assert_eq!(out.len(), 6 + 2 * count);
        // Final sample is always preserved.
        assert_eq!(out[out.len() - 1], 511.5);
    }

    /// Appending a cortex spectrum removes DC offset, recovers a 10 Hz peak with near-unity alpha share, and handles flat or single-sample traces safely.
    #[test]
    fn cortex_spectrum_append_peak_alpha_and_edge_cases() {
        let fs = 256.0;
        let mut sine: Vec<f64> = (0..1024)
            .map(|i| 50.0 + 2.0 * (TAU * 10.0 * (i as f64) / fs).sin())
            .collect();
        let v_mean = sine.iter().sum::<f64>() / sine.len() as f64;
        let mut out = pack_cortex_trace(&sine, 1.0 / fs, 48.0, 52.0, v_mean);
        let trace_end = out.len();
        append_cortex_spectrum(&mut out, &mut sine, v_mean, fs).expect("valid spectrum");
        assert!((out[0] - 10.0).abs() < 1e-9, "peak {}", out[0]);
        assert!(out[1] > 0.99, "pure 10 Hz alpha share {}", out[1]);
        let psd_len = out[trace_end] as usize;
        assert!(psd_len > 0);
        assert_eq!(out.len(), trace_end + 1 + 2 * psd_len);
        // All serialized bins stay at or below 40 Hz.
        for k in 0..psd_len {
            assert!(out[trace_end + 1 + 2 * k] <= 40.0);
        }

        // Constant trace has zero total power and reports 0.0 alpha share without NaN.
        let mut flat = vec![5.0; 128];
        let mut flat_out = pack_cortex_trace(&flat, 1.0 / fs, 5.0, 5.0, 5.0);
        append_cortex_spectrum(&mut flat_out, &mut flat, 5.0, fs).expect("flat spectrum");
        assert_eq!(flat_out[1], 0.0);
        assert!(flat_out[0].is_finite());

        // Single-sample trace cannot form a valid Welch segment.
        let mut tiny = vec![1.0];
        let mut tiny_out = vec![0.0; 6];
        assert_eq!(
            append_cortex_spectrum(&mut tiny_out, &mut tiny, 1.0, fs),
            Err(RhythmsError::EmptyNetwork)
        );
    }
}
