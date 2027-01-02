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

    refract_row_dispatch(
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
    let (w_mask, h_mask) = (width.wrapping_sub(1), height.wrapping_sub(1));
    let (w_isize, h_isize) = (width as isize, height as isize);

    let mut cur_slot = 2usize; // A = 2..5, B = 5..8
    for j in 0..height {
        let next_slot = if cur_slot == 2 { 5 } else { 2 };
        let has_next = j + 1 < height;
        if has_next {
            refract_row_dispatch(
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
        flat_irradiance[c] = sun.y * fresnel_transmittance_unchecked(sun.y.min(1.0), 1.0, n_rgb[c]);
        incident_power[c] = incident_sum[c] * cell_area;
        transmitted_power[c] = transmitted_sum[c] * cell_area;
    }
    Ok(RgbPowerSummary {
        flat_irradiance,
        incident_power,
        transmitted_power,
    })
}

#[derive(Clone, Copy)]
struct ChannelRefractConst {
    n: f64,
    eta: f64,
    eta2: f64,
    one_minus_eta2: f64,
    neg_eta_sun_x: f64,
    neg_eta_sun_y: f64,
    neg_eta_sun_z: f64,
}

struct RgbRowRefractCtx {
    width: usize,
    height: usize,
    inv_cell: f64,
    half_inv_cell: f64,
    sun: Vec3,
    depth: f64,
    ch: [ChannelRefractConst; 3],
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
        let ch = n_rgb.map(|n| {
            let eta = 1.0 / n;
            let eta2 = eta * eta;
            ChannelRefractConst {
                n,
                eta,
                eta2,
                one_minus_eta2: 1.0 - eta2,
                neg_eta_sun_x: -eta * sun.x,
                neg_eta_sun_y: -eta * sun.y,
                neg_eta_sun_z: -eta * sun.z,
            }
        });
        Self {
            width,
            height,
            inv_cell,
            half_inv_cell,
            sun,
            depth,
            ch,
        }
    }
}

#[derive(Clone, Copy)]
struct PairGeom {
    dhx: F64x2,
    dhz: F64x2,
    len2: F64x2,
    proj: F64x2,
    proj2: F64x2,
    drop: F64x2,
    drop_inv: F64x2,
}

impl PairGeom {
    #[inline(always)]
    fn new(ctx: &RgbRowRefractCtx, dhx: F64x2, dhz: F64x2, h_v: F64x2) -> Self {
        let proj =
            F64x2::splat(ctx.sun.y) - dhx * F64x2::splat(ctx.sun.x) - dhz * F64x2::splat(ctx.sun.z);
        let drop = F64x2::splat(ctx.depth) + h_v;
        Self {
            dhx,
            dhz,
            len2: dhx * dhx + F64x2::splat(1.0) + dhz * dhz,
            proj,
            proj2: proj * proj,
            drop,
            drop_inv: drop * F64x2::splat(ctx.inv_cell),
        }
    }
}

struct RowSums {
    v_inc: [F64x2; 3],
    v_tr: [F64x2; 3],
    inc: [f64; 3],
    tr: [f64; 3],
}

#[cfg_attr(target_arch = "wasm32", inline(never))]
#[cfg_attr(not(target_arch = "wasm32"), inline(always))]
fn refract_pair_channel(c: &ChannelRefractConst, g: &PairGeom) -> (F64x2, F64x2, F64x2, F64x2) {
    let one = F64x2::splat(1.0);
    let n = F64x2::splat(c.n);
    let ct_l = (F64x2::splat(c.one_minus_eta2) * g.len2 + F64x2::splat(c.eta2) * g.proj2).sqrt();

    let n_ct = n * ct_l;
    let n_ci = n * g.proj;
    let rs_den = g.proj + n_ct;
    let rp_den = n_ci + ct_l;
    let den_prod = rs_den * rp_den;
    let rs_num = (g.proj - n_ct) * rp_den;
    let rp_num = (n_ci - ct_l) * rs_den;
    let r2_num = rs_num * rs_num + rp_num * rp_num;

    let c_num = F64x2::splat(c.eta) * g.proj - ct_l;
    let tx_l2 = F64x2::splat(c.neg_eta_sun_x) * g.len2 - c_num * g.dhx;
    let ty_l2 = F64x2::splat(c.neg_eta_sun_y) * g.len2 + c_num;
    let tz_l2 = F64x2::splat(c.neg_eta_sun_z) * g.len2 - c_num * g.dhz;

    let neg_ty = (-ty_l2).max(F64x2::splat(1e-12));
    let inv_both = one / (den_prod * neg_ty);
    let inv_den = neg_ty * inv_both;
    let inv_neg_ty = den_prod * inv_both;

    let t_fres = one - (F64x2::splat(0.5) * r2_num) * (inv_den * inv_den);
    let s = g.drop_inv * inv_neg_ty;
    (tx_l2 * s, tz_l2 * s, g.proj * t_fres, ty_l2)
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
    slot_off: usize,
    scratch: &mut [f64],
    sums: &mut RowSums,
) -> f64 {
    let w = ctx.width;
    let stride = w * 8;
    let h = row[i];
    let dhx = F64x2::splat((row[0] - row[i - 1]) * ctx.half_inv_cell);
    let dhz = F64x2::splat((row_next[i] - row_prev[i]) * ctx.half_inv_cell);
    let g = PairGeom::new(ctx, dhx, dhz, F64x2::splat(h));
    let pa = g.proj.to_array()[0];
    let da = g.drop.to_array()[0];
    for c in 0..n_ch {
        let (dx_v, dz_v, e_v, ty_l2) = refract_pair_channel(&ctx.ch[c], &g);
        let base = c * stride + slot_off;
        if pa > 1e-12 {
            let ok = da > 0.0 && ty_l2.to_array()[0] < -1e-12;
            let e0 = e_v.to_array()[0];
            sums.inc[c] += pa;
            sums.tr[c] += e0;
            scratch[base + i] = if ok { dx_v.to_array()[0] } else { 0.0 };
            scratch[base + w + i] = if ok { dz_v.to_array()[0] } else { 0.0 };
            scratch[base + 2 * w + i] = e0;
        } else {
            (
                scratch[base + i],
                scratch[base + w + i],
                scratch[base + 2 * w + i],
            ) = (0.0, 0.0, 0.0);
        }
    }
    h
}

#[inline(always)]
fn store_pair_fast(
    i: usize,
    out: &mut (&mut [f64], &mut [f64], &mut [f64]),
    r: (F64x2, F64x2, F64x2, F64x2),
) {
    let (dxa, dza, ea) = (r.0.to_array(), r.1.to_array(), r.2.to_array());
    (out.0[i], out.0[i + 1]) = (dxa[0], dxa[1]);
    (out.1[i], out.1[i + 1]) = (dza[0], dza[1]);
    (out.2[i], out.2[i + 1]) = (ea[0], ea[1]);
}

#[inline(always)]
#[allow(clippy::too_many_arguments)]
fn refract_row_dispatch(
    heights: &[f64],
    j: usize,
    ctx: &RgbRowRefractCtx,
    n_ch: usize,
    slot: usize,
    scratch: &mut [f64],
    total_inc: &mut [f64; 3],
    total_tr: &mut [f64; 3],
) -> Result<(), OpticsError> {
    #[cfg(target_arch = "wasm32")]
    return refract_row_multi::<0>(heights, j, ctx, n_ch, slot, scratch, total_inc, total_tr);
    #[cfg(not(target_arch = "wasm32"))]
    match n_ch {
        1 => refract_row_multi::<1>(heights, j, ctx, 1, slot, scratch, total_inc, total_tr),
        3 => refract_row_multi::<3>(heights, j, ctx, 3, slot, scratch, total_inc, total_tr),
        _ => refract_row_multi::<2>(heights, j, ctx, n_ch, slot, scratch, total_inc, total_tr),
    }
}

#[cfg_attr(target_arch = "wasm32", inline(never))]
#[cfg_attr(not(target_arch = "wasm32"), inline)]
#[allow(clippy::too_many_arguments)]
fn refract_row_multi<const N_CH: usize>(
    heights: &[f64],
    j: usize,
    ctx: &RgbRowRefractCtx,
    n_ch_dyn: usize,
    slot: usize,
    scratch: &mut [f64],
    total_inc: &mut [f64; 3],
    total_tr: &mut [f64; 3],
) -> Result<(), OpticsError> {
    let n_ch = if N_CH == 0 { n_ch_dyn } else { N_CH };
    let w = ctx.width;
    let stride = w * 8;
    let j_prev = if j == 0 { ctx.height - 1 } else { j - 1 };
    let j_next = if j + 1 == ctx.height { 0 } else { j + 1 };
    let row = &heights[j * w..(j + 1) * w];
    let row_prev = &heights[j_prev * w..(j_prev + 1) * w];
    let row_next = &heights[j_next * w..(j_next + 1) * w];
    let slot_off = slot * w;
    if scratch.len() < n_ch * stride {
        return Err(OpticsError::InvalidParameter("scratch buffer"));
    }

    let (v_zero, v_half_inv_cell) = (F64x2::splat(0.0), F64x2::splat(ctx.half_inv_cell));
    let (v_eps, v_neg_eps) = (F64x2::splat(1e-12), F64x2::splat(-1e-12));
    let mut v_finite_acc = v_zero;
    let mut sums = RowSums {
        v_inc: [v_zero; 3],
        v_tr: [v_zero; 3],
        inc: [0.0; 3],
        tr: [0.0; 3],
    };
    enum ScratchRows<'a> {
        Rgb([(&'a mut [f64], &'a mut [f64], &'a mut [f64]); 3]),
        Flat(&'a mut [f64]),
    }
    fn split3(s: &mut [f64], slot_off: usize, w: usize) -> (&mut [f64], &mut [f64], &mut [f64]) {
        let (dx, r) = s[slot_off..slot_off + 3 * w].split_at_mut(w);
        let (dz, e) = r.split_at_mut(w);
        (dx, dz, e)
    }
    let mut rows = if N_CH == 3 {
        let (s0, rest) = scratch[..3 * stride].split_at_mut(stride);
        let (s1, s2) = rest.split_at_mut(stride);
        ScratchRows::Rgb([
            split3(s0, slot_off, w),
            split3(s1, slot_off, w),
            split3(s2, slot_off, w),
        ])
    } else {
        ScratchRows::Flat(scratch)
    };

    let mut i = 0;
    while i + 1 < w {
        let i0_prev = if i == 0 { w - 1 } else { i - 1 };
        let i1_next = if i + 2 == w { 0 } else { i + 2 };
        let (h0, h1) = (row[i], row[i + 1]);
        let h_v = F64x2::new(h0, h1);
        v_finite_acc += h_v;
        let dhx = (F64x2::new(h1, row[i1_next]) - F64x2::new(row[i0_prev], h0)) * v_half_inv_cell;
        let dhz = (F64x2::new(row_next[i], row_next[i + 1])
            - F64x2::new(row_prev[i], row_prev[i + 1]))
            * v_half_inv_cell;
        let g = PairGeom::new(ctx, dhx, dhz, h_v);
        let geom_ok = (g.proj.gt(v_eps) & g.drop.gt(v_zero)).all();

        match &mut rows {
            ScratchRows::Rgb(ch_out) => {
                let r0 = refract_pair_channel(&ctx.ch[0], &g);
                let r1 = refract_pair_channel(&ctx.ch[1], &g);
                let r2 = refract_pair_channel(&ctx.ch[2], &g);
                if geom_ok && (r0.3.lt(v_neg_eps) & r1.3.lt(v_neg_eps) & r2.3.lt(v_neg_eps)).all() {
                    store_pair_fast(i, &mut ch_out[0], r0);
                    store_pair_fast(i, &mut ch_out[1], r1);
                    store_pair_fast(i, &mut ch_out[2], r2);
                    sums.v_inc[0] += g.proj;
                    sums.v_tr[0] += r0.2;
                    sums.v_tr[1] += r1.2;
                    sums.v_tr[2] += r2.2;
                } else {
                    for (c, r) in [(0, r0), (1, r1), (2, r2)] {
                        store_pair_slow(
                            i,
                            &mut ch_out[c],
                            r,
                            &g,
                            &mut sums.inc[c],
                            &mut sums.tr[c],
                        );
                    }
                }
            }
            ScratchRows::Flat(buf) => {
                for c in 0..n_ch {
                    let r = refract_pair_channel(&ctx.ch[c], &g);
                    let base = c.wrapping_mul(stride).wrapping_add(slot_off);
                    let (dx, rest) =
                        buf[base..base.wrapping_add(w.wrapping_mul(3))].split_at_mut(w);
                    let (dz, e) = rest.split_at_mut(w);
                    let mut out = (dx, dz, e);
                    if geom_ok && r.3.lt(v_neg_eps).all() {
                        store_pair_fast(i, &mut out, r);
                        sums.v_inc[c] += g.proj;
                        sums.v_tr[c] += r.2;
                    } else {
                        store_pair_slow(i, &mut out, r, &g, &mut sums.inc[c], &mut sums.tr[c]);
                    }
                }
            }
        }
        i = i.wrapping_add(2);
    }

    if N_CH == 3 {
        sums.v_inc[1] = sums.v_inc[0];
        sums.v_inc[2] = sums.v_inc[0];
    }
    let fa = v_finite_acc.to_array();
    let mut row_finite_acc = fa[0] + fa[1];
    for c in 0..n_ch {
        let (ia, ta) = (sums.v_inc[c].to_array(), sums.v_tr[c].to_array());
        sums.inc[c] += ia[0] + ia[1];
        sums.tr[c] += ta[0] + ta[1];
    }
    if i < w {
        row_finite_acc += refract_tail_cell(
            row, row_prev, row_next, i, ctx, n_ch, slot_off, scratch, &mut sums,
        );
    }
    if !row_finite_acc.is_finite() {
        return Err(OpticsError::InvalidParameter("surface height"));
    }
    for c in 0..n_ch {
        total_inc[c] += sums.inc[c];
        total_tr[c] += sums.tr[c];
    }
    Ok(())
}

#[cold]
#[inline(never)]
fn store_pair_slow(
    i: usize,
    out: &mut (&mut [f64], &mut [f64], &mut [f64]),
    r: (F64x2, F64x2, F64x2, F64x2),
    g: &PairGeom,
    inc_sum: &mut f64,
    tr_sum: &mut f64,
) {
    let (pa, dropa) = (g.proj.to_array(), g.drop.to_array());
    let (dxa, dza, ea, tya) = (
        r.0.to_array(),
        r.1.to_array(),
        r.2.to_array(),
        r.3.to_array(),
    );
    for lane in 0..2 {
        let idx = i + lane;
        if pa[lane] > 1e-12 {
            let ok = dropa[lane] > 0.0 && tya[lane] < -1e-12;
            out.0[idx] = if ok { dxa[lane] } else { 0.0 };
            out.1[idx] = if ok { dza[lane] } else { 0.0 };
            out.2[idx] = ea[lane];
            *inc_sum += pa[lane];
            *tr_sum += ea[lane];
        } else {
            out.0[idx] = 0.0;
            out.1[idx] = 0.0;
            out.2[idx] = 0.0;
        }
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
        let eta2 = eta * eta;
        let sun = Vec3::new(0.0, 1.0, 0.0);
        let ch = ChannelRefractConst {
            n: n_water,
            eta,
            eta2,
            one_minus_eta2: 1.0 - eta2,
            neg_eta_sun_x: -eta * sun.x,
            neg_eta_sun_y: -eta * sun.y,
            neg_eta_sun_z: -eta * sun.z,
        };
        let zero = F64x2::splat(0.0);
        let one = F64x2::splat(1.0);
        let drop = F64x2::splat(1.0);
        let drop_inv_cell = F64x2::splat(10.0);

        let g_g = PairGeom {
            dhx: zero,
            dhz: zero,
            len2: one,
            proj: zero,
            proj2: zero,
            drop,
            drop_inv: drop_inv_cell,
        };
        let r_g = refract_pair_channel(&ch, &g_g);
        let (mut ox, mut oz, mut oe) = ([0.0; 2], [0.0; 2], [0.0; 2]);
        let (mut inc, mut tr) = (0.0, 0.0);
        let mut out = (&mut ox[..], &mut oz[..], &mut oe[..]);
        store_pair_slow(0, &mut out, r_g, &g_g, &mut inc, &mut tr);
        assert_eq!((out.0[0], out.1[0], out.2[0], inc), (0.0, 0.0, 0.0, 0.0));

        let g_n = PairGeom {
            proj: one,
            proj2: one,
            ..g_g
        };
        let r_n = refract_pair_channel(&ch, &g_n);
        store_pair_slow(0, &mut out, r_n, &g_n, &mut inc, &mut tr);
        assert!(out.0[0].abs() < 1e-12 && out.1[0].abs() < 1e-12);
        assert!(out.2[0] > 0.95 && inc > 0.95);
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
