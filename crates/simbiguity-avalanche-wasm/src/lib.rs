//! WebAssembly browser bridge for [`simbiguity_avalanche`].
//!
//! Exports a flat C-ABI (`avalanche_*`) over shared linear memory for the
//! interactive 3D alpine avalanche & granular debris flow showcase
//! (`site/demos/avalanche/`) and bit-exact determinism checks
//! (`avalanche_fingerprint`).
#![deny(missing_docs)]

mod determinism;
mod geometry;
mod ground;
mod lighting;
mod pick;
mod powder_mesh;
mod presets;
mod readouts;
mod scene;
mod status;
mod terrain_tex_cache;
#[cfg(test)]
mod tests;
mod textures;
mod visual_cache;

use std::boxed::Box;
use std::format;

pub use determinism::{avalanche_det_probe, avalanche_det_replay};
pub use presets::PresetKind;
pub use scene::AvalancheView;
pub use status::ABI_VERSION;
pub use textures::TERRAIN_TEX_SIZE;

fn ptr_ref<'a>(handle: usize) -> Option<&'a AvalancheView> {
    if handle == 0 {
        status::set_error("null avalanche scene handle");
        return None;
    }
    // SAFETY: Handles are created exclusively by `avalanche_new*`
    // via `Box::into_raw` and freed once by `avalanche_free`.
    Some(unsafe { &*(handle as *const AvalancheView) })
}

fn ptr_mut<'a>(handle: usize) -> Option<&'a mut AvalancheView> {
    if handle == 0 {
        status::set_error("null avalanche scene handle");
        return None;
    }
    // SAFETY: Handles are created exclusively by `avalanche_new*`
    // via `Box::into_raw` and freed once by `avalanche_free`.
    Some(unsafe { &mut *(handle as *mut AvalancheView) })
}

/// Returns the browser ABI version spoken by this bridge (`1`).
#[no_mangle]
pub extern "C" fn avalanche_abi_version() -> u32 {
    ABI_VERSION
}

/// Pointer to the last UTF-8 error message.
#[no_mangle]
pub extern "C" fn avalanche_last_error_ptr() -> *const u8 {
    status::last_error_ptr()
}

/// Byte length of the last UTF-8 error message.
#[no_mangle]
pub extern "C" fn avalanche_last_error_len() -> usize {
    status::last_error_len()
}

#[cfg_attr(target_arch = "wasm32", cold)]
#[inline(never)]
fn parse_preset(preset_code: u32) -> Option<PresetKind> {
    let kind = PresetKind::from_code(preset_code);
    if kind.is_none() {
        status::set_error(format!("unknown avalanche preset code {preset_code}"));
    }
    kind
}

#[cfg_attr(target_arch = "wasm32", cold)]
#[inline(never)]
fn finish_new(res: Result<AvalancheView, simbiguity_avalanche::AvalancheError>) -> usize {
    match res {
        Ok(view) => Box::into_raw(Box::new(view)) as usize,
        Err(e) => {
            status::set_error(format!("{e}"));
            0
        }
    }
}

/// Allocates an avalanche scene for `preset_code` (`0 = dry`, `1 = wet`,
/// `2 = berm`, `3 = rock`) warmed to its showcase timestamp.
#[no_mangle]
pub extern "C" fn avalanche_new(preset_code: u32) -> usize {
    status::clear_error();
    let Some(kind) = parse_preset(preset_code) else {
        return 0;
    };
    finish_new(AvalancheView::new(kind))
}

/// Allocates an avalanche scene with explicit initial slab depth (m) and warmup duration (s).
#[no_mangle]
pub extern "C" fn avalanche_new_custom(
    preset_code: u32,
    slab_depth_m: f64,
    warmup_s: f64,
) -> usize {
    status::clear_error();
    let Some(kind) = parse_preset(preset_code) else {
        return 0;
    };
    finish_new(AvalancheView::with_initial(kind, slab_depth_m, warmup_s))
}

/// Allocates an avalanche scene with explicit slab depth (m), Coulomb friction
/// `mu`, Voellmy drag `xi`, entrainment flag (`entrainment_on != 0`), and
/// warmup duration `warmup_s` (s, capped at 20 s), warming the field before
/// its single scene bake.
#[no_mangle]
pub extern "C" fn avalanche_new_warmed(
    preset_code: u32,
    slab_depth_m: f64,
    mu: f64,
    xi: f64,
    entrainment_on: u32,
    warmup_s: f64,
) -> usize {
    status::clear_error();
    let Some(kind) = parse_preset(preset_code) else {
        return 0;
    };
    finish_new(AvalancheView::warmed(
        kind,
        slab_depth_m,
        mu,
        xi,
        entrainment_on != 0,
        warmup_s,
    ))
}

/// Releases a scene allocated by [`avalanche_new`], [`avalanche_new_custom`], or
/// [`avalanche_new_warmed`].
#[no_mangle]
pub extern "C" fn avalanche_free(handle: usize) {
    if handle != 0 {
        // SAFETY: Reclaims the allocation created by `avalanche_new*`.
        let _ = unsafe { Box::from_raw(handle as *mut AvalancheView) };
    }
}

