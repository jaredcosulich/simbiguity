//! Four-lane [`F32x4`] SIMD and bit-identical scalar row evaluators for
//! [`crate::Storm`] 2D output grids.

use core::f64::consts::PI;

use simbiguity_math::float;
use simbiguity_math::simd::F32x4;

use crate::rainbands::{RadialLutEntry, RainbandParams, StormGridBuffers, RADIAL_LUT_LEN};
use crate::storm_types::{StormConfig, StormState};
use crate::vortex::HollandVortex;

const MAX_LUT_IDX: usize = RADIAL_LUT_LEN - 1;
const INV_SPIRAL_SPAN: f32 = 1.0 / (0.76 - 0.14);

struct RowEvalCtx {
    x0: f32,
    cell_dx: f32,
    inv_dr: f32,
    sin_in: f32,
    cos_in: f32,
    spin: f32,
    band_coh: f32,
    one_minus_coh_03: f32,
    has_coriolis: bool,
}

#[cfg_attr(not(target_arch = "wasm32"), inline(always))]
fn store_f32x4_to_f64(dst: &mut [f64], ix: usize, v: F32x4) {
    let [a0, a1, a2, a3] = v.to_array();
    dst[ix] = f64::from(a0);
    dst[ix + 1] = f64::from(a1);
    dst[ix + 2] = f64::from(a2);
    dst[ix + 3] = f64::from(a3);
}

#[cfg_attr(not(target_arch = "wasm32"), inline(always))]
fn eval_coriolis_cell(
    ctx: &RowEvalCtx,
    dx: f32,
    dy: f32,
    dy2: f32,
    lut: &[RadialLutEntry; RADIAL_LUT_LEN],
) -> (f64, f64, f64, f64, f64, f64) {
    let r2 = dx * dx + dy2;
    let inv_r = fast_inv_sqrt_f32(r2);
    let r = r2 * inv_r;
    let idx = ((r * ctx.inv_dr + 0.5) as usize).min(MAX_LUT_IDX) & MAX_LUT_IDX;
    let e = &lut[idx];

    let rx = dx * inv_r;
    let ry = dy * inv_r;
    let tx = -ctx.spin * ry;
    let ty = ctx.spin * rx;
    let ux = e.v_sfc * (ctx.cos_in * tx - ctx.sin_in * rx) + e.trans_x;
    let vy = e.v_sfc * (ctx.cos_in * ty - ctx.sin_in * ry) + e.trans_y;
    let s2 = ux * ux + vy * vy + 1e-12;
    let spd = s2 * fast_inv_sqrt_f32(s2);

    let cos2t = rx * rx - ry * ry;
    let sin2t = 2.0 * ry * rx;
    let cos3t = cos2t * rx - sin2t * ry;
    let sin3t = sin2t * rx + cos2t * ry;

    let band2 = 0.5 + 0.5 * (cos2t * e.cos2 - ctx.spin * sin2t * e.sin2);
    let band3 = 0.5 + 0.5 * (cos3t * e.cos3 - ctx.spin * sin3t * e.sin3);
    let principal = band2 * band2 * band2;
    let secondary = band3 * band3;

    let spiral_raw = 0.68 * principal + 0.32 * secondary;
    let st = float::clamp_f32((spiral_raw - 0.14) * INV_SPIRAL_SPAN, 0.0, 1.0);
    let spiral_signal =
        st * st * (3.0 - 2.0 * st) * ctx.band_coh + spiral_raw * ctx.one_minus_coh_03;
    let cov = float::clamp_f32(
        e.eyewall_cov + e.outer_cov * (0.09 + 0.95 * spiral_signal),
        0.0,
        1.0,
    );
    let rain_mult = (0.35_f32 + 0.95 * (e.eyewall_cov + 0.65 * principal)).min(1.3);
    let rain = (e.rain_env * rain_mult).max(0.0);

    (
        f64::from(ux),
        f64::from(vy),
        f64::from(spd),
        f64::from(e.pressure_hpa),
        f64::from(rain),
        f64::from(cov),
    )
}

