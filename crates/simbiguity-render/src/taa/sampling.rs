//! Per-pixel colour-space, bicubic sampling, disocclusion, blending, and RCAS
//! sharpening primitives mirrored by `taa.frag`/`taa.wgsl` and
//! `composite.frag`/`composite.wgsl`.

use simbiguity_math::float;

use super::{
    DISOCCLUSION_REL_HIGH, DISOCCLUSION_REL_LOW, VELOCITY_FEEDBACK_HALF_PX,
    VELOCITY_FEEDBACK_MAX_BLEND,
};

/// Converts linear RGB to perceptual YCoCg (exact inverse: [`ycocg_to_rgb`]).
#[inline]
pub fn rgb_to_ycocg(rgb: [f32; 3]) -> [f32; 3] {
    let y = 0.25 * rgb[0] + 0.50 * rgb[1] + 0.25 * rgb[2];
    let co = 0.50 * rgb[0] - 0.50 * rgb[2];
    let cg = -0.25 * rgb[0] + 0.50 * rgb[1] - 0.25 * rgb[2];
    [y, co, cg]
}

/// Converts perceptual YCoCg back to linear RGB (exact inverse of [`rgb_to_ycocg`]).
#[inline]
pub fn ycocg_to_rgb(ycocg: [f32; 3]) -> [f32; 3] {
    let tmp = ycocg[0] - ycocg[2];
    [tmp + ycocg[1], ycocg[0] + ycocg[2], tmp - ycocg[1]]
}

/// Ray-clips `history` in YCoCg space toward the centre of the variance AABB
/// `[aabb_min, aabb_max]`, eliminating colour-fringe ghosting without sliding
/// onto an unrelated box corner.
#[inline]
pub fn clip_aabb_ycocg(aabb_min: [f32; 3], aabb_max: [f32; 3], history: [f32; 3]) -> [f32; 3] {
    let p_clip = [
        0.5 * (aabb_max[0] + aabb_min[0]),
        0.5 * (aabb_max[1] + aabb_min[1]),
        0.5 * (aabb_max[2] + aabb_min[2]),
    ];
    let e_clip = [
        0.5 * (aabb_max[0] - aabb_min[0]) + 1e-6,
        0.5 * (aabb_max[1] - aabb_min[1]) + 1e-6,
        0.5 * (aabb_max[2] - aabb_min[2]) + 1e-6,
    ];
    let v_clip = [
        history[0] - p_clip[0],
        history[1] - p_clip[1],
        history[2] - p_clip[2],
    ];
    let ax = (v_clip[0] / e_clip[0]).abs();
    let ay = (v_clip[1] / e_clip[1]).abs();
    let az = (v_clip[2] / e_clip[2]).abs();
    let ma = ax.max(ay).max(az);
    if ma > 1.0 {
        [
            p_clip[0] + v_clip[0] / ma,
            p_clip[1] + v_clip[1] / ma,
            p_clip[2] + v_clip[2] / ma,
        ]
    } else {
        history
    }
}

/// Bilinear sample of an RGB image with `CLAMP_TO_EDGE` addressing matching
/// GPU `GL_LINEAR` / WebGPU `s_linear_clamp` texture fetches.
pub fn sample_bilinear_rgb(
    image: &[[f32; 3]],
    width: usize,
    height: usize,
    uv: [f32; 2],
) -> [f32; 3] {
    if width == 0 || height == 0 || image.len() != width * height {
        return [0.0; 3];
    }
    let fx = simbiguity_math::clamp_f32(uv[0] * width as f32 - 0.5, 0.0, (width - 1) as f32);
    let fy = simbiguity_math::clamp_f32(uv[1] * height as f32 - 0.5, 0.0, (height - 1) as f32);
    let x0 = float::floor(f64::from(fx)) as usize;
    let y0 = float::floor(f64::from(fy)) as usize;
    let x1 = (x0 + 1).min(width - 1);
    let y1 = (y0 + 1).min(height - 1);
    let tx = fx - x0 as f32;
    let ty = fy - y0 as f32;
    let c00 = image[y0 * width + x0];
    let c10 = image[y0 * width + x1];
    let c01 = image[y1 * width + x0];
    let c11 = image[y1 * width + x1];
    let mut out = [0.0f32; 3];
    for k in 0..3 {
        let top = c00[k] + (c10[k] - c00[k]) * tx;
        let bot = c01[k] + (c11[k] - c01[k]) * tx;
        out[k] = top + (bot - top) * ty;
    }
    out
}

