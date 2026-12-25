//! Fused 3D `row_uniform` `F64x2` damped-Jacobi smoother and residual kernels
//! for [`super::MgLevel`], supporting full-grid and z-slab range execution.

use core::ops::Range;

use simbiguity_math::F64x2;

use super::smooth::ax_cell_non_periodic;
use super::MgLevel;

/// Computes the 7-point uniform 3D Laplacian across interior columns `1..nx-1`
/// of row `(j, k)` using `F64x2`, applying `emit(i, xc, ax)` per pair.
#[inline(always)]
#[allow(clippy::too_many_arguments)]
fn for_each_uniform_pair(
    x: &[f64],
    row: usize,
    nx: usize,
    s1: usize,
    s2: usize,
    mut emit: impl FnMut(usize, F64x2, F64x2),
) {
    let six = F64x2::splat(6.0);
    let x_cur = &x[row..row + nx];
    let x_lo_y = &x[row - s1..row - s1 + nx];
    let x_hi_y = &x[row + s1..row + s1 + nx];
    let x_lo_z = &x[row - s2..row - s2 + nx];
    let x_hi_z = &x[row + s2..row + s2 + nx];
    let mut i = 1;
    while i + 2 < nx {
        let xc = F64x2::from_array([x_cur[i], x_cur[i + 1]]);
        let ax = six * xc
            - F64x2::from_array([x_cur[i - 1], x_cur[i]])
            - F64x2::from_array([x_cur[i + 1], x_cur[i + 2]])
            - F64x2::from_array([x_lo_y[i], x_lo_y[i + 1]])
            - F64x2::from_array([x_hi_y[i], x_hi_y[i + 1]])
            - F64x2::from_array([x_lo_z[i], x_lo_z[i + 1]])
            - F64x2::from_array([x_hi_z[i], x_hi_z[i + 1]]);
        emit(i, xc, ax);
        i += 2;
    }
}

/// Fused single-pass `F64x2` damped Jacobi on 3D non-periodic levels using
/// `row_uniform` so obstacle-free interior rows avoid loading stencil arrays.
#[inline(never)]
pub(super) fn smooth_3d_rows(level: &MgLevel, x: &[f64], b: &[f64], out: &mut [f64], omega: f64) {
    smooth_3d_rows_range(level, x, b, out, 0..level.dims[2], omega);
}

/// Evaluates [`smooth_3d_rows`] over z-planes `k_range`, writing into the
/// slab-local slice `out_slab` (`len == k_range.len() * nx * ny`).
pub(super) fn smooth_3d_rows_range(
    level: &MgLevel,
    x: &[f64],
    b: &[f64],
    out_slab: &mut [f64],
    k_range: Range<usize>,
    omega: f64,
) {
    let [nx, ny, _nz] = level.dims;
    let s1 = nx;
    let s2 = nx * ny;
    let base_cell = k_range.start * s2;
    let ov_six = F64x2::splat(omega) * F64x2::splat(1.0 / 6.0);
    for k in k_range {
        for j in 0..ny {
            let row = nx * (j + ny * k);
            let local_row = row - base_cell;
            if level.row_uniform[j + ny * k] {
                let ax0 = ax_cell_non_periodic(level, x, row, s1, s2, true);
                out_slab[local_row] = x[row] + omega * level.inv_diag[row] * (b[row] - ax0);
                let b_cur = &b[row..row + nx];
                let out_row = &mut out_slab[local_row..local_row + nx];
                for_each_uniform_pair(x, row, nx, s1, s2, |i, xc, ax| {
                    let bv = F64x2::from_array([b_cur[i], b_cur[i + 1]]);
                    let [o0, o1] = (xc + ov_six * (bv - ax)).to_array();
                    out_row[i] = o0;
                    out_row[i + 1] = o1;
                });
                let tail = 1 + ((nx - 2) & !1);
                for i in tail..nx {
                    let c = row + i;
                    let ax = ax_cell_non_periodic(level, x, c, s1, s2, true);
                    out_slab[local_row + i] = x[c] + omega * level.inv_diag[c] * (b[c] - ax);
                }
            } else {
                for i in 0..nx {
                    let c = row + i;
                    let id = level.inv_diag[c];
                    let ax = if id != 0.0 {
                        ax_cell_non_periodic(level, x, c, s1, s2, true)
                    } else {
                        0.0
                    };
                    out_slab[local_row + i] = x[c] + omega * id * (b[c] - ax);
                }
            }
        }
    }
}

/// Evaluates general non-periodic 3D damped Jacobi over `k_range`, writing
/// into `out_slab`.
pub(super) fn smooth_general_3d_range(
    level: &MgLevel,
    x: &[f64],
    b: &[f64],
    out_slab: &mut [f64],
    k_range: Range<usize>,
    omega: f64,
) {
    let [nx, ny, _nz] = level.dims;
    let s1 = nx;
    let s2 = nx * ny;
    let base_cell = k_range.start * s2;
    let end_cell = k_range.end * s2;
    for c in base_cell..end_cell {
        let id = level.inv_diag[c];
        let ax = if id != 0.0 {
            ax_cell_non_periodic(level, x, c, s1, s2, true)
        } else {
            0.0
        };
        out_slab[c - base_cell] = x[c] + omega * id * (b[c] - ax);
    }
}

/// Fused single-pass residual `res = b - A x` on 3D non-periodic levels using `row_uniform`.
#[inline(never)]
pub(super) fn residual_3d_rows(level: &MgLevel, x: &[f64], b: &[f64], res: &mut [f64]) {
    residual_3d_rows_range(level, x, b, res, 0..level.dims[2]);
}

/// Evaluates [`residual_3d_rows`] over z-planes `k_range`, writing into `res_slab`.
pub(super) fn residual_3d_rows_range(
    level: &MgLevel,
    x: &[f64],
    b: &[f64],
    res_slab: &mut [f64],
    k_range: Range<usize>,
) {
    let [nx, ny, _nz] = level.dims;
    let s1 = nx;
    let s2 = nx * ny;
    let base_cell = k_range.start * s2;
    for k in k_range {
        for j in 0..ny {
            let row = nx * (j + ny * k);
            let local_row = row - base_cell;
            if level.row_uniform[j + ny * k] {
                res_slab[local_row] = b[row] - ax_cell_non_periodic(level, x, row, s1, s2, true);
                let b_cur = &b[row..row + nx];
                let r_row = &mut res_slab[local_row..local_row + nx];
                for_each_uniform_pair(x, row, nx, s1, s2, |i, _xc, ax| {
                    let [r0, r1] = (F64x2::from_array([b_cur[i], b_cur[i + 1]]) - ax).to_array();
                    r_row[i] = r0;
                    r_row[i + 1] = r1;
                });
                let tail = 1 + ((nx - 2) & !1);
                for i in tail..nx {
                    let c = row + i;
                    res_slab[local_row + i] =
                        b[c] - ax_cell_non_periodic(level, x, c, s1, s2, true);
                }
            } else {
                for i in 0..nx {
                    let c = row + i;
                    res_slab[local_row + i] = if level.inv_diag[c] != 0.0 {
                        b[c] - ax_cell_non_periodic(level, x, c, s1, s2, true)
                    } else {
                        0.0
                    };
                }
            }
        }
    }
}
