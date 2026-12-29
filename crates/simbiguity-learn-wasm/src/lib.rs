//! WebAssembly browser bridge for `simbiguity-learn`.
//!
//! Exports a flat C ABI (`learn_*`) with zero external dependencies,
//! consumed by `site/js/engines/learn.js`.
#![deny(missing_docs)]
#![allow(static_mut_refs)]
#![allow(clippy::missing_safety_doc)]

mod determinism;
#[cfg(test)]
mod error_tests;
mod experiments;
mod masked_scaling;
mod probes_overfit;

use experiments::{
    run_masked_restore, run_overfit_sweep, run_probe_compare, run_scaling_law, RunResult,
};
use simbiguity_learn::LearnError;

static mut OUT_BUF: Vec<f64> = Vec::new();
static mut METRICS_BUF: [f64; 10] = [0.0; 10];
static mut LAST_ERROR: String = String::new();

fn learn_error_str(err: &LearnError) -> &'static str {
    match err {
        LearnError::EmptyData { .. } => "input data must not be empty",
        LearnError::ShapeMismatch { .. } => "input shape mismatch",
        LearnError::SingularSystem { .. } => "linear system is singular",
        LearnError::InvalidParameter { detail, .. } => detail,
        LearnError::InvalidRatio { .. } => "ratio must lie strictly inside (0, 1)",
        LearnError::InvalidClassCount { .. } => "invalid class count or label",
        LearnError::DataLeakage { .. } => "training and held-out splits overlap",
    }
}

fn set_error(err: LearnError) -> i32 {
    unsafe {
        LAST_ERROR.clear();
        LAST_ERROR.push_str(learn_error_str(&err));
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

/// Browser ABI version spoken by this bridge (`learn_abi_version`).
pub const ABI_VERSION: u32 = 1;

/// Browser ABI version spoken by this bridge (`1`).
#[no_mangle]
pub extern "C" fn learn_abi_version() -> u32 {
    ABI_VERSION
}

/// Pointer to the UTF-8 error message from the last failed call.
#[no_mangle]
pub unsafe extern "C" fn learn_last_error_ptr() -> *const u8 {
    LAST_ERROR.as_ptr()
}

/// Byte length of the UTF-8 error message from the last failed call.
#[no_mangle]
pub unsafe extern "C" fn learn_last_error_len() -> usize {
    LAST_ERROR.len()
}

/// Pointer to the most recent output `f64` buffer written by a run call.
#[no_mangle]
pub unsafe extern "C" fn learn_out_ptr() -> *const f64 {
    OUT_BUF.as_ptr()
}

/// Number of `f64` elements currently in the output buffer.
#[no_mangle]
pub unsafe extern "C" fn learn_out_len() -> usize {
    OUT_BUF.len()
}

/// Pointer to the 10-element summary metrics array.
#[no_mangle]
pub unsafe extern "C" fn learn_metrics_ptr() -> *const f64 {
    METRICS_BUF.as_ptr()
}

/// Compares a mean-pooled linear probe and an attentive probe on synthetic
/// 8-channel painting recordings (`task_mode = 0`: clean sustained signal;
/// `task_mode = 1`: local single-token event buried among distractor tokens).
///
/// Writes training curves, held-out attention weights, and an example recording
/// into `OUT_BUF`, and summary accuracies into `METRICS_BUF`.
#[no_mangle]
pub unsafe extern "C" fn learn_probe_compare(task_mode: i32, noise: f64, seed: u32) -> i32 {
    commit_result(run_probe_compare(task_mode, noise, u64::from(seed)))
}

/// Demonstrates overfitting by sweeping feature dimensionality on a small
/// binary dataset (`n_train` examples, up to `max_features` features, with L2
/// ridge regularisation `l2`).
#[no_mangle]
pub unsafe extern "C" fn learn_overfit_sweep(
    features: i32,
    n_train: i32,
    l2: f64,
    seed: u32,
) -> i32 {
    commit_result(run_overfit_sweep(
        features.max(2) as usize,
        n_train.max(8) as usize,
        l2,
        u64::from(seed),
    ))
}

/// Demonstrates masked reconstruction of an 8-channel × 12-step recording with
/// `mask_ratio` hidden (default 0.75) plus multi-level residual vector
/// quantisation (`rvq_levels` codebooks).
#[no_mangle]
pub unsafe extern "C" fn learn_masked_restore(
    mask_ratio: f64,
    rvq_levels: i32,
    noise: f64,
    seed: u32,
) -> i32 {
    commit_result(run_masked_restore(
        mask_ratio,
        rvq_levels.clamp(1, 5) as usize,
        noise,
        u64::from(seed),
    ))
}

/// Trains five two-layer MLP models of increasing parameter count on a
/// nonlinear 8-channel painting decoding task and fits a log–log power-law
/// scaling curve `L = a · C^exponent`.
#[no_mangle]
pub unsafe extern "C" fn learn_scaling_law(noise: f64, seed: u32) -> i32 {
    commit_result(run_scaling_law(noise, u64::from(seed)))
}

/// Runs determinism scenario `scenario` with `seed` for `steps` fixed steps
/// and returns its FNV-1a 64-bit state fingerprint.
#[no_mangle]
pub extern "C" fn learn_det_probe(scenario: u32, seed: u32, steps: u32) -> u64 {
    determinism::probe(scenario, seed, steps)
}

/// Runs determinism scenario `scenario` with `seed` for `steps` steps, then
/// verifies snapshot/restore replay over `k` additional steps (returning `0`
/// on mismatch).
#[no_mangle]
pub extern "C" fn learn_det_replay(scenario: u32, seed: u32, steps: u32, k: u32) -> u64 {
    determinism::replay(scenario, seed, steps, k)
}

/// Returns the FNV-1a 64-bit fingerprint of the current learn output and
/// summary metrics buffers, or `0` when no experiment has run yet.
#[no_mangle]
pub extern "C" fn learn_fingerprint() -> u64 {
    unsafe {
        if OUT_BUF.is_empty() {
            return 0;
        }
        let mut fp = simbiguity_core::Fingerprint::new();
        fp.usize(OUT_BUF.len()).f64s(&OUT_BUF).f64s(&METRICS_BUF);
        fp.finish()
    }
}