#[cfg_attr(not(target_arch = "wasm32"), inline(always))]
fn eval_equator_cell(
    ctx: &RowEvalCtx,
    dx: f32,
    dy: f32,
    dy2: f32,
    lut: &[RadialLutEntry; RADIAL_LUT_LEN],
) -> (f64, f64, f64, f64, f64, f64) {
    let r2 = dx * dx + dy2;
    let inv_r = fast_inv_sqrt_f32(r2);
    let r = r2 * inv_r;
    let idx = ((r * ctx.inv_dr + 0.5) as usize).min(MAX_LUT_IDX) & MAX_LUT_IDX;
    let e = &lut[idx];

    let rx = dx * inv_r;
    let ry = dy * inv_r;
    let ux = -e.v_sfc * ctx.sin_in * rx + e.trans_x;
    let vy = -e.v_sfc * ctx.sin_in * ry + e.trans_y;
    let s2 = ux * ux + vy * vy + 1e-12;
    let spd = s2 * fast_inv_sqrt_f32(s2);

    let cos2t = rx * rx - ry * ry;
    let sin2t = 2.0 * ry * rx;
    let cos3t = cos2t * rx - sin2t * ry;
    let band3 = 0.5 + 0.5 * (cos3t * e.cos3);
    let secondary = band3 * band3;

    (
        f64::from(ux),
        f64::from(vy),
        f64::from(spd),
        f64::from(e.pressure_hpa),
        f64::from((e.rain_env * 0.15 * secondary).max(0.0)),
        f64::from(float::clamp_f32(
            e.outer_cov * (0.08 + 0.36 * secondary),
            0.0,
            1.0,
        )),
    )
}

