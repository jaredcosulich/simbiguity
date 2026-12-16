//! WebAssembly browser bridge for [`simbiguity_snow`].
//!
//! Exports a flat C-ABI (`snow_*`) for the interactive 3D Winter Garden demo
//! (`site/demos/winter/`) and for native-vs-WASM determinism verification
//! (`snow_fingerprint`).
#![deny(missing_docs)]

mod bake;
mod crystal_ffi;
mod crystal_view;
mod determinism;
mod geometry;
mod layout;
mod presets;
mod readouts;
mod scene;
mod status;
mod visuals;

#[cfg(test)]
mod tests;

use std::boxed::Box;
use std::format;

pub use crystal_ffi::{
    snow_crystal_clear_path, snow_crystal_fingerprint, snow_crystal_free, snow_crystal_new,
    snow_crystal_pixels_ptr, snow_crystal_push_layer, snow_crystal_readouts, snow_crystal_render,
    snow_crystal_reset, snow_crystal_run_path, snow_crystal_set_conditions, snow_crystal_step,
    snow_crystal_text_ptr,
};
pub use crystal_view::CrystalView;
pub use presets::SceneKind;
pub use scene::{WinterView, SUBSTEP_S};
pub use status::ABI_VERSION;

fn ptr_ref<'a>(handle: usize) -> Option<&'a WinterView> {
    if handle == 0 {
        status::set_error("null snow scene handle");
        return None;
    }
    // SAFETY: Handles are created exclusively by `snow_new` via `Box::into_raw`
    // and freed once by `snow_free`.
    Some(unsafe { &*(handle as *const WinterView) })
}

fn ptr_mut<'a>(handle: usize) -> Option<&'a mut WinterView> {
    if handle == 0 {
        status::set_error("null snow scene handle");
        return None;
    }
    // SAFETY: Handles are created exclusively by `snow_new` via `Box::into_raw`
    // and freed once by `snow_free`.
    Some(unsafe { &mut *(handle as *mut WinterView) })
}

/// Returns the browser ABI version spoken by this bridge (`1`).
#[no_mangle]
pub extern "C" fn snow_abi_version() -> u32 {
    ABI_VERSION
}

/// Pointer to the last UTF-8 error message.
#[no_mangle]
pub extern "C" fn snow_last_error_ptr() -> *const u8 {
    status::last_error_ptr()
}

/// Byte length of the last UTF-8 error message.
#[no_mangle]
pub extern "C" fn snow_last_error_len() -> usize {
    status::last_error_len()
}

/// Allocates a winter garden scene for `scene_code` (`0..=4`) and returns its
/// opaque handle (or `0` on error).
#[no_mangle]
pub extern "C" fn snow_new(scene_code: u32) -> usize {
    status::clear_error();
    let Some(kind) = SceneKind::from_code(scene_code) else {
        status::set_error(format!("unknown snow scene code {scene_code}"));
        return 0;
    };
    match WinterView::new(kind) {
        Ok(view) => Box::into_raw(Box::new(view)) as usize,
        Err(e) => {
            status::set_error(format!("{e}"));
            0
        }
    }
}

/// Releases a scene allocated by [`snow_new`].
#[no_mangle]
pub extern "C" fn snow_free(handle: usize) {
    if handle != 0 {
        // SAFETY: Reclaims the allocation created by `snow_new`.
        let _ = unsafe { Box::from_raw(handle as *mut WinterView) };
    }
}

/// Advances the simulation by `seconds` (simulated seconds).
#[no_mangle]
pub extern "C" fn snow_advance(handle: usize, seconds: f64) -> i32 {
    status::clear_error();
    let Some(view) = ptr_mut(handle) else {
        return -1;
    };
    view.advance(seconds);
    0
}

/// Overrides the air temperature in °C (pass NaN to resume scripted weather).
#[no_mangle]
pub extern "C" fn snow_set_temp(handle: usize, temp_c: f64) -> i32 {
    status::clear_error();
    let Some(view) = ptr_mut(handle) else {
        return -1;
    };
    view.set_temp(temp_c);
    0
}

