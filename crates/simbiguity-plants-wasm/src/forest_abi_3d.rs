//! 3D WebGL2 scene, camera, season, picking, mesh/texture upload, and
//! simulation fingerprint `extern "C"` WASM exports for forest stands
//! (`plants_forest_*`).

use crate::forest_abi::{with_forest, with_forest_u32};
use crate::status::{fail_plant_error, fail_static, ERR_HANDLE, ERR_PARAM, OK};

/// Encodes a 3D forest stand frame for a `width × height` viewport and returns
/// the command-buffer length in `u32` words (or negative on error).
#[no_mangle]
pub extern "C" fn plants_forest_encode(h: u32, width: u32, height: u32) -> i32 {
    with_forest(h, ERR_HANDLE, |v| v.encode_3d(width, height) as i32)
}

/// Pointer to the encoded 3D `u32` draw-command buffer for forest `h`.
#[no_mangle]
pub extern "C" fn plants_forest_commands_ptr(h: u32) -> *const u32 {
    with_forest(h, core::ptr::null(), |v| {
        v.scene_3d()
            .map_or(core::ptr::null(), |sc| sc.commands_ptr())
    })
}

/// Length in `u32` words of the last encoded 3D draw-command buffer for forest `h`.
#[no_mangle]
pub extern "C" fn plants_forest_commands_len(h: u32) -> u32 {
    with_forest_u32(h, |v| v.scene_3d().map_or(0, |sc| sc.commands_len() as u32))
}

/// Orbits the 3D forest camera by `(d_yaw, d_pitch)` radians.
#[no_mangle]
pub extern "C" fn plants_forest_orbit(h: u32, d_yaw: f64, d_pitch: f64) -> i32 {
    if !(d_yaw.is_finite() && d_pitch.is_finite()) {
        return fail_static(ERR_PARAM, "orbit delta must be finite");
    }
    with_forest(h, ERR_HANDLE, |v| {
        v.orbit_3d(d_yaw, d_pitch);
        OK
    })
}

/// Zooms the 3D forest camera distance by `factor`.
#[no_mangle]
pub extern "C" fn plants_forest_zoom(h: u32, factor: f64) -> i32 {
    if !(factor.is_finite() && factor > 0.0) {
        return fail_static(ERR_PARAM, "zoom factor must be positive and finite");
    }
    with_forest(h, ERR_HANDLE, |v| {
        v.zoom_3d(factor);
        OK
    })
}

/// Sets the 3D forest orbit camera pose directly (yaw, pitch, distance, target height).
#[no_mangle]
pub extern "C" fn plants_forest_set_camera(
    h: u32,
    yaw: f64,
    pitch: f64,
    distance: f64,
    target_y: f64,
) -> i32 {
    if !(yaw.is_finite() && pitch.is_finite() && distance.is_finite() && target_y.is_finite()) {
        return fail_static(ERR_PARAM, "camera pose must be finite");
    }
    with_forest(h, ERR_HANDLE, |v| {
        v.set_camera_3d(yaw, pitch, distance, target_y);
        OK
    })
}

/// Sets the view-only seasonal day of year (`1..=366`) and air temperature (°C)
/// for PROSPECT leaf optics and winter bare branches. Never alters the gap simulation.
#[no_mangle]
pub extern "C" fn plants_forest_set_season(h: u32, day_of_year: f64, temp_c: f64) -> i32 {
    with_forest(h, ERR_HANDLE, |v| {
        match v.set_season_3d(day_of_year, temp_c) {
            Ok(()) => OK,
            Err(e) => fail_plant_error(e),
        }
    })
}

/// Sets the view-only sun hour UTC (`5..=21`) for sky lighting and canopy shafts.
#[no_mangle]
pub extern "C" fn plants_forest_set_sun_hour(h: u32, hour_utc: f64) -> i32 {
    with_forest(h, ERR_HANDLE, |v| match v.set_sun_hour_3d(hour_utc) {
        Ok(()) => OK,
        Err(e) => fail_plant_error(e),
    })
}

