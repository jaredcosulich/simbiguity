//! WebAssembly browser bridge for `simbiguity-hemodynamics`.
//!
//! Exports a flat C ABI (`hemodynamics_*`) with zero external dependencies,
//! consumed by `site/js/engines/hemodynamics.js`.
#![deny(missing_docs)]
#![allow(static_mut_refs)]
#![allow(clippy::missing_safety_doc)]

use core::slice;
use simbiguity_core::{Seconds, Simulation};
use simbiguity_hemodynamics::{
    Balloon, BalloonInput, BalloonParams, CardiacWave, HemodynamicsError, Hrf, NeuralBlock,
    NeuralEvent, Windkessel, WindkesselParams,
};
use simbiguity_math::float;

mod determinism;
#[cfg(test)]
mod error_tests;

static mut OUT_BUF: Vec<f64> = Vec::new();
static mut METRICS_BUF: [f64; 5] = [0.0; 5];
static mut LAST_ERROR: String = String::new();

fn write_hemodynamics_error(out: &mut String, err: HemodynamicsError) {
    out.clear();
    match err {
        HemodynamicsError::NonPositiveTimeConstant { name, .. } => {
            out.push_str("time constant `");
            out.push_str(name);
            out.push_str("` must be positive and finite");
        }
        HemodynamicsError::NonPositiveVolume(_) => {
            out.push_str("volume must be positive and finite")
        }
        HemodynamicsError::NonPositiveStep(_) => {
            out.push_str("time step must be positive and finite")
        }
        HemodynamicsError::StepExceedsLimit { .. } => {
            out.push_str("time step exceeds stable RK4 limit")
        }
        HemodynamicsError::NonPositiveParameter { name, .. } => {
            out.push_str("parameter `");
            out.push_str(name);
            out.push_str("` must be positive and finite");
        }
        HemodynamicsError::NegativeParameter { name, .. } => {
            out.push_str("parameter `");
            out.push_str(name);
            out.push_str("` must be non-negative and finite");
        }
        HemodynamicsError::InvalidExtractionFraction(_) => {
            out.push_str("extraction fraction must lie inside (0, 1)")
        }
        HemodynamicsError::NonFiniteInput => out.push_str("input contains NaN or infinity"),
        HemodynamicsError::EmptySignal => {
            out.push_str("signal or kernel must contain at least one sample")
        }
        HemodynamicsError::SingularSystem => {
            out.push_str("deconvolution system is singular; increase lambda")
        }
    }
}

fn set_error(err: HemodynamicsError) -> i32 {
    unsafe {
        write_hemodynamics_error(&mut LAST_ERROR, err);
    }
    -1
}

/// Browser ABI version spoken by this bridge (`hemodynamics_abi_version`).
pub const ABI_VERSION: u32 = 1;

/// Browser ABI version spoken by this bridge (`1`).
#[no_mangle]
pub extern "C" fn hemodynamics_abi_version() -> u32 {
    ABI_VERSION
}

/// Pointer to the UTF-8 error message from the last failed call.
#[no_mangle]
pub unsafe extern "C" fn hemodynamics_last_error_ptr() -> *const u8 {
    LAST_ERROR.as_ptr()
}

/// Byte length of the UTF-8 error message from the last failed call.
#[no_mangle]
pub unsafe extern "C" fn hemodynamics_last_error_len() -> usize {
    LAST_ERROR.len()
}

/// Allocates a buffer of `len` `f64` values in WASM linear memory for JS inputs.
#[no_mangle]
pub extern "C" fn hemodynamics_alloc_f64(len: usize) -> *mut f64 {
    let mut buf = vec![0.0_f64; len];
    let ptr = buf.as_mut_ptr();
    core::mem::forget(buf);
    ptr
}

/// Frees a buffer previously allocated with [`hemodynamics_alloc_f64`].
#[no_mangle]
pub unsafe extern "C" fn hemodynamics_free_f64(ptr: *mut f64, len: usize) {
    if !ptr.is_null() {
        let _ = Vec::from_raw_parts(ptr, len, len);
    }
}

/// Pointer to the most recent output `f64` series written by a simulation call.
#[no_mangle]
pub unsafe extern "C" fn hemodynamics_out_ptr() -> *const f64 {
    OUT_BUF.as_ptr()
}

/// Number of `f64` elements currently in the output buffer.
#[no_mangle]
pub unsafe extern "C" fn hemodynamics_out_len() -> usize {
    OUT_BUF.len()
}

/// Pointer to the 5-element summary metrics array
/// `[systolic_mmhg, diastolic_mmhg, mean_mmhg, pulse_pressure_mmhg, tau_s]`.
#[no_mangle]
pub unsafe extern "C" fn hemodynamics_metrics_ptr() -> *const f64 {
    METRICS_BUF.as_ptr()
}

