//! Handle-based C-ABI exports (`locomotion_paddock_*`) driving the 3D paddock
//! scene from the browser WebGL2 executor (`site/js/gaits-bridge.js`).

use std::boxed::Box;

use crate::paddock::PaddockView;
use crate::{decode_gait_override, decode_species, set_error, set_error_msg};

fn ptr_ref<'a>(handle: usize) -> Option<&'a PaddockView> {
    if handle == 0 {
        set_error_msg("null paddock scene handle");
        return None;
    }
    // SAFETY: Handles are created exclusively by `locomotion_paddock_new` via
    // `Box::into_raw` and freed once by `locomotion_paddock_free`.
    Some(unsafe { &*(handle as *const PaddockView) })
}

fn ptr_mut<'a>(handle: usize) -> Option<&'a mut PaddockView> {
    if handle == 0 {
        set_error_msg("null paddock scene handle");
        return None;
    }
    // SAFETY: Handles are created exclusively by `locomotion_paddock_new` via
    // `Box::into_raw` and freed once by `locomotion_paddock_free`.
    Some(unsafe { &mut *(handle as *mut PaddockView) })
}

/// Allocates a new 3D paddock view for `species` (`0` = human, `1` = dog,
/// `2` = horse, `3` = cat), `terrain_kind` (`0` = flat, `1` = bumpy), and `seed`,
/// returning an opaque handle (or `0` on error).
#[no_mangle]
pub extern "C" fn locomotion_paddock_new(species: u32, terrain_kind: u32, seed: u64) -> usize {
    let Some(sp) = decode_species(species) else {
        set_error_msg("unknown species code");
        return 0;
    };
    match PaddockView::new(sp, terrain_kind, seed) {
        Ok(view) => Box::into_raw(Box::new(view)) as usize,
        Err(e) => {
            set_error(e);
            0
        }
    }
}

/// Releases a paddock view allocated by [`locomotion_paddock_new`].
#[no_mangle]
pub extern "C" fn locomotion_paddock_free(handle: usize) {
    if handle != 0 {
        // SAFETY: Reclaims the allocation created by `locomotion_paddock_new`.
        let _ = unsafe { Box::from_raw(handle as *mut PaddockView) };
    }
}

/// Advances the paddock animal, dust puffs, grass breeze, and chase camera by `seconds`.
#[no_mangle]
pub extern "C" fn locomotion_paddock_advance(handle: usize, seconds: f64) -> i32 {
    let Some(view) = ptr_mut(handle) else {
        return -1;
    };
    if !seconds.is_finite() || seconds < 0.0 {
        return set_error_msg("advance seconds must be finite and non-negative");
    }
    view.advance(seconds);
    0
}

/// Updates the animal's target speed in m/s.
#[no_mangle]
pub extern "C" fn locomotion_paddock_set_speed(handle: usize, speed_m_s: f64) -> i32 {
    let Some(view) = ptr_mut(handle) else {
        return -1;
    };
    match view.set_speed(speed_m_s) {
        Ok(()) => 0,
        Err(e) => set_error(e),
    }
}

/// Sets or clears a gait override (`-1` = auto Froude switching, `0..=5` = explicit gait).
#[no_mangle]
pub extern "C" fn locomotion_paddock_set_gait_override(handle: usize, gait_code: i32) -> i32 {
    let Some(view) = ptr_mut(handle) else {
        return -1;
    };
    let gait = match decode_gait_override(gait_code) {
        Ok(g) => g,
        Err(msg) => return set_error_msg(msg),
    };
    match view.set_gait_override(gait) {
        Ok(()) => 0,
        Err(e) => set_error(e),
    }
}

/// Switches terrain kind (`0` = flat, `1` = bumpy hills).
#[no_mangle]
pub extern "C" fn locomotion_paddock_set_terrain(handle: usize, terrain_kind: u32) -> i32 {
    let Some(view) = ptr_mut(handle) else {
        return -1;
    };
    view.set_terrain(terrain_kind);
    0
}

/// Orbits the paddock camera around its tracked target by `(d_yaw, d_pitch)` radians.
#[no_mangle]
pub extern "C" fn locomotion_paddock_orbit(handle: usize, d_yaw: f64, d_pitch: f64) -> i32 {
    let Some(view) = ptr_mut(handle) else {
        return -1;
    };
    view.orbit(d_yaw, d_pitch);
    0
}

