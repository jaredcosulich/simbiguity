//! WebAssembly browser bridge for [`simbiguity_quakes`].
//!
//! Exports a flat C-ABI (`quakes_*`) over linear memory for the interactive
//! Earthquakes from Sticking Faults showcase (`site/demos/quakes/`).
#![deny(missing_docs)]

mod scenes;
mod state;
mod sync;

use core::cell::RefCell;

use simbiguity_core::Simulation;
use simbiguity_math::{float::clamp_f64, Vec2};
use simbiguity_quakes::{BkInput, SingleBlockInput};

use crate::scenes::{build_scene, set_scene_params, step_scene, trigger_scene_quake};
use crate::state::{ActiveScene, BridgeState, SEISMOGRAM_SAMPLES};

/// Browser ABI version spoken by this bridge.
pub const ABI_VERSION: u32 = 1;

thread_local! {
    static STATE: RefCell<BridgeState> = RefCell::new(BridgeState::new());
}

/// Returns the browser ABI version spoken by this bridge (`1`).
#[no_mangle]
pub extern "C" fn quakes_abi_version() -> u32 {
    ABI_VERSION
}

/// Pointer to the last UTF-8 error message.
#[no_mangle]
pub extern "C" fn quakes_last_error_ptr() -> *const u8 {
    STATE.with(|s| s.borrow().last_error.as_ptr())
}

/// Byte length of the last UTF-8 error message.
#[no_mangle]
pub extern "C" fn quakes_last_error_len() -> usize {
    STATE.with(|s| s.borrow().last_error.len())
}

/// Creates a new quakes scene (`0 = block`, `1 = ofc`, `2 = triangulate`, `3 = waves`).
/// Returns `0` on success or `-1` on error.
#[no_mangle]
pub extern "C" fn quakes_new(scene_code: u32, param_a: f64, param_b: f64, seed: u32) -> i32 {
    STATE.with(|cell| {
        let mut st = cell.borrow_mut();
        st.last_error = "";
        match build_scene(scene_code, param_a, param_b, u64::from(seed)) {
            Ok(scene) => {
                st.scene = Some(scene);
                st.sync_buffers();
                0
            }
            Err(msg) => {
                st.last_error = msg;
                -1
            }
        }
    })
}

/// Advances the active scene by `steps` fixed steps of duration `dt` seconds.
#[no_mangle]
pub extern "C" fn quakes_step(steps: u32, dt: f64) -> i32 {
    STATE.with(|cell| {
        let mut st = cell.borrow_mut();
        st.last_error = "";
        let Some(scene) = st.scene.as_mut() else {
            st.last_error = "no active quakes scene";
            return -1;
        };
        let n = steps.min(4_000);
        let step_dt = if dt.is_finite() && dt > 0.0 {
            dt.min(5.0)
        } else {
            1.0 / 30.0
        };
        step_scene(scene, n, step_dt);
        st.sync_buffers();
        0
    })
}

/// Updates scene-specific parameters live without resetting the scene.
#[no_mangle]
pub extern "C" fn quakes_set_params(param_a: f64, param_b: f64, param_c: f64) -> i32 {
    STATE.with(|cell| {
        let mut st = cell.borrow_mut();
        st.last_error = "";
        let Some(scene) = st.scene.as_mut() else {
            st.last_error = "no active quakes scene";
            return -1;
        };
        set_scene_params(scene, param_a, param_b, param_c);
        st.sync_buffers();
        0
    })
}

/// Interactively drags the tectonic loader bar in scene 0 (relative if `is_absolute == 0`,
/// absolute position if `is_absolute != 0`).
#[no_mangle]
pub extern "C" fn quakes_drag_driver(value: f64, is_absolute: u32) -> i32 {
    STATE.with(|cell| {
        let mut st = cell.borrow_mut();
        st.last_error = "";
        if !value.is_finite() {
            st.last_error = "non-finite driver drag value";
            return -1;
        }
        let Some(ActiveScene::Block { single, chain, .. }) = st.scene.as_mut() else {
            st.last_error = "drag_driver requires block scene";
            return -1;
        };
        if let Some(sb) = single.as_mut() {
            if is_absolute != 0 {
                sb.apply(SingleBlockInput::SetDriverPosition(value));
            } else {
                sb.apply(SingleBlockInput::PullDriver(value));
            }
        } else if let Some(bk) = chain.as_mut() {
            if is_absolute != 0 {
                bk.apply(BkInput::SetDriverPosition(value));
            } else {
                bk.apply(BkInput::PullDriver(value));
            }
        }
        st.sync_buffers();
        0
    })
}

/// Triggers a new earthquake at `(x_km, y_km)` with `magnitude` (scenes 2 & 3) or
/// injects extra shear stress at grid cell `(x_km, y_km)` in the OFC fault (scene 1).
#[no_mangle]
pub extern "C" fn quakes_trigger_quake(x_km: f64, y_km: f64, magnitude: f64) -> i32 {
    STATE.with(|cell| {
        let mut st = cell.borrow_mut();
        st.last_error = "";
        if !x_km.is_finite() || !y_km.is_finite() || !magnitude.is_finite() {
            st.last_error = "non-finite quake coordinates or magnitude";
            return -1;
        }
        let Some(scene) = st.scene.as_mut() else {
            st.last_error = "no active quakes scene";
            return -1;
        };
        if let Err(msg) = trigger_scene_quake(scene, x_km, y_km, magnitude) {
            st.last_error = msg;
            return -1;
        }
        st.sync_buffers();
        0
    })
}

