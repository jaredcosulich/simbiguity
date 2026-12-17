//! Exact Rust reference emitter for P1 `site/js/shaders/taa.frag` parity checks
//! powered directly by `simbiguity_render::taa::resolve_frame`.
//!
//! Exercises every stage of the upgraded temporal anti-aliasing & upscaler:
//! - YCoCg variance clipping (`iso`),
//! - 3 × 3 closest-depth motion-vector dilation + 5-tap Catmull-Rom bicubic
//!   history lookup + Karis luminance blend (`vel`),
//! - linear-depth disocclusion rejection using `u_src1.a` (`disocc`),
//! - 67 % temporal upscaler quartic reconstruction & proximity weighting (`upscale`),
//! - off-screen reprojection fallback (`offscreen`).

use std::fmt::Write as _;

use simbiguity_math::Mat4;
use simbiguity_render::taa::{resolve_frame, TaaResolveInputs, TaaResolveParams};

use crate::shader_parity_json::{write_f32_slice, write_rgb_grid, write_rgba_grid};

/// Evaluates an isoluminant RGB colour with luminance `0.5` so Karis luma
/// weighting stays neutral across channels.
pub(crate) fn isoluminant_rgb(r: f64, b: f64) -> [f64; 3] {
    let g = (0.5 - 0.2126 * r - 0.0722 * b) / 0.7152;
    [r, g, b]
}

/// Evaluates `taa.frag`'s Karis luminance-weighted blend with contrast damping.
#[cfg(test)]
pub(crate) fn karis_blend_rgb(current: [f64; 3], history: [f64; 3], blend: f64) -> [f64; 3] {
    let luma =
        |c: [f64; 3]| 0.2126 * c[0].max(0.0) + 0.7152 * c[1].max(0.0) + 0.0722 * c[2].max(0.0);
    let lh = luma(history);
    let lc = luma(current);
    let ldiff = (lc - lh).abs() / lh.max(lc).max(0.02);
    let eff = if blend < 0.99 {
        blend * (1.0 - 0.75 * ldiff * ldiff)
    } else {
        blend
    };
    let wh = (1.0 - eff) / (1.0 + lh);
    let wc = eff / (1.0 + lc);
    let denom = (wh + wc).max(1e-6);
    core::array::from_fn(|k| (history[k] * wh + current[k] * wc) / denom)
}

fn to_f64_grid(src: &[[f32; 3]]) -> Vec<[f64; 3]> {
    src.iter()
        .map(|p| [f64::from(p[0]), f64::from(p[1]), f64::from(p[2])])
        .collect()
}

fn to_f32_grid(src: &[[f64; 3]]) -> Vec<[f32; 3]> {
    src.iter()
        .map(|p| [p[0] as f32, p[1] as f32, p[2] as f32])
        .collect()
}

fn write_taa_iso_fields(out: &mut String, w: usize, h: usize, blend: f32) -> Vec<[f64; 3]> {
    let flat_depth = vec![0.5f32; w * h];
    let mut iso_cur_64 = Vec::with_capacity(w * h);
    let mut iso_hist_64 = Vec::with_capacity(w * h);
    for y in 0..h {
        for x in 0..w {
            let r = 0.15 + 0.15 * x as f64 + 0.05 * y as f64;
            let b = 0.2 + 0.1 * y as f64;
            iso_cur_64.push(isoluminant_rgb(r, b));
            let hr = if (x + y) % 2 == 0 { r + 0.08 } else { 1.4 };
            let hb = if (x + y) % 2 == 0 { b - 0.04 } else { 0.02 };
            iso_hist_64.push(isoluminant_rgb(hr, hb));
        }
    }
    let iso_cur = to_f32_grid(&iso_cur_64);
    let iso_hist = to_f32_grid(&iso_hist_64);
    let iso_expected = to_f64_grid(
        &resolve_frame(
            &TaaResolveInputs {
                current: &iso_cur,
                depth: &flat_depth,
                velocity: None,
                history: &iso_hist,
                history_depth: None,
                render_width: w,
                render_height: h,
                display_width: w,
                display_height: h,
            },
            &TaaResolveParams {
                blend,
                jitter: [0.0, 0.0],
                reproject: Mat4::IDENTITY,
                use_velocity: false,
                depth_proj: [0.0, 0.0],
            },
        )
        .color,
    );
    let _ = write!(
        out,
        ",\"taa\":{{\"width\":{w},\"height\":{h},\"blend\":{},\"isoCurrent\":",
        f64::from(blend)
    );
    write_rgb_grid(out, &iso_cur_64);
    out.push_str(",\"isoHistory\":");
    write_rgb_grid(out, &iso_hist_64);
    out.push_str(",\"isoExpected\":");
    write_rgb_grid(out, &iso_expected);
    iso_cur_64
}

