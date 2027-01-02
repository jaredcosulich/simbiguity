//! Power-of-two fast SIMD integrated-box row splatting for pool-floor caustics.
//!
//! Integrates each refracted surface quad analytically against the unit floor
//! cells `[b - 0.5, b + 0.5]` along x and z (eliminating stretched-quad moiré
//! aliasing), using 2-wide `F64x2` area-density weights (one division per pair
//! overlapped with segment-length arithmetic) and a 1-column × 2-row register
//! carry on power-of-two grids.

use simbiguity_math::simd::F64x2;

use crate::caustics_splat_fallback::splat_quad_slow;

/// Maximum per-axis edge shear (`|dx01 - dx00|`, etc.) eligible for the
/// single-rectangle separable fast path before bilinear strip subdivision.
pub(crate) const SHEAR_FAST_LIMIT: f64 = 0.25;

struct Pow2Carry {
    active: bool,
    ix: usize,
    iz: usize,
    r0: f64,
    r1: f64,
}

impl Pow2Carry {
    #[inline(always)]
    fn new() -> Self {
        Self {
            active: false,
            ix: 0,
            iz: 0,
            r0: 0.0,
            r1: 0.0,
        }
    }

    #[inline(always)]
    fn flush(&mut self, buf: &mut [f64], shift: u32, h_mask: usize, total_mask: usize) {
        if self.active {
            flush_carry(
                buf, shift, h_mask, total_mask, self.ix, self.iz, self.r0, self.r1,
            );
            self.active = false;
        }
    }
}