#[inline]
fn fill_coriolis_row<const USE_SIMD: bool>(
    ctx: &RowEvalCtx,
    dy: f32,
    lut: &[RadialLutEntry; RADIAL_LUT_LEN],
    row: usize,
    w: usize,
    grids: &mut StormGridBuffers<'_>,
) {
    let u_row = &mut grids.wind_u[row..row + w];
    let v_row = &mut grids.wind_v[row..row + w];
    let s_row = &mut grids.wind_speed[row..row + w];
    let p_row = &mut grids.pressure_hpa[row..row + w];
    let r_row = &mut grids.rain_rate_mm_h[row..row + w];
    let c_row = &mut grids.cloud_coverage[row..row + w];

    let dy2 = dy * dy + 1e-6;
    let mut dx = ctx.x0;
    let cell_dx = ctx.cell_dx;
    let simd_len = if USE_SIMD { w & !3 } else { 0 };
    let mut ix = 0;

    if simd_len > 0 {
        let dy_v = F32x4::splat(dy);
        let dy2_v = F32x4::splat(dy2);
        let inv_dr_v = F32x4::splat(ctx.inv_dr);
        let half_v = F32x4::splat(0.5);
        let spin_v = F32x4::splat(ctx.spin);
        let neg_spin_v = F32x4::splat(-ctx.spin);
        let cos_in_v = F32x4::splat(ctx.cos_in);
        let sin_in_v = F32x4::splat(ctx.sin_in);
        let eps12_v = F32x4::splat(1e-12);
        let zero_v = F32x4::splat(0.0);
        let one_v = F32x4::splat(1.0);
        let two_v = F32x4::splat(2.0);
        let three_v = F32x4::splat(3.0);
        let k068 = F32x4::splat(0.68);
        let k032 = F32x4::splat(0.32);
        let k014 = F32x4::splat(0.14);
        let inv_span_v = F32x4::splat(INV_SPIRAL_SPAN);
        let band_coh_v = F32x4::splat(ctx.band_coh);
        let one_minus_coh_v = F32x4::splat(ctx.one_minus_coh_03);
        let k009 = F32x4::splat(0.09);
        let k095 = F32x4::splat(0.95);
        let k035 = F32x4::splat(0.35);
        let k065 = F32x4::splat(0.65);
        let k13 = F32x4::splat(1.3);

        while ix < simd_len {
            let dx0 = dx;
            let dx1 = dx0 + cell_dx;
            let dx2 = dx1 + cell_dx;
            let dx3 = dx2 + cell_dx;
            dx = dx3 + cell_dx;
            let dx_v = F32x4::new(dx0, dx1, dx2, dx3);

            let r2 = dx_v * dx_v + dy2_v;
            let inv_r = fast_inv_sqrt_f32_x4(r2);
            let r = r2 * inv_r;
            let [ri0, ri1, ri2, ri3] = (r * inv_dr_v + half_v).to_array();
            let e0 = &lut[(ri0 as usize).min(MAX_LUT_IDX) & MAX_LUT_IDX];
            let e1 = &lut[(ri1 as usize).min(MAX_LUT_IDX) & MAX_LUT_IDX];
            let e2 = &lut[(ri2 as usize).min(MAX_LUT_IDX) & MAX_LUT_IDX];
            let e3 = &lut[(ri3 as usize).min(MAX_LUT_IDX) & MAX_LUT_IDX];

            let v_sfc = F32x4::new(e0.v_sfc, e1.v_sfc, e2.v_sfc, e3.v_sfc);
            let trans_x = F32x4::new(e0.trans_x, e1.trans_x, e2.trans_x, e3.trans_x);
            let trans_y = F32x4::new(e0.trans_y, e1.trans_y, e2.trans_y, e3.trans_y);
            let eyewall_cov = F32x4::new(
                e0.eyewall_cov,
                e1.eyewall_cov,
                e2.eyewall_cov,
                e3.eyewall_cov,
            );
            let outer_cov = F32x4::new(e0.outer_cov, e1.outer_cov, e2.outer_cov, e3.outer_cov);
            let rain_env = F32x4::new(e0.rain_env, e1.rain_env, e2.rain_env, e3.rain_env);
            let cos2 = F32x4::new(e0.cos2, e1.cos2, e2.cos2, e3.cos2);
            let sin2 = F32x4::new(e0.sin2, e1.sin2, e2.sin2, e3.sin2);
            let cos3 = F32x4::new(e0.cos3, e1.cos3, e2.cos3, e3.cos3);
            let sin3 = F32x4::new(e0.sin3, e1.sin3, e2.sin3, e3.sin3);

            let rx = dx_v * inv_r;
            let ry = dy_v * inv_r;
            let tx = neg_spin_v * ry;
            let ty = spin_v * rx;
            let ux = v_sfc * (cos_in_v * tx - sin_in_v * rx) + trans_x;
            let vy = v_sfc * (cos_in_v * ty - sin_in_v * ry) + trans_y;
            let s2 = ux * ux + vy * vy + eps12_v;
            let spd = s2 * fast_inv_sqrt_f32_x4(s2);

            let cos2t = rx * rx - ry * ry;
            let sin2t = two_v * ry * rx;
            let cos3t = cos2t * rx - sin2t * ry;
            let sin3t = sin2t * rx + cos2t * ry;

            let band2 = half_v + half_v * (cos2t * cos2 - spin_v * sin2t * sin2);
            let band3 = half_v + half_v * (cos3t * cos3 - spin_v * sin3t * sin3);
            let principal = band2 * band2 * band2;
            let secondary = band3 * band3;

            let spiral_raw = k068 * principal + k032 * secondary;
            let st = ((spiral_raw - k014) * inv_span_v).clamp(zero_v, one_v);
            let spiral_signal =
                st * st * (three_v - two_v * st) * band_coh_v + spiral_raw * one_minus_coh_v;
            let cov =
                (eyewall_cov + outer_cov * (k009 + k095 * spiral_signal)).clamp(zero_v, one_v);
            let rain_mult = (k035 + k095 * (eyewall_cov + k065 * principal)).min(k13);
            let rain = (rain_env * rain_mult).max(zero_v);

            store_f32x4_to_f64(u_row, ix, ux);
            store_f32x4_to_f64(v_row, ix, vy);
            store_f32x4_to_f64(s_row, ix, spd);
            p_row[ix] = f64::from(e0.pressure_hpa);
            p_row[ix + 1] = f64::from(e1.pressure_hpa);
            p_row[ix + 2] = f64::from(e2.pressure_hpa);
            p_row[ix + 3] = f64::from(e3.pressure_hpa);
            store_f32x4_to_f64(r_row, ix, rain);
            store_f32x4_to_f64(c_row, ix, cov);
            ix += 4;
        }
    }

    while ix < w {
        let (u, v, s, p, r, c) = eval_coriolis_cell(ctx, dx, dy, dy2, lut);
        u_row[ix] = u;
        v_row[ix] = v;
        s_row[ix] = s;
        p_row[ix] = p;
        r_row[ix] = r;
        c_row[ix] = c;
        dx += cell_dx;
        ix += 1;
    }
}

