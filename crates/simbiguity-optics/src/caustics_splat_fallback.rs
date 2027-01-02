//! General-size, sheared, and wide-span integrated-box quad splatting
//! fallbacks for pool-floor caustics.
//!
//! Handles non-power-of-two grids via Euclidean wrapping, subdivides sheared
//! quads into bilinear strips, and integrates arbitrary-span floor intervals
//! analytically against unit floor bins `[b - 0.5, b + 0.5]` with zero heap
//! allocation.

use crate::caustics_splat::{floor_isize, splat_row_pow2, SHEAR_FAST_LIMIT};

#[inline(always)]
#[allow(clippy::too_many_arguments)]
pub(crate) fn splat_row_dispatch(
    irradiance: &mut [f64],
    width: usize,
    pow2_wrap: bool,
    w_mask: usize,
    h_mask: usize,
    w_isize: isize,
    h_isize: isize,
    fj: f64,
    cur_dx: &[f64],
    cur_dz: &[f64],
    cur_e: &[f64],
    nd_x: &[f64],
    nd_z: &[f64],
) {
    if pow2_wrap {
        splat_row_pow2(
            irradiance, width, w_mask, h_mask, fj, cur_dx, cur_dz, cur_e, nd_x, nd_z,
        );
    } else {
        splat_row_general(
            irradiance, width, w_isize, h_isize, fj, cur_dx, cur_dz, cur_e, nd_x, nd_z,
        );
    }
}

/// Computes the exact fraction of `[lo, hi]` overlapping unit bin `[k, k + 1]`.
#[inline(always)]
fn box_segment_weight(lo: f64, hi: f64, k: isize, inv_span: f64) -> f64 {
    let kf = k as f64;
    let ov = hi.min(kf + 1.0) - lo.max(kf);
    if ov > 0.0 {
        ov * inv_span
    } else {
        0.0
    }
}

/// Accumulates a 1D box-overlap interval `[x_lo, x_hi]` (in cell-edge
/// coordinates where bin `b` owns `[b, b + 1]`) into one row `row_base`.
#[cfg_attr(not(target_arch = "wasm32"), inline)]
#[cfg_attr(target_arch = "wasm32", inline(never))]
fn accum_box_row_span(
    buf: &mut [f64],
    w_isize: isize,
    row_base: usize,
    x_lo: f64,
    x_hi: f64,
    row_e: f64,
) {
    let b0 = floor_isize(x_lo);
    let span = x_hi - x_lo;
    let (b1, inv_span) = if span <= 1e-12 {
        (b0, 0.0)
    } else {
        (floor_isize(x_hi), 1.0 / span)
    };
    for k in b0..=b1 {
        let w = if inv_span == 0.0 {
            1.0
        } else {
            box_segment_weight(x_lo, x_hi, k, inv_span)
        };
        if w > 0.0 {
            buf[row_base + wrap_index(k, w_isize)] += row_e * w;
        }
    }
}

/// Splats an axis-aligned floor rectangle `[x0, x1] × [z0, z1]` (in unshifted
/// vertex coordinates) with energy `e` by integrating analytically against unit
/// floor bins `[b - 0.5, b + 0.5]`.
#[cfg_attr(not(target_arch = "wasm32"), inline)]
#[cfg_attr(target_arch = "wasm32", inline(never))]
#[allow(clippy::too_many_arguments)]
fn splat_rect_box(
    buf: &mut [f64],
    width: usize,
    w_isize: isize,
    h_isize: isize,
    x0: f64,
    x1: f64,
    z0: f64,
    z1: f64,
    e: f64,
) {
    let (x_lo, x_hi) = if x0 <= x1 {
        (x0 + 0.5, x1 + 0.5)
    } else {
        (x1 + 0.5, x0 + 0.5)
    };
    let (z_lo, z_hi) = if z0 <= z1 {
        (z0 + 0.5, z1 + 0.5)
    } else {
        (z1 + 0.5, z0 + 0.5)
    };

    let b0 = floor_isize(z_lo);
    let span_z = z_hi - z_lo;
    let (b1, inv_span) = if span_z <= 1e-12 {
        (b0, 0.0)
    } else {
        (floor_isize(z_hi), 1.0 / span_z)
    };
    for k in b0..=b1 {
        let w = if inv_span == 0.0 {
            1.0
        } else {
            box_segment_weight(z_lo, z_hi, k, inv_span)
        };
        if w > 0.0 {
            let iz = wrap_index(k, h_isize);
            accum_box_row_span(buf, w_isize, iz * width, x_lo, x_hi, e * w);
        }
    }
}