/// Moves seismic station `index` (`0..3`) in the triangulation scene to `(x_km, y_km)`.
#[no_mangle]
pub extern "C" fn quakes_set_station(index: u32, x_km: f64, y_km: f64) -> i32 {
    STATE.with(|cell| {
        let mut st = cell.borrow_mut();
        st.last_error = "";
        if !x_km.is_finite() || !y_km.is_finite() {
            st.last_error = "non-finite station coordinates";
            return -1;
        }
        let Some(ActiveScene::Triangulate { stations, .. }) = st.scene.as_mut() else {
            st.last_error = "set_station requires triangulate scene";
            return -1;
        };
        let idx = index as usize;
        if idx >= stations.len() {
            st.last_error = "station index out of bounds";
            return -1;
        }
        stations[idx] = Vec2::new(clamp_f64(x_km, -95.0, 95.0), clamp_f64(y_km, -95.0, 95.0));
        st.sync_buffers();
        0
    })
}

/// Pointer to the 24-element `f64` readouts buffer.
#[no_mangle]
pub extern "C" fn quakes_readouts_ptr() -> *const f64 {
    STATE.with(|s| s.borrow().readouts.as_ptr())
}

/// Length of the `f64` readouts buffer (`24`).
#[no_mangle]
pub extern "C" fn quakes_readouts_len() -> usize {
    STATE.with(|s| s.borrow().readouts.len())
}

/// Pointer to packed spring-block descriptors (`[pos, vel, force, threshold, slipping]` × N).
#[no_mangle]
pub extern "C" fn quakes_blocks_ptr() -> *const f64 {
    STATE.with(|s| s.borrow().blocks.as_ptr())
}

/// Number of spring-blocks currently packed (`blocks.len() / 5`).
#[no_mangle]
pub extern "C" fn quakes_blocks_count() -> usize {
    STATE.with(|s| s.borrow().blocks.len() / 5)
}

/// Pointer to rolling spring-block history (`[t, force, vel, driver_pos]` × M).
#[no_mangle]
pub extern "C" fn quakes_history_ptr() -> *const f64 {
    STATE.with(|s| s.borrow().history.as_ptr())
}

/// Number of samples in the rolling spring-block history (`history.len() / 4`).
#[no_mangle]
pub extern "C" fn quakes_history_len() -> usize {
    STATE.with(|s| s.borrow().history.len() / 4)
}

/// OFC grid width in cells (`0` outside scene 1).
#[no_mangle]
pub extern "C" fn quakes_grid_width() -> u32 {
    STATE.with(|s| s.borrow().grid_width)
}

/// OFC grid height in cells (`0` outside scene 1).
#[no_mangle]
pub extern "C" fn quakes_grid_height() -> u32 {
    STATE.with(|s| s.borrow().grid_height)
}

/// Pointer to normalised OFC stress grid (`f32`, length `width * height`).
#[no_mangle]
pub extern "C" fn quakes_stress_ptr() -> *const f32 {
    STATE.with(|s| s.borrow().stress_f32.as_ptr())
}

/// Pointer to OFC latest rupture flash grid (`f32`, length `width * height`).
#[no_mangle]
pub extern "C" fn quakes_rupture_ptr() -> *const f32 {
    STATE.with(|s| s.borrow().rupture_f32.as_ptr())
}

/// Pointer to Gutenberg–Richter histogram (`[mw, incremental, cumulative]` × B).
#[no_mangle]
pub extern "C" fn quakes_hist_ptr() -> *const f64 {
    STATE.with(|s| s.borrow().gr_hist.as_ptr())
}

/// Number of Gutenberg–Richter histogram bins (`gr_hist.len() / 3`).
#[no_mangle]
pub extern "C" fn quakes_hist_bins() -> usize {
    STATE.with(|s| s.borrow().gr_hist.len() / 3)
}

/// Pointer to packed seismic station descriptors (stride 10 `f64`).
#[no_mangle]
pub extern "C" fn quakes_stations_ptr() -> *const f64 {
    STATE.with(|s| s.borrow().stations_buf.as_ptr())
}

/// Number of seismic stations (`stations_buf.len() / 10`).
#[no_mangle]
pub extern "C" fn quakes_stations_count() -> usize {
    STATE.with(|s| s.borrow().stations_buf.len() / 10)
}

/// Pointer to packed seismogram samples (`f32`, `stations_count * SEISMOGRAM_SAMPLES`).
#[no_mangle]
pub extern "C" fn quakes_seismogram_ptr() -> *const f32 {
    STATE.with(|s| s.borrow().seismogram_buf.as_ptr())
}

/// Number of samples per station in the seismogram buffer (`240`).
#[no_mangle]
pub extern "C" fn quakes_seismogram_samples() -> usize {
    SEISMOGRAM_SAMPLES
}

/// Deterministic 64-bit FNV-1a fingerprint over the current exported state.
#[no_mangle]
pub extern "C" fn quakes_fingerprint() -> u64 {
    STATE.with(|s| s.borrow().fingerprint())
}
