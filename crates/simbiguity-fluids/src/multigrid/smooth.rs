//! Chebyshev damped-Jacobi smoothers, residual, and Laplacian apply kernels
//! for [`super::MgLevel`].

use simbiguity_math::F64x2;

use super::MgLevel;

/// Runs the 2-stage Chebyshev pre-smoother from zero and computes `res = b - A out`.
pub(super) fn pre_smooth_and_residual(
    level: &MgLevel,
    b: &[f64],
    out: &mut [f64],
    tmp: &mut [f64],
    res: &mut [f64],
    weights: [f64; 2],
) {
    smooth_from_zero(level, b, tmp, weights[0]);
    smooth(level, tmp, b, out, weights[1]);
    residual(level, out, b, res);
}

/// Runs the 2-stage Chebyshev post-smoother in reverse weight order so the
/// V-cycle operator is symmetric.
pub(super) fn post_smooth(
    level: &MgLevel,
    b: &[f64],
    out: &mut [f64],
    tmp: &mut [f64],
    weights: [f64; 2],
) {
    smooth(level, out, b, tmp, weights[1]);
    smooth(level, tmp, b, out, weights[0]);
}

/// Evaluates `A x` for a single non-periodic cell.
#[inline(never)]
fn ax_cell_non_periodic(
    level: &MgLevel,
    x: &[f64],
    c: usize,
    s1: usize,
    s2: usize,
    has_z: bool,
) -> f64 {
    let cells = level.diag.len();
    let p0 = &level.plus[0];
    let p1 = &level.plus[1];
    let p2 = &level.plus[2];
    let mut ax = level.diag[c] * x[c];
    if c >= 1 {
        let coeff = p0[c - 1];
        if coeff != 0.0 {
            ax += coeff * x[c - 1];
        }
    }
    if c + 1 < cells {
        let coeff = p0[c];
        if coeff != 0.0 {
            ax += coeff * x[c + 1];
        }
    }
    if c >= s1 {
        let coeff = p1[c - s1];
        if coeff != 0.0 {
            ax += coeff * x[c - s1];
        }
    }
    if c + s1 < cells {
        let coeff = p1[c];
        if coeff != 0.0 {
            ax += coeff * x[c + s1];
        }
    }
    if has_z {
        if c >= s2 {
            let coeff = p2[c - s2];
            if coeff != 0.0 {
                ax += coeff * x[c - s2];
            }
        }
        if c + s2 < cells {
            let coeff = p2[c];
            if coeff != 0.0 {
                ax += coeff * x[c + s2];
            }
        }
    }
    ax
}

/// Evaluates `out = A x` on a level (0 on non-Interior cells).
#[inline(never)]
fn apply_level(level: &MgLevel, x: &[f64], out: &mut [f64]) {
    if level.periodic[0] || level.periodic[1] || level.periodic[2] {
        apply_level_periodic(level, x, out);
    } else {
        apply_level_general(level, x, out);
    }
}

/// Periodic-axis path for `out = A x`.
fn apply_level_periodic(level: &MgLevel, x: &[f64], out: &mut [f64]) {
    let [nx, ny, nz] = level.dims;
    let active = [nx > 1, ny > 1, nz > 1];
    for k in 0..nz {
        for j in 0..ny {
            for i in 0..nx {
                let c = i + nx * (j + ny * k);
                if level.inv_diag[c] == 0.0 {
                    out[c] = 0.0;
                    continue;
                }
                let mut ax = level.diag[c] * x[c];
                let ijk = [i, j, k];
                for a in 0..3 {
                    if !active[a] {
                        continue;
                    }
                    if ijk[a] > 0 || level.periodic[a] {
                        let mut lo = ijk;
                        lo[a] = (ijk[a] + level.dims[a] - 1) % level.dims[a];
                        let m = lo[0] + nx * (lo[1] + ny * lo[2]);
                        let coeff = level.plus[a][m];
                        if coeff != 0.0 {
                            ax += coeff * x[m];
                        }
                    }
                    if ijk[a] + 1 < level.dims[a] || level.periodic[a] {
                        let coeff = level.plus[a][c];
                        if coeff != 0.0 {
                            let mut hi = ijk;
                            hi[a] = (ijk[a] + 1) % level.dims[a];
                            let m = hi[0] + nx * (hi[1] + ny * hi[2]);
                            ax += coeff * x[m];
                        }
                    }
                }
                out[c] = ax;
            }
        }
    }
}