/// Advances the avalanche simulation by `dt_s` seconds.
#[no_mangle]
pub extern "C" fn avalanche_step(handle: usize, dt_s: f64) -> i32 {
    status::clear_error();
    let Some(view) = ptr_mut(handle) else {
        return -1;
    };
    view.step_seconds(dt_s);
    0
}

/// Updates Coulomb friction `mu`, Voellmy drag `xi`, slab depth `slab_depth_m`,
/// and entrainment flag (`entrainment_on != 0`).
#[no_mangle]
pub extern "C" fn avalanche_set_params(
    handle: usize,
    mu: f64,
    xi: f64,
    slab_depth_m: f64,
    entrainment_on: u32,
) -> i32 {
    status::clear_error();
    let Some(view) = ptr_mut(handle) else {
        return -1;
    };
    match view.set_params(mu, xi, slab_depth_m, entrainment_on != 0) {
        Ok(()) => 0,
        Err(e) => {
            status::set_error(format!("{e}"));
            -1
        }
    }
}

/// Triggers a fresh slab fracture release at world `(x_m, z_m)` metres.
#[no_mangle]
pub extern "C" fn avalanche_trigger_slab(handle: usize, x_m: f64, z_m: f64) -> i32 {
    status::clear_error();
    let Some(view) = ptr_mut(handle) else {
        return -1;
    };
    view.trigger_slab_at(x_m, z_m);
    0
}

/// Places a V-shaped earth deflection berm pointing upslope at world `(x_m, z_m)`.
#[no_mangle]
pub extern "C" fn avalanche_place_berm(handle: usize, x_m: f64, z_m: f64) -> i32 {
    status::clear_error();
    let Some(view) = ptr_mut(handle) else {
        return -1;
    };
    view.place_berm_at(x_m, z_m);
    0
}

/// Handles a 3D viewport click via ray-picking (`mode = 0`: trigger slab,
/// `mode = 1`: place deflection berm). Returns `1` on terrain hit, `0` on miss, `-1` on error.
#[no_mangle]
pub extern "C" fn avalanche_click(
    handle: usize,
    px: f64,
    py: f64,
    width: f64,
    height: f64,
    mode: u32,
) -> i32 {
    status::clear_error();
    let Some(view) = ptr_mut(handle) else {
        return -1;
    };
    if view.handle_click(px, py, width, height, mode) {
        1
    } else {
        0
    }
}

/// Orbits the camera by `(d_yaw, d_pitch)` radians.
#[no_mangle]
pub extern "C" fn avalanche_orbit(handle: usize, d_yaw: f64, d_pitch: f64) -> i32 {
    status::clear_error();
    let Some(view) = ptr_mut(handle) else {
        return -1;
    };
    view.camera.orbit(d_yaw, d_pitch);
    0
}

/// Zooms the camera by multiplicative `factor`.
#[no_mangle]
pub extern "C" fn avalanche_zoom(handle: usize, factor: f64) -> i32 {
    status::clear_error();
    let Some(view) = ptr_mut(handle) else {
        return -1;
    };
    view.camera.zoom(factor);
    0
}

/// Sets exact orbit camera yaw (rad), pitch (rad), and distance.
#[no_mangle]
pub extern "C" fn avalanche_set_camera(handle: usize, yaw: f64, pitch: f64, distance: f64) -> i32 {
    status::clear_error();
    let Some(view) = ptr_mut(handle) else {
        return -1;
    };
    view.set_camera(yaw, pitch, distance);
    0
}

/// Returns the dynamic mesh revision counter.
#[no_mangle]
pub extern "C" fn avalanche_mesh_version(handle: usize) -> u32 {
    ptr_ref(handle).map_or(0, AvalancheView::mesh_version)
}

/// Returns the dynamic terrain texture revision counter.
#[no_mangle]
pub extern "C" fn avalanche_texture_version(handle: usize) -> u32 {
    ptr_ref(handle).map_or(0, AvalancheView::texture_version)
}

/// Returns the bit-exact 64-bit state fingerprint for determinism checks.
#[no_mangle]
pub extern "C" fn avalanche_fingerprint(handle: usize) -> u64 {
    ptr_ref(handle).map_or(0, AvalancheView::fingerprint)
}

/// Number of meshes in the scene.
#[no_mangle]
pub extern "C" fn avalanche_mesh_count(handle: usize) -> i32 {
    ptr_ref(handle).map_or(-1, |v| v.scene.meshes.len() as i32)
}

/// Pointer to mesh `id` vertex buffer (`f32` slices of `[px, py, pz, nx, ny, nz]`).
#[no_mangle]
pub extern "C" fn avalanche_mesh_vertices_ptr(handle: usize, id: u32) -> *const f32 {
    ptr_ref(handle)
        .and_then(|v| v.scene.meshes.get(id as usize))
        .map_or(core::ptr::null(), |m| m.vertices.as_ptr())
}

