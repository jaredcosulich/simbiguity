//! Frame-encode, mesh/texture buffer, scanned-model, surface-detail, and
//! readout C ABI exports for the flagship period room bridge.

use crate::flagship::{
    with_view_i32_dyn, with_view_i32_u32, with_view_i32_u32_3, with_view_ptr_u32, VIEWS,
};
use crate::status::{fail, ERR_INDEX, OK};

/// Encodes one frame into draw commands; returns the word count.
#[no_mangle]
pub extern "C" fn render_flagship_encode(handle: u32, width: u32, height: u32) -> i32 {
    VIEWS.with(|t| t.encode(handle, width, height))
}

/// Pointer to the encoded draw-command words.
#[no_mangle]
pub extern "C" fn render_flagship_commands_ptr(handle: u32) -> *const u32 {
    VIEWS.with(|t| t.commands_ptr(handle))
}

/// Number of meshes in the flagship scene.
#[no_mangle]
pub extern "C" fn render_flagship_mesh_count(handle: u32) -> i32 {
    VIEWS.with(|t| t.mesh_count(handle))
}

/// Vertex float count of mesh `index`.
#[no_mangle]
pub extern "C" fn render_flagship_mesh_vertices_len(handle: u32, index: u32) -> i32 {
    VIEWS.with(|t| t.mesh_stat(handle, index, 0))
}

/// Pointer to vertex floats of mesh `index`.
#[no_mangle]
pub extern "C" fn render_flagship_mesh_vertices_ptr(handle: u32, index: u32) -> *const f32 {
    VIEWS.with(|t| t.mesh_ptr(handle, index, 0)).cast()
}

/// Index count of mesh `index`.
#[no_mangle]
pub extern "C" fn render_flagship_mesh_indices_len(handle: u32, index: u32) -> i32 {
    VIEWS.with(|t| t.mesh_stat(handle, index, 2))
}

/// Pointer to triangle indices of mesh `index`.
#[no_mangle]
pub extern "C" fn render_flagship_mesh_indices_ptr(handle: u32, index: u32) -> *const u32 {
    VIEWS.with(|t| t.mesh_ptr(handle, index, 2)).cast()
}

/// Surface (UV + tangent) float count of mesh `index`.
#[no_mangle]
pub extern "C" fn render_flagship_mesh_surface_len(handle: u32, index: u32) -> i32 {
    VIEWS.with(|t| t.mesh_stat(handle, index, 1))
}

/// Pointer to surface floats of mesh `index`.
#[no_mangle]
pub extern "C" fn render_flagship_mesh_surface_ptr(handle: u32, index: u32) -> *const f32 {
    VIEWS.with(|t| t.mesh_ptr(handle, index, 1)).cast()
}

/// Byte count (`4 * vertex_count`, or `0` when absent) of the RGBA8 lived-in
/// vertex wear stream for mesh `index`.
#[no_mangle]
pub extern "C" fn render_flagship_mesh_wear_len(handle: u32, index: u32) -> i32 {
    VIEWS.with(|t| t.mesh_stat(handle, index, 3))
}

/// Pointer to packed RGBA8 per-vertex lived-in wear bytes of mesh `index`.
#[no_mangle]
pub extern "C" fn render_flagship_mesh_wear_ptr(handle: u32, index: u32) -> *const u8 {
    VIEWS.with(|t| t.mesh_ptr(handle, index, 3)).cast()
}

/// Number of procedural textures uploaded in the scene.
#[no_mangle]
pub extern "C" fn render_flagship_texture_count(handle: u32) -> i32 {
    VIEWS.with(|t| t.tex_count(handle))
}

/// Width of texture `index`.
#[no_mangle]
pub extern "C" fn render_flagship_texture_width(handle: u32, index: u32) -> i32 {
    VIEWS.with(|t| t.tex_stat(handle, index, 0))
}

/// Height of texture `index`.
#[no_mangle]
pub extern "C" fn render_flagship_texture_height(handle: u32, index: u32) -> i32 {
    VIEWS.with(|t| t.tex_stat(handle, index, 1))
}

/// `1` if texture `index` is sRGB, `0` if linear.
#[no_mangle]
pub extern "C" fn render_flagship_texture_srgb(handle: u32, index: u32) -> i32 {
    VIEWS.with(|t| t.tex_stat(handle, index, 2))
}