/// General non-periodic `F64x2` Laplacian apply handling arbitrary solids,
/// free surfaces, and 2D levels.
fn apply_level_general(level: &MgLevel, x: &[f64], out: &mut [f64]) {
    let [nx, ny, nz] = level.dims;
    let s1 = nx;
    let s2 = nx * ny;
    let has_z = nz > 1;
    let cells = level.diag.len();
    let inner_start = if has_z { s2 } else { s1 };
    let inner_end = cells.saturating_sub(inner_start);
    let lo_end = inner_start.min(cells);
    for (c, o) in out.iter_mut().enumerate().take(lo_end) {
        *o = if level.inv_diag[c] != 0.0 {
            ax_cell_non_periodic(level, x, c, s1, s2, has_z)
        } else {
            0.0
        };
    }
    let p0 = &level.plus[0];
    let p1 = &level.plus[1];
    let p2 = &level.plus[2];
    let zero = F64x2::splat(0.0);
    let mut c = lo_end;
    while c + 2 <= inner_end {
        let active = F64x2::load(&level.inv_diag[c..]).ne(zero);
        if active.any() {
            let mut ax = F64x2::load(&level.diag[c..]) * F64x2::load(&x[c..]);
            ax += F64x2::load(&p0[c - 1..]) * F64x2::load(&x[c - 1..]);
            ax += F64x2::load(&p0[c..]) * F64x2::load(&x[c + 1..]);
            ax += F64x2::load(&p1[c - s1..]) * F64x2::load(&x[c - s1..]);
            ax += F64x2::load(&p1[c..]) * F64x2::load(&x[c + s1..]);
            if has_z {
                ax += F64x2::load(&p2[c - s2..]) * F64x2::load(&x[c - s2..]);
                ax += F64x2::load(&p2[c..]) * F64x2::load(&x[c + s2..]);
            }
            F64x2::select(active, ax, zero).store(&mut out[c..c + 2]);
        } else {
            zero.store(&mut out[c..c + 2]);
        }
        c += 2;
    }
    while c < cells {
        out[c] = if level.inv_diag[c] != 0.0 {
            ax_cell_non_periodic(level, x, c, s1, s2, has_z)
        } else {
            0.0
        };
        c += 1;
    }
}

/// First damped-Jacobi sweep from an initial guess of zero:
/// `out[c] = omega * inv_diag[c] * b[c]`.
#[inline(never)]
pub(super) fn smooth_from_zero(level: &MgLevel, b: &[f64], out: &mut [f64], omega: f64) {
    let n = level.inv_diag.len();
    let ov = F64x2::splat(omega);
    let mut i = 0;
    while i + 2 <= n {
        let v = ov * F64x2::load(&level.inv_diag[i..]) * F64x2::load(&b[i..]);
        v.store(&mut out[i..i + 2]);
        i += 2;
    }
    while i < n {
        out[i] = omega * level.inv_diag[i] * b[i];
        i += 1;
    }
}

