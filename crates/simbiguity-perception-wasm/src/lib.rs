//! WebAssembly browser bridge for `simbiguity-perception`.
//!
//! Exports a flat C ABI (`perception_*`) with zero external dependencies,
//! consumed by `site/js/engines/perception.js`.
#![deny(missing_docs)]
#![allow(static_mut_refs)]
#![allow(clippy::missing_safety_doc)]

mod determinism;
mod retinotopy;
mod staircase_reaction;

pub use retinotopy::{
    perception_retinotopy_compare, perception_retinotopy_forward, perception_retinotopy_inverse,
    perception_retinotopy_point,
};
pub use staircase_reaction::{
    perception_donders_from_samples, perception_reaction_eval, perception_staircase_replay,
    perception_staircase_run,
};

use simbiguity_perception::{
    beta, criterion, d_prime, fechner_sensation, jnd, normal_pdf, rates_from_d_prime, roc_auc,
    roc_curve, stevens_magnitude, two_afc_proportion_correct, PerceptionError,
};

static mut OUT_BUF: Vec<f64> = Vec::new();
static mut LAST_ERROR: String = String::new();

fn write_perception_error(out: &mut String, err: PerceptionError) {
    out.clear();
    match err {
        PerceptionError::RateOutOfRange { name, .. } => {
            out.push_str("rate `");
            out.push_str(name);
            out.push_str("` must lie strictly in (0, 1)");
        }
        PerceptionError::NonPositiveValue { name, .. } => {
            out.push_str("parameter `");
            out.push_str(name);
            out.push_str("` must be positive and finite");
        }
        PerceptionError::NegativeValue { name, .. } => {
            out.push_str("parameter `");
            out.push_str(name);
            out.push_str("` must be non-negative and finite");
        }
        PerceptionError::NonFiniteInput { name } => {
            out.push_str("parameter `");
            out.push_str(name);
            out.push_str("` must be finite");
        }
        PerceptionError::EccentricityOutOfRange { .. } => {
            out.push_str("eccentricity is out of range")
        }
        PerceptionError::CorticalPointOutOfRange { .. } => {
            out.push_str("cortical coordinate is out of range")
        }
        PerceptionError::InvalidChoiceCount(_) => out.push_str("choice count must be at least 1"),
        PerceptionError::InvalidStaircaseRule { .. } => {
            out.push_str("staircase rule counts must be positive")
        }
        PerceptionError::InvalidRange { .. } => out.push_str("invalid stimulus range"),
        PerceptionError::EmptySample => out.push_str("sample must contain at least one element"),
    }
}

pub(crate) fn set_error(err: PerceptionError) -> i32 {
    unsafe {
        write_perception_error(&mut LAST_ERROR, err);
    }
    -1
}

pub(crate) fn set_out(values: Vec<f64>) {
    unsafe {
        OUT_BUF = values;
    }
}

/// Browser ABI version spoken by this bridge (`perception_abi_version`).
pub const ABI_VERSION: u32 = 1;

/// Browser ABI version spoken by this bridge (`1`).
#[no_mangle]
pub extern "C" fn perception_abi_version() -> u32 {
    ABI_VERSION
}

/// Pointer to the UTF-8 error message from the last failed call.
#[no_mangle]
pub unsafe extern "C" fn perception_last_error_ptr() -> *const u8 {
    LAST_ERROR.as_ptr()
}

/// Byte length of the UTF-8 error message from the last failed call.
#[no_mangle]
pub unsafe extern "C" fn perception_last_error_len() -> usize {
    LAST_ERROR.len()
}

/// Allocates a buffer of `len` `f64` values in WASM linear memory for JS inputs.
#[no_mangle]
pub extern "C" fn perception_alloc_f64(len: usize) -> *mut f64 {
    let mut buf = vec![0.0_f64; len];
    let ptr = buf.as_mut_ptr();
    core::mem::forget(buf);
    ptr
}

/// Frees a buffer previously allocated with [`perception_alloc_f64`].
#[no_mangle]
pub unsafe extern "C" fn perception_free_f64(ptr: *mut f64, len: usize) {
    if !ptr.is_null() {
        let _ = Vec::from_raw_parts(ptr, len, len);
    }
}

/// Pointer to the most recent output `f64` buffer written by a perception call.
#[no_mangle]
pub unsafe extern "C" fn perception_out_ptr() -> *const f64 {
    OUT_BUF.as_ptr()
}

/// Number of `f64` elements currently in the output buffer.
#[no_mangle]
pub unsafe extern "C" fn perception_out_len() -> usize {
    OUT_BUF.len()
}

