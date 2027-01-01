//! WebAssembly browser bridge for [`simbiguity_wind`].
//!
//! Exports a flat C-ABI (`wind_*`) over shared linear memory for the
//! interactive 3D Wind Field showcase (`site/demos/wind/`) and native-vs-WASM
//! bit-exact determinism verification (`wind_fingerprint`).
#![deny(missing_docs)]

mod cache;
mod determinism;
mod environment;
mod geometry;
mod presets;
mod readouts;
mod scene;
mod status;
mod streamlines;

#[cfg(test)]
mod perf_tests;
#[cfg(test)]
mod tests;

use std::boxed::Box;

pub use geometry::WIND_TEX_SIZE;
pub use presets::SceneKind;
pub use scene::{WindView, SUBSTEP_S};
pub use status::ABI_VERSION;

fn ptr_ref<'a>(handle: usize) -> Option<&'a WindView> {
    if handle == 0 {
        status::set_error("null wind scene handle");
        return None;
    }
    // SAFETY: Handles are created exclusively by `wind_new` via `Box::into_raw`
    // and freed once by `wind_free`.
    Some(unsafe { &*(handle as *const WindView) })
}

fn ptr_mut<'a>(handle: usize) -> Option<&'a mut WindView> {
    if handle == 0 {
        status::set_error("null wind scene handle");
        return None;
    }
    // SAFETY: Handles are created exclusively by `wind_new` via `Box::into_raw`
    // and freed once by `wind_free`.
    Some(unsafe { &mut *(handle as *mut WindView) })
}

/// Returns the browser ABI version spoken by this bridge (`1`).
#[no_mangle]
pub extern "C" fn wind_abi_version() -> u32 {
    ABI_VERSION
}

/// Pointer to the last UTF-8 error message.
#[no_mangle]
pub extern "C" fn wind_last_error_ptr() -> *const u8 {
    status::last_error_ptr()
}

/// Byte length of the last UTF-8 error message.
#[no_mangle]
pub extern "C" fn wind_last_error_len() -> usize {
    status::last_error_len()
}

#[inline(never)]
fn box_wind_view(res: Result<WindView, simbiguity_wind::WindError>) -> usize {
    match res {
        Ok(view) => Box::into_raw(Box::new(view)) as usize,
        Err(e) => {
            status::set_wind_error(&e);
            0
        }
    }
}

/// Allocates a wind landscape scene for `scene_code` (`0..=3`) and returns its
/// opaque handle (or `0` on error).
#[no_mangle]
pub extern "C" fn wind_new(scene_code: u32) -> usize {
    status::clear_error();
    let Some(kind) = SceneKind::from_code(scene_code) else {
        status::set_error("unknown wind scene code");
        return 0;
    };
    box_wind_view(WindView::new(kind))
}

/// Allocates a wind landscape scene for `scene_code` (`0..=3`) configured
/// directly with `speed_m_s` (m/s), meteorological `from_deg` (degrees), and
/// aerodynamic roughness length `roughness_m` (m) in a single mass-consistent
/// solve, returning its opaque handle (or `0` on error).
#[no_mangle]
pub extern "C" fn wind_new_with(
    scene_code: u32,
    speed_m_s: f64,
    from_deg: f64,
    roughness_m: f64,
) -> usize {
    status::clear_error();
    let Some(kind) = SceneKind::from_code(scene_code) else {
        status::set_error("unknown wind scene code");
        return 0;
    };
    box_wind_view(WindView::with_config(
        kind,
        speed_m_s,
        from_deg,
        roughness_m,
    ))
}

/// Releases a scene allocated by [`wind_new`].
#[no_mangle]
pub extern "C" fn wind_free(handle: usize) {
    if handle != 0 {
        // SAFETY: Reclaims the allocation created by `wind_new`.
        let _ = unsafe { Box::from_raw(handle as *mut WindView) };
    }
}

/// Advances frozen turbulence, meadow grass oscillators, and streamlines by
/// `seconds`.
#[no_mangle]
pub extern "C" fn wind_advance(handle: usize, seconds: f64) -> i32 {
    status::clear_error();
    let Some(view) = ptr_mut(handle) else {
        return -1;
    };
    view.advance(seconds);
    0
}

/// Updates mean wind speed (m/s) and meteorological wind-from direction
/// (degrees clockwise from North), re-solving the 3D mass-consistent field.
#[no_mangle]
pub extern "C" fn wind_set_wind(handle: usize, speed_m_s: f64, from_deg: f64) -> i32 {
    status::clear_error();
    let Some(view) = ptr_mut(handle) else {
        return -1;
    };
    match view.set_wind(speed_m_s, from_deg) {
        Ok(()) => 0,
        Err(e) => {
            status::set_wind_error(&e);
            -1
        }
    }
}

