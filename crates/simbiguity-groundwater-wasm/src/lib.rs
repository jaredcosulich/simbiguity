//! WebAssembly browser bridge for [`simbiguity_groundwater`].
//!
//! Exports a flat C-ABI (`groundwater_*`) over shared linear memory for the
//! interactive 3D Caves & Groundwater showcase (`site/demos/caves/`) and
//! native-vs-WASM bit-exact determinism checks (`groundwater_fingerprint`).
#![deny(missing_docs)]

mod chamber_geometry;
mod determinism;
mod geometry;
mod mesh_ops;
mod presets;
mod readouts;
mod scene;
mod status;
mod textures;

use std::boxed::Box;
use std::format;

pub use determinism::{groundwater_det_probe, groundwater_det_replay};
pub use presets::PresetKind;
pub use scene::GroundwaterView;
pub use status::ABI_VERSION;
pub use textures::TEX_SIZE;

fn ptr_ref<'a>(handle: usize) -> Option<&'a GroundwaterView> {
    if handle == 0 {
        status::set_error("null groundwater scene handle");
        return None;
    }
    // SAFETY: Handles are created exclusively by `groundwater_new` via
    // `Box::into_raw` and freed once by `groundwater_free`.
    Some(unsafe { &*(handle as *const GroundwaterView) })
}

fn ptr_mut<'a>(handle: usize) -> Option<&'a mut GroundwaterView> {
    if handle == 0 {
        status::set_error("null groundwater scene handle");
        return None;
    }
    // SAFETY: Handles are created exclusively by `groundwater_new` via
    // `Box::into_raw` and freed once by `groundwater_free`.
    Some(unsafe { &mut *(handle as *mut GroundwaterView) })
}

/// Returns the browser ABI version spoken by this bridge (`1`).
#[no_mangle]
pub extern "C" fn groundwater_abi_version() -> u32 {
    ABI_VERSION
}

/// Pointer to the last UTF-8 error message.
#[no_mangle]
pub extern "C" fn groundwater_last_error_ptr() -> *const u8 {
    status::last_error_ptr()
}

/// Byte length of the last UTF-8 error message.
#[no_mangle]
pub extern "C" fn groundwater_last_error_len() -> usize {
    status::last_error_len()
}

/// Allocates a groundwater showcase scene for `preset_code` (`0 = hillside`,
/// `1 = well`, `2 = karst`, `3 = chamber`) and returns its handle (or `0` on error).
#[no_mangle]
pub extern "C" fn groundwater_new(preset_code: u32) -> usize {
    status::clear_error();
    let Some(kind) = PresetKind::from_code(preset_code) else {
        status::set_error(format!("unknown groundwater preset code {preset_code}"));
        return 0;
    };
    match GroundwaterView::new(kind) {
        Ok(view) => Box::into_raw(Box::new(view)) as usize,
        Err(e) => {
            status::set_error(format!("{e}"));
            0
        }
    }
}

/// Releases a scene allocated by [`groundwater_new`].
#[no_mangle]
pub extern "C" fn groundwater_free(handle: usize) {
    if handle != 0 {
        // SAFETY: Reclaims the allocation created by `groundwater_new`.
        let _ = unsafe { Box::from_raw(handle as *mut GroundwaterView) };
    }
}

/// Updates annual rainfall recharge (mm/yr).
#[no_mangle]
pub extern "C" fn groundwater_set_rain(handle: usize, rain_mm_yr: f64) -> i32 {
    status::clear_error();
    let Some(view) = ptr_mut(handle) else {
        return -1;
    };
    match view.set_rain(rain_mm_yr) {
        Ok(()) => 0,
        Err(e) => {
            status::set_error(format!("{e}"));
            -1
        }
    }
}

/// Updates pumping well extraction rate (L/s).
#[no_mangle]
pub extern "C" fn groundwater_set_well(handle: usize, rate_l_s: f64) -> i32 {
    status::clear_error();
    let Some(view) = ptr_mut(handle) else {
        return -1;
    };
    match view.set_well(rate_l_s) {
        Ok(()) => 0,
        Err(e) => {
            status::set_error(format!("{e}"));
            -1
        }
    }
}

