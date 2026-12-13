//! WebGPU `TraceScene` binary packing and CPU `PhotoRenderer` fallback FFI
//! exports for the flagship period room bridge.

use simbiguity_render::trace::{
    pack_scene_camera_f32, pack_trace_scene, GPU_CAMERA_UNIFORM_FLOATS,
};
use simbiguity_render::{PhotoRenderer, TraceScene};

use crate::status::{fail_str, ERR_INDEX, OK};

use super::{
    with_view_f64_0, with_view_i32_0, with_view_i32_f64, with_view_i32_u32_2, with_view_ptr_0,
};

/// Packs the active flagship room's [`TraceScene`] (reusing its BVH) into the
/// deterministic `WGPT` binary buffer and returns its byte length, or
/// [`crate::status::ERR_HANDLE`].
#[no_mangle]
pub extern "C" fn render_flagship_trace_scene_pack(handle: u32) -> i32 {
    with_view_i32_0(handle, |v| {
        let trace = TraceScene::from_scene(&v.room.scene);
        v.trace_pack = pack_trace_scene(&v.room.scene, &trace);
        v.trace_pack.len() as i32
    })
}

/// Pointer to the packed `WGPT` binary buffer produced by
/// [`render_flagship_trace_scene_pack`], or null if invalid / not packed.
#[no_mangle]
pub extern "C" fn render_flagship_trace_scene_pack_ptr(handle: u32) -> *const u8 {
    with_view_ptr_0(handle, |v| {
        if v.trace_pack.is_empty() {
            core::ptr::null()
        } else {
            v.trace_pack.as_ptr().cast()
        }
    })
    .cast()
}

/// Byte length of the packed `WGPT` buffer at
/// [`render_flagship_trace_scene_pack_ptr`], or [`ERR_INDEX`] if not packed.
#[no_mangle]
pub extern "C" fn render_flagship_trace_scene_pack_len(handle: u32) -> i32 {
    with_view_i32_0(handle, |v| {
        if v.trace_pack.is_empty() {
            fail_str(ERR_INDEX, "trace scene not packed")
        } else {
            v.trace_pack.len() as i32
        }
    })
}

/// Packs the 28-float camera and environment uniform slice for WebGPU Photo
/// Mode at `width × height` pixels. Returns [`GPU_CAMERA_UNIFORM_FLOATS`].
#[no_mangle]
pub extern "C" fn render_flagship_trace_camera(handle: u32, width: u32, height: u32) -> i32 {
    with_view_i32_u32_2(handle, width, height, |v, w, h| {
        let aspect = f64::from(w.max(1)) / f64::from(h.max(1));
        v.trace_camera = pack_scene_camera_f32(
            &v.room.scene,
            v.camera.eye(),
            v.camera.view_projection(aspect),
        );
        GPU_CAMERA_UNIFORM_FLOATS as i32
    })
}

/// Pointer to the 28 `f32` camera/environment scalars filled by
/// [`render_flagship_trace_camera`], or null if invalid.
#[no_mangle]
pub extern "C" fn render_flagship_trace_camera_ptr(handle: u32) -> *const f32 {
    with_view_ptr_0(handle, |v| v.trace_camera.as_ptr().cast()).cast()
}

/// Starts (or restarts) a CPU progressive [`PhotoRenderer`] fallback pass for
/// flagship handle `handle` at `width × height` pixels.
#[no_mangle]
pub extern "C" fn render_flagship_photo_begin(handle: u32, width: u32, height: u32) -> i32 {
    with_view_i32_u32_2(handle, width, height, |v, w, h| {
        let trace = TraceScene::from_scene(&v.room.scene);
        v.photo = Some(PhotoRenderer::new(trace, &v.camera, w, h));
        OK
    })
}

/// Advances the flagship CPU fallback photo within `budget_ms` ms, returning
/// the number of tiles traced or a negative error code.
#[no_mangle]
pub extern "C" fn render_flagship_photo_step(handle: u32, budget_ms: f64) -> i32 {
    with_view_i32_f64(handle, budget_ms, |v, budget| {
        let Some(photo) = v.photo.as_mut() else {
            return fail_str(ERR_INDEX, "photo not started");
        };
        #[cfg(not(target_arch = "wasm32"))]
        {
            let limit_ms = budget.clamp(0.1, 1000.0) * 0.85;
            let start = std::time::Instant::now();
            photo.step_until(|| start.elapsed().as_secs_f64() * 1000.0 < limit_ms) as i32
        }
        #[cfg(target_arch = "wasm32")]
        {
            let tiles = ((budget.max(0.0) * 1.5) as usize).clamp(1, 64);
            photo.step_tiles(tiles) as i32
        }
    })
}

/// Fractional samples-per-pixel accumulated by flagship CPU fallback photo, or
/// `-1.0` if inactive / invalid handle.
#[no_mangle]
pub extern "C" fn render_flagship_photo_progress(handle: u32) -> f64 {
    with_view_f64_0(handle, |v| {
        v.photo.as_ref().map_or(-1.0, PhotoRenderer::progress)
    })
}

