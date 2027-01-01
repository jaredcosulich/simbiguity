//! WebAssembly browser bridge for [`simbiguity_aeolian`].
//!
//! Exports a flat C-ABI (`aeolian_*`) over shared linear memory for the
//! interactive 3D Dunes & Snow Drifts showcase (`site/demos/dunes/`) and
//! native-vs-WASM bit-exact determinism verification (`aeolian_fingerprint`).
#![deny(missing_docs)]

#[cfg(test)]
mod boot_tests;
mod determinism;
mod geometry;
mod ground;
mod presets;
mod readouts;
mod scene;
mod status;
#[cfg(test)]
mod tests;

use std::boxed::Box;
use std::format;

pub use geometry::DUNE_TEX_SIZE;
pub use presets::{MaterialKind, SceneKind};
pub use scene::AeolianView;
pub use status::ABI_VERSION;

fn ptr_ref<'a>(handle: usize) -> Option<&'a AeolianView> {
    if handle == 0 {
        status::set_error("null aeolian scene handle");
        return None;
    }
    // SAFETY: Handles are created exclusively by `aeolian_new` via
    // `Box::into_raw` and freed once by `aeolian_free`.
    Some(unsafe { &*(handle as *const AeolianView) })
}

fn ptr_mut<'a>(handle: usize) -> Option<&'a mut AeolianView> {
    if handle == 0 {
        status::set_error("null aeolian scene handle");
        return None;
    }
    // SAFETY: Handles are created exclusively by `aeolian_new` via
    // `Box::into_raw` and freed once by `aeolian_free`.
    Some(unsafe { &mut *(handle as *mut AeolianView) })
}

/// Returns the browser ABI version spoken by this bridge (`1`).
#[no_mangle]
pub extern "C" fn aeolian_abi_version() -> u32 {
    ABI_VERSION
}

/// Pointer to the last UTF-8 error message.
#[no_mangle]
pub extern "C" fn aeolian_last_error_ptr() -> *const u8 {
    status::last_error_ptr()
}

/// Byte length of the last UTF-8 error message.
#[no_mangle]
pub extern "C" fn aeolian_last_error_len() -> usize {
    status::last_error_len()
}

/// Allocates an aeolian dunes scene for `scene_code` (`0..=3`) and returns its
/// opaque handle (or `0` on error).
#[no_mangle]
pub extern "C" fn aeolian_new(scene_code: u32) -> usize {
    status::clear_error();
    let Some(kind) = SceneKind::from_code(scene_code) else {
        status::set_error(format!("unknown aeolian scene code {scene_code}"));
        return 0;
    };
    match AeolianView::new(kind) {
        Ok(view) => Box::into_raw(Box::new(view)) as usize,
        Err(e) => {
            status::set_error(format!("{e}"));
            0
        }
    }
}

/// Releases a scene allocated by [`aeolian_new`].
#[no_mangle]
pub extern "C" fn aeolian_free(handle: usize) {
    if handle != 0 {
        // SAFETY: Reclaims the allocation created by `aeolian_new`.
        let _ = unsafe { Box::from_raw(handle as *mut AeolianView) };
    }
}

/// Advances the dune field by `hours` simulated hours in fast-forward.
#[no_mangle]
pub extern "C" fn aeolian_advance(handle: usize, hours: f64) -> i32 {
    status::clear_error();
    let Some(view) = ptr_mut(handle) else {
        return -1;
    };
    view.advance_hours(hours);
    0
}

/// Updates friction velocity `u*` (m/s) and meteorological wind-from direction
/// (`from_deg`, degrees clockwise from North).
#[no_mangle]
pub extern "C" fn aeolian_set_wind(handle: usize, u_star: f64, from_deg: f64) -> i32 {
    status::clear_error();
    let Some(view) = ptr_mut(handle) else {
        return -1;
    };
    match view.set_wind(u_star, from_deg) {
        Ok(()) => 0,
        Err(e) => {
            status::set_error(format!("{e}"));
            -1
        }
    }
}

