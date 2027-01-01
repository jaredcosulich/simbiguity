//! WebAssembly browser bridge for [`simbiguity_hurricanes`].
//!
//! Exports a flat C-ABI (`hurricanes_*`) over shared linear memory for the 3D
//! tropical-cyclone showcase (`site/demos/hurricanes/`), coupling
//! `simbiguity-hurricanes`, `simbiguity-weather`, and `simbiguity-render`.
#![deny(missing_docs)]

mod coast_scene;
mod coverage_texture;
mod determinism;
mod earth_coast;
mod ocean_textures;
mod presets;
mod readouts;
mod scene;
mod scene_sync;

use std::boxed::Box;
use std::cell::RefCell;
use std::format;
use std::string::String;

pub use determinism::{hurricanes_det_probe, hurricanes_det_replay};
pub use presets::{CameraMode, PresetKind, COAST_X_PHYS_M, DEFAULT_SST_C, TOWN_POS_PHYS_M};
pub use scene::{HurricaneView, COVERAGE_TEX_SIZE, SCENE_HALF_M, SCENE_PER_PHYS, SCENE_SPAN_M};

/// Browser ABI version spoken by `simbiguity-hurricanes-wasm`.
pub const ABI_VERSION: u32 = 1;

thread_local! {
    static LAST_ERROR: RefCell<String> = const { RefCell::new(String::new()) };
}

fn clear_error() {
    LAST_ERROR.with(|slot| slot.borrow_mut().clear());
}

fn set_error(msg: impl Into<String>) {
    LAST_ERROR.with(|slot| *slot.borrow_mut() = msg.into());
}

fn ptr_ref<'a>(handle: usize) -> Option<&'a HurricaneView> {
    if handle == 0 {
        set_error("null hurricane view handle");
        return None;
    }
    // SAFETY: Handles are created exclusively by `hurricanes_new` via
    // `Box::into_raw` and freed once by `hurricanes_free`.
    Some(unsafe { &*(handle as *const HurricaneView) })
}

fn ptr_mut<'a>(handle: usize) -> Option<&'a mut HurricaneView> {
    if handle == 0 {
        set_error("null hurricane view handle");
        return None;
    }
    // SAFETY: Handles are created exclusively by `hurricanes_new` via
    // `Box::into_raw` and freed once by `hurricanes_free`.
    Some(unsafe { &mut *(handle as *mut HurricaneView) })
}

/// Returns the browser ABI version (`1`).
#[no_mangle]
pub extern "C" fn hurricanes_abi_version() -> u32 {
    ABI_VERSION
}

/// Pointer to the last UTF-8 error message.
#[no_mangle]
pub extern "C" fn hurricanes_last_error_ptr() -> *const u8 {
    LAST_ERROR.with(|slot| slot.borrow().as_ptr())
}

/// Byte length of the last UTF-8 error message.
#[no_mangle]
pub extern "C" fn hurricanes_last_error_len() -> usize {
    LAST_ERROR.with(|slot| slot.borrow().len())
}

/// Allocates a new 3D hurricane showcase scene for `preset_code` (`0 = orbit`,
/// `1 = eye`, `2 = sst-warm`, `3 = landfall`, `4 = southern`, `5 = equator`).
/// Returns an opaque handle, or `0` on error.
#[no_mangle]
pub extern "C" fn hurricanes_new(preset_code: u32) -> usize {
    clear_error();
    let Some(preset) = PresetKind::from_code(preset_code) else {
        set_error(format!("unknown hurricane preset code {preset_code}"));
        return 0;
    };
    match HurricaneView::new(preset) {
        Ok(view) => Box::into_raw(Box::new(view)) as usize,
        Err(e) => {
            set_error(format!("{e}"));
            0
        }
    }
}

/// Releases a hurricane view allocated by [`hurricanes_new`].
#[no_mangle]
pub extern "C" fn hurricanes_free(handle: usize) {
    if handle != 0 {
        // SAFETY: Reclaims the allocation created by `hurricanes_new`.
        let _ = unsafe { Box::from_raw(handle as *mut HurricaneView) };
    }
}

