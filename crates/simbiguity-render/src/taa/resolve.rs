//! Full-frame RGB CPU reference of `site/js/shaders/taa.frag` and
//! `site/js/shaders/wgsl/taa.wgsl`: jitter-aware temporal upscaling, 3 × 3
//! closest-depth dilation, Catmull-Rom history, YCoCg variance clipping,
//! linear-depth disocclusion rejection, and Karis luminance-weighted blending.

use simbiguity_math::{float, Mat4};

use super::sampling::{
    clip_aabb_ycocg, disocclusion_factor_band, karis_luma_blend_motion, linearize_depth,
    rgb_to_ycocg, sample_catmull_rom, upscale_proximity_weight, velocity_feedback_blend,
    ycocg_to_rgb,
};
use super::{VARIANCE_CLIP_GAMMA_MOVING, VARIANCE_CLIP_GAMMA_STILL};

/// Parameters controlling one [`resolve_frame`] temporal AA / upscaling pass.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TaaResolveParams {
    /// Base blend factor from [`super::TaaFrame::blend`] (`1.0` = no history).
    pub blend: f32,
    /// This frame's Halton sub-pixel jitter `(dx, dy)` in internal render pixels.
    pub jitter: [f32; 2],
    /// Camera clip-space reprojection matrix (`this unjittered clip -> prev unjittered clip`).
    pub reproject: Mat4,
    /// `true` when per-pixel velocity vectors are provided in [`TaaResolveInputs::velocity`].
    pub use_velocity: bool,
    /// Perspective linear-depth coefficients `[proj_a, proj_b]` (`proj_b == 0` disables depth disocclusion).
    pub depth_proj: [f32; 2],
}

/// Borrowed image inputs for one [`resolve_frame`] CPU reference pass.
pub struct TaaResolveInputs<'a> {
    /// This frame's jittered render buffer (`render_width × render_height`).
    pub current: &'a [[f32; 3]],
    /// This frame's hardware depth buffer in `[0, 1]` (`render_width × render_height`).
    pub depth: &'a [f32],
    /// Optional screen-space UV velocity buffer (`render_width × render_height`),
    /// each entry `[vx, vy]` where `prev_uv = uv - vel`.
    pub velocity: Option<&'a [[f32; 2]]>,
    /// Previous frame's resolved colour history (`display_width × display_height`).
    pub history: &'a [[f32; 3]],
    /// Previous frame's stored linear depth (`display_width × display_height`, optional).
    pub history_depth: Option<&'a [f32]>,
    /// Internal render width (pixels).
    pub render_width: usize,
    /// Internal render height (pixels).
    pub render_height: usize,
    /// Native display/history width (pixels).
    pub display_width: usize,
    /// Native display/history height (pixels).
    pub display_height: usize,
}

/// Output of one [`resolve_frame`] CPU reference pass at display resolution.
#[derive(Debug, Clone, PartialEq)]
pub struct TaaResolveOutput {
    /// Resolved native-resolution linear RGB image (`display_width × display_height`).
    pub color: alloc::vec::Vec<[f32; 3]>,
    /// Stored linear depth (`display_width × display_height`), mirrored in GPU history `.a`.
    pub depth: alloc::vec::Vec<f32>,
}

/// Precomputed per-frame metadata shared across every display pixel.
struct ResolveContext {
    inv_rw: f32,
    inv_rh: f32,
    inv_dw: f32,
    inv_dh: f32,
    scale: f32,
    upscaling: bool,
    has_depth: bool,
    has_depth_proj: bool,
    has_hist_depth: bool,
    has_vel: bool,
}

/// 3 × 3 YCoCg neighbourhood moments, closest foreground depth, and upscaler reconstruction.
struct Neighbourhood {
    m1: [f32; 3],
    m2: [f32; 3],
    nb_min: [f32; 3],
    nb_max: [f32; 3],
    current: [f32; 3],
    center_depth: f32,
    min_depth: f32,
    max_depth: f32,
    closest_x: usize,
    closest_y: usize,
    min_r2: f32,
}

