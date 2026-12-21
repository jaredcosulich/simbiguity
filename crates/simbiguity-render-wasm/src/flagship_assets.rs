//! Frame-encode, mesh/texture buffer, scanned-model, surface-detail, and
//! readout C ABI exports for the flagship period room bridge.

use crate::flagship::{
    with_view, with_view_dyn, with_view_i32_0, with_view_i32_u32, with_view_i32_u32_2,
    with_view_ptr_0, with_view_ptr_u32, FLAGSHIP_READOUT_COUNT,
};
use crate::status::{fail, ERR_HANDLE, ERR_INDEX, OK};

/// Encodes one frame into draw commands; returns the word count.
#[no_mangle]
pub extern "C" fn render_flagship_encode(handle: u32, width: u32, height: u32) -> i32 {
    with_view_i32_u32_2(handle, width, height, |v, w, h| v.encode(w, h).len() as i32)
}

/// Pointer to the encoded draw-command words.
#[no_mangle]
pub extern "C" fn render_flagship_commands_ptr(handle: u32) -> *const u32 {
    with_view_ptr_0(handle, |v| v.cmds.words().as_ptr().cast()).cast()
}

/// Number of meshes in the flagship scene.
#[no_mangle]
pub extern "C" fn render_flagship_mesh_count(handle: u32) -> i32 {
    with_view_i32_0(handle, |v| v.room.scene.meshes.len() as i32)
}

#[inline(never)]
fn flagship_mesh_len(handle: u32, index: u32, kind: u32) -> i32 {
    with_view_i32_u32_2(handle, index, kind, |v, idx, k| {
        match v.room.scene.meshes.get(idx as usize) {
            Some(m) => match k {
                0 => m.vertices.len() as i32,
                1 => m.indices.len() as i32,
                _ => m.surface.len() as i32,
            },
            None => crate::status::fail_str(ERR_INDEX, "mesh index out of range"),
        }
    })
}

#[inline(never)]
fn flagship_mesh_ptr(handle: u32, index: u32, kind: u32) -> *const () {
    let mut out = core::ptr::null();
    with_view_dyn(handle, &mut |v| {
        if let Some(m) = v.room.scene.meshes.get(index as usize) {
            out = match kind {
                0 => m.vertices.as_ptr().cast(),
                1 => m.indices.as_ptr().cast(),
                _ => m.surface.as_ptr().cast(),
            };
        }
    });
    out
}

#[inline(never)]
fn flagship_tex_stat(handle: u32, index: u32, kind: u32) -> i32 {
    with_view_i32_u32_2(handle, index, kind, |v, idx, k| {
        match v.room.scene.textures.get(idx as usize) {
            Some(t) => match k {
                0 => t.width as i32,
                1 => t.height as i32,
                2 => i32::from(t.srgb),
                _ => t.pixels.len() as i32,
            },
            None => crate::status::fail_str(ERR_INDEX, "texture index out of range"),
        }
    })
}

/// Vertex float count of mesh `index`.
#[no_mangle]
pub extern "C" fn render_flagship_mesh_vertices_len(handle: u32, index: u32) -> i32 {
    flagship_mesh_len(handle, index, 0)
}

/// Pointer to vertex floats of mesh `index`.
#[no_mangle]
pub extern "C" fn render_flagship_mesh_vertices_ptr(handle: u32, index: u32) -> *const f32 {
    flagship_mesh_ptr(handle, index, 0).cast()
}

/// Index count of mesh `index`.
#[no_mangle]
pub extern "C" fn render_flagship_mesh_indices_len(handle: u32, index: u32) -> i32 {
    flagship_mesh_len(handle, index, 1)
}

/// Pointer to triangle indices of mesh `index`.
#[no_mangle]
pub extern "C" fn render_flagship_mesh_indices_ptr(handle: u32, index: u32) -> *const u32 {
    flagship_mesh_ptr(handle, index, 1).cast()
}

/// Surface (UV + tangent) float count of mesh `index`.
#[no_mangle]
pub extern "C" fn render_flagship_mesh_surface_len(handle: u32, index: u32) -> i32 {
    flagship_mesh_len(handle, index, 2)
}

/// Pointer to surface floats of mesh `index`.
#[no_mangle]
pub extern "C" fn render_flagship_mesh_surface_ptr(handle: u32, index: u32) -> *const f32 {
    flagship_mesh_ptr(handle, index, 2).cast()
}

/// Number of procedural textures uploaded in the scene.
#[no_mangle]
pub extern "C" fn render_flagship_texture_count(handle: u32) -> i32 {
    with_view_i32_0(handle, |v| v.room.scene.textures.len() as i32)
}

