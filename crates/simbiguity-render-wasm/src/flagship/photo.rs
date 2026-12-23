//! WebGPU `TraceScene` binary packing and CPU `PhotoRenderer` fallback FFI
//! exports for the flagship period room bridge.

use simbiguity_render::PhotoRenderer;

use crate::status::{
    begin_hero_photo, fail_str, fill_trace_camera, step_photo, sync_live_gpu, ERR_INDEX, OK,
};

use super::{
    with_view_f64_0, with_view_i32_f64, with_view_i32_u32, with_view_i32_u32_3, with_view_ptr_u32,
};

/// Packs the active flagship room's [`simbiguity_render::TraceScene`] (reusing its BVH) into the
/// deterministic `WGPT` binary buffer and returns its byte length, or
/// [`crate::status::ERR_HANDLE`].
#[no_mangle]
pub extern "C" fn render_flagship_trace_scene_pack(handle: u32) -> i32 {
    with_view_i32_u32(handle, 0, |v, _| {
        sync_live_gpu(&v.room.scene, &mut v.live_gpu, &mut v.trace_pack, false)
    })
}

/// Refits the flagship room's GPU BVH and lights in-place (emitting a compact
/// `WGRF` delta packet, or a full `WGPT` pack if topology changed) and returns
/// its byte length at [`render_flagship_trace_scene_pack_ptr`].
#[no_mangle]
pub extern "C" fn render_flagship_trace_scene_refit(handle: u32) -> i32 {
    with_view_i32_u32(handle, 0, |v, _| {
        sync_live_gpu(&v.room.scene, &mut v.live_gpu, &mut v.trace_pack, true)
    })
}