/// Byte length of texture `index`.
#[no_mangle]
pub extern "C" fn render_flagship_texture_pixels_len(handle: u32, index: u32) -> i32 {
    VIEWS.with(|t| t.tex_stat(handle, index, 3))
}

/// Pointer to RGBA8 bytes of texture `index`.
#[no_mangle]
pub extern "C" fn render_flagship_texture_pixels_ptr(handle: u32, index: u32) -> *const u8 {
    VIEWS.with(|t| t.tex_ptr(handle, index))
}

/// Byte length of the JSON progressive texture-binding list for this scene.
#[no_mangle]
pub extern "C" fn render_flagship_texture_bindings_len(handle: u32) -> i32 {
    with_view_i32_u32(handle, 0, |v, _| v.bindings_json.len() as i32)
}

/// Pointer to UTF-8 JSON describing progressive scanned and 1024px procedural
/// texture upgrade bindings for this scene.
#[no_mangle]
pub extern "C" fn render_flagship_texture_bindings_ptr(handle: u32) -> *const u8 {
    with_view_ptr_u32(handle, 0, |v, _| v.bindings_json.as_ptr().cast()).cast()
}

/// Number of per-binding requested texture tiers from the residency planner.
#[no_mangle]
pub extern "C" fn render_flagship_texture_needs_len(handle: u32) -> i32 {
    with_view_i32_u32(handle, 0, |v, _| v.texture_needs().len() as i32)
}

/// Pointer to the per-binding requested texture tier (`u32`) slice in binding order.
#[no_mangle]
pub extern "C" fn render_flagship_texture_needs_ptr(handle: u32) -> *const u32 {
    with_view_ptr_u32(handle, 0, |v, _| v.texture_needs().as_ptr().cast()).cast()
}

/// Sets the texture residency GPU memory budget (`(bytes_hi << 32) | bytes_lo`)
/// and texel byte multiplier (`bytes_per_texel_x4`: `4` = compressed, `16` = RGBA8 fallback).
#[no_mangle]
pub extern "C" fn render_flagship_set_texture_budget(
    handle: u32,
    bytes_lo: u32,
    bytes_hi: u32,
    bytes_per_texel_x4: u32,
) -> i32 {
    with_view_i32_u32_3(
        handle,
        bytes_lo,
        bytes_hi,
        bytes_per_texel_x4,
        |v, lo, hi, bpt| {
            let bytes = (u64::from(hi) << 32) | u64::from(lo);
            v.set_texture_budget(bytes, bpt);
            OK
        },
    )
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
        v.bump_scene_revision();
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
    const IDS: [&str; 5] = [
        "ceramic_vase",
        "brass_vase",
        "alarm_clock",
        "brass_lantern",
        "scanned_chair",
    ];
    let Some(&id) = IDS.get(kind as usize) else {
        return crate::status::fail_str(ERR_INDEX, "unknown flagship scanned model kind");
    };
    if ptr.is_null() || len == 0 || len > (16 << 20) {
        return crate::status::fail_str(ERR_INDEX, "invalid .sbmesh buffer");
    }
    let bytes = unsafe { core::slice::from_raw_parts(ptr, len as usize) };
    with_view_i32_dyn(handle, &mut |v| match v.load_scanned_model(id, bytes) {
        Ok(n) => n as i32,
        Err(msg) => fail(ERR_INDEX, msg),
    })
}

/// Populates and returns the readout count.
#[no_mangle]
pub extern "C" fn render_flagship_readouts(handle: u32) -> i32 {
    VIEWS.with(|t| t.readouts(handle))
}

/// Pointer to the `f64` readouts slice.
#[no_mangle]
pub extern "C" fn render_flagship_readouts_ptr(handle: u32) -> *const f64 {
    VIEWS.with(|t| t.readouts_ptr(handle))
}

/// Number of `f64` values in the flagship room's encoded [`simbiguity_geometry::AcousticLayout`].
#[no_mangle]
pub extern "C" fn render_flagship_acoustic_layout_len(handle: u32) -> i32 {
    with_view_i32_u32(handle, 0, |v, _| v.room.acoustic_layout.len() as i32)
}