#[inline]
fn fill_equator_row<const USE_SIMD: bool>(
    ctx: &RowEvalCtx,
    dy: f32,
    lut: &[RadialLutEntry; RADIAL_LUT_LEN],
    row: usize,
    w: usize,
    grids: &mut StormGridBuffers<'_>,
) {
    let u_row = &mut grids.wind_u[row..row + w];
    let v_row = &mut grids.wind_v[row..row + w];
    let s_row = &mut grids.wind_speed[row..row + w];
    let p_row = &mut grids.pressure_hpa[row..row + w];
    let r_row = &mut grids.rain_rate_mm_h[row..row + w];
    let c_row = &mut grids.cloud_coverage[row..row + w];

    let dy2 = dy * dy + 1e-6;
    let mut dx = ctx.x0;
    let cell_dx = ctx.cell_dx;
    let simd_len = if USE_SIMD { w & !3 } else { 0 };
    let mut ix = 0;

    if simd_len > 0 {
        let dy_v = F32x4::splat(dy);
        let dy2_v = F32x4::splat(dy2);
        let inv_dr_v = F32x4::splat(ctx.inv_dr);
        let sin_in_v = F32x4::splat(ctx.sin_in);
        let half_v = F32x4::splat(0.5);
        let zero_v = F32x4::splat(0.0);
        let one_v = F32x4::splat(1.0);
        let two_v = F32x4::splat(2.0);
        let eps12_v = F32x4::splat(1e-12);
        let k015 = F32x4::splat(0.15);
        let k008 = F32x4::splat(0.08);
        let k036 = F32x4::splat(0.36);

        while ix < simd_len {
            let dx0 = dx;
            let dx1 = dx0 + cell_dx;
            let dx2 = dx1 + cell_dx;
            let dx3 = dx2 + cell_dx;
            dx = dx3 + cell_dx;
            let dx_v = F32x4::new(dx0, dx1, dx2, dx3);

            let r2 = dx_v * dx_v + dy2_v;
            let inv_r = fast_inv_sqrt_f32_x4(r2);
            let r = r2 * inv_r;
            let [ri0, ri1, ri2, ri3] = (r * inv_dr_v + half_v).to_array();
            let e0 = &lut[(ri0 as usize).min(MAX_LUT_IDX) & MAX_LUT_IDX];
            let e1 = &lut[(ri1 as usize).min(MAX_LUT_IDX) & MAX_LUT_IDX];
            let e2 = &lut[(ri2 as usize).min(MAX_LUT_IDX) & MAX_LUT_IDX];
            let e3 = &lut[(ri3 as usize).min(MAX_LUT_IDX) & MAX_LUT_IDX];

            let neg_v_sfc = -F32x4::new(e0.v_sfc, e1.v_sfc, e2.v_sfc, e3.v_sfc);
            let trans_x = F32x4::new(e0.trans_x, e1.trans_x, e2.trans_x, e3.trans_x);
            let trans_y = F32x4::new(e0.trans_y, e1.trans_y, e2.trans_y, e3.trans_y);
            let outer_cov = F32x4::new(e0.outer_cov, e1.outer_cov, e2.outer_cov, e3.outer_cov);
            let rain_env = F32x4::new(e0.rain_env, e1.rain_env, e2.rain_env, e3.rain_env);
            let cos3 = F32x4::new(e0.cos3, e1.cos3, e2.cos3, e3.cos3);

            let rx = dx_v * inv_r;
            let ry = dy_v * inv_r;
            let ux = neg_v_sfc * sin_in_v * rx + trans_x;
            let vy = neg_v_sfc * sin_in_v * ry + trans_y;
            let s2 = ux * ux + vy * vy + eps12_v;
            let spd = s2 * fast_inv_sqrt_f32_x4(s2);

            let cos2t = rx * rx - ry * ry;
            let sin2t = two_v * ry * rx;
            let cos3t = cos2t * rx - sin2t * ry;
            let band3 = half_v + half_v * (cos3t * cos3);
            let secondary = band3 * band3;

            let rain = (rain_env * k015 * secondary).max(zero_v);
            let cov = (outer_cov * (k008 + k036 * secondary)).clamp(zero_v, one_v);

            store_f32x4_to_f64(u_row, ix, ux);
            store_f32x4_to_f64(v_row, ix, vy);
            store_f32x4_to_f64(s_row, ix, spd);
            p_row[ix] = f64::from(e0.pressure_hpa);
            p_row[ix + 1] = f64::from(e1.pressure_hpa);
            p_row[ix + 2] = f64::from(e2.pressure_hpa);
            p_row[ix + 3] = f64::from(e3.pressure_hpa);
            store_f32x4_to_f64(r_row, ix, rain);
            store_f32x4_to_f64(c_row, ix, cov);
            ix += 4;
        }
    }

    while ix < w {
        let (u, v, s, p, r, c) = eval_equator_cell(ctx, dx, dy, dy2, lut);
        u_row[ix] = u;
        v_row[ix] = v;
        s_row[ix] = s;
        p_row[ix] = p;
        r_row[ix] = r;
        c_row[ix] = c;
        dx += cell_dx;
        ix += 1;
    }
}