/// 5-tap bicubic Catmull-Rom history sampler (Jimenez / Filmic SMAA / FSR 2)
/// over bilinear taps, clamped non-negative so HDR energy stays physical.
/// Reduces exactly to the centre texel when `uv` hits a texel centre.
pub fn sample_catmull_rom(
    image: &[[f32; 3]],
    width: usize,
    height: usize,
    uv: [f32; 2],
) -> [f32; 3] {
    if width == 0 || height == 0 || image.len() != width * height {
        return [0.0; 3];
    }
    let tw = width as f32;
    let th = height as f32;
    let inv_w = 1.0 / tw;
    let inv_h = 1.0 / th;
    let sx = uv[0] * tw;
    let sy = uv[1] * th;
    let tp1x = float::floor(f64::from(sx - 0.5)) as f32 + 0.5;
    let tp1y = float::floor(f64::from(sy - 0.5)) as f32 + 0.5;
    let fx = sx - tp1x;
    let fy = sy - tp1y;

    let weights = |f: f32| -> (f32, f32, f32, f32) {
        let w0 = f * (-0.5 + f * (1.0 - 0.5 * f));
        let w1 = 1.0 + f * f * (-2.5 + 1.5 * f);
        let w2 = f * (0.5 + f * (2.0 - 1.5 * f));
        let w3 = f * f * (-0.5 + 0.5 * f);
        let w12 = w1 + w2;
        let off12 = w2 / w12.max(1e-6);
        (w0, w12, w3, off12)
    };
    let (w0x, w12x, w3x, off12x) = weights(fx);
    let (w0y, w12y, w3y, off12y) = weights(fy);

    let clamp_u =
        |p: f32, inv: f32| simbiguity_math::clamp_f32(p * inv, 0.5 * inv, 1.0 - 0.5 * inv);
    let p0x = clamp_u(tp1x - 1.0, inv_w);
    let p3x = clamp_u(tp1x + 2.0, inv_w);
    let p12x = clamp_u(tp1x + off12x, inv_w);
    let p0y = clamp_u(tp1y - 1.0, inv_h);
    let p3y = clamp_u(tp1y + 2.0, inv_h);
    let p12y = clamp_u(tp1y + off12y, inv_h);

    let wt0 = w12x * w0y;
    let wt1 = w0x * w12y;
    let wt2 = w12x * w12y;
    let wt3 = w3x * w12y;
    let wt4 = w12x * w3y;
    let sum_w = (wt0 + wt1 + wt2 + wt3 + wt4).max(1e-6);

    let t0 = sample_bilinear_rgb(image, width, height, [p12x, p0y]);
    let t1 = sample_bilinear_rgb(image, width, height, [p0x, p12y]);
    let t2 = sample_bilinear_rgb(image, width, height, [p12x, p12y]);
    let t3 = sample_bilinear_rgb(image, width, height, [p3x, p12y]);
    let t4 = sample_bilinear_rgb(image, width, height, [p12x, p3y]);

    let mut out = [0.0f32; 3];
    for k in 0..3 {
        let acc = t0[k] * wt0 + t1[k] * wt1 + t2[k] * wt2 + t3[k] * wt3 + t4[k] * wt4;
        out[k] = (acc / sum_w).max(0.0);
    }
    out
}

/// Converts hardware depth `depth_01` in `[0, 1]` to linear eye distance (metres)
/// using perspective projection entries `[proj_a, proj_b]`, matching `velocity.frag`
/// and `motion_blur.frag`.
#[inline]
pub fn linearize_depth(depth_01: f32, proj_a: f32, proj_b: f32) -> f32 {
    let z_ndc = depth_01 * 2.0 - 1.0;
    let denom = z_ndc + proj_a;
    if denom.abs() < 1e-7 {
        0.01
    } else {
        (proj_b / denom).max(0.01)
    }
}

