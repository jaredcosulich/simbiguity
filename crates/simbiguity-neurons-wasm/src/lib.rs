//! WebAssembly browser bridge for `simbiguity-neurons`.
//!
//! Exports a flat C ABI (`neurons_*`) with zero external dependencies,
//! consumed by `site/js/engines/neurons.js`.
#![deny(missing_docs)]
#![allow(static_mut_refs)]
#![allow(clippy::missing_safety_doc)]

mod axon_network;
mod determinism;
mod membrane;

use axon_network::{run_axon_helmholtz, run_axon_propagate, run_network_oscillator};
use membrane::{run_hh_simulate, run_lif_fi_curve, RunResult};
use simbiguity_neurons::NeuronError;

static mut OUT_BUF: Vec<f64> = Vec::new();
static mut METRICS_BUF: [f64; 8] = [0.0; 8];
static mut LAST_ERROR: String = String::new();

fn write_neuron_error(out: &mut String, err: &NeuronError) {
    out.clear();
    match err {
        NeuronError::NonPositiveParameter { name, .. } => {
            out.push_str("parameter `");
            out.push_str(name);
            out.push_str("` must be finite and positive");
        }
        NeuronError::NegativeParameter { name, .. } => {
            out.push_str("parameter `");
            out.push_str(name);
            out.push_str("` must be finite and non-negative");
        }
        NeuronError::NonFiniteParameter { name, .. } => {
            out.push_str("parameter `");
            out.push_str(name);
            out.push_str("` must be finite");
        }
        NeuronError::NonPositiveStep(_) => {
            out.push_str("time step dt_ms must be finite and positive")
        }
        NeuronError::UnstableStep { .. } => out.push_str("time step exceeds stability limit"),
        NeuronError::InvalidThreshold { .. } => {
            out.push_str("threshold voltage must exceed reset voltage")
        }
        NeuronError::EmptyCable => out.push_str("cable must contain at least one compartment"),
        NeuronError::IndexOutOfBounds { kind, .. } => {
            out.push_str(kind);
            out.push_str(" index out of bounds");
        }
        NeuronError::SingularSystem => {
            out.push_str("tridiagonal cable system is singular or mismatched")
        }
        NeuronError::MeasurementFailed(reason) => out.push_str(reason),
    }
}

fn set_error(err: NeuronError) -> i32 {
    unsafe {
        write_neuron_error(&mut LAST_ERROR, &err);
    }
    -1
}

unsafe fn commit_result(res: RunResult) -> i32 {
    match res {
        Ok((out, metrics, count)) => {
            METRICS_BUF = metrics;
            OUT_BUF = out;
            count
        }
        Err(err) => set_error(err),
    }
}

/// Browser ABI version spoken by this bridge (`neurons_abi_version`).
pub const ABI_VERSION: u32 = 1;

/// Browser ABI version spoken by this bridge (`1`).
#[no_mangle]
pub extern "C" fn neurons_abi_version() -> u32 {
    ABI_VERSION
}

/// Pointer to the UTF-8 error message from the last failed call.
#[no_mangle]
pub unsafe extern "C" fn neurons_last_error_ptr() -> *const u8 {
    LAST_ERROR.as_ptr()
}

/// Byte length of the UTF-8 error message from the last failed call.
#[no_mangle]
pub unsafe extern "C" fn neurons_last_error_len() -> usize {
    LAST_ERROR.len()
}

/// Allocates a buffer of `len` `f64` values in WASM linear memory for JS inputs.
#[no_mangle]
pub extern "C" fn neurons_alloc_f64(len: usize) -> *mut f64 {
    let mut buf = vec![0.0_f64; len];
    let ptr = buf.as_mut_ptr();
    core::mem::forget(buf);
    ptr
}

/// Frees a buffer previously allocated with [`neurons_alloc_f64`].
#[no_mangle]
pub unsafe extern "C" fn neurons_free_f64(ptr: *mut f64, len: usize) {
    if !ptr.is_null() {
        let _ = Vec::from_raw_parts(ptr, len, len);
    }
}

/// Pointer to the most recent output `f64` buffer written by a simulation call.
#[no_mangle]
pub unsafe extern "C" fn neurons_out_ptr() -> *const f64 {
    OUT_BUF.as_ptr()
}

/// Number of `f64` elements currently in the output buffer.
#[no_mangle]
pub unsafe extern "C" fn neurons_out_len() -> usize {
    OUT_BUF.len()
}

/// Pointer to the 8-element summary metrics array.
#[no_mangle]
pub unsafe extern "C" fn neurons_metrics_ptr() -> *const f64 {
    METRICS_BUF.as_ptr()
}

