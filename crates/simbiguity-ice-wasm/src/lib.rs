//! WebAssembly browser bridge for [`simbiguity_ice`].
//!
//! Exports a flat C-ABI (`ice_*`) over shared linear memory for the interactive
//! photoreal 3D frozen-lake and polar-sea showcase (`site/demos/frozen-lake/`)
//! and native-vs-WASM determinism verification (`ice_fingerprint`).
#![deny(missing_docs)]

mod cutaway_texture;
mod determinism;
mod geometry;
mod presets;
mod props;
mod readouts;
mod scene;
mod scene_visuals;
mod status;
#[cfg(test)]
mod test_reference;
#[cfg(test)]
mod tests;
mod textures;
mod visual_cache;
mod walker_mesh;

use std::boxed::Box;
use std::format;

pub use determinism::{ice_det_probe, ice_det_replay};
pub use presets::{PresetDefaults, PresetKind, PACK_N};
pub use scene::IceView;
pub use status::ABI_VERSION;
pub use textures::{CUTAWAY_H, CUTAWAY_W, ICE_TEX_SIZE};

fn ptr_ref<'a>(handle: usize) -> Option<&'a IceView> {
    if handle == 0 {
        status::set_error("null ice scene handle");
        return None;
    }
    // SAFETY: Handles are created exclusively by `ice_new` via `Box::into_raw`
    // and freed once by `ice_free`.
    Some(unsafe { &*(handle as *const IceView) })
}

fn ptr_mut<'a>(handle: usize) -> Option<&'a mut IceView> {
    if handle == 0 {
        status::set_error("null ice scene handle");
        return None;
    }
    // SAFETY: Handles are created exclusively by `ice_new` via `Box::into_raw`
    // and freed once by `ice_free`.
    Some(unsafe { &mut *(handle as *mut IceView) })
}

/// Returns the browser ABI version spoken by this bridge (`1`).
#[no_mangle]
pub extern "C" fn ice_abi_version() -> u32 {
    ABI_VERSION
}

/// Pointer to the last UTF-8 error message.
#[no_mangle]
pub extern "C" fn ice_last_error_ptr() -> *const u8 {
    status::last_error_ptr()
}

/// Byte length of the last UTF-8 error message.
#[no_mangle]
pub extern "C" fn ice_last_error_len() -> usize {
    status::last_error_len()
}

/// Allocates a frozen-lake / polar-sea scene for `preset_code`
/// (`0 = turnover`, `1 = black-ice`, `2 = snow-flood`, `3 = safe-load`,
/// `4 = polar-sea`) and returns its opaque handle (or `0` on error).
#[no_mangle]
pub extern "C" fn ice_new(preset_code: u32) -> usize {
    status::clear_error();
    let Some(kind) = PresetKind::from_code(preset_code) else {
        status::set_error(format!("unknown ice preset code {preset_code}"));
        return 0;
    };
    match IceView::new(kind) {
        Ok(view) => Box::into_raw(Box::new(view)) as usize,
        Err(e) => {
            status::set_error(format!("{e}"));
            0
        }
    }
}

/// Releases a scene allocated by [`ice_new`].
#[no_mangle]
pub extern "C" fn ice_free(handle: usize) {
    if handle != 0 {
        // SAFETY: Reclaims the allocation created by `ice_new`.
        let _ = unsafe { Box::from_raw(handle as *mut IceView) };
    }
}

/// Updates air temperature (`°C`), signed wind (`m/s`), and snowfall rate (`m/day`).
#[no_mangle]
pub extern "C" fn ice_set_weather(
    handle: usize,
    air_temp_c: f64,
    wind_m_s: f64,
    snowfall_m_per_day: f64,
) -> i32 {
    status::clear_error();
    let Some(view) = ptr_mut(handle) else {
        return -1;
    };
    view.set_weather(air_temp_c, wind_m_s, snowfall_m_per_day);
    0
}

/// Sets water salinity (`0..=40 psu`) and switches between freshwater lake and
/// polar sea modes.
#[no_mangle]
pub extern "C" fn ice_set_salinity(handle: usize, salinity_psu: f64) -> i32 {
    status::clear_error();
    let Some(view) = ptr_mut(handle) else {
        return -1;
    };
    match view.set_salinity(salinity_psu) {
        Ok(()) => 0,
        Err(e) => {
            status::set_error(format!("{e}"));
            -1
        }
    }
}

/// Sets the highlighted safe-load category (`0 = all`, `1 = walker`,
/// `2 = snowmobile`, `3 = car`, `4 = light truck`).
#[no_mangle]
pub extern "C" fn ice_set_load(handle: usize, load_code: u32) -> i32 {
    status::clear_error();
    let Some(view) = ptr_mut(handle) else {
        return -1;
    };
    view.set_load(load_code);
    0
}