/// Smoothstep in `[0, 1]` matching GLSL/WGSL `smoothstep(edge0, edge1, x)`.
#[inline]
fn smoothstep_f32(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = simbiguity_math::clamp_f32((x - edge0) / (edge1 - edge0).max(1e-6), 0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Depth-based disocclusion factor in `[0, 1]` against an expected linear-depth
/// band `[expected_lo_z, expected_hi_z]` (`expected_lo_z == expected_hi_z` for
/// point comparisons, expanded to the current 3 × 3 depth span on stationary
/// pixels so sub-pixel Halton jitter across static silhouettes does not falsely
/// trigger disocclusion).
#[inline]
pub(super) fn disocclusion_factor_band(
    expected_lo_z: f32,
    expected_hi_z: f32,
    prev_z_2x2: [f32; 4],
) -> f32 {
    if prev_z_2x2.iter().all(|&z| z <= 0.0) {
        return 1.0;
    }
    let mut min_rel = f32::INFINITY;
    for z in prev_z_2x2 {
        if z > 0.0 {
            let ref_z = simbiguity_math::clamp_f32(z, expected_lo_z, expected_hi_z);
            let denom = ref_z.max(z).max(0.1);
            let rel = (ref_z - z).abs() / denom;
            min_rel = min_rel.min(rel);
        }
    }
    if !min_rel.is_finite() {
        return 1.0;
    }
    smoothstep_f32(DISOCCLUSION_REL_LOW, DISOCCLUSION_REL_HIGH, min_rel)
}

/// Depth-based disocclusion factor in `[0, 1]` (`0` = continuous surface,
/// `1` = newly uncovered surface whose history should be rejected).
///
/// Compares `expected_prev_z` against the 2 × 2 history depth footprint
/// `prev_z_2x2` so oblique silhouettes do not trigger false disocclusions.
#[inline]
pub fn disocclusion_factor(expected_prev_z: f32, prev_z_2x2: [f32; 4]) -> f32 {
    disocclusion_factor_band(expected_prev_z, expected_prev_z, prev_z_2x2)
}

/// Finds the closest-depth (smallest depth value) texel in the 3 × 3
/// neighbourhood around `(cx, cy)` for foreground motion-vector dilation.
pub fn dilate_closest_depth(
    depths: &[f32],
    width: usize,
    height: usize,
    cx: usize,
    cy: usize,
) -> (usize, usize, f32) {
    if width == 0 || height == 0 || depths.len() != width * height {
        return (cx, cy, 1.0);
    }
    let cx = cx.min(width - 1);
    let cy = cy.min(height - 1);
    let mut best_x = cx;
    let mut best_y = cy;
    let mut min_d = depths[cy * width + cx];
    for j in cy.saturating_sub(1)..=(cy + 1).min(height - 1) {
        for i in cx.saturating_sub(1)..=(cx + 1).min(width - 1) {
            let d = depths[j * width + i];
            if d < min_d {
                min_d = d;
                best_x = i;
                best_y = j;
            }
        }
    }
    (best_x, best_y, min_d)
}

/// Velocity-weighted current-frame blend factor in `[base_blend, 1.0]`.
///
/// At `vel_px <= 0` returns `base_blend` unchanged so still-camera convergence
/// and FLIP are untouched. As screen-space speed `vel_px` (display pixels per
/// frame) rises, blend increases smoothly and monotonically toward
/// [`VELOCITY_FEEDBACK_MAX_BLEND`], so moving pixels trust the current frame
/// more and detail stays sharp in motion.
#[inline]
pub fn velocity_feedback_blend(base_blend: f32, vel_px: f32) -> f32 {
    let base = simbiguity_math::clamp_f32(base_blend, 0.0, 1.0);
    let v = if vel_px.is_finite() {
        vel_px.max(0.0)
    } else {
        0.0
    };
    let hi = base.max(VELOCITY_FEEDBACK_MAX_BLEND);
    let t = v / (v + VELOCITY_FEEDBACK_HALF_PX);
    base + (hi - base) * t
}

/// Complementary history weight (`1.0 - velocity_feedback_blend(base_blend, vel_px)`),
/// monotonically non-increasing in screen-space pixel speed `vel_px`.
#[inline]
pub fn velocity_history_weight(base_blend: f32, vel_px: f32) -> f32 {
    1.0 - velocity_feedback_blend(base_blend, vel_px)
}

/// Display-pixel proximity weight applied to TAA blend when upscaling
/// (`render_scale < 1`), matching `taa.frag` and `taa.wgsl`.
///
/// Stationary pixels (`motion_t == 0`) damp samples far from the display pixel
/// centre (`0.05..=1.50`) so native-resolution sub-pixel coverage locks in
/// without blurring. Under motion (`motion_t -> 1`), the weight floor relaxes
/// toward `max(prox_still, 1.0)` so moving upscaled pixels never choke the
/// velocity-weighted freshness boost.
#[inline]
pub fn upscale_proximity_weight(min_r2: f32, scale: f32, motion_t: f32) -> f32 {
    let s = if scale.is_finite() { scale } else { 1.0 };
    let r2 = if min_r2.is_finite() {
        min_r2.max(0.0)
    } else {
        0.0
    };
    let mt = simbiguity_math::clamp_f32(motion_t, 0.0, 1.0);
    let dist_disp_sq = r2 / (s * s).max(1e-6);
    let proximity = float::exp(f64::from(-2.5 * dist_disp_sq)) as f32;
    let prox_still = 0.05 + 1.45 * proximity;
    prox_still + (prox_still.max(1.0) - prox_still) * mt
}

/// Karis (2014) luminance-weighted temporal blend with motion-relaxed
/// relative-luma contrast anti-flicker, matching `taa.frag` and `taa.wgsl`.
///
/// At `motion_t == 0` (stationary pixel) high-contrast single-frame spikes are
/// damped by up to 4 × to prevent firefly flicker; as `motion_t` rises toward
/// `1`, the contrast-damping floor relaxes toward `1.0` so sharp moving edges
/// keep full velocity-weighted freshness.
#[inline]
pub fn karis_luma_blend_motion(
    history: [f32; 3],
    current: [f32; 3],
    blend: f32,
    motion_t: f32,
) -> [f32; 3] {
    let luma =
        |c: [f32; 3]| 0.2126 * c[0].max(0.0) + 0.7152 * c[1].max(0.0) + 0.0722 * c[2].max(0.0);
    let lh = luma(history);
    let lc = luma(current);
    let ldiff = (lc - lh).abs() / lh.max(lc).max(0.02);
    let mt = simbiguity_math::clamp_f32(motion_t, 0.0, 1.0);
    let luma_floor = 0.25 + 0.75 * mt;
    let eff = if blend < 0.99 {
        blend * (1.0 + (luma_floor - 1.0) * ldiff * ldiff)
    } else {
        blend
    };
    let wh = (1.0 - eff) / (1.0 + lh);
    let wc = eff / (1.0 + lc);
    let denom = (wh + wc).max(1e-6);
    [
        (history[0] * wh + current[0] * wc) / denom,
        (history[1] * wh + current[1] * wc) / denom,
        (history[2] * wh + current[2] * wc) / denom,
    ]
}

/// Karis (2014) luminance-weighted temporal blend with relative-luma contrast
/// anti-flicker on stationary pixels, matching `taa.frag` and `taa.wgsl`.
#[inline]
pub fn karis_luma_blend(history: [f32; 3], current: [f32; 3], blend: f32) -> [f32; 3] {
    karis_luma_blend_motion(history, current, blend, 0.0)
}

/// HDR-safe Robust Contrast-Adaptive Sharpening (RCAS, AMD FidelityFX) over
/// the 5-tap cross neighbourhood.
///
/// Mirrors `composite.frag` and `composite.wgsl` (`u_cameraGrade.w > 0`).
/// Local min/max clamping prevents edge ringing and guarantees single-pixel
/// fireflies are never amplified.
pub fn rcas_sharpen(
    image: &[[f32; 3]],
    width: usize,
    height: usize,
    strength: f32,
) -> alloc::vec::Vec<[f32; 3]> {
    let size = width.saturating_mul(height);
    if size == 0 || image.len() != size || strength <= 0.0 {
        return image.to_vec();
    }
    let s_clamped = simbiguity_math::clamp_f32(strength, 0.0, 1.0);
    let tone_luma = |rgb: [f32; 3]| -> f32 {
        let l = (0.2126 * rgb[0].max(0.0) + 0.7152 * rgb[1].max(0.0) + 0.0722 * rgb[2].max(0.0))
            .max(0.0);
        l / (1.0 + l)
    };
    let mut out = alloc::vec::Vec::with_capacity(size);
    for y in 0..height {
        let yn = (y + 1).min(height - 1);
        let ys = y.saturating_sub(1);
        for x in 0..width {
            let xe = (x + 1).min(width - 1);
            let xw = x.saturating_sub(1);
            let c = image[y * width + x];
            let n = image[yn * width + x];
            let s = image[ys * width + x];
            let e = image[y * width + xe];
            let w = image[y * width + xw];

            let tc = tone_luma(c);
            let tn = tone_luma(n);
            let ts = tone_luma(s);
            let te = tone_luma(e);
            let tw = tone_luma(w);
            let t_min = tn.min(ts).min(te).min(tw).min(tc);
            let t_max = tn.max(ts).max(te).max(tw).max(tc);
            let ratio =
                simbiguity_math::clamp_f32(t_min.min(1.0 - t_max) / t_max.max(1e-4), 0.0, 1.0);
            let amp = float::sqrt(f64::from(ratio)) as f32;
            let weight = -amp * s_clamped * 0.16;
            let inv_denom = 1.0 / (1.0 + 4.0 * weight).max(1e-4);

            let mut res = [0.0f32; 3];
            for k in 0..3 {
                let mn = n[k].min(s[k]).min(e[k]).min(w[k]).min(c[k]);
                let mx = n[k].max(s[k]).max(e[k]).max(w[k]).max(c[k]);
                let sharp = (c[k] + weight * (n[k] + s[k] + e[k] + w[k])) * inv_denom;
                res[k] = simbiguity_math::clamp_f32(sharp, mn, mx);
            }
            out.push(res);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;
    use simbiguity_math::Mat4;

    /// `rgb_to_ycocg` and `ycocg_to_rgb` are exact inverses across primaries,
    /// midtones, and HDR radiances.
    #[test]
    fn ycocg_round_trips_linear_and_hdr_rgb() {
        let samples = [
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            [0.0, 0.0, 1.0],
            [0.42, 0.73, 0.19],
            [4.5, 1.25, 0.08],
        ];
        for rgb in samples {
            let back = ycocg_to_rgb(rgb_to_ycocg(rgb));
            for k in 0..3 {
                assert!(
                    (back[k] - rgb[k]).abs() < 1e-5,
                    "channel {k}: {:?} -> {:?}",
                    rgb,
                    back
                );
            }
        }
    }

    /// `clip_aabb_ycocg` keeps interior points unchanged and ray-clips exterior
    /// points straight toward the box centre without sliding onto a box corner.
    #[test]
    fn clip_aabb_ycocg_preserves_interior_and_ray_clips_exterior() {
        let lo = [0.2, -0.1, -0.1];
        let hi = [0.6, 0.1, 0.1];
        let inside = [0.4, 0.02, -0.03];
        assert_eq!(clip_aabb_ycocg(lo, hi, inside), inside);

        let outside = [1.2, 0.4, 0.0];
        let clipped = clip_aabb_ycocg(lo, hi, outside);
        assert!((clipped[0] - 0.6).abs() < 1e-4);
        assert!((clipped[1] - 0.1).abs() < 1e-4);
        assert!(clipped[2].abs() < 1e-5);
    }

    /// `sample_bilinear_rgb` and `sample_catmull_rom` agree at exact texel
    /// centres, Catmull-Rom keeps sharper sub-texel edges without negative HDR
    /// ringing, and empty inputs return black safely.
    #[test]
    fn catmull_rom_and_bilinear_match_at_centres_and_stay_non_negative() {
        assert_eq!(sample_bilinear_rgb(&[], 0, 0, [0.5, 0.5]), [0.0; 3]);
        assert_eq!(sample_catmull_rom(&[], 0, 0, [0.5, 0.5]), [0.0; 3]);

        // 6x1 high-contrast step impulse to test negative-lobe clamping & sharpness.
        let img = vec![
            [0.0, 0.0, 0.0],
            [0.0, 0.0, 0.0],
            [2.0, 1.0, 0.5],
            [2.0, 1.0, 0.5],
            [0.0, 0.0, 0.0],
            [0.0, 0.0, 0.0],
        ];
        // Exact texel centre at x = 2 -> u = 2.5 / 6.0.
        let u_center = 2.5 / 6.0;
        let b_center = sample_bilinear_rgb(&img, 6, 1, [u_center, 0.5]);
        let c_center = sample_catmull_rom(&img, 6, 1, [u_center, 0.5]);
        for k in 0..3 {
            assert!((b_center[k] - img[2][k]).abs() < 1e-5);
            assert!((c_center[k] - img[2][k]).abs() < 1e-5);
        }
        // Quarter-texel inside bright region (u = 2.75 / 6.0): Catmull-Rom stays sharper & non-negative.
        let c_sub = sample_catmull_rom(&img, 6, 1, [2.75 / 6.0, 0.5]);
        let c_edge = sample_catmull_rom(&img, 6, 1, [1.25 / 6.0, 0.5]);
        assert!(c_sub[0] >= 1.9);
        assert!(c_edge.iter().all(|&v| v >= 0.0));
    }

    /// `linearize_depth` recovers exact eye-space distance from a perspective
    /// projection matrix, and `disocclusion_factor` separates continuous
    /// surfaces from depth jumps while tolerating oblique 2×2 footprints.
    #[test]
    fn linearize_depth_and_disocclusion_detect_depth_jumps() {
        let proj = Mat4::perspective(1.0, 1.0, 0.1, 100.0);
        let proj_a = proj.m[10] as f32;
        let proj_b = proj.m[14] as f32;
        for z_eye in [0.5f64, 2.0, 10.0, 40.0] {
            let clip_z = proj.m[10] * (-z_eye) + proj.m[14];
            let clip_w = proj.m[11] * (-z_eye);
            let depth_01 = ((clip_z / clip_w) * 0.5 + 0.5) as f32;
            let recovered = linearize_depth(depth_01, proj_a, proj_b);
            assert!(
                (recovered - z_eye as f32).abs() < 1e-3,
                "z_eye={z_eye} recovered={recovered}"
            );
        }
        assert_eq!(linearize_depth(0.5, 0.0, 1.0), 0.01);

        assert_eq!(disocclusion_factor(4.0, [4.0, 4.1, 3.9, 4.0]), 0.0);
        assert_eq!(disocclusion_factor(4.0, [1.0, 1.0, 4.05, 1.0]), 0.0);
        assert_eq!(disocclusion_factor(4.0, [1.0, 1.0, 1.0, 1.0]), 1.0);
        assert_eq!(disocclusion_factor(4.0, [0.0, 0.0, 0.0, 0.0]), 1.0);
    }

    /// `dilate_closest_depth` picks the nearest foreground depth in the 3 × 3
    /// neighbourhood and handles empty buffers without panicking.
    #[test]
    fn dilate_closest_depth_picks_nearest_neighbour() {
        let depths = [
            0.9, 0.8, 0.9, //
            0.7, 0.6, 0.25, //
            0.8, 0.7, 0.9,
        ];
        assert_eq!(dilate_closest_depth(&depths, 3, 3, 1, 1), (2, 1, 0.25));
        assert_eq!(dilate_closest_depth(&[], 0, 0, 0, 0), (0, 0, 1.0));
    }

    /// `karis_luma_blend` reduces to exact linear mixing on isoluminant inputs,
    /// damps high-contrast single-frame spikes, and passes `current` at `blend = 1`.
    #[test]
    fn karis_luma_blend_damps_fireflies_and_honors_full_blend() {
        let a = [0.2, 0.5, 0.5];
        let b = [0.2, 0.5, 0.5];
        assert_eq!(karis_luma_blend(a, b, 0.25), a);
        assert_eq!(
            karis_luma_blend([0.1, 0.1, 0.1], [2.0, 1.0, 0.5], 1.0),
            [2.0, 1.0, 0.5]
        );

        let damped = karis_luma_blend([0.1, 0.1, 0.1], [8.0, 8.0, 8.0], 0.1);
        let linear = 0.9 * 0.1 + 0.1 * 8.0;
        assert!(
            damped[0] < linear * 0.35,
            "damped={} linear={}",
            damped[0],
            linear
        );
    }

    /// `rcas_sharpen` preserves uniform images and strength ≤ 0, sharpens
    /// mid-contrast edges, and strictly clamps output within the 5-tap cross
    /// min..max (preventing edge ringing and firefly amplification).
    #[test]
    fn rcas_sharpen_boosts_mid_contrast_without_ringing() {
        let flat = vec![[0.5, 0.4, 0.3]; 9];
        assert_eq!(rcas_sharpen(&flat, 3, 3, 0.5), flat);
        assert_eq!(rcas_sharpen(&flat, 3, 3, 0.0), flat);

        // Soft 3x3 cross where centre sits strictly inside neighbour min..max? No:
        // create a gentle ramp with a small mid-contrast bump (0.55 surrounded by 0.45..0.60).
        let img = vec![
            [0.3, 0.3, 0.3],
            [0.40, 0.40, 0.40],
            [0.3, 0.3, 0.3],
            [0.40, 0.40, 0.40],
            [0.55, 0.55, 0.55],
            [0.70, 0.70, 0.70],
            [0.3, 0.3, 0.3],
            [0.40, 0.40, 0.40],
            [0.3, 0.3, 0.3],
        ];
        let sharp = rcas_sharpen(&img, 3, 3, 0.45);
        // Centre pixel is clamped within [0.40, 0.70] and increases above 0.55.
        assert!(
            sharp[4][0] > img[4][0],
            "expected sharpening: {} > {}",
            sharp[4][0],
            img[4][0]
        );
        assert!(sharp[4][0] <= 0.70 + 1e-6);
        assert!(sharp[4][0] >= 0.40 - 1e-6);

        // Single-pixel firefly peak must never be amplified above its own value.
        let mut spike = vec![[0.1, 0.1, 0.1]; 9];
        spike[4] = [10.0, 10.0, 10.0];
        let sharp_spike = rcas_sharpen(&spike, 3, 3, 1.0);
        assert!(sharp_spike[4][0] <= 10.0 + 1e-6);
    }

    /// `velocity_feedback_blend` returns `base_blend` unchanged at zero or
    /// non-finite velocity, ramps smoothly to the midpoint at
    /// `VELOCITY_FEEDBACK_HALF_PX`, approaches `VELOCITY_FEEDBACK_MAX_BLEND`
    /// at high speed, and preserves `base_blend` when already above the cap.
    #[test]
    fn velocity_feedback_blend_preserves_still_and_ramps_monotonically() {
        assert_eq!(velocity_feedback_blend(0.0625, 0.0), 0.0625);
        assert_eq!(velocity_feedback_blend(0.0625, -4.0), 0.0625);
        assert_eq!(velocity_feedback_blend(0.0625, f32::NAN), 0.0625);
        assert_eq!(velocity_feedback_blend(0.0625, f32::INFINITY), 0.0625);

        let mid = velocity_feedback_blend(0.1, VELOCITY_FEEDBACK_HALF_PX);
        let expected_mid = 0.1 + (VELOCITY_FEEDBACK_MAX_BLEND - 0.1) * 0.5;
        assert!((mid - expected_mid).abs() < 1e-6, "mid={mid}");

        let fast = velocity_feedback_blend(0.1, 1000.0);
        assert!(fast > 0.84 && fast <= VELOCITY_FEEDBACK_MAX_BLEND);

        // When base_blend is already above VELOCITY_FEEDBACK_MAX_BLEND (e.g. first frame 1.0),
        // it must never drop below base_blend.
        assert_eq!(velocity_feedback_blend(1.0, 5.0), 1.0);
        assert_eq!(velocity_feedback_blend(0.92, 10.0), 0.92);
        // Out-of-range base blends clamp to [0, 1].
        assert_eq!(velocity_feedback_blend(-0.5, 0.0), 0.0);
        assert_eq!(velocity_feedback_blend(1.5, 0.0), 1.0);
    }

    /// `velocity_history_weight` is the exact complement of
    /// `velocity_feedback_blend` and is strictly non-increasing in velocity.
    #[test]
    fn velocity_history_weight_is_complementary_and_non_increasing() {
        let mut prev = velocity_history_weight(0.0625, 0.0);
        assert!((prev - (1.0 - 0.0625)).abs() < 1e-6);
        for step in 1..=80 {
            let v = step as f32 * 0.5;
            let w = velocity_history_weight(0.0625, v);
            assert!((w + velocity_feedback_blend(0.0625, v) - 1.0).abs() < 1e-6);
            assert!(w <= prev + 1e-7, "non-monotonic at v={v}: {w} > {prev}");
            prev = w;
        }
        assert!(prev >= 1.0 - VELOCITY_FEEDBACK_MAX_BLEND - 1e-6);
        assert_eq!(velocity_history_weight(1.0, 8.0), 0.0);
    }

    /// `karis_luma_blend_motion` matches `karis_luma_blend` bit-for-bit when
    /// `motion_t == 0`, relaxes contrast damping as `motion_t -> 1` so moving
    /// high-contrast edges preserve freshness, and clamps out-of-range `motion_t`.
    #[test]
    fn karis_luma_blend_motion_relaxes_damping_in_motion_and_matches_still() {
        let hist = [0.1, 0.1, 0.1];
        let cur = [2.0, 2.0, 2.0];
        assert_eq!(
            karis_luma_blend_motion(hist, cur, 0.2, 0.0),
            karis_luma_blend(hist, cur, 0.2)
        );
        assert_eq!(
            karis_luma_blend_motion(hist, cur, 0.2, -1.0),
            karis_luma_blend(hist, cur, 0.2)
        );

        let still = karis_luma_blend_motion(hist, cur, 0.5, 0.0);
        let moving = karis_luma_blend_motion(hist, cur, 0.5, 1.0);
        assert!(
            moving[0] > still[0] + 0.15,
            "moving ({}) should trust current more than still ({})",
            moving[0],
            still[0]
        );
        assert_eq!(
            karis_luma_blend_motion(hist, cur, 0.5, 5.0),
            karis_luma_blend_motion(hist, cur, 0.5, 1.0)
        );
        assert_eq!(karis_luma_blend_motion(hist, cur, 1.0, 0.5), cur);
    }

    /// `upscale_proximity_weight` damps far-from-centre samples when still,
    /// boosts dead-centre samples up to 1.5, and relaxes distant samples to at
    /// least `1.0` under full motion while handling edge inputs safely.
    #[test]
    fn upscale_proximity_weight_damps_distant_still_samples_and_relaxes_in_motion() {
        let center_still = upscale_proximity_weight(0.0, 0.75, 0.0);
        assert!((center_still - 1.5).abs() < 1e-6);

        let far_still = upscale_proximity_weight(0.5, 0.75, 0.0);
        assert!(far_still < 0.35, "far_still={far_still}");

        let far_moving = upscale_proximity_weight(0.5, 0.75, 1.0);
        assert!((far_moving - 1.0).abs() < 1e-6, "far_moving={far_moving}");

        // Dead-centre boost (> 1.0) stays preserved even in full motion.
        let center_moving = upscale_proximity_weight(0.0, 0.75, 1.0);
        assert!((center_moving - 1.5).abs() < 1e-6);

        // Monotonic in motion_t for distant samples; safe on zero/NaN inputs.
        let far_mid = upscale_proximity_weight(0.5, 0.75, 0.5);
        assert!(far_mid > far_still && far_mid < far_moving);
        assert!((upscale_proximity_weight(f32::NAN, f32::NAN, 0.0) - 1.5).abs() < 1e-6);
        assert!(upscale_proximity_weight(0.25, 0.0, 0.0).is_finite());
    }
}