/// Updates soil and cave $P_{\text{CO}_2}$ (atm).
#[no_mangle]
pub extern "C" fn groundwater_set_pco2(handle: usize, soil_atm: f64, cave_atm: f64) -> i32 {
    status::clear_error();
    let Some(view) = ptr_mut(handle) else {
        return -1;
    };
    match view.set_pco2(soil_atm, cave_atm) {
        Ok(()) => 0,
        Err(e) => {
            status::set_error(format!("{e}"));
            -1
        }
    }
}

/// Advances karst dissolution and speleothem growth by `years` Julian years.
#[no_mangle]
pub extern "C" fn groundwater_advance(handle: usize, years: f64) -> i32 {
    status::clear_error();
    let Some(view) = ptr_mut(handle) else {
        return -1;
    };
    match view.advance_years(years) {
        Ok(()) => 0,
        Err(e) => {
            status::set_error(format!("{e}"));
            -1
        }
    }
}

/// Orbits the camera by `(d_yaw, d_pitch)` radians.
#[no_mangle]
pub extern "C" fn groundwater_orbit(handle: usize, d_yaw: f64, d_pitch: f64) -> i32 {
    status::clear_error();
    let Some(view) = ptr_mut(handle) else {
        return -1;
    };
    view.camera.orbit(d_yaw, d_pitch);
    0
}

/// Zooms the camera by multiplicative `factor`.
#[no_mangle]
pub extern "C" fn groundwater_zoom(handle: usize, factor: f64) -> i32 {
    status::clear_error();
    let Some(view) = ptr_mut(handle) else {
        return -1;
    };
    view.camera.zoom(factor);
    0
}

/// Returns the mesh/texture revision counter.
#[no_mangle]
pub extern "C" fn groundwater_mesh_version(handle: usize) -> u32 {
    ptr_ref(handle).map_or(0, GroundwaterView::mesh_version)
}

/// Returns the bit-exact 64-bit state fingerprint for determinism checks.
#[no_mangle]
pub extern "C" fn groundwater_fingerprint(handle: usize) -> u64 {
    ptr_ref(handle).map_or(0, GroundwaterView::fingerprint)
}

/// Number of meshes in the scene.
#[no_mangle]
pub extern "C" fn groundwater_mesh_count(handle: usize) -> i32 {
    ptr_ref(handle).map_or(-1, |v| v.scene.meshes.len() as i32)
}

/// Pointer to mesh `id` vertex buffer (`f32` slices of `[px, py, pz, nx, ny, nz]`).
#[no_mangle]
pub extern "C" fn groundwater_mesh_vertices_ptr(handle: usize, id: u32) -> *const f32 {
    ptr_ref(handle)
        .and_then(|v| v.scene.meshes.get(id as usize))
        .map_or(core::ptr::null(), |m| m.vertices.as_ptr())
}

/// Length (in `f32` elements) of mesh `id` vertex buffer.
#[no_mangle]
pub extern "C" fn groundwater_mesh_vertices_len(handle: usize, id: u32) -> usize {
    ptr_ref(handle)
        .and_then(|v| v.scene.meshes.get(id as usize))
        .map_or(0, |m| m.vertices.len())
}

/// Pointer to mesh `id` surface attribute buffer (`u, v, tx, ty, tz, sign`).
#[no_mangle]
pub extern "C" fn groundwater_mesh_surface_ptr(handle: usize, id: u32) -> *const f32 {
    ptr_ref(handle)
        .and_then(|v| v.scene.meshes.get(id as usize))
        .map_or(core::ptr::null(), |m| m.surface.as_ptr())
}

/// Length (in `f32` elements) of mesh `id` surface attribute buffer.
#[no_mangle]
pub extern "C" fn groundwater_mesh_surface_len(handle: usize, id: u32) -> usize {
    ptr_ref(handle)
        .and_then(|v| v.scene.meshes.get(id as usize))
        .map_or(0, |m| m.surface.len())
}

/// Pointer to mesh `id` triangle index buffer.
#[no_mangle]
pub extern "C" fn groundwater_mesh_indices_ptr(handle: usize, id: u32) -> *const u32 {
    ptr_ref(handle)
        .and_then(|v| v.scene.meshes.get(id as usize))
        .map_or(core::ptr::null(), |m| m.indices.as_ptr())
}

