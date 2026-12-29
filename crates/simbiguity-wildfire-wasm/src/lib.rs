//! WebAssembly browser bridge for `simbiguity-wildfire`.
//!
//! Exposes a flat C ABI for creating, stepping, and interacting with wildfire
//! landscapes coupled to `simbiguity-terrain` and `simbiguity-wind`, and for
//! reading elevation, fuel, burn state, flame length, wind, and summary arrays
//! via typed-array views over WASM linear memory (`site/js/engines/wildfire.js`).

#![deny(missing_docs)]
#![allow(static_mut_refs)]
#![allow(clippy::missing_safety_doc)]

extern crate alloc;

mod determinism;
pub mod geometry;
pub mod lighting;
pub mod pick;
mod presets;
pub mod render_abi;
/// PBR 3D rendering context.
pub mod scene;
pub mod scenes;
#[cfg(test)]
mod tests;
pub mod textures;

use alloc::string::String;

use scene::WildfireRender;
use scenes::{PresetKind, WildfireScene};
use simbiguity_wildfire::WildfireError;

/// Active wildfire scene instance in WASM linear memory.
pub(crate) static mut SCENE: Option<WildfireScene> = None;
/// Active render instance for the scene.
pub(crate) static mut RENDER: Option<WildfireRender> = None;
/// Last UTF-8 error message read by JS via `wildfire_last_error_*`.
static mut LAST_ERR: String = String::new();

unsafe fn clear_err() {
    LAST_ERR.clear();
}

fn wildfire_error_str(err: &WildfireError) -> &'static str {
    match err {
        WildfireError::InvalidDimensions { .. } => "invalid wildfire grid dimensions",
        WildfireError::SliceLengthMismatch { .. } => "slice length mismatch",
        WildfireError::InvalidParameter { .. } => "invalid wildfire parameter",
        WildfireError::OutOfBounds { .. } => "position outside wildfire grid",
        WildfireError::UnknownFuelModel { .. } => "unknown fuel model code",
    }
}

pub(crate) unsafe fn fail(msg: &'static str) -> u32 {
    LAST_ERR.clear();
    LAST_ERR.push_str(msg);
    0
}

/// Browser ABI version spoken by this bridge (`wildfire_abi_version`).
pub const ABI_VERSION: u32 = 1;

/// Bridge ABI version checked by `site/js/engines/wildfire.js` on load.
#[no_mangle]
pub extern "C" fn wildfire_abi_version() -> u32 {
    ABI_VERSION
}

/// Pointer to the UTF-8 error message from the last failed call.
#[no_mangle]
pub unsafe extern "C" fn wildfire_last_error_ptr() -> *const u8 {
    LAST_ERR.as_ptr()
}

/// Byte length of the UTF-8 error message from the last failed call.
#[no_mangle]
pub unsafe extern "C" fn wildfire_last_error_len() -> usize {
    LAST_ERR.len()
}

/// Creates a new interactive wildfire preset scene:
/// `0=landscape, 1=flat-grass, 2=wind-ellipse, 3=hillside, 4=firebreak-hold, 5=firebreak-breach`.
///
/// Returns `1` on success, `0` on failure (read `wildfire_last_error_*`).
#[no_mangle]
pub unsafe extern "C" fn wildfire_new(
    preset_code: u32,
    wind_speed_m_s: f64,
    wind_from_deg: f64,
    dead_moisture: f64,
    fuel_override: u32,
) -> u32 {
    clear_err();
    let Some(kind) = PresetKind::from_code(preset_code) else {
        return fail("unknown wildfire preset code");
    };
    match WildfireScene::build(
        kind,
        wind_speed_m_s,
        wind_from_deg,
        dead_moisture,
        fuel_override as u16,
    ) {
        Ok(scene) => {
            RENDER = Some(WildfireRender::new(&scene));
            SCENE = Some(scene);
            1
        }
        Err(e) => fail(wildfire_error_str(&e)),
    }
}

