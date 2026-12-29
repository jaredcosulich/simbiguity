//! Chebyshev damped-Jacobi smoothers, residual, and Laplacian apply kernels
//! for [`super::MgLevel`].

use simbiguity_core::parallel::{parallel_for_chunks_mut, Chunks, Executor};
use simbiguity_math::F64x2;

use super::smooth_3d::{
    residual_3d_rows, residual_3d_rows_range, smooth_3d_rows, smooth_3d_rows_range,
    smooth_general_3d_range,
};
use super::MgLevel;

/// Target z-planes per slab when partitioning 3D multigrid sweeps (`64 / 4 = 16` slabs).
const Z_SLAB_TARGET: usize = 4;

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

/// Executor-driven twin of [`pre_smooth_and_residual`], bit-identical for any
/// thread count.
pub(super) fn pre_smooth_and_residual_on(
    exec: &dyn Executor,
    level: &MgLevel,
    b: &[f64],
    out: &mut [f64],
    tmp: &mut [f64],
    res: &mut [f64],
    weights: [f64; 2],
) {
    smooth_from_zero_on(exec, level, b, tmp, weights[0]);
    smooth_on(exec, level, tmp, b, out, weights[1]);
    residual_on(exec, level, out, b, res);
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

/// Executor-driven twin of [`post_smooth`], bit-identical for any thread count.
pub(super) fn post_smooth_on(
    exec: &dyn Executor,
    level: &MgLevel,
    b: &[f64],
    out: &mut [f64],
    tmp: &mut [f64],
    weights: [f64; 2],
) {
    smooth_on(exec, level, out, b, tmp, weights[1]);
    smooth_on(exec, level, tmp, b, out, weights[0]);
}

/// Evaluates `A x` for a single non-periodic cell.
#[inline(never)]
pub(super) fn ax_cell_non_periodic(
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
    smooth_from_zero_slice(&level.inv_diag, b, out, omega);
}

/// Pointwise `out[i] = omega * inv_diag[i] * b[i]` over a contiguous slice.
fn smooth_from_zero_slice(inv_diag: &[f64], b: &[f64], out: &mut [f64], omega: f64) {
    let n = out.len();
    let ov = F64x2::splat(omega);
    let mut i = 0;
    while i + 2 <= n {
        let v = ov * F64x2::load(&inv_diag[i..]) * F64x2::load(&b[i..]);
        v.store(&mut out[i..i + 2]);
        i += 2;
    }
    while i < n {
        out[i] = omega * inv_diag[i] * b[i];
        i += 1;
    }
}

/// Executor-driven twin of [`smooth_from_zero`], splitting 3D grids into z-slabs.
pub(super) fn smooth_from_zero_on(
    exec: &dyn Executor,
    level: &MgLevel,
    b: &[f64],
    out: &mut [f64],
    omega: f64,
) {
    let [nx, ny, nz] = level.dims;
    if exec.threads() <= 1 || nz <= 1 {
        smooth_from_zero(level, b, out, omega);
        return;
    }
    let s2 = nx * ny;
    let chunks = Chunks::for_len(nz, Z_SLAB_TARGET);
    parallel_for_chunks_mut(
        exec,
        out,
        &chunks,
        s2,
        level.inv_diag.len(),
        |_, kr, dst| {
            let base = kr.start * s2;
            let len = dst.len();
            smooth_from_zero_slice(
                &level.inv_diag[base..base + len],
                &b[base..base + len],
                dst,
                omega,
            );
        },
    );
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
    if non_periodic && nz == 1 && level.uniform_interior && nx >= 4 && ny >= 3 {
        let s1 = nx;
        let s2 = nx * ny;
        let four = F64x2::splat(4.0);
        let ov_four = F64x2::splat(omega * 0.25);
        for j in 0..ny {
            let row = j * nx;
            let interior_end = if j > 0 && j + 1 < ny { nx - 2 } else { 0 };
            let mut i = 0;
            while i < nx {
                if i == 1 && interior_end > 1 {
                    while i < interior_end {
                        let c = row + i;
                        let xc = F64x2::load(&x[c..]);
                        let ax = four * xc
                            - F64x2::load(&x[c - 1..])
                            - F64x2::load(&x[c + 1..])
                            - F64x2::load(&x[c - s1..])
                            - F64x2::load(&x[c + s1..]);
                        (xc + ov_four * (F64x2::load(&b[c..]) - ax)).store(&mut out[c..c + 2]);
                        i += 2;
                    }
                    continue;
                }
                let c = row + i;
                let ax = ax_cell_non_periodic(level, x, c, s1, s2, false);
                out[c] = x[c] + omega * level.inv_diag[c] * (b[c] - ax);
                i += 1;
            }
        }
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

/// Executor-driven twin of [`smooth`], splitting 3D non-periodic grids into
/// disjoint z-slabs that match [`smooth`] bit for bit.
pub(super) fn smooth_on(
    exec: &dyn Executor,
    level: &MgLevel,
    x: &[f64],
    b: &[f64],
    out: &mut [f64],
    omega: f64,
) {
    let [nx, ny, nz] = level.dims;
    let non_periodic = !level.periodic[0] && !level.periodic[1] && !level.periodic[2];
    if exec.threads() <= 1 || !non_periodic || nz <= 1 {
        smooth(level, x, b, out, omega);
        return;
    }
    let s2 = nx * ny;
    let chunks = Chunks::for_len(nz, Z_SLAB_TARGET);
    if nx >= 4 && ny >= 3 && nz >= 3 && level.row_uniform.len() == ny * nz {
        parallel_for_chunks_mut(
            exec,
            out,
            &chunks,
            s2,
            level.inv_diag.len(),
            |_, kr, dst| {
                smooth_3d_rows_range(level, x, b, dst, kr, omega);
            },
        );
        return;
    }
    parallel_for_chunks_mut(
        exec,
        out,
        &chunks,
        s2,
        level.inv_diag.len(),
        |_, kr, dst| {
            smooth_general_3d_range(level, x, b, dst, kr, omega);
        },
    );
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
    #[cfg(any(not(target_arch = "wasm32"), target_feature = "simd128"))]
    if non_periodic && nz == 1 && level.uniform_interior && nx >= 4 && ny >= 3 {
        let s1 = nx;
        let s2 = nx * ny;
        let four = F64x2::splat(4.0);
        for j in 0..ny {
            let row = j * nx;
            let interior_end = if j > 0 && j + 1 < ny { nx - 2 } else { 0 };
            let mut i = 0;
            while i < nx {
                if i == 1 && interior_end > 1 {
                    while i < interior_end {
                        let c = row + i;
                        let ax = four * F64x2::load(&x[c..])
                            - F64x2::load(&x[c - 1..])
                            - F64x2::load(&x[c + 1..])
                            - F64x2::load(&x[c - s1..])
                            - F64x2::load(&x[c + s1..]);
                        (F64x2::load(&b[c..]) - ax).store(&mut res[c..c + 2]);
                        i += 2;
                    }
                    continue;
                }
                let c = row + i;
                res[c] = if level.inv_diag[c] != 0.0 {
                    b[c] - ax_cell_non_periodic(level, x, c, s1, s2, false)
                } else {
                    0.0
                };
                i += 1;
            }
        }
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

/// Executor-driven twin of [`residual`], splitting 3D non-periodic grids into
/// disjoint z-slabs that match [`residual`] bit for bit.
fn residual_on(exec: &dyn Executor, level: &MgLevel, x: &[f64], b: &[f64], res: &mut [f64]) {
    let [nx, ny, nz] = level.dims;
    let non_periodic = !level.periodic[0] && !level.periodic[1] && !level.periodic[2];
    if exec.threads() <= 1 || !non_periodic || nz <= 1 {
        residual(level, x, b, res);
        return;
    }
    let s2 = nx * ny;
    let chunks = Chunks::for_len(nz, Z_SLAB_TARGET);
    if nx >= 4 && ny >= 3 && nz >= 3 && level.row_uniform.len() == ny * nz {
        parallel_for_chunks_mut(
            exec,
            res,
            &chunks,
            s2,
            level.inv_diag.len(),
            |_, kr, dst| {
                residual_3d_rows_range(level, x, b, dst, kr);
            },
        );
        return;
    }
    parallel_for_chunks_mut(
        exec,
        res,
        &chunks,
        s2,
        level.inv_diag.len(),
        |_, kr, dst| {
            let base_cell = kr.start * s2;
            let end_cell = kr.end * s2;
            for c in base_cell..end_cell {
                dst[c - base_cell] = if level.inv_diag[c] != 0.0 {
                    b[c] - ax_cell_non_periodic(level, x, c, nx, s2, true)
                } else {
                    0.0
                };
            }
        },
    );
}