/// Length in bytes (`width × height × 4`) of the flagship CPU photo pixel
/// buffer, or a negative error code.
#[no_mangle]
pub extern "C" fn render_flagship_photo_pixels_len(handle: u32) -> i32 {
    with_view_i32_0(handle, |v| match &v.photo {
        Some(p) => p.pixels().len() as i32,
        None => fail_str(ERR_INDEX, "photo not started"),
    })
}

/// Pointer to the flagship CPU photo RGBA8 buffer, or null if inactive.
#[no_mangle]
pub extern "C" fn render_flagship_photo_pixels_ptr(handle: u32) -> *const u8 {
    with_view_ptr_0(handle, |v| match &v.photo {
        Some(p) => p.pixels().as_ptr().cast(),
        None => core::ptr::null(),
    })
    .cast()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::flagship::{render_flagship_free, render_flagship_new_baked};
    use crate::status::ERR_HANDLE;
    use simbiguity_render::trace::WGPT_MAGIC;

    /// Verifies flagship trace scene pack and camera exports produce deterministic WGPT bytes and reject invalid handles.
    #[test]
    fn flagship_trace_pack_and_camera_exports_are_deterministic() {
        let h = render_flagship_new_baked(0, 0, 101);
        assert!(h > 0);
        assert_eq!(render_flagship_trace_scene_pack_len(h), ERR_INDEX);
        assert!(render_flagship_trace_scene_pack_ptr(h).is_null());

        let len1 = render_flagship_trace_scene_pack(h);
        assert!(len1 > 80);
        assert_eq!(render_flagship_trace_scene_pack_len(h), len1);
        let ptr1 = render_flagship_trace_scene_pack_ptr(h);
        assert!(!ptr1.is_null());
        let bytes1 = unsafe { core::slice::from_raw_parts(ptr1, len1 as usize) }.to_vec();
        let magic = u32::from_le_bytes(bytes1[0..4].try_into().unwrap());
        assert_eq!(magic, WGPT_MAGIC);

        let len2 = render_flagship_trace_scene_pack(h);
        assert_eq!(len1, len2);
        let bytes2 = unsafe {
            core::slice::from_raw_parts(render_flagship_trace_scene_pack_ptr(h), len2 as usize)
        };
        assert_eq!(bytes1.as_slice(), bytes2);

        let cam_len = render_flagship_trace_camera(h, 64, 40);
        assert_eq!(cam_len, GPU_CAMERA_UNIFORM_FLOATS as i32);
        let cam_ptr = render_flagship_trace_camera_ptr(h);
        assert!(!cam_ptr.is_null());
        let cam = unsafe { core::slice::from_raw_parts(cam_ptr, cam_len as usize) };
        assert!(
            cam[3] > 0.0 && cam[3].is_finite(),
            "exposure_scale must be finite positive"
        );

        assert_eq!(render_flagship_free(h), OK);
        assert_eq!(render_flagship_trace_scene_pack(h), ERR_HANDLE);
        assert_eq!(render_flagship_trace_scene_pack_len(h), ERR_HANDLE);
        assert!(render_flagship_trace_scene_pack_ptr(h).is_null());
        assert_eq!(render_flagship_trace_camera(h, 64, 40), ERR_HANDLE);
        assert!(render_flagship_trace_camera_ptr(h).is_null());
    }

    /// Verifies flagship CPU fallback photo FFI handles unstarted errors, progressive tile stepping, pixel readback, and freed handles.
    #[test]
    fn flagship_cpu_photo_fallback_exports_step_and_guard_errors() {
        let h = render_flagship_new_baked(0, 0, 101);
        assert!(h > 0);
        assert_eq!(render_flagship_photo_step(h, 10.0), ERR_INDEX);
        assert_eq!(render_flagship_photo_pixels_len(h), ERR_INDEX);
        assert!(render_flagship_photo_pixels_ptr(h).is_null());
        assert_eq!(render_flagship_photo_progress(h), -1.0);

        assert_eq!(render_flagship_photo_begin(h, 8, 6), OK);
        assert_eq!(render_flagship_photo_pixels_len(h), 8 * 6 * 4);
        assert!(!render_flagship_photo_pixels_ptr(h).is_null());
        let tiles = render_flagship_photo_step(h, 50.0);
        assert!(tiles > 0);
        assert!(render_flagship_photo_progress(h) > 0.0);

        assert_eq!(render_flagship_free(h), OK);
        assert_eq!(render_flagship_photo_begin(h, 8, 6), ERR_HANDLE);
        assert_eq!(render_flagship_photo_step(h, 10.0), ERR_HANDLE);
        assert_eq!(render_flagship_photo_pixels_len(h), ERR_HANDLE);
        assert!(render_flagship_photo_pixels_ptr(h).is_null());
        assert_eq!(render_flagship_photo_progress(h), -1.0);
    }
}