/// Advances the active wildfire scene by `steps` fixed steps of `dt` seconds.
#[no_mangle]
pub unsafe extern "C" fn wildfire_step(steps: u32, dt: f64) -> u32 {
    clear_err();
    let Some(scene) = SCENE.as_mut() else {
        return fail("no active wildfire scene");
    };
    match scene.step(steps, dt) {
        Ok(()) => {
            if let Some(render) = RENDER.as_mut() {
                render.sync(scene);
            }
            1
        }
        Err(e) => fail(wildfire_error_str(&e)),
    }
}

/// Updates the coupled 10 m wind speed (m/s) and direction (degrees from North).
#[no_mangle]
pub unsafe extern "C" fn wildfire_set_wind(speed_m_s: f64, from_deg: f64) -> u32 {
    clear_err();
    let Some(scene) = SCENE.as_mut() else {
        return fail("no active wildfire scene");
    };
    match scene.set_wind(speed_m_s, from_deg) {
        Ok(()) => {
            if let Some(render) = RENDER.as_mut() {
                render.sync(scene);
            }
            1
        }
        Err(e) => fail(wildfire_error_str(&e)),
    }
}

/// Updates uniform dead 1-hour fuel moisture fraction (e.g. `0.06` = 6%).
#[no_mangle]
pub unsafe extern "C" fn wildfire_set_moisture(dead_1h: f64) -> u32 {
    clear_err();
    let Some(scene) = SCENE.as_mut() else {
        return fail("no active wildfire scene");
    };
    match scene.set_moisture(dead_1h) {
        Ok(()) => {
            if let Some(render) = RENDER.as_mut() {
                render.sync(scene);
            }
            1
        }
        Err(e) => fail(wildfire_error_str(&e)),
    }
}

/// Ignites the fuel at world coordinates `(x_m, z_m)` (metres).
#[no_mangle]
pub unsafe extern "C" fn wildfire_ignite(x_m: f64, z_m: f64) -> u32 {
    clear_err();
    let Some(scene) = SCENE.as_mut() else {
        return fail("no active wildfire scene");
    };
    match scene.ignite(x_m, z_m) {
        Ok(()) => {
            if let Some(render) = RENDER.as_mut() {
                render.sync(scene);
            }
            1
        }
        Err(e) => fail(wildfire_error_str(&e)),
    }
}

/// Cuts a cleared mineral-earth firebreak strip from `(x0_m, z0_m)` to `(x1_m, z1_m)`.
#[no_mangle]
pub unsafe extern "C" fn wildfire_cut_firebreak(
    x0_m: f64,
    z0_m: f64,
    x1_m: f64,
    z1_m: f64,
    half_width_m: f64,
) -> u32 {
    clear_err();
    let Some(scene) = SCENE.as_mut() else {
        return fail("no active wildfire scene");
    };
    match scene.cut_firebreak(x0_m, z0_m, x1_m, z1_m, half_width_m) {
        Ok(()) => {
            if let Some(render) = RENDER.as_mut() {
                render.sync(scene);
            }
            1
        }
        Err(e) => fail(wildfire_error_str(&e)),
    }
}

/// Drops water/retardant at `(x_m, z_m)` with radius `radius_m`, raising dead fuel moisture.
#[no_mangle]
pub unsafe extern "C" fn wildfire_drop_water(
    x_m: f64,
    z_m: f64,
    radius_m: f64,
    moisture_boost: f64,
) -> u32 {
    clear_err();
    let Some(scene) = SCENE.as_mut() else {
        return fail("no active wildfire scene");
    };
    match scene.drop_water(x_m, z_m, radius_m, moisture_boost) {
        Ok(()) => {
            if let Some(render) = RENDER.as_mut() {
                render.sync(scene);
            }
            1
        }
        Err(e) => fail(wildfire_error_str(&e)),
    }
}

/// Grid column count of the active wildfire scene.
#[no_mangle]
pub unsafe extern "C" fn wildfire_width() -> usize {
    SCENE.as_ref().map_or(0, |s| s.fire.width())
}

/// Grid row count of the active wildfire scene.
#[no_mangle]
pub unsafe extern "C" fn wildfire_height() -> usize {
    SCENE.as_ref().map_or(0, |s| s.fire.height())
}

/// Cell spacing in metres.
#[no_mangle]
pub unsafe extern "C" fn wildfire_cell_size() -> f64 {
    SCENE.as_ref().map_or(0.0, |s| s.fire.cell_size_m())
}

