//! Exact `f64` Rust reference emitter for `sss.frag` (separable Burley
//! subsurface scattering diffusion passes, linear/sRGB combine, depth-jump
//! clamping, and non-SSS mask passthrough).

use std::fmt::Write as _;

use simbiguity_math::float;
use simbiguity_render::subsurface::burley_separable_kernel;
use simbiguity_render::tonemap::srgb_encode;

use crate::shader_parity_json::{write_rgb_grid, write_rgba_grid};

const OFFSETS: [f64; 12] = [
    0.08, 0.20, 0.36, 0.56, 0.80, 1.10, 1.46, 1.90, 2.42, 3.04, 3.80, 4.75,
];
const WIDTHS: [f64; 12] = [
    0.10, 0.14, 0.18, 0.22, 0.27, 0.33, 0.40, 0.48, 0.57, 0.69, 0.85, 1.05,
];
const CENTER_W: f64 = 0.08;

/// Bilinear clamped RGBA texel lookup matching WebGL2 `LINEAR` + `CLAMP_TO_EDGE`.
pub(crate) fn sample_rgba_bilinear(
    buf: &[[f64; 4]],
    w: usize,
    h: usize,
    u: f64,
    v: f64,
) -> [f64; 4] {
    let fx = (u.clamp(0.0, 1.0) * w as f64 - 0.5).clamp(0.0, (w - 1) as f64);
    let fy = (v.clamp(0.0, 1.0) * h as f64 - 0.5).clamp(0.0, (h - 1) as f64);
    let x0 = float::floor(fx) as usize;
    let y0 = float::floor(fy) as usize;
    let x1 = (x0 + 1).min(w - 1);
    let y1 = (y0 + 1).min(h - 1);
    let tx = fx - x0 as f64;
    let ty = fy - y0 as f64;
    let a = buf[y0 * w + x0];
    let b = buf[y0 * w + x1];
    let c = buf[y1 * w + x0];
    let d = buf[y1 * w + x1];
    core::array::from_fn(|k| {
        let top = a[k] * (1.0 - tx) + b[k] * tx;
        let bot = c[k] * (1.0 - tx) + d[k] * tx;
        top * (1.0 - ty) + bot * ty
    })
}

/// Evaluates one separable pass of `sss.frag` calling `burley_separable_kernel`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn eval_sss_pass(
    src0: &[[f64; 4]],
    src1: &[[f64; 4]],
    src3: &[[f64; 3]],
    w: usize,
    h: usize,
    dir: (f64, f64),
    focal_px: f64,
    combine: bool,
    linear_out: bool,
) -> Vec<[f64; 4]> {
    let mut out = vec![[0.0; 4]; w * h];
    for y in 0..h {
        for x in 0..w {
            let u = (x as f64 + 0.5) / w as f64;
            let v = (y as f64 + 0.5) / h as f64;
            let center = src0[y * w + x];
            if center[3] < 0.5 {
                out[y * w + x] = if combine {
                    let s = src3[y * w + x];
                    [s[0], s[1], s[2], 1.0]
                } else {
                    [0.0; 4]
                };
                continue;
            }
            let prof = src1[y * w + x];
            let d = [prof[0].max(1e-5), prof[1].max(1e-5), prof[2].max(1e-5)];
            let cdist = prof[3].max(0.05);
            let dmax = d[0].max(d[1]).max(d[2]);
            let px_per_m = focal_px / cdist;
            let max_span = (4.75 * dmax * px_per_m).min(24.0);
            let px_scale = max_span / (4.75 * dmax).max(1e-6);
            let depth_limit = 0.05_f64.max(0.08 * cdist);

            let w_center: [f64; 3] =
                core::array::from_fn(|c| burley_separable_kernel(0.0, d[c]) * CENTER_W * dmax);
            let mut sum: [f64; 3] = core::array::from_fn(|c| center[c] * w_center[c]);
            let mut w_sum = w_center;

            for i in 0..12 {
                let r_world = OFFSETS[i] * dmax;
                let dr = WIDTHS[i] * dmax;
                let wt: [f64; 3] =
                    core::array::from_fn(|c| burley_separable_kernel(r_world, d[c]) * dr);
                let px = r_world * px_scale;
                let du = dir.0 * px / w as f64;
                let dv = dir.1 * px / h as f64;
                for sgn in [1.0, -1.0] {
                    let tap = sample_rgba_bilinear(src0, w, h, u + sgn * du, v + sgn * dv);
                    let dist = sample_rgba_bilinear(src1, w, h, u + sgn * du, v + sgn * dv)[3];
                    let valid = tap[3] > 0.5 && (dist - cdist).abs() < depth_limit;
                    for c in 0..3 {
                        sum[c] += (if valid { tap[c] } else { center[c] }) * wt[c];
                    }
                }
                for c in 0..3 {
                    w_sum[c] += 2.0 * wt[c];
                }
            }
            let blurred: [f64; 3] = core::array::from_fn(|c| sum[c] / w_sum[c].max(1e-6));
            if combine {
                let sh = src3[y * w + x];
                let mut rgb: [f64; 3] = core::array::from_fn(|c| sh[c] + blurred[c]);
                if !linear_out {
                    rgb = rgb.map(srgb_encode);
                }
                out[y * w + x] = [rgb[0], rgb[1], rgb[2], 1.0];
            } else {
                out[y * w + x] = [blurred[0], blurred[1], blurred[2], 1.0];
            }
        }
    }
    out
}

