//! Power-of-two fast SIMD bilinear row splatting for pool-floor caustics.
//!
//! Exploits bitmask wrapping and adjacent-pair carry accumulation so 2-wide
//! `F64x2` floor splats keep identical floating-point accumulation order while
//! halving buffer read-modify-writes on power-of-two grids.

use simbiguity_math::simd::F64x2;

use crate::caustics_splat_fallback::splat_quad_pow2;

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
    let v_quarter = F64x2::splat(0.25);
    let v_fj = F64x2::splat(fj);
    let mut carry_active = false;
    let mut carry_ix: usize = 0;
    let mut carry_iz: usize = 0;
    let mut carry_r0: f64 = 0.0;
    let mut carry_r1: f64 = 0.0;

    let mut i = 0;
    while i + 1 < last {
        let e_v = F64x2::new(cur_e[i], cur_e[i + 1]);
        let dx00 = F64x2::new(cur_dx[i], cur_dx[i + 1]);
        let dx10 = F64x2::new(cur_dx[i + 1], cur_dx[i + 2]);
        let dx01 = F64x2::new(nd_x[i], nd_x[i + 1]);
        let dx11 = F64x2::new(nd_x[i + 1], nd_x[i + 2]);
        let dz00 = F64x2::new(cur_dz[i], cur_dz[i + 1]);
        let dz10 = F64x2::new(cur_dz[i + 1], cur_dz[i + 2]);
        let dz01 = F64x2::new(nd_z[i], nd_z[i + 1]);
        let dz11 = F64x2::new(nd_z[i + 1], nd_z[i + 2]);

        let bx = (dx10 - dx00).abs() + (dx01 - dx00).abs() + (dx11 - dx10).abs();
        let bz = (dz10 - dz00).abs() + (dz01 - dz00).abs() + (dz11 - dz10).abs();

        if (e_v.gt(v_zero) & bx.le(v_half) & bz.le(v_half)).all() {
            let fi_v = F64x2::new(i as f64, (i + 1) as f64);
            let cx = fi_v + v_quarter * (dx00 + dx10 + dx01 + dx11);
            let cz = v_fj + v_quarter * (dz00 + dz10 + dz01 + dz11);

            let cxa = cx.to_array();
            let cza = cz.to_array();
            let fx0 = floor_isize(cxa[0]);
            let fx1 = floor_isize(cxa[1]);
            let fz0 = floor_isize(cza[0]);
            let fz1 = floor_isize(cza[1]);
            let ix0_0 = (fx0 as usize) & w_mask;
            let iz0_0 = (fz0 as usize) & h_mask;
            let ix0_1 = (fx1 as usize) & w_mask;
            let iz0_1 = (fz1 as usize) & h_mask;
            let u = cx - F64x2::new(fx0 as f64, fx1 as f64);
            let v = cz - F64x2::new(fz0 as f64, fz1 as f64);

            let e_vv = e_v * v;
            let e_omv = e_v - e_vv;
            let w01_v = e_omv * u;
            let w11_v = e_vv * u;
            let w00 = (e_omv - w01_v).to_array();
            let w01 = w01_v.to_array();
            let w10 = (e_vv - w11_v).to_array();
            let w11 = w11_v.to_array();

            let ix1_0 = ix0_0.wrapping_add(1) & w_mask;
            let iz1_0 = iz0_0.wrapping_add(1) & h_mask;
            let r0_0 = iz0_0 << shift;
            let r1_0 = iz1_0 << shift;

            if iz0_1 == iz0_0 && ix0_1 == ix1_0 {
                let ix1_1 = ix0_1.wrapping_add(1) & w_mask;
                let (a0, a1) = if carry_active && carry_iz == iz0_0 && carry_ix == ix0_0 {
                    (carry_r0 + w00[0], carry_r1 + w10[0])
                } else {
                    if carry_active {
                        flush_carry(
                            buf, shift, h_mask, total_mask, carry_ix, carry_iz, carry_r0, carry_r1,
                        );
                    }
                    (w00[0], w10[0])
                };
                buf[(r0_0 | ix0_0) & total_mask] += a0;
                buf[(r1_0 | ix0_0) & total_mask] += a1;
                buf[(r0_0 | ix1_0) & total_mask] += w01[0] + w00[1];
                buf[(r1_0 | ix1_0) & total_mask] += w11[0] + w10[1];
                carry_active = true;
                carry_ix = ix1_1;
                carry_iz = iz0_0;
                carry_r0 = w01[1];
                carry_r1 = w11[1];
            } else {
                if carry_active {
                    flush_carry(
                        buf, shift, h_mask, total_mask, carry_ix, carry_iz, carry_r0, carry_r1,
                    );
                    carry_active = false;
                }
                splat_pair_non_adjacent(
                    buf, shift, w_mask, h_mask, total_mask, ix0_0, iz0_0, ix0_1, iz0_1, w00, w01,
                    w10, w11,
                );
            }
        } else {
            if carry_active {
                flush_carry(
                    buf, shift, h_mask, total_mask, carry_ix, carry_iz, carry_r0, carry_r1,
                );
                carry_active = false;
            }
            splat_pair_slow_pow2(
                buf, width, shift, w_mask, h_mask, total_mask, i, fj, cur_dx, cur_dz, cur_e, nd_x,
                nd_z,
            );
        }
        i += 2;
    }
    if carry_active {
        flush_carry(
            buf, shift, h_mask, total_mask, carry_ix, carry_iz, carry_r0, carry_r1,
        );
    }
    splat_row_pow2_tail(
        buf, width, shift, w_mask, h_mask, total_mask, i, last, fj, cur_dx, cur_dz, cur_e, nd_x,
        nd_z,
    );
}

