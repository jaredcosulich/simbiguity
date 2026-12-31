//! General-size and subdivided quad splatting fallbacks for pool-floor caustics.
//!
//! Handles non-power-of-two grids via Euclidean wrapping and adaptively
//! subdivides quads whose refracted footprint spans more than `1.5` floor cells.

use crate::caustics_splat::{floor_isize, splat_bilinear_pow2, splat_row_pow2};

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

#[cfg_attr(not(target_arch = "wasm32"), inline(always))]
#[cfg_attr(target_arch = "wasm32", inline(never))]
#[allow(clippy::too_many_arguments)]
pub(crate) fn splat_quad_pow2(
    irradiance: &mut [f64],
    width: usize,
    shift: u32,
    w_mask: usize,
    h_mask: usize,
    total_mask: usize,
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
    let bx = (dx10 - dx00).abs() + (dx01 - dx00).abs() + (dx11 - dx10).abs();
    let bz = (dz10 - dz00).abs() + (dz01 - dz00).abs() + (dz11 - dz10).abs();
    if bx <= 0.5 && bz <= 0.5 {
        let cx = fi + 0.25 * (dx00 + dx10 + dx01 + dx11);
        let cz = fj + 0.25 * (dz00 + dz10 + dz01 + dz11);
        splat_bilinear_pow2(
            irradiance, shift, w_mask, h_mask, total_mask, cx, cz, e_cell,
        );
        return;
    }
    splat_quad_slow(
        irradiance,
        width,
        w_mask,
        h_mask,
        true,
        width as isize,
        (h_mask + 1) as isize,
        fi,
        fj,
        e_cell,
        dx00,
        dz00,
        dx10,
        dz10,
        dx01,
        dz01,
        dx11,
        dz11,
    );
}

#[cfg_attr(not(target_arch = "wasm32"), inline(always))]
#[cfg_attr(target_arch = "wasm32", inline(never))]
#[allow(clippy::too_many_arguments)]
fn splat_point(
    irradiance: &mut [f64],
    width: usize,
    pow2: bool,
    shift: u32,
    w_mask: usize,
    h_mask: usize,
    total_mask: usize,
    w_isize: isize,
    h_isize: isize,
    x: f64,
    z: f64,
    e: f64,
) {
    if pow2 {
        splat_bilinear_pow2(irradiance, shift, w_mask, h_mask, total_mask, x, z, e);
    } else {
        splat_bilinear(irradiance, width, w_isize, h_isize, x, z, e);
    }
}

#[cold]
#[inline(never)]
#[allow(clippy::too_many_arguments)]
fn splat_quad_slow(
    irradiance: &mut [f64],
    width: usize,
    w_mask: usize,
    h_mask: usize,
    pow2: bool,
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
    let x00 = fi - 0.5 + dx00;
    let z00 = fj - 0.5 + dz00;
    let x10 = fi + 0.5 + dx10;
    let z10 = fj - 0.5 + dz10;
    let x01 = fi - 0.5 + dx01;
    let z01 = fj + 0.5 + dz01;
    let x11 = fi + 0.5 + dx11;
    let z11 = fj + 0.5 + dz11;

    let min_x = x00.min(x10).min(x01).min(x11);
    let max_x = x00.max(x10).max(x01).max(x11);
    let min_z = z00.min(z10).min(z01).min(z11);
    let max_z = z00.max(z10).max(z01).max(z11);
    let span_x = max_x - min_x;
    let span_z = max_z - min_z;
    let shift = width.trailing_zeros();
    let total_mask = ((h_mask + 1) << shift).saturating_sub(1);

    if span_x <= 1.5 && span_z <= 1.5 {
        let cx = 0.25 * (x00 + x10 + x01 + x11);
        let cz = 0.25 * (z00 + z10 + z01 + z11);
        splat_point(
            irradiance, width, pow2, shift, w_mask, h_mask, total_mask, w_isize, h_isize, cx, cz,
            e_cell,
        );
    } else {
        let kx = ((floor_isize(span_x) as usize) + 1).clamp(1, 4);
        let kz = ((floor_isize(span_z) as usize) + 1).clamp(1, 4);
        let sub_e = e_cell / (kx * kz) as f64;
        let inv_kx = 1.0 / kx as f64;
        let inv_kz = 1.0 / kz as f64;
        for b in 0..kz {
            let v = (b as f64 + 0.5) * inv_kz;
            let omv = 1.0 - v;
            let lx = omv * x00 + v * x01;
            let rx = omv * x10 + v * x11;
            let lz = omv * z00 + v * z01;
            let rz = omv * z10 + v * z11;
            for a in 0..kx {
                let u = (a as f64 + 0.5) * inv_kx;
                let px = (1.0 - u) * lx + u * rx;
                let pz = (1.0 - u) * lz + u * rz;
                splat_point(
                    irradiance, width, pow2, shift, w_mask, h_mask, total_mask, w_isize, h_isize,
                    px, pz, sub_e,
                );
            }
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
        let e_cell = cur_e[i];
        if e_cell <= 0.0 {
            continue;
        }
        let i1 = if i + 1 == width { 0 } else { i + 1 };
        splat_quad_slow(
            irradiance, width, 0, 0, false, w_isize, h_isize, i as f64, fj, e_cell, cur_dx[i],
            cur_dz[i], cur_dx[i1], cur_dz[i1], nd_x[i], nd_z[i], nd_x[i1], nd_z[i1],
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

#[cfg_attr(target_arch = "wasm32", inline(never))]
#[cfg_attr(not(target_arch = "wasm32"), inline)]
fn splat_bilinear(
    buf: &mut [f64],
    width: usize,
    w_isize: isize,
    h_isize: isize,
    x: f64,
    z: f64,
    energy: f64,
) {
    let fx = floor_isize(x);
    let fz = floor_isize(z);
    let u = x - fx as f64;
    let v = z - fz as f64;
    let ix0 = wrap_index(fx, w_isize);
    let iz0 = wrap_index(fz, h_isize);
    let ix1 = if ix0 + 1 == width { 0 } else { ix0 + 1 };
    let iz1 = if iz0 + 1 == h_isize as usize {
        0
    } else {
        iz0 + 1
    };

    let omu = 1.0 - u;
    let omv = 1.0 - v;
    let row0 = iz0 * width;
    let row1 = iz1 * width;

    buf[row0 + ix0] += energy * (omu * omv);
    buf[row0 + ix1] += energy * (u * omv);
    buf[row1 + ix0] += energy * (omu * v);
    buf[row1 + ix1] += energy * (u * v);
}

#[cfg(test)]
mod tests {
    use alloc::vec;

    use super::*;

    /// `splat_row_general` and `splat_quad_slow` conserve energy under
    /// wide multi-cell subdivision and non-power-of-two periodic wrapping.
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
