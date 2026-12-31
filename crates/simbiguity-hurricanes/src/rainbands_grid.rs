//! Four-lane [`F32x4`] SIMD and bit-identical scalar row evaluators for
//! [`crate::Storm`] 2D output grids.

use core::f64::consts::PI;

use simbiguity_math::float;
use simbiguity_math::simd::F32x4;

use crate::rainbands::{RadialLutEntry, RainbandParams, StormGridBuffers, RADIAL_LUT_LEN};
use crate::rainbands_cell::{
    eval_coriolis_cell, eval_equator_cell, fast_inv_sqrt_f32_x4, store_f32x4_to_chunk, RowEvalCtx,
    StormGridScratch, INV_SPIRAL_SPAN, MAX_LUT_IDX,
};
use crate::storm_types::{StormConfig, StormState};
use crate::vortex::HollandVortex;

#[allow(clippy::too_many_arguments)]
#[inline]
fn fill_coriolis_row<const USE_SIMD: bool>(
    ctx: &RowEvalCtx,
    dy: f32,
    row_dx: &[f32],
    row_dx2: &[f32],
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
    let simd_len = if USE_SIMD { w & !3 } else { 0 };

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

        let dx_chunks = row_dx[..simd_len].chunks_exact(4);
        let dx2_chunks = row_dx2[..simd_len].chunks_exact(4);
        let u_chunks = u_row[..simd_len].chunks_exact_mut(4);
        let v_chunks = v_row[..simd_len].chunks_exact_mut(4);
        let s_chunks = s_row[..simd_len].chunks_exact_mut(4);
        let p_chunks = p_row[..simd_len].chunks_exact_mut(4);
        let r_chunks = r_row[..simd_len].chunks_exact_mut(4);
        let c_chunks = c_row[..simd_len].chunks_exact_mut(4);

        for ((((dx_c, dx2_c), (u_c, v_c)), (s_c, p_c)), (r_c, c_c)) in dx_chunks
            .zip(dx2_chunks)
            .zip(u_chunks.zip(v_chunks))
            .zip(s_chunks.zip(p_chunks))
            .zip(r_chunks.zip(c_chunks))
        {
            let dx_v = F32x4::load(dx_c);
            let dx2_v = F32x4::load(dx2_c);

            let r2 = dx2_v + dy2_v;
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

            store_f32x4_to_chunk(u_c, ux);
            store_f32x4_to_chunk(v_c, vy);
            store_f32x4_to_chunk(s_c, spd);
            p_c[0] = f64::from(e0.pressure_hpa);
            p_c[1] = f64::from(e1.pressure_hpa);
            p_c[2] = f64::from(e2.pressure_hpa);
            p_c[3] = f64::from(e3.pressure_hpa);
            store_f32x4_to_chunk(r_c, rain);
            store_f32x4_to_chunk(c_c, cov);
        }
    }

    for ix in simd_len..w {
        let (u, v, s, p, r, c) = eval_coriolis_cell(ctx, row_dx[ix], row_dx2[ix], dy, dy2, lut);
        u_row[ix] = u;
        v_row[ix] = v;
        s_row[ix] = s;
        p_row[ix] = p;
        r_row[ix] = r;
        c_row[ix] = c;
    }
}

