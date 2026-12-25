//! WebAssembly browser bridge for [`simbiguity_films`].
//!
//! Exports a flat C-ABI (`films_*`) over shared linear memory for the
//! interactive 3D Soap Films & Bubbles studio (`site/demos/films/`) and
//! native-vs-WASM bit-exact determinism checks (`films_fingerprint`).
#![deny(missing_docs)]

mod determinism;
mod geometry;
mod presets;
mod readouts;
mod scene;
mod scene_builders;
mod status;
mod textures;

use std::boxed::Box;
use std::format;

pub use determinism::{films_det_probe, films_det_replay};
pub use presets::SceneKind;
pub use scene::FilmsView;
pub use status::ABI_VERSION;

fn ptr_ref<'a>(handle: usize) -> Option<&'a FilmsView> {
    if handle == 0 {
        status::set_error("null films handle".into());
        return None;
    }
    // SAFETY: Handles are created exclusively by `films_new` via `Box::into_raw`
    // and freed once by `films_free`.
    Some(unsafe { &*(handle as *const FilmsView) })
}

fn ptr_mut<'a>(handle: usize) -> Option<&'a mut FilmsView> {
    if handle == 0 {
        status::set_error("null films handle".into());
        return None;
    }
    // SAFETY: Handles are created exclusively by `films_new` via `Box::into_raw`
    // and freed once by `films_free`.
    Some(unsafe { &mut *(handle as *mut FilmsView) })
}

/// Returns the browser ABI version spoken by this bridge (`1`).
#[no_mangle]
pub extern "C" fn films_abi_version() -> u32 {
    ABI_VERSION
}

/// Pointer to the last UTF-8 error message.
#[no_mangle]
pub extern "C" fn films_last_error_ptr() -> *const u8 {
    status::last_error_ptr()
}

/// Byte length of the last UTF-8 error message.
#[no_mangle]
pub extern "C" fn films_last_error_len() -> usize {
    status::last_error_len()
}

/// Allocates a soap-films scene for `scene_code`
/// (`0 = bubble`, `1 = catenoid`, `2 = plateau`, `3 = foam`) with `seed`.
#[no_mangle]
pub extern "C" fn films_new(scene_code: u32, seed: u32) -> usize {
    status::clear_error();
    let Some(kind) = SceneKind::from_code(scene_code) else {
        status::set_error(format!("unknown films scene code {scene_code}"));
        return 0;
    };
    match FilmsView::new(kind, u64::from(seed)) {
        Ok(view) => Box::into_raw(Box::new(view)) as usize,
        Err(e) => {
            status::set_error(format!("{e}"));
            0
        }
    }
}

/// Releases a scene allocated by [`films_new`].
#[no_mangle]
pub extern "C" fn films_free(handle: usize) {
    if handle != 0 {
        // SAFETY: Reclaims the allocation created by `films_new`.
        let _ = unsafe { Box::from_raw(handle as *mut FilmsView) };
    }
}

/// Advances the active scene simulation by `dt` seconds.
#[no_mangle]
pub extern "C" fn films_step(handle: usize, dt: f64) -> i32 {
    status::clear_error();
    let Some(view) = ptr_mut(handle) else {
        return -1;
    };
    view.step(dt);
    0
}

/// Updates the catenoid ring separation ratio `h / R` (`0.2..=1.6`).
#[no_mangle]
pub extern "C" fn films_set_ratio(handle: usize, ratio: f64) -> i32 {
    status::clear_error();
    let Some(view) = ptr_mut(handle) else {
        return -1;
    };
    match view.set_ratio(ratio) {
        Ok(()) => 0,
        Err(e) => {
            status::set_error(format!("{e}"));
            -1
        }
    }
}

/// Updates the bubble evaporation rate (`nm/s`, `0..=60`).
#[no_mangle]
pub extern "C" fn films_set_evaporation(handle: usize, evap_nm_s: f64) -> i32 {
    status::clear_error();
    let Some(view) = ptr_mut(handle) else {
        return -1;
    };
    match view.set_evaporation(evap_nm_s) {
        Ok(()) => 0,
        Err(e) => {
            status::set_error(format!("{e}"));
            -1
        }
    }
}

