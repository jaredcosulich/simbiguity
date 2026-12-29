//! WebAssembly browser bridge for `simbiguity-turbid`.
//!
//! Exposes three flat evaluation entry points (`turbid_slab_eval`,
//! `turbid_head_eval`, `turbid_hand_eval`) that write their outputs into a
//! reusable `f64` buffer read by JavaScript via a `Float64Array` view over
//! linear memory (`site/js/engines/turbid.js`).

#![deny(missing_docs)]
#![allow(static_mut_refs)]
#![allow(clippy::missing_safety_doc)]

extern crate alloc;

mod determinism;
pub mod eval;

use alloc::string::String;
use alloc::vec::Vec;

/// Reusable flat `f64` output buffer read by JS via `turbid_out_ptr`.
static mut OUT_F64: Vec<f64> = Vec::new();
/// Last error message bytes read by JS via `turbid_last_error_ptr`.
static mut LAST_ERR: String = String::new();

unsafe fn clear_err() {
    LAST_ERR.clear();
}

fn turbid_error_str(err: &simbiguity_turbid::TurbidError) -> &'static str {
    use simbiguity_turbid::TurbidError;
    match err {
        TurbidError::InvalidCoefficient { .. } => "invalid optical coefficient",
        TurbidError::InvalidAnisotropy { .. } => "anisotropy g must lie in (-1, 1)",
        TurbidError::InvalidRefractiveIndex { .. } => "refractive index must be >= 1",
        TurbidError::InvalidDistance { .. } => "invalid distance parameter",
        TurbidError::EmptyLayers => "layered slab must contain at least one layer",
        TurbidError::WavelengthOutOfRange { .. } => "wavelength is out of tabulated range",
        TurbidError::DimensionMismatch { .. } => "input dimension mismatch",
        TurbidError::SingularWavelengths => "wavelength extinction matrix is singular",
        TurbidError::InvalidSimulationConfig { reason } => reason,
    }
}

unsafe fn fail(msg: impl Into<String>) -> u32 {
    LAST_ERR = msg.into();
    OUT_F64.clear();
    0
}

/// Browser ABI version spoken by this bridge (`turbid_abi_version`).
pub const ABI_VERSION: u32 = 1;

/// Bridge ABI version checked by `site/js/engines/turbid.js` on load.
#[no_mangle]
pub extern "C" fn turbid_abi_version() -> u32 {
    ABI_VERSION
}

/// Pointer to the flat `f64` output buffer from the most recent evaluation.
#[no_mangle]
pub unsafe extern "C" fn turbid_out_ptr() -> *const f64 {
    OUT_F64.as_ptr()
}

/// Number of `f64` values currently stored in the output buffer.
#[no_mangle]
pub unsafe extern "C" fn turbid_out_len() -> usize {
    OUT_F64.len()
}

/// Pointer to the UTF-8 error message from the last failed call.
#[no_mangle]
pub unsafe extern "C" fn turbid_last_error_ptr() -> *const u8 {
    LAST_ERR.as_ptr()
}

/// Byte length of the UTF-8 error message from the last failed call.
#[no_mangle]
pub unsafe extern "C" fn turbid_last_error_len() -> usize {
    LAST_ERR.len()
}

/// Evaluates the homogeneous Slab panel: Farrell diffusion vs MCML radial
/// reflectance, 2D PMDF banana sensitivity grid, and seeded photon traces.
///
/// Returns `1` on success, `0` on failure (check `turbid_last_error_*`).
#[no_mangle]
pub unsafe extern "C" fn turbid_slab_eval(
    mu_a: f64,
    mu_s_prime: f64,
    g: f64,
    n_in: f64,
    rho_mm: f64,
    photons: u32,
    seed: u32,
) -> u32 {
    clear_err();
    match eval::eval_slab(
        mu_a,
        mu_s_prime,
        g,
        n_in,
        rho_mm,
        photons,
        seed,
        &mut OUT_F64,
    ) {
        Ok(()) => 1,
        Err(e) => fail(turbid_error_str(&e)),
    }
}

/// Evaluates the 4-layer adult head fNIRS panel: 760 nm & 850 nm detector
/// signals, short-channel scalp subtraction, MBLL recovery, and Prahl spectra.
///
/// Returns `1` on success, `0` on failure.
#[no_mangle]
pub unsafe extern "C" fn turbid_head_eval(
    brain_delta_hbo2: f64,
    brain_delta_hbr: f64,
    scalp_delta_hbt: f64,
    long_rho_mm: f64,
    short_rho_mm: f64,
    seed: u32,
) -> u32 {
    clear_err();
    match eval::eval_head(
        brain_delta_hbo2,
        brain_delta_hbr,
        scalp_delta_hbt,
        long_rho_mm,
        short_rho_mm,
        seed,
        &mut OUT_F64,
    ) {
        Ok(()) => 1,
        Err(e) => fail(turbid_error_str(&e)),
    }
}

/// Evaluates the candlelight-through-a-finger panel and Milk / Marble / Skin /
/// Candle Wax subsurface scattering glow comparison.
///
/// Returns `1` on success, `0` on failure.
#[no_mangle]
pub unsafe extern "C" fn turbid_hand_eval(
    thickness_mm: f64,
    oxygenation: f64,
    melanin: f64,
    seed: u32,
) -> u32 {
    clear_err();
    match eval::eval_hand(thickness_mm, oxygenation, melanin, seed, &mut OUT_F64) {
        Ok(()) => 1,
        Err(e) => fail(turbid_error_str(&e)),
    }
}

/// Runs a deterministic turbid-media diffusion and seeded Monte Carlo probe
/// for `(scenario, seed, steps)` and returns its 64-bit FNV-1a fingerprint.
#[no_mangle]
pub extern "C" fn turbid_det_probe(scenario: u32, seed: u32, steps: u32) -> u64 {
    determinism::probe(scenario, seed, steps)
}

/// Re-runs the deterministic turbid-media probe for `steps + k` steps twice
/// and returns the fingerprint when both runs match bit-for-bit, or `0` on
/// mismatch.
#[no_mangle]
pub extern "C" fn turbid_det_replay(scenario: u32, seed: u32, steps: u32, k: u32) -> u64 {
    determinism::replay(scenario, seed, steps, k)
}

/// Returns a 64-bit FNV-1a fingerprint of the current `OUT_F64` output buffer,
/// falling back to a default determinism probe when the buffer is empty.
#[no_mangle]
pub extern "C" fn turbid_fingerprint() -> u64 {
    // SAFETY: WASM is single-threaded; reads the bridge output buffer only.
    let slice: &[f64] = unsafe { OUT_F64.as_slice() };
    if slice.is_empty() {
        return determinism::probe(0, 1, 1);
    }
    let mut fp = simbiguity_core::Fingerprint::new();
    fp.usize(slice.len());
    fp.f64s(slice);
    fp.finish()
}
