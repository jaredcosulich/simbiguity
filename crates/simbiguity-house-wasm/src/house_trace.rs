//! Live WebGPU ReSTIR GI `WGPT`/`WGRF` trace-scene packing and refit exports
//! for [`crate::house::HouseView`].

use simbiguity_render::trace::{
    doubling_noise_estimate, pack_scene_camera_f32, PhotoPhase, SpectralMode,
    GPU_CAMERA_UNIFORM_FLOATS, PHOTO_MAX_SPP, PHOTO_NOISE_TARGET,
};
use simbiguity_render::LiveGpuScene;

use crate::house::{with_dyn, with_fn, with_ptr_fn, ViewMode};
use crate::status::{fail, ERR_INDEX};

#[inline(never)]
fn sync_house_live_gpu(v: &mut crate::house::HouseView, refit: bool) -> i32 {
    v.set_map_extras(false);
    if refit {
        if let Some(live) = v.live_gpu.as_mut() {
            v.trace_pack = live.sync_scene(&v.scene);
            return v.trace_pack.len() as i32;
        }
    }
    let live = LiveGpuScene::from_scene_spectral(&v.scene, SpectralMode::Hero);
    v.trace_pack = live.pack_full();
    v.live_gpu = Some(live);
    v.trace_pack.len() as i32
}

/// Packs the walkable house's full triangle [`simbiguity_render::TraceScene`]
/// into a deterministic `WGPT` buffer for WebGPU ray-traced GI and returns its
/// byte length at [`house_trace_scene_pack_ptr`].
#[no_mangle]
pub extern "C" fn house_trace_scene_pack(h: u32) -> i32 {
    with_fn(h, |v, _| sync_house_live_gpu(v, false))
}

/// Refits the house's GPU BVH in-place (emitting a compact `WGRF` delta packet,
/// or a full `WGPT` buffer if door visibility changed topology) and returns its
/// byte length at [`house_trace_scene_pack_ptr`].
#[no_mangle]
pub extern "C" fn house_trace_scene_refit(h: u32) -> i32 {
    with_fn(h, |v, _| sync_house_live_gpu(v, true))
}

/// Pointer to the packed `WGPT`/`WGRF` bytes produced by
/// [`house_trace_scene_pack`] or [`house_trace_scene_refit`], or null if unset.
#[no_mangle]
pub extern "C" fn house_trace_scene_pack_ptr(h: u32) -> *const u8 {
    with_ptr_fn(h, |v, _| {
        if !v.trace_pack.is_empty() {
            v.trace_pack.as_ptr().cast()
        } else {
            core::ptr::null()
        }
    })
    .cast()
}

/// Byte length at [`house_trace_scene_pack_ptr`], or [`ERR_INDEX`] if not packed.
#[no_mangle]
pub extern "C" fn house_trace_scene_pack_len(h: u32) -> i32 {
    with_fn(h, |v, _| {
        if v.trace_pack.is_empty() {
            fail(
                ERR_INDEX,
                std::string::String::from("house trace scene not packed"),
            )
        } else {
            v.trace_pack.len() as i32
        }
    })
}

/// Packs the 28-float camera and environment uniform slice for WebGPU Photo
/// Mode on house handle `h` at `width × height` pixels using the player camera.
#[no_mangle]
pub extern "C" fn house_trace_camera(h: u32, width: u32, height: u32) -> i32 {
    with_dyn(h, &mut |v, _| {
        let aspect = f64::from(width.max(1)) / f64::from(height.max(1));
        v.trace_camera =
            pack_scene_camera_f32(&v.scene, v.player.eye(), v.player.view_projection(aspect));
        GPU_CAMERA_UNIFORM_FLOATS as i32
    })
}

/// Pointer to the 28 `f32` camera/environment scalars filled by
/// [`house_trace_camera`], or null if invalid.
#[no_mangle]
pub extern "C" fn house_trace_camera_ptr(h: u32) -> *const f32 {
    with_ptr_fn(h, |v, _| v.trace_camera.as_ptr().cast()).cast()
}

/// Evaluates one frame of the house view's automatic Photo Mode stillness gate
/// (`0` = moving, `1` = settling, `2` = ready), or `ERR_HANDLE`. In overhead
/// map debug mode the gate stays `0` so the map stays live.
#[no_mangle]
pub extern "C" fn house_photo_still(h: u32) -> i32 {
    with_fn(h, |v, _| {
        if v.mode == ViewMode::Map {
            v.photo_gate.reset();
            return PhotoPhase::Moving.code();
        }
        let (w, ht) = v.size;
        let aspect = f64::from(w.max(1)) / f64::from(ht.max(1));
        v.photo_gate
            .observe_scene(
                &v.scene,
                v.player.eye(),
                v.player.view_projection(aspect),
                v.scene_revision,
            )
            .code()
    })
}

/// Computes the reference-free sample-doubling relative luminance RMS noise
/// estimate from two interleaved linear HDR RGB float buffers (`half_ptr` at
/// `N` spp and `full_ptr` at `2N` spp, each `width * height * 3` `f32`s).
/// Returns a non-negative relative RMS value, or `-1.0` on invalid inputs.
#[no_mangle]
#[allow(clippy::not_unsafe_ptr_arg_deref)]
pub extern "C" fn house_photo_noise_estimate(
    half_ptr: *const f32,
    full_ptr: *const f32,
    width: u32,
    height: u32,
) -> f64 {
    let aligned = ((half_ptr as usize) | (full_ptr as usize)) & 3 == 0;
    let len = (width as usize)
        .checked_mul(height as usize)
        .and_then(|px| px.checked_mul(3));
    let Some(len) = len.filter(|&n| n > 0 && aligned && !half_ptr.is_null() && !full_ptr.is_null())
    else {
        return -1.0;
    };
    let half = unsafe { core::slice::from_raw_parts(half_ptr, len) };
    let full = unsafe { core::slice::from_raw_parts(full_ptr, len) };
    doubling_noise_estimate(half, full, width, height).unwrap_or(-1.0)
}

