//! 3D WebGL2 renderer, camera, mesh, texture, and cloud-volume C-ABI exports.

use crate::{clear_err, fail, lightning_error_str, RENDER, SCENE, SHOW_FIELD, SHOW_SPHERE};

/// 3D box-counting fractal dimension of the active `LaplaceGrid3d` stepped leader.
#[no_mangle]
pub unsafe extern "C" fn lightning_fractal_dim_3d() -> f64 {
    RENDER.as_ref().map_or(1.75, |r| r.fractal_dim_3d)
}

/// Coefficient of determination `R²` of the 3D box-counting fractal fit.
#[no_mangle]
pub unsafe extern "C" fn lightning_fractal_r2_3d() -> f64 {
    RENDER.as_ref().map_or(0.0, |r| r.fractal_r2_3d)
}

/// Number of branching 3D segments in the active 3D bolt mesh.
#[no_mangle]
pub unsafe extern "C" fn lightning_bolt_3d_segments() -> u32 {
    RENDER.as_ref().map_or(0, |r| r.bolt_segment_count as u32)
}

/// Orbits the 3D camera by `(d_yaw, d_pitch)` radians.
#[no_mangle]
pub unsafe extern "C" fn lightning_orbit_camera(d_yaw: f64, d_pitch: f64) -> u32 {
    if let Some(render) = RENDER.as_mut() {
        render.camera.orbit(d_yaw, d_pitch);
        1
    } else {
        fail("no active 3D lightning render")
    }
}

/// Zooms the 3D camera by multiplicative `factor`.
#[no_mangle]
pub unsafe extern "C" fn lightning_zoom_camera(factor: f64) -> u32 {
    if let Some(render) = RENDER.as_mut() {
        render.camera.zoom(factor);
        1
    } else {
        fail("no active 3D lightning render")
    }
}

/// Updates 3D overlay visibility flags (`show_sphere`, `show_field`).
#[no_mangle]
pub unsafe extern "C" fn lightning_set_view_flags(show_sphere: u32, show_field: u32) -> u32 {
    clear_err();
    SHOW_SPHERE = show_sphere != 0;
    SHOW_FIELD = show_field != 0;
    if let (Some(render), Some(scene)) = (RENDER.as_mut(), SCENE.as_ref()) {
        match render.set_view_flags(scene, SHOW_SPHERE, SHOW_FIELD) {
            Ok(()) => 1,
            Err(e) => fail(lightning_error_str(&e)),
        }
    } else {
        fail("no active 3D lightning render")
    }
}

/// Sets the elapsed return-stroke flash time (seconds) for deterministic flash-decay inspection.
#[no_mangle]
pub unsafe extern "C" fn lightning_set_flash_time(time_s: f64) -> u32 {
    if let Some(render) = RENDER.as_mut() {
        render.set_flash_time(time_s);
        1
    } else {
        fail("no active 3D lightning render")
    }
}

/// Advances storm cloud drift and flash-decay / restrike animation by `dt_s` seconds.
#[no_mangle]
pub unsafe extern "C" fn lightning_tick(dt_s: f64) -> u32 {
    if let Some(render) = RENDER.as_mut() {
        render.tick(dt_s);
        1
    } else {
        fail("no active 3D lightning render")
    }
}

/// Encodes one 3D WebGL2 frame into the command buffer and returns its word count.
#[no_mangle]
pub unsafe extern "C" fn lightning_render_frame(width: u32, height: u32) -> u32 {
    if let Some(render) = RENDER.as_mut() {
        render.encode(width, height) as u32
    } else {
        0
    }
}

/// Pointer to the encoded WebGL2 command buffer words.
#[no_mangle]
pub unsafe extern "C" fn lightning_commands_ptr() -> *const u32 {
    RENDER
        .as_ref()
        .map_or(core::ptr::null(), |r| r.out.words().as_ptr())
}

/// Word length of the encoded WebGL2 command buffer.
#[no_mangle]
pub unsafe extern "C" fn lightning_commands_len() -> usize {
    RENDER.as_ref().map_or(0, |r| r.out.words().len())
}

/// Monotonically increasing mesh version counter (bumped whenever 3D meshes rebuild).
#[no_mangle]
pub unsafe extern "C" fn lightning_mesh_version() -> u32 {
    RENDER.as_ref().map_or(0, |r| r.mesh_version())
}

/// Number of 3D meshes registered in the active scene.
#[no_mangle]
pub unsafe extern "C" fn lightning_mesh_count() -> i32 {
    RENDER.as_ref().map_or(-1, |r| r.scene.meshes.len() as i32)
}

/// Pointer to mesh `id`'s interleaved position+normal `f32` buffer.
#[no_mangle]
pub unsafe extern "C" fn lightning_mesh_vertices_ptr(id: u32) -> *const f32 {
    RENDER
        .as_ref()
        .and_then(|r| r.scene.meshes.get(id as usize))
        .map_or(core::ptr::null(), |m| m.vertices.as_ptr())
}

