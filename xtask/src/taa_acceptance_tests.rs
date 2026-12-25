//! Acceptance tests pinning all three targets from the TAA + temporal upscaler plan:
//! - `taa_still_camera_stability` (<= 0.01 mean frame-to-frame change on flagship room)
//! - `upscaled_67pct_vs_native_flip` (<= 0.03 FLIP of 67% temporal-upscaled frame vs native)
//! - `taa_ghosting_on_moving_object` (<= 2 frames until moved object's trail fades below 1%)

use std::fs;

use simbiguity_math::{float, Mat4, Vec3};
use simbiguity_reference::{flip, RgbImage};
use simbiguity_render::taa::{
    jitter_phase_count, rcas_sharpen, resolve_frame, sample_bilinear_rgb, sample_catmull_rom,
    sharpen_strength_for_scale, velocity_history_weight, TaaHistory, TaaResolveInputs,
    TaaResolveParams, DEFAULT_SHARPEN_NATIVE, UPSCALER_QUALITY_SCALE, VELOCITY_FEEDBACK_MAX_BLEND,
};
use simbiguity_render::tonemap::{srgb_encode, tonemap};
use simbiguity_render::FirstPersonCamera;

use crate::realism_builders::demo_capture_spec;
use crate::realism_gpu::{capture_demo_gpu, GpuCaptureOptions};

fn linear_to_rgb_image(pixels: &[[f32; 3]], width: usize, height: usize) -> RgbImage {
    let mut rgba = Vec::with_capacity(width * height * 4);
    for p in pixels {
        let tm = tonemap([f64::from(p[0]), f64::from(p[1]), f64::from(p[2])]);
        for c in tm {
            rgba.push((srgb_encode(c).clamp(0.0, 1.0) * 255.0).round() as u8);
        }
        rgba.push(255);
    }
    RgbImage::from_rgba8(width as u32, height as u32, &rgba)
}

/// Evaluates an analytic architectural scene (vertical balusters, oblique handrail,
/// soft wall lighting gradient, and thin horizontal wire) at continuous UV `(u, v)`.
fn sample_architectural_scene(u: f64, v: f64) -> [f32; 3] {
    // Soft lit plaster wall with horizontal and vertical shading.
    let mut col = [
        0.18 + 0.22 * (1.0 - v) + 0.08 * float::sin(u * core::f64::consts::PI),
        0.17 + 0.20 * (1.0 - v) + 0.06 * float::cos(u * core::f64::consts::TAU),
        0.16 + 0.16 * (1.0 - v),
    ];
    // Thin architectural balusters (smooth sub-pixel profile, ~1.8 native pixels wide).
    let period = 1.0 / 9.0;
    let phase = (u % period) / period;
    let d_baluster = (phase - 0.5).abs();
    let baluster = ((0.11 - d_baluster) / 0.04).clamp(0.0, 1.0);
    if v > 0.15 && v < 0.82 && baluster > 0.0 {
        col[0] = col[0] * (1.0 - baluster) + 0.72 * baluster;
        col[1] = col[1] * (1.0 - baluster) + 0.70 * baluster;
        col[2] = col[2] * (1.0 - baluster) + 0.66 * baluster;
    }
    // Oblique oak handrail crossing the balusters.
    let rail_v = 0.28 + 0.36 * u;
    let rail = ((0.032 - (v - rail_v).abs()) / 0.014).clamp(0.0, 1.0);
    if rail > 0.0 {
        col[0] = col[0] * (1.0 - rail) + 0.42 * rail;
        col[1] = col[1] * (1.0 - rail) + 0.24 * rail;
        col[2] = col[2] * (1.0 - rail) + 0.11 * rail;
    }
    // Taut horizontal tension wire near lower third.
    let wire = ((0.015 - (v - 0.72).abs()) / 0.008).clamp(0.0, 1.0);
    if wire > 0.0 {
        col[0] = col[0] * (1.0 - wire) + 0.55 * wire;
        col[1] = col[1] * (1.0 - wire) + 0.58 * wire;
        col[2] = col[2] * (1.0 - wire) + 0.64 * wire;
    }
    [col[0] as f32, col[1] as f32, col[2] as f32]
}