/// Zooms the paddock camera by multiplying distance by `factor`.
#[no_mangle]
pub extern "C" fn locomotion_paddock_zoom(handle: usize, factor: f64) -> i32 {
    let Some(view) = ptr_mut(handle) else {
        return -1;
    };
    view.zoom(factor);
    0
}

/// Enables (`!= 0`) or disables (`0`) the critically damped chase camera follower.
#[no_mangle]
pub extern "C" fn locomotion_paddock_set_follow(handle: usize, on: u32) -> i32 {
    let Some(view) = ptr_mut(handle) else {
        return -1;
    };
    view.set_follow(on != 0);
    0
}

/// Selects a camera angle preset (`0` = side 3/4, `1` = low hoof-level, `2` = rear chase).
#[no_mangle]
pub extern "C" fn locomotion_paddock_set_camera_preset(handle: usize, preset: u32) -> i32 {
    let Some(view) = ptr_mut(handle) else {
        return -1;
    };
    view.set_camera_preset(preset);
    0
}

/// Returns the dynamic terrain mesh version counter.
#[no_mangle]
pub extern "C" fn locomotion_paddock_mesh_version(handle: usize) -> u32 {
    ptr_ref(handle).map_or(0, |v| v.mesh_version())
}

/// Number of meshes in the paddock scene.
#[no_mangle]
pub extern "C" fn locomotion_paddock_mesh_count(handle: usize) -> i32 {
    let Some(view) = ptr_ref(handle) else {
        return -1;
    };
    view.scene.meshes.len() as i32
}

/// Pointer to mesh `id`'s interleaved position+normal `f32` buffer.
#[no_mangle]
pub extern "C" fn locomotion_paddock_mesh_vertices_ptr(handle: usize, id: u32) -> *const f32 {
    ptr_ref(handle)
        .and_then(|v| v.scene.meshes.get(id as usize))
        .map_or(core::ptr::null(), |m| m.vertices.as_ptr())
}

/// Length in `f32`s of mesh `id`'s vertex buffer.
#[no_mangle]
pub extern "C" fn locomotion_paddock_mesh_vertices_len(handle: usize, id: u32) -> usize {
    ptr_ref(handle)
        .and_then(|v| v.scene.meshes.get(id as usize))
        .map_or(0, |m| m.vertices.len())
}

/// Pointer to mesh `id`'s `u32` triangle indices.
#[no_mangle]
pub extern "C" fn locomotion_paddock_mesh_indices_ptr(handle: usize, id: u32) -> *const u32 {
    ptr_ref(handle)
        .and_then(|v| v.scene.meshes.get(id as usize))
        .map_or(core::ptr::null(), |m| m.indices.as_ptr())
}

/// Length in `u32`s of mesh `id`'s index buffer.
#[no_mangle]
pub extern "C" fn locomotion_paddock_mesh_indices_len(handle: usize, id: u32) -> usize {
    ptr_ref(handle)
        .and_then(|v| v.scene.meshes.get(id as usize))
        .map_or(0, |m| m.indices.len())
}

/// Pointer to mesh `id`'s surface UV+tangent `f32` buffer.
#[no_mangle]
pub extern "C" fn locomotion_paddock_mesh_surface_ptr(handle: usize, id: u32) -> *const f32 {
    ptr_ref(handle)
        .and_then(|v| v.scene.meshes.get(id as usize))
        .map_or(core::ptr::null(), |m| m.surface.as_ptr())
}

/// Length in `f32`s of mesh `id`'s surface buffer.
#[no_mangle]
pub extern "C" fn locomotion_paddock_mesh_surface_len(handle: usize, id: u32) -> usize {
    ptr_ref(handle)
        .and_then(|v| v.scene.meshes.get(id as usize))
        .map_or(0, |m| m.surface.len())
}

/// Pointer to mesh `id`'s packed GPU skinning buffer (`8` floats per vertex: 4 joints + 4 weights).
#[no_mangle]
pub extern "C" fn locomotion_paddock_mesh_skin_ptr(handle: usize, id: u32) -> *const f32 {
    ptr_ref(handle)
        .map(|v| v.scene.mesh_skin_weights(simbiguity_render::MeshId(id)))
        .filter(|s| !s.is_empty())
        .map_or(core::ptr::null(), <[f32]>::as_ptr)
}