/// Appends `"sss":{...}` covering horizontal Burley diffusion, vertical combine
/// (linear & sRGB), depth-discontinuity clamping, and non-SSS mask passthrough.
pub(crate) fn write_sss_section(out: &mut String) {
    let (w, h) = (11usize, 11usize);
    let focal_px = 450.0;
    let d_skin = [0.014, 0.005, 0.002];
    let mut src0 = vec![[0.0; 4]; w * h];
    let mut src1 = vec![[0.0; 4]; w * h];
    let mut src3 = vec![[0.0; 3]; w * h];
    for y in 0..h {
        for x in 0..w {
            let inside = x > 0 && x < w - 1 && y > 0 && y < h - 1;
            let lit = if x <= 5 { 0.85 } else { 0.08 };
            let r = if inside { lit } else { 0.0 };
            let g = if inside { lit * 0.45 } else { 0.0 };
            let b = if inside { lit * 0.25 } else { 0.0 };
            src0[y * w + x] = [r, g, b, if inside { 1.0 } else { 0.0 }];
            let eye_dist = if x >= 8 { 2.5 } else { 1.0 };
            src1[y * w + x] = [d_skin[0], d_skin[1], d_skin[2], eye_dist];
            src3[y * w + x] = [0.12, 0.18, 0.22];
        }
    }
    let pass1 = eval_sss_pass(&src0, &src1, &src3, w, h, (1.0, 0.0), focal_px, false, true);
    let pass2_lin = eval_sss_pass(&pass1, &src1, &src3, w, h, (0.0, 1.0), focal_px, true, true);
    let pass2_srgb = eval_sss_pass(
        &pass1,
        &src1,
        &src3,
        w,
        h,
        (0.0, 1.0),
        focal_px,
        true,
        false,
    );

    let _ = write!(
        out,
        ",\"sss\":{{\"width\":{w},\"height\":{h},\"focalPx\":{focal_px},\"src0\":"
    );
    write_rgba_grid(out, &src0);
    out.push_str(",\"src1\":");
    write_rgba_grid(out, &src1);
    out.push_str(",\"src3\":");
    write_rgb_grid(out, &src3);
    out.push_str(",\"expectedPass1\":");
    write_rgba_grid(out, &pass1);
    out.push_str(",\"expectedPass2Linear\":");
    write_rgb_grid(
        out,
        &pass2_lin
            .iter()
            .map(|p| [p[0], p[1], p[2]])
            .collect::<Vec<_>>(),
    );
    out.push_str(",\"expectedPass2Srgb\":");
    write_rgb_grid(
        out,
        &pass2_srgb
            .iter()
            .map(|p| [p[0], p[1], p[2]])
            .collect::<Vec<_>>(),
    );
    out.push('}');
}
