//! WebAssembly browser bridge for [`simbiguity_glaciers`].
//!
//! Exports a flat C-ABI (`glaciers_*`) over shared linear memory for the
//! interactive 3D alpine glacier showcase (`site/demos/glaciers/`) and
//! native-vs-WASM bit-exact determinism checks (`glaciers_fingerprint`).
#![deny(missing_docs)]

mod determinism;
mod geometry;
mod ground;
mod lighting;
mod presets;
mod readouts;
mod scene;
mod status;
mod textures;
mod valley;

use std::boxed::Box;
use std::format;

pub use presets::{SceneKind, TerminusRecord};
pub use scene::GlacierView;
pub use status::ABI_VERSION;
pub use textures::GLACIER_TEX_SIZE;

fn ptr_ref<'a>(handle: usize) -> Option<&'a GlacierView> {
    if handle == 0 {
        status::set_error("null glacier scene handle");
        return None;
    }
    // SAFETY: Handles are created exclusively by `glaciers_new` via
    // `Box::into_raw` and freed once by `glaciers_free`.
    Some(unsafe { &*(handle as *const GlacierView) })
}

fn ptr_mut<'a>(handle: usize) -> Option<&'a mut GlacierView> {
    if handle == 0 {
        status::set_error("null glacier scene handle");
        return None;
    }
    // SAFETY: Handles are created exclusively by `glaciers_new` via
    // `Box::into_raw` and freed once by `glaciers_free`.
    Some(unsafe { &mut *(handle as *mut GlacierView) })
}

/// Returns the browser ABI version spoken by this bridge (`1`).
#[no_mangle]
pub extern "C" fn glaciers_abi_version() -> u32 {
    ABI_VERSION
}

/// Pointer to the last UTF-8 error message.
#[no_mangle]
pub extern "C" fn glaciers_last_error_ptr() -> *const u8 {
    status::last_error_ptr()
}

/// Byte length of the last UTF-8 error message.
#[no_mangle]
pub extern "C" fn glaciers_last_error_len() -> usize {
    status::last_error_len()
}

/// Allocates a glacier scene for `scene_code` (`0 = grow`, `1 = retreat`,
/// `2 = carve`) and returns its opaque handle (or `0` on error).
#[no_mangle]
pub extern "C" fn glaciers_new(scene_code: u32) -> usize {
    status::clear_error();
    let Some(kind) = SceneKind::from_code(scene_code) else {
        status::set_error(format!("unknown glacier scene code {scene_code}"));
        return 0;
    };
    match GlacierView::new(kind) {
        Ok(view) => Box::into_raw(Box::new(view)) as usize,
        Err(e) => {
            status::set_error(format!("{e}"));
            0
        }
    }
}

/// Releases a scene allocated by [`glaciers_new`].
#[no_mangle]
pub extern "C" fn glaciers_free(handle: usize) {
    if handle != 0 {
        // SAFETY: Reclaims the allocation created by `glaciers_new`.
        let _ = unsafe { Box::from_raw(handle as *mut GlacierView) };
    }
}

/// Advances the glacier simulation by `years` simulated Julian years.
#[no_mangle]
pub extern "C" fn glaciers_advance(handle: usize, years: f64) -> i32 {
    status::clear_error();
    let Some(view) = ptr_mut(handle) else {
        return -1;
    };
    view.advance_years(years);
    0
}

/// Updates baseline ELA (m), vertical balance gradient (`yr⁻¹`), and climate
/// temperature anomaly (`°C`).
#[no_mangle]
pub extern "C" fn glaciers_set_climate(
    handle: usize,
    ela_m: f64,
    gradient_per_year: f64,
    warming_c: f64,
) -> i32 {
    status::clear_error();
    let Some(view) = ptr_mut(handle) else {
        return -1;
    };
    match view.set_climate_params(ela_m, gradient_per_year, warming_c) {
        Ok(()) => 0,
        Err(e) => {
            status::set_error(format!("{e}"));
            -1
        }
    }
}