/// Returns `(floor(x), floor(x) + 1.0)` in one int-to-float conversion with
/// wrapping arithmetic (no dev-mode overflow panic check).
#[inline(always)]
fn floor_and_cut1(x: f64) -> (isize, f64) {
    let i = x as isize;
    let fi = i as f64;
    if fi > x {
        (i.wrapping_sub(1), fi)
    } else {
        (i, fi + 1.0)
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn splat_row_pow2(
    irradiance: &mut [f64],
    width: usize,
    w_mask: usize,
    h_mask: usize,
    fj: f64,
    cur_dx: &[f64],
    cur_dz: &[f64],
    cur_e: &[f64],
    nd_x: &[f64],
    nd_z: &[f64],
) {
    let shift = width.trailing_zeros();
    let total_len = (h_mask + 1) << shift;
    if total_len == 0
        || !total_len.is_power_of_two()
        || irradiance.len() < total_len
        || cur_dx.len() < width
        || cur_dz.len() < width
        || cur_e.len() < width
        || nd_x.len() < width
        || nd_z.len() < width
    {
        return;
    }
    let buf = &mut irradiance[..total_len];
    let cur_dx = &cur_dx[..width];
    let cur_dz = &cur_dz[..width];
    let cur_e = &cur_e[..width];
    let nd_x = &nd_x[..width];
    let nd_z = &nd_z[..width];
    let total_mask = total_len - 1;
    let last = width - 1;

    let v_zero = F64x2::splat(0.0);
    let v_half = F64x2::splat(0.5);
    let v_two = F64x2::splat(2.0);
    let v_eps = F64x2::splat(1e-9);
    let v_shear = F64x2::splat(SHEAR_FAST_LIMIT);
    let v_fj0 = F64x2::splat(fj + 0.5);
    let v_fj1 = F64x2::splat(fj + 1.5);
    let mut fi1 = F64x2::new(1.5, 2.5);
    let mut prev_ex = 0.5 + 0.5 * (cur_dx[0] + nd_x[0]);
    let mut prev_sx = (nd_x[0] - cur_dx[0]).abs();
    let mut carry = Pow2Carry::new();

    let mut i = 0;
    while i + 1 < last {
        let e_v = F64x2::new(cur_e[i], cur_e[i + 1]);
        let dx10 = F64x2::new(cur_dx[i + 1], cur_dx[i + 2]);
        let dx11 = F64x2::new(nd_x[i + 1], nd_x[i + 2]);
        let dz00 = F64x2::new(cur_dz[i], cur_dz[i + 1]);
        let dz10 = F64x2::new(cur_dz[i + 1], cur_dz[i + 2]);
        let dz01 = F64x2::new(nd_z[i], nd_z[i + 1]);
        let dz11 = F64x2::new(nd_z[i + 1], nd_z[i + 2]);

        let sx_hi = (dx11 - dx10).abs();
        let sx_hi_a = sx_hi.to_array();
        let sx = F64x2::new(prev_sx, sx_hi_a[0]) + sx_hi;
        prev_sx = sx_hi_a[1];

        let x1 = fi1 + v_half * (dx10 + dx11);
        let x1_a = x1.to_array();
        let x0 = F64x2::new(prev_ex, x1_a[0]);
        prev_ex = x1_a[1];

        let sz = (dz10 - dz00).abs() + (dz11 - dz01).abs();
        let z0 = v_fj0 + v_half * (dz00 + dz10);
        let z1 = v_fj1 + v_half * (dz01 + dz11);
        let span_x = x1 - x0;
        let span_z = z1 - z0;

        if (e_v.gt(v_zero)
            & sx.le(v_shear)
            & sz.le(v_shear)
            & span_x.gt(v_eps)
            & span_z.gt(v_eps)
            & span_x.le(v_two)
            & span_z.le(v_two))
        .all()
        {
            splat_box_pair_pow2(
                buf, shift, w_mask, h_mask, total_mask, &mut carry, e_v, x0, x1, z0, z1, span_x,
                span_z,
            );
        } else {
            carry.flush(buf, shift, h_mask, total_mask);
            splat_quad_range_pow2(
                buf,
                width,
                h_mask,
                i,
                i + 2,
                fj,
                cur_dx,
                cur_dz,
                cur_e,
                nd_x,
                nd_z,
            );
        }
        i += 2;
        fi1 += v_two;
    }

    carry.flush(buf, shift, h_mask, total_mask);
    splat_quad_range_pow2(
        buf, width, h_mask, i, width, fj, cur_dx, cur_dz, cur_e, nd_x, nd_z,
    );
}

/// Handles slow-path pairs and the 2-cell row tail by delegating each active
/// cell to `splat_quad_slow`.
#[cold]
#[inline(never)]
#[allow(clippy::too_many_arguments)]
fn splat_quad_range_pow2(
    buf: &mut [f64],
    width: usize,
    h_mask: usize,
    start: usize,
    end: usize,
    fj: f64,
    cur_dx: &[f64],
    cur_dz: &[f64],
    cur_e: &[f64],
    nd_x: &[f64],
    nd_z: &[f64],
) {
    let w_isize = width as isize;
    let h_isize = (h_mask + 1) as isize;
    for k in start..end {
        let e = cur_e[k];
        if e <= 0.0 {
            continue;
        }
        let k1 = if k + 1 < width { k + 1 } else { 0 };
        splat_quad_slow(
            buf, width, w_isize, h_isize, k as f64, fj, e, cur_dx[k], cur_dz[k], cur_dx[k1],
            cur_dz[k1], nd_x[k], nd_z[k], nd_x[k1], nd_z[k1],
        );
    }
}

/// Evaluates exact 3-bin box area-density weights for a fast-path SIMD pair and
/// accumulates into `buf` using the 1-column × 2-row carry plus inline 3rd-bin
/// slivers when a cell extends past `floor(x0) + 2` or `floor(z0) + 2`.
#[inline(always)]
#[allow(clippy::too_many_arguments)]
fn splat_box_pair_pow2(
    buf: &mut [f64],
    shift: u32,
    w_mask: usize,
    h_mask: usize,
    total_mask: usize,
    carry: &mut Pow2Carry,
    e_v: F64x2,
    x0: F64x2,
    x1: F64x2,
    z0: F64x2,
    z1: F64x2,
    span_x: F64x2,
    span_z: F64x2,
) {
    let v_one = F64x2::splat(1.0);
    let density = e_v / (span_x * span_z);

    let x0a = x0.to_array();
    let z0a = z0.to_array();
    let (fx0, c1x0) = floor_and_cut1(x0a[0]);
    let (fx1, c1x1) = floor_and_cut1(x0a[1]);
    let (fz0, c1z0) = floor_and_cut1(z0a[0]);
    let (fz1, c1z1) = floor_and_cut1(z0a[1]);
    let cut1_x = F64x2::new(c1x0, c1x1);
    let cut1_z = F64x2::new(c1z0, c1z1);

    let ix0_0 = (fx0 as usize) & w_mask;
    let iz0_0 = (fz0 as usize) & h_mask;
    let ix0_1 = (fx1 as usize) & w_mask;
    let iz0_1 = (fz1 as usize) & h_mask;

    let lx0 = (cut1_x - x0).min(span_x);
    let lz0 = (cut1_z - z0).min(span_z);
    let cut2_x = cut1_x + v_one;
    let cut2_z = cut1_z + v_one;
    let (lx1, ez0_v, ez1_v) = if (x1.le(cut2_x) & z1.le(cut2_z)).all() {
        let lx1 = span_x - lx0;
        let lz1 = span_z - lz0;
        (lx1, density * lz0, density * lz1)
    } else {
        let v_zero = F64x2::splat(0.0);
        let lx2 = (x1 - cut2_x).max(v_zero);
        let lz2 = (z1 - cut2_z).max(v_zero);
        let lx1 = span_x - lx0 - lx2;
        let lz1 = span_z - lz0 - lz2;
        let ez0_v = density * lz0;
        let ez1_v = density * lz1;
        let ez2a = (density * lz2).to_array();
        let ez0a = ez0_v.to_array();
        let ez1a = ez1_v.to_array();
        let lx0a = lx0.to_array();
        let lx1a = lx1.to_array();
        let lx2a = lx2.to_array();
        let lz2a = lz2.to_array();
        for (lane, ix0, iz0) in [(0, ix0_0, iz0_0), (1, ix0_1, iz0_1)] {
            let lx2_l = lx2a[lane];
            let lz2_l = lz2a[lane];
            if lx2_l != 0.0 {
                let ix2 = ix0.wrapping_add(2) & w_mask;
                let r0 = iz0 << shift;
                let r1 = (iz0.wrapping_add(1) & h_mask) << shift;
                buf[(r0 | ix2) & total_mask] += ez0a[lane] * lx2_l;
                buf[(r1 | ix2) & total_mask] += ez1a[lane] * lx2_l;
            }
            if lz2_l != 0.0 {
                let r2 = (iz0.wrapping_add(2) & h_mask) << shift;
                let ix1 = ix0.wrapping_add(1) & w_mask;
                let ez2 = ez2a[lane];
                buf[(r2 | ix0) & total_mask] += ez2 * lx0a[lane];
                buf[(r2 | ix1) & total_mask] += ez2 * lx1a[lane];
                if lx2_l != 0.0 {
                    let ix2 = ix0.wrapping_add(2) & w_mask;
                    buf[(r2 | ix2) & total_mask] += ez2 * lx2_l;
                }
            }
        }
        (lx1, ez0_v, ez1_v)
    };

    let w00 = (ez0_v * lx0).to_array();
    let w01 = (ez0_v * lx1).to_array();
    let w10 = (ez1_v * lx0).to_array();
    let w11 = (ez1_v * lx1).to_array();
    let ix1_0 = ix0_0.wrapping_add(1) & w_mask;

    if iz0_1 == iz0_0 && ix0_1 == ix1_0 {
        let r0_0 = iz0_0 << shift;
        let r1_0 = (iz0_0.wrapping_add(1) & h_mask) << shift;
        let (a0, a1) = if carry.active && carry.iz == iz0_0 && carry.ix == ix0_0 {
            (carry.r0 + w00[0], carry.r1 + w10[0])
        } else {
            carry.flush(buf, shift, h_mask, total_mask);
            (w00[0], w10[0])
        };
        buf[(r0_0 | ix0_0) & total_mask] += a0;
        buf[(r1_0 | ix0_0) & total_mask] += a1;
        buf[(r0_0 | ix1_0) & total_mask] += w01[0] + w00[1];
        buf[(r1_0 | ix1_0) & total_mask] += w11[0] + w10[1];
        carry.active = true;
        carry.ix = ix0_1.wrapping_add(1) & w_mask;
        carry.iz = iz0_0;
        carry.r0 = w01[1];
        carry.r1 = w11[1];
    } else {
        carry.flush(buf, shift, h_mask, total_mask);
        for (ix0, iz0, a00, a01, a10, a11) in [
            (ix0_0, iz0_0, w00[0], w01[0], w10[0], w11[0]),
            (ix0_1, iz0_1, w00[1], w01[1], w10[1], w11[1]),
        ] {
            let ix1 = ix0.wrapping_add(1) & w_mask;
            let r0 = iz0 << shift;
            let r1 = (iz0.wrapping_add(1) & h_mask) << shift;
            buf[(r0 | ix0) & total_mask] += a00;
            buf[(r0 | ix1) & total_mask] += a01;
            buf[(r1 | ix0) & total_mask] += a10;
            buf[(r1 | ix1) & total_mask] += a11;
        }
    }
}

#[cfg_attr(not(target_arch = "wasm32"), inline(always))]
#[cfg_attr(target_arch = "wasm32", inline(never))]
#[allow(clippy::too_many_arguments)]
fn flush_carry(
    buf: &mut [f64],
    shift: u32,
    h_mask: usize,
    total_mask: usize,
    carry_ix: usize,
    carry_iz: usize,
    carry_r0: f64,
    carry_r1: f64,
) {
    let cr0 = carry_iz << shift;
    let cr1 = (carry_iz.wrapping_add(1) & h_mask) << shift;
    buf[(cr0 | carry_ix) & total_mask] += carry_r0;
    buf[(cr1 | carry_ix) & total_mask] += carry_r1;
}

#[inline(always)]
pub(crate) fn floor_isize(x: f64) -> isize {
    let i = x as isize;
    i.wrapping_sub((i as f64 > x) as isize)
}

#[cfg(test)]
mod tests {
    use alloc::vec;

    use super::*;

    /// `floor_isize` and `floor_and_cut1` handle negative fractions, exact
    /// integers, and positive values consistently.
    #[test]
    fn floor_isize_matches_mathematical_floor() {
        for (x, f) in [(0.0, 0), (2.9, 2), (-0.1, -1), (-2.0, -2), (-2.5, -3)] {
            assert_eq!(floor_isize(x), f);
            assert_eq!(floor_and_cut1(x), (f, (f + 1) as f64));
        }
    }

    /// `splat_row_pow2` conserves total energy across smooth adjacent pairs,
    /// non-adjacent pairs, 3-bin slivers, zero-energy cells, and steep quads on
    /// power-of-two grids.
    #[test]
    fn splat_row_pow2_conserves_energy_for_adjacent_and_non_adjacent_pairs() {
        let mut buf = vec![0.0_f64; 16];
        let cur_dx = [0.1, 0.15, 0.9, -0.2];
        let cur_dz = [0.0, 0.1, -0.8, 0.05];
        let cur_e = [1.0, 1.2, 0.8, 0.9];
        let nd_x = [0.1, 0.15, 0.9, -0.2];
        let nd_z = [0.0, 0.1, -0.8, 0.05];
        splat_row_pow2(
            &mut buf, 4, 3, 3, 1.0, &cur_dx, &cur_dz, &cur_e, &nd_x, &nd_z,
        );
        let total: f64 = buf.iter().copied().sum();
        let expected: f64 = cur_e.iter().copied().sum();
        assert!((total - expected).abs() < 1e-12);

        let mut buf8 = vec![0.0_f64; 32];
        let dx8 = [0.4, 0.6, 0.8, 1.0, 0.9, -0.4, 0.02, 0.03];
        let dz8 = [0.4, 0.4, 0.4, 0.4, -0.9, 0.8, 0.0, 0.0];
        let ndz8 = [0.6, 0.6, 0.6, 0.6, -0.9, 0.8, 0.0, 0.0];
        let e8 = [1.0, 1.0, 1.0, 1.0, 0.8, 0.0, 0.7, 0.9];
        splat_row_pow2(&mut buf8, 8, 7, 3, 1.0, &dx8, &dz8, &e8, &dx8, &ndz8);
        let total8: f64 = buf8.iter().copied().sum();
        let expected8: f64 = e8.iter().copied().sum();
        assert!((total8 - expected8).abs() < 1e-12);
    }

    /// A uniformly stretched 1D row (`dX/dx = 1.5`) conserves total energy with
    /// zero moiré aliasing across the SIMD 3-bin fast path.
    #[test]
    fn splat_row_pow2_uniform_stretch_has_zero_moire_ripple() {
        let w = 16usize;
        let h = 4usize;
        let mut buf = vec![0.0_f64; w * h];
        let cur_dx: alloc::vec::Vec<f64> = (0..w).map(|i| 0.5 * i as f64).collect();
        let cur_dz = vec![0.0_f64; w];
        let cur_e = vec![1.0_f64; w];
        for j in 0..h {
            splat_row_pow2(
                &mut buf,
                w,
                w - 1,
                h - 1,
                j as f64,
                &cur_dx,
                &cur_dz,
                &cur_e,
                &cur_dx,
                &cur_dz,
            );
        }
        let total: f64 = buf.iter().copied().sum();
        assert!((total - (w * h) as f64).abs() < 1e-12);
    }
}
