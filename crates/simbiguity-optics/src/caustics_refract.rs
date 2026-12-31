//! Single-pass multi-channel refraction kernel for pool-floor caustics.
//!
//! Computes surface finite-difference slopes, normal length squared, sunlight
//! projection, and drop distance once per cell and refracts `1..=3` spectral
//! channels while preserving each channel's exact floating-point splat order.

use simbiguity_math::{simd::F64x2, Vec3};

use crate::caustics::fresnel_transmittance_unchecked;
use crate::caustics_splat_fallback::splat_row_dispatch;
use crate::error::OpticsError;

/// Per-channel power and flat-surface irradiance summaries returned by
/// [`caustic_channels_multi_into`].
pub(crate) struct RgbPowerSummary {
    pub(crate) flat_irradiance: [f64; 3],
    pub(crate) incident_power: [f64; 3],
    pub(crate) transmitted_power: [f64; 3],
}

/// Unified single-pass caustic kernel for `1..=3` spectral channels.
///
/// Scratch layout per channel `c` (`stride = width * 8`):
/// `[row0_dx, row0_dz, a_dx, a_dz, a_e, b_dx, b_dz, b_e]`.
#[cfg_attr(target_arch = "wasm32", inline(never))]
#[allow(clippy::too_many_arguments)]
pub(crate) fn caustic_channels_multi_into(
    heights: &[f64],
    width: usize,
    height: usize,
    cell: f64,
    sun: Vec3,
    depth: f64,
    n_vals: &[f64],
    channels: &mut [&mut [f64]],
    scratch: &mut [f64],
) -> Result<RgbPowerSummary, OpticsError> {
    let n_ch = n_vals.len().min(3);
    let count = heights.len();
    for ch in channels.iter_mut().take(n_ch) {
        ch[..count].fill(0.0);
    }

    let inv_cell = 1.0 / cell;
    let half_inv_cell = 0.5 * inv_cell;
    let mut n_rgb = [n_vals[0]; 3];
    n_rgb[..n_ch].copy_from_slice(&n_vals[..n_ch]);
    let ctx = RgbRowRefractCtx::new(width, height, inv_cell, half_inv_cell, sun, depth, n_rgb);

    let stride = width * 8;
    let mut incident_sum = [0.0_f64; 3];
    let mut transmitted_sum = [0.0_f64; 3];

    refract_row_multi(
        heights,
        0,
        &ctx,
        n_ch,
        2,
        scratch,
        &mut incident_sum,
        &mut transmitted_sum,
    )?;
    for c in 0..n_ch {
        let base = c * stride;
        let (r0, rest) = scratch[base..base + 4 * width].split_at_mut(2 * width);
        r0.copy_from_slice(rest);
    }

    let pow2_wrap = width.is_power_of_two() && height.is_power_of_two();
    let w_mask = width.wrapping_sub(1);
    let h_mask = height.wrapping_sub(1);
    let w_isize = width as isize;
    let h_isize = height as isize;

    let mut cur_slot = 2usize; // A = 2..5, B = 5..8
    for j in 0..height {
        let next_slot = if cur_slot == 2 { 5 } else { 2 };
        let has_next = j + 1 < height;
        if has_next {
            refract_row_multi(
                heights,
                j + 1,
                &ctx,
                n_ch,
                next_slot,
                scratch,
                &mut incident_sum,
                &mut transmitted_sum,
            )?;
        }

        let fj = j as f64;
        for (c, ch_buf) in channels.iter_mut().take(n_ch).enumerate() {
            let ch_s = &scratch[c * stride..(c + 1) * stride];
            let cur_dx = &ch_s[cur_slot * width..(cur_slot + 1) * width];
            let cur_dz = &ch_s[(cur_slot + 1) * width..(cur_slot + 2) * width];
            let cur_e = &ch_s[(cur_slot + 2) * width..(cur_slot + 3) * width];
            let nd_slot = if has_next { next_slot } else { 0 };
            let nd_x = &ch_s[nd_slot * width..(nd_slot + 1) * width];
            let nd_z = &ch_s[(nd_slot + 1) * width..(nd_slot + 2) * width];
            splat_row_dispatch(
                ch_buf, width, pow2_wrap, w_mask, h_mask, w_isize, h_isize, fj, cur_dx, cur_dz,
                cur_e, nd_x, nd_z,
            );
        }

        if has_next {
            cur_slot = next_slot;
        }
    }

    let cell_area = cell * cell;
    let mut flat_irradiance = [0.0_f64; 3];
    let mut incident_power = [0.0_f64; 3];
    let mut transmitted_power = [0.0_f64; 3];
    for c in 0..n_ch {
        let flat_t = fresnel_transmittance_unchecked(sun.y.min(1.0), 1.0, n_rgb[c]);
        flat_irradiance[c] = sun.y * flat_t;
        incident_power[c] = incident_sum[c] * cell_area;
        transmitted_power[c] = transmitted_sum[c] * cell_area;
    }

    Ok(RgbPowerSummary {
        flat_irradiance,
        incident_power,
        transmitted_power,
    })
}

