//! WebAssembly browser bridge for the photorealistic 3D firefly meadow at night.
//!
//! Exports a handle-table C-ABI (`fireflies_*`) with zero global mutable state,
//! composing `simbiguity-rhythms` (`Swarm`), `simbiguity-sky` (`night_sky`,
//! `bright_stars`), `simbiguity-colour` (`Spectrum`), and `simbiguity-render`
//! (`GrassLayer`, HDR dual-filter bloom, mesopic `Post::vision`).
#![deny(missing_docs)]

mod camera;
pub mod foliage;
pub mod geometry;
pub mod glow;
pub mod presets;
mod readouts;
pub mod scene;
mod scene_build;
pub mod sky;
mod status;
pub mod terrain;

#[cfg(test)]
mod tests;

use simbiguity_rhythms::RhythmsError;
use std::boxed::Box;

pub use presets::{
    PresetConfig, PresetKind, FIELD_SIZE, FULL_MOON_JD, NEW_MOON_JD, QUARTER_MOON_JD,
};
pub use scene::{MeadowControls, MeadowScene};
pub use status::ABI_VERSION;

#[inline(never)]
fn ptr_ref<'a>(handle: usize) -> Option<&'a MeadowScene> {
    if handle == 0 {
        status::set_error("null fireflies scene handle");
        return None;
    }
    // SAFETY: Handles are created exclusively by `fireflies_new` via
    // `Box::into_raw` and freed once by `fireflies_free`.
    Some(unsafe { &*(handle as *const MeadowScene) })
}

#[inline(never)]
fn ptr_mut<'a>(handle: usize) -> Option<&'a mut MeadowScene> {
    if handle == 0 {
        status::set_error("null fireflies scene handle");
        return None;
    }
    // SAFETY: Handles are created exclusively by `fireflies_new` via
    // `Box::into_raw` and freed once by `fireflies_free`.
    Some(unsafe { &mut *(handle as *mut MeadowScene) })
}

#[inline(never)]
fn mesh_ref<'a>(handle: usize, id: u32) -> Option<&'a simbiguity_render::Mesh> {
    ptr_ref(handle).and_then(|v| v.scene.meshes.get(id as usize))
}

#[inline(never)]
fn tex_ref<'a>(handle: usize, id: u32) -> Option<&'a simbiguity_render::Texture> {
    ptr_ref(handle).and_then(|v| v.scene.textures.get(id as usize))
}

#[inline(never)]
fn error_message(err: RhythmsError) -> &'static str {
    match err {
        RhythmsError::EmptyNetwork => "empty firefly swarm",
        RhythmsError::NonPositiveStep(_) => "non-positive time step",
        RhythmsError::InvalidParameter { .. } => "invalid fireflies parameter",
        _ => "fireflies simulation error",
    }
}
/// Returns the browser ABI version spoken by this bridge (`1`).
#[no_mangle]
pub extern "C" fn fireflies_abi_version() -> u32 {
    ABI_VERSION
}

/// Pointer to the last UTF-8 error message.
#[no_mangle]
pub extern "C" fn fireflies_last_error_ptr() -> *const u8 {
    status::last_error_ptr()
}

/// Byte length of the last UTF-8 error message.
#[no_mangle]
pub extern "C" fn fireflies_last_error_len() -> usize {
    status::last_error_len()
}

/// Allocates a 3D firefly meadow scene for `preset` (`0 = dusk`, `1 = waves`,
/// `2 = torch`, `3 = wall`) and `seed` (`0` = preset default) and returns its
/// opaque handle (or `0` on error).
#[no_mangle]
pub extern "C" fn fireflies_new(preset: u32, seed: u64) -> usize {
    status::clear_error();
    let Some(kind) = PresetKind::from_code(preset) else {
        status::set_error("unknown fireflies preset code");
        return 0;
    };
    match MeadowScene::new(kind, seed) {
        Ok(view) => Box::into_raw(Box::new(view)) as usize,
        Err(e) => {
            status::set_error(error_message(e));
            0
        }
    }
}

/// Releases a scene allocated by [`fireflies_new`].
#[no_mangle]
pub extern "C" fn fireflies_free(handle: usize) {
    if handle != 0 {
        // SAFETY: Reclaims the allocation created by `fireflies_new`.
        let _ = unsafe { Box::from_raw(handle as *mut MeadowScene) };
    }
}

/// Advances the firefly swarm by `seconds` simulated seconds using 1/120 s substeps.
#[no_mangle]
pub extern "C" fn fireflies_advance(handle: usize, seconds: f64) -> i32 {
    status::clear_error();
    let Some(view) = ptr_mut(handle) else {
        return -1;
    };
    match view.advance(seconds) {
        Ok(()) => 0,
        Err(e) => {
            status::set_error(error_message(e));
            -1
        }
    }
}

