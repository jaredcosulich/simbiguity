//! Deterministic 1D Thomas and 2D Jacobi-preconditioned Conjugate Gradient
//! linear solvers and reusable scratch buffers for the Kirchhoff–Richards
//! Newton Jacobian.

use alloc::vec;
use alloc::vec::Vec;

use crate::solver::DiffusionStats;

/// Number of cell-sized scratch arrays packed into [`SolverScratch::buf`]:
/// 11 solver arrays (`flux_x`, `flux_y`, `u`, `inv_d`, `rhs`, plus 6 linear
/// solver work arrays `du`, `r`, `diag`, `z`, `p`, `ap`) plus `theta_buf`
/// (solute advection reuses `u` and `inv_d` after `step_diffusion`).
const SCRATCH_SLOTS: usize = 12;

/// Grid geometry and scaled diffusion coefficients shared across Newton and
/// linear solver steps.
#[derive(Debug, Clone, Copy)]
pub(crate) struct GridParams {
    pub width: usize,
    pub height: usize,
    pub cx: f64,
    pub cy: f64,
    pub u_left: Option<f64>,
}

/// Reusable scratch buffer owned by [`crate::Sheet`] and packed into a single
/// contiguous allocation so warm simulation steps allocate zero heap memory.
#[derive(Default)]
pub(crate) struct SolverScratch {
    buf: Vec<f64>,
    pub last_stats: DiffusionStats,
}

impl core::fmt::Debug for SolverScratch {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("SolverScratch")
    }
}

impl Clone for SolverScratch {
    fn clone(&self) -> Self {
        Self::default()
    }
}

impl PartialEq for SolverScratch {
    fn eq(&self, _other: &Self) -> bool {
        true
    }
}

/// Mutable view into the disjoint scratch slices used by
/// [`crate::solver::step_diffusion`].
pub(crate) struct SolverSlices<'a> {
    pub flux_x: &'a mut [f64],
    pub flux_y: &'a mut [f64],
    pub u: &'a mut [f64],
    pub inv_d: &'a mut [f64],
    pub rhs: &'a mut [f64],
    /// Six contiguous `n`-element work arrays (`du`, `r`, `diag`, `z`, `p`, `ap`).
    pub work: &'a mut [f64],
}

/// Disjoint views into [`SolverScratch`] used by `advect_solute`.
pub(crate) struct AdvectSlices<'a> {
    pub flux_x: &'a [f64],
    pub flux_y: &'a [f64],
    pub theta_buf: &'a [f64],
    pub out_sum: &'a mut [f64],
    pub old_mobile: &'a mut [f64],
}

#[inline(never)]
fn split_n<'a>(rest: &mut &'a mut [f64], n: usize) -> &'a mut [f64] {
    let slice = core::mem::take(rest);
    let (head, tail) = slice.split_at_mut(n);
    *rest = tail;
    head
}

impl SolverScratch {
    /// Pre-allocates the contiguous scratch buffer for a grid of `n` cells.
    pub(crate) fn new(n: usize) -> Self {
        let mut s = Self::default();
        s.ensure_len(n);
        s
    }

    /// Ensures the contiguous buffer holds `14 * n` elements.
    #[inline(never)]
    pub(crate) fn ensure_len(&mut self, n: usize) {
        let need = n * SCRATCH_SLOTS;
        if self.buf.len() != need {
            self.buf = vec![0.0; need];
        }
    }

    /// Copies `src` into the `theta_buf` snapshot slot (`slot 11`) and returns it.
    #[inline(never)]
    pub(crate) fn snapshot_theta(&mut self, src: &[f64]) -> &[f64] {
        let n = src.len();
        self.ensure_len(n);
        let mut rest = self.buf.as_mut_slice();
        let _ = split_n(&mut rest, 11 * n);
        rest.copy_from_slice(src);
        rest
    }