struct RgbRowRefractCtx {
    width: usize,
    height: usize,
    inv_cell: f64,
    half_inv_cell: f64,
    sun: Vec3,
    depth: f64,
    n_rgb: [f64; 3],
    eta: [f64; 3],
    eta2: [f64; 3],
}

impl RgbRowRefractCtx {
    fn new(
        width: usize,
        height: usize,
        inv_cell: f64,
        half_inv_cell: f64,
        sun: Vec3,
        depth: f64,
        n_rgb: [f64; 3],
    ) -> Self {
        let eta = [1.0 / n_rgb[0], 1.0 / n_rgb[1], 1.0 / n_rgb[2]];
        let eta2 = [eta[0] * eta[0], eta[1] * eta[1], eta[2] * eta[2]];
        Self {
            width,
            height,
            inv_cell,
            half_inv_cell,
            sun,
            depth,
            n_rgb,
            eta,
            eta2,
        }
    }
}

#[cfg_attr(target_arch = "wasm32", inline(never))]
#[cfg_attr(not(target_arch = "wasm32"), inline(always))]
#[allow(clippy::too_many_arguments)]
fn refract_pair_channel(
    n_val: f64,
    eta_val: f64,
    eta2_val: f64,
    sun: Vec3,
    dhx: F64x2,
    dhz: F64x2,
    len2: F64x2,
    proj: F64x2,
    proj2: F64x2,
    drop_inv_cell: F64x2,
) -> (F64x2, F64x2, F64x2, F64x2) {
    let one = F64x2::splat(1.0);
    let half = F64x2::splat(0.5);
    let eps = F64x2::splat(1e-12);
    let n = F64x2::splat(n_val);
    let eta = F64x2::splat(eta_val);
    let eta2 = F64x2::splat(eta2_val);
    let one_minus_eta2 = F64x2::splat(1.0 - eta2_val);
    let ct_l = (one_minus_eta2 * len2 + eta2 * proj2).sqrt();

    let n_ct = n * ct_l;
    let n_ci = n * proj;
    let rs_den = proj + n_ct;
    let rp_den = n_ci + ct_l;
    let den_prod = rs_den * rp_den;
    let rs_num = (proj - n_ct) * rp_den;
    let rp_num = (n_ci - ct_l) * rs_den;
    let r2_num = rs_num * rs_num + rp_num * rp_num;

    let c_num = eta * proj - ct_l;
    let tx_l2 = F64x2::splat(-eta_val * sun.x) * len2 - c_num * dhx;
    let ty_l2 = F64x2::splat(-eta_val * sun.y) * len2 + c_num;
    let tz_l2 = F64x2::splat(-eta_val * sun.z) * len2 - c_num * dhz;

    let neg_ty = (-ty_l2).max(eps);
    let inv_both = one / (den_prod * neg_ty);
    let inv_den = neg_ty * inv_both;
    let inv_neg_ty = den_prod * inv_both;

    let t_fres = one - (half * r2_num) * (inv_den * inv_den);
    let e_v = proj * t_fres;

    let s = drop_inv_cell * inv_neg_ty;
    let dx_v = tx_l2 * s;
    let dz_v = tz_l2 * s;
    (dx_v, dz_v, e_v, ty_l2)
}