/// Updates coupling `epsilon`, visibility `radius`, Ermentrout `adapt`,
/// periodic amber torch (`torch_on`, `torch_period`), and dry-stone wall (`wall_on`).
#[no_mangle]
pub extern "C" fn fireflies_set_controls(
    handle: usize,
    epsilon: f64,
    radius: f64,
    adapt: f64,
    torch_on: i32,
    torch_period: f64,
    wall_on: i32,
) -> i32 {
    status::clear_error();
    let Some(view) = ptr_mut(handle) else {
        return -1;
    };
    let controls = MeadowControls {
        epsilon,
        visibility_radius: radius,
        adaptation_rate: adapt,
        torch_enabled: torch_on != 0,
        torch_period,
        occluder_enabled: wall_on != 0,
    };
    match view.set_controls(controls) {
        Ok(()) => 0,
        Err(e) => {
            status::set_error(error_message(e));
            -1
        }
    }
}

/// Fires an immediate manual amber torch pulse across the meadow.
#[no_mangle]
pub extern "C" fn fireflies_torch_pulse(handle: usize, strength: f64) -> i32 {
    status::clear_error();
    let Some(view) = ptr_mut(handle) else {
        return -1;
    };
    match view.torch_pulse(strength) {
        Ok(()) => 0,
        Err(e) => {
            status::set_error(error_message(e));
            -1
        }
    }
}

/// Casts a camera ray through pixel `(px, py)` in a `width × height` canvas,
/// placing and pulsing the amber torch on the meadow ground. Returns `1` on hit,
/// `0` on miss, or `-1` on invalid handle.
#[no_mangle]
pub extern "C" fn fireflies_pick_torch(
    handle: usize,
    px: f64,
    py: f64,
    width: u32,
    height: u32,
) -> i32 {
    status::clear_error();
    let Some(view) = ptr_mut(handle) else {
        return -1;
    };
    i32::from(view.pick_torch_at(px, py, width, height))
}

/// Orbits the hillside camera (or turns the eye-level view) by `(d_yaw, d_pitch)` radians.
#[no_mangle]
pub extern "C" fn fireflies_orbit(handle: usize, d_yaw: f64, d_pitch: f64) -> i32 {
    status::clear_error();
    let Some(view) = ptr_mut(handle) else {
        return -1;
    };
    view.orbit(d_yaw, d_pitch);
    0
}

/// Zooms the camera by multiplying orbit distance by `factor`.
#[no_mangle]
pub extern "C" fn fireflies_zoom(handle: usize, factor: f64) -> i32 {
    status::clear_error();
    let Some(view) = ptr_mut(handle) else {
        return -1;
    };
    view.zoom(factor);
    0
}

/// Switches between eye-level view (`enabled != 0`) and hillside orbit view (`0`).
#[no_mangle]
pub extern "C" fn fireflies_set_eye_level(handle: usize, enabled: i32) -> i32 {
    status::clear_error();
    let Some(view) = ptr_mut(handle) else {
        return -1;
    };
    view.set_eye_level(enabled != 0);
    0
}

/// Updates the night-sky Julian day (moon phase, altitude, and star dome).
#[no_mangle]
pub extern "C" fn fireflies_set_night(handle: usize, jd: f64) -> i32 {
    status::clear_error();
    let Some(view) = ptr_mut(handle) else {
        return -1;
    };
    match view.set_night(jd) {
        Ok(()) => 0,
        Err(e) => {
            status::set_error(error_message(e));
            -1
        }
    }
}

/// Returns the dynamic mesh version counter.
#[no_mangle]
pub extern "C" fn fireflies_mesh_version(handle: usize) -> u32 {
    ptr_ref(handle).map_or(0, |v| v.mesh_version())
}

/// Number of meshes in the scene.
#[no_mangle]
pub extern "C" fn fireflies_mesh_count(handle: usize) -> i32 {
    let Some(view) = ptr_ref(handle) else {
        return -1;
    };
    view.scene.meshes.len() as i32
}

/// Pointer to mesh `id`'s interleaved position+normal `f32` buffer.
#[no_mangle]
pub extern "C" fn fireflies_mesh_vertices_ptr(handle: usize, id: u32) -> *const f32 {
    mesh_ref(handle, id).map_or(core::ptr::null(), |m| m.vertices.as_ptr())
}

/// Length in `f32`s of mesh `id`'s vertex buffer.
#[no_mangle]
pub extern "C" fn fireflies_mesh_vertices_len(handle: usize, id: u32) -> usize {
    mesh_ref(handle, id).map_or(0, |m| m.vertices.len())
}

/// Pointer to mesh `id`'s `u32` triangle indices.
#[no_mangle]
pub extern "C" fn fireflies_mesh_indices_ptr(handle: usize, id: u32) -> *const u32 {
    mesh_ref(handle, id).map_or(core::ptr::null(), |m| m.indices.as_ptr())
}