/// Length (in `u32` elements) of mesh `id` triangle index buffer.
#[no_mangle]
pub extern "C" fn groundwater_mesh_indices_len(handle: usize, id: u32) -> usize {
    ptr_ref(handle)
        .and_then(|v| v.scene.meshes.get(id as usize))
        .map_or(0, |m| m.indices.len())
}

/// Number of textures in the scene.
#[no_mangle]
pub extern "C" fn groundwater_texture_count(handle: usize) -> i32 {
    ptr_ref(handle).map_or(-1, |v| v.scene.textures.len() as i32)
}

/// Width in pixels of texture `id`.
#[no_mangle]
pub extern "C" fn groundwater_texture_width(handle: usize, id: u32) -> u32 {
    ptr_ref(handle)
        .and_then(|v| v.scene.textures.get(id as usize))
        .map_or(0, |t| t.width)
}

/// Height in pixels of texture `id`.
#[no_mangle]
pub extern "C" fn groundwater_texture_height(handle: usize, id: u32) -> u32 {
    ptr_ref(handle)
        .and_then(|v| v.scene.textures.get(id as usize))
        .map_or(0, |t| t.height)
}

/// Returns `1` if texture `id` is sRGB, `0` if linear, or `-1` on invalid handle/id.
#[no_mangle]
pub extern "C" fn groundwater_texture_srgb(handle: usize, id: u32) -> i32 {
    ptr_ref(handle)
        .and_then(|v| v.scene.textures.get(id as usize))
        .map_or(-1, |t| i32::from(t.srgb))
}

/// Pointer to RGBA8 pixel buffer of texture `id`.
#[no_mangle]
pub extern "C" fn groundwater_texture_pixels_ptr(handle: usize, id: u32) -> *const u8 {
    ptr_ref(handle)
        .and_then(|v| v.scene.textures.get(id as usize))
        .map_or(core::ptr::null(), |t| t.pixels.as_ptr())
}

/// Byte length of RGBA8 pixel buffer of texture `id`.
#[no_mangle]
pub extern "C" fn groundwater_texture_pixels_len(handle: usize, id: u32) -> usize {
    ptr_ref(handle)
        .and_then(|v| v.scene.textures.get(id as usize))
        .map_or(0, |t| t.pixels.len())
}

/// Encodes one frame into the command buffer and returns its word count.
#[no_mangle]
pub extern "C" fn groundwater_encode(handle: usize, width: u32, height: u32) -> i32 {
    status::clear_error();
    let Some(view) = ptr_mut(handle) else {
        return -1;
    };
    view.encode(width, height) as i32
}

/// Pointer to the encoded frame command buffer words.
#[no_mangle]
pub extern "C" fn groundwater_commands_ptr(handle: usize) -> *const u32 {
    ptr_ref(handle).map_or(core::ptr::null(), GroundwaterView::commands_ptr)
}

/// Pointer to the packed `f32` cut-face section array (ground surface, water
/// table, and karst aperture profile).
#[no_mangle]
pub extern "C" fn groundwater_section_ptr(handle: usize) -> *const f32 {
    ptr_ref(handle).map_or(core::ptr::null(), GroundwaterView::section_ptr)
}

/// Element count of the packed `f32` cut-face section array.
#[no_mangle]
pub extern "C" fn groundwater_section_len(handle: usize) -> usize {
    ptr_ref(handle).map_or(0, GroundwaterView::section_len)
}

/// Returns the byte length of the JSON readouts buffer.
#[no_mangle]
pub extern "C" fn groundwater_readouts(handle: usize) -> i32 {
    ptr_ref(handle).map_or(-1, |v| v.text_len() as i32)
}

#[cfg(test)]
mod tests;

/// Pointer to the UTF-8 JSON readouts buffer.
#[no_mangle]
pub extern "C" fn groundwater_text_ptr(handle: usize) -> *const u8 {
    ptr_ref(handle).map_or(core::ptr::null(), GroundwaterView::text_ptr)
}