#[inline(always)]
#[allow(clippy::too_many_arguments)]
fn refract_tail_cell(
    row: &[f64],
    row_prev: &[f64],
    row_next: &[f64],
    i: usize,
    ctx: &RgbRowRefractCtx,
    n_ch: usize,
    slot: usize,
    scratch: &mut [f64],
    inc_sum: &mut [f64; 3],
    tr_sum: &mut [f64; 3],
) -> f64 {
    let w = ctx.width;
    let stride = w * 8;
    let h = row[i];
    let dhx = F64x2::splat((row[0] - row[i - 1]) * ctx.half_inv_cell);
    let dhz = F64x2::splat((row_next[i] - row_prev[i]) * ctx.half_inv_cell);
    let len2 = dhx * dhx + F64x2::splat(1.0) + dhz * dhz;
    let proj =
        F64x2::splat(ctx.sun.y) - dhx * F64x2::splat(ctx.sun.x) - dhz * F64x2::splat(ctx.sun.z);
    let proj2 = proj * proj;
    let drop = F64x2::splat(ctx.depth + h);
    let drop_inv_cell = drop * F64x2::splat(ctx.inv_cell);
    let pa = proj.to_array()[0];
    let da = drop.to_array()[0];
    for c in 0..n_ch {
        let (dx_v, dz_v, e_v, ty_l2) = refract_pair_channel(
            ctx.n_rgb[c],
            ctx.eta[c],
            ctx.eta2[c],
            ctx.sun,
            dhx,
            dhz,
            len2,
            proj,
            proj2,
            drop_inv_cell,
        );
        let base = c * stride + slot * w;
        if pa > 1e-12 {
            let ok = da > 0.0 && ty_l2.to_array()[0] < -1e-12;
            let e0 = e_v.to_array()[0];
            scratch[base + i] = if ok { dx_v.to_array()[0] } else { 0.0 };
            scratch[base + w + i] = if ok { dz_v.to_array()[0] } else { 0.0 };
            scratch[base + 2 * w + i] = e0;
            inc_sum[c] += pa;
            tr_sum[c] += e0;
        } else {
            scratch[base + i] = 0.0;
            scratch[base + w + i] = 0.0;
            scratch[base + 2 * w + i] = 0.0;
        }
    }
    h
}