/// Gathers 3 × 3 YCoCg colour moments, closest foreground depth, and compact
/// quartic upscaler reconstruction around display UV `(u, v)`.
fn gather_neighbourhood(
    inputs: &TaaResolveInputs<'_>,
    ctx: &ResolveContext,
    jitter: [f32; 2],
    u: f32,
    v: f32,
) -> Neighbourhood {
    let rw = inputs.render_width;
    let rh = inputs.render_height;
    let p_jit_x = if ctx.upscaling {
        u * rw as f32 + jitter[0]
    } else {
        u * rw as f32
    };
    let p_jit_y = if ctx.upscaling {
        v * rh as f32 + jitter[1]
    } else {
        v * rh as f32
    };
    let max_x = (rw - 1) as isize;
    let max_y = (rh - 1) as isize;
    let base_x = (float::floor(f64::from(p_jit_x)) as isize)
        .max(0)
        .min(max_x) as usize;
    let base_y = (float::floor(f64::from(p_jit_y)) as isize)
        .max(0)
        .min(max_y) as usize;

    let mut m1 = [0.0f32; 3];
    let mut m2 = [0.0f32; 3];
    let mut nb_min = [f32::INFINITY; 3];
    let mut nb_max = [f32::NEG_INFINITY; 3];
    let mut min_depth = f32::INFINITY;
    let mut max_depth = 0.0f32;
    let mut closest_x = base_x;
    let mut closest_y = base_y;
    let mut recon_sum = [0.0f32; 3];
    let mut recon_w = 0.0f32;
    let mut min_r2 = f32::INFINITY;

    for oy in -1isize..=1 {
        let ty = (base_y as isize + oy).max(0).min(max_y) as usize;
        for ox in -1isize..=1 {
            let tx = (base_x as isize + ox).max(0).min(max_x) as usize;
            let idx = ty * rw + tx;
            let c = inputs.current[idx];
            let ycc = rgb_to_ycocg(c);
            for k in 0..3 {
                m1[k] += ycc[k];
                m2[k] += ycc[k] * ycc[k];
                nb_min[k] = nb_min[k].min(ycc[k]);
                nb_max[k] = nb_max[k].max(ycc[k]);
            }
            if ctx.has_depth {
                let d = inputs.depth[idx];
                if d < min_depth {
                    min_depth = d;
                    closest_x = tx;
                    closest_y = ty;
                }
                max_depth = max_depth.max(d);
            }
            if ctx.upscaling {
                let rx = (tx as f32 + 0.5) - p_jit_x;
                let ry = (ty as f32 + 0.5) - p_jit_y;
                let r2 = rx * rx + ry * ry;
                min_r2 = min_r2.min(r2);
                if r2 < 1.0 {
                    let w = (1.0 - r2) * (1.0 - r2);
                    for k in 0..3 {
                        recon_sum[k] += c[k] * w;
                    }
                    recon_w += w;
                }
            }
        }
    }

    let inv9 = 1.0 / 9.0;
    for k in 0..3 {
        m1[k] *= inv9;
        m2[k] *= inv9;
    }
    let current = if ctx.upscaling && recon_w > 1e-6 {
        [
            recon_sum[0] / recon_w,
            recon_sum[1] / recon_w,
            recon_sum[2] / recon_w,
        ]
    } else {
        inputs.current[base_y * rw + base_x]
    };
    let center_depth = if ctx.has_depth {
        inputs.depth[base_y * rw + base_x]
    } else {
        0.5
    };
    if !ctx.has_depth {
        min_depth = 0.5;
        max_depth = 0.5;
    }

    Neighbourhood {
        m1,
        m2,
        nb_min,
        nb_max,
        current,
        center_depth,
        min_depth,
        max_depth,
        closest_x,
        closest_y,
        min_r2,
    }
}

/// Reprojects screen UV `(su, sv)` and hardware depth `sd` into the previous
/// frame's screen UV and hardware depth using `reproject`.
#[inline]
fn reproject_uv_depth(reproject: &Mat4, su: f32, sv: f32, sd: f32) -> ([f32; 2], f32) {
    let cx = f64::from(su * 2.0 - 1.0);
    let cy = f64::from(sv * 2.0 - 1.0);
    let cz = f64::from(sd * 2.0 - 1.0);
    let m = &reproject.m;
    let px = m[0] * cx + m[4] * cy + m[8] * cz + m[12];
    let py = m[1] * cx + m[5] * cy + m[9] * cz + m[13];
    let pz = m[2] * cx + m[6] * cy + m[10] * cz + m[14];
    let pw = m[3] * cx + m[7] * cy + m[11] * cz + m[15];
    let inv_w = if pw.abs() > 1e-12 { 1.0 / pw } else { 1.0 };
    (
        [
            (px * inv_w * 0.5 + 0.5) as f32,
            (py * inv_w * 0.5 + 0.5) as f32,
        ],
        (pz * inv_w * 0.5 + 0.5) as f32,
    )
}