/// Splats a single surface quad `(fi, fj)` on any grid size, subdividing
/// sheared quads into bilinear strips and integrating each strip analytically.
#[cold]
#[inline(never)]
#[allow(clippy::too_many_arguments)]
pub(crate) fn splat_quad_slow(
    irradiance: &mut [f64],
    width: usize,
    w_isize: isize,
    h_isize: isize,
    fi: f64,
    fj: f64,
    e_cell: f64,
    dx00: f64,
    dz00: f64,
    dx10: f64,
    dz10: f64,
    dx01: f64,
    dz01: f64,
    dx11: f64,
    dz11: f64,
) {
    if e_cell <= 0.0 {
        return;
    }
    let x00 = fi + dx00;
    let z00 = fj + dz00;
    let x10 = fi + 1.0 + dx10;
    let z10 = fj + dz10;
    let x01 = fi + dx01;
    let z01 = fj + 1.0 + dz01;
    let x11 = fi + 1.0 + dx11;
    let z11 = fj + 1.0 + dz11;

    let shear = (dx01 - dx00)
        .abs()
        .max((dx11 - dx10).abs())
        .max((dz10 - dz00).abs())
        .max((dz11 - dz01).abs());
    let k = if shear > SHEAR_FAST_LIMIT {
        ((floor_isize(2.0 * shear) as usize) + 1).clamp(2, 4)
    } else {
        1
    };
    let inv_k = 1.0 / k as f64;
    let sub_e = e_cell * inv_k * inv_k;

    for b in 0..k {
        let v0 = b as f64 * inv_k;
        let v1 = (b + 1) as f64 * inv_k;
        let vm = 0.5 * (v0 + v1);
        let lx = x00 + (x01 - x00) * vm;
        let rx = x10 + (x11 - x10) * vm;
        let tz0 = z00 + (z01 - z00) * v0;
        let tz1 = z10 + (z11 - z10) * v0;
        let bz0 = z00 + (z01 - z00) * v1;
        let bz1 = z10 + (z11 - z10) * v1;
        for a in 0..k {
            let u0 = a as f64 * inv_k;
            let u1 = (a + 1) as f64 * inv_k;
            let um = 0.5 * (u0 + u1);
            let sx0 = lx + (rx - lx) * u0;
            let sx1 = lx + (rx - lx) * u1;
            let sz0 = tz0 + (tz1 - tz0) * um;
            let sz1 = bz0 + (bz1 - bz0) * um;
            splat_rect_box(
                irradiance, width, w_isize, h_isize, sx0, sx1, sz0, sz1, sub_e,
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn splat_row_general(
    irradiance: &mut [f64],
    width: usize,
    w_isize: isize,
    h_isize: isize,
    fj: f64,
    cur_dx: &[f64],
    cur_dz: &[f64],
    cur_e: &[f64],
    nd_x: &[f64],
    nd_z: &[f64],
) {
    for i in 0..width {
        let i1 = if i + 1 == width { 0 } else { i + 1 };
        splat_quad_slow(
            irradiance, width, w_isize, h_isize, i as f64, fj, cur_e[i], cur_dx[i], cur_dz[i],
            cur_dx[i1], cur_dz[i1], nd_x[i], nd_z[i], nd_x[i1], nd_z[i1],
        );
    }
}

#[inline]
fn wrap_index(idx: isize, len: isize) -> usize {
    if idx >= 0 && idx < len {
        idx as usize
    } else {
        idx.rem_euclid(len) as usize
    }
}

#[cfg(test)]
mod tests {
    use alloc::vec;

    use super::*;

    /// `box_segment_weight` integrates an arbitrary multi-cell span to exact
    /// partition-of-unity across negative, fractional, and wide intervals.
    #[test]
    fn box_segment_weight_sums_to_unity_across_multi_cell_spans() {
        for (lo, hi) in [(-2.3, 1.4), (0.0, 3.5), (0.25, 2.75), (-0.7, 2.2)] {
            let b0 = floor_isize(lo);
            let b1 = floor_isize(hi);
            let inv_span = 1.0 / (hi - lo);
            let mut sum = 0.0;
            for k in b0..=b1 {
                let w = box_segment_weight(lo, hi, k, inv_span);
                assert!(w >= 0.0);
                sum += w;
            }
            assert!(
                (sum - 1.0).abs() < 1e-14,
                "span [{lo}, {hi}] summed to {sum}"
            );
        }
        assert_eq!(box_segment_weight(0.2, 0.8, 2, 1.0 / 0.6), 0.0);
    }

    /// `splat_rect_box` conserves energy for collapsed points, narrow spans,
    /// and wide multi-cell spans on power-of-two and general grids.
    #[test]
    fn splat_rect_box_conserves_energy_for_wide_and_narrow_spans() {
        let mut buf_p2 = vec![0.0_f64; 8 * 8];
        splat_rect_box(&mut buf_p2, 8, 8, 8, -1.2, 2.6, 0.3, 3.4, 2.5);
        let sum_p2: f64 = buf_p2.iter().copied().sum();
        assert!((sum_p2 - 2.5).abs() < 1e-12);

        let mut buf_pt = vec![0.0_f64; 8 * 8];
        splat_rect_box(&mut buf_pt, 8, 8, 8, 1.2, 1.2, 2.3, 2.3, 1.5);
        let sum_pt: f64 = buf_pt.iter().copied().sum();
        assert!((sum_pt - 1.5).abs() < 1e-12);

        let mut buf_gen = vec![0.0_f64; 5 * 7];
        splat_rect_box(&mut buf_gen, 5, 5, 7, 4.1, 0.2, -0.8, 3.1, 1.75);
        let sum_gen: f64 = buf_gen.iter().copied().sum();
        assert!((sum_gen - 1.75).abs() < 1e-12);
    }

    /// `splat_row_general` and `splat_quad_slow` conserve energy under
    /// wide multi-cell subdivision, sheared quads, and non-power-of-two wrapping.
    #[test]
    fn splat_row_general_and_subdivision_conserve_energy() {
        let mut buf = vec![0.0_f64; 5 * 3];
        let cur_dx = [-1.4, 2.2, 0.0, 0.5, -0.7];
        let cur_dz = [0.2, -1.5, 0.1, 1.8, 0.0];
        let cur_e = [1.0, 0.5, 0.0, 1.5, 0.8];
        let nd_x = [0.4, -0.9, 0.2, -1.1, 0.9];
        let nd_z = [-0.5, 1.2, 0.0, -0.6, 0.4];
        splat_row_dispatch(
            &mut buf, 5, false, 0, 0, 5, 3, 1.0, &cur_dx, &cur_dz, &cur_e, &nd_x, &nd_z,
        );
        let total: f64 = buf.iter().copied().sum();
        let expected: f64 = cur_e.iter().copied().sum();
        assert!((total - expected).abs() < 1e-12);
    }

    /// `wrap_index` wraps negative and above-length coordinates periodically.
    #[test]
    fn wrap_index_wraps_negative_and_overflow_indices() {
        assert_eq!(wrap_index(0, 5), 0);
        assert_eq!(wrap_index(4, 5), 4);
        assert_eq!(wrap_index(-1, 5), 4);
        assert_eq!(wrap_index(7, 5), 2);
    }
}