/// Switches the active view to `preset_code` (`0..=5`).
#[no_mangle]
pub extern "C" fn hurricanes_preset(handle: usize, preset_code: u32) -> i32 {
    clear_error();
    let Some(view) = ptr_mut(handle) else {
        return -1;
    };
    let Some(preset) = PresetKind::from_code(preset_code) else {
        set_error(format!("unknown hurricane preset code {preset_code}"));
        return -1;
    };
    match view.set_preset(preset) {
        Ok(()) => 0,
        Err(e) => {
            set_error(format!("{e}"));
            -1
        }
    }
}

/// Advances the hurricane simulation by `hours` simulated hours.
#[no_mangle]
pub extern "C" fn hurricanes_step(handle: usize, hours: f64) -> i32 {
    clear_error();
    let Some(view) = ptr_mut(handle) else {
        return -1;
    };
    match view.step_hours(hours) {
        Ok(()) => 0,
        Err(e) => {
            set_error(format!("{e}"));
            -1
        }
    }
}

/// Sets sea-surface temperature in degrees Celsius (`18..=36 °C`).
#[no_mangle]
pub extern "C" fn hurricanes_set_sst(handle: usize, sst_c: f64) -> i32 {
    clear_error();
    let Some(view) = ptr_mut(handle) else {
        return -1;
    };
    match view.set_sst(sst_c) {
        Ok(()) => 0,
        Err(e) => {
            set_error(format!("{e}"));
            -1
        }
    }
}

/// Sets tropopause outflow temperature in degrees Celsius (`-95..=-20 °C`).
#[no_mangle]
pub extern "C" fn hurricanes_set_outflow(handle: usize, outflow_c: f64) -> i32 {
    clear_error();
    let Some(view) = ptr_mut(handle) else {
        return -1;
    };
    match view.set_outflow(outflow_c) {
        Ok(()) => 0,
        Err(e) => {
            set_error(format!("{e}"));
            -1
        }
    }
}

/// Sets storm latitude in degrees (`-60..=60°`), flipping spin across the equator.
#[no_mangle]
pub extern "C" fn hurricanes_set_latitude(handle: usize, lat_deg: f64) -> i32 {
    clear_error();
    let Some(view) = ptr_mut(handle) else {
        return -1;
    };
    match view.set_latitude(lat_deg) {
        Ok(()) => 0,
        Err(e) => {
            set_error(format!("{e}"));
            -1
        }
    }
}

/// Sets steering track velocity `(steer_x_m_s, steer_y_m_s)` in `m/s`.
#[no_mangle]
pub extern "C" fn hurricanes_set_track(handle: usize, steer_x_m_s: f64, steer_y_m_s: f64) -> i32 {
    clear_error();
    let Some(view) = ptr_mut(handle) else {
        return -1;
    };
    match view.set_track(steer_x_m_s, steer_y_m_s) {
        Ok(()) => 0,
        Err(e) => {
            set_error(format!("{e}"));
            -1
        }
    }
}

/// Triggers (`enable != 0`) or resets (`enable == 0`) steering the storm ashore.
#[no_mangle]
pub extern "C" fn hurricanes_landfall(handle: usize, enable: u32) -> i32 {
    clear_error();
    let Some(view) = ptr_mut(handle) else {
        return -1;
    };
    view.set_landfall(enable != 0);
    0
}

/// Switches camera mode (`0 = orbit`, `1 = eye`).
#[no_mangle]
pub extern "C" fn hurricanes_set_camera_mode(handle: usize, mode_code: u32) -> i32 {
    clear_error();
    let Some(view) = ptr_mut(handle) else {
        return -1;
    };
    let Some(mode) = CameraMode::from_code(mode_code) else {
        set_error(format!("unknown camera mode code {mode_code}"));
        return -1;
    };
    view.set_camera_mode(mode);
    0
}

