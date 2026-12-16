//! 3D camera, terrain ray-pick, command-buffer, texture, and mesh C-ABI exports
//! for `simbiguity-wildfire-wasm`.

use crate::pick::fingerprint_scene;
use crate::{fail, RENDER, SCENE};

/// Last successful terrain ray-pick hit coordinates `[x_m, z_m]`.
static mut LAST_PICK: [f64; 2] = [0.0, 0.0];

/// Orbits the camera by `d_yaw` and `d_pitch` radians.
#[no_mangle]
pub unsafe extern "C" fn wildfire_orbit_camera(d_yaw: f64, d_pitch: f64) -> u32 {
    if let Some(render) = RENDER.as_mut() {
        render.camera.orbit(d_yaw, d_pitch);
        1
    } else {
        fail("no active render")
    }
}

/// Zooms the camera by `factor`.
#[no_mangle]
pub unsafe extern "C" fn wildfire_zoom_camera(factor: f64) -> u32 {
    if let Some(render) = RENDER.as_mut() {
        render.camera.zoom(factor);
        1
    } else {
        fail("no active render")
    }
}

/// Encodes a 3D frame into the command buffer and returns its word count.
#[no_mangle]
pub unsafe extern "C" fn wildfire_render_frame(width: u32, height: u32) -> u32 {
    if let Some(render) = RENDER.as_mut() {
        render.encode(width, height);
        render.out.words().len() as u32
    } else {
        0
    }
}

/// Pointer to the encoded command words.
#[no_mangle]
pub unsafe extern "C" fn wildfire_commands_ptr() -> *const u32 {
    RENDER
        .as_ref()
        .map_or(core::ptr::null(), |r| r.out.words().as_ptr())
}

/// Length of the encoded command words.
#[no_mangle]
pub unsafe extern "C" fn wildfire_commands_len() -> usize {
    RENDER.as_ref().map_or(0, |r| r.out.words().len())
}

/// Deterministic 64-bit FNV-1a fingerprint over wildfire state.
#[no_mangle]
pub unsafe extern "C" fn wildfire_fingerprint() -> u64 {
    SCENE
        .as_ref()
        .map_or(0xcbf2_9ce4_8422_2325, fingerprint_scene)
}

/// Casts a ray from `(screen_x, screen_y)` on a `width × height` viewport against
/// the 3D terrain heightfield. Returns `1` on hit (read `wildfire_pick_x` /
/// `wildfire_pick_z`), or `0` on miss.
#[no_mangle]
pub unsafe extern "C" fn wildfire_pick(
    screen_x: f64,
    screen_y: f64,
    width: f64,
    height: f64,
) -> u32 {
    if let (Some(render), Some(scene)) = (RENDER.as_ref(), SCENE.as_ref()) {
        if let Some((wx, wz)) = render.pick(scene, screen_x, screen_y, width, height) {
            LAST_PICK = [wx, wz];
            return 1;
        }
    }
    0
}

/// World X coordinate (metres) of the last successful [`wildfire_pick`].
#[no_mangle]
pub unsafe extern "C" fn wildfire_pick_x() -> f64 {
    LAST_PICK[0]
}

/// World Z coordinate (metres) of the last successful [`wildfire_pick`].
#[no_mangle]
pub unsafe extern "C" fn wildfire_pick_z() -> f64 {
    LAST_PICK[1]
}

/// Number of PBR textures registered in the 3D scene.
#[no_mangle]
pub unsafe extern "C" fn wildfire_texture_count() -> i32 {
    RENDER
        .as_ref()
        .map_or(-1, |r| r.scene.textures.len() as i32)
}

/// Width of texture `id` in pixels.
#[no_mangle]
pub unsafe extern "C" fn wildfire_texture_width(id: u32) -> u32 {
    RENDER
        .as_ref()
        .and_then(|r| r.scene.textures.get(id as usize))
        .map_or(0, |t| t.width)
}