/// Length in `u32`s of mesh `id`'s index buffer.
#[no_mangle]
pub extern "C" fn fireflies_mesh_indices_len(handle: usize, id: u32) -> usize {
    mesh_ref(handle, id).map_or(0, |m| m.indices.len())
}

/// Pointer to mesh `id`'s surface UV+tangent `f32` buffer.
#[no_mangle]
pub extern "C" fn fireflies_mesh_surface_ptr(handle: usize, id: u32) -> *const f32 {
    mesh_ref(handle, id).map_or(core::ptr::null(), |m| m.surface.as_ptr())
}

/// Length in `f32`s of mesh `id`'s surface buffer.
#[no_mangle]
pub extern "C" fn fireflies_mesh_surface_len(handle: usize, id: u32) -> usize {
    mesh_ref(handle, id).map_or(0, |m| m.surface.len())
}

/// Number of textures in the scene.
#[no_mangle]
pub extern "C" fn fireflies_texture_count(handle: usize) -> i32 {
    let Some(view) = ptr_ref(handle) else {
        return -1;
    };
    view.scene.textures.len() as i32
}

/// Width of texture `id` in pixels.
#[no_mangle]
pub extern "C" fn fireflies_texture_width(handle: usize, id: u32) -> u32 {
    tex_ref(handle, id).map_or(0, |t| t.width)
}

/// Height of texture `id` in pixels.
#[no_mangle]
pub extern "C" fn fireflies_texture_height(handle: usize, id: u32) -> u32 {
    tex_ref(handle, id).map_or(0, |t| t.height)
}

/// Returns `1` if texture `id` is sRGB, `0` if linear, or `-1` on error.
#[no_mangle]
pub extern "C" fn fireflies_texture_srgb(handle: usize, id: u32) -> i32 {
    tex_ref(handle, id).map_or(-1, |t| i32::from(t.srgb))
}

/// Pointer to texture `id`'s RGBA8 pixel bytes.
#[no_mangle]
pub extern "C" fn fireflies_texture_pixels_ptr(handle: usize, id: u32) -> *const u8 {
    tex_ref(handle, id).map_or(core::ptr::null(), |t| t.pixels.as_ptr())
}

/// Byte length of texture `id`'s RGBA8 pixel buffer.
#[no_mangle]
pub extern "C" fn fireflies_texture_pixels_len(handle: usize, id: u32) -> usize {
    tex_ref(handle, id).map_or(0, |t| t.pixels.len())
}

/// Encodes a 3D frame for a canvas of `width × height` pixels and returns the
/// command-buffer length in `u32` words (or `-1` on error).
#[no_mangle]
pub extern "C" fn fireflies_encode(handle: usize, width: u32, height: u32) -> i32 {
    status::clear_error();
    let Some(view) = ptr_mut(handle) else {
        return -1;
    };
    view.encode(width, height) as i32
}

/// Pointer to the encoded `u32` draw-command buffer.
#[no_mangle]
pub extern "C" fn fireflies_commands_ptr(handle: usize) -> *const u32 {
    ptr_ref(handle).map_or(core::ptr::null(), |v| v.commands_ptr())
}

/// Length in `u32` words of the last encoded draw-command buffer.
#[no_mangle]
pub extern "C" fn fireflies_commands_len(handle: usize) -> usize {
    ptr_ref(handle).map_or(0, |v| v.commands_len())
}

/// Current global Kuramoto order parameter `r ∈ [0, 1]`.
#[no_mangle]
pub extern "C" fn fireflies_order_r(handle: usize) -> f64 {
    ptr_ref(handle).map_or(0.0, |v| v.order_r())
}

/// Current swarm mean flash frequency, Hz.
#[no_mangle]
pub extern "C" fn fireflies_mean_frequency_hz(handle: usize) -> f64 {
    ptr_ref(handle).map_or(0.0, |v| v.mean_frequency_hz())
}

/// Current Krisciunas–Schaefer horizontal moonlight + airglow illuminance, lux.
#[no_mangle]
pub extern "C" fn fireflies_moon_lux(handle: usize) -> f64 {
    ptr_ref(handle).map_or(0.0, |v| v.moon_lux())
}

/// Refreshes and returns the UTF-8 byte length of the JSON readout payload.
#[no_mangle]
pub extern "C" fn fireflies_readouts(handle: usize) -> i32 {
    status::clear_error();
    let Some(view) = ptr_mut(handle) else {
        return -1;
    };
    view.refresh_readouts() as i32
}

/// Pointer to the UTF-8 JSON readout payload.
#[no_mangle]
pub extern "C" fn fireflies_text_ptr(handle: usize) -> *const u8 {
    ptr_ref(handle).map_or(core::ptr::null(), |v| v.text_ptr())
}

/// Deterministic 64-bit FNV-1a fingerprint of the firefly meadow state.
#[no_mangle]
pub extern "C" fn fireflies_fingerprint(handle: usize) -> u64 {
    ptr_ref(handle).map_or(0, |v| v.fingerprint())
}