/// Pops the soap bubble immediately.
#[no_mangle]
pub extern "C" fn films_pop(handle: usize) -> i32 {
    status::clear_error();
    let Some(view) = ptr_mut(handle) else {
        return -1;
    };
    view.pop_bubble();
    0
}

/// Blows a fresh draining soap bubble.
#[no_mangle]
pub extern "C" fn films_blow_fresh(handle: usize) -> i32 {
    status::clear_error();
    let Some(view) = ptr_mut(handle) else {
        return -1;
    };
    match view.blow_fresh() {
        Ok(()) => 0,
        Err(e) => {
            status::set_error(format!("{e}"));
            -1
        }
    }
}

/// Sets orbit camera spherical coordinates `(yaw, pitch, distance)`.
#[no_mangle]
pub extern "C" fn films_set_camera(handle: usize, yaw: f64, pitch: f64, distance: f64) -> i32 {
    status::clear_error();
    let Some(view) = ptr_mut(handle) else {
        return -1;
    };
    view.set_camera(yaw, pitch, distance);
    0
}

/// Sets the physical 35 mm-equivalent lens focal length and fixed `EV₁₀₀`,
/// switching auto-exposure to manual.
#[no_mangle]
pub extern "C" fn films_set_lens(handle: usize, focal_35mm: f64, ev100: f64) -> i32 {
    status::clear_error();
    if !focal_35mm.is_finite() || focal_35mm <= 0.0 || !ev100.is_finite() {
        status::set_error("invalid lens focal length or ev100".into());
        return -2;
    }
    let Some(view) = ptr_mut(handle) else {
        return -1;
    };
    view.set_lens(focal_35mm, ev100);
    0
}

/// Orbits the camera by `(d_yaw, d_pitch)` radians.
#[no_mangle]
pub extern "C" fn films_orbit(handle: usize, d_yaw: f64, d_pitch: f64) -> i32 {
    status::clear_error();
    let Some(view) = ptr_mut(handle) else {
        return -1;
    };
    view.camera.orbit(d_yaw, d_pitch);
    0
}

/// Zooms the camera by multiplicative `factor`.
#[no_mangle]
pub extern "C" fn films_zoom(handle: usize, factor: f64) -> i32 {
    status::clear_error();
    let Some(view) = ptr_mut(handle) else {
        return -1;
    };
    view.camera.zoom(factor);
    0
}

/// Returns the mesh revision counter.
#[no_mangle]
pub extern "C" fn films_mesh_version(handle: usize) -> u32 {
    ptr_ref(handle).map_or(0, FilmsView::mesh_version)
}

/// Returns the texture revision counter.
#[no_mangle]
pub extern "C" fn films_texture_version(handle: usize) -> u32 {
    ptr_ref(handle).map_or(0, FilmsView::texture_version)
}

/// Returns the bit-exact 64-bit state fingerprint for determinism checks.
#[no_mangle]
pub extern "C" fn films_fingerprint(handle: usize) -> u64 {
    ptr_ref(handle).map_or(0, FilmsView::fingerprint)
}

/// Number of meshes in the scene.
#[no_mangle]
pub extern "C" fn films_mesh_count(handle: usize) -> i32 {
    ptr_ref(handle).map_or(-1, |v| v.scene.meshes.len() as i32)
}

/// Pointer to mesh `id` vertex buffer (`[px, py, pz, nx, ny, nz]`).
#[no_mangle]
pub extern "C" fn films_mesh_vertices_ptr(handle: usize, id: u32) -> *const f32 {
    ptr_ref(handle)
        .and_then(|v| v.scene.meshes.get(id as usize))
        .map_or(core::ptr::null(), |m| m.vertices.as_ptr())
}

/// Length (in `f32` elements) of mesh `id` vertex buffer.
#[no_mangle]
pub extern "C" fn films_mesh_vertices_len(handle: usize, id: u32) -> usize {
    ptr_ref(handle)
        .and_then(|v| v.scene.meshes.get(id as usize))
        .map_or(0, |m| m.vertices.len())
}

/// Pointer to mesh `id` surface attribute buffer (`u, v, tx, ty, tz, sign`).
#[no_mangle]
pub extern "C" fn films_mesh_surface_ptr(handle: usize, id: u32) -> *const f32 {
    ptr_ref(handle)
        .and_then(|v| v.scene.meshes.get(id as usize))
        .map_or(core::ptr::null(), |m| m.surface.as_ptr())
}

