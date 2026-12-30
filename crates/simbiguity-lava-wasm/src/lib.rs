//! WebAssembly browser bridge for [`simbiguity_lava`].
//!
//! Exports a flat C-ABI (`lava_*`) over shared linear memory for the
//! interactive 3D volcanic flank lava showcase (`site/demos/lava/`) and
//! native-vs-WASM bit-exact determinism checks (`lava_fingerprint`).
#![deny(missing_docs)]

mod blackbody;
mod determinism;
mod geometry;
mod ground;
mod presets;
mod readouts;
mod scene;
mod status;
mod textures;
mod visual_cache;

use std::boxed::Box;
use std::format;

pub use presets::SceneKind;
pub use scene::LavaView;
pub use status::ABI_VERSION;
pub use textures::LAVA_TEX_SIZE;

fn ptr_ref<'a>(handle: usize) -> Option<&'a LavaView> {
    if handle == 0 {
        status::set_error("null lava scene handle");
        return None;
    }
    // SAFETY: Handles are created exclusively by `lava_new` via
    // `Box::into_raw` and freed once by `lava_free`.
    Some(unsafe { &*(handle as *const LavaView) })
}

fn ptr_mut<'a>(handle: usize) -> Option<&'a mut LavaView> {
    if handle == 0 {
        status::set_error("null lava scene handle");
        return None;
    }
    // SAFETY: Handles are created exclusively by `lava_new` via
    // `Box::into_raw` and freed once by `lava_free`.
    Some(unsafe { &mut *(handle as *mut LavaView) })
}

/// Returns the browser ABI version spoken by this bridge (`1`).
#[no_mangle]
pub extern "C" fn lava_abi_version() -> u32 {
    ABI_VERSION
}

/// Pointer to the last UTF-8 error message.
#[no_mangle]
pub extern "C" fn lava_last_error_ptr() -> *const u8 {
    status::last_error_ptr()
}

/// Byte length of the last UTF-8 error message.
#[no_mangle]
pub extern "C" fn lava_last_error_len() -> usize {
    status::last_error_len()
}

/// Allocates a lava scene for `scene_code` (`0 = channel`, `1 = stall`,
/// `2 = compare`) and returns its opaque handle (or `0` on error).
#[no_mangle]
pub extern "C" fn lava_new(scene_code: u32) -> usize {
    status::clear_error();
    let Some(kind) = SceneKind::from_code(scene_code) else {
        status::set_error(format!("unknown lava scene code {scene_code}"));
        return 0;
    };
    match LavaView::new(kind) {
        Ok(view) => Box::into_raw(Box::new(view)) as usize,
        Err(e) => {
            status::set_error(format!("{e}"));
            0
        }
    }
}

/// Releases a scene allocated by [`lava_new`].
#[no_mangle]
pub extern "C" fn lava_free(handle: usize) {
    if handle != 0 {
        // SAFETY: Reclaims the allocation created by `lava_new`.
        let _ = unsafe { Box::from_raw(handle as *mut LavaView) };
    }
}

/// Advances the lava flow simulation by `seconds` simulated seconds.
#[no_mangle]
pub extern "C" fn lava_advance(handle: usize, seconds: f64) -> i32 {
    status::clear_error();
    let Some(view) = ptr_mut(handle) else {
        return -1;
    };
    view.advance_seconds(seconds);
    0
}

/// Updates vent effusion rate (m³/s) and eruption temperature (K).
#[no_mangle]
pub extern "C" fn lava_set_vent(handle: usize, effusion_rate: f64, temp_k: f64) -> i32 {
    status::clear_error();
    let Some(view) = ptr_mut(handle) else {
        return -1;
    };
    match view.set_vent_params(effusion_rate, temp_k) {
        Ok(()) => 0,
        Err(e) => {
            status::set_error(format!("{e}"));
            -1
        }
    }
}