/// Evaluates linear-depth disocclusion against the 2 × 2 history depth footprint.
fn compute_disocclusion(
    inputs: &TaaResolveInputs<'_>,
    params: &TaaResolveParams,
    uvs: [[f32; 2]; 2],
    nb: &Neighbourhood,
    curr_z: f32,
    vel_px: f32,
    is_moving_node: bool,
) -> f32 {
    let [uv, prev_uv] = uvs;
    let Some(hd) = inputs.history_depth else {
        return 0.0;
    };
    let dw = inputs.display_width;
    let dh = inputs.display_height;
    let expected_prev_z = if is_moving_node {
        curr_z
    } else {
        let (_, prev_d01) = reproject_uv_depth(&params.reproject, uv[0], uv[1], nb.center_depth);
        linearize_depth(prev_d01, params.depth_proj[0], params.depth_proj[1])
    };
    let (z_lo, z_hi) = if !is_moving_node && vel_px < 0.25 {
        let z_near = linearize_depth(nb.min_depth, params.depth_proj[0], params.depth_proj[1]);
        let z_far = linearize_depth(nb.max_depth, params.depth_proj[0], params.depth_proj[1]);
        (
            expected_prev_z.min(z_near.min(z_far)),
            expected_prev_z.max(z_near.max(z_far)),
        )
    } else {
        (expected_prev_z, expected_prev_z)
    };
    let hx0 = float::floor(f64::from(prev_uv[0] * dw as f32 - 0.5)) as isize;
    let hy0 = float::floor(f64::from(prev_uv[1] * dh as f32 - 0.5)) as isize;
    let fetch_z = |ix: isize, iy: isize| -> f32 {
        let cx = ix.max(0).min((dw - 1) as isize) as usize;
        let cy = iy.max(0).min((dh - 1) as isize) as usize;
        hd[cy * dw + cx]
    };
    let z2x2 = [
        fetch_z(hx0, hy0),
        fetch_z(hx0 + 1, hy0),
        fetch_z(hx0, hy0 + 1),
        fetch_z(hx0 + 1, hy0 + 1),
    ];
    disocclusion_factor_band(z_lo, z_hi, z2x2)
}

/// Clips `history_raw` in perceptual YCoCg space against the motion-tightened
/// variance AABB intersected with the 3 × 3 neighbourhood bounds.
fn variance_clip_history(
    nb: &Neighbourhood,
    history_raw: [f32; 3],
    vel: [f32; 2],
    dw: usize,
    dh: usize,
    disocc: f32,
) -> [f32; 3] {
    let vel_px_x = vel[0] * dw as f32;
    let vel_px_y = vel[1] * dh as f32;
    let vel_px = float::sqrt(f64::from(vel_px_x * vel_px_x + vel_px_y * vel_px_y)) as f32;
    let motion_t = simbiguity_math::clamp_f32(vel_px / 2.0, 0.0, 1.0).max(disocc);
    let gamma = VARIANCE_CLIP_GAMMA_STILL
        + (VARIANCE_CLIP_GAMMA_MOVING - VARIANCE_CLIP_GAMMA_STILL) * motion_t;
    let mut aabb_min = [0.0f32; 3];
    let mut aabb_max = [0.0f32; 3];
    for k in 0..3 {
        let var = (nb.m2[k] - nb.m1[k] * nb.m1[k]).max(0.0);
        let sigma = float::sqrt(f64::from(var)) as f32;
        aabb_min[k] = nb.nb_min[k].max(nb.m1[k] - gamma * sigma);
        aabb_max[k] = nb.nb_max[k].min(nb.m1[k] + gamma * sigma);
    }
    let clipped = ycocg_to_rgb(clip_aabb_ycocg(
        aabb_min,
        aabb_max,
        rgb_to_ycocg(history_raw),
    ));
    [
        clipped[0].max(0.0),
        clipped[1].max(0.0),
        clipped[2].max(0.0),
    ]
}

