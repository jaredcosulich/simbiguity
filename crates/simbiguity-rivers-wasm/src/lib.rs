//! WebAssembly browser bridge for `simbiguity-rivers`.
//!
//! Exposes a flat C ABI for creating, stepping, and manipulating the four
//! shallow-water river presets (`valley`, `dam-break`, `weir`, `basin`) and
//! reading their bed, depth, velocity, Froude, and summary arrays via
//! `Float64Array` views over WASM linear memory (`site/js/engines/rivers.js`).

#![deny(missing_docs)]
#![allow(static_mut_refs)]
#![allow(clippy::missing_safety_doc)]

extern crate alloc;

pub mod scenes;

use alloc::string::String;

use scenes::{RiverScene, SceneKind};
use simbiguity_core::Simulation;
use simbiguity_rivers::RiversError;

/// Active river scene instance in WASM linear memory.
static mut SCENE: Option<RiverScene> = None;
/// Last UTF-8 error message read by JS via `rivers_last_error_*`.
static mut LAST_ERR: String = String::new();

unsafe fn clear_err() {
    LAST_ERR.clear();
}

fn rivers_error_str(err: &RiversError) -> &'static str {
    match err {
        RiversError::InvalidGridDimensions { .. } => "invalid grid dimensions",
        RiversError::BedLengthMismatch { .. } => "bed slice length mismatch",
        RiversError::InvalidCellSize { .. } => "invalid cell size",
        RiversError::InvalidManningN { .. } => "Manning roughness n must be finite and >= 0",
        RiversError::ManningLengthMismatch { .. } => "Manning slice length mismatch",
        RiversError::NonFiniteBed { .. } => "bed elevation contains a non-finite value",
        RiversError::InvalidDepth { .. } => "water depth must be finite and >= 0",
        RiversError::InvalidRate { .. } => "rainfall or source rate is invalid",
        RiversError::RainLengthMismatch { .. } => "rain slice length mismatch",
        RiversError::CellOutOfBounds { .. } => "cell coordinate out of bounds",
        RiversError::InvalidTimeStep { .. } => "time step dt must be finite and >= 0",
    }
}

unsafe fn fail(msg: &'static str) -> u32 {
    LAST_ERR.clear();
    LAST_ERR.push_str(msg);
    0
}

/// Bridge ABI version checked by `site/js/engines/rivers.js` on load.
#[no_mangle]
pub extern "C" fn rivers_abi_version() -> u32 {
    1
}

/// Pointer to the UTF-8 error message from the last failed call.
#[no_mangle]
pub unsafe extern "C" fn rivers_last_error_ptr() -> *const u8 {
    LAST_ERR.as_ptr()
}

/// Byte length of the UTF-8 error message from the last failed call.
#[no_mangle]
pub unsafe extern "C" fn rivers_last_error_len() -> usize {
    LAST_ERR.len()
}

/// Creates a new interactive river scene preset (`0=valley, 1=dam-break, 2=weir, 3=basin`).
///
/// Returns `1` on success, `0` on failure (read `rivers_last_error_*`).
#[no_mangle]
pub unsafe extern "C" fn rivers_new(
    scene_code: u32,
    manning_n: f64,
    rain_mm_hr: f64,
    dam_broken: u32,
    weir_height: f64,
) -> u32 {
    clear_err();
    let Some(kind) = SceneKind::from_code(scene_code) else {
        return fail("unknown river scene code");
    };
    match RiverScene::build(kind, manning_n, rain_mm_hr, dam_broken != 0, weir_height) {
        Ok(scene) => {
            SCENE = Some(scene);
            1
        }
        Err(e) => fail(rivers_error_str(&e)),
    }
}

/// Advances the active river scene by `steps` fixed steps of `dt` seconds.
///
/// Returns `1` on success, `0` on failure.
#[no_mangle]
pub unsafe extern "C" fn rivers_step(steps: u32, dt: f64) -> u32 {
    clear_err();
    let Some(scene) = SCENE.as_mut() else {
        return fail("no active river scene");
    };
    match scene.step(steps, dt) {
        Ok(()) => 1,
        Err(e) => fail(rivers_error_str(&e)),
    }
}

/// Breaches the earthen dam in the active scene.
///
/// Returns `1` on success, `0` on failure.
#[no_mangle]
pub unsafe extern "C" fn rivers_breach_dam() -> u32 {
    clear_err();
    let Some(scene) = SCENE.as_mut() else {
        return fail("no active river scene");
    };
    match scene.breach_dam() {
        Ok(()) => 1,
        Err(e) => fail(rivers_error_str(&e)),
    }
}

/// Updates rainfall rate (mm/hr) in the active scene.
///
/// Returns `1` on success, `0` on failure.
#[no_mangle]
pub unsafe extern "C" fn rivers_set_rain(rain_mm_hr: f64) -> u32 {
    clear_err();
    let Some(scene) = SCENE.as_mut() else {
        return fail("no active river scene");
    };
    match scene.set_rain_mm_hr(rain_mm_hr) {
        Ok(()) => 1,
        Err(e) => fail(rivers_error_str(&e)),
    }
}