/// Switches primary magma preset (`0 = basalt`, `1 = andesite`).
#[no_mangle]
pub extern "C" fn lava_set_kind(handle: usize, lava_code: u32) -> i32 {
    status::clear_error();
    let Some(view) = ptr_mut(handle) else {
        return -1;
    };
    match view.set_lava_kind(lava_code) {
        Ok(()) => 0,
        Err(e) => {
            status::set_error(format!("{e}"));
            -1
        }
    }
}

/// Orbits the camera by `(d_yaw, d_pitch)` radians.
#[no_mangle]
pub extern "C" fn lava_orbit(handle: usize, d_yaw: f64, d_pitch: f64) -> i32 {
    status::clear_error();
    let Some(view) = ptr_mut(handle) else {
        return -1;
    };
    view.camera.orbit(d_yaw, d_pitch);
    0
}

/// Zooms the camera by multiplying distance by `factor`.
#[no_mangle]
pub extern "C" fn lava_zoom(handle: usize, factor: f64) -> i32 {
    status::clear_error();
    let Some(view) = ptr_mut(handle) else {
        return -1;
    };
    view.camera.zoom(factor);
    0
}

/// Returns the dynamic mesh version counter.
#[no_mangle]
pub extern "C" fn lava_mesh_version(handle: usize) -> u32 {
    ptr_ref(handle).map_or(0, |v| v.mesh_version())
}

/// Returns the dynamic texture version counter.
#[no_mangle]
pub extern "C" fn lava_texture_version(handle: usize) -> u32 {
    ptr_ref(handle).map_or(0, |v| v.texture_version())
}

/// Number of meshes in the scene.
#[no_mangle]
pub extern "C" fn lava_mesh_count(handle: usize) -> i32 {
    let Some(view) = ptr_ref(handle) else {
        return -1;
    };
    view.scene.meshes.len() as i32
}

/// Pointer to mesh `id`'s interleaved position+normal `f32` buffer.
#[no_mangle]
pub extern "C" fn lava_mesh_vertices_ptr(handle: usize, id: u32) -> *const f32 {
    ptr_ref(handle)
        .and_then(|v| v.scene.meshes.get(id as usize))
        .map_or(core::ptr::null(), |m| m.vertices.as_ptr())
}

/// Length in `f32`s of mesh `id`'s vertex buffer.
#[no_mangle]
pub extern "C" fn lava_mesh_vertices_len(handle: usize, id: u32) -> usize {
    ptr_ref(handle)
        .and_then(|v| v.scene.meshes.get(id as usize))
        .map_or(0, |m| m.vertices.len())
}

/// Pointer to mesh `id`'s `u32` triangle indices.
#[no_mangle]
pub extern "C" fn lava_mesh_indices_ptr(handle: usize, id: u32) -> *const u32 {
    ptr_ref(handle)
        .and_then(|v| v.scene.meshes.get(id as usize))
        .map_or(core::ptr::null(), |m| m.indices.as_ptr())
}

/// Length in `u32`s of mesh `id`'s index buffer.
#[no_mangle]
pub extern "C" fn lava_mesh_indices_len(handle: usize, id: u32) -> usize {
    ptr_ref(handle)
        .and_then(|v| v.scene.meshes.get(id as usize))
        .map_or(0, |m| m.indices.len())
}

/// Pointer to mesh `id`'s surface UV+tangent `f32` buffer.
#[no_mangle]
pub extern "C" fn lava_mesh_surface_ptr(handle: usize, id: u32) -> *const f32 {
    ptr_ref(handle)
        .and_then(|v| v.scene.meshes.get(id as usize))
        .map_or(core::ptr::null(), |m| m.surface.as_ptr())
}

/// Length in `f32`s of mesh `id`'s surface buffer.
#[no_mangle]
pub extern "C" fn lava_mesh_surface_len(handle: usize, id: u32) -> usize {
    ptr_ref(handle)
        .and_then(|v| v.scene.meshes.get(id as usize))
        .map_or(0, |m| m.surface.len())
}

/// Number of textures in the scene.
#[no_mangle]
pub extern "C" fn lava_texture_count(handle: usize) -> i32 {
    let Some(view) = ptr_ref(handle) else {
        return -1;
    };
    view.scene.textures.len() as i32
}