/// Evaluates Weber JND, Fechner logarithmic sensation and Stevens power-law magnitude.
///
/// Writes `[jnd, fechner, stevens]` to `OUT_BUF` and returns `3`, or `-1` on error.
#[no_mangle]
pub unsafe extern "C" fn perception_weber_eval(
    intensity: f64,
    weber_k: f64,
    threshold_i0: f64,
    stevens_exp: f64,
) -> i32 {
    let delta = match jnd(intensity, weber_k) {
        Ok(v) => v,
        Err(e) => return set_error(e),
    };
    let fech = match fechner_sensation(intensity, threshold_i0, 1.0) {
        Ok(v) => v,
        Err(e) => return set_error(e),
    };
    let stev = match stevens_magnitude(intensity, stevens_exp, 1.0) {
        Ok(v) => v,
        Err(e) => return set_error(e),
    };
    OUT_BUF = vec![delta, fech, stev];
    3
}

/// Evaluates two equal-variance Gaussian observers sharing `d_prime` with
/// criteria `crit_a` (e.g. cautious) and `crit_b` (e.g. bold), plus their ROC
/// curve and noise/signal PDFs over `[-4.5, 4.5]`.
///
/// Output layout in `OUT_BUF`:
/// - `[0..8]`: `[hit_a, fa_a, beta_a, hit_b, fa_b, beta_b, auc, two_afc_pc]`
/// - `[8]`: `roc_points` as `f64`
/// - next `roc_points * 2`: interleaved `[fa, hit]`
/// - next `1`: `pdf_points` (`91`)
/// - next `pdf_points * 3`: interleaved `[x, noise_pdf, signal_pdf]`
#[no_mangle]
pub unsafe extern "C" fn perception_sdt_eval(
    d_prime_val: f64,
    crit_a: f64,
    crit_b: f64,
    roc_points: usize,
) -> i32 {
    let (hit_a, fa_a) = match rates_from_d_prime(d_prime_val, crit_a) {
        Ok(v) => v,
        Err(e) => return set_error(e),
    };
    let (hit_b, fa_b) = match rates_from_d_prime(d_prime_val, crit_b) {
        Ok(v) => v,
        Err(e) => return set_error(e),
    };
    let beta_a = beta(hit_a.clamp(1e-9, 1.0 - 1e-9), fa_a.clamp(1e-9, 1.0 - 1e-9)).unwrap_or(1.0);
    let beta_b = beta(hit_b.clamp(1e-9, 1.0 - 1e-9), fa_b.clamp(1e-9, 1.0 - 1e-9)).unwrap_or(1.0);
    let auc = match roc_auc(d_prime_val) {
        Ok(v) => v,
        Err(e) => return set_error(e),
    };
    let pc_2afc = match two_afc_proportion_correct(d_prime_val) {
        Ok(v) => v,
        Err(e) => return set_error(e),
    };
    let curve = match roc_curve(d_prime_val, roc_points) {
        Ok(v) => v,
        Err(e) => return set_error(e),
    };

    let pdf_n = 91usize;
    let mut out = Vec::with_capacity(10 + curve.len() * 2 + pdf_n * 3);
    out.extend_from_slice(&[
        hit_a,
        fa_a,
        beta_a,
        hit_b,
        fa_b,
        beta_b,
        auc,
        pc_2afc,
        curve.len() as f64,
    ]);
    for (fa, hit) in curve {
        out.push(fa);
        out.push(hit);
    }
    out.push(pdf_n as f64);
    for i in 0..pdf_n {
        let x = -4.5 + 9.0 * (i as f64 / (pdf_n - 1) as f64);
        let noise_y = normal_pdf(x + 0.5 * d_prime_val);
        let signal_y = normal_pdf(x - 0.5 * d_prime_val);
        out.push(x);
        out.push(noise_y);
        out.push(signal_y);
    }
    let len = out.len() as i32;
    OUT_BUF = out;
    len
}

/// Computes `[d_prime, criterion, beta, auc]` from empirical `(hit_rate, false_alarm_rate)`.
#[no_mangle]
pub unsafe extern "C" fn perception_sdt_from_rates(hit_rate: f64, false_alarm_rate: f64) -> i32 {
    let dp = match d_prime(hit_rate, false_alarm_rate) {
        Ok(v) => v,
        Err(e) => return set_error(e),
    };
    let c = match criterion(hit_rate, false_alarm_rate) {
        Ok(v) => v,
        Err(e) => return set_error(e),
    };
    let b = match beta(hit_rate, false_alarm_rate) {
        Ok(v) => v,
        Err(e) => return set_error(e),
    };
    let auc = match roc_auc(dp) {
        Ok(v) => v,
        Err(e) => return set_error(e),
    };
    OUT_BUF = vec![dp, c, b, auc];
    4
}

/// Deterministic probe: builds scenario `scenario` from `seed`, steps it
/// `steps` times, and returns the 64-bit FNV-1a state fingerprint.
#[no_mangle]
pub extern "C" fn perception_det_probe(scenario: u32, seed: u32, steps: u32) -> u64 {
    determinism::probe(scenario, seed, steps)
}