/// Pointer to terrain elevation `f64` array (`width * height`, metres).
#[no_mangle]
pub unsafe extern "C" fn wildfire_heights_ptr() -> *const f64 {
    SCENE
        .as_ref()
        .map_or(core::ptr::null(), |s| s.fire.heights().as_ptr())
}

/// Pointer to fuel model code `u16` array (`width * height`).
#[no_mangle]
pub unsafe extern "C" fn wildfire_fuel_ptr() -> *const u16 {
    SCENE
        .as_ref()
        .map_or(core::ptr::null(), |s| s.fuel_u16.as_ptr())
}

/// Pointer to burn state `u8` array (`0=unburned, 1=burning, 2=burned`).
#[no_mangle]
pub unsafe extern "C" fn wildfire_burn_ptr() -> *const u8 {
    SCENE
        .as_ref()
        .map_or(core::ptr::null(), |s| s.burn_u8.as_ptr())
}

/// Pointer to per-cell Byram flame length `f64` array (metres).
#[no_mangle]
pub unsafe extern "C" fn wildfire_flame_ptr() -> *const f64 {
    SCENE
        .as_ref()
        .map_or(core::ptr::null(), |s| s.fire.flame_length_map().as_ptr())
}

/// Pointer to per-cell Byram fireline intensity `f64` array (kW/m).
#[no_mangle]
pub unsafe extern "C" fn wildfire_intensity_ptr() -> *const f64 {
    SCENE
        .as_ref()
        .map_or(core::ptr::null(), |s| s.fire.intensity_map().as_ptr())
}

/// Pointer to per-cell arrival time `f64` array (seconds).
#[no_mangle]
pub unsafe extern "C" fn wildfire_arrival_ptr() -> *const f64 {
    SCENE
        .as_ref()
        .map_or(core::ptr::null(), |s| s.fire.arrival_times().as_ptr())
}

/// Pointer to per-cell midflame wind East component `f64` array (m/s).
#[no_mangle]
pub unsafe extern "C" fn wildfire_wind_x_ptr() -> *const f64 {
    SCENE
        .as_ref()
        .map_or(core::ptr::null(), |s| s.fire.wind_x().as_ptr())
}

/// Pointer to per-cell midflame wind South component `f64` array (m/s).
#[no_mangle]
pub unsafe extern "C" fn wildfire_wind_z_ptr() -> *const f64 {
    SCENE
        .as_ref()
        .map_or(core::ptr::null(), |s| s.fire.wind_z().as_ptr())
}

/// Pointer to per-cell dead 1-hour moisture `f64` array (fraction).
#[no_mangle]
pub unsafe extern "C" fn wildfire_moisture_ptr() -> *const f64 {
    SCENE
        .as_ref()
        .map_or(core::ptr::null(), |s| s.moisture_f64.as_ptr())
}

/// Pointer to the 12-element summary readouts `f64` array.
#[no_mangle]
pub unsafe extern "C" fn wildfire_readouts_ptr() -> *const f64 {
    SCENE
        .as_ref()
        .map_or(core::ptr::null(), |s| s.readouts.as_ptr())
}

/// Length of the summary readouts `f64` array (`12`).
#[no_mangle]
pub unsafe extern "C" fn wildfire_readouts_len() -> usize {
    SCENE.as_ref().map_or(0, |s| s.readouts.len())
}

/// Runs the canonical wildfire determinism scenario for `steps` fixed steps
/// and returns its 64-bit FNV-1a state fingerprint.
#[no_mangle]
pub extern "C" fn wildfire_det_probe(scenario: u32, seed: u32, steps: u32) -> u64 {
    determinism::probe(scenario, seed, steps)
}

/// Runs the canonical wildfire determinism scenario for `steps` steps,
/// snapshots and restores it across `k` replay steps, and returns the verified
/// 64-bit FNV-1a fingerprint (or `0` on replay mismatch).
#[no_mangle]
pub extern "C" fn wildfire_det_replay(scenario: u32, seed: u32, steps: u32, k: u32) -> u64 {
    determinism::replay(scenario, seed, steps, k)
}