/// Enables (`enabled != 0`) or disables rolling hillside topography on forest `h`.
#[no_mangle]
pub extern "C" fn plants_forest_set_hillside(h: u32, enabled: u32) -> i32 {
    with_forest(h, ERR_HANDLE, |v| {
        v.set_hillside_3d(enabled != 0);
        OK
    })
}

/// Serialises progressive CC0 `.sbtex` texture bindings for forest `h` into
/// [`crate::forest_abi::plants_forest_text_ptr`] and returns its UTF-8 byte length.
#[no_mangle]
pub extern "C" fn plants_forest_texture_bindings(h: u32) -> i32 {
    with_forest(h, ERR_HANDLE, |v| v.write_texture_bindings_3d() as i32)
}

/// Ray-picks the 3D forest floor through normalised device coordinates
/// `(ndc_x, ndc_y)`. Returns `1` on hit (read `plants_forest_pick_x` /
/// `plants_forest_pick_z`), `0` on miss, or negative on error.
#[no_mangle]
pub extern "C" fn plants_forest_pick(h: u32, ndc_x: f64, ndc_y: f64) -> i32 {
    if !(ndc_x.is_finite() && ndc_y.is_finite()) {
        return fail_static(ERR_PARAM, "pick coordinates must be finite");
    }
    with_forest(h, ERR_HANDLE, |v| i32::from(v.pick_ground_3d(ndc_x, ndc_y)))
}

/// World X coordinate (metres) of the last successful [`plants_forest_pick`].
#[no_mangle]
pub extern "C" fn plants_forest_pick_x(h: u32) -> f64 {
    with_forest(h, 0.0, |v| v.last_pick_x())
}

/// World Z coordinate (metres) of the last successful [`plants_forest_pick`].
#[no_mangle]
pub extern "C" fn plants_forest_pick_z(h: u32) -> f64 {
    with_forest(h, 0.0, |v| v.last_pick_z())
}

/// 3D mesh upload version counter for forest `h`.
#[no_mangle]
pub extern "C" fn plants_forest_mesh_version(h: u32) -> u32 {
    with_forest(h, 0, |v| v.ensure_scene_3d().mesh_version())
}

/// Number of 3D meshes registered in forest `h`.
#[no_mangle]
pub extern "C" fn plants_forest_mesh_count(h: u32) -> i32 {
    with_forest(h, ERR_HANDLE, |v| {
        v.ensure_scene_3d().scene.meshes.len() as i32
    })
}

/// Pointer to mesh `id`'s interleaved position+normal `f32` vertex buffer.
#[no_mangle]
pub extern "C" fn plants_forest_mesh_vertices_ptr(h: u32, id: u32) -> *const f32 {
    with_forest(h, core::ptr::null(), |v| {
        v.ensure_scene_3d()
            .scene
            .meshes
            .get(id as usize)
            .map_or(core::ptr::null(), |m| m.vertices.as_ptr())
    })
}

/// Length in `f32`s of mesh `id`'s vertex buffer.
#[no_mangle]
pub extern "C" fn plants_forest_mesh_vertices_len(h: u32, id: u32) -> u32 {
    with_forest(h, 0, |v| {
        v.ensure_scene_3d()
            .scene
            .meshes
            .get(id as usize)
            .map_or(0, |m| m.vertices.len() as u32)
    })
}

/// Pointer to mesh `id`'s `u32` triangle indices.
#[no_mangle]
pub extern "C" fn plants_forest_mesh_indices_ptr(h: u32, id: u32) -> *const u32 {
    with_forest(h, core::ptr::null(), |v| {
        v.ensure_scene_3d()
            .scene
            .meshes
            .get(id as usize)
            .map_or(core::ptr::null(), |m| m.indices.as_ptr())
    })
}