#[cfg_attr(target_arch = "wasm32", inline(never))]
#[cfg_attr(not(target_arch = "wasm32"), inline)]
#[allow(clippy::too_many_arguments)]
fn refract_row_multi(
    heights: &[f64],
    j: usize,
    ctx: &RgbRowRefractCtx,
    n_ch: usize,
    slot: usize,
    scratch: &mut [f64],
    total_inc: &mut [f64; 3],
    total_tr: &mut [f64; 3],
) -> Result<(), OpticsError> {
    let w = ctx.width;
    let stride = w * 8;
    let j_prev = if j == 0 { ctx.height - 1 } else { j - 1 };
    let j_next = if j + 1 == ctx.height { 0 } else { j + 1 };
    let row = &heights[j * w..(j + 1) * w];
    let row_prev = &heights[j_prev * w..(j_prev + 1) * w];
    let row_next = &heights[j_next * w..(j_next + 1) * w];

    let v_zero = F64x2::splat(0.0);
    let v_one = F64x2::splat(1.0);
    let v_half_inv_cell = F64x2::splat(ctx.half_inv_cell);
    let v_inv_cell = F64x2::splat(ctx.inv_cell);
    let v_sun_x = F64x2::splat(ctx.sun.x);
    let v_sun_y = F64x2::splat(ctx.sun.y);
    let v_sun_z = F64x2::splat(ctx.sun.z);
    let v_depth = F64x2::splat(ctx.depth);
    let v_eps = F64x2::splat(1e-12);
    let v_neg_eps = F64x2::splat(-1e-12);

    let mut v_finite_acc = v_zero;
    let mut v_inc_sum = [v_zero; 3];
    let mut v_tr_sum = [v_zero; 3];
    let mut inc_sum = [0.0_f64; 3];
    let mut tr_sum = [0.0_f64; 3];
    let mut row_finite_acc = 0.0_f64;

    let mut i = 0;
    while i + 1 < w {
        let i0_prev = if i == 0 { w - 1 } else { i - 1 };
        let i1_next = if i + 2 == w { 0 } else { i + 2 };

        let h0 = row[i];
        let h1 = row[i + 1];
        let h_v = F64x2::new(h0, h1);
        v_finite_acc += h_v;

        let dhx = (F64x2::new(h1, row[i1_next]) - F64x2::new(row[i0_prev], h0)) * v_half_inv_cell;
        let dhz = (F64x2::new(row_next[i], row_next[i + 1])
            - F64x2::new(row_prev[i], row_prev[i + 1]))
            * v_half_inv_cell;

        let len2 = dhx * dhx + v_one + dhz * dhz;
        let proj = v_sun_y - dhx * v_sun_x - dhz * v_sun_z;
        let proj2 = proj * proj;
        let drop = v_depth + h_v;
        let drop_inv_cell = drop * v_inv_cell;
        let geom_ok = (proj.gt(v_eps) & drop.gt(v_zero)).all();

        for c in 0..n_ch {
            let (dx_v, dz_v, e_v, ty_l2) = refract_pair_channel(
                ctx.n_rgb[c],
                ctx.eta[c],
                ctx.eta2[c],
                ctx.sun,
                dhx,
                dhz,
                len2,
                proj,
                proj2,
                drop_inv_cell,
            );
            let base = c * stride + slot * w;
            let row_s = &mut scratch[base..base + 3 * w];
            if geom_ok && ty_l2.lt(v_neg_eps).all() {
                let dxa = dx_v.to_array();
                let dza = dz_v.to_array();
                let ea = e_v.to_array();
                row_s[i] = dxa[0];
                row_s[i + 1] = dxa[1];
                row_s[w + i] = dza[0];
                row_s[w + i + 1] = dza[1];
                row_s[2 * w + i] = ea[0];
                row_s[2 * w + i + 1] = ea[1];
                v_inc_sum[c] += proj;
                v_tr_sum[c] += e_v;
            } else {
                let (out_dx, rest) = row_s.split_at_mut(w);
                let (out_dz, out_e) = rest.split_at_mut(w);
                store_pair_slow(
                    i,
                    out_dx,
                    out_dz,
                    out_e,
                    dx_v,
                    dz_v,
                    e_v,
                    proj,
                    drop,
                    ty_l2,
                    &mut inc_sum[c],
                    &mut tr_sum[c],
                );
            }
        }
        i = i.wrapping_add(2);
    }

    let fa = v_finite_acc.to_array();
    row_finite_acc += fa[0] + fa[1];
    for c in 0..n_ch {
        let ia = v_inc_sum[c].to_array();
        inc_sum[c] += ia[0] + ia[1];
        let ta = v_tr_sum[c].to_array();
        tr_sum[c] += ta[0] + ta[1];
    }

    if i < w {
        row_finite_acc += refract_tail_cell(
            row,
            row_prev,
            row_next,
            i,
            ctx,
            n_ch,
            slot,
            scratch,
            &mut inc_sum,
            &mut tr_sum,
        );
    }

    if !row_finite_acc.is_finite() {
        return Err(OpticsError::InvalidParameter("surface height"));
    }

    for c in 0..n_ch {
        total_inc[c] += inc_sum[c];
        total_tr[c] += tr_sum[c];
    }
    Ok(())
}

#[cold]
#[inline(never)]
#[allow(clippy::too_many_arguments)]
fn store_pair_slow(
    i: usize,
    out_dx: &mut [f64],
    out_dz: &mut [f64],
    out_e: &mut [f64],
    dx_v: F64x2,
    dz_v: F64x2,
    e_v: F64x2,
    proj: F64x2,
    drop: F64x2,
    ty_l2: F64x2,
    inc_sum: &mut f64,
    tr_sum: &mut f64,
) {
    let pa = proj.to_array();
    let ea = e_v.to_array();
    let tya = ty_l2.to_array();
    let dropa = drop.to_array();
    let dxa = dx_v.to_array();
    let dza = dz_v.to_array();
    if pa[0] > 1e-12 {
        let ok0 = dropa[0] > 0.0 && tya[0] < -1e-12;
        out_dx[i] = if ok0 { dxa[0] } else { 0.0 };
        out_dz[i] = if ok0 { dza[0] } else { 0.0 };
        out_e[i] = ea[0];
        *inc_sum += pa[0];
        *tr_sum += ea[0];
    } else {
        out_dx[i] = 0.0;
        out_dz[i] = 0.0;
        out_e[i] = 0.0;
    }
    if pa[1] > 1e-12 {
        let ok1 = dropa[1] > 0.0 && tya[1] < -1e-12;
        out_dx[i + 1] = if ok1 { dxa[1] } else { 0.0 };
        out_dz[i + 1] = if ok1 { dza[1] } else { 0.0 };
        out_e[i + 1] = ea[1];
        *inc_sum += pa[1];
        *tr_sum += ea[1];
    } else {
        out_dx[i + 1] = 0.0;
        out_dz[i + 1] = 0.0;
        out_e[i + 1] = 0.0;
    }
}