/// Length in `f32`s of mesh `id`'s vertex buffer.
#[no_mangle]
pub unsafe extern "C" fn lightning_mesh_vertices_len(id: u32) -> usize {
    RENDER
        .as_ref()
        .and_then(|r| r.scene.meshes.get(id as usize))
        .map_or(0, |m| m.vertices.len())
}

/// Pointer to mesh `id`'s `u32` triangle indices.
#[no_mangle]
pub unsafe extern "C" fn lightning_mesh_indices_ptr(id: u32) -> *const u32 {
    RENDER
        .as_ref()
        .and_then(|r| r.scene.meshes.get(id as usize))
        .map_or(core::ptr::null(), |m| m.indices.as_ptr())
}

/// Length in `u32`s of mesh `id`'s index buffer.
#[no_mangle]
pub unsafe extern "C" fn lightning_mesh_indices_len(id: u32) -> usize {
    RENDER
        .as_ref()
        .and_then(|r| r.scene.meshes.get(id as usize))
        .map_or(0, |m| m.indices.len())
}

/// Pointer to mesh `id`'s surface UV+tangent `f32` buffer.
#[no_mangle]
pub unsafe extern "C" fn lightning_mesh_surface_ptr(id: u32) -> *const f32 {
    RENDER
        .as_ref()
        .and_then(|r| r.scene.meshes.get(id as usize))
        .map_or(core::ptr::null(), |m| m.surface.as_ptr())
}

/// Length in `f32`s of mesh `id`'s surface buffer.
#[no_mangle]
pub unsafe extern "C" fn lightning_mesh_surface_len(id: u32) -> usize {
    RENDER
        .as_ref()
        .and_then(|r| r.scene.meshes.get(id as usize))
        .map_or(0, |m| m.surface.len())
}

/// Monotonically increasing texture version counter.
#[no_mangle]
pub unsafe extern "C" fn lightning_texture_version() -> u32 {
    RENDER.as_ref().map_or(0, |r| r.texture_version())
}

/// Number of PBR textures registered in the 3D scene.
#[no_mangle]
pub unsafe extern "C" fn lightning_texture_count() -> i32 {
    RENDER
        .as_ref()
        .map_or(-1, |r| r.scene.textures.len() as i32)
}

/// Width of texture `id` in pixels.
#[no_mangle]
pub unsafe extern "C" fn lightning_texture_width(id: u32) -> u32 {
    RENDER
        .as_ref()
        .and_then(|r| r.scene.textures.get(id as usize))
        .map_or(0, |t| t.width)
}

/// Height of texture `id` in pixels.
#[no_mangle]
pub unsafe extern "C" fn lightning_texture_height(id: u32) -> u32 {
    RENDER
        .as_ref()
        .and_then(|r| r.scene.textures.get(id as usize))
        .map_or(0, |t| t.height)
}

/// Returns `1` if texture `id` is sRGB, `0` if linear, or `-1` on error.
#[no_mangle]
pub unsafe extern "C" fn lightning_texture_srgb(id: u32) -> i32 {
    RENDER
        .as_ref()
        .and_then(|r| r.scene.textures.get(id as usize))
        .map_or(-1, |t| i32::from(t.srgb))
}

/// Pointer to texture `id`'s RGBA8 pixel bytes.
#[no_mangle]
pub unsafe extern "C" fn lightning_texture_pixels_ptr(id: u32) -> *const u8 {
    RENDER
        .as_ref()
        .and_then(|r| r.scene.textures.get(id as usize))
        .map_or(core::ptr::null(), |t| t.pixels.as_ptr())
}

/// Byte length of texture `id`'s RGBA8 pixel buffer.
#[no_mangle]
pub unsafe extern "C" fn lightning_texture_pixels_len(id: u32) -> usize {
    RENDER
        .as_ref()
        .and_then(|r| r.scene.textures.get(id as usize))
        .map_or(0, |t| t.pixels.len())
}

/// Side length (voxels) of the 3D Perlin–Worley thundercloud volume.
#[no_mangle]
pub unsafe extern "C" fn lightning_cloud_volume_size() -> u32 {
    RENDER.as_ref().map_or(0, |r| r.cloud_volume.size)
}

/// Pointer to the 3D thundercloud volume `u8` voxel bytes.
#[no_mangle]
pub unsafe extern "C" fn lightning_cloud_volume_ptr() -> *const u8 {
    RENDER
        .as_ref()
        .map_or(core::ptr::null(), |r| r.cloud_volume.data.as_ptr())
}

/// Byte length of the 3D thundercloud volume buffer.
#[no_mangle]
pub unsafe extern "C" fn lightning_cloud_volume_len() -> usize {
    RENDER.as_ref().map_or(0, |r| r.cloud_volume.data.len())
}