#[allow(clippy::too_many_arguments)]
#[inline]
fn fill_equator_row<const USE_SIMD: bool>(
    ctx: &RowEvalCtx,
    dy: f32,
    row_dx: &[f32],
    row_dx2: &[f32],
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
    let simd_len = if USE_SIMD { w & !3 } else { 0 };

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

        let dx_chunks = row_dx[..simd_len].chunks_exact(4);
        let dx2_chunks = row_dx2[..simd_len].chunks_exact(4);
        let u_chunks = u_row[..simd_len].chunks_exact_mut(4);
        let v_chunks = v_row[..simd_len].chunks_exact_mut(4);
        let s_chunks = s_row[..simd_len].chunks_exact_mut(4);
        let p_chunks = p_row[..simd_len].chunks_exact_mut(4);
        let r_chunks = r_row[..simd_len].chunks_exact_mut(4);
        let c_chunks = c_row[..simd_len].chunks_exact_mut(4);

        for ((((dx_c, dx2_c), (u_c, v_c)), (s_c, p_c)), (r_c, c_c)) in dx_chunks
            .zip(dx2_chunks)
            .zip(u_chunks.zip(v_chunks))
            .zip(s_chunks.zip(p_chunks))
            .zip(r_chunks.zip(c_chunks))
        {
            let dx_v = F32x4::load(dx_c);
            let dx2_v = F32x4::load(dx2_c);

            let r2 = dx2_v + dy2_v;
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

            store_f32x4_to_chunk(u_c, ux);
            store_f32x4_to_chunk(v_c, vy);
            store_f32x4_to_chunk(s_c, spd);
            p_c[0] = f64::from(e0.pressure_hpa);
            p_c[1] = f64::from(e1.pressure_hpa);
            p_c[2] = f64::from(e2.pressure_hpa);
            p_c[3] = f64::from(e3.pressure_hpa);
            store_f32x4_to_chunk(r_c, rain);
            store_f32x4_to_chunk(c_c, cov);
        }
    }

    for ix in simd_len..w {
        let (u, v, s, p, r, c) = eval_equator_cell(ctx, row_dx[ix], row_dx2[ix], dy, dy2, lut);
        u_row[ix] = u;
        v_row[ix] = v;
        s_row[ix] = s;
        p_row[ix] = p;
        r_row[ix] = r;
        c_row[ix] = c;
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
    scratch: &mut StormGridScratch,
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

    let x0 = -half + 0.5 * cell_dx - state.center_m.x as f32;
    let y0 = -half + 0.5 * cell_dy - state.center_m.y as f32;
    scratch.populate_row_dx(x0, cell_dx, w);

    let ctx = RowEvalCtx {
        inv_dr: inv_dr as f32,
        sin_in: sin_in_d as f32,
        cos_in: cos_in_d as f32,
        spin: params.spin as f32,
        band_coh,
        one_minus_coh_03: 0.30 * (1.0 - band_coh),
        has_coriolis: params.has_coriolis,
    };

    let row_dx = &scratch.row_dx;
    let row_dx2 = &scratch.row_dx2;
    for iy in 0..h {
        let dy = y0 + iy as f32 * cell_dy;
        let row = iy * w;
        if ctx.has_coriolis {
            fill_coriolis_row::<USE_SIMD>(&ctx, dy, row_dx, row_dx2, lut, row, w, grids);
        } else {
            fill_equator_row::<USE_SIMD>(&ctx, dy, row_dx, row_dx2, lut, row, w, grids);
        }
    }
}

/// Evaluates all six 2D output grids using L1-resident LUT lookup and
/// double/triple-angle trig identities (zero transcendentals per pixel).
#[allow(clippy::too_many_arguments)]
pub(crate) fn fill_storm_grids(
    config: &StormConfig,
    state: &StormState,
    vortex: &HollandVortex,
    params: &RainbandParams,
    lut: &[RadialLutEntry; RADIAL_LUT_LEN],
    inv_dr: f64,
    scratch: &mut StormGridScratch,
    grids: &mut StormGridBuffers<'_>,
) {
    fill_storm_grids_impl::<true>(config, state, vortex, params, lut, inv_dr, scratch, grids);
}

/// Scalar reference twin of [`fill_storm_grids`].
#[allow(clippy::too_many_arguments)]
pub(crate) fn fill_storm_grids_scalar(
    config: &StormConfig,
    state: &StormState,
    vortex: &HollandVortex,
    params: &RainbandParams,
    lut: &[RadialLutEntry; RADIAL_LUT_LEN],
    inv_dr: f64,
    scratch: &mut StormGridScratch,
    grids: &mut StormGridBuffers<'_>,
) {
    fill_storm_grids_impl::<false>(config, state, vortex, params, lut, inv_dr, scratch, grids);
}
