//! C-ABI mesh and texture buffer inspection getters for `simbiguity-rivers-wasm`.

use simbiguity_render::{Mesh, Texture};

#[inline(never)]
unsafe fn mesh_at(mesh_id: u32) -> Option<&'static Mesh> {
    crate::VIEW
        .as_ref()
        .and_then(|v| v.scene.meshes.get(mesh_id as usize))
}

#[inline(never)]
unsafe fn texture_at(tex_id: u32) -> Option<&'static Texture> {
    crate::VIEW
        .as_ref()
        .and_then(|v| v.scene.textures.get(tex_id as usize))
}

/// Number of 3D meshes owned by the active river scene.
#[no_mangle]
pub extern "C" fn rivers_mesh_count() -> i32 {
    unsafe {
        crate::VIEW
            .as_ref()
            .map_or(0, |v| v.scene.meshes.len() as i32)
    }
}

/// Number of `f32` elements in mesh `mesh_id`'s vertex buffer.
#[no_mangle]
pub extern "C" fn rivers_mesh_vertices_len(mesh_id: u32) -> i32 {
    unsafe { mesh_at(mesh_id).map_or(0, |m| m.vertices.len() as i32) }
}

/// Pointer to mesh `mesh_id`'s interleaved `[px, py, pz, nx, ny, nz]` vertices.
#[no_mangle]
pub extern "C" fn rivers_mesh_vertices_ptr(mesh_id: u32) -> *const f32 {
    unsafe { mesh_at(mesh_id).map_or(core::ptr::null(), |m| m.vertices.as_ptr()) }
}

/// Number of `u32` elements in mesh `mesh_id`'s index buffer.
#[no_mangle]
pub extern "C" fn rivers_mesh_indices_len(mesh_id: u32) -> i32 {
    unsafe { mesh_at(mesh_id).map_or(0, |m| m.indices.len() as i32) }
}

/// Pointer to mesh `mesh_id`'s triangle index buffer.
#[no_mangle]
pub extern "C" fn rivers_mesh_indices_ptr(mesh_id: u32) -> *const u32 {
    unsafe { mesh_at(mesh_id).map_or(core::ptr::null(), |m| m.indices.as_ptr()) }
}

/// Number of `f32` elements in mesh `mesh_id`'s surface attribute buffer.
#[no_mangle]
pub extern "C" fn rivers_mesh_surface_len(mesh_id: u32) -> i32 {
    unsafe { mesh_at(mesh_id).map_or(0, |m| m.surface.len() as i32) }
}

/// Pointer to mesh `mesh_id`'s `[u, v, tx, ty, tz, sign]` surface buffer.
#[no_mangle]
pub extern "C" fn rivers_mesh_surface_ptr(mesh_id: u32) -> *const f32 {
    unsafe { mesh_at(mesh_id).map_or(core::ptr::null(), |m| m.surface.as_ptr()) }
}

/// Number of dynamic PBR textures owned by the active river scene.
#[no_mangle]
pub extern "C" fn rivers_texture_count() -> i32 {
    unsafe {
        crate::VIEW
            .as_ref()
            .map_or(0, |v| v.scene.textures.len() as i32)
    }
}

/// Width in pixels of texture `tex_id`.
#[no_mangle]
pub extern "C" fn rivers_texture_width(tex_id: u32) -> u32 {
    unsafe { texture_at(tex_id).map_or(0, |t| t.width) }
}

/// Height in pixels of texture `tex_id`.
#[no_mangle]
pub extern "C" fn rivers_texture_height(tex_id: u32) -> u32 {
    unsafe { texture_at(tex_id).map_or(0, |t| t.height) }
}

/// Returns `1` if texture `tex_id` is sRGB, `0` if linear, or `-1` if missing.
#[no_mangle]
pub extern "C" fn rivers_texture_srgb(tex_id: u32) -> i32 {
    unsafe { texture_at(tex_id).map_or(-1, |t| i32::from(t.srgb)) }
}

/// Pointer to texture `tex_id`'s packed RGBA8 pixel buffer.
#[no_mangle]
pub extern "C" fn rivers_texture_ptr(tex_id: u32) -> *const u8 {
    unsafe { texture_at(tex_id).map_or(core::ptr::null(), |t| t.pixels.as_ptr()) }
}

/// Byte length of texture `tex_id`'s packed RGBA8 pixel buffer.
#[no_mangle]
pub extern "C" fn rivers_texture_len(tex_id: u32) -> usize {
    unsafe { texture_at(tex_id).map_or(0, |t| t.pixels.len()) }
}