/// Length in `u32`s of mesh `id`'s index buffer.
#[no_mangle]
pub extern "C" fn plants_forest_mesh_indices_len(h: u32, id: u32) -> u32 {
    with_forest(h, 0, |v| {
        v.ensure_scene_3d()
            .scene
            .meshes
            .get(id as usize)
            .map_or(0, |m| m.indices.len() as u32)
    })
}

/// Pointer to mesh `id`'s interleaved UV+tangent `f32` surface buffer.
#[no_mangle]
pub extern "C" fn plants_forest_mesh_surface_ptr(h: u32, id: u32) -> *const f32 {
    with_forest(h, core::ptr::null(), |v| {
        v.ensure_scene_3d()
            .scene
            .meshes
            .get(id as usize)
            .map_or(core::ptr::null(), |m| m.surface.as_ptr())
    })
}

/// Length in `f32`s of mesh `id`'s surface buffer.
#[no_mangle]
pub extern "C" fn plants_forest_mesh_surface_len(h: u32, id: u32) -> u32 {
    with_forest(h, 0, |v| {
        v.ensure_scene_3d()
            .scene
            .meshes
            .get(id as usize)
            .map_or(0, |m| m.surface.len() as u32)
    })
}

/// 3D texture upload version counter for forest `h`.
#[no_mangle]
pub extern "C" fn plants_forest_texture_version(h: u32) -> u32 {
    with_forest(h, 0, |v| v.ensure_scene_3d().texture_version())
}

/// Number of 3D textures registered in forest `h`.
#[no_mangle]
pub extern "C" fn plants_forest_texture_count(h: u32) -> i32 {
    with_forest(h, ERR_HANDLE, |v| {
        v.ensure_scene_3d().scene.textures.len() as i32
    })
}

/// Width of 3D texture `id` in pixels.
#[no_mangle]
pub extern "C" fn plants_forest_texture_width(h: u32, id: u32) -> u32 {
    with_forest(h, 0, |v| {
        v.ensure_scene_3d()
            .scene
            .textures
            .get(id as usize)
            .map_or(0, |t| t.width)
    })
}

/// Height of 3D texture `id` in pixels.
#[no_mangle]
pub extern "C" fn plants_forest_texture_height(h: u32, id: u32) -> u32 {
    with_forest(h, 0, |v| {
        v.ensure_scene_3d()
            .scene
            .textures
            .get(id as usize)
            .map_or(0, |t| t.height)
    })
}

/// Returns `1` if texture `id` is sRGB, `0` if linear, or negative on error.
#[no_mangle]
pub extern "C" fn plants_forest_texture_srgb(h: u32, id: u32) -> i32 {
    with_forest(h, ERR_HANDLE, |v| {
        v.ensure_scene_3d()
            .scene
            .textures
            .get(id as usize)
            .map_or(ERR_PARAM, |t| i32::from(t.srgb))
    })
}

/// Pointer to texture `id`'s RGBA8 pixel buffer.
#[no_mangle]
pub extern "C" fn plants_forest_texture_pixels_ptr(h: u32, id: u32) -> *const u8 {
    with_forest(h, core::ptr::null(), |v| {
        v.ensure_scene_3d()
            .scene
            .textures
            .get(id as usize)
            .map_or(core::ptr::null(), |t| t.pixels.as_ptr())
    })
}

/// Byte length of texture `id`'s RGBA8 pixel buffer.
#[no_mangle]
pub extern "C" fn plants_forest_texture_pixels_len(h: u32, id: u32) -> u32 {
    with_forest(h, 0, |v| {
        v.ensure_scene_3d()
            .scene
            .textures
            .get(id as usize)
            .map_or(0, |t| t.pixels.len() as u32)
    })
}

/// Deterministic 64-bit FNV-1a fingerprint of forest `h`'s simulation state.
#[no_mangle]
pub extern "C" fn plants_forest_fingerprint(h: u32) -> u64 {
    with_forest(h, 0, |v| v.fingerprint())
}