/// Simulates a Hodgkin–Huxley membrane patch with up to two rectangular current
/// pulses (`pulse1_*` and optional `pulse2_*` when `pulse2_dur_ms > 0`).
///
/// Writes `6 * n` interleaved floats `[t_ms, v_mv, m, h, n, i_ext]` into
/// `OUT_BUF` and populates `METRICS_BUF` with
/// `[rest_mv, peak_mv, min_mv, spike_count, first_spike_ms, second_spike_ms, phi, 0]`.
/// Returns `n` on success or `-1` on error.
#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn neurons_hh_simulate(
    pulse1_ua: f64,
    pulse1_start_ms: f64,
    pulse1_dur_ms: f64,
    pulse2_ua: f64,
    pulse2_start_ms: f64,
    pulse2_dur_ms: f64,
    temp_c: f64,
    duration_ms: f64,
    dt_ms: f64,
) -> i32 {
    commit_result(run_hh_simulate(
        pulse1_ua,
        pulse1_start_ms,
        pulse1_dur_ms,
        pulse2_ua,
        pulse2_start_ms,
        pulse2_dur_ms,
        temp_c,
        duration_ms,
        dt_ms,
    ))
}

/// Computes the LIF firing-rate vs current (`f-I`) curve across `count` evenly
/// spaced currents from `i_min_na` to `i_max_na`.
///
/// Writes `3 * count` floats `[current_na, simulated_hz, analytic_hz]` into
/// `OUT_BUF` and writes `[rheobase_na, rate_at_2na_hz, capacitance_nf, max_rate_hz, 0, 0, 0, 0]`
/// into `METRICS_BUF`. Returns `count` on success or `-1` on error.
#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn neurons_lif_fi_curve(
    v_rest_mv: f64,
    v_th_mv: f64,
    r_mohm: f64,
    tau_ms: f64,
    refractory_ms: f64,
    i_min_na: f64,
    i_max_na: f64,
    count: usize,
) -> i32 {
    commit_result(run_lif_fi_curve(
        v_rest_mv,
        v_th_mv,
        r_mohm,
        tau_ms,
        refractory_ms,
        i_min_na,
        i_max_na,
        count,
    ))
}

/// Simulates action potential propagation along a bare (`myelinated == 0`) or
/// myelinated (`myelinated != 0`) axon stimulated at either end (`stim_end == 0`
/// near / left end, `stim_end != 0` far / right end).
///
/// Writes into `OUT_BUF`:
/// `[positions_mm (n_comp), is_active (n_comp), frame_times_ms (n_frames),
///   voltages_mv (n_frames * n_comp), elec_traces (n_frames * 2)]`.
/// Writes into `METRICS_BUF`:
/// `[n_comp, n_frames, elec_a, elec_b, arrival_a_ms, arrival_b_ms, velocity_m_per_s, total_length_mm]`.
/// Returns `n_frames` on success or `-1` on error.
#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn neurons_axon_propagate(
    myelinated: u32,
    diameter_um: f64,
    r_i_ohm_cm: f64,
    temp_c: f64,
    stim_end: u32,
    duration_ms: f64,
    dt_ms: f64,
) -> i32 {
    commit_result(run_axon_propagate(
        myelinated != 0,
        diameter_um,
        r_i_ohm_cm,
        temp_c,
        stim_end,
        duration_ms,
        dt_ms,
    ))
}

/// Runs Helmholtz's (1850) two-site stimulation subtraction experiment on a
/// bare (`myelinated == 0`) or myelinated (`myelinated != 0`) axon.
///
/// Writes `3 * n` interleaved floats `[t_ms, v_near_rec_mv, v_far_rec_mv]`
/// into `OUT_BUF` and populates `METRICS_BUF` with
/// `[separation_mm, near_latency_ms, far_latency_ms, delta_latency_ms,
///   velocity_m_per_s, near_pos_mm, far_pos_mm, rec_pos_mm]`.
/// Returns `n` on success or `-1` on error.
#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn neurons_axon_helmholtz(
    myelinated: u32,
    diameter_um: f64,
    r_i_ohm_cm: f64,
    temp_c: f64,
    duration_ms: f64,
    dt_ms: f64,
) -> i32 {
    commit_result(run_axon_helmholtz(
        myelinated != 0,
        diameter_um,
        r_i_ohm_cm,
        temp_c,
        duration_ms,
        dt_ms,
    ))
}