/// Height of texture `id` in pixels.
#[no_mangle]
pub unsafe extern "C" fn wildfire_texture_height(id: u32) -> u32 {
    RENDER
        .as_ref()
        .and_then(|r| r.scene.textures.get(id as usize))
        .map_or(0, |t| t.height)
}

/// Returns `1` if texture `id` is sRGB, `0` if linear, or `-1` on error.
#[no_mangle]
pub unsafe extern "C" fn wildfire_texture_srgb(id: u32) -> i32 {
    RENDER
        .as_ref()
        .and_then(|r| r.scene.textures.get(id as usize))
        .map_or(-1, |t| i32::from(t.srgb))
}

/// Pointer to texture `id`'s RGBA8 pixel bytes.
#[no_mangle]
pub unsafe extern "C" fn wildfire_texture_pixels_ptr(id: u32) -> *const u8 {
    RENDER
        .as_ref()
        .and_then(|r| r.scene.textures.get(id as usize))
        .map_or(core::ptr::null(), |t| t.pixels.as_ptr())
}

/// Byte length of texture `id`'s RGBA8 pixel buffer.
#[no_mangle]
pub unsafe extern "C" fn wildfire_texture_pixels_len(id: u32) -> usize {
    RENDER
        .as_ref()
        .and_then(|r| r.scene.textures.get(id as usize))
        .map_or(0, |t| t.pixels.len())
}

/// Monotonically increasing mesh version counter (bumped whenever flame or
/// terrain meshes rebuild).
#[no_mangle]
pub unsafe extern "C" fn wildfire_mesh_version() -> u32 {
    RENDER.as_ref().map_or(0, |r| r.mesh_version())
}

/// Number of meshes registered in the 3D scene.
#[no_mangle]
pub unsafe extern "C" fn wildfire_mesh_count() -> i32 {
    RENDER.as_ref().map_or(-1, |r| r.scene.meshes.len() as i32)
}

/// Pointer to mesh `id`'s interleaved position+normal `f32` buffer.
#[no_mangle]
pub unsafe extern "C" fn wildfire_mesh_vertices_ptr(id: u32) -> *const f32 {
    RENDER
        .as_ref()
        .and_then(|r| r.scene.meshes.get(id as usize))
        .map_or(core::ptr::null(), |m| m.vertices.as_ptr())
}

/// Length in `f32`s of mesh `id`'s vertex buffer.
#[no_mangle]
pub unsafe extern "C" fn wildfire_mesh_vertices_len(id: u32) -> usize {
    RENDER
        .as_ref()
        .and_then(|r| r.scene.meshes.get(id as usize))
        .map_or(0, |m| m.vertices.len())
}

/// Pointer to mesh `id`'s `u32` triangle indices.
#[no_mangle]
pub unsafe extern "C" fn wildfire_mesh_indices_ptr(id: u32) -> *const u32 {
    RENDER
        .as_ref()
        .and_then(|r| r.scene.meshes.get(id as usize))
        .map_or(core::ptr::null(), |m| m.indices.as_ptr())
}

/// Length in `u32`s of mesh `id`'s index buffer.
#[no_mangle]
pub unsafe extern "C" fn wildfire_mesh_indices_len(id: u32) -> usize {
    RENDER
        .as_ref()
        .and_then(|r| r.scene.meshes.get(id as usize))
        .map_or(0, |m| m.indices.len())
}

/// Pointer to mesh `id`'s surface UV+tangent `f32` buffer.
#[no_mangle]
pub unsafe extern "C" fn wildfire_mesh_surface_ptr(id: u32) -> *const f32 {
    RENDER
        .as_ref()
        .and_then(|r| r.scene.meshes.get(id as usize))
        .map_or(core::ptr::null(), |m| m.surface.as_ptr())
}

/// Length in `f32`s of mesh `id`'s surface buffer.
#[no_mangle]
pub unsafe extern "C" fn wildfire_mesh_surface_len(id: u32) -> usize {
    RENDER
        .as_ref()
        .and_then(|r| r.scene.meshes.get(id as usize))
        .map_or(0, |m| m.surface.len())
}
