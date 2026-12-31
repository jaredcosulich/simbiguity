//! WebAssembly browser bridge for [`simbiguity_aurora`].
//!
//! Exports a flat C-ABI (`aurora_*`) over shared linear memory for the
//! interactive 3D nocturnal arctic fjord & Dipole Magnetic Bottle showcase
//! (`site/demos/aurora/`) and bit-exact determinism checks
//! (`aurora_fingerprint`).
#![deny(missing_docs)]

mod curtain_mesh;
mod curtain_texture;
mod determinism;
mod dipole_mesh;
mod dipole_scene;
mod dipole_view;
mod fjord;
mod fjord_view;
mod presets;
mod readouts;
mod scene;
mod spectral;
mod status;
#[cfg(test)]
mod tests;
mod versions;
mod water;

use std::boxed::Box;
use std::format;

pub use presets::PresetKind;
pub use scene::AuroraView;
pub use status::ABI_VERSION;

fn ptr_ref<'a>(handle: usize) -> Option<&'a AuroraView> {
    if handle == 0 {
        status::set_error("null aurora scene handle");
        return None;
    }
    // SAFETY: Handles are created exclusively by `aurora_new` via
    // `Box::into_raw` and freed once by `aurora_free`.
    Some(unsafe { &*(handle as *const AuroraView) })
}

fn ptr_mut<'a>(handle: usize) -> Option<&'a mut AuroraView> {
    if handle == 0 {
        status::set_error("null aurora scene handle");
        return None;
    }
    // SAFETY: Handles are created exclusively by `aurora_new` via
    // `Box::into_raw` and freed once by `aurora_free`.
    Some(unsafe { &mut *(handle as *mut AuroraView) })
}

/// Returns the browser ABI version spoken by this bridge (`1`).
#[no_mangle]
pub extern "C" fn aurora_abi_version() -> u32 {
    ABI_VERSION
}

/// Pointer to the last UTF-8 error message.
#[no_mangle]
pub extern "C" fn aurora_last_error_ptr() -> *const u8 {
    status::last_error_ptr()
}

/// Byte length of the last UTF-8 error message.
#[no_mangle]
pub extern "C" fn aurora_last_error_len() -> usize {
    status::last_error_len()
}

/// Allocates an aurora scene for `preset_code` (`0 = quiet`, `1 = substorm`,
/// `2 = sar`, `3 = dipole`) and returns its opaque handle (or `0` on error).
#[no_mangle]
pub extern "C" fn aurora_new(preset_code: u32) -> usize {
    status::clear_error();
    let Some(kind) = PresetKind::from_code(preset_code) else {
        status::set_error(format!("unknown aurora preset code {preset_code}"));
        return 0;
    };
    match AuroraView::new(kind) {
        Ok(view) => Box::into_raw(Box::new(view)) as usize,
        Err(e) => {
            status::set_error(format!("{e}"));
            0
        }
    }
}

/// Releases a scene allocated by [`aurora_new`].
#[no_mangle]
pub extern "C" fn aurora_free(handle: usize) {
    if handle != 0 {
        // SAFETY: Reclaims the allocation created by `aurora_new`.
        let _ = unsafe { Box::from_raw(handle as *mut AuroraView) };
    }
}

/// Advances the aurora curtain or dipole bottle simulation by `dt_s` seconds.
#[no_mangle]
pub extern "C" fn aurora_step(handle: usize, dt_s: f64) -> i32 {
    status::clear_error();
    let Some(view) = ptr_mut(handle) else {
        return -1;
    };
    view.step(dt_s);
    0
}

/// Updates geomagnetic `kp` (`0..=9`) and characteristic electron energy `e0_kev`.
#[no_mangle]
pub extern "C" fn aurora_set_params(handle: usize, kp: f64, e0_kev: f64) -> i32 {
    status::clear_error();
    let Some(view) = ptr_mut(handle) else {
        return -1;
    };
    view.set_params(kp, e0_kev);
    0
}

/// Triggers a geomagnetic substorm injection pulse of `strength` (`> 0`).
#[no_mangle]
pub extern "C" fn aurora_trigger_substorm(handle: usize, strength: f64) -> i32 {
    status::clear_error();
    let Some(view) = ptr_mut(handle) else {
        return -1;
    };
    view.trigger_substorm(strength);
    0
}