/// Simulates the two-neuron reciprocal-inhibition half-centre oscillator.
///
/// Writes `5 * n` interleaved floats `[t_ms, v_a_mv, v_b_mv, g_ab, g_ba]` into
/// `OUT_BUF` and writes
/// `[spikes_a, spikes_b, alternations, mean_period_ms, 0, 0, 0, 0]` into
/// `METRICS_BUF`. Returns `n` on success or `-1` on error.
#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn neurons_network_oscillator(
    inhibition_g: f64,
    drive_ua: f64,
    tau_syn_ms: f64,
    delay_ms: f64,
    duration_ms: f64,
    dt_ms: f64,
) -> i32 {
    commit_result(run_network_oscillator(
        inhibition_g,
        drive_ua,
        tau_syn_ms,
        delay_ms,
        duration_ms,
        dt_ms,
    ))
}

/// Deterministic probe: builds scenario `scenario` from `seed`, steps it
/// `steps` times, and returns the 64-bit FNV-1a state fingerprint.
#[no_mangle]
pub extern "C" fn neurons_det_probe(scenario: u32, seed: u32, steps: u32) -> u64 {
    determinism::probe(scenario, seed, steps)
}

/// Deterministic snapshot-replay check: builds scenario `scenario` from `seed`,
/// steps it `steps` times, snapshots, steps `k` times, restores, steps `k`
/// times again, and returns the matching fingerprint (or `0` on mismatch).
#[no_mangle]
pub extern "C" fn neurons_det_replay(scenario: u32, seed: u32, steps: u32, k: u32) -> u64 {
    determinism::replay(scenario, seed, steps, k)
}

/// Deterministic 64-bit FNV-1a fingerprint of the current simulation output and
/// metrics buffers, falling back to `neurons_det_probe(0, 1, 1)` when empty.
#[no_mangle]
pub extern "C" fn neurons_fingerprint() -> u64 {
    unsafe {
        if OUT_BUF.is_empty() {
            return determinism::probe(0, 1, 1);
        }
        let mut fp = simbiguity_core::Fingerprint::new();
        fp.usize(OUT_BUF.len()).f64s(&OUT_BUF).f64s(&METRICS_BUF);
        fp.finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The neurons WASM bridge reports ABI version 1 and simulates a
    /// Hodgkin-Huxley action potential with overshoot >= +30 mV.
    #[test]
    fn wasm_bridge_hh_spike_and_fi_curve() {
        assert_eq!(neurons_abi_version(), 1);
        unsafe {
            let n = neurons_hh_simulate(15.0, 2.0, 1.0, 0.0, 0.0, 0.0, 6.3, 25.0, 0.02);
            assert!(n > 100);
            assert_eq!(neurons_out_len(), (n as usize) * 6);
            let m = core::slice::from_raw_parts(neurons_metrics_ptr(), 8);
            assert!(m[1] >= 30.0, "peak {} mV", m[1]);
            assert_eq!(m[3], 1.0);

            let c = neurons_lif_fi_curve(-70.0, -55.0, 10.0, 10.0, 0.0, 0.0, 4.0, 21);
            assert_eq!(c, 21);
            let m2 = core::slice::from_raw_parts(neurons_metrics_ptr(), 8);
            assert!((m2[0] - 1.5).abs() < 1e-9);
            assert!((m2[1] - 72.134_75).abs() < 0.1);
        }
    }

    /// The WASM bridge simulates bare and myelinated axon propagation,
    /// Helmholtz latency subtraction, and the half-centre oscillator.
    #[test]
    fn wasm_bridge_axon_helmholtz_and_network() {
        unsafe {
            let nf = neurons_axon_propagate(0, 476.0, 35.4, 18.5, 0, 6.0, 0.01);
            assert!(nf > 10);
            let ma = core::slice::from_raw_parts(neurons_metrics_ptr(), 8);
            assert!(ma[6] > 14.0 && ma[6] < 24.0, "squid vel = {}", ma[6]);

            let nh = neurons_axon_helmholtz(0, 476.0, 35.4, 18.5, 6.0, 0.01);
            assert!(nh > 10);
            let mh = core::slice::from_raw_parts(neurons_metrics_ptr(), 8);
            assert!(mh[2] > mh[1]);
            assert!(mh[4] > 14.0 && mh[4] < 24.0, "helmholtz vel = {}", mh[4]);

            let nn = neurons_network_oscillator(1.2, 10.0, 1.5, 0.5, 120.0, 0.02);
            assert!(nn > 50);
            let mn = core::slice::from_raw_parts(neurons_metrics_ptr(), 8);
            assert!(mn[0] >= 5.0 && mn[1] >= 5.0 && mn[2] >= 11.0);
        }
    }

    /// Invalid parameters set the error buffer and return -1.
    #[test]
    fn wasm_bridge_reports_errors() {
        unsafe {
            assert_eq!(
                neurons_hh_simulate(10.0, 1.0, 1.0, 0.0, 0.0, 0.0, 6.3, -5.0, 0.02),
                -1
            );
            assert!(neurons_last_error_len() > 0);
        }
    }
}