/// Width of texture `id` in pixels.
#[no_mangle]
pub extern "C" fn lava_texture_width(handle: usize, id: u32) -> u32 {
    ptr_ref(handle)
        .and_then(|v| v.scene.textures.get(id as usize))
        .map_or(0, |t| t.width)
}

/// Height of texture `id` in pixels.
#[no_mangle]
pub extern "C" fn lava_texture_height(handle: usize, id: u32) -> u32 {
    ptr_ref(handle)
        .and_then(|v| v.scene.textures.get(id as usize))
        .map_or(0, |t| t.height)
}

/// Returns `1` if texture `id` is sRGB, `0` if linear, or `-1` on error.
#[no_mangle]
pub extern "C" fn lava_texture_srgb(handle: usize, id: u32) -> i32 {
    let Some(view) = ptr_ref(handle) else {
        return -1;
    };
    view.scene
        .textures
        .get(id as usize)
        .map_or(-1, |t| i32::from(t.srgb))
}

/// Pointer to texture `id`'s RGBA8 pixel bytes.
#[no_mangle]
pub extern "C" fn lava_texture_pixels_ptr(handle: usize, id: u32) -> *const u8 {
    ptr_ref(handle)
        .and_then(|v| v.scene.textures.get(id as usize))
        .map_or(core::ptr::null(), |t| t.pixels.as_ptr())
}

/// Byte length of texture `id`'s RGBA8 pixel buffer.
#[no_mangle]
pub extern "C" fn lava_texture_pixels_len(handle: usize, id: u32) -> usize {
    ptr_ref(handle)
        .and_then(|v| v.scene.textures.get(id as usize))
        .map_or(0, |t| t.pixels.len())
}

/// Encodes a 3D frame for a canvas of `width × height` pixels and returns the
/// command-buffer length in `u32` words (or `-1` on error).
#[no_mangle]
pub extern "C" fn lava_encode(handle: usize, width: u32, height: u32) -> i32 {
    status::clear_error();
    let Some(view) = ptr_mut(handle) else {
        return -1;
    };
    view.encode(width, height) as i32
}

/// Pointer to the encoded `u32` draw-command buffer.
#[no_mangle]
pub extern "C" fn lava_commands_ptr(handle: usize) -> *const u32 {
    ptr_ref(handle).map_or(core::ptr::null(), |v| v.commands_ptr())
}

/// Refreshes and returns the UTF-8 byte length of the JSON readout payload.
#[no_mangle]
pub extern "C" fn lava_readouts(handle: usize) -> i32 {
    status::clear_error();
    let Some(view) = ptr_mut(handle) else {
        return -1;
    };
    view.refresh_readouts() as i32
}

/// Pointer to the UTF-8 JSON readout payload.
#[no_mangle]
pub extern "C" fn lava_text_ptr(handle: usize) -> *const u8 {
    ptr_ref(handle).map_or(core::ptr::null(), |v| v.text_ptr())
}

/// Deterministic 64-bit FNV-1a fingerprint of the lava flow state.
#[no_mangle]
pub extern "C" fn lava_fingerprint(handle: usize) -> u64 {
    ptr_ref(handle).map_or(0, |v| v.fingerprint())
}

/// Runs the canonical lava determinism scenario for `steps` fixed steps and
/// returns its 64-bit FNV-1a state fingerprint.
#[no_mangle]
pub extern "C" fn lava_det_probe(scenario: u32, seed: u32, steps: u32) -> u64 {
    determinism::probe(scenario, seed, steps)
}

/// Runs the canonical lava determinism scenario for `steps` steps, snapshots
/// and restores it across `k` replay steps, and returns the verified 64-bit
/// FNV-1a fingerprint (or `0` on replay mismatch).
#[no_mangle]
pub extern "C" fn lava_det_replay(scenario: u32, seed: u32, steps: u32, k: u32) -> u64 {
    determinism::replay(scenario, seed, steps, k)
}

#[cfg(test)]
mod tests;