/// Evaluates the canonical (`gamma_variate == 0`) or gamma-variate (`!= 0`) HRF at `t_s`.
#[no_mangle]
pub extern "C" fn hemodynamics_hrf_eval(t_s: f64, gamma_variate: u32) -> f64 {
    let hrf = if gamma_variate == 0 {
        Hrf::canonical()
    } else {
        Hrf::gamma_variate()
    };
    hrf.eval(t_s)
}

/// Convolves `count` neural events `(onsets[i], amps[i])` with the chosen HRF
/// over `[0, duration_s]` at step `dt_s`. Writes the output trace to `OUT_BUF`
/// and returns its sample count, or `-1` on error.
#[no_mangle]
pub unsafe extern "C" fn hemodynamics_hrf_convolve_events(
    onsets_ptr: *const f64,
    amps_ptr: *const f64,
    count: usize,
    dt_s: f64,
    duration_s: f64,
    gamma_variate: u32,
) -> i32 {
    let onsets = if count == 0 {
        &[]
    } else {
        slice::from_raw_parts(onsets_ptr, count)
    };
    let amps = if count == 0 {
        &[]
    } else {
        slice::from_raw_parts(amps_ptr, count)
    };
    let events: Vec<NeuralEvent> = onsets
        .iter()
        .zip(amps.iter())
        .map(|(&onset_s, &amplitude)| NeuralEvent { onset_s, amplitude })
        .collect();
    let hrf = if gamma_variate == 0 {
        Hrf::canonical()
    } else {
        Hrf::gamma_variate()
    };
    match hrf.convolve_events(&events, dt_s, duration_s) {
        Ok(series) => {
            let n = series.len() as i32;
            OUT_BUF = series;
            n
        }
        Err(e) => set_error(e),
    }
}

/// Convolves a single sustained neural block `[onset_s, onset_s + block_dur_s)`
/// with the chosen HRF over `[0, duration_s]` at step `dt_s`. Returns sample count or `-1`.
#[no_mangle]
pub unsafe extern "C" fn hemodynamics_hrf_convolve_block(
    onset_s: f64,
    block_dur_s: f64,
    amplitude: f64,
    dt_s: f64,
    duration_s: f64,
    gamma_variate: u32,
) -> i32 {
    let block = [NeuralBlock {
        onset_s,
        duration_s: block_dur_s,
        amplitude,
    }];
    let hrf = if gamma_variate == 0 {
        Hrf::canonical()
    } else {
        Hrf::gamma_variate()
    };
    match hrf.convolve_blocks(&block, dt_s, duration_s) {
        Ok(series) => {
            let n = series.len() as i32;
            OUT_BUF = series;
            n
        }
        Err(e) => set_error(e),
    }
}

/// Deconvolves an observed hemodynamic series with the canonical HRF using
/// ridge regularisation `lambda`. Writes the recovered neural series into
/// `OUT_BUF` and returns its sample count, or `-1` on error.
#[no_mangle]
pub unsafe extern "C" fn hemodynamics_hrf_deconvolve(
    obs_ptr: *const f64,
    obs_len: usize,
    dt_s: f64,
    lambda: f64,
) -> i32 {
    if obs_len == 0 {
        return set_error(HemodynamicsError::EmptySignal);
    }
    let observed = slice::from_raw_parts(obs_ptr, obs_len);
    let duration_s = (obs_len.saturating_sub(1) as f64) * dt_s;
    let kernel = match Hrf::canonical().sample(dt_s, duration_s.max(dt_s)) {
        Ok(k) => k,
        Err(e) => return set_error(e),
    };
    match simbiguity_hemodynamics::deconvolve(observed, &kernel, dt_s, lambda) {
        Ok(recovered) => {
            let n = recovered.len() as i32;
            OUT_BUF = recovered;
            n
        }
        Err(e) => set_error(e),
    }
}

/// Steps the four-state Balloon–Windkessel model over a neural input series `u`
/// sampled at `dt_s`. Writes `5 * u_len` interleaved floats
/// `[flow, volume, deoxy_hb, bold, delta_vol_ml, ...]` into `OUT_BUF`.
/// Returns `u_len` on success, or `-1` on error.
#[no_mangle]
pub unsafe extern "C" fn hemodynamics_balloon_simulate(
    u_ptr: *const f64,
    u_len: usize,
    dt_s: f64,
    resting_volume_ml: f64,
    field_strength_t: f64,
) -> i32 {
    if u_len == 0 {
        return set_error(HemodynamicsError::EmptySignal);
    }
    if !dt_s.is_finite() || dt_s <= 0.0 {
        return set_error(HemodynamicsError::NonPositiveStep(dt_s));
    }
    let params = BalloonParams {
        field_strength_t,
        ..BalloonParams::friston_3t()
    };
    let mut sim = match Balloon::try_new(params) {
        Ok(s) => s,
        Err(e) => return set_error(e),
    };
    if let Err(e) = sim.volume_change_ml(resting_volume_ml) {
        return set_error(e);
    }

    let drive = slice::from_raw_parts(u_ptr, u_len);
    let mut out = Vec::with_capacity(u_len * 5);
    let step = Seconds(dt_s);

    for &u in drive {
        if !u.is_finite() {
            return set_error(HemodynamicsError::NonFiniteInput);
        }
        sim.apply(BalloonInput::SetNeuralActivity(u));
        sim.step(step);
        let st = sim.state();
        let dv_ml = match st.volume_change_ml(resting_volume_ml) {
            Ok(v) => v,
            Err(e) => return set_error(e),
        };
        out.push(st.flow);
        out.push(st.volume);
        out.push(st.deoxy_hb);
        out.push(st.bold);
        out.push(dv_ml);
    }

    OUT_BUF = out;
    u_len as i32
}