/// Length in `f32`s of mesh `id`'s GPU skinning buffer (`0` for unskinned meshes).
#[no_mangle]
pub extern "C" fn locomotion_paddock_mesh_skin_len(handle: usize, id: u32) -> usize {
    ptr_ref(handle).map_or(0, |v| {
        v.scene
            .mesh_skin_weights(simbiguity_render::MeshId(id))
            .len()
    })
}

/// Number of textures in the paddock scene.
#[no_mangle]
pub extern "C" fn locomotion_paddock_texture_count(handle: usize) -> i32 {
    let Some(view) = ptr_ref(handle) else {
        return -1;
    };
    view.scene.textures.len() as i32
}

/// Width of texture `id` in pixels.
#[no_mangle]
pub extern "C" fn locomotion_paddock_texture_width(handle: usize, id: u32) -> u32 {
    ptr_ref(handle)
        .and_then(|v| v.scene.textures.get(id as usize))
        .map_or(0, |t| t.width)
}

/// Height of texture `id` in pixels.
#[no_mangle]
pub extern "C" fn locomotion_paddock_texture_height(handle: usize, id: u32) -> u32 {
    ptr_ref(handle)
        .and_then(|v| v.scene.textures.get(id as usize))
        .map_or(0, |t| t.height)
}

/// Returns `1` if texture `id` is sRGB, `0` if linear, or `-1` on error.
#[no_mangle]
pub extern "C" fn locomotion_paddock_texture_srgb(handle: usize, id: u32) -> i32 {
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
pub extern "C" fn locomotion_paddock_texture_pixels_ptr(handle: usize, id: u32) -> *const u8 {
    ptr_ref(handle)
        .and_then(|v| v.scene.textures.get(id as usize))
        .map_or(core::ptr::null(), |t| t.pixels.as_ptr())
}

/// Byte length of texture `id`'s RGBA8 pixel buffer.
#[no_mangle]
pub extern "C" fn locomotion_paddock_texture_pixels_len(handle: usize, id: u32) -> usize {
    ptr_ref(handle)
        .and_then(|v| v.scene.textures.get(id as usize))
        .map_or(0, |t| t.pixels.len())
}

/// Encodes one 3D paddock frame for a canvas of `width × height` pixels and returns
/// the command-buffer length in `u32` words (or `-1` on error).
#[no_mangle]
pub extern "C" fn locomotion_paddock_encode(handle: usize, width: u32, height: u32) -> i32 {
    let Some(view) = ptr_mut(handle) else {
        return -1;
    };
    view.encode(width, height) as i32
}

/// Pointer to the encoded `u32` draw-command buffer.
#[no_mangle]
pub extern "C" fn locomotion_paddock_commands_ptr(handle: usize) -> *const u32 {
    ptr_ref(handle).map_or(core::ptr::null(), |v| v.commands_ptr())
}

/// Length in `u32` words of the last encoded draw-command buffer.
#[no_mangle]
pub extern "C" fn locomotion_paddock_commands_len(handle: usize) -> usize {
    ptr_ref(handle).map_or(0, |v| v.commands_len())
}

/// Refreshes and returns the UTF-8 byte length of the JSON readout payload.
#[no_mangle]
pub extern "C" fn locomotion_paddock_readouts(handle: usize) -> i32 {
    let Some(view) = ptr_mut(handle) else {
        return -1;
    };
    view.refresh_readouts() as i32
}

/// Pointer to the UTF-8 JSON readout payload.
#[no_mangle]
pub extern "C" fn locomotion_paddock_text_ptr(handle: usize) -> *const u8 {
    ptr_ref(handle).map_or(core::ptr::null(), |v| v.text_ptr())
}

/// Deterministic 64-bit FNV-1a fingerprint of the paddock simulation state.
#[no_mangle]
pub extern "C" fn locomotion_paddock_fingerprint(handle: usize) -> u64 {
    ptr_ref(handle).map_or(0, |v| v.fingerprint())
}