/// Overrides the precipitation rate in mm/h (pass NaN to resume scripted weather).
#[no_mangle]
pub extern "C" fn snow_set_precip(handle: usize, mm_per_h: f64) -> i32 {
    status::clear_error();
    let Some(view) = ptr_mut(handle) else {
        return -1;
    };
    view.set_precip(mm_per_h);
    0
}

/// Orbits the camera by `(d_yaw, d_pitch)` radians.
#[no_mangle]
pub extern "C" fn snow_orbit(handle: usize, d_yaw: f64, d_pitch: f64) -> i32 {
    status::clear_error();
    let Some(view) = ptr_mut(handle) else {
        return -1;
    };
    view.camera.orbit(d_yaw, d_pitch);
    0
}

/// Zooms the camera by multiplying distance by `factor`.
#[no_mangle]
pub extern "C" fn snow_zoom(handle: usize, factor: f64) -> i32 {
    status::clear_error();
    let Some(view) = ptr_mut(handle) else {
        return -1;
    };
    view.camera.zoom(factor);
    0
}

/// Number of meshes in the scene.
#[no_mangle]
pub extern "C" fn snow_mesh_count(handle: usize) -> i32 {
    let Some(view) = ptr_ref(handle) else {
        return -1;
    };
    view.scene.meshes.len() as i32
}

/// Pointer to mesh `id`'s interleaved position+normal `f32` buffer.
#[no_mangle]
pub extern "C" fn snow_mesh_vertices_ptr(handle: usize, id: u32) -> *const f32 {
    ptr_ref(handle)
        .and_then(|v| v.scene.meshes.get(id as usize))
        .map_or(core::ptr::null(), |m| m.vertices.as_ptr())
}

/// Length in `f32`s of mesh `id`'s vertex buffer.
#[no_mangle]
pub extern "C" fn snow_mesh_vertices_len(handle: usize, id: u32) -> usize {
    ptr_ref(handle)
        .and_then(|v| v.scene.meshes.get(id as usize))
        .map_or(0, |m| m.vertices.len())
}

/// Pointer to mesh `id`'s `u32` triangle indices.
#[no_mangle]
pub extern "C" fn snow_mesh_indices_ptr(handle: usize, id: u32) -> *const u32 {
    ptr_ref(handle)
        .and_then(|v| v.scene.meshes.get(id as usize))
        .map_or(core::ptr::null(), |m| m.indices.as_ptr())
}

/// Length in `u32`s of mesh `id`'s index buffer.
#[no_mangle]
pub extern "C" fn snow_mesh_indices_len(handle: usize, id: u32) -> usize {
    ptr_ref(handle)
        .and_then(|v| v.scene.meshes.get(id as usize))
        .map_or(0, |m| m.indices.len())
}

/// Pointer to mesh `id`'s interleaved UV+tangent `f32` buffer.
#[no_mangle]
pub extern "C" fn snow_mesh_surface_ptr(handle: usize, id: u32) -> *const f32 {
    ptr_ref(handle)
        .and_then(|v| v.scene.meshes.get(id as usize))
        .map_or(core::ptr::null(), |m| m.surface.as_ptr())
}

/// Length in `f32`s of mesh `id`'s surface UV+tangent buffer.
#[no_mangle]
pub extern "C" fn snow_mesh_surface_len(handle: usize, id: u32) -> usize {
    ptr_ref(handle)
        .and_then(|v| v.scene.meshes.get(id as usize))
        .map_or(0, |m| m.surface.len())
}

/// Number of dynamic textures in the scene.
#[no_mangle]
pub extern "C" fn snow_texture_count(handle: usize) -> i32 {
    let Some(view) = ptr_ref(handle) else {
        return -1;
    };
    view.scene.textures.len() as i32
}

/// Width in texels of texture `id`.
#[no_mangle]
pub extern "C" fn snow_texture_width(handle: usize, id: u32) -> u32 {
    ptr_ref(handle)
        .and_then(|v| v.scene.textures.get(id as usize))
        .map_or(0, |t| t.width)
}