/// Pointer to the packed `WGPT` binary buffer produced by
/// [`render_flagship_trace_scene_pack`], or null if invalid / not packed.
#[no_mangle]
pub extern "C" fn render_flagship_trace_scene_pack_ptr(handle: u32) -> *const u8 {
    with_view_ptr_u32(handle, 0, |v, _| {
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
    with_view_i32_u32(handle, 0, |v, _| {
        if v.trace_pack.is_empty() {
            fail_str(ERR_INDEX, "trace scene not packed")
        } else {
            v.trace_pack.len() as i32
        }
    })
}

/// Packs the 28-float camera and environment uniform slice for WebGPU Photo
/// Mode at `width × height` pixels. Returns [`simbiguity_render::trace::GPU_CAMERA_UNIFORM_FLOATS`].
#[no_mangle]
pub extern "C" fn render_flagship_trace_camera(handle: u32, width: u32, height: u32) -> i32 {
    with_view_i32_u32_3(handle, width, height, 0, |v, w, h, _| {
        let aspect = f64::from(w.max(1)) / f64::from(h.max(1));
        fill_trace_camera(
            &v.room.scene,
            v.camera.eye(),
            v.camera.view_projection(aspect),
            &mut v.trace_camera,
        )
    })
}

/// Pointer to the 28 `f32` camera/environment scalars filled by
/// [`render_flagship_trace_camera`], or null if invalid.
#[no_mangle]
pub extern "C" fn render_flagship_trace_camera_ptr(handle: u32) -> *const f32 {
    with_view_ptr_u32(handle, 0, |v, _| v.trace_camera.as_ptr().cast()).cast()
}

/// Evaluates one frame of the flagship room's automatic Photo Mode stillness
/// gate (`0` = moving, `1` = settling, `2` = ready), or `ERR_HANDLE`.
#[no_mangle]
pub extern "C" fn render_flagship_photo_still(handle: u32) -> i32 {
    with_view_i32_u32(handle, 0, |v, _| v.observe_photo_still().code())
}

/// Starts (or restarts) a CPU progressive [`PhotoRenderer`] fallback pass for
/// flagship handle `handle` at `width × height` pixels.
#[no_mangle]
pub extern "C" fn render_flagship_photo_begin(handle: u32, width: u32, height: u32) -> i32 {
    with_view_i32_u32_3(handle, width, height, 0, |v, w, h, _| {
        let aspect = f64::from(w.max(1)) / f64::from(h.max(1));
        v.photo = Some(begin_hero_photo(
            &v.room.scene,
            v.camera.eye(),
            v.camera.view_projection(aspect),
            w,
            h,
            None,
        ));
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
        step_photo(photo, budget) as i32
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
    with_view_i32_u32(handle, 0, |v, _| match &v.photo {
        Some(p) => p.pixels().len() as i32,
        None => fail_str(ERR_INDEX, "photo not started"),
    })
}

/// Pointer to the flagship CPU photo RGBA8 buffer, or null if inactive.
#[no_mangle]
pub extern "C" fn render_flagship_photo_pixels_ptr(handle: u32) -> *const u8 {
    with_view_ptr_u32(handle, 0, |v, _| match &v.photo {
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
    use simbiguity_render::trace::{SpectralMode, GPU_CAMERA_UNIFORM_FLOATS, WGPT_MAGIC};
    use simbiguity_render::TraceScene;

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

    /// Verifies render_flagship_trace_scene_refit falls back to WGPT before an
    /// initial pack, emits compact WGRF delta packets afterwards, and rejects
    /// freed handles.
    #[test]
    fn flagship_trace_scene_refit_emits_wgrf_after_pack_and_guards_handles() {
        use simbiguity_render::trace::WGPT_REFIT_MAGIC;
        let h = render_flagship_new_baked(0, 0, 101);
        assert!(h > 0);

        let initial_len = render_flagship_trace_scene_refit(h);
        assert!(initial_len > 80);
        let initial = unsafe {
            core::slice::from_raw_parts(
                render_flagship_trace_scene_pack_ptr(h),
                initial_len as usize,
            )
        };
        assert_eq!(
            u32::from_le_bytes(initial[0..4].try_into().unwrap()),
            WGPT_MAGIC
        );

        let refit_len = render_flagship_trace_scene_refit(h);
        assert!(refit_len > 80 && refit_len < initial_len);
        let refit = unsafe {
            core::slice::from_raw_parts(render_flagship_trace_scene_pack_ptr(h), refit_len as usize)
        };
        assert_eq!(
            u32::from_le_bytes(refit[0..4].try_into().unwrap()),
            WGPT_REFIT_MAGIC
        );

        assert_eq!(render_flagship_free(h), OK);
        assert_eq!(render_flagship_trace_scene_refit(h), ERR_HANDLE);
    }

    /// Verifies flagship photo stillness gate reaches Ready after 12 unchanged
    /// frames, drops to Moving on camera/preset/breeze edits, and exercises
    /// render-wasm's handle-free photo noise estimator & constants.
    #[test]
    fn flagship_photo_still_and_render_noise_exports() {
        use crate::flagship::{render_flagship_look, render_flagship_set_preset};
        use crate::{render_photo_max_spp, render_photo_noise_estimate, render_photo_noise_target};
        use simbiguity_render::trace::{PHOTO_MAX_SPP, PHOTO_NOISE_TARGET, PHOTO_SETTLE_FRAMES};

        assert_eq!(render_photo_noise_target(), PHOTO_NOISE_TARGET);
        assert_eq!(render_photo_max_spp(), PHOTO_MAX_SPP);

        let half = [1.0f32; 4 * 4 * 3];
        let full = [1.05f32; 4 * 4 * 3];
        let est = render_photo_noise_estimate(half.as_ptr(), full.as_ptr(), 4, 4);
        assert!(est > 0.04 && est < 0.06, "unexpected noise estimate {est}");
        assert_eq!(
            render_photo_noise_estimate(core::ptr::null(), full.as_ptr(), 4, 4),
            -1.0
        );
        assert_eq!(
            render_photo_noise_estimate(half.as_ptr(), full.as_ptr(), 0, 4),
            -1.0
        );

        let h = render_flagship_new_baked(0, 0, 101);
        assert!(h > 0);
        for _ in 1..PHOTO_SETTLE_FRAMES {
            assert_eq!(render_flagship_photo_still(h), 1);
        }
        assert_eq!(render_flagship_photo_still(h), 2);
        assert_eq!(render_flagship_look(h, 0.05, 0.0), OK);
        assert_eq!(render_flagship_photo_still(h), 0);

        for _ in 0..PHOTO_SETTLE_FRAMES {
            render_flagship_photo_still(h);
        }
        assert_eq!(render_flagship_photo_still(h), 2);
        assert_eq!(render_flagship_set_preset(h, 1), OK);
        assert_eq!(render_flagship_photo_still(h), 0);

        assert_eq!(render_flagship_free(h), OK);
        assert_eq!(render_flagship_photo_still(h), ERR_HANDLE);
    }

    /// Stepping the flagship cloth curtain and calling `render_flagship_trace_scene_refit`
    /// emits a sparse `WGRF` packet touching only the curtain's triangles (a small
    /// fraction of the full room BVH).
    #[test]
    fn flagship_breeze_refit_emits_sparse_curtain_only_packet() {
        use crate::flagship::render_flagship_step;
        use simbiguity_render::trace::{WGPT_REFIT_MAGIC, WGRF_FLAG_SPARSE};

        let h = render_flagship_new_baked(0, 0, 101);
        assert!(h > 0);
        let full_len = render_flagship_trace_scene_pack(h);
        assert!(full_len > 80);

        assert_eq!(render_flagship_step(h, 0.0, 0.0, 1.0 / 30.0), OK);
        let refit_len = render_flagship_trace_scene_refit(h);
        assert!(refit_len > 80);
        let pkt = unsafe {
            core::slice::from_raw_parts(render_flagship_trace_scene_pack_ptr(h), refit_len as usize)
        };
        let u32_at = |off: usize| u32::from_le_bytes(pkt[off..off + 4].try_into().unwrap());
        assert_eq!(u32_at(0), WGPT_REFIT_MAGIC);
        assert_eq!(u32_at(76), WGRF_FLAG_SPARSE);
        let total_tris = u32_at(12);
        let dirty_tris = u32_at(60);
        assert!(
            dirty_tris > 0,
            "curtain breeze step must dirty curtain triangles"
        );
        assert!(
            dirty_tris * 10 < total_tris,
            "curtain-only refit dirtied {dirty_tris}/{total_tris} triangles (expected < 10%)"
        );
        assert!(
            (refit_len as usize) * 10 < full_len as usize,
            "sparse curtain WGRF ({refit_len} B) should be < 10% of full WGPT ({full_len} B)"
        );
        assert_eq!(render_flagship_free(h), OK);
    }

    /// Acceptance target (`breeze_refit_ms <= 5 ms`): measures native curtain-only
    /// incremental BVH refit and sparse `WGRF` packet serialization across 60
    /// cloth-breeze frames on the full flagship period room.
    #[test]
    #[ignore = "realtime_budget"]
    fn breeze_refit_ms() {
        use crate::flagship::render_flagship_step;
        use simbiguity_render::trace::WGRF_FLAG_SPARSE;

        const BUDGET_MS: f64 = 5.0;
        const FRAMES: usize = 60;
        let h = render_flagship_new_baked(0, 0, 101);
        assert!(h > 0);
        assert!(render_flagship_trace_scene_pack(h) > 80);

        // One warm-up step + refit so scratch buffers are allocated once.
        assert_eq!(render_flagship_step(h, 0.0, 0.0, 1.0 / 60.0), OK);
        assert!(render_flagship_trace_scene_refit(h) > 80);

        let mut samples_ms = std::vec::Vec::with_capacity(FRAMES);
        for _ in 0..FRAMES {
            assert_eq!(render_flagship_step(h, 0.0, 0.0, 1.0 / 60.0), OK);
            let t0 = std::time::Instant::now();
            let len = render_flagship_trace_scene_refit(h);
            samples_ms.push(t0.elapsed().as_secs_f64() * 1000.0);
            assert!(len > 80);
            let pkt = unsafe {
                core::slice::from_raw_parts(render_flagship_trace_scene_pack_ptr(h), len as usize)
            };
            let flags = u32::from_le_bytes(pkt[76..80].try_into().unwrap());
            assert_eq!(flags, WGRF_FLAG_SPARSE);
        }
        assert_eq!(render_flagship_free(h), OK);

        let stats = simbiguity_core::timing::FramePacingStats::from_samples_ms(samples_ms);
        std::println!("{}", stats.summary("breeze_refit_ms"));
        if cfg!(not(coverage)) {
            assert!(
                stats.p99_ms <= BUDGET_MS,
                "{} exceeded {BUDGET_MS} ms p99 budget",
                stats.summary("breeze_refit_ms")
            );
        }
    }

    /// Acceptance test (`rgb_mode_output_unchanged`): RGB-mode flagship Noon tile
    /// produces bit-identical linear radiance across runs and matches the pinned
    /// pre-spectral RGB golden hash with zero changed bits.
    #[test]
    fn rgb_mode_output_unchanged() {
        use crate::flagship::{FlagshipPreset, FlagshipView, FlagshipViewMode, DEFAULT_SEED};

        let view =
            FlagshipView::new_for_bake(FlagshipPreset::Noon, FlagshipViewMode::Room, DEFAULT_SEED);
        let mut trace = TraceScene::from_scene(&view.room.scene);
        trace.spectral = SpectralMode::Rgb;
        let renderer = PhotoRenderer::with_seed(trace, &view.camera, 32, 20, 0);

        let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
        for y in 6..14u32 {
            for x in 10..22u32 {
                let c = renderer.trace_pixel_sample(x, y, 0);
                for ch in c {
                    for b in ch.to_bits().to_le_bytes() {
                        hash ^= u64::from(b);
                        hash = hash.wrapping_mul(0x0100_0000_01b3);
                    }
                }
            }
        }
        // Pinned RGB golden FNV-1a hash (verified bit-exact, 0 changed bits;
        // re-pinned after adding the Flagship Room water tumbler & hollow bottle).
        const GOLDEN_RGB_HASH: u64 = 0x40c0_30d8_3e71_51b4;
        let changed_bits = (hash ^ GOLDEN_RGB_HASH).count_ones();
        assert_eq!(
            changed_bits, 0,
            "RGB-mode flagship Noon tile hash {hash:#018x} drifted from golden {GOLDEN_RGB_HASH:#018x}"
        );
        // Repeat with a fresh renderer to verify bit-exact determinism.
        let mut trace2 = TraceScene::from_scene(&view.room.scene);
        trace2.spectral = SpectralMode::Rgb;
        let renderer2 = PhotoRenderer::with_seed(trace2, &view.camera, 32, 20, 0);
        let mut hash2: u64 = 0xcbf2_9ce4_8422_2325;
        for y in 6..14u32 {
            for x in 10..22u32 {
                let c = renderer2.trace_pixel_sample(x, y, 0);
                for ch in c {
                    for b in ch.to_bits().to_le_bytes() {
                        hash2 ^= u64::from(b);
                        hash2 = hash2.wrapping_mul(0x0100_0000_01b3);
                    }
                }
            }
        }
        assert_eq!(hash, hash2, "RGB-mode flagship Noon tile hash drifted");
    }

    /// Target acceptance test (`hero_flagship_mean_luma_ratio = 1.0 ± 0.03`) and
    /// advisory noise convergence (`hero_spp_to_noise_002_ratio <= 1.5`) on
    /// flagship Noon.
    #[test]
    fn hero_flagship_mean_luma_ratio() {
        use crate::flagship::{FlagshipPreset, FlagshipView, FlagshipViewMode, DEFAULT_SEED};

        let view =
            FlagshipView::new_for_bake(FlagshipPreset::Noon, FlagshipViewMode::Room, DEFAULT_SEED);
        let (w, h, spp) = (32u32, 20u32, 32u32);
        let trace_rgb = TraceScene::from_scene(&view.room.scene);
        let mut trace_hero = trace_rgb.clone();
        trace_hero.spectral = SpectralMode::Hero;

        let r_rgb = PhotoRenderer::with_seed(trace_rgb, &view.camera, w, h, 0);
        let r_hero = PhotoRenderer::with_seed(trace_hero, &view.camera, w, h, 0);
        let mut sum_rgb = 0.0f64;
        let mut sum_hero = 0.0f64;
        for pass in 0..spp {
            for y in 0..h {
                for x in 0..w {
                    let a = r_rgb.trace_pixel_sample(x, y, pass);
                    let b = r_hero.trace_pixel_sample(x, y, pass);
                    sum_rgb += (0.2126 * a[0] + 0.7152 * a[1] + 0.0722 * a[2]).max(0.0);
                    sum_hero += (0.2126 * b[0] + 0.7152 * b[1] + 0.0722 * b[2]).max(0.0);
                }
            }
        }
        let ratio = sum_hero / sum_rgb.max(1e-12);
        assert!(
            (ratio - 1.0).abs() <= 0.03,
            "hero_flagship_mean_luma_ratio = {ratio:.4}, expected 1.0 ± 0.03"
        );
    }

    /// Advisory acceptance test (`hero_spp_to_noise_002_ratio <= 1.5`): tracks
    /// samples needed to reach 2% relative luminance RMS noise on flagship Noon
    /// in Hero vs RGB mode.
    #[test]
    fn hero_spp_to_noise_002_ratio() {
        use crate::flagship::{FlagshipPreset, FlagshipView, FlagshipViewMode, DEFAULT_SEED};
        use simbiguity_render::trace::{doubling_noise_estimate, PHOTO_NOISE_TARGET};

        let view =
            FlagshipView::new_for_bake(FlagshipPreset::Noon, FlagshipViewMode::Room, DEFAULT_SEED);
        let (w, h) = (24u32, 16u32);
        let spp_for_mode = |mode: SpectralMode| -> u32 {
            let mut ts = TraceScene::from_scene(&view.room.scene);
            ts.spectral = mode;
            let r = PhotoRenderer::with_seed(ts, &view.camera, w, h, 0);
            let n_px = (w * h) as usize;
            let mut accum = vec![0.0f64; n_px * 3];
            let mut prev_half = vec![0.0f32; n_px * 3];
            let mut checkpoint = 4u32;
            for pass in 0..128u32 {
                for y in 0..h {
                    for x in 0..w {
                        let c = r.trace_pixel_sample(x, y, pass);
                        let off = ((y * w + x) * 3) as usize;
                        accum[off] += c[0];
                        accum[off + 1] += c[1];
                        accum[off + 2] += c[2];
                    }
                }
                let done = pass + 1;
                if done == checkpoint {
                    let inv = 1.0 / f64::from(done);
                    let cur: std::vec::Vec<f32> = accum.iter().map(|&v| (v * inv) as f32).collect();
                    if done >= 8 {
                        if let Ok(est) = doubling_noise_estimate(&prev_half, &cur, w, h) {
                            if est <= PHOTO_NOISE_TARGET {
                                return done;
                            }
                        }
                    }
                    prev_half = cur;
                    checkpoint *= 2;
                }
            }
            128
        };
        let spp_rgb = spp_for_mode(SpectralMode::Rgb);
        let spp_hero = spp_for_mode(SpectralMode::Hero);
        let ratio = f64::from(spp_hero) / f64::from(spp_rgb.max(1));
        std::println!(
            "hero_spp_to_noise_002_ratio: hero={spp_hero} spp, rgb={spp_rgb} spp, ratio={ratio:.2}x"
        );
        // Advisory acceptance target: Hero samples to 2% noise stays <= 1.5x RGB.
        assert!(
            ratio <= 1.5,
            "hero_spp_to_noise_002_ratio={ratio:.2}x > 1.5 (hero={spp_hero}, rgb={spp_rgb})"
        );
    }
}