/// Reverses the wind direction by 180° so dune crests and lee faces flip.
#[no_mangle]
pub extern "C" fn aeolian_flip_wind(handle: usize) -> i32 {
    status::clear_error();
    let Some(view) = ptr_mut(handle) else {
        return -1;
    };
    match view.flip_wind() {
        Ok(()) => 0,
        Err(e) => {
            status::set_error(format!("{e}"));
            -1
        }
    }
}

/// Switches the active grain material preset (`0 = sand`, `1 = fine_sand`,
/// `2 = fresh_snow`, `3 = old_snow`).
#[no_mangle]
pub extern "C" fn aeolian_set_material(handle: usize, material_code: u32) -> i32 {
    status::clear_error();
    let Some(view) = ptr_mut(handle) else {
        return -1;
    };
    let Some(mat_kind) = MaterialKind::from_code(material_code) else {
        status::set_error(format!("unknown aeolian material code {material_code}"));
        return -1;
    };
    match view.set_material(mat_kind) {
        Ok(()) => 0,
        Err(e) => {
            status::set_error(format!("{e}"));
            -1
        }
    }
}

/// Orbits the camera by `(d_yaw, d_pitch)` radians.
#[no_mangle]
pub extern "C" fn aeolian_orbit(handle: usize, d_yaw: f64, d_pitch: f64) -> i32 {
    status::clear_error();
    let Some(view) = ptr_mut(handle) else {
        return -1;
    };
    view.camera.orbit(d_yaw, d_pitch);
    0
}

/// Zooms the camera by multiplying distance by `factor`.
#[no_mangle]
pub extern "C" fn aeolian_zoom(handle: usize, factor: f64) -> i32 {
    status::clear_error();
    let Some(view) = ptr_mut(handle) else {
        return -1;
    };
    view.camera.zoom(factor);
    0
}

/// Returns the dynamic mesh version counter (bumped whenever heights or ribbons change).
#[no_mangle]
pub extern "C" fn aeolian_mesh_version(handle: usize) -> u32 {
    ptr_ref(handle).map_or(0, |v| v.mesh_version())
}

/// Number of meshes in the scene.
#[no_mangle]
pub extern "C" fn aeolian_mesh_count(handle: usize) -> i32 {
    let Some(view) = ptr_ref(handle) else {
        return -1;
    };
    view.scene.meshes.len() as i32
}

/// Pointer to mesh `id`'s interleaved position+normal `f32` buffer.
#[no_mangle]
pub extern "C" fn aeolian_mesh_vertices_ptr(handle: usize, id: u32) -> *const f32 {
    ptr_ref(handle)
        .and_then(|v| v.scene.meshes.get(id as usize))
        .map_or(core::ptr::null(), |m| m.vertices.as_ptr())
}

/// Length in `f32`s of mesh `id`'s vertex buffer.
#[no_mangle]
pub extern "C" fn aeolian_mesh_vertices_len(handle: usize, id: u32) -> usize {
    ptr_ref(handle)
        .and_then(|v| v.scene.meshes.get(id as usize))
        .map_or(0, |m| m.vertices.len())
}

/// Pointer to mesh `id`'s `u32` triangle indices.
#[no_mangle]
pub extern "C" fn aeolian_mesh_indices_ptr(handle: usize, id: u32) -> *const u32 {
    ptr_ref(handle)
        .and_then(|v| v.scene.meshes.get(id as usize))
        .map_or(core::ptr::null(), |m| m.indices.as_ptr())
}

/// Length in `u32`s of mesh `id`'s index buffer.
#[no_mangle]
pub extern "C" fn aeolian_mesh_indices_len(handle: usize, id: u32) -> usize {
    ptr_ref(handle)
        .and_then(|v| v.scene.meshes.get(id as usize))
        .map_or(0, |m| m.indices.len())
}

/// Pointer to mesh `id`'s surface UV+tangent `f32` buffer.
#[no_mangle]
pub extern "C" fn aeolian_mesh_surface_ptr(handle: usize, id: u32) -> *const f32 {
    ptr_ref(handle)
        .and_then(|v| v.scene.meshes.get(id as usize))
        .map_or(core::ptr::null(), |m| m.surface.as_ptr())
}