    /// Disjoint views needed by `advect_solute` (reuses slots 2–3 for `out_sum`
    /// and `old_mobile` after `step_diffusion` finishes).
    pub(crate) fn advect_slices_mut(&mut self, n: usize) -> AdvectSlices<'_> {
        self.ensure_len(n);
        let mut rest = self.buf.as_mut_slice();
        let flux_x = split_n(&mut rest, n);
        let flux_y = split_n(&mut rest, n);
        let out_sum = split_n(&mut rest, n);
        let old_mobile = split_n(&mut rest, n);
        let _ = split_n(&mut rest, 7 * n);
        AdvectSlices {
            flux_x,
            flux_y,
            theta_buf: rest,
            out_sum,
            old_mobile,
        }
    }

    /// Resizes the contiguous buffer when the grid size changes and returns
    /// mutable views of the solver work arrays.
    pub(crate) fn slices_mut(&mut self, n: usize) -> SolverSlices<'_> {
        self.ensure_len(n);
        let mut rest = self.buf.as_mut_slice();
        let flux_x = split_n(&mut rest, n);
        let flux_y = split_n(&mut rest, n);
        let u = split_n(&mut rest, n);
        let inv_d = split_n(&mut rest, n);
        let rhs = split_n(&mut rest, n);
        let work = split_n(&mut rest, 6 * n);
        SolverSlices {
            flux_x,
            flux_y,
            u,
            inv_d,
            rhs,
            work,
        }
    }
}

/// Exact Thomas algorithm for the 1D SPD tridiagonal Jacobian
/// `J_u = diag(inv_d) + cx · L_1d`, writing the solution into `work[..n]`
/// (using `work[n..3*n]` as scratch).
pub(crate) fn solve_tridiagonal_into(
    inv_d: &[f64],
    rhs: &[f64],
    grid: &GridParams,
    work: &mut [f64],
) {
    let n = inv_d.len();
    if n == 0 {
        return;
    }
    let mut rest = work;
    let x = split_n(&mut rest, n);
    let cp = split_n(&mut rest, n);
    let dp = split_n(&mut rest, n);
    let cx = grid.cx;

    let b0 = inv_d[0]
        + if grid.u_left.is_some() { 2.0 * cx } else { 0.0 }
        + if n > 1 { cx } else { 0.0 };
    let d0 = if n > 1 { -cx } else { 0.0 };
    cp[0] = d0 / b0;
    dp[0] = rhs[0] / b0;

    for i in 1..n {
        let a_i = -cx;
        let d_i = if i + 1 < n { -cx } else { 0.0 };
        let b_i = inv_d[i] + cx + if i + 1 < n { cx } else { 0.0 };
        let denom = b_i - a_i * cp[i - 1];
        cp[i] = d_i / denom;
        dp[i] = (rhs[i] - a_i * dp[i - 1]) / denom;
    }

    x[n - 1] = dp[n - 1];
    for i in (0..n - 1).rev() {
        x[i] = dp[i] - cp[i] * x[i + 1];
    }
}

/// Assembles the Jacobi diagonal `diag[i] = inv_d[i] + L_ii` for the 2D SPD
/// Newton Jacobian `J_u = diag(inv_d) + L`.
pub(crate) fn build_jacobi_diag(inv_d: &[f64], grid: &GridParams, diag: &mut [f64]) {
    let (w, h, cx, cy) = (grid.width, grid.height, grid.cx, grid.cy);
    let sat_left = grid.u_left.is_some();
    for y in 0..h {
        let row = y * w;
        let has_up = y > 0;
        let has_dn = y + 1 < h;
        for xi in 0..w {
            let i = row + xi;
            let mut d = inv_d[i];
            if xi > 0 {
                d += cx;
            } else if sat_left {
                d += 2.0 * cx;
            }
            if xi + 1 < w {
                d += cx;
            }
            if has_up {
                d += cy;
            }
            if has_dn {
                d += cy;
            }
            diag[i] = d;
        }
    }
}