fn write_taa_vel_fields(out: &mut String) {
    let (vw, vh) = (6usize, 6usize);
    let mut vel_cur_32 = Vec::with_capacity(vw * vh);
    let mut vel_hist_32 = Vec::with_capacity(vw * vh);
    for y in 0..vh {
        for x in 0..vw {
            let stripe = if x == 2 || x == 3 { 1.6f32 } else { 0.15f32 };
            let vert = 0.2 + 0.12 * y as f32;
            vel_cur_32.push([stripe, 0.35 + 0.1 * vert, 0.25 + 0.25 * (1.6 - stripe)]);
            let h_stripe = if x == 1 || x == 2 { 1.7f32 } else { 0.12f32 };
            vel_hist_32.push([h_stripe, 0.3 + 0.12 * vert, 0.2 + 0.2 * (1.7 - h_stripe)]);
        }
    }
    let mut vel_depth = vec![0.8f32; vw * vh];
    let mut vel_grid = vec![[0.35 / vw as f32, 0.15 / vh as f32]; vw * vh];
    vel_depth[3 * vw + 3] = 0.2;
    vel_grid[3 * vw + 3] = [0.65 / vw as f32, -0.25 / vh as f32];
    let vel_rgba: Vec<[f64; 4]> = vel_grid
        .iter()
        .map(|v| [f64::from(v[0]), f64::from(v[1]), 0.0, 1.0])
        .collect();
    let vel_expected = to_f64_grid(
        &resolve_frame(
            &TaaResolveInputs {
                current: &vel_cur_32,
                depth: &vel_depth,
                velocity: Some(&vel_grid),
                history: &vel_hist_32,
                history_depth: None,
                render_width: vw,
                render_height: vh,
                display_width: vw,
                display_height: vh,
            },
            &TaaResolveParams {
                blend: 0.1,
                jitter: [0.0, 0.0],
                reproject: Mat4::IDENTITY,
                use_velocity: true,
                depth_proj: [0.0, 0.0],
            },
        )
        .color,
    );
    let _ = write!(out, ",\"velWidth\":{vw},\"velHeight\":{vh},\"velCurrent\":");
    write_rgb_grid(out, &to_f64_grid(&vel_cur_32));
    out.push_str(",\"velHistory\":");
    write_rgb_grid(out, &to_f64_grid(&vel_hist_32));
    out.push_str(",\"velDepth\":");
    write_f32_slice(out, &vel_depth);
    out.push_str(",\"velVectors\":");
    write_rgba_grid(out, &vel_rgba);
    out.push_str(",\"velExpected\":");
    write_rgb_grid(out, &vel_expected);
}