/// Sets clear black-ice thickness directly (centimetres) for interactive
/// Gold safe-load inspection.
#[no_mangle]
pub extern "C" fn ice_set_thickness(handle: usize, black_ice_cm: f64) -> i32 {
    status::clear_error();
    let Some(view) = ptr_mut(handle) else {
        return -1;
    };
    view.set_thickness_cm(black_ice_cm);
    0
}

/// Sets snow depth resting on the ice directly (centimetres).
#[no_mangle]
pub extern "C" fn ice_set_snow_depth(handle: usize, snow_cm: f64) -> i32 {
    status::clear_error();
    let Some(view) = ptr_mut(handle) else {
        return -1;
    };
    view.set_snow_depth_cm(snow_cm);
    0
}

/// Advances the lake/sea simulation by `days` simulated days.
#[no_mangle]
pub extern "C" fn ice_advance(handle: usize, days: f64) -> i32 {
    status::clear_error();
    let Some(view) = ptr_mut(handle) else {
        return -1;
    };
    view.advance_days(days);
    0
}

/// Orbits the camera by `(d_yaw, d_pitch)` radians.
#[no_mangle]
pub extern "C" fn ice_orbit(handle: usize, d_yaw: f64, d_pitch: f64) -> i32 {
    status::clear_error();
    let Some(view) = ptr_mut(handle) else {
        return -1;
    };
    view.camera.orbit(d_yaw, d_pitch);
    0
}

/// Zooms the camera by multiplicative `factor`.
#[no_mangle]
pub extern "C" fn ice_zoom(handle: usize, factor: f64) -> i32 {
    status::clear_error();
    let Some(view) = ptr_mut(handle) else {
        return -1;
    };
    view.camera.zoom(factor);
    0
}

/// Returns the mesh revision counter (advances only when a dynamic mesh changes).
#[no_mangle]
pub extern "C" fn ice_mesh_version(handle: usize) -> u32 {
    ptr_ref(handle).map_or(0, IceView::mesh_version)
}

/// Returns the texture revision counter (advances only when a dynamic texture changes).
#[no_mangle]
pub extern "C" fn ice_texture_version(handle: usize) -> u32 {
    ptr_ref(handle).map_or(0, IceView::texture_version)
}

/// Returns the bit-exact 64-bit state fingerprint for determinism checks.
#[no_mangle]
pub extern "C" fn ice_fingerprint(handle: usize) -> u64 {
    ptr_ref(handle).map_or(0, IceView::fingerprint)
}

/// Number of meshes in the scene.
#[no_mangle]
pub extern "C" fn ice_mesh_count(handle: usize) -> i32 {
    ptr_ref(handle).map_or(-1, |v| v.scene.meshes.len() as i32)
}

/// Pointer to mesh `id` vertex buffer (`f32` slices of `[px, py, pz, nx, ny, nz]`).
#[no_mangle]
pub extern "C" fn ice_mesh_vertices_ptr(handle: usize, id: u32) -> *const f32 {
    ptr_ref(handle)
        .and_then(|v| v.scene.meshes.get(id as usize))
        .map_or(core::ptr::null(), |m| m.vertices.as_ptr())
}

/// Length (in `f32` elements) of mesh `id` vertex buffer.
#[no_mangle]
pub extern "C" fn ice_mesh_vertices_len(handle: usize, id: u32) -> usize {
    ptr_ref(handle)
        .and_then(|v| v.scene.meshes.get(id as usize))
        .map_or(0, |m| m.vertices.len())
}

/// Pointer to mesh `id` surface attribute buffer (`u, v, tx, ty, tz, sign`).
#[no_mangle]
pub extern "C" fn ice_mesh_surface_ptr(handle: usize, id: u32) -> *const f32 {
    ptr_ref(handle)
        .and_then(|v| v.scene.meshes.get(id as usize))
        .map_or(core::ptr::null(), |m| m.surface.as_ptr())
}

/// Length (in `f32` elements) of mesh `id` surface attribute buffer.
#[no_mangle]
pub extern "C" fn ice_mesh_surface_len(handle: usize, id: u32) -> usize {
    ptr_ref(handle)
        .and_then(|v| v.scene.meshes.get(id as usize))
        .map_or(0, |m| m.surface.len())
}

/// Pointer to mesh `id` GPU skinning buffer (`8` floats per vertex: 4 joints + 4 weights).
#[no_mangle]
pub extern "C" fn ice_mesh_skin_ptr(handle: usize, id: u32) -> *const f32 {
    ptr_ref(handle)
        .map(|v| v.scene.mesh_skin_weights(simbiguity_render::MeshId(id)))
        .filter(|s| !s.is_empty())
        .map_or(core::ptr::null(), <[f32]>::as_ptr)
}