/// Orbits the active camera by `(d_yaw, d_pitch)` radians.
#[no_mangle]
pub extern "C" fn hurricanes_orbit(handle: usize, d_yaw: f64, d_pitch: f64) -> i32 {
    clear_error();
    let Some(view) = ptr_mut(handle) else {
        return -1;
    };
    view.orbit(d_yaw, d_pitch);
    0
}

/// Zooms the active camera by multiplicative `factor`.
#[no_mangle]
pub extern "C" fn hurricanes_zoom(handle: usize, factor: f64) -> i32 {
    clear_error();
    let Some(view) = ptr_mut(handle) else {
        return -1;
    };
    view.zoom(factor);
    0
}

/// Returns the static mesh revision counter.
#[no_mangle]
pub extern "C" fn hurricanes_mesh_version(handle: usize) -> u32 {
    ptr_ref(handle).map_or(0, HurricaneView::mesh_version)
}

/// Returns the dynamic texture revision counter (bumped whenever cloud coverage
/// or ocean waves update).
#[no_mangle]
pub extern "C" fn hurricanes_texture_version(handle: usize) -> u32 {
    ptr_ref(handle).map_or(0, HurricaneView::texture_version)
}

/// Encodes one WebGL2 draw-command buffer frame for viewport `width × height`
/// and returns its word count, or `-1` on error.
#[no_mangle]
pub extern "C" fn hurricanes_encode(handle: usize, width: u32, height: u32) -> i32 {
    clear_error();
    let Some(view) = ptr_mut(handle) else {
        return -1;
    };
    view.encode(width, height) as i32
}

/// Pointer to the encoded draw-command buffer words.
#[no_mangle]
pub extern "C" fn hurricanes_commands_ptr(handle: usize) -> *const u32 {
    ptr_ref(handle).map_or(core::ptr::null(), HurricaneView::commands_ptr)
}

/// Number of meshes in the 3D hurricane scene.
#[no_mangle]
pub extern "C" fn hurricanes_mesh_count(handle: usize) -> i32 {
    ptr_ref(handle).map_or(-1, |v| v.scene.meshes.len() as i32)
}

/// Pointer to interleaved vertex floats for mesh `id`.
#[no_mangle]
pub extern "C" fn hurricanes_mesh_vertices_ptr(handle: usize, id: u32) -> *const f32 {
    ptr_ref(handle)
        .and_then(|v| v.scene.meshes.get(id as usize))
        .map_or(core::ptr::null(), |m| m.vertices.as_ptr())
}

/// Float count of interleaved vertices for mesh `id`.
#[no_mangle]
pub extern "C" fn hurricanes_mesh_vertices_len(handle: usize, id: u32) -> usize {
    ptr_ref(handle)
        .and_then(|v| v.scene.meshes.get(id as usize))
        .map_or(0, |m| m.vertices.len())
}

/// Pointer to `u32` triangle indices for mesh `id`.
#[no_mangle]
pub extern "C" fn hurricanes_mesh_indices_ptr(handle: usize, id: u32) -> *const u32 {
    ptr_ref(handle)
        .and_then(|v| v.scene.meshes.get(id as usize))
        .map_or(core::ptr::null(), |m| m.indices.as_ptr())
}

/// Index count for mesh `id`.
#[no_mangle]
pub extern "C" fn hurricanes_mesh_indices_len(handle: usize, id: u32) -> usize {
    ptr_ref(handle)
        .and_then(|v| v.scene.meshes.get(id as usize))
        .map_or(0, |m| m.indices.len())
}

/// Pointer to optional UV/tangent surface floats for mesh `id`.
#[no_mangle]
pub extern "C" fn hurricanes_mesh_surface_ptr(handle: usize, id: u32) -> *const f32 {
    ptr_ref(handle)
        .and_then(|v| v.scene.meshes.get(id as usize))
        .map_or(core::ptr::null(), |m| m.surface.as_ptr())
}