/// Resolves one native display pixel `(dx, dy)` into `(resolved_rgb, linear_depth)`.
fn resolve_pixel(
    inputs: &TaaResolveInputs<'_>,
    params: &TaaResolveParams,
    ctx: &ResolveContext,
    dx: usize,
    dy: usize,
) -> ([f32; 3], f32) {
    let u = (dx as f32 + 0.5) * ctx.inv_dw;
    let v = (dy as f32 + 0.5) * ctx.inv_dh;
    let nb = gather_neighbourhood(inputs, ctx, params.jitter, u, v);

    let dilated_u = (nb.closest_x as f32 + 0.5) * ctx.inv_rw;
    let dilated_v = (nb.closest_y as f32 + 0.5) * ctx.inv_rh;
    let (cam_prev_dilated, _) =
        reproject_uv_depth(&params.reproject, dilated_u, dilated_v, nb.min_depth);
    let cam_vel = [
        dilated_u - cam_prev_dilated[0],
        dilated_v - cam_prev_dilated[1],
    ];
    let (vel, is_moving_node) = if let (true, Some(vels)) = (ctx.has_vel, inputs.velocity) {
        let v_node = vels[nb.closest_y * inputs.render_width + nb.closest_x];
        let dvx = v_node[0] - cam_vel[0];
        let dvy = v_node[1] - cam_vel[1];
        (v_node, dvx * dvx + dvy * dvy > 1e-8)
    } else {
        (cam_vel, false)
    };
    let prev_u = u - vel[0];
    let prev_v = v - vel[1];

    let curr_z = if ctx.has_depth_proj {
        linearize_depth(nb.center_depth, params.depth_proj[0], params.depth_proj[1])
    } else {
        1.0
    };
    let vel_px_x = vel[0] * inputs.display_width as f32;
    let vel_px_y = vel[1] * inputs.display_height as f32;
    let vel_px = float::sqrt(f64::from(vel_px_x * vel_px_x + vel_px_y * vel_px_y)) as f32;
    let offscreen = !(0.0..=1.0).contains(&prev_u) || !(0.0..=1.0).contains(&prev_v);
    let disocc = if offscreen {
        1.0
    } else if ctx.has_depth_proj && ctx.has_hist_depth {
        compute_disocclusion(
            inputs,
            params,
            [[u, v], [prev_u, prev_v]],
            &nb,
            curr_z,
            vel_px,
            is_moving_node,
        )
    } else {
        0.0
    };

    let history_raw = sample_catmull_rom(
        inputs.history,
        inputs.display_width,
        inputs.display_height,
        [prev_u, prev_v],
    );
    let history = variance_clip_history(
        &nb,
        history_raw,
        vel,
        inputs.display_width,
        inputs.display_height,
        disocc,
    );

    let motion_t = simbiguity_math::clamp_f32(vel_px / 2.0, 0.0, 1.0).max(disocc);
    let mut blend = velocity_feedback_blend(params.blend, vel_px);
    if disocc > 0.0 {
        blend = blend.max(disocc);
    }
    if offscreen {
        blend = 1.0;
    }
    if ctx.upscaling && blend < 0.99 && disocc < 0.5 {
        let prox_weight = upscale_proximity_weight(nb.min_r2, ctx.scale, motion_t);
        blend = simbiguity_math::clamp_f32(blend * prox_weight, 0.0, 1.0);
    }

    (
        karis_luma_blend_motion(history, nb.current, blend, motion_t),
        curr_z,
    )
}