/// Length (in `f32` elements) of mesh `id` surface attribute buffer.
#[no_mangle]
pub extern "C" fn films_mesh_surface_len(handle: usize, id: u32) -> usize {
    ptr_ref(handle)
        .and_then(|v| v.scene.meshes.get(id as usize))
        .map_or(0, |m| m.surface.len())
}

/// Pointer to mesh `id` triangle index buffer.
#[no_mangle]
pub extern "C" fn films_mesh_indices_ptr(handle: usize, id: u32) -> *const u32 {
    ptr_ref(handle)
        .and_then(|v| v.scene.meshes.get(id as usize))
        .map_or(core::ptr::null(), |m| m.indices.as_ptr())
}

/// Length (in `u32` elements) of mesh `id` triangle index buffer.
#[no_mangle]
pub extern "C" fn films_mesh_indices_len(handle: usize, id: u32) -> usize {
    ptr_ref(handle)
        .and_then(|v| v.scene.meshes.get(id as usize))
        .map_or(0, |m| m.indices.len())
}

/// Number of textures in the scene.
#[no_mangle]
pub extern "C" fn films_texture_count(handle: usize) -> i32 {
    ptr_ref(handle).map_or(-1, |v| v.scene.textures.len() as i32)
}

/// Width in pixels of texture `id`.
#[no_mangle]
pub extern "C" fn films_texture_width(handle: usize, id: u32) -> u32 {
    ptr_ref(handle)
        .and_then(|v| v.scene.textures.get(id as usize))
        .map_or(0, |t| t.width)
}

/// Height in pixels of texture `id`.
#[no_mangle]
pub extern "C" fn films_texture_height(handle: usize, id: u32) -> u32 {
    ptr_ref(handle)
        .and_then(|v| v.scene.textures.get(id as usize))
        .map_or(0, |t| t.height)
}

/// Returns `1` if texture `id` is sRGB, `0` if linear, or `-1` on error.
#[no_mangle]
pub extern "C" fn films_texture_srgb(handle: usize, id: u32) -> i32 {
    ptr_ref(handle)
        .and_then(|v| v.scene.textures.get(id as usize))
        .map_or(-1, |t| i32::from(t.srgb))
}

/// Pointer to RGBA8 pixel buffer of texture `id`.
#[no_mangle]
pub extern "C" fn films_texture_pixels_ptr(handle: usize, id: u32) -> *const u8 {
    ptr_ref(handle)
        .and_then(|v| v.scene.textures.get(id as usize))
        .map_or(core::ptr::null(), |t| t.pixels.as_ptr())
}

/// Byte length of RGBA8 pixel buffer of texture `id`.
#[no_mangle]
pub extern "C" fn films_texture_pixels_len(handle: usize, id: u32) -> usize {
    ptr_ref(handle)
        .and_then(|v| v.scene.textures.get(id as usize))
        .map_or(0, |t| t.pixels.len())
}

/// Encodes one WebGL2 draw-command buffer frame for viewport `width × height`.
/// Returns the word count (or `-1` on error).
#[no_mangle]
pub extern "C" fn films_encode(handle: usize, width: u32, height: u32) -> i32 {
    status::clear_error();
    let Some(view) = ptr_mut(handle) else {
        return -1;
    };
    view.encode(width, height) as i32
}

/// Pointer to the encoded WebGL2 command buffer words.
#[no_mangle]
pub extern "C" fn films_commands_ptr(handle: usize) -> *const u32 {
    ptr_ref(handle).map_or(core::ptr::null(), FilmsView::commands_ptr)
}

/// Returns the byte length of the UTF-8 JSON readout buffer (or `-1` on error).
#[no_mangle]
pub extern "C" fn films_readouts(handle: usize) -> i32 {
    status::clear_error();
    let Some(view) = ptr_ref(handle) else {
        return -1;
    };
    view.text_len() as i32
}

/// Pointer to the UTF-8 JSON readout buffer.
#[no_mangle]
pub extern "C" fn films_text_ptr(handle: usize) -> *const u8 {
    ptr_ref(handle).map_or(core::ptr::null(), FilmsView::text_ptr)
}

#[cfg(test)]
mod tests;