/// Float count of optional UV/tangent surface attributes for mesh `id`.
#[no_mangle]
pub extern "C" fn hurricanes_mesh_surface_len(handle: usize, id: u32) -> usize {
    ptr_ref(handle)
        .and_then(|v| v.scene.meshes.get(id as usize))
        .map_or(0, |m| m.surface.len())
}

/// Number of 2D textures owned by the 3D hurricane scene.
#[no_mangle]
pub extern "C" fn hurricanes_texture_count(handle: usize) -> i32 {
    ptr_ref(handle).map_or(-1, |v| v.scene.textures.len() as i32)
}

/// Width in texels of texture `id`.
#[no_mangle]
pub extern "C" fn hurricanes_texture_width(handle: usize, id: u32) -> u32 {
    ptr_ref(handle)
        .and_then(|v| v.scene.textures.get(id as usize))
        .map_or(0, |t| t.width)
}

/// Height in texels of texture `id`.
#[no_mangle]
pub extern "C" fn hurricanes_texture_height(handle: usize, id: u32) -> u32 {
    ptr_ref(handle)
        .and_then(|v| v.scene.textures.get(id as usize))
        .map_or(0, |t| t.height)
}

/// Returns `1` if texture `id` is sRGB, `0` if linear, or `-1` on invalid handle/id.
#[no_mangle]
pub extern "C" fn hurricanes_texture_srgb(handle: usize, id: u32) -> i32 {
    ptr_ref(handle)
        .and_then(|v| v.scene.textures.get(id as usize))
        .map_or(-1, |t| i32::from(t.srgb))
}

/// Pointer to RGBA8 pixel bytes of texture `id`.
#[no_mangle]
pub extern "C" fn hurricanes_texture_pixels_ptr(handle: usize, id: u32) -> *const u8 {
    ptr_ref(handle)
        .and_then(|v| v.scene.textures.get(id as usize))
        .map_or(core::ptr::null(), |t| t.pixels.as_ptr())
}

/// Byte length of RGBA8 pixel bytes of texture `id`.
#[no_mangle]
pub extern "C" fn hurricanes_texture_pixels_len(handle: usize, id: u32) -> usize {
    ptr_ref(handle)
        .and_then(|v| v.scene.textures.get(id as usize))
        .map_or(0, |t| t.pixels.len())
}

/// Side length (voxels per axis) of the 3D Perlin–Worley cloud noise volume.
#[no_mangle]
pub extern "C" fn hurricanes_cloud_volume_size(handle: usize) -> u32 {
    ptr_ref(handle).map_or(0, |v| v.cloud_volume.size)
}

/// Pointer to the 3D cloud noise volume `R8` bytes (`size³`).
#[no_mangle]
pub extern "C" fn hurricanes_cloud_volume_ptr(handle: usize) -> *const u8 {
    ptr_ref(handle).map_or(core::ptr::null(), |v| v.cloud_volume.data.as_ptr())
}

/// Byte length of the 3D cloud noise volume (`size³`).
#[no_mangle]
pub extern "C" fn hurricanes_cloud_volume_len(handle: usize) -> usize {
    ptr_ref(handle).map_or(0, |v| v.cloud_volume.data.len())
}

/// Returns the byte length of the UTF-8 JSON readout buffer (read via
/// [`hurricanes_text_ptr`]), or `-1` on invalid handle.
#[no_mangle]
pub extern "C" fn hurricanes_readouts(handle: usize) -> i32 {
    clear_error();
    let Some(view) = ptr_ref(handle) else {
        return -1;
    };
    view.text_len() as i32
}

/// Pointer to the UTF-8 JSON readout buffer.
#[no_mangle]
pub extern "C" fn hurricanes_text_ptr(handle: usize) -> *const u8 {
    ptr_ref(handle).map_or(core::ptr::null(), HurricaneView::text_ptr)
}

/// Deterministic 64-bit FNV-1a fingerprint over the storm state and grids.
#[no_mangle]
pub extern "C" fn hurricanes_fingerprint(handle: usize) -> u64 {
    ptr_ref(handle).map_or(0, HurricaneView::fingerprint)
}

#[cfg(test)]
mod tests;
