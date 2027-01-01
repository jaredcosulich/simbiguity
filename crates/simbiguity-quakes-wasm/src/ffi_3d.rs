//! 3D camera, picking, frame encoding, mesh, texture, and building readout
//! C-ABI exports for `simbiguity-quakes-wasm`.

use simbiguity_math::Vec3;

use crate::state::{ActiveScene, BridgeState};
use crate::with_state;

fn ensure_view3d_synced(st: &mut BridgeState) {
    if st.view3d.is_none() {
        let scene_code = match st.scene.as_ref() {
            Some(ActiveScene::Block { .. }) => 0,
            Some(ActiveScene::Ofc { .. }) => 1,
            Some(ActiveScene::Triangulate { .. }) => 2,
            Some(ActiveScene::Waves { .. }) => 3,
            _ => 4,
        };
        st.ensure_view3d().configure_for_scene(scene_code);
        st.sync_buffers();
    }
}

/// Orbits the 3D camera by `(d_yaw, d_pitch)` radians.
#[no_mangle]
pub extern "C" fn quakes_orbit(d_yaw: f64, d_pitch: f64) -> i32 {
    with_state(|st| {
        st.last_error = "";
        if !d_yaw.is_finite() || !d_pitch.is_finite() {
            st.last_error = "non-finite orbit angles";
            return -1;
        }
        ensure_view3d_synced(st);
        st.ensure_view3d().camera.orbit(d_yaw, d_pitch);
        0
    })
}

/// Zooms the 3D camera by multiplying distance by `factor`.
#[no_mangle]
pub extern "C" fn quakes_zoom(factor: f64) -> i32 {
    with_state(|st| {
        st.last_error = "";
        if !factor.is_finite() || factor <= 0.0 {
            st.last_error = "zoom factor must be finite and positive";
            return -1;
        }
        ensure_view3d_synced(st);
        st.ensure_view3d().camera.zoom(factor);
        0
    })
}

/// Sets the 3D orbit camera target, angles, and distance explicitly.
#[no_mangle]
pub extern "C" fn quakes_set_camera(
    target_x: f64,
    target_y: f64,
    target_z: f64,
    yaw: f64,
    pitch: f64,
    distance: f64,
) -> i32 {
    with_state(|st| {
        st.last_error = "";
        if !target_x.is_finite()
            || !target_y.is_finite()
            || !target_z.is_finite()
            || !yaw.is_finite()
            || !pitch.is_finite()
            || !distance.is_finite()
            || distance <= 0.0
        {
            st.last_error = "invalid camera parameters";
            return -1;
        }
        ensure_view3d_synced(st);
        let v3 = st.ensure_view3d();
        v3.camera.target = Vec3::new(target_x, target_y, target_z);
        v3.camera.yaw = yaw;
        v3.camera.pitch = pitch;
        v3.camera.distance = distance;
        v3.camera.clamp();
        0
    })
}

/// Casts a pick ray through normalised device coordinates `(ndc_x, ndc_y)` onto
/// the 3D terrain surface. Returns `1` on hit (storing `(x_km, y_km)` for
/// [`quakes_pick_x`] and [`quakes_pick_y`]), `0` on miss, or `-1` on error.
#[no_mangle]
pub extern "C" fn quakes_pick(ndc_x: f64, ndc_y: f64) -> i32 {
    with_state(|st| {
        st.last_error = "";
        if !ndc_x.is_finite() || !ndc_y.is_finite() {
            st.last_error = "non-finite pick coordinates";
            return -1;
        }
        let hit = st.ensure_view3d().pick_surface_km(ndc_x, ndc_y);
        if let Some((x_km, y_km)) = hit {
            st.pick_result = [x_km, y_km];
            1
        } else {
            0
        }
    })
}

/// Last picked terrain X coordinate in km from [`quakes_pick`].
#[no_mangle]
pub extern "C" fn quakes_pick_x() -> f64 {
    with_state(|st| st.pick_result[0])
}

/// Last picked terrain Y coordinate in km from [`quakes_pick`].
#[no_mangle]
pub extern "C" fn quakes_pick_y() -> f64 {
    with_state(|st| st.pick_result[1])
}

/// Encodes a 3D frame for a canvas of `width × height` pixels and returns the
/// command-buffer length in `u32` words (or `-1` on error).
#[no_mangle]
pub extern "C" fn quakes_encode(width: u32, height: u32) -> i32 {
    with_state(|st| {
        st.last_error = "";
        ensure_view3d_synced(st);
        st.ensure_view3d().encode(width, height) as i32
    })
}

/// Pointer to the encoded `u32` 3D draw-command buffer.
#[no_mangle]
pub extern "C" fn quakes_commands_ptr() -> *const u32 {
    with_state(|st| {
        st.view3d
            .as_ref()
            .map_or(core::ptr::null(), |v| v.commands_ptr())
    })
}

/// Length in `u32` words of the encoded 3D draw-command buffer.
#[no_mangle]
pub extern "C" fn quakes_commands_len() -> usize {
    with_state(|st| st.view3d.as_ref().map_or(0, |v| v.commands_len()))
}

/// Current dynamic 3D mesh version counter.
#[no_mangle]
pub extern "C" fn quakes_mesh_version() -> u32 {
    with_state(|st| st.view3d.as_ref().map_or(0, |v| v.mesh_version()))
}

/// Per-mesh dynamic version counter for mesh `id` (`0` if out of range).
#[no_mangle]
pub extern "C" fn quakes_mesh_item_version(id: u32) -> u32 {
    with_state(|st| {
        st.view3d
            .as_ref()
            .map_or(0, |v| v.mesh_item_version(id as usize))
    })
}