/// Full RGB CPU reference of `site/js/shaders/taa.frag` and `site/js/shaders/wgsl/taa.wgsl`:
///
/// - compact quartic jitter-aware sample reconstruction + display-pixel proximity
///   weighting when `render_size < display_size` (50–77 % temporal upscaling);
/// - 3 × 3 closest-depth motion-vector dilation;
/// - 5-tap Catmull-Rom bicubic history sampling;
/// - perceptual YCoCg variance clipping (`m1 ± γ·σ` intersected with 3 × 3 bounds);
/// - linear-depth disocclusion rejection;
/// - Karis luminance-weighted temporal accumulation.
pub fn resolve_frame(inputs: &TaaResolveInputs<'_>, params: &TaaResolveParams) -> TaaResolveOutput {
    let rw = inputs.render_width;
    let rh = inputs.render_height;
    let dw = inputs.display_width;
    let dh = inputs.display_height;
    let r_len = rw.saturating_mul(rh);
    let d_len = dw.saturating_mul(dh);
    if r_len == 0 || d_len == 0 || inputs.current.len() != r_len || inputs.history.len() != d_len {
        return TaaResolveOutput {
            color: alloc::vec![[0.0; 3]; d_len],
            depth: alloc::vec![1.0; d_len],
        };
    }

    let inv_rw = 1.0 / rw as f32;
    let inv_rh = 1.0 / rh as f32;
    let inv_dw = 1.0 / dw as f32;
    let inv_dh = 1.0 / dh as f32;
    let scale = (rw as f32 * inv_dw).min(rh as f32 * inv_dh);
    let ctx = ResolveContext {
        inv_rw,
        inv_rh,
        inv_dw,
        inv_dh,
        scale,
        upscaling: scale < 0.999,
        has_depth: inputs.depth.len() == r_len,
        has_depth_proj: params.depth_proj[1].abs() > 1e-6,
        has_hist_depth: inputs.history_depth.is_some_and(|hd| hd.len() == d_len),
        has_vel: params.use_velocity && inputs.velocity.is_some_and(|v| v.len() == r_len),
    };

    let mut out_color = alloc::vec::Vec::with_capacity(d_len);
    let mut out_depth = alloc::vec::Vec::with_capacity(d_len);
    for dy in 0..dh {
        for dx in 0..dw {
            let (color, depth) = resolve_pixel(inputs, params, &ctx, dx, dy);
            out_color.push(color);
            out_depth.push(depth);
        }
    }

    TaaResolveOutput {
        color: out_color,
        depth: out_depth,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    /// Mismatched or empty inputs return safe zeroed display buffers without panicking.
    #[test]
    fn resolve_frame_handles_empty_and_mismatched_buffers() {
        let params = TaaResolveParams {
            blend: 0.1,
            jitter: [0.0, 0.0],
            reproject: Mat4::IDENTITY,
            use_velocity: false,
            depth_proj: [0.0, 0.0],
        };
        let inputs = TaaResolveInputs {
            current: &[[0.5; 3]; 3],
            depth: &[0.5; 3],
            velocity: None,
            history: &[[0.5; 3]; 4],
            history_depth: None,
            render_width: 2,
            render_height: 2,
            display_width: 2,
            display_height: 2,
        };
        let out = resolve_frame(&inputs, &params);
        assert_eq!(out.color.len(), 4);
        assert_eq!(out.depth.len(), 4);
    }

    /// Linear-depth disocclusion rejects stale foreground history immediately on
    /// frame 1 when a foreground object moves away to uncover deeper background.
    #[test]
    fn resolve_frame_rejects_stale_history_on_depth_disocclusion() {
        let (w, h) = (8usize, 8usize);
        let proj = Mat4::perspective(1.0, 1.0, 0.1, 100.0);
        let depth_proj = [proj.m[10] as f32, proj.m[14] as f32];
        let z_to_d01 = |z: f64| {
            let cz = proj.m[10] * (-z) + proj.m[14];
            let cw = proj.m[11] * (-z);
            ((cz / cw) * 0.5 + 0.5) as f32
        };
        let bg_color = [0.15, 0.25, 0.35];
        let fg_color = [1.0, 0.2, 0.1];
        let current = vec![bg_color; w * h];
        let depth = vec![z_to_d01(8.0); w * h];
        // Previous frame had a close foreground object (z = 2 m) at the centre.
        let mut history = vec![bg_color; w * h];
        let mut hist_depth = vec![8.0f32; w * h];
        for y in 2..6 {
            for x in 2..6 {
                history[y * w + x] = fg_color;
                hist_depth[y * w + x] = 2.0;
            }
        }
        let params = TaaResolveParams {
            blend: 0.0625,
            jitter: [0.0, 0.0],
            reproject: Mat4::IDENTITY,
            use_velocity: false,
            depth_proj,
        };
        let inputs = TaaResolveInputs {
            current: &current,
            depth: &depth,
            velocity: None,
            history: &history,
            history_depth: Some(&hist_depth),
            render_width: w,
            render_height: h,
            display_width: w,
            display_height: h,
        };
        let out = resolve_frame(&inputs, &params);
        let c = out.color[4 * w + 4];
        for k in 0..3 {
            assert!(
                (c[k] - bg_color[k]).abs() < 1e-4,
                "disoccluded centre leaked foreground ghost: {c:?} vs {bg_color:?}"
            );
        }
        assert!((out.depth[4 * w + 4] - 8.0).abs() < 1e-2);
    }

    /// Temporal upscaling from 67 % internal resolution (`16 × 16` -> `24 × 24`)
    /// converges to the underlying high-frequency stripe pattern over jittered frames.
    #[test]
    fn resolve_frame_upscales_67pct_jittered_samples_to_native_detail() {
        let (rw, rh) = (16usize, 16usize);
        let (dw, dh) = (24usize, 24usize);
        let sample_scene = |u: f64, v: f64| -> [f32; 3] {
            let stripe = simbiguity_math::float::sin(u * core::f64::consts::TAU * 4.0) * 0.5 + 0.5;
            let grad = v as f32;
            [0.2 + 0.6 * stripe as f32, 0.25 + 0.4 * grad, 0.35]
        };
        let mut history = vec![[0.0; 3]; dw * dh];
        let mut hist_depth = vec![4.0f32; dw * dh];
        let depth = vec![0.5f32; rw * rh];
        let mut taa = crate::taa::TaaHistory::new();
        let vp = Mat4::IDENTITY;
        for _ in 0..36 {
            let frame = taa.begin_scaled(&vp, rw as u32, rh as u32, dw as u32, dh as u32);
            let mut cur = alloc::vec::Vec::with_capacity(rw * rh);
            for y in 0..rh {
                for x in 0..rw {
                    let u = (x as f64 + 0.5 - f64::from(frame.jitter[0])) / rw as f64;
                    let v = (y as f64 + 0.5 - f64::from(frame.jitter[1])) / rh as f64;
                    cur.push(sample_scene(u, v));
                }
            }
            let params = TaaResolveParams {
                blend: frame.blend,
                jitter: frame.jitter,
                reproject: frame.reproject,
                use_velocity: false,
                depth_proj: [0.0, 0.0],
            };
            let inputs = TaaResolveInputs {
                current: &cur,
                depth: &depth,
                velocity: None,
                history: &history,
                history_depth: Some(&hist_depth),
                render_width: rw,
                render_height: rh,
                display_width: dw,
                display_height: dh,
            };
            let out = resolve_frame(&inputs, &params);
            history = out.color;
            hist_depth = out.depth;
        }
        let mut mae = 0.0f32;
        for y in 2..(dh - 2) {
            for x in 2..(dw - 2) {
                let truth =
                    sample_scene((x as f64 + 0.5) / dw as f64, (y as f64 + 0.5) / dh as f64);
                let got = history[y * dw + x];
                for k in 0..3 {
                    mae += (got[k] - truth[k]).abs();
                }
            }
        }
        mae /= ((dw - 4) * (dh - 4) * 3) as f32;
        assert!(
            mae < 0.03,
            "67% upscaler reconstruction MAE {mae:.4} exceeded 0.03"
        );
    }

    /// Moving pixels receive a monotonically higher current-frame blend via
    /// velocity-weighted feedback, preserving crisp edges relative to still-blend history.
    #[test]
    fn resolve_frame_raises_blend_and_stays_sharp_under_pixel_velocity() {
        let (w, h) = (16usize, 8usize);
        let mut current = vec![[0.15f32, 0.15, 0.15]; w * h];
        let mut history = vec![[0.15f32, 0.15, 0.15]; w * h];
        for y in 0..h {
            for x in 8..w {
                current[y * w + x] = [0.85, 0.85, 0.85];
            }
            for x in 0..w {
                // Slightly blurred prior history around the edge.
                let v = if x < 4 {
                    0.15
                } else if x > 8 {
                    0.85
                } else {
                    0.45
                };
                history[y * w + x] = [v, v, v];
            }
        }
        let depth = vec![0.5f32; w * h];
        let slow_vel = vec![[0.25 / w as f32, 0.0]; w * h];
        let fast_vel = vec![[4.0 / w as f32, 0.0]; w * h];
        let run = |vel: &[[f32; 2]]| {
            resolve_frame(
                &TaaResolveInputs {
                    current: &current,
                    depth: &depth,
                    velocity: Some(vel),
                    history: &history,
                    history_depth: None,
                    render_width: w,
                    render_height: h,
                    display_width: w,
                    display_height: h,
                },
                &TaaResolveParams {
                    blend: 0.1,
                    jitter: [0.0, 0.0],
                    reproject: Mat4::IDENTITY,
                    use_velocity: true,
                    depth_proj: [0.0, 0.0],
                },
            )
        };
        let slow = run(&slow_vel);
        let fast = run(&fast_vel);
        // At pixel (8, 4) right on the bright side of the step edge, fast velocity
        // trusts the fresh current pixel far more than slow velocity does.
        let idx = 4 * w + 8;
        assert!(
            fast.color[idx][0] > slow.color[idx][0] + 0.1,
            "fast={} should be crisper than slow={}",
            fast.color[idx][0],
            slow.color[idx][0]
        );
    }
}