/// Applies the 2D SPD Newton Jacobian `A p = (diag + L) p` in exact row-major
/// order and returns the dot product `p · (A p)`.
pub(crate) fn pcg_matvec(diag: &[f64], p: &[f64], ap: &mut [f64], grid: &GridParams) -> f64 {
    let (w, h, cx, cy) = (grid.width, grid.height, grid.cx, grid.cy);
    let mut p_ap = 0.0;
    for y in 0..h {
        let row = y * w;
        let has_up = y > 0;
        let has_dn = y + 1 < h;
        for xi in 0..w {
            let i = row + xi;
            let mut v = diag[i] * p[i];
            if xi > 0 {
                v -= cx * p[i - 1];
            }
            if xi + 1 < w {
                v -= cx * p[i + 1];
            }
            if has_up {
                v -= cy * p[i - w];
            }
            if has_dn {
                v -= cy * p[i + w];
            }
            ap[i] = v;
            p_ap += p[i] * v;
        }
    }
    p_ap
}

/// Deterministic Jacobi-preconditioned Conjugate Gradient solver for the 2D
/// SPD Newton Jacobian `J_u = diag(inv_d) + L`, writing the solution into
/// `work[..n]` (using `work[n..6*n]` as scratch). Returns the iteration count.
pub(crate) fn solve_pcg_into(
    inv_d: &[f64],
    rhs: &[f64],
    grid: &GridParams,
    work: &mut [f64],
) -> usize {
    let n = grid.width * grid.height;
    let mut rest = work;
    let x = split_n(&mut rest, n);
    let r = split_n(&mut rest, n);
    let diag = split_n(&mut rest, n);
    let z = split_n(&mut rest, n);
    let p = split_n(&mut rest, n);
    let ap = rest;

    x.fill(0.0);
    r.copy_from_slice(rhs);
    build_jacobi_diag(inv_d, grid, diag);

    let mut rz = 0.0;
    for ((&ri, &di), zi_out) in r.iter().zip(diag.iter()).zip(z.iter_mut()) {
        let zi = ri / di;
        *zi_out = zi;
        rz += ri * zi;
    }
    if rz < 1e-28 {
        return 0;
    }
    let rz_tol = (rz * 1e-12).max(1e-26);

    p.copy_from_slice(z);
    let max_iters = (grid.width + grid.height).clamp(24, 48);
    let mut iters = 0;

    for _ in 0..max_iters {
        iters += 1;
        let p_ap = pcg_matvec(diag, p, ap, grid);
        if p_ap <= 1e-32 {
            break;
        }
        let alpha = rz / p_ap;
        let mut rz_new = 0.0;
        for (((((xi, ri), zi_out), &pi), &api), &di) in x
            .iter_mut()
            .zip(r.iter_mut())
            .zip(z.iter_mut())
            .zip(p.iter())
            .zip(ap.iter())
            .zip(diag.iter())
        {
            *xi += alpha * pi;
            *ri -= alpha * api;
            let zi = *ri / di;
            *zi_out = zi;
            rz_new += *ri * zi;
        }
        if rz_new < rz_tol {
            break;
        }
        let beta = rz_new / rz;
        for (pi, &zi) in p.iter_mut().zip(z.iter()) {
            *pi = zi + beta * *pi;
        }
        rz = rz_new;
    }

    iters
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Thomas solver reproduces the exact 1D SPD system solution for sealed,
    /// saturated-left, single-cell, and empty inputs.
    #[test]
    fn solve_tridiagonal_into_matches_exact_1d_system() {
        let g0 = GridParams {
            width: 0,
            height: 1,
            cx: 1.0,
            cy: 0.0,
            u_left: None,
        };
        solve_tridiagonal_into(&[], &[], &g0, &mut []);

        let g1 = GridParams {
            width: 1,
            height: 1,
            cx: 0.5,
            cy: 0.0,
            u_left: Some(1.0),
        };
        let mut w1 = [0.0; 3];
        solve_tridiagonal_into(&[2.0], &[6.0], &g1, &mut w1);
        assert!((w1[0] - 2.0).abs() < 1e-14);

        let inv_d = [1.0, 2.0, 1.5, 3.0, 0.5];
        let rhs = [1.0, -0.5, 0.25, 2.0, -1.0];
        let g5 = GridParams {
            width: 5,
            height: 1,
            cx: 0.75,
            cy: 0.0,
            u_left: None,
        };
        let mut w5 = [0.0; 15];
        solve_tridiagonal_into(&inv_d, &rhs, &g5, &mut w5);
        let x5 = &w5[..5];
        for i in 0..5 {
            let mut ax = inv_d[i] * x5[i];
            if i > 0 {
                ax += g5.cx * (x5[i] - x5[i - 1]);
            }
            if i + 1 < 5 {
                ax += g5.cx * (x5[i] - x5[i + 1]);
            }
            assert!((ax - rhs[i]).abs() < 1e-12, "row {i} residual too large");
        }
    }

    /// 2D `pcg_matvec` reproduces `A p` and `p · (A p)` on both rectangular
    /// and single-row/single-column degenerate grids.
    #[test]
    fn pcg_matvec_matches_reference_stencil_bit_identically() {
        for (w, h) in [(5, 4), (1, 4), (4, 1), (2, 2)] {
            let n = w * h;
            let inv_d: Vec<f64> = (0..n).map(|i| 1.0 + 0.13 * (i as f64)).collect();
            let p: Vec<f64> = (0..n).map(|i| ((i as f64) * 0.7 - 2.3) * 0.25).collect();
            let grid = GridParams {
                width: w,
                height: h,
                cx: 0.42,
                cy: 0.19,
                u_left: Some(1.0),
            };
            let mut diag = vec![0.0; n];
            build_jacobi_diag(&inv_d, &grid, &mut diag);

            let mut ap_fast = vec![0.0; n];
            let dot_fast = pcg_matvec(&diag, &p, &mut ap_fast, &grid);

            let mut ap_ref = vec![0.0; n];
            let mut dot_ref = 0.0;
            for y in 0..h {
                for x in 0..w {
                    let i = y * w + x;
                    let mut v = diag[i] * p[i];
                    if x > 0 {
                        v -= grid.cx * p[i - 1];
                    }
                    if x + 1 < w {
                        v -= grid.cx * p[i + 1];
                    }
                    if y > 0 {
                        v -= grid.cy * p[i - w];
                    }
                    if y + 1 < h {
                        v -= grid.cy * p[i + w];
                    }
                    ap_ref[i] = v;
                    dot_ref += p[i] * v;
                }
            }
            assert_eq!(ap_fast, ap_ref);
            assert_eq!(dot_fast.to_bits(), dot_ref.to_bits());
        }
    }

    /// Jacobi-PCG solves a 2D SPD Jacobian to tight residual tolerance and
    /// returns zero iterations for a zero right-hand side.
    #[test]
    fn solve_pcg_into_converges_and_short_circuits_zero_rhs() {
        let grid = GridParams {
            width: 6,
            height: 5,
            cx: 0.3,
            cy: 0.2,
            u_left: None,
        };
        let n = grid.width * grid.height;
        let inv_d = vec![2.5; n];
        let mut scratch = SolverScratch::new(1);
        let s = scratch.slices_mut(n);
        assert_eq!(s.flux_x.len(), n);

        let zero_rhs = vec![0.0; n];
        let iters_zero = solve_pcg_into(&inv_d, &zero_rhs, &grid, s.work);
        assert_eq!(iters_zero, 0);

        let mut rhs = vec![0.0; n];
        rhs[2 * grid.width + 3] = 1.0;
        let iters = solve_pcg_into(&inv_d, &rhs, &grid, s.work);
        assert!(iters > 0 && iters <= 48);
        let mut check = vec![0.0; n];
        pcg_matvec(&s.work[2 * n..3 * n], &s.work[..n], &mut check, &grid);
        let max_err = check
            .iter()
            .zip(rhs.iter())
            .map(|(a, b)| (a - b).abs())
            .fold(0.0_f64, f64::max);
        assert!(max_err < 1e-5, "PCG residual too large: {max_err:.3e}");
    }
}