/// Toggles hiding the ice sheet (`hide != 0`) to reveal the carved bedrock trough.
#[no_mangle]
pub extern "C" fn glaciers_set_hide_ice(handle: usize, hide: u32) -> i32 {
    status::clear_error();
    let Some(view) = ptr_mut(handle) else {
        return -1;
    };
    view.set_hide_ice(hide != 0);
    0
}

/// Orbits the camera by `(d_yaw, d_pitch)` radians.
#[no_mangle]
pub extern "C" fn glaciers_orbit(handle: usize, d_yaw: f64, d_pitch: f64) -> i32 {
    status::clear_error();
    let Some(view) = ptr_mut(handle) else {
        return -1;
    };
    view.camera.orbit(d_yaw, d_pitch);
    0
}

/// Zooms the camera by multiplicative `factor`.
#[no_mangle]
pub extern "C" fn glaciers_zoom(handle: usize, factor: f64) -> i32 {
    status::clear_error();
    let Some(view) = ptr_mut(handle) else {
        return -1;
    };
    view.camera.zoom(factor);
    0
}

/// Returns the mesh/texture revision counter.
#[no_mangle]
pub extern "C" fn glaciers_mesh_version(handle: usize) -> u32 {
    ptr_ref(handle).map_or(0, GlacierView::mesh_version)
}

/// Returns the bit-exact 64-bit state fingerprint for determinism checks.
#[no_mangle]
pub extern "C" fn glaciers_fingerprint(handle: usize) -> u64 {
    ptr_ref(handle).map_or(0, GlacierView::fingerprint)
}

/// Runs the canonical glaciers determinism scenario for `steps` fixed steps and
/// returns its 64-bit FNV-1a state fingerprint.
#[no_mangle]
pub extern "C" fn glaciers_det_probe(scenario: u32, seed: u32, steps: u32) -> u64 {
    determinism::probe(scenario, seed, steps)
}

/// Runs the canonical glaciers determinism scenario for `steps` steps, snapshots
/// and restores it across `k` replay steps, and returns the verified 64-bit
/// FNV-1a fingerprint (or `0` on replay mismatch).
#[no_mangle]
pub extern "C" fn glaciers_det_replay(scenario: u32, seed: u32, steps: u32, k: u32) -> u64 {
    determinism::replay(scenario, seed, steps, k)
}

/// Number of meshes in the scene.
#[no_mangle]
pub extern "C" fn glaciers_mesh_count(handle: usize) -> i32 {
    ptr_ref(handle).map_or(-1, |v| v.scene.meshes.len() as i32)
}

/// Pointer to mesh `id` vertex buffer (`f32` slices of `[px, py, pz, nx, ny, nz]`).
#[no_mangle]
pub extern "C" fn glaciers_mesh_vertices_ptr(handle: usize, id: u32) -> *const f32 {
    ptr_ref(handle)
        .and_then(|v| v.scene.meshes.get(id as usize))
        .map_or(core::ptr::null(), |m| m.vertices.as_ptr())
}

/// Length (in `f32` elements) of mesh `id` vertex buffer.
#[no_mangle]
pub extern "C" fn glaciers_mesh_vertices_len(handle: usize, id: u32) -> usize {
    ptr_ref(handle)
        .and_then(|v| v.scene.meshes.get(id as usize))
        .map_or(0, |m| m.vertices.len())
}

/// Pointer to mesh `id` surface attribute buffer (`u, v, tx, ty, tz, sign`).
#[no_mangle]
pub extern "C" fn glaciers_mesh_surface_ptr(handle: usize, id: u32) -> *const f32 {
    ptr_ref(handle)
        .and_then(|v| v.scene.meshes.get(id as usize))
        .map_or(core::ptr::null(), |m| m.surface.as_ptr())
}

/// Length (in `f32` elements) of mesh `id` surface attribute buffer.
#[no_mangle]
pub extern "C" fn glaciers_mesh_surface_len(handle: usize, id: u32) -> usize {
    ptr_ref(handle)
        .and_then(|v| v.scene.meshes.get(id as usize))
        .map_or(0, |m| m.surface.len())
}