#[allow(clippy::too_many_arguments)]
fn fill_storm_grids_impl<const USE_SIMD: bool>(
    config: &StormConfig,
    state: &StormState,
    vortex: &HollandVortex,
    params: &RainbandParams,
    lut: &[RadialLutEntry; RADIAL_LUT_LEN],
    inv_dr: f64,
    grids: &mut StormGridBuffers<'_>,
) {
    let w = config.grid_width;
    let h = config.grid_height;
    let domain = config.domain_size_m as f32;
    let half = 0.5 * domain;
    let cell_dx = domain / w as f32;
    let cell_dy = domain / h as f32;

    let inflow_rad = vortex.inflow_angle_deg * (PI / 180.0);
    let (sin_in_d, cos_in_d) = float::sin_cos(inflow_rad);
    let band_coh = params.band_coherence as f32;

    let ctx = RowEvalCtx {
        x0: -half + 0.5 * cell_dx - state.center_m.x as f32,
        cell_dx,
        inv_dr: inv_dr as f32,
        sin_in: sin_in_d as f32,
        cos_in: cos_in_d as f32,
        spin: params.spin as f32,
        band_coh,
        one_minus_coh_03: 0.30 * (1.0 - band_coh),
        has_coriolis: params.has_coriolis,
    };
    let y0 = -half + 0.5 * cell_dy - state.center_m.y as f32;

    for iy in 0..h {
        let dy = y0 + iy as f32 * cell_dy;
        let row = iy * w;
        if ctx.has_coriolis {
            fill_coriolis_row::<USE_SIMD>(&ctx, dy, lut, row, w, grids);
        } else {
            fill_equator_row::<USE_SIMD>(&ctx, dy, lut, row, w, grids);
        }
    }
}

/// Evaluates all six 2D output grids using L1-resident LUT lookup and
/// double/triple-angle trig identities (zero transcendentals per pixel).
pub(crate) fn fill_storm_grids(
    config: &StormConfig,
    state: &StormState,
    vortex: &HollandVortex,
    params: &RainbandParams,
    lut: &[RadialLutEntry; RADIAL_LUT_LEN],
    inv_dr: f64,
    grids: &mut StormGridBuffers<'_>,
) {
    fill_storm_grids_impl::<true>(config, state, vortex, params, lut, inv_dr, grids);
}

/// Scalar reference twin of [`fill_storm_grids`].
pub(crate) fn fill_storm_grids_scalar(
    config: &StormConfig,
    state: &StormState,
    vortex: &HollandVortex,
    params: &RainbandParams,
    lut: &[RadialLutEntry; RADIAL_LUT_LEN],
    inv_dr: f64,
    grids: &mut StormGridBuffers<'_>,
) {
    fill_storm_grids_impl::<false>(config, state, vortex, params, lut, inv_dr, grids);
}

#[inline(always)]
fn fast_inv_sqrt_f32(x: f32) -> f32 {
    let half = 0.5 * x;
    let y = f32::from_bits(0x5f37_5a86 - (x.to_bits() >> 1));
    y * (1.5 - half * y * y)
}

#[inline(always)]
fn fast_inv_sqrt_f32_x4(x: F32x4) -> F32x4 {
    let [x0, x1, x2, x3] = x.to_array();
    let y = F32x4::new(
        f32::from_bits(0x5f37_5a86 - (x0.to_bits() >> 1)),
        f32::from_bits(0x5f37_5a86 - (x1.to_bits() >> 1)),
        f32::from_bits(0x5f37_5a86 - (x2.to_bits() >> 1)),
        f32::from_bits(0x5f37_5a86 - (x3.to_bits() >> 1)),
    );
    let half = F32x4::splat(0.5) * x;
    y * (F32x4::splat(1.5) - half * y * y)
}