/// Deterministic snapshot-replay check: builds scenario `scenario` from `seed`,
/// steps it `steps` times, snapshots, steps `k` times, restores, steps `k`
/// times again, and returns the matching fingerprint (or `0` on mismatch).
#[no_mangle]
pub extern "C" fn perception_det_replay(scenario: u32, seed: u32, steps: u32, k: u32) -> u64 {
    determinism::replay(scenario, seed, steps, k)
}

/// Deterministic 64-bit FNV-1a fingerprint of the current perception output
/// buffer, falling back to `perception_det_probe(0, 1, 1)` when empty.
#[no_mangle]
pub extern "C" fn perception_fingerprint() -> u64 {
    unsafe {
        if OUT_BUF.is_empty() {
            return determinism::probe(0, 1, 1);
        }
        let mut fp = simbiguity_core::Fingerprint::new();
        fp.usize(OUT_BUF.len()).f64s(&OUT_BUF);
        fp.finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    static GUARD: Mutex<()> = Mutex::new(());

    fn read_out() -> Vec<f64> {
        unsafe {
            let ptr = perception_out_ptr();
            let len = perception_out_len();
            if len == 0 {
                Vec::new()
            } else {
                core::slice::from_raw_parts(ptr, len).to_vec()
            }
        }
    }

    /// Confirms the exported perception WASM ABI version equals 1 so the
    /// JavaScript bridge contract stays in lockstep.
    #[test]
    fn abi_version_is_one() {
        assert_eq!(perception_abi_version(), 1);
    }

    /// Exercises the Weber, SDT, staircase, reaction-time, and retinotopy C-ABI
    /// exports end to end against reference psychophysics values.
    #[test]
    fn perception_bridge_exports_round_trip() {
        let _lock = GUARD.lock().unwrap();
        unsafe {
            assert_eq!(perception_weber_eval(100.0, 0.02, 10.0, 0.33), 3);
            let w = read_out();
            assert!((w[0] - 2.0).abs() <= 1e-12);

            assert!(perception_sdt_eval(2.0, 0.7, -0.7, 33) > 0);
            let s = read_out();
            assert!(s[0] < s[3] && s[1] < s[4]);

            assert_eq!(perception_sdt_from_rates(0.8413, 0.1587), 4);
            let fr = read_out();
            assert!((fr[0] - 2.0).abs() <= 0.002);
            assert!(fr[1].abs() <= 1e-6);

            assert_eq!(
                perception_staircase_run(2, 1, 0.34, 0.02, 0.01, 0.42, 0.08, 0.04, 0.5, 40, 42),
                40
            );
            let sc = read_out();
            assert!((sc[0] - 0.5_f64.sqrt()).abs() <= 1e-12);

            let resp = [1.0, 1.0, 0.0, 1.0];
            assert_eq!(
                perception_staircase_replay(
                    resp.as_ptr(),
                    resp.len(),
                    2,
                    1,
                    0.24,
                    0.02,
                    0.01,
                    0.42
                ),
                4
            );

            assert!(
                perception_reaction_eval(0.175, 0.014, 0.025, 0.24, 0.018, 0.04, 80, 7, 0.2, 0.15)
                    > 0
            );
            let rt = read_out();
            assert!((rt[8] - 0.5).abs() <= 1e-12); // Hick n=3

            let s_arr = [0.20, 0.21, 0.19];
            let c_arr = [0.28, 0.29, 0.27];
            assert_eq!(
                perception_donders_from_samples(
                    s_arr.as_ptr(),
                    s_arr.len(),
                    c_arr.as_ptr(),
                    c_arr.len()
                ),
                4
            );
            assert!((read_out()[2] - 0.08).abs() <= 1e-12);

            assert_eq!(perception_retinotopy_point(5.0, 3.0), 4);
            assert!(perception_retinotopy_forward(0, 18.0, -3.0, 10.0, 0, 16.0, 1.0) > 0);
            assert!(
                perception_retinotopy_compare(0, 36.0, -27.5, 6.0, 35.8, -29.2, 7.6, 0, 16.0, 1.0)
                    > 0
            );
            assert!(read_out()[0] >= 0.90);

            let drawn = [4.0, 2.0, 5.0, 2.5, 4.5, 3.0];
            assert!(perception_retinotopy_inverse(drawn.as_ptr(), 3, 0, 16.0, 2.0) >= 1);

            // Error surface check
            assert_eq!(perception_weber_eval(-1.0, 0.02, 10.0, 0.33), -1);
            assert!(perception_last_error_len() > 0);
            assert!(!perception_last_error_ptr().is_null());

            // Alloc / free sanity
            let p = perception_alloc_f64(4);
            assert!(!p.is_null());
            perception_free_f64(p, 4);
        }
    }
}