/// Raises or lowers the transverse weir crest (metres) in the active scene.
///
/// Returns `1` on success, `0` on failure.
#[no_mangle]
pub unsafe extern "C" fn rivers_set_weir(weir_height: f64) -> u32 {
    clear_err();
    let Some(scene) = SCENE.as_mut() else {
        return fail("no active river scene");
    };
    match scene.set_weir_height(weir_height) {
        Ok(()) => 1,
        Err(e) => fail(rivers_error_str(&e)),
    }
}

/// Updates uniform Manning roughness `n` in the active scene.
///
/// Returns `1` on success, `0` on failure.
#[no_mangle]
pub unsafe extern "C" fn rivers_set_manning(manning_n: f64) -> u32 {
    clear_err();
    let Some(scene) = SCENE.as_mut() else {
        return fail("no active river scene");
    };
    match scene.set_manning(manning_n) {
        Ok(()) => 1,
        Err(e) => fail(rivers_error_str(&e)),
    }
}

/// Grid width (columns) of the active river scene, or `0` if none is loaded.
#[no_mangle]
pub unsafe extern "C" fn rivers_width() -> u32 {
    SCENE.as_ref().map_or(0, |s| s.field.state().width() as u32)
}

/// Grid height (rows) of the active river scene, or `0` if none is loaded.
#[no_mangle]
pub unsafe extern "C" fn rivers_height() -> u32 {
    SCENE
        .as_ref()
        .map_or(0, |s| s.field.state().height() as u32)
}

/// Cell spacing in metres of the active river scene, or `0.0` if none is loaded.
#[no_mangle]
pub unsafe extern "C" fn rivers_cell_size() -> f64 {
    SCENE.as_ref().map_or(0.0, |s| s.field.state().cell_size())
}

/// Pointer to the row-major bed elevation buffer (`width * height` `f64`s).
#[no_mangle]
pub unsafe extern "C" fn rivers_bed_ptr() -> *const f64 {
    SCENE
        .as_ref()
        .map_or(core::ptr::null(), |s| s.field.state().bed().as_ptr())
}

/// Pointer to the row-major water depth buffer (`width * height` `f64`s).
#[no_mangle]
pub unsafe extern "C" fn rivers_depth_ptr() -> *const f64 {
    SCENE
        .as_ref()
        .map_or(core::ptr::null(), |s| s.field.state().depth().as_ptr())
}

/// Pointer to the row-major x-velocity buffer (`width * height` `f64`s).
#[no_mangle]
pub unsafe extern "C" fn rivers_vx_ptr() -> *const f64 {
    SCENE.as_ref().map_or(core::ptr::null(), |s| s.vx.as_ptr())
}

/// Pointer to the row-major z-velocity buffer (`width * height` `f64`s).
#[no_mangle]
pub unsafe extern "C" fn rivers_vz_ptr() -> *const f64 {
    SCENE.as_ref().map_or(core::ptr::null(), |s| s.vz.as_ptr())
}

/// Pointer to the row-major Froude number buffer (`width * height` `f64`s).
#[no_mangle]
pub unsafe extern "C" fn rivers_froude_ptr() -> *const f64 {
    SCENE
        .as_ref()
        .map_or(core::ptr::null(), |s| s.froude.as_ptr())
}

/// Pointer to the flat summary readouts array (`rivers_readouts_len()` `f64`s).
#[no_mangle]
pub unsafe extern "C" fn rivers_readouts_ptr() -> *const f64 {
    SCENE
        .as_ref()
        .map_or(core::ptr::null(), |s| s.readouts.as_ptr())
}

/// Number of `f64` entries in the summary readouts array.
#[no_mangle]
pub unsafe extern "C" fn rivers_readouts_len() -> usize {
    SCENE.as_ref().map_or(0, |s| s.readouts.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// C ABI lifecycle builds a scene, steps, updates controls, and reports invalid codes via last_error.
    #[test]
    fn c_abi_lifecycle_and_error_reporting() {
        assert_eq!(rivers_abi_version(), 1);
        unsafe {
            assert_eq!(rivers_new(99, 0.03, 0.0, 0, 0.0), 0);
            assert!(rivers_last_error_len() > 0);

            assert_eq!(rivers_new(1, 0.03, 0.0, 0, 0.0), 1);
            assert_eq!(rivers_width(), 64);
            assert_eq!(rivers_height(), 48);
            assert_eq!(rivers_readouts_len(), 10);
            assert!(!rivers_bed_ptr().is_null());
            assert!(!rivers_depth_ptr().is_null());
            assert!(!rivers_vx_ptr().is_null());
            assert!(!rivers_vz_ptr().is_null());
            assert!(!rivers_froude_ptr().is_null());
            assert!(!rivers_readouts_ptr().is_null());

            assert_eq!(rivers_breach_dam(), 1);
            assert_eq!(rivers_set_rain(40.0), 1);
            assert_eq!(rivers_set_weir(0.3), 1);
            assert_eq!(rivers_set_manning(0.045), 1);
            assert_eq!(rivers_step(2, 0.05), 1);
            assert_eq!(rivers_set_manning(-1.0), 0);
            assert!(rivers_last_error_len() > 0);
        }
    }
}