/// Height in texels of texture `id`.
#[no_mangle]
pub extern "C" fn snow_texture_height(handle: usize, id: u32) -> u32 {
    ptr_ref(handle)
        .and_then(|v| v.scene.textures.get(id as usize))
        .map_or(0, |t| t.height)
}

/// `1` if texture `id` is sRGB-encoded, `0` for linear data, `-1` on error.
#[no_mangle]
pub extern "C" fn snow_texture_srgb(handle: usize, id: u32) -> i32 {
    let Some(view) = ptr_ref(handle) else {
        return -1;
    };
    match view.scene.textures.get(id as usize) {
        Some(t) => i32::from(t.srgb),
        None => {
            status::set_error(format!("texture {id} out of range"));
            -1
        }
    }
}

/// Pointer to texture `id`'s RGBA8 pixels.
#[no_mangle]
pub extern "C" fn snow_texture_pixels_ptr(handle: usize, id: u32) -> *const u8 {
    ptr_ref(handle)
        .and_then(|v| v.scene.textures.get(id as usize))
        .map_or(core::ptr::null(), |t| t.pixels.as_ptr())
}

/// Byte length of texture `id`'s RGBA8 pixel buffer.
#[no_mangle]
pub extern "C" fn snow_texture_pixels_len(handle: usize, id: u32) -> usize {
    ptr_ref(handle)
        .and_then(|v| v.scene.textures.get(id as usize))
        .map_or(0, |t| t.pixels.len())
}

/// Encodes one frame of draw commands for `width × height` pixels and returns
/// the number of `u32` words written (or `-1` on error).
#[no_mangle]
pub extern "C" fn snow_encode(handle: usize, width: u32, height: u32) -> i32 {
    status::clear_error();
    let Some(view) = ptr_mut(handle) else {
        return -1;
    };
    view.encode(width, height).len() as i32
}

/// Pointer to the most recently encoded draw-command buffer (`u32` words).
#[no_mangle]
pub extern "C" fn snow_commands_ptr(handle: usize) -> *const u32 {
    ptr_ref(handle).map_or(core::ptr::null(), |v| v.encode_ptr())
}

/// Formats live physical readouts as JSON and returns byte length (`-1` on error).
#[no_mangle]
pub extern "C" fn snow_readouts(handle: usize) -> i32 {
    status::clear_error();
    let Some(view) = ptr_mut(handle) else {
        return -1;
    };
    view.write_readouts().len() as i32
}

/// Pointer to the JSON buffer filled by [`snow_readouts`].
#[no_mangle]
pub extern "C" fn snow_text_ptr(handle: usize) -> *const u8 {
    ptr_ref(handle).map_or(core::ptr::null(), |v| v.text_ptr())
}

/// Deterministic 64-bit FNV-1a fingerprint over the snowpack and pond-ice
/// simulation state, for verifying bit-identical native vs WASM execution.
#[no_mangle]
pub extern "C" fn snow_fingerprint(handle: usize) -> u64 {
    ptr_ref(handle).map_or(0, |v| v.cover.fingerprint())
}

/// Runs the canonical snow determinism scenario for `steps` fixed steps and
/// returns its 64-bit FNV-1a state fingerprint.
#[no_mangle]
pub extern "C" fn snow_det_probe(scenario: u32, seed: u32, steps: u32) -> u64 {
    determinism::probe(scenario, seed, steps)
}

/// Runs the canonical snow determinism scenario for `steps` steps, snapshots
/// and restores it across `k` replay steps, and returns the verified 64-bit
/// FNV-1a fingerprint (or `0` on replay mismatch).
#[no_mangle]
pub extern "C" fn snow_det_replay(scenario: u32, seed: u32, steps: u32, k: u32) -> u64 {
    determinism::replay(scenario, seed, steps, k)
}

impl WinterView {
    pub(crate) fn encode_ptr(&self) -> *const u32 {
        self.out_ptr()
    }

    pub(crate) fn text_ptr(&self) -> *const u8 {
        self.readout_ptr()
    }
}