/// Length (in `f32` elements) of mesh `id` GPU skinning buffer (`0` for unskinned meshes).
#[no_mangle]
pub extern "C" fn ice_mesh_skin_len(handle: usize, id: u32) -> usize {
    ptr_ref(handle).map_or(0, |v| {
        v.scene
            .mesh_skin_weights(simbiguity_render::MeshId(id))
            .len()
    })
}

/// Pointer to mesh `id` triangle index buffer.
#[no_mangle]
pub extern "C" fn ice_mesh_indices_ptr(handle: usize, id: u32) -> *const u32 {
    ptr_ref(handle)
        .and_then(|v| v.scene.meshes.get(id as usize))
        .map_or(core::ptr::null(), |m| m.indices.as_ptr())
}

/// Length (in `u32` elements) of mesh `id` triangle index buffer.
#[no_mangle]
pub extern "C" fn ice_mesh_indices_len(handle: usize, id: u32) -> usize {
    ptr_ref(handle)
        .and_then(|v| v.scene.meshes.get(id as usize))
        .map_or(0, |m| m.indices.len())
}

/// Number of textures in the scene.
#[no_mangle]
pub extern "C" fn ice_texture_count(handle: usize) -> i32 {
    ptr_ref(handle).map_or(-1, |v| v.scene.textures.len() as i32)
}

/// Width in pixels of texture `id`.
#[no_mangle]
pub extern "C" fn ice_texture_width(handle: usize, id: u32) -> u32 {
    ptr_ref(handle)
        .and_then(|v| v.scene.textures.get(id as usize))
        .map_or(0, |t| t.width)
}

/// Height in pixels of texture `id`.
#[no_mangle]
pub extern "C" fn ice_texture_height(handle: usize, id: u32) -> u32 {
    ptr_ref(handle)
        .and_then(|v| v.scene.textures.get(id as usize))
        .map_or(0, |t| t.height)
}

/// Returns `1` if texture `id` is sRGB, `0` if linear, or `-1` on invalid handle/id.
#[no_mangle]
pub extern "C" fn ice_texture_srgb(handle: usize, id: u32) -> i32 {
    ptr_ref(handle)
        .and_then(|v| v.scene.textures.get(id as usize))
        .map_or(-1, |t| i32::from(t.srgb))
}

/// Pointer to RGBA8 pixel buffer of texture `id`.
#[no_mangle]
pub extern "C" fn ice_texture_pixels_ptr(handle: usize, id: u32) -> *const u8 {
    ptr_ref(handle)
        .and_then(|v| v.scene.textures.get(id as usize))
        .map_or(core::ptr::null(), |t| t.pixels.as_ptr())
}

/// Byte length of RGBA8 pixel buffer of texture `id`.
#[no_mangle]
pub extern "C" fn ice_texture_pixels_len(handle: usize, id: u32) -> usize {
    ptr_ref(handle)
        .and_then(|v| v.scene.textures.get(id as usize))
        .map_or(0, |t| t.pixels.len())
}

/// Encodes one frame into the command buffer and returns its word count.
#[no_mangle]
pub extern "C" fn ice_encode(handle: usize, width: u32, height: u32) -> i32 {
    status::clear_error();
    let Some(view) = ptr_mut(handle) else {
        return -1;
    };
    view.encode(width, height) as i32
}

/// Pointer to the encoded frame command buffer words.
#[no_mangle]
pub extern "C" fn ice_commands_ptr(handle: usize) -> *const u32 {
    ptr_ref(handle).map_or(core::ptr::null(), IceView::commands_ptr)
}

/// Pointer to the packed cutaway profile buffer (`[depth, temp, salinity, density] * N`).
#[no_mangle]
pub extern "C" fn ice_profile_ptr(handle: usize) -> *const f32 {
    ptr_ref(handle).map_or(core::ptr::null(), IceView::profile_ptr)
}

/// Length (in `f32` elements) of the packed cutaway profile buffer.
#[no_mangle]
pub extern "C" fn ice_profile_len(handle: usize) -> usize {
    ptr_ref(handle).map_or(0, IceView::profile_len)
}

/// Returns the byte length of the JSON readouts buffer.
#[no_mangle]
pub extern "C" fn ice_readouts(handle: usize) -> i32 {
    ptr_ref(handle).map_or(-1, |v| v.text_len() as i32)
}

/// Pointer to the UTF-8 JSON readouts buffer.
#[no_mangle]
pub extern "C" fn ice_text_ptr(handle: usize) -> *const u8 {
    ptr_ref(handle).map_or(core::ptr::null(), IceView::text_ptr)
}