/// Length (in `f32` elements) of mesh `id` vertex buffer.
#[no_mangle]
pub extern "C" fn avalanche_mesh_vertices_len(handle: usize, id: u32) -> usize {
    ptr_ref(handle)
        .and_then(|v| v.scene.meshes.get(id as usize))
        .map_or(0, |m| m.vertices.len())
}

/// Pointer to mesh `id` surface attribute buffer (`u, v, tx, ty, tz, sign`).
#[no_mangle]
pub extern "C" fn avalanche_mesh_surface_ptr(handle: usize, id: u32) -> *const f32 {
    ptr_ref(handle)
        .and_then(|v| v.scene.meshes.get(id as usize))
        .map_or(core::ptr::null(), |m| m.surface.as_ptr())
}

/// Length (in `f32` elements) of mesh `id` surface attribute buffer.
#[no_mangle]
pub extern "C" fn avalanche_mesh_surface_len(handle: usize, id: u32) -> usize {
    ptr_ref(handle)
        .and_then(|v| v.scene.meshes.get(id as usize))
        .map_or(0, |m| m.surface.len())
}

/// Pointer to mesh `id` triangle index buffer (`u32`).
#[no_mangle]
pub extern "C" fn avalanche_mesh_indices_ptr(handle: usize, id: u32) -> *const u32 {
    ptr_ref(handle)
        .and_then(|v| v.scene.meshes.get(id as usize))
        .map_or(core::ptr::null(), |m| m.indices.as_ptr())
}

/// Length (in `u32` elements) of mesh `id` triangle index buffer.
#[no_mangle]
pub extern "C" fn avalanche_mesh_indices_len(handle: usize, id: u32) -> usize {
    ptr_ref(handle)
        .and_then(|v| v.scene.meshes.get(id as usize))
        .map_or(0, |m| m.indices.len())
}

/// Number of textures in the scene.
#[no_mangle]
pub extern "C" fn avalanche_texture_count(handle: usize) -> i32 {
    ptr_ref(handle).map_or(-1, |v| v.scene.textures.len() as i32)
}

/// Width of texture `id` in texels.
#[no_mangle]
pub extern "C" fn avalanche_texture_width(handle: usize, id: u32) -> u32 {
    ptr_ref(handle)
        .and_then(|v| v.scene.textures.get(id as usize))
        .map_or(0, |t| t.width)
}

/// Height of texture `id` in texels.
#[no_mangle]
pub extern "C" fn avalanche_texture_height(handle: usize, id: u32) -> u32 {
    ptr_ref(handle)
        .and_then(|v| v.scene.textures.get(id as usize))
        .map_or(0, |t| t.height)
}

/// Returns `1` if texture `id` stores sRGB albedo, `0` for linear data, `-1` on error.
#[no_mangle]
pub extern "C" fn avalanche_texture_srgb(handle: usize, id: u32) -> i32 {
    ptr_ref(handle)
        .and_then(|v| v.scene.textures.get(id as usize))
        .map_or(-1, |t| i32::from(t.srgb))
}

/// Pointer to texture `id` RGBA8 pixel bytes.
#[no_mangle]
pub extern "C" fn avalanche_texture_pixels_ptr(handle: usize, id: u32) -> *const u8 {
    ptr_ref(handle)
        .and_then(|v| v.scene.textures.get(id as usize))
        .map_or(core::ptr::null(), |t| t.pixels.as_ptr())
}

/// Byte length of texture `id` RGBA8 pixel buffer.
#[no_mangle]
pub extern "C" fn avalanche_texture_pixels_len(handle: usize, id: u32) -> usize {
    ptr_ref(handle)
        .and_then(|v| v.scene.textures.get(id as usize))
        .map_or(0, |t| t.pixels.len())
}

/// Encodes one WebGL2 draw-command buffer frame for viewport `width × height`
/// and returns the number of `u32` words (or `-1` on error).
#[no_mangle]
pub extern "C" fn avalanche_encode(handle: usize, width: u32, height: u32) -> i32 {
    status::clear_error();
    let Some(view) = ptr_mut(handle) else {
        return -1;
    };
    view.encode(width, height) as i32
}

/// Pointer to the encoded WebGL2 command buffer (`u32` words).
#[no_mangle]
pub extern "C" fn avalanche_commands_ptr(handle: usize) -> *const u32 {
    ptr_ref(handle).map_or(core::ptr::null(), AvalancheView::commands_ptr)
}

/// Writes the latest JSON telemetry readouts and returns its byte length (or `-1`).
#[no_mangle]
pub extern "C" fn avalanche_readouts(handle: usize) -> i32 {
    status::clear_error();
    let Some(view) = ptr_ref(handle) else {
        return -1;
    };
    view.text_len() as i32
}

/// Pointer to the UTF-8 JSON readout buffer populated by [`avalanche_readouts`].
#[no_mangle]
pub extern "C" fn avalanche_text_ptr(handle: usize) -> *const u8 {
    ptr_ref(handle).map_or(core::ptr::null(), AvalancheView::text_ptr)
}