fn render_accumulated_scene(
    rw: usize,
    rh: usize,
    dw: usize,
    dh: usize,
    frames: usize,
    sharpen: f32,
) -> (RgbImage, Vec<[f32; 3]>) {
    let mut history = vec![[0.0f32; 3]; dw * dh];
    let mut hist_depth = vec![4.0f32; dw * dh];
    let depth = vec![0.5f32; rw * rh];
    let mut taa = TaaHistory::new();
    let vp = Mat4::IDENTITY;
    let mut last_raw = Vec::new();
    for _ in 0..frames {
        let f = taa.begin_scaled(&vp, rw as u32, rh as u32, dw as u32, dh as u32);
        let mut cur = Vec::with_capacity(rw * rh);
        for y in 0..rh {
            for x in 0..rw {
                let u = (x as f64 + 0.5 - f64::from(f.jitter[0])) / rw as f64;
                let v = (y as f64 + 0.5 - f64::from(f.jitter[1])) / rh as f64;
                cur.push(sample_architectural_scene(
                    u.clamp(0.0, 1.0),
                    v.clamp(0.0, 1.0),
                ));
            }
        }
        let out = resolve_frame(
            &TaaResolveInputs {
                current: &cur,
                depth: &depth,
                velocity: None,
                history: &history,
                history_depth: Some(&hist_depth),
                render_width: rw,
                render_height: rh,
                display_width: dw,
                display_height: dh,
            },
            &TaaResolveParams {
                blend: f.blend,
                jitter: f.jitter,
                reproject: f.reproject,
                use_velocity: false,
                depth_proj: [0.0, 0.0],
            },
        );
        history = out.color;
        hist_depth = out.depth;
        last_raw = cur;
    }
    let sharpened = rcas_sharpen(&history, dw, dh, sharpen);
    (linear_to_rgb_image(&sharpened, dw, dh), last_raw)
}

