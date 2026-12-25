//! Baked-lighting FFI exports for the flagship period room bridge.

use simbiguity_render::AutoExposure;

use crate::status::{fail_str, ERR_INDEX, OK};

use super::{
    with_view_i32_dyn, with_view_i32_f64, with_view_i32_f64s, with_view_i32_u32, with_view_ptr_u32,
};

/// Lightmap UV float count (`2 * vertex_count`, or `0` when absent) of mesh `index`.
#[no_mangle]
pub extern "C" fn render_flagship_mesh_lightmap_uv_len(handle: u32, index: u32) -> i32 {
    with_view_i32_u32(handle, index, |v, idx| {
        if (idx as usize) >= v.room.scene.meshes.len() {
            return fail_str(ERR_INDEX, "mesh index out of range");
        }
        v.room
            .scene
            .mesh_lightmap_uvs(simbiguity_render::MeshId(idx))
            .len() as i32
    })
}

/// Pointer to packed `[u, v]` lightmap UV floats of mesh `index`.
#[no_mangle]
pub extern "C" fn render_flagship_mesh_lightmap_uv_ptr(handle: u32, index: u32) -> *const f32 {
    with_view_ptr_u32(handle, index, |v, idx| {
        let slice = v
            .room
            .scene
            .mesh_lightmap_uvs(simbiguity_render::MeshId(idx));
        if slice.is_empty() {
            core::ptr::null()
        } else {
            slice.as_ptr().cast()
        }
    })
    .cast()
}

/// Decodes and attaches a `.sbbake` baked lighting asset copied into WASM
/// memory at `(ptr, len)`. Returns `0` on success or a negative error code.
#[no_mangle]
#[allow(clippy::not_unsafe_ptr_arg_deref)]
pub extern "C" fn render_flagship_load_bake(handle: u32, ptr: *const u8, len: u32) -> i32 {
    if ptr.is_null() || len == 0 {
        return fail_str(ERR_INDEX, "empty bake buffer");
    }
    let bytes = unsafe { core::slice::from_raw_parts(ptr, len as usize) };
    with_view_i32_dyn(handle, &mut |v| match v.room.load_baked_light(bytes) {
        Ok(()) => {
            v.buf.baked_sent = None;
            v.bump_scene_revision();
            v.refresh_readouts();
            OK
        }
        Err(_) => fail_str(ERR_INDEX, "invalid .sbbake asset"),
    })
}

/// Toggles baked lighting (`1` = baked lightmaps/probes/volume, `0` = live probes).
#[no_mangle]
pub extern "C" fn render_flagship_set_bake_enabled(handle: u32, enabled: u32) -> i32 {
    with_view_i32_u32(handle, enabled, |v, en| {
        v.room.set_baked_enabled(en != 0);
        v.buf.baked_sent = None;
        v.bump_scene_revision();
        OK
    })
}

/// Sets live per-light intensity scales `(s0..s3)` and sky/ambient scale `sky`
/// for both direct lighting and baked per-light mixing.
#[no_mangle]
pub extern "C" fn render_flagship_set_light_scales(
    handle: u32,
    s0: f64,
    s1: f64,
    s2: f64,
    s3: f64,
    sky: f64,
) -> i32 {
    with_view_i32_f64s(handle, &[s0, s1, s2, s3, sky], |v, a| {
        v.room.set_light_scales(
            [a[0] as f32, a[1] as f32, a[2] as f32, a[3] as f32],
            a[4] as f32,
        );
        v.bump_scene_revision();
        OK
    })
}

/// Moves the movable walnut writing box across the room (`t ∈ [0, 1]`) so it
/// samples the baked irradiance volume live.
#[no_mangle]
pub extern "C" fn render_flagship_set_carried_box(handle: u32, t: f64) -> i32 {
    with_view_i32_f64(handle, t, |v, pos| {
        v.room.set_carried_box(pos);
        v.bump_scene_revision();
        OK
    })
}

/// Sets camera exposure EV₁₀₀ directly (e.g. for single-lamp night scenes).
#[no_mangle]
pub extern "C" fn render_flagship_set_ev100(handle: u32, ev100: f64) -> i32 {
    with_view_i32_f64(handle, ev100, |v, ev| {
        if ev.is_finite() {
            v.room.scene.ev100 = ev;
            v.look = v.look.with_auto_exposure(AutoExposure::from_ev100(ev));
            v.bump_scene_revision();
            v.refresh_readouts();
        }
        OK
    })
}