/// Updates aerodynamic surface roughness length `z₀` (m) and re-solves the
/// boundary layer and mass-consistent field.
#[no_mangle]
pub extern "C" fn wind_set_roughness(handle: usize, z0_m: f64) -> i32 {
    status::clear_error();
    let Some(view) = ptr_mut(handle) else {
        return -1;
    };
    match view.set_roughness(z0_m) {
        Ok(()) => 0,
        Err(e) => {
            status::set_wind_error(&e);
            -1
        }
    }
}

/// Orbits the camera by `(d_yaw, d_pitch)` radians.
#[no_mangle]
pub extern "C" fn wind_orbit(handle: usize, d_yaw: f64, d_pitch: f64) -> i32 {
    status::clear_error();
    let Some(view) = ptr_mut(handle) else {
        return -1;
    };
    view.camera.orbit(d_yaw, d_pitch);
    0
}

/// Zooms the camera by multiplying distance by `factor`.
#[no_mangle]
pub extern "C" fn wind_zoom(handle: usize, factor: f64) -> i32 {
    status::clear_error();
    let Some(view) = ptr_mut(handle) else {
        return -1;
    };
    view.camera.zoom(factor);
    0
}

/// Returns the dynamic mesh version counter (bumped when streamlines update).
#[no_mangle]
pub extern "C" fn wind_mesh_version(handle: usize) -> u32 {
    ptr_ref(handle).map_or(0, |v| v.mesh_version())
}

/// Number of meshes in the scene.
#[no_mangle]
pub extern "C" fn wind_mesh_count(handle: usize) -> i32 {
    let Some(view) = ptr_ref(handle) else {
        return -1;
    };
    view.scene.meshes.len() as i32
}

/// Pointer to mesh `id`'s interleaved position+normal `f32` buffer.
#[no_mangle]
pub extern "C" fn wind_mesh_vertices_ptr(handle: usize, id: u32) -> *const f32 {
    ptr_ref(handle)
        .and_then(|v| v.scene.meshes.get(id as usize))
        .map_or(core::ptr::null(), |m| m.vertices.as_ptr())
}

/// Length in `f32`s of mesh `id`'s vertex buffer.
#[no_mangle]
pub extern "C" fn wind_mesh_vertices_len(handle: usize, id: u32) -> usize {
    ptr_ref(handle)
        .and_then(|v| v.scene.meshes.get(id as usize))
        .map_or(0, |m| m.vertices.len())
}

/// Pointer to mesh `id`'s `u32` triangle indices.
#[no_mangle]
pub extern "C" fn wind_mesh_indices_ptr(handle: usize, id: u32) -> *const u32 {
    ptr_ref(handle)
        .and_then(|v| v.scene.meshes.get(id as usize))
        .map_or(core::ptr::null(), |m| m.indices.as_ptr())
}

/// Length in `u32`s of mesh `id`'s index buffer.
#[no_mangle]
pub extern "C" fn wind_mesh_indices_len(handle: usize, id: u32) -> usize {
    ptr_ref(handle)
        .and_then(|v| v.scene.meshes.get(id as usize))
        .map_or(0, |m| m.indices.len())
}

/// Pointer to mesh `id`'s interleaved UV+tangent `f32` buffer.
#[no_mangle]
pub extern "C" fn wind_mesh_surface_ptr(handle: usize, id: u32) -> *const f32 {
    ptr_ref(handle)
        .and_then(|v| v.scene.meshes.get(id as usize))
        .map_or(core::ptr::null(), |m| m.surface.as_ptr())
}

/// Length in `f32`s of mesh `id`'s surface UV+tangent buffer.
#[no_mangle]
pub extern "C" fn wind_mesh_surface_len(handle: usize, id: u32) -> usize {
    ptr_ref(handle)
        .and_then(|v| v.scene.meshes.get(id as usize))
        .map_or(0, |m| m.surface.len())
}

/// Number of dynamic textures in the scene.
#[no_mangle]
pub extern "C" fn wind_texture_count(handle: usize) -> i32 {
    let Some(view) = ptr_ref(handle) else {
        return -1;
    };
    view.scene.textures.len() as i32
}

/// Width in texels of texture `id`.
#[no_mangle]
pub extern "C" fn wind_texture_width(handle: usize, id: u32) -> u32 {
    ptr_ref(handle)
        .and_then(|v| v.scene.textures.get(id as usize))
        .map_or(0, |t| t.width)
}

/// Height in texels of texture `id`.
#[no_mangle]
pub extern "C" fn wind_texture_height(handle: usize, id: u32) -> u32 {
    ptr_ref(handle)
        .and_then(|v| v.scene.textures.get(id as usize))
        .map_or(0, |t| t.height)
}