/// Orbits the camera by `(d_yaw, d_pitch)` radians.
#[no_mangle]
pub extern "C" fn aurora_orbit(handle: usize, d_yaw: f64, d_pitch: f64) -> i32 {
    status::clear_error();
    let Some(view) = ptr_mut(handle) else {
        return -1;
    };
    view.orbit(d_yaw, d_pitch);
    0
}

/// Zooms the camera by multiplicative `factor`.
#[no_mangle]
pub extern "C" fn aurora_zoom(handle: usize, factor: f64) -> i32 {
    status::clear_error();
    let Some(view) = ptr_mut(handle) else {
        return -1;
    };
    view.zoom(factor);
    0
}

/// Sets orbit camera angles (`yaw`, `pitch` in radians) and `distance`.
#[no_mangle]
pub extern "C" fn aurora_set_camera(handle: usize, yaw: f64, pitch: f64, distance: f64) -> i32 {
    status::clear_error();
    let Some(view) = ptr_mut(handle) else {
        return -1;
    };
    view.set_camera(yaw, pitch, distance);
    0
}

/// Returns the global mesh/texture revision counter.
#[no_mangle]
pub extern "C" fn aurora_mesh_version(handle: usize) -> u32 {
    ptr_ref(handle).map_or(0, AuroraView::mesh_version)
}

/// Returns the per-mesh revision counter for mesh `id` (or `0` if invalid).
#[no_mangle]
pub extern "C" fn aurora_mesh_version_at(handle: usize, id: u32) -> u32 {
    ptr_ref(handle).map_or(0, |v| v.mesh_version_at(id))
}

/// Returns the per-texture revision counter for texture `id` (or `0` if invalid).
#[no_mangle]
pub extern "C" fn aurora_texture_version(handle: usize, id: u32) -> u32 {
    ptr_ref(handle).map_or(0, |v| v.texture_version(id))
}

/// Returns the bit-exact 64-bit state fingerprint for determinism checks.
#[no_mangle]
pub extern "C" fn aurora_fingerprint(handle: usize) -> u64 {
    ptr_ref(handle).map_or(0, AuroraView::fingerprint)
}

/// Runs the canonical aurora determinism scenario for `steps` fixed steps and
/// returns its 64-bit FNV-1a state fingerprint.
#[no_mangle]
pub extern "C" fn aurora_det_probe(scenario: u32, seed: u32, steps: u32) -> u64 {
    determinism::probe(scenario, seed, steps)
}

/// Runs the canonical aurora determinism scenario for `steps` steps, snapshots
/// and restores it across `k` replay steps, and returns the verified 64-bit
/// FNV-1a fingerprint (or `0` on replay mismatch).
#[no_mangle]
pub extern "C" fn aurora_det_replay(scenario: u32, seed: u32, steps: u32, k: u32) -> u64 {
    determinism::replay(scenario, seed, steps, k)
}

/// Number of meshes in the scene.
#[no_mangle]
pub extern "C" fn aurora_mesh_count(handle: usize) -> i32 {
    ptr_ref(handle).map_or(-1, |v| v.scene.meshes.len() as i32)
}

/// Pointer to mesh `id` vertex buffer (`[px, py, pz, nx, ny, nz]`).
#[no_mangle]
pub extern "C" fn aurora_mesh_vertices_ptr(handle: usize, id: u32) -> *const f32 {
    ptr_ref(handle)
        .and_then(|v| v.scene.meshes.get(id as usize))
        .map_or(core::ptr::null(), |m| m.vertices.as_ptr())
}

/// Length (in `f32` elements) of mesh `id` vertex buffer.
#[no_mangle]
pub extern "C" fn aurora_mesh_vertices_len(handle: usize, id: u32) -> usize {
    ptr_ref(handle)
        .and_then(|v| v.scene.meshes.get(id as usize))
        .map_or(0, |m| m.vertices.len())
}

/// Pointer to mesh `id` surface attribute buffer (`u, v, tx, ty, tz, sign`).
#[no_mangle]
pub extern "C" fn aurora_mesh_surface_ptr(handle: usize, id: u32) -> *const f32 {
    ptr_ref(handle)
        .and_then(|v| v.scene.meshes.get(id as usize))
        .map_or(core::ptr::null(), |m| m.surface.as_ptr())
}

