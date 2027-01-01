//! Oscillatory modal time-series recording, zero-crossing detection, and
//! half-cycle peak envelope extraction for damped/growing Turing modes.

use simbiguity_morphogenesis::Pattern;

use super::project_x_mode;

/// Steps `pat` `steps` times with time step `dt`, recording the projected
/// activator modal amplitude `δu_m(t_n)` at `n = 0..=steps`.
pub fn record_x_mode_u_trace(pat: &mut Pattern, mode_m: usize, dt: f64, steps: usize) -> Vec<f64> {
    let mut trace = Vec::with_capacity(steps + 1);
    trace.push(project_x_mode(pat, mode_m).0);
    for _ in 0..steps {
        pat.step_dt(dt).expect("valid ADI step");
        trace.push(project_x_mode(pat, mode_m).0);
    }
    trace
}

/// Returns linearly interpolated sign-change zero-crossing times `t_i` for a
/// uniformly sampled signal `trace` spaced by `dt`.
pub fn find_zero_crossings(trace: &[f64], dt: f64) -> Vec<f64> {
    let mut crossings = Vec::new();
    for (i, w) in trace.windows(2).enumerate() {
        let a = w[0];
        let b = w[1];
        if (a > 0.0 && b <= 0.0) || (a < 0.0 && b >= 0.0) {
            let frac = a / (a - b);
            crossings.push(((i as f64) + frac) * dt);
        }
    }
    crossings
}

/// Extracts `(peak_times, peak_log_amplitudes)` by locating the maximum
/// `|trace[idx]|` inside each half-cycle interval bounded by consecutive
/// entries of `crossings`.
pub fn half_cycle_peak_envelope(trace: &[f64], crossings: &[f64], dt: f64) -> (Vec<f64>, Vec<f64>) {
    let mut peak_ts = Vec::new();
    let mut peak_log_amps = Vec::new();
    if trace.is_empty() || crossings.len() < 2 {
        return (peak_ts, peak_log_amps);
    }
    let last_idx = trace.len() - 1;
    for w in crossings.windows(2) {
        let start = (w[0] / dt).ceil() as usize;
        let end = ((w[1] / dt).floor() as usize).min(last_idx);
        if end <= start + 2 {
            continue;
        }
        let mut best_i = start;
        let mut best_v = trace[start].abs();
        for (idx, &val) in trace.iter().enumerate().take(end + 1).skip(start + 1) {
            if val.abs() > best_v {
                best_v = val.abs();
                best_i = idx;
            }
        }
        if best_v > 0.0 {
            peak_ts.push((best_i as f64) * dt);
            peak_log_amps.push(best_v.ln());
        }
    }
    (peak_ts, peak_log_amps)
}
