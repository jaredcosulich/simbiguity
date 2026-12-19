//! Acceptance tests pinning all three targets from the TAA + temporal upscaler plan:
//! - `taa_still_camera_stability` (<= 0.01 mean frame-to-frame change on flagship room)
//! - `upscaled_67pct_vs_native_flip` (<= 0.03 FLIP of 67% temporal-upscaled frame vs native)
//! - `taa_ghosting_on_moving_object` (<= 2 frames until moved object's trail fades below 1%)

use std::fs;
use std::path::Path;

use simbiguity_math::{float, Mat4};
use simbiguity_reference::{flip, RgbImage};
use simbiguity_render::taa::{
    jitter_phase_count, rcas_sharpen, resolve_frame, sample_bilinear_rgb,
    sharpen_strength_for_scale, TaaHistory, TaaResolveInputs, TaaResolveParams,
    DEFAULT_SHARPEN_NATIVE, UPSCALER_QUALITY_SCALE,
};
use simbiguity_render::tonemap::{srgb_encode, tonemap};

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
fn taa_still_camera_stability() {
    let _heavy = crate::acceptance_tests::tests::shared_heavy_cpu();
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("workspace root");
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
    let gpu = capture_demo_gpu(root, &spec, &opts)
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