/// Target relative luminance RMS noise at which automatic Photo Mode stops
/// refining (`PHOTO_NOISE_TARGET`).
#[no_mangle]
pub extern "C" fn house_photo_noise_target() -> f64 {
    PHOTO_NOISE_TARGET
}

/// Hard sample-per-pixel cap for automatic Photo Mode (`PHOTO_MAX_SPP`).
#[no_mangle]
pub extern "C" fn house_photo_max_spp() -> u32 {
    PHOTO_MAX_SPP
}

#[cfg(test)]
mod tests {
    use simbiguity_render::trace::{WGPT_MAGIC, WGPT_REFIT_MAGIC};

    use super::*;
    use crate::house::{house_free, house_new, house_set_door};
    use crate::status::{ERR_HANDLE, OK};

    fn read_u32(buf: &[u8], off: usize) -> u32 {
        u32::from_le_bytes(buf[off..off + 4].try_into().unwrap())
    }

    /// House trace scene pack emits WGPT, an unchanged refit emits compact WGRF,
    /// closing a door triggers a topology WGPT rebuild, and freed handles fail.
    #[test]
    fn house_trace_scene_pack_and_refit_handle_motion_doors_and_errors() {
        let h = house_new();
        assert_ne!(h, 0);
        assert_eq!(house_trace_scene_pack_len(h), ERR_INDEX);
        assert!(house_trace_scene_pack_ptr(h).is_null());

        let full_len = house_trace_scene_pack(h);
        assert!(full_len > 80);
        assert_eq!(house_trace_scene_pack_len(h), full_len);
        let full = unsafe {
            core::slice::from_raw_parts(house_trace_scene_pack_ptr(h), full_len as usize)
        };
        assert_eq!(read_u32(full, 0), WGPT_MAGIC);

        let refit_len = house_trace_scene_refit(h);
        assert!(refit_len > 80 && refit_len < full_len);
        let refit = unsafe {
            core::slice::from_raw_parts(house_trace_scene_pack_ptr(h), refit_len as usize)
        };
        assert_eq!(read_u32(refit, 0), WGPT_REFIT_MAGIC);

        // Closing door 0 reveals its door leaf node, changing triangle topology -> WGPT rebuild.
        assert_eq!(house_set_door(h, 0, 0), OK);
        let closed_len = house_trace_scene_refit(h);
        assert!(closed_len > refit_len);
        let closed = unsafe {
            core::slice::from_raw_parts(house_trace_scene_pack_ptr(h), closed_len as usize)
        };
        assert_eq!(read_u32(closed, 0), WGPT_MAGIC);

        assert_eq!(house_free(h), OK);
        assert_eq!(house_trace_scene_pack(h), ERR_HANDLE);
        assert_eq!(house_trace_scene_refit(h), ERR_HANDLE);
        assert_eq!(house_trace_scene_pack_len(h), ERR_HANDLE);
        assert!(house_trace_scene_pack_ptr(h).is_null());
    }

    /// House trace camera, stillness gate (including Map debug override and door
    /// revision bump), and handle-free noise exports work end-to-end.
    #[test]
    fn house_trace_camera_photo_still_and_noise_exports() {
        use crate::house::{house_look, house_set_view};
        use simbiguity_render::trace::PHOTO_SETTLE_FRAMES;

        assert_eq!(house_photo_noise_target(), PHOTO_NOISE_TARGET);
        assert_eq!(house_photo_max_spp(), PHOTO_MAX_SPP);

        let half = [0.8f32; 4 * 4 * 3];
        let full = [0.84f32; 4 * 4 * 3];
        let est = house_photo_noise_estimate(half.as_ptr(), full.as_ptr(), 4, 4);
        assert!(est > 0.04 && est < 0.06, "unexpected house noise {est}");
        assert_eq!(
            house_photo_noise_estimate(core::ptr::null(), full.as_ptr(), 4, 4),
            -1.0
        );

        let h = house_new();
        assert_ne!(h, 0);
        let cam_len = house_trace_camera(h, 64, 40);
        assert_eq!(cam_len, GPU_CAMERA_UNIFORM_FLOATS as i32);
        let cam_ptr = house_trace_camera_ptr(h);
        assert!(!cam_ptr.is_null());
        let cam = unsafe { core::slice::from_raw_parts(cam_ptr, cam_len as usize) };
        assert!(cam[3] > 0.0 && cam[3].is_finite());

        for _ in 1..PHOTO_SETTLE_FRAMES {
            assert_eq!(house_photo_still(h), 1);
        }
        assert_eq!(house_photo_still(h), 2);
        assert_eq!(house_set_door(h, 0, 0), OK);
        assert_eq!(house_photo_still(h), 0);

        for _ in 0..PHOTO_SETTLE_FRAMES {
            house_photo_still(h);
        }
        assert_eq!(house_photo_still(h), 2);
        assert_eq!(house_look(h, 0.1, 0.0), OK);
        assert_eq!(house_photo_still(h), 0);

        // Overhead Map mode keeps photo_still at 0 (Moving).
        assert_eq!(house_set_view(h, 1), OK);
        for _ in 0..PHOTO_SETTLE_FRAMES {
            assert_eq!(house_photo_still(h), 0);
        }

        assert_eq!(house_free(h), OK);
        assert_eq!(house_trace_camera(h, 64, 40), ERR_HANDLE);
        assert!(house_trace_camera_ptr(h).is_null());
        assert_eq!(house_photo_still(h), ERR_HANDLE);
    }
}