/// One damped-Jacobi smoothing sweep: `out = x + omega * D⁻¹ (b - A x)`.
#[inline(never)]
pub(super) fn smooth(level: &MgLevel, x: &[f64], b: &[f64], out: &mut [f64], omega: f64) {
    let [nx, ny, nz] = level.dims;
    let non_periodic = !level.periodic[0] && !level.periodic[1] && !level.periodic[2];
    if non_periodic && nz > 1 && nx >= 4 && ny >= 3 && nz >= 3 && level.row_uniform.len() == ny * nz
    {
        smooth_3d_rows(level, x, b, out, omega);
        return;
    }
    apply_level(level, x, out);
    let n = level.inv_diag.len();
    let ov = F64x2::splat(omega);
    let mut i = 0;
    while i + 2 <= n {
        let xv = F64x2::load(&x[i..]);
        let bv = F64x2::load(&b[i..]);
        let axv = F64x2::load(&out[i..]);
        let idv = F64x2::load(&level.inv_diag[i..]);
        (xv + ov * idv * (bv - axv)).store(&mut out[i..i + 2]);
        i += 2;
    }
    while i < n {
        out[i] = x[i] + omega * level.inv_diag[i] * (b[i] - out[i]);
        i += 1;
    }
}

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
fn smooth_3d_rows(level: &MgLevel, x: &[f64], b: &[f64], out: &mut [f64], omega: f64) {
    let [nx, ny, nz] = level.dims;
    let s1 = nx;
    let s2 = nx * ny;
    let ov_six = F64x2::splat(omega) * F64x2::splat(1.0 / 6.0);
    for k in 0..nz {
        for j in 0..ny {
            let row = nx * (j + ny * k);
            if level.row_uniform[j + ny * k] {
                let ax0 = ax_cell_non_periodic(level, x, row, s1, s2, true);
                out[row] = x[row] + omega * level.inv_diag[row] * (b[row] - ax0);
                let b_cur = &b[row..row + nx];
                let out_row = &mut out[row..row + nx];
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
                    out[c] = x[c] + omega * level.inv_diag[c] * (b[c] - ax);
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
                    out[c] = x[c] + omega * id * (b[c] - ax);
                }
            }
        }
    }
}

/// Computes the residual `res = b - A x` (0 on non-Interior cells).
#[inline(never)]
fn residual(level: &MgLevel, x: &[f64], b: &[f64], res: &mut [f64]) {
    let [nx, ny, nz] = level.dims;
    let non_periodic = !level.periodic[0] && !level.periodic[1] && !level.periodic[2];
    if non_periodic && nz > 1 && nx >= 4 && ny >= 3 && nz >= 3 && level.row_uniform.len() == ny * nz
    {
        residual_3d_rows(level, x, b, res);
        return;
    }
    apply_level(level, x, res);
    let n = level.inv_diag.len();
    let zero = F64x2::splat(0.0);
    let mut i = 0;
    while i + 2 <= n {
        let active = F64x2::load(&level.inv_diag[i..]).ne(zero);
        let r = F64x2::load(&b[i..]) - F64x2::load(&res[i..]);
        F64x2::select(active, r, zero).store(&mut res[i..i + 2]);
        i += 2;
    }
    while i < n {
        res[i] = if level.inv_diag[i] != 0.0 {
            b[i] - res[i]
        } else {
            0.0
        };
        i += 1;
    }
}

/// Fused single-pass residual `res = b - A x` on 3D non-periodic levels using `row_uniform`.
#[inline(never)]
fn residual_3d_rows(level: &MgLevel, x: &[f64], b: &[f64], res: &mut [f64]) {
    let [nx, ny, nz] = level.dims;
    let s1 = nx;
    let s2 = nx * ny;
    for k in 0..nz {
        for j in 0..ny {
            let row = nx * (j + ny * k);
            if level.row_uniform[j + ny * k] {
                res[row] = b[row] - ax_cell_non_periodic(level, x, row, s1, s2, true);
                let b_cur = &b[row..row + nx];
                let r_row = &mut res[row..row + nx];
                for_each_uniform_pair(x, row, nx, s1, s2, |i, _xc, ax| {
                    let [r0, r1] = (F64x2::from_array([b_cur[i], b_cur[i + 1]]) - ax).to_array();
                    r_row[i] = r0;
                    r_row[i + 1] = r1;
                });
                let tail = 1 + ((nx - 2) & !1);
                for i in tail..nx {
                    let c = row + i;
                    res[c] = b[c] - ax_cell_non_periodic(level, x, c, s1, s2, true);
                }
            } else {
                for i in 0..nx {
                    let c = row + i;
                    res[c] = if level.inv_diag[c] != 0.0 {
                        b[c] - ax_cell_non_periodic(level, x, c, s1, s2, true)
                    } else {
                        0.0
                    };
                }
            }
        }
    }
}