fn write_taa_disocc_fields(out: &mut String, w: usize, h: usize) {
    let proj = Mat4::perspective(1.0, 1.0, 0.1, 100.0);
    let depth_proj = [proj.m[10] as f32, proj.m[14] as f32];
    let z_to_d01 = |z: f64| -> f32 {
        let cz = proj.m[10] * (-z) + proj.m[14];
        let cw = proj.m[11] * (-z);
        ((cz / cw) * 0.5 + 0.5) as f32
    };
    let disocc_cur_32: Vec<[f32; 3]> = (0..(w * h))
        .map(|i| {
            let t = i as f32 / (w * h) as f32;
            [0.2 + 0.15 * t, 0.35, 0.45 - 0.1 * t]
        })
        .collect();
    let disocc_depth = vec![z_to_d01(8.0); w * h];
    let mut disocc_hist_32 = disocc_cur_32.clone();
    let mut disocc_hist_depth = vec![8.0f32; w * h];
    for y in 1..3 {
        for x in 1..3 {
            disocc_hist_32[y * w + x] = [0.95, 0.25, 0.15];
            disocc_hist_depth[y * w + x] = 2.0;
        }
    }
    let disocc_hist_rgba: Vec<[f64; 4]> = disocc_hist_32
        .iter()
        .zip(&disocc_hist_depth)
        .map(|(c, &z)| {
            [
                f64::from(c[0]),
                f64::from(c[1]),
                f64::from(c[2]),
                f64::from(z),
            ]
        })
        .collect();
    let disocc_expected = to_f64_grid(
        &resolve_frame(
            &TaaResolveInputs {
                current: &disocc_cur_32,
                depth: &disocc_depth,
                velocity: None,
                history: &disocc_hist_32,
                history_depth: Some(&disocc_hist_depth),
                render_width: w,
                render_height: h,
                display_width: w,
                display_height: h,
            },
            &TaaResolveParams {
                blend: 0.08,
                jitter: [0.0, 0.0],
                reproject: Mat4::IDENTITY,
                use_velocity: false,
                depth_proj,
            },
        )
        .color,
    );
    let _ = write!(
        out,
        ",\"disoccDepthProj\":[{},{}],\"disoccCurrent\":",
        f64::from(depth_proj[0]),
        f64::from(depth_proj[1])
    );
    write_rgb_grid(out, &to_f64_grid(&disocc_cur_32));
    out.push_str(",\"disoccDepth\":");
    write_f32_slice(out, &disocc_depth);
    out.push_str(",\"disoccHistoryRgba\":");
    write_rgba_grid(out, &disocc_hist_rgba);
    out.push_str(",\"disoccExpected\":");
    write_rgb_grid(out, &disocc_expected);
}

fn write_taa_upscale_fields(out: &mut String, w: usize, h: usize) {
    let (uw, uh) = (6usize, 6usize);
    let flat_depth = vec![0.5f32; w * h];
    let up_jitter = [0.25f32, -0.166_666_7f32];
    let mut up_cur_32 = Vec::with_capacity(w * h);
    for y in 0..h {
        for x in 0..w {
            let s = if (x + y) % 2 == 0 { 0.85f32 } else { 0.15f32 };
            up_cur_32.push([s, 0.25 + 0.12 * y as f32, 0.2 + 0.15 * x as f32]);
        }
    }
    let mut up_hist_32 = Vec::with_capacity(uw * uh);
    for y in 0..uh {
        for x in 0..uw {
            up_hist_32.push([
                0.35 + 0.08 * x as f32,
                0.30 + 0.06 * y as f32,
                0.40 - 0.04 * x as f32,
            ]);
        }
    }
    let up_expected = to_f64_grid(
        &resolve_frame(
            &TaaResolveInputs {
                current: &up_cur_32,
                depth: &flat_depth,
                velocity: None,
                history: &up_hist_32,
                history_depth: None,
                render_width: w,
                render_height: h,
                display_width: uw,
                display_height: uh,
            },
            &TaaResolveParams {
                blend: 0.25,
                jitter: up_jitter,
                reproject: Mat4::IDENTITY,
                use_velocity: false,
                depth_proj: [0.0, 0.0],
            },
        )
        .color,
    );
    let _ = write!(
        out,
        ",\"upscaleDisplayWidth\":{uw},\"upscaleDisplayHeight\":{uh},\"upscaleJitter\":[{},{}],\"upscaleCurrent\":",
        f64::from(up_jitter[0]),
        f64::from(up_jitter[1])
    );
    write_rgb_grid(out, &to_f64_grid(&up_cur_32));
    out.push_str(",\"upscaleHistory\":");
    write_rgb_grid(out, &to_f64_grid(&up_hist_32));
    out.push_str(",\"upscaleExpected\":");
    write_rgb_grid(out, &up_expected);
}

/// Appends `"taa":{...}` testing `resolve_frame` across YCoCg variance clipping,
/// closest-depth dilated sub-texel Catmull-Rom reprojection, linear-depth
/// disocclusion rejection, 67 % temporal upscaling, and off-screen fallback.
pub(crate) fn write_taa_section(out: &mut String) {
    let (w, h) = (4usize, 4usize);
    let iso_cur_64 = write_taa_iso_fields(out, w, h, 0.25);
    write_taa_vel_fields(out);
    write_taa_disocc_fields(out, w, h);
    write_taa_upscale_fields(out, w, h);
    out.push_str(",\"offscreenExpected\":");
    write_rgb_grid(out, &iso_cur_64);
    out.push('}');
}