/// Pointer to mesh `id` triangle index buffer.
#[no_mangle]
pub extern "C" fn glaciers_mesh_indices_ptr(handle: usize, id: u32) -> *const u32 {
    ptr_ref(handle)
        .and_then(|v| v.scene.meshes.get(id as usize))
        .map_or(core::ptr::null(), |m| m.indices.as_ptr())
}

/// Length (in `u32` elements) of mesh `id` triangle index buffer.
#[no_mangle]
pub extern "C" fn glaciers_mesh_indices_len(handle: usize, id: u32) -> usize {
    ptr_ref(handle)
        .and_then(|v| v.scene.meshes.get(id as usize))
        .map_or(0, |m| m.indices.len())
}

/// Number of textures in the scene.
#[no_mangle]
pub extern "C" fn glaciers_texture_count(handle: usize) -> i32 {
    ptr_ref(handle).map_or(-1, |v| v.scene.textures.len() as i32)
}

/// Width in pixels of texture `id`.
#[no_mangle]
pub extern "C" fn glaciers_texture_width(handle: usize, id: u32) -> u32 {
    ptr_ref(handle)
        .and_then(|v| v.scene.textures.get(id as usize))
        .map_or(0, |t| t.width)
}

/// Height in pixels of texture `id`.
#[no_mangle]
pub extern "C" fn glaciers_texture_height(handle: usize, id: u32) -> u32 {
    ptr_ref(handle)
        .and_then(|v| v.scene.textures.get(id as usize))
        .map_or(0, |t| t.height)
}

/// Returns `1` if texture `id` is sRGB, `0` if linear, or `-1` on invalid handle/id.
#[no_mangle]
pub extern "C" fn glaciers_texture_srgb(handle: usize, id: u32) -> i32 {
    ptr_ref(handle)
        .and_then(|v| v.scene.textures.get(id as usize))
        .map_or(-1, |t| i32::from(t.srgb))
}

/// Pointer to RGBA8 pixel buffer of texture `id`.
#[no_mangle]
pub extern "C" fn glaciers_texture_pixels_ptr(handle: usize, id: u32) -> *const u8 {
    ptr_ref(handle)
        .and_then(|v| v.scene.textures.get(id as usize))
        .map_or(core::ptr::null(), |t| t.pixels.as_ptr())
}

/// Byte length of RGBA8 pixel buffer of texture `id`.
#[no_mangle]
pub extern "C" fn glaciers_texture_pixels_len(handle: usize, id: u32) -> usize {
    ptr_ref(handle)
        .and_then(|v| v.scene.textures.get(id as usize))
        .map_or(0, |t| t.pixels.len())
}

/// Serializes the current glacier scene and camera into the scene-wire buffer
/// and returns its byte length (or `-1` on error) for the shared frame module.
#[no_mangle]
pub extern "C" fn glaciers_scene_wire(handle: usize) -> i32 {
    status::clear_error();
    let Some(view) = ptr_mut(handle) else {
        return -1;
    };
    match view.write_wire() {
        Ok(len) => len as i32,
        Err(e) => {
            status::set_error(format!("{e}"));
            -1
        }
    }
}

/// Pointer to the serialized scene-wire bytes produced by [`glaciers_scene_wire`].
#[no_mangle]
pub extern "C" fn glaciers_wire_ptr(handle: usize) -> *const u8 {
    ptr_ref(handle).map_or(core::ptr::null(), GlacierView::wire_ptr)
}

/// Returns the byte length of the JSON readouts buffer.
#[no_mangle]
pub extern "C" fn glaciers_readouts(handle: usize) -> i32 {
    ptr_ref(handle).map_or(-1, |v| v.text_len() as i32)
}

/// Pointer to the UTF-8 JSON readouts buffer.
#[no_mangle]
pub extern "C" fn glaciers_text_ptr(handle: usize) -> *const u8 {
    ptr_ref(handle).map_or(core::ptr::null(), GlacierView::text_ptr)
}

#[cfg(test)]
mod preset_cache_tests;
#[cfg(test)]
mod tests;