/// Runs the arterial Windkessel model to steady periodic state (8 warmup beats),
/// then records `n` samples over `duration_s` at `dt_s`.
///
/// Writes `3 * n` interleaved floats `[arterial_pressure_mmhg, compliance_pressure_mmhg, inflow_ml_per_s]`
/// into `OUT_BUF`, and updates `METRICS_BUF` with
/// `[systolic_mmhg, diastolic_mmhg, mean_mmhg, pulse_pressure_mmhg, tau_s]`.
/// Returns `n` on success, or `-1` on error.
#[no_mangle]
pub unsafe extern "C" fn hemodynamics_windkessel_simulate(
    resistance: f64,
    compliance: f64,
    impedance: f64,
    hr_bpm: f64,
    stroke_vol_ml: f64,
    duration_s: f64,
    dt_s: f64,
) -> i32 {
    if !dt_s.is_finite() || dt_s <= 0.0 {
        return set_error(HemodynamicsError::NonPositiveStep(dt_s));
    }
    if !duration_s.is_finite() || duration_s <= 0.0 {
        return set_error(HemodynamicsError::NonPositiveParameter {
            name: "duration_s",
            value: duration_s,
        });
    }
    let params = match WindkesselParams::try_three_element(resistance, compliance, impedance) {
        Ok(p) => p,
        Err(e) => return set_error(e),
    };
    let wave = match CardiacWave::try_new(hr_bpm, stroke_vol_ml, 0.35) {
        Ok(w) => w,
        Err(e) => return set_error(e),
    };
    let summary = match Windkessel::steady_pulse_summary(params, wave, 8, dt_s) {
        Ok(s) => s,
        Err(e) => return set_error(e),
    };

    let mean_q = wave.stroke_volume_ml / wave.period_s();
    let p0 = params.venous_pressure_mmhg + params.resistance * mean_q;
    let mut sim = match Windkessel::try_new(params, p0) {
        Ok(s) => s.with_cardiac_wave(wave),
        Err(e) => return set_error(e),
    };

    let period = wave.period_s();
    let warmup_steps = (float::round((8.0 * period) / dt_s) as usize).max(1);
    let step = Seconds(dt_s);
    for _ in 0..warmup_steps {
        sim.step(step);
    }

    let n = (float::floor(duration_s / dt_s) as usize) + 1;
    let mut out = Vec::with_capacity(n * 3);
    for i in 0..n {
        if i > 0 {
            sim.step(step);
        }
        let st = sim.state();
        out.push(st.arterial_pressure_mmhg);
        out.push(st.compliance_pressure_mmhg);
        out.push(st.inflow_ml_per_s);
    }

    METRICS_BUF = [
        summary.systolic_mmhg,
        summary.diastolic_mmhg,
        summary.mean_mmhg,
        summary.pulse_pressure_mmhg,
        params.time_constant_s(),
    ];
    OUT_BUF = out;
    n as i32
}

/// Runs determinism scenario `scenario` with `seed` for `steps` fixed steps
/// and returns its FNV-1a 64-bit state fingerprint.
#[no_mangle]
pub extern "C" fn hemodynamics_det_probe(scenario: u32, seed: u32, steps: u32) -> u64 {
    determinism::probe(scenario, seed, steps)
}

/// Runs determinism scenario `scenario` with `seed` for `steps` steps, then
/// verifies snapshot/restore replay over `k` additional steps (returning `0`
/// on mismatch).
#[no_mangle]
pub extern "C" fn hemodynamics_det_replay(scenario: u32, seed: u32, steps: u32, k: u32) -> u64 {
    determinism::replay(scenario, seed, steps, k)
}

/// Returns the FNV-1a 64-bit fingerprint of the current hemodynamics output
/// and summary metrics buffers, or `0` when no simulation has run yet.
#[no_mangle]
pub extern "C" fn hemodynamics_fingerprint() -> u64 {
    unsafe {
        if OUT_BUF.is_empty() {
            return 0;
        }
        let mut fp = simbiguity_core::Fingerprint::new();
        fp.usize(OUT_BUF.len()).f64s(&OUT_BUF).f64s(&METRICS_BUF);
        fp.finish()
    }
}