/// Width of texture `index`.
#[no_mangle]
pub extern "C" fn render_flagship_texture_width(handle: u32, index: u32) -> i32 {
    flagship_tex_stat(handle, index, 0)
}

/// Height of texture `index`.
#[no_mangle]
pub extern "C" fn render_flagship_texture_height(handle: u32, index: u32) -> i32 {
    flagship_tex_stat(handle, index, 1)
}

/// `1` if texture `index` is sRGB, `0` if linear.
#[no_mangle]
pub extern "C" fn render_flagship_texture_srgb(handle: u32, index: u32) -> i32 {
    flagship_tex_stat(handle, index, 2)
}

/// Byte length of texture `index`.
#[no_mangle]
pub extern "C" fn render_flagship_texture_pixels_len(handle: u32, index: u32) -> i32 {
    flagship_tex_stat(handle, index, 3)
}

/// Pointer to RGBA8 bytes of texture `index`.
#[no_mangle]
pub extern "C" fn render_flagship_texture_pixels_ptr(handle: u32, index: u32) -> *const u8 {
    with_view_ptr_u32(handle, index, |v, idx| {
        v.room
            .scene
            .textures
            .get(idx as usize)
            .map_or(core::ptr::null(), |t| t.pixels.as_ptr().cast())
    })
    .cast()
}

/// Byte length of the JSON progressive texture-binding list for this scene.
#[no_mangle]
pub extern "C" fn render_flagship_texture_bindings_len(handle: u32) -> i32 {
    with_view_i32_0(handle, |v| v.bindings_json.len() as i32)
}

/// Pointer to UTF-8 JSON describing progressive scanned and 1024px procedural
/// texture upgrade bindings for this scene.
#[no_mangle]
pub extern "C" fn render_flagship_texture_bindings_ptr(handle: u32) -> *const u8 {
    with_view_ptr_0(handle, |v| v.bindings_json.as_ptr().cast()).cast()
}

/// Enables (`enabled != 0`) or disables (`enabled == 0`) fine detail maps,
/// stochastic anti-tiling, and macro variation across all scene nodes (for
/// before/after surface comparison).
#[no_mangle]
pub extern "C" fn render_flagship_set_surface_detail(handle: u32, enabled: u32) -> i32 {
    with_view_i32_u32(handle, enabled, |v, on| {
        simbiguity_render::set_scene_surface_detail(
            &mut v.room.scene.nodes,
            &mut v.saved_surface_detail,
            on != 0,
        );
        OK
    })
}

/// Installs a CC0 `.sbmesh` asset (`ptr`, `len` bytes from `render_mem_alloc`)
/// for asset kind (`0` = `ceramic_vase`, `1` = `brass_vase`, `2` = `alarm_clock`,
/// `3` = `brass_lantern`, `4` = `scanned_chair`) into matching dressed slots of
/// the flagship room. Returns upgraded placement count or a negative error code.
#[no_mangle]
#[allow(clippy::not_unsafe_ptr_arg_deref)]
pub extern "C" fn render_flagship_load_model(
    handle: u32,
    kind: u32,
    ptr: *const u8,
    len: u32,
) -> i32 {
    let id = match kind {
        0 => "ceramic_vase",
        1 => "brass_vase",
        2 => "alarm_clock",
        3 => "brass_lantern",
        4 => "scanned_chair",
        _ => return crate::status::fail_str(ERR_INDEX, "unknown flagship scanned model kind"),
    };
    if ptr.is_null() || len == 0 || len > (16 << 20) {
        return crate::status::fail_str(ERR_INDEX, "invalid .sbmesh buffer");
    }
    let bytes = unsafe { core::slice::from_raw_parts(ptr, len as usize) };
    with_view(handle, ERR_HANDLE, |v| {
        match v.load_scanned_model(id, bytes) {
            Ok(n) => n as i32,
            Err(msg) => fail(ERR_INDEX, msg),
        }
    })
}

/// Populates and returns the readout count.
#[no_mangle]
pub extern "C" fn render_flagship_readouts(handle: u32) -> i32 {
    with_view_i32_0(handle, |v| {
        v.refresh_readouts();
        FLAGSHIP_READOUT_COUNT as i32
    })
}

/// Pointer to the `f64` readouts slice.
#[no_mangle]
pub extern "C" fn render_flagship_readouts_ptr(handle: u32) -> *const f64 {
    with_view_ptr_0(handle, |v| v.readouts.as_ptr().cast()).cast()
}