/// Target acceptance test (`taa_still_camera_stability <= 0.01`):
/// captures live headless-Chromium GPU frames of the flagship period room
/// (`/demos/flagship-room/#preset=noon`) with the upgraded TAA + RCAS shaders
/// and verifies mean frame-to-frame change stays at or below `0.01`.
#[test]
#[ignore = "xtask_browser"]
fn taa_still_camera_stability() {
    let _heavy = crate::test_support::shared_heavy_cpu();
    let root = crate::paths::repo_root();
    let spec = demo_capture_spec("flagship-room").expect("flagship-room capture spec");
    let dir = std::env::temp_dir().join(format!(
        "simbiguity-taa-stability-test-{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&dir);
    let opts = GpuCaptureOptions {
        width: 160,
        height: 100,
        samples: 2,
        seed: 0,
        settle_frames: 12,
        stability_frames: 4,
        demo: Some("flagship-room".into()),
        out_dir: Some(dir.clone()),
        ..GpuCaptureOptions::default()
    };
    let gpu = capture_demo_gpu(&root, &spec, &opts)
        .expect("headless-Chromium GPU capture must succeed for flagship-room");
    let _ = fs::remove_dir_all(&dir);

    assert!(gpu.still_frames.len() >= 4);
    assert!(
        gpu.temporal_stability <= 0.01,
        "flagship-room taa_still_camera_stability {:.5} exceeded 0.01",
        gpu.temporal_stability
    );
}

/// Target acceptance test (`upscaled_67pct_vs_native_flip <= 0.03`):
/// accumulates jittered 67 % internal frames through `resolve_frame` +
/// `rcas_sharpen` into native display resolution and verifies perceptual FLIP
/// against the native 100 % TAA reference stays <= 0.03 while beating plain
/// bilinear upscaling.
#[test]
fn upscaled_67pct_vs_native_flip() {
    let (dw, dh) = (96usize, 60usize);
    let (rw, rh) = (
        ((dw as f64) * UPSCALER_QUALITY_SCALE).round() as usize,
        ((dh as f64) * UPSCALER_QUALITY_SCALE).round() as usize,
    );
    let native_frames = jitter_phase_count(dw as u32, dw as u32) as usize;
    let upscale_frames = jitter_phase_count(rw as u32, dw as u32) as usize;

    let (native_img, _) =
        render_accumulated_scene(dw, dh, dw, dh, native_frames, DEFAULT_SHARPEN_NATIVE);
    let (upscaled_img, last_low) = render_accumulated_scene(
        rw,
        rh,
        dw,
        dh,
        upscale_frames,
        sharpen_strength_for_scale(UPSCALER_QUALITY_SCALE),
    );

    let (upscaled_flip, _) = flip(&native_img, &upscaled_img);
    assert!(
        upscaled_flip <= 0.03,
        "upscaled_67pct_vs_native_flip {upscaled_flip:.5} exceeded 0.03"
    );

    // Confirm temporal reconstruction beats single-frame bilinear upscaling.
    let mut bilinear = Vec::with_capacity(dw * dh);
    for y in 0..dh {
        for x in 0..dw {
            let uv = [(x as f32 + 0.5) / dw as f32, (y as f32 + 0.5) / dh as f32];
            bilinear.push(sample_bilinear_rgb(&last_low, rw, rh, uv));
        }
    }
    let bilinear_img = linear_to_rgb_image(&bilinear, dw, dh);
    let (bilinear_flip, _) = flip(&native_img, &bilinear_img);
    assert!(
        upscaled_flip < bilinear_flip,
        "temporal upscaler FLIP ({upscaled_flip:.5}) must beat bilinear ({bilinear_flip:.5})"
    );
}

/// Target acceptance test (`taa_ghosting_on_moving_object <= 2 frames`):
/// moves a bright foreground object across a contrasting background with exact
/// linear-depth disocclusion and per-pixel velocity vectors, verifying that
/// every uncovered trail pixel fades below 1 % residual error within <= 2 frames.
#[test]
fn taa_ghosting_on_moving_object() {
    let (w, h) = (32usize, 16usize);
    let proj = Mat4::perspective(1.0, 2.0, 0.1, 100.0);
    let depth_proj = [proj.m[10] as f32, proj.m[14] as f32];
    let z_to_d01 = |z: f64| -> f32 {
        let cz = proj.m[10] * (-z) + proj.m[14];
        let cw = proj.m[11] * (-z);
        ((cz / cw) * 0.5 + 0.5) as f32
    };
    let bg_color = [0.16f32, 0.22, 0.30];
    let fg_color = [0.95f32, 0.72, 0.25];
    let bg_d01 = z_to_d01(8.0);
    let fg_d01 = z_to_d01(2.0);
    let radius = 3.0f32;
    let speed_px = 5.0f32;

    let render_ball_frame = |cx: f32, prev_cx: f32| {
        let mut color = vec![bg_color; w * h];
        let mut depth = vec![bg_d01; w * h];
        let mut vel = vec![[0.0f32, 0.0f32]; w * h];
        let vx = (cx - prev_cx) / w as f32;
        for y in 0..h {
            for x in 0..w {
                let dx = (x as f32 + 0.5) - cx;
                let dy = (y as f32 + 0.5) - (h as f32 * 0.5);
                if dx * dx + dy * dy <= radius * radius {
                    color[y * w + x] = fg_color;
                    depth[y * w + x] = fg_d01;
                    vel[y * w + x] = [vx, 0.0];
                }
            }
        }
        (color, depth, vel)
    };

    let mut history = vec![bg_color; w * h];
    let mut hist_depth = vec![8.0f32; w * h];
    let mut taa = TaaHistory::new();
    let vp = Mat4::IDENTITY;

    // Settle the ball at x = 10 for 4 frames so history strongly holds the foreground colour.
    let start_cx = 10.0f32;
    for _ in 0..4 {
        let f = taa.begin(&vp, w as u32, h as u32);
        let (cur, dep, vel) = render_ball_frame(start_cx, start_cx);
        let out = resolve_frame(
            &TaaResolveInputs {
                current: &cur,
                depth: &dep,
                velocity: Some(&vel),
                history: &history,
                history_depth: Some(&hist_depth),
                render_width: w,
                render_height: h,
                display_width: w,
                display_height: h,
            },
            &TaaResolveParams {
                blend: f.blend,
                jitter: f.jitter,
                reproject: f.reproject,
                use_velocity: true,
                depth_proj,
            },
        );
        history = out.color;
        hist_depth = out.depth;
    }

    // Track pixels originally occupied by the foreground ball, then advance it across the frame.
    let mut prev_cx = start_cx;
    let mut frames_to_clear: Option<u32> = None;
    for step in 1..=4u32 {
        let cx = start_cx + speed_px * step as f32;
        let f = taa.begin(&vp, w as u32, h as u32);
        let (cur, dep, vel) = render_ball_frame(cx, prev_cx);
        let out = resolve_frame(
            &TaaResolveInputs {
                current: &cur,
                depth: &dep,
                velocity: Some(&vel),
                history: &history,
                history_depth: Some(&hist_depth),
                render_width: w,
                render_height: h,
                display_width: w,
                display_height: h,
            },
            &TaaResolveParams {
                blend: f.blend,
                jitter: f.jitter,
                reproject: f.reproject,
                use_velocity: true,
                depth_proj,
            },
        );
        history = out.color;
        hist_depth = out.depth;
        prev_cx = cx;

        // Measure max residual ghost error over the original ball footprint now uncovered.
        let mut max_trail_err = 0.0f32;
        for y in 0..h {
            for x in 0..w {
                let d0x = (x as f32 + 0.5) - start_cx;
                let d0y = (y as f32 + 0.5) - (h as f32 * 0.5);
                let d1x = (x as f32 + 0.5) - cx;
                let d1y = (y as f32 + 0.5) - (h as f32 * 0.5);
                if d0x * d0x + d0y * d0y <= radius * radius
                    && d1x * d1x + d1y * d1y > (radius + 1.0) * (radius + 1.0)
                {
                    let px = history[y * w + x];
                    for k in 0..3 {
                        max_trail_err = max_trail_err.max((px[k] - bg_color[k]).abs());
                    }
                }
            }
        }
        if max_trail_err < 0.01 && frames_to_clear.is_none() {
            frames_to_clear = Some(step);
        }
    }

    let cleared = frames_to_clear.expect("moving object trail must fade below 1%");
    assert!(
        cleared <= 2,
        "taa_ghosting_on_moving_object took {cleared} frames (limit <= 2)"
    );
}

/// Evaluates high-detail architectural bookcase & wood-panelling radiance at
/// wall coordinates `(wx, wy)` in metres (`z = -2.2 m`) so walking cameras
/// exercise thin book spines, shelf mouldings, and frame borders.
fn sample_bookcase_wall(wx: f64, wy: f64) -> [f32; 3] {
    // Warm walnut wainscot and plaster backdrop.
    let mut rgb = [0.24f64, 0.17, 0.12];
    if wy > 1.05 {
        rgb = [0.46 + 0.04 * float::sin(wx * 3.0), 0.43, 0.38];
    }
    // Bookcase bay spanning wx in [-1.6, 1.6], wy in [0.25, 2.15].
    if (-1.6..=1.6).contains(&wx) && (0.25..=2.15).contains(&wy) {
        // Horizontal oak shelves every 0.38 m.
        let shelf_phase = ((wy - 0.25) % 0.38) / 0.38;
        if shelf_phase < 0.08 || shelf_phase > 0.94 {
            rgb = [0.28, 0.16, 0.08];
        } else {
            // Vertical book spines of alternating width & leather/cloth tones.
            let spine_idx = float::floor((wx + 1.6) * 26.0) as i32;
            let spine_local = ((wx + 1.6) * 26.0) - f64::from(spine_idx);
            let h = ((spine_idx.wrapping_mul(1103515245).wrapping_add(12345)) & 0x7fff) as f64
                / 32767.0;
            let book_top = 0.68 + 0.22 * h;
            if shelf_phase > book_top {
                // Dark alcove above shorter books.
                rgb = [0.06, 0.045, 0.035];
            } else if spine_local < 0.12 || spine_local > 0.88 {
                // Crisp dark crease between adjacent book spines.
                rgb = [0.04, 0.03, 0.025];
            } else {
                let palette = [
                    [0.62, 0.16, 0.12],
                    [0.14, 0.32, 0.22],
                    [0.16, 0.22, 0.44],
                    [0.72, 0.58, 0.34],
                    [0.44, 0.26, 0.14],
                    [0.78, 0.74, 0.64],
                ];
                let base = palette[(spine_idx.rem_euclid(palette.len() as i32)) as usize];
                // Gold spine title band across the middle of each book.
                let band = (shelf_phase - 0.48).abs() < 0.045;
                rgb = if band { [0.85, 0.68, 0.28] } else { base };
            }
        }
    }
    [rgb[0] as f32, rgb[1] as f32, rgb[2] as f32]
}

/// Computes the 2D discrete Laplacian variance of Rec.709 sRGB luminance over
/// the interior pixels (margin 2 px) of `img`.
fn laplacian_variance(img: &RgbImage) -> f64 {
    let w = img.width as usize;
    let h = img.height as usize;
    if w < 5 || h < 5 {
        return 0.0;
    }
    let luma: Vec<f64> = img
        .pixels
        .iter()
        .map(|&[r, g, b]| 0.2126 * r + 0.7152 * g + 0.0722 * b)
        .collect();
    let mut laps = Vec::with_capacity((w - 4) * (h - 4));
    for y in 2..(h - 2) {
        for x in 2..(w - 2) {
            let c = luma[y * w + x];
            let n = luma[(y - 1) * w + x];
            let s = luma[(y + 1) * w + x];
            let e = luma[y * w + (x + 1)];
            let west = luma[y * w + (x - 1)];
            laps.push(4.0 * c - n - s - e - west);
        }
    }
    let mean = laps.iter().sum::<f64>() / laps.len() as f64;
    laps.iter().map(|&v| (v - mean) * (v - mean)).sum::<f64>() / laps.len() as f64
}

/// Renders one jittered perspective frame of the bookcase wall at `z = -2.2 m`
/// returning `(linear_rgb, hardware_depth_01)`.
fn render_bookcase_perspective(
    cam: &FirstPersonCamera,
    vp_jittered: &Mat4,
    rw: usize,
    rh: usize,
) -> (Vec<[f32; 3]>, Vec<f32>) {
    let inv_vp = vp_jittered.inverse().expect("invertible camera view_proj");
    let eye = cam.eye();
    let wall_z = -2.2f64;
    let mut color = Vec::with_capacity(rw * rh);
    let mut depth = Vec::with_capacity(rw * rh);
    for y in 0..rh {
        let ndc_y = ((y as f64 + 0.5) / rh as f64) * 2.0 - 1.0;
        for x in 0..rw {
            let ndc_x = ((x as f64 + 0.5) / rw as f64) * 2.0 - 1.0;
            let near_w = inv_vp.transform_point(Vec3::new(ndc_x, ndc_y, -1.0));
            let far_w = inv_vp.transform_point(Vec3::new(ndc_x, ndc_y, 1.0));
            let dir = far_w - near_w;
            let t = if dir.z.abs() > 1e-9 {
                (wall_z - eye.z) / dir.z
            } else {
                10.0
            };
            let hit = eye + dir * t.max(0.2);
            color.push(sample_bookcase_wall(hit.x, hit.y));
            let clip_p = vp_jittered.transform_point(hit);
            depth.push((clip_p.z * 0.5 + 0.5).clamp(0.0, 1.0) as f32);
        }
    }
    (color, depth)
}

/// Runs 8 frames of `resolve_frame` over a moving vertical step edge and
/// returns the preserved contrast ratio across `[e_lo, e_hi]` on the mid-row.
fn resolve_moving_edge_contrast(
    w: usize,
    h: usize,
    start_edge: f32,
    shift_px: f32,
    lo: f32,
    hi: f32,
) -> f32 {
    let step_image = |edge_x: f32| -> Vec<[f32; 3]> {
        let mut img = Vec::with_capacity(w * h);
        for _ in 0..h {
            for x in 0..w {
                let v = if (x as f32 + 0.5) >= edge_x { hi } else { lo };
                img.push([v, v, v]);
            }
        }
        img
    };
    let mut taa_hist = step_image(start_edge);
    let depth = vec![0.5f32; w * h];
    let vel = vec![[shift_px / w as f32, 0.0f32]; w * h];
    let params = TaaResolveParams {
        blend: 0.1,
        jitter: [0.0, 0.0],
        reproject: Mat4::IDENTITY,
        use_velocity: true,
        depth_proj: [0.0, 0.0],
    };
    for step in 1..=8 {
        let cur = step_image(start_edge + shift_px * step as f32);
        let out = resolve_frame(
            &TaaResolveInputs {
                current: &cur,
                depth: &depth,
                velocity: Some(&vel),
                history: &taa_hist,
                history_depth: None,
                render_width: w,
                render_height: h,
                display_width: w,
                display_height: h,
            },
            &params,
        );
        taa_hist = out.color;
    }
    let final_edge = start_edge + shift_px * 8.0;
    let row = h / 2;
    let e_lo = (final_edge.floor() as usize).saturating_sub(1);
    let e_hi = ((final_edge.ceil() as usize) + 1).min(w - 1);
    (taa_hist[row * w + e_hi][0] - taa_hist[row * w + e_lo][0]) / (hi - lo)
}

/// Target acceptance test (`taa_catmull_rom_history_preserves_edge >= 0.9`):
/// reprojects a moving sharp step edge 8 times at sub-pixel velocity and
/// confirms Catmull-Rom history + TAA keeps >= 90 % of edge contrast while
/// decisively outperforming bilinear history reprojection.
#[test]
fn taa_catmull_rom_history_preserves_edge() {
    let (w, h) = (64usize, 16usize);
    let lo = 0.10f32;
    let hi = 0.90f32;
    let init_contrast = hi - lo;
    let shift_px = 0.35f32;
    let start_edge = 18.0f32;

    let step_image = |edge_x: f32| -> Vec<[f32; 3]> {
        let mut img = Vec::with_capacity(w * h);
        for _ in 0..h {
            for x in 0..w {
                let v = if (x as f32 + 0.5) >= edge_x { hi } else { lo };
                img.push([v, v, v]);
            }
        }
        img
    };

    // 1. Pure 8-step sub-pixel reprojection of history: Catmull-Rom vs bilinear.
    type RgbSampler = fn(&[[f32; 3]], usize, usize, [f32; 2]) -> [f32; 3];
    let reproject_step = |src: &[[f32; 3]], sampler: RgbSampler| {
        let mut dst = Vec::with_capacity(w * h);
        for y in 0..h {
            let v = (y as f32 + 0.5) / h as f32;
            for x in 0..w {
                let prev_u = ((x as f32 + 0.5) - shift_px) / w as f32;
                dst.push(sampler(src, w, h, [prev_u, v]));
            }
        }
        dst
    };
    let mut cr_hist = step_image(start_edge);
    let mut bi_hist = cr_hist.clone();
    for _ in 0..7 {
        cr_hist = reproject_step(&cr_hist, sample_catmull_rom);
        bi_hist = reproject_step(&bi_hist, sample_bilinear_rgb);
    }
    let final_edge = start_edge + shift_px * 8.0;
    let row = h / 2;
    let v_mid = (row as f32 + 0.5) / h as f32;
    let e_lo = (final_edge.floor() as usize).saturating_sub(1);
    let e_hi = ((final_edge.ceil() as usize) + 1).min(w - 1);
    let u_lo = ((e_lo as f32 + 0.5) - shift_px) / w as f32;
    let u_hi = ((e_hi as f32 + 0.5) - shift_px) / w as f32;
    let cr_hi = sample_catmull_rom(&cr_hist, w, h, [u_hi, v_mid]);
    let cr_lo = sample_catmull_rom(&cr_hist, w, h, [u_lo, v_mid]);
    let bi_hi = sample_bilinear_rgb(&bi_hist, w, h, [u_hi, v_mid]);
    let bi_lo = sample_bilinear_rgb(&bi_hist, w, h, [u_lo, v_mid]);
    let cr_contrast_ratio = (cr_hi[0] - cr_lo[0]) / init_contrast;
    let bi_contrast_ratio = (bi_hi[0] - bi_lo[0]) / init_contrast;
    assert!(
        cr_contrast_ratio >= 0.90,
        "8x Catmull-Rom reprojection contrast ratio {cr_contrast_ratio:.4} < 0.90 (bilinear={bi_contrast_ratio:.4})"
    );
    assert!(
        cr_contrast_ratio > bi_contrast_ratio + 0.15,
        "Catmull-Rom ({cr_contrast_ratio:.4}) must beat bilinear ({bi_contrast_ratio:.4})"
    );

    // 2. Full 8-frame `resolve_frame` pipeline over the same moving step edge.
    let taa_ratio = resolve_moving_edge_contrast(w, h, start_edge, shift_px, lo, hi);
    assert!(
        taa_ratio >= 0.90,
        "taa_catmull_rom_history_preserves_edge pipeline ratio {taa_ratio:.4} < 0.90"
    );
}

/// Required acceptance test (`taa_feedback_drops_with_velocity == 0 violations`):
/// verifies that TAA history weight is monotonically non-increasing across
/// pixel velocities for every base blend, strictly drops with motion below
/// `VELOCITY_FEEDBACK_MAX_BLEND`, and leaves still-camera blend untouched.
#[test]
fn taa_feedback_drops_with_velocity() {
    let base_blends = [0.0625f32, 0.1, 0.2, 0.5, 0.85, 1.0];
    let mut violations = 0usize;
    for &base in &base_blends {
        let mut prev_w = velocity_history_weight(base, 0.0);
        assert!(
            (prev_w - (1.0 - base)).abs() < 1e-6,
            "still-pixel history weight changed for base={base}: {prev_w}"
        );
        for step in 1..=160 {
            let vel_px = step as f32 * 0.25;
            let w = velocity_history_weight(base, vel_px);
            if !w.is_finite() || w > prev_w + 1e-7 {
                violations += 1;
            }
            prev_w = w;
        }
    }
    assert_eq!(
        violations, 0,
        "taa_feedback_drops_with_velocity had {violations} monotonicity violations"
    );
    // Strict decrease below the velocity cap confirms motion reduces history trust.
    let w_still = velocity_history_weight(0.1, 0.0);
    let w_walk = velocity_history_weight(0.1, 3.5);
    let w_pan = velocity_history_weight(0.1, 14.0);
    assert!(w_still > w_walk && w_walk > w_pan);
    assert!(w_pan >= 1.0 - VELOCITY_FEEDBACK_MAX_BLEND - 1e-6);
}

/// Target acceptance test (`flagship_walk_sharpness_ratio >= 0.8`):
/// runs a scripted camera walk past a detailed bookcase & panelled wall and
/// compares the final walking frame's Laplacian variance against a converged
/// still frame at the exact same final view, at both 100 % and 75 % scale.
#[test]
fn flagship_walk_sharpness_ratio() {
    let (dw, dh) = (160usize, 100usize);
    let aspect = dw as f64 / dh as f64;

    // Scripted walk of 8 frames ending at the target bookcase pose.
    let walk_steps = 8usize;
    let mut walk_poses = Vec::with_capacity(walk_steps);
    let mut walk_cam = FirstPersonCamera {
        position: Vec3::new(-0.35, 1.25, 0.2),
        yaw: 0.15,
        pitch: -0.05,
        ..FirstPersonCamera::default()
    };
    let proj = walk_cam.projection(aspect);
    let depth_proj = [proj.m[10] as f32, proj.m[14] as f32];
    for i in 0..walk_steps {
        if i > 0 {
            walk_cam.walk(0.04, 0.08);
        }
        walk_poses.push(walk_cam);
    }
    let final_cam = *walk_poses.last().expect("non-empty walk");

    let run_sequence = |poses: &[FirstPersonCamera], rw: usize, rh: usize| -> RgbImage {
        let mut taa = TaaHistory::new();
        let mut history = vec![[0.0f32; 3]; dw * dh];
        let mut hist_depth = vec![4.0f32; dw * dh];
        let mut last_sharpen = DEFAULT_SHARPEN_NATIVE;
        for cam in poses {
            let vp = cam.view_projection(aspect);
            let f = taa.begin_scaled(&vp, rw as u32, rh as u32, dw as u32, dh as u32);
            let (cur, dep) = render_bookcase_perspective(cam, &f.view_proj, rw, rh);
            let out = resolve_frame(
                &TaaResolveInputs {
                    current: &cur,
                    depth: &dep,
                    velocity: None,
                    history: &history,
                    history_depth: Some(&hist_depth),
                    render_width: rw,
                    render_height: rh,
                    display_width: dw,
                    display_height: dh,
                },
                &TaaResolveParams {
                    blend: f.blend,
                    jitter: f.jitter,
                    reproject: f.reproject,
                    use_velocity: false,
                    depth_proj,
                },
            );
            history = out.color;
            hist_depth = out.depth;
            last_sharpen = f.sharpen_strength();
        }
        let sharpened = rcas_sharpen(&history, dw, dh, last_sharpen);
        linear_to_rgb_image(&sharpened, dw, dh)
    };

    let still_poses = vec![final_cam; 16];
    let still_native = run_sequence(&still_poses, dw, dh);
    let still_lap = laplacian_variance(&still_native);
    assert!(
        still_lap > 1e-4,
        "scene must contain crisp high-frequency detail"
    );

    // Check both 100 % native walking and 75 % temporal-upscaled walking against still native.
    let walk_native = run_sequence(&walk_poses, dw, dh);
    let ratio_100 = laplacian_variance(&walk_native) / still_lap;
    assert!(
        ratio_100 >= 0.80,
        "flagship_walk_sharpness_ratio (100%) {ratio_100:.4} < 0.80"
    );

    let (rw75, rh75) = (
        ((dw as f64) * 0.75).round() as usize,
        ((dh as f64) * 0.75).round() as usize,
    );
    let still_75 = run_sequence(&still_poses, rw75, rh75);
    let still_75_lap = laplacian_variance(&still_75);
    let walk_75 = run_sequence(&walk_poses, rw75, rh75);
    let walk_75_lap = laplacian_variance(&walk_75);
    let ratio_75 = walk_75_lap / still_75_lap;
    assert!(
        ratio_75 >= 0.80,
        "flagship_walk_sharpness_ratio (75% walk vs 75% still) {ratio_75:.4} < 0.80"
    );
    let ratio_75_vs_native = walk_75_lap / still_lap;
    assert!(
        ratio_75_vs_native >= 0.75,
        "flagship_walk_sharpness_ratio (75% walk vs 100% still) {ratio_75_vs_native:.4} < 0.75"
    );
}