/// Length (in `f32` elements) of mesh `id` surface attribute buffer.
#[no_mangle]
pub extern "C" fn aurora_mesh_surface_len(handle: usize, id: u32) -> usize {
    ptr_ref(handle)
        .and_then(|v| v.scene.meshes.get(id as usize))
        .map_or(0, |m| m.surface.len())
}

/// Pointer to mesh `id` triangle index buffer (`u32`).
#[no_mangle]
pub extern "C" fn aurora_mesh_indices_ptr(handle: usize, id: u32) -> *const u32 {
    ptr_ref(handle)
        .and_then(|v| v.scene.meshes.get(id as usize))
        .map_or(core::ptr::null(), |m| m.indices.as_ptr())
}

/// Length (in `u32` elements) of mesh `id` index buffer.
#[no_mangle]
pub extern "C" fn aurora_mesh_indices_len(handle: usize, id: u32) -> usize {
    ptr_ref(handle)
        .and_then(|v| v.scene.meshes.get(id as usize))
        .map_or(0, |m| m.indices.len())
}

/// Number of textures in the scene.
#[no_mangle]
pub extern "C" fn aurora_texture_count(handle: usize) -> i32 {
    ptr_ref(handle).map_or(-1, |v| v.scene.textures.len() as i32)
}

/// Width (texels) of texture `id`.
#[no_mangle]
pub extern "C" fn aurora_texture_width(handle: usize, id: u32) -> u32 {
    ptr_ref(handle)
        .and_then(|v| v.scene.textures.get(id as usize))
        .map_or(0, |t| t.width)
}

/// Height (texels) of texture `id`.
#[no_mangle]
pub extern "C" fn aurora_texture_height(handle: usize, id: u32) -> u32 {
    ptr_ref(handle)
        .and_then(|v| v.scene.textures.get(id as usize))
        .map_or(0, |t| t.height)
}

/// Returns `1` if texture `id` is sRGB-encoded, `0` for linear data, `-1` on error.
#[no_mangle]
pub extern "C" fn aurora_texture_srgb(handle: usize, id: u32) -> i32 {
    ptr_ref(handle)
        .and_then(|v| v.scene.textures.get(id as usize))
        .map_or(-1, |t| i32::from(t.srgb))
}

/// Pointer to RGBA8 pixel buffer for texture `id`.
#[no_mangle]
pub extern "C" fn aurora_texture_pixels_ptr(handle: usize, id: u32) -> *const u8 {
    ptr_ref(handle)
        .and_then(|v| v.scene.textures.get(id as usize))
        .map_or(core::ptr::null(), |t| t.pixels.as_ptr())
}

/// Byte length of RGBA8 pixel buffer for texture `id`.
#[no_mangle]
pub extern "C" fn aurora_texture_pixels_len(handle: usize, id: u32) -> usize {
    ptr_ref(handle)
        .and_then(|v| v.scene.textures.get(id as usize))
        .map_or(0, |t| t.pixels.len())
}

/// Encodes one draw-command buffer frame for viewport `width × height` and
/// returns its length in `u32` words (or `-1` on error).
#[no_mangle]
pub extern "C" fn aurora_encode(handle: usize, width: u32, height: u32) -> i32 {
    status::clear_error();
    let Some(view) = ptr_mut(handle) else {
        return -1;
    };
    view.encode(width, height) as i32
}

/// Pointer to the most recently encoded draw-command buffer.
#[no_mangle]
pub extern "C" fn aurora_commands_ptr(handle: usize) -> *const u32 {
    ptr_ref(handle).map_or(core::ptr::null(), AuroraView::commands_ptr)
}

/// Returns byte length of the JSON readouts string (or `-1` on error).
#[no_mangle]
pub extern "C" fn aurora_readouts(handle: usize) -> i32 {
    status::clear_error();
    let Some(view) = ptr_ref(handle) else {
        return -1;
    };
    view.text_len() as i32
}

/// Pointer to the UTF-8 JSON readouts buffer.
#[no_mangle]
pub extern "C" fn aurora_text_ptr(handle: usize) -> *const u8 {
    ptr_ref(handle).map_or(core::ptr::null(), AuroraView::text_ptr)
}