/// Current dynamic 3D texture version counter.
#[no_mangle]
pub extern "C" fn quakes_texture_version() -> u32 {
    with_state(|st| st.view3d.as_ref().map_or(0, |v| v.texture_version()))
}

/// Per-texture dynamic version counter for texture `id` (`0` if out of range).
#[no_mangle]
pub extern "C" fn quakes_texture_item_version(id: u32) -> u32 {
    with_state(|st| {
        st.view3d
            .as_ref()
            .map_or(0, |v| v.texture_item_version(id as usize))
    })
}

/// Number of 3D meshes in the scene.
#[no_mangle]
pub extern "C" fn quakes_mesh_count() -> i32 {
    with_state(|st| {
        st.view3d
            .as_ref()
            .map_or(0, |v| v.scene.meshes.len() as i32)
    })
}

/// Pointer to mesh `id`'s interleaved position+normal `f32` vertex buffer.
#[no_mangle]
pub extern "C" fn quakes_mesh_vertices_ptr(id: u32) -> *const f32 {
    with_state(|st| {
        st.view3d
            .as_ref()
            .and_then(|v| v.scene.meshes.get(id as usize))
            .map_or(core::ptr::null(), |m| m.vertices.as_ptr())
    })
}

/// Length in `f32`s of mesh `id`'s vertex buffer.
#[no_mangle]
pub extern "C" fn quakes_mesh_vertices_len(id: u32) -> usize {
    with_state(|st| {
        st.view3d
            .as_ref()
            .and_then(|v| v.scene.meshes.get(id as usize))
            .map_or(0, |m| m.vertices.len())
    })
}

/// Pointer to mesh `id`'s `u32` triangle indices.
#[no_mangle]
pub extern "C" fn quakes_mesh_indices_ptr(id: u32) -> *const u32 {
    with_state(|st| {
        st.view3d
            .as_ref()
            .and_then(|v| v.scene.meshes.get(id as usize))
            .map_or(core::ptr::null(), |m| m.indices.as_ptr())
    })
}

/// Length in `u32`s of mesh `id`'s index buffer.
#[no_mangle]
pub extern "C" fn quakes_mesh_indices_len(id: u32) -> usize {
    with_state(|st| {
        st.view3d
            .as_ref()
            .and_then(|v| v.scene.meshes.get(id as usize))
            .map_or(0, |m| m.indices.len())
    })
}

/// Pointer to mesh `id`'s surface UV+tangent `f32` buffer.
#[no_mangle]
pub extern "C" fn quakes_mesh_surface_ptr(id: u32) -> *const f32 {
    with_state(|st| {
        st.view3d
            .as_ref()
            .and_then(|v| v.scene.meshes.get(id as usize))
            .map_or(core::ptr::null(), |m| m.surface.as_ptr())
    })
}

/// Length in `f32`s of mesh `id`'s surface buffer.
#[no_mangle]
pub extern "C" fn quakes_mesh_surface_len(id: u32) -> usize {
    with_state(|st| {
        st.view3d
            .as_ref()
            .and_then(|v| v.scene.meshes.get(id as usize))
            .map_or(0, |m| m.surface.len())
    })
}

/// Number of 3D textures in the scene.
#[no_mangle]
pub extern "C" fn quakes_texture_count() -> i32 {
    with_state(|st| {
        st.view3d
            .as_ref()
            .map_or(0, |v| v.scene.textures.len() as i32)
    })
}

/// Width of 3D texture `id` in pixels.
#[no_mangle]
pub extern "C" fn quakes_texture_width(id: u32) -> u32 {
    with_state(|st| {
        st.view3d
            .as_ref()
            .and_then(|v| v.scene.textures.get(id as usize))
            .map_or(0, |t| t.width)
    })
}

/// Height of 3D texture `id` in pixels.
#[no_mangle]
pub extern "C" fn quakes_texture_height(id: u32) -> u32 {
    with_state(|st| {
        st.view3d
            .as_ref()
            .and_then(|v| v.scene.textures.get(id as usize))
            .map_or(0, |t| t.height)
    })
}

/// Returns `1` if texture `id` is sRGB, `0` if linear, or `-1` if out of range.
#[no_mangle]
pub extern "C" fn quakes_texture_srgb(id: u32) -> i32 {
    with_state(|st| {
        st.view3d
            .as_ref()
            .and_then(|v| v.scene.textures.get(id as usize))
            .map_or(-1, |t| i32::from(t.srgb))
    })
}

/// Pointer to texture `id`'s RGBA8 pixel bytes.
#[no_mangle]
pub extern "C" fn quakes_texture_pixels_ptr(id: u32) -> *const u8 {
    with_state(|st| {
        st.view3d
            .as_ref()
            .and_then(|v| v.scene.textures.get(id as usize))
            .map_or(core::ptr::null(), |t| t.pixels.as_ptr())
    })
}

/// Byte length of texture `id`'s RGBA8 pixel buffer.
#[no_mangle]
pub extern "C" fn quakes_texture_pixels_len(id: u32) -> usize {
    with_state(|st| {
        st.view3d
            .as_ref()
            .and_then(|v| v.scene.textures.get(id as usize))
            .map_or(0, |t| t.pixels.len())
    })
}

/// Pointer to packed building readouts
/// (`[storeys, T_n, roof_drift_m, drift_ratio, peak_drift_ratio]` × N).
#[no_mangle]
pub extern "C" fn quakes_buildings_ptr() -> *const f64 {
    with_state(|st| st.buildings_buf.as_ptr())
}

/// Number of `f64` values in the packed buildings readout buffer (`5 * N`).
#[no_mangle]
pub extern "C" fn quakes_buildings_len() -> usize {
    with_state(|st| st.buildings_buf.len())
}