/// `1` if texture `id` is sRGB-encoded, `0` for linear data, `-1` on error.
#[no_mangle]
pub extern "C" fn wind_texture_srgb(handle: usize, id: u32) -> i32 {
    let Some(view) = ptr_ref(handle) else {
        return -1;
    };
    match view.scene.textures.get(id as usize) {
        Some(t) => i32::from(t.srgb),
        None => {
            status::set_error("texture out of range");
            -1
        }
    }
}

/// Pointer to texture `id`'s RGBA8 pixels.
#[no_mangle]
pub extern "C" fn wind_texture_pixels_ptr(handle: usize, id: u32) -> *const u8 {
    ptr_ref(handle)
        .and_then(|v| v.scene.textures.get(id as usize))
        .map_or(core::ptr::null(), |t| t.pixels.as_ptr())
}

/// Byte length of texture `id`'s RGBA8 pixel buffer.
#[no_mangle]
pub extern "C" fn wind_texture_pixels_len(handle: usize, id: u32) -> usize {
    ptr_ref(handle)
        .and_then(|v| v.scene.textures.get(id as usize))
        .map_or(0, |t| t.pixels.len())
}

/// Packs an RGBA8 wind-field texture (`R=ux, G=uz, B=speed, A=gust`) at
/// `height_agl` (m) and returns its byte length (`-1` on error).
#[no_mangle]
pub extern "C" fn wind_pack_field_texture(handle: usize, height_agl: f64) -> i32 {
    status::clear_error();
    let Some(view) = ptr_mut(handle) else {
        return -1;
    };
    view.pack_field_texture(height_agl).len() as i32
}

/// Pointer to the RGBA8 buffer filled by [`wind_pack_field_texture`].
#[no_mangle]
pub extern "C" fn wind_packed_field_ptr(handle: usize) -> *const u8 {
    ptr_ref(handle).map_or(core::ptr::null(), |v| v.packed_field_ptr())
}

/// Encodes one frame of draw commands for `width × height` pixels and returns
/// the number of `u32` words written (or `-1` on error).
#[no_mangle]
pub extern "C" fn wind_encode(handle: usize, width: u32, height: u32) -> i32 {
    status::clear_error();
    let Some(view) = ptr_mut(handle) else {
        return -1;
    };
    view.encode(width, height).len() as i32
}

/// Pointer to the most recently encoded draw-command buffer (`u32` words).
#[no_mangle]
pub extern "C" fn wind_commands_ptr(handle: usize) -> *const u32 {
    ptr_ref(handle).map_or(core::ptr::null(), |v| v.encode_ptr())
}

/// Formats live physical readouts and vertical profiles as JSON and returns
/// byte length (`-1` on error).
#[no_mangle]
pub extern "C" fn wind_readouts(handle: usize) -> i32 {
    status::clear_error();
    let Some(view) = ptr_mut(handle) else {
        return -1;
    };
    view.write_readouts().len() as i32
}

/// Pointer to the JSON buffer filled by [`wind_readouts`].
#[no_mangle]
pub extern "C" fn wind_text_ptr(handle: usize) -> *const u8 {
    ptr_ref(handle).map_or(core::ptr::null(), |v| v.text_ptr())
}

/// Deterministic 64-bit FNV-1a fingerprint over the wind field simulation state,
/// for verifying bit-identical native vs WASM execution.
#[no_mangle]
pub extern "C" fn wind_fingerprint(handle: usize) -> u64 {
    ptr_ref(handle).map_or(0, |v| v.wind_field.fingerprint())
}

/// Runs the canonical wind determinism scenario for `steps` fixed steps and
/// returns its 64-bit FNV-1a state fingerprint.
#[no_mangle]
pub extern "C" fn wind_det_probe(scenario: u32, seed: u32, steps: u32) -> u64 {
    determinism::probe(scenario, seed, steps)
}

/// Runs the canonical wind determinism scenario for `steps` steps, snapshots
/// and restores it across `k` replay steps, and returns the verified 64-bit
/// FNV-1a fingerprint (or `0` on replay mismatch).
#[no_mangle]
pub extern "C" fn wind_det_replay(scenario: u32, seed: u32, steps: u32, k: u32) -> u64 {
    determinism::replay(scenario, seed, steps, k)
}

#[cfg(test)]
mod orbit_tests {
    use super::*;

    /// Verifies `wind_orbit` rejects an invalid handle and orbits a live view camera.
    #[test]
    fn wind_orbit_rejects_null_and_updates_camera() {
        assert_eq!(wind_orbit(0, 0.2, 0.05), -1);
        let h = wind_new(0);
        assert_ne!(h, 0);
        assert_eq!(wind_orbit(h, 0.25, -0.05), 0);
        wind_free(h);
    }
}