#[inline(always)]
#[allow(clippy::too_many_arguments)]
fn splat_pair_slow_pow2(
    buf: &mut [f64],
    width: usize,
    shift: u32,
    w_mask: usize,
    h_mask: usize,
    total_mask: usize,
    i: usize,
    fj: f64,
    cur_dx: &[f64],
    cur_dz: &[f64],
    cur_e: &[f64],
    nd_x: &[f64],
    nd_z: &[f64],
) {
    for k in i..i + 2 {
        splat_quad_pow2(
            buf,
            width,
            shift,
            w_mask,
            h_mask,
            total_mask,
            k as f64,
            fj,
            cur_e[k],
            cur_dx[k],
            cur_dz[k],
            cur_dx[k + 1],
            cur_dz[k + 1],
            nd_x[k],
            nd_z[k],
            nd_x[k + 1],
            nd_z[k + 1],
        );
    }
}

#[inline(always)]
#[allow(clippy::too_many_arguments)]
fn splat_pair_non_adjacent(
    buf: &mut [f64],
    shift: u32,
    w_mask: usize,
    h_mask: usize,
    total_mask: usize,
    ix0_0: usize,
    iz0_0: usize,
    ix0_1: usize,
    iz0_1: usize,
    w00: [f64; 2],
    w01: [f64; 2],
    w10: [f64; 2],
    w11: [f64; 2],
) {
    for (ix0, iz0, a00, a01, a10, a11) in [
        (ix0_0, iz0_0, w00[0], w01[0], w10[0], w11[0]),
        (ix0_1, iz0_1, w00[1], w01[1], w10[1], w11[1]),
    ] {
        let ix1 = ix0.wrapping_add(1) & w_mask;
        let iz1 = iz0.wrapping_add(1) & h_mask;
        let r0 = iz0 << shift;
        let r1 = iz1 << shift;
        buf[(r0 | ix0) & total_mask] += a00;
        buf[(r0 | ix1) & total_mask] += a01;
        buf[(r1 | ix0) & total_mask] += a10;
        buf[(r1 | ix1) & total_mask] += a11;
    }
}

#[inline(always)]
#[allow(clippy::too_many_arguments)]
fn splat_row_pow2_tail(
    buf: &mut [f64],
    width: usize,
    shift: u32,
    w_mask: usize,
    h_mask: usize,
    total_mask: usize,
    i: usize,
    last: usize,
    fj: f64,
    cur_dx: &[f64],
    cur_dz: &[f64],
    cur_e: &[f64],
    nd_x: &[f64],
    nd_z: &[f64],
) {
    if i < last {
        splat_quad_pow2(
            buf,
            width,
            shift,
            w_mask,
            h_mask,
            total_mask,
            i as f64,
            fj,
            cur_e[i],
            cur_dx[i],
            cur_dz[i],
            cur_dx[i + 1],
            cur_dz[i + 1],
            nd_x[i],
            nd_z[i],
            nd_x[i + 1],
            nd_z[i + 1],
        );
    }
    splat_quad_pow2(
        buf,
        width,
        shift,
        w_mask,
        h_mask,
        total_mask,
        last as f64,
        fj,
        cur_e[last],
        cur_dx[last],
        cur_dz[last],
        cur_dx[0],
        cur_dz[0],
        nd_x[last],
        nd_z[last],
        nd_x[0],
        nd_z[0],
    );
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
    i - ((i as f64 > x) as isize)
}

#[cfg_attr(not(target_arch = "wasm32"), inline(always))]
#[cfg_attr(target_arch = "wasm32", inline(never))]
#[allow(clippy::too_many_arguments)]
pub(crate) fn splat_bilinear_pow2(
    buf: &mut [f64],
    shift: u32,
    w_mask: usize,
    h_mask: usize,
    total_mask: usize,
    x: f64,
    z: f64,
    energy: f64,
) {
    let fx = floor_isize(x);
    let fz = floor_isize(z);
    let u = x - fx as f64;
    let v = z - fz as f64;
    let ix0 = (fx as usize) & w_mask;
    let iz0 = (fz as usize) & h_mask;
    let ix1 = ix0.wrapping_add(1) & w_mask;
    let iz1 = iz0.wrapping_add(1) & h_mask;

    let e_v = energy * v;
    let e_omv = energy - e_v;
    let w01 = e_omv * u;
    let w00 = e_omv - w01;
    let w11 = e_v * u;
    let w10 = e_v - w11;
    let row0 = iz0 << shift;
    let row1 = iz1 << shift;

    buf[(row0 | ix0) & total_mask] += w00;
    buf[(row0 | ix1) & total_mask] += w01;
    buf[(row1 | ix0) & total_mask] += w10;
    buf[(row1 | ix1) & total_mask] += w11;
}

#[cfg(test)]
mod tests {
    use alloc::vec;

    use super::*;

    /// `floor_isize` handles negative fractions, exact integers, and positive values.
    #[test]
    fn floor_isize_matches_mathematical_floor() {
        assert_eq!(floor_isize(0.0), 0);
        assert_eq!(floor_isize(2.9), 2);
        assert_eq!(floor_isize(-0.1), -1);
        assert_eq!(floor_isize(-2.0), -2);
        assert_eq!(floor_isize(-2.5), -3);
    }

    /// `splat_row_pow2` conserves total energy across smooth, non-adjacent,
    /// and steep-displacement quads on a 4×4 power-of-two grid.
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
    }
}