/// Length in `f32`s of mesh `id`'s surface buffer.
#[no_mangle]
pub extern "C" fn aeolian_mesh_surface_len(handle: usize, id: u32) -> usize {
    ptr_ref(handle)
        .and_then(|v| v.scene.meshes.get(id as usize))
        .map_or(0, |m| m.surface.len())
}

/// Number of textures in the scene.
#[no_mangle]
pub extern "C" fn aeolian_texture_count(handle: usize) -> i32 {
    let Some(view) = ptr_ref(handle) else {
        return -1;
    };
    view.scene.textures.len() as i32
}

/// Width of texture `id` in pixels.
#[no_mangle]
pub extern "C" fn aeolian_texture_width(handle: usize, id: u32) -> u32 {
    ptr_ref(handle)
        .and_then(|v| v.scene.textures.get(id as usize))
        .map_or(0, |t| t.width)
}

/// Height of texture `id` in pixels.
#[no_mangle]
pub extern "C" fn aeolian_texture_height(handle: usize, id: u32) -> u32 {
    ptr_ref(handle)
        .and_then(|v| v.scene.textures.get(id as usize))
        .map_or(0, |t| t.height)
}

/// Returns `1` if texture `id` is sRGB, `0` if linear, or `-1` on error.
#[no_mangle]
pub extern "C" fn aeolian_texture_srgb(handle: usize, id: u32) -> i32 {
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
pub extern "C" fn aeolian_texture_pixels_ptr(handle: usize, id: u32) -> *const u8 {
    ptr_ref(handle)
        .and_then(|v| v.scene.textures.get(id as usize))
        .map_or(core::ptr::null(), |t| t.pixels.as_ptr())
}

/// Byte length of texture `id`'s RGBA8 pixel buffer.
#[no_mangle]
pub extern "C" fn aeolian_texture_pixels_len(handle: usize, id: u32) -> usize {
    ptr_ref(handle)
        .and_then(|v| v.scene.textures.get(id as usize))
        .map_or(0, |t| t.pixels.len())
}

/// Encodes a 3D frame for a canvas of `width × height` pixels and returns the
/// command-buffer length in `u32` words (or `-1` on error).
#[no_mangle]
pub extern "C" fn aeolian_encode(handle: usize, width: u32, height: u32) -> i32 {
    status::clear_error();
    let Some(view) = ptr_mut(handle) else {
        return -1;
    };
    view.encode(width, height) as i32
}

/// Pointer to the encoded `u32` draw-command buffer.
#[no_mangle]
pub extern "C" fn aeolian_commands_ptr(handle: usize) -> *const u32 {
    ptr_ref(handle).map_or(core::ptr::null(), |v| v.commands_ptr())
}

/// Refreshes and returns the UTF-8 byte length of the JSON readout payload.
#[no_mangle]
pub extern "C" fn aeolian_readouts(handle: usize) -> i32 {
    status::clear_error();
    let Some(view) = ptr_mut(handle) else {
        return -1;
    };
    view.refresh_readouts() as i32
}

/// Pointer to the UTF-8 JSON readout payload.
#[no_mangle]
pub extern "C" fn aeolian_text_ptr(handle: usize) -> *const u8 {
    ptr_ref(handle).map_or(core::ptr::null(), |v| v.text_ptr())
}

/// Deterministic 64-bit FNV-1a fingerprint of the dune heightfield state.
#[no_mangle]
pub extern "C" fn aeolian_fingerprint(handle: usize) -> u64 {
    ptr_ref(handle).map_or(0, |v| v.fingerprint())
}

/// Runs the canonical aeolian determinism scenario for `steps` fixed steps and
/// returns its 64-bit FNV-1a state fingerprint.
#[no_mangle]
pub extern "C" fn aeolian_det_probe(scenario: u32, seed: u32, steps: u32) -> u64 {
    determinism::probe(scenario, seed, steps)
}

/// Runs the canonical aeolian determinism scenario for `steps` steps, snapshots
/// and restores it across `k` replay steps, and returns the verified 64-bit
/// FNV-1a fingerprint (or `0` on replay mismatch).
#[no_mangle]
pub extern "C" fn aeolian_det_replay(scenario: u32, seed: u32, steps: u32, k: u32) -> u64 {
    determinism::replay(scenario, seed, steps, k)
}