#[cfg(test)]
mod tests {
    use alloc::vec;

    use super::*;
    use crate::caustics::{caustic_irradiance_grid, WATER_DISPERSION_RGB, WATER_REFRACTIVE_INDEX};

    /// Exercises `refract_pair_channel` + `store_pair_slow` for both grazing-zero
    /// and normal-incidence cases.
    #[test]
    fn refract_pair_channel_handles_normal_incidence_and_grazing() {
        let n_water = WATER_REFRACTIVE_INDEX;
        let eta = 1.0 / n_water;
        let sun = Vec3::new(0.0, 1.0, 0.0);
        let zero = F64x2::splat(0.0);
        let one = F64x2::splat(1.0);
        let drop = F64x2::splat(1.0);
        let drop_inv_cell = F64x2::splat(10.0);

        let (dx_g, dz_g, e_g, ty_g) = refract_pair_channel(
            n_water,
            eta,
            eta * eta,
            sun,
            zero,
            zero,
            one,
            zero,
            zero,
            drop_inv_cell,
        );
        let (mut ox, mut oz, mut oe) = ([0.0; 2], [0.0; 2], [0.0; 2]);
        let (mut inc, mut tr) = (0.0, 0.0);
        store_pair_slow(
            0, &mut ox, &mut oz, &mut oe, dx_g, dz_g, e_g, zero, drop, ty_g, &mut inc, &mut tr,
        );
        assert_eq!((ox[0], oz[0], oe[0], inc), (0.0, 0.0, 0.0, 0.0));

        let (dx_n, dz_n, e_n, ty_n) = refract_pair_channel(
            n_water,
            eta,
            eta * eta,
            sun,
            zero,
            zero,
            one,
            one,
            one,
            drop_inv_cell,
        );
        store_pair_slow(
            0, &mut ox, &mut oz, &mut oe, dx_n, dz_n, e_n, one, drop, ty_n, &mut inc, &mut tr,
        );
        assert!(ox[0].abs() < 1e-12 && oz[0].abs() < 1e-12);
        assert!(oe[0] > 0.95 && inc > 0.95);
    }

    /// Odd-width grids exercise `refract_tail_cell` and match per-channel
    /// single-wavelength `caustic_irradiance_grid` bit-for-bit.
    #[test]
    fn multi_channel_odd_width_matches_single_channel_bit_for_bit() {
        let (w, h) = (9, 7);
        let cell = 0.02;
        let mut heights = vec![0.0_f64; w * h];
        for j in 0..h {
            for i in 0..w {
                heights[j * w + i] =
                    0.004 * simbiguity_math::float::sin((i + 1) as f64 * 0.7 + j as f64 * 0.5);
            }
        }
        let sun = Vec3::new(0.25, 0.92, -0.18).normalize().unwrap_or(Vec3::Y);
        let mut channels = [vec![0.0; w * h], vec![0.0; w * h], vec![0.0; w * h]];
        let [c0, c1, c2] = &mut channels;
        let mut chans: [&mut [f64]; 3] = [c0.as_mut_slice(), c1.as_mut_slice(), c2.as_mut_slice()];
        let mut scratch = vec![0.0; w * 24];
        let summary = caustic_channels_multi_into(
            &heights,
            w,
            h,
            cell,
            sun,
            1.0,
            &WATER_DISPERSION_RGB,
            &mut chans,
            &mut scratch,
        )
        .unwrap_or_else(|e| panic!("{e}"));

        for (c, &n_c) in WATER_DISPERSION_RGB.iter().enumerate() {
            let ref_map = caustic_irradiance_grid(&heights, w, h, cell, sun, 1.0, n_c)
                .unwrap_or_else(|e| panic!("{e}"));
            assert_eq!(channels[c], ref_map.irradiance);
            assert_eq!(summary.flat_irradiance[c], ref_map.flat_irradiance);
            assert_eq!(summary.incident_power[c], ref_map.incident_power);
            assert_eq!(summary.transmitted_power[c], ref_map.transmitted_power);
        }
    }
}