/// Pointer to the flagship room's encoded [`simbiguity_geometry::AcousticLayout`] `f64` buffer.
#[no_mangle]
pub extern "C" fn render_flagship_acoustic_layout_ptr(handle: u32) -> *const f64 {
    with_view_ptr_u32(handle, 0, |v, _| v.room.acoustic_layout.as_ptr().cast()).cast()
}

/// Traces the flagship room's light-space sun caustic ratio map on the CPU at
/// `resolution × resolution` (default `256` when `resolution == 0`) for the
/// WebGL2 fallback path. Returns the number of `f32` elements (`res * res * 4`)
/// at [`render_flagship_caustic_map_cpu_ptr`], or `0` if caustics are inactive.
#[no_mangle]
pub extern "C" fn render_flagship_caustic_map_cpu(handle: u32, resolution: u32) -> i32 {
    with_view_i32_u32(handle, resolution, |v, res| {
        let Some(cfg) = v.room.scene.caustics else {
            v.caustic_cpu_rgba.clear();
            return 0;
        };
        #[allow(clippy::manual_clamp)]
        let texels = if res == 0 { 256 } else { res.max(16).min(1024) };
        let trace = simbiguity_render::TraceScene::from_scene(&v.room.scene);
        let mut frame = cfg.frame;
        frame.texels = texels;
        let map = simbiguity_render::CausticMap::trace_cpu(&trace, &frame, 1, 0);
        v.caustic_cpu_rgba = map.to_rgba_f32();
        v.caustic_cpu_rgba.len() as i32
    })
}

/// Pointer to the RGBA `f32` caustic ratio map produced by
/// [`render_flagship_caustic_map_cpu`], or null if empty / invalid handle.
#[no_mangle]
pub extern "C" fn render_flagship_caustic_map_cpu_ptr(handle: u32) -> *const f32 {
    with_view_ptr_u32(handle, 0, |v, _| {
        if v.caustic_cpu_rgba.is_empty() {
            core::ptr::null()
        } else {
            v.caustic_cpu_rgba.as_ptr().cast()
        }
    })
    .cast()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::flagship::{render_flagship_free, render_flagship_new};
    use crate::flagship_controls::{render_flagship_set_air, render_flagship_set_lived_in};
    use crate::status::OK;

    /// Exercises the flagship lived-in wear, air toggle, acoustic layout, and
    /// CPU caustic map C-ABI exports on a live flagship view and on an invalid handle.
    #[test]
    fn flagship_wear_air_acoustic_and_caustic_exports_work() {
        let h = render_flagship_new(0, 0, 7);
        assert_ne!(h, 0);

        assert_eq!(render_flagship_set_air(h, 0), OK);
        assert_eq!(render_flagship_set_air(h, 1), OK);
        assert_eq!(render_flagship_set_lived_in(h, 30.0, 0.8), 0);
        assert_eq!(render_flagship_set_lived_in(0, 30.0, 0.8), 1);

        let mc = render_flagship_mesh_count(h);
        assert!(mc > 0);
        let mut saw_wear = false;
        for i in 0..mc as u32 {
            let len = render_flagship_mesh_wear_len(h, i);
            let ptr = render_flagship_mesh_wear_ptr(h, i);
            if len > 0 {
                assert!(!ptr.is_null());
                saw_wear = true;
            }
        }
        assert!(
            saw_wear,
            "expected at least one flagship mesh with wear bytes"
        );

        assert!(render_flagship_acoustic_layout_len(h) > 0);
        assert!(!render_flagship_acoustic_layout_ptr(h).is_null());

        assert!(render_flagship_caustic_map_cpu_ptr(h).is_null());
        let caustic_len = render_flagship_caustic_map_cpu(h, 16);
        assert!(caustic_len >= 0);
        if caustic_len > 0 {
            assert_eq!(caustic_len, 16 * 16 * 4);
            assert!(!render_flagship_caustic_map_cpu_ptr(h).is_null());
        }

        assert_eq!(render_flagship_free(h), OK);
        assert!(render_flagship_acoustic_layout_ptr(h).is_null());
        assert!(render_flagship_caustic_map_cpu_ptr(h).is_null());
    }
}
