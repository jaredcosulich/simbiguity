//! Direct sparse LU pressure solve for build-time benchmarking and verification
//! against the preconditioned conjugate-gradient solver.

use alloc::vec::Vec;
#[cfg(not(all(target_arch = "wasm32", not(target_os = "wasi"))))]
use simbiguity_core::parallel::Serial;
use simbiguity_math::linsolve::SolveError;
use simbiguity_math::sparse::{SparseLu, SparseLuScratch, SparseMatrix, SymbolicLu};

use crate::grid::Grid;

use super::project::cell_divergence;
use super::project_ops::build_rhs_simd_into;
#[cfg(not(all(target_arch = "wasm32", not(target_os = "wasi"))))]
use super::project_ops::subtract_gradient_on;
#[cfg(all(target_arch = "wasm32", not(target_os = "wasi")))]
use super::project_ops::subtract_gradient_serial;
use super::{PressureSystem, NONE};

/// Summary statistics returned by a direct [`SparseLu`] pressure projection.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SparseLuStats {
    /// Non-zero entries in the assembled Poisson matrix `A`.
    pub matrix_nnz: usize,
    /// Total non-zero entries stored in the LU factors (`L` off-diagonals + `U`).
    pub factor_nnz: usize,
    /// Factor fill-in ratio `factor_nnz / matrix_nnz`.
    pub fill_ratio: f64,
    /// Max-norm divergence residual `max_c |∇·u_c − sources_c|` after projection.
    pub residual: f64,
}

impl PressureSystem {
    /// Materialises the discrete pressure Poisson operator `A` as a
    /// [`SparseMatrix`] matching [`PressureSystem::apply`].
    ///
    /// Unsolved cells (`diag == 0`, such as solids or air cells outside a
    /// liquid mask) receive an identity row (`A_cc = 1`) so that `A φ = b`
    /// pins `φ_c = 0` when `b_c = 0` and stays non-singular whenever the fluid
    /// domain touches an open boundary.
    pub fn to_sparse_matrix(&self) -> SparseMatrix {
        let cells = self.diag.len();
        let mut mat = SparseMatrix::new(cells, cells);
        for c in 0..cells {
            let d = self.diag[c];
            if d == 0.0 {
                mat.add(c, c, 1.0);
                continue;
            }
            mat.add(c, c, d);
            for a in 0..3 {
                let coeff = self.plus[a][c];
                if coeff != 0.0 {
                    let nb = self.up[a][c];
                    if nb != NONE {
                        let nb = nb as usize;
                        if nb < cells {
                            mat.add(c, nb, coeff);
                            mat.add(nb, c, coeff);
                        }
                    }
                }
            }
        }
        mat
    }
}

/// Reusable direct [`SparseLu`] solver for a [`PressureSystem`].
///
/// Holds the assembled sparse matrix, minimum-degree column ordering
/// ([`SymbolicLu`]), factored `L`/`U` storage, and scratch buffers so callers
/// and build-time benchmarks can compare both full numeric factorisation +
/// solve (required whenever obstacles change) and cached triangular
/// back-substitution against conjugate gradient on the exact same system.
#[derive(Debug, Clone)]
pub struct SparseLuPressureSolver {
    matrix: SparseMatrix,
    symbolic: SymbolicLu,
    lu: SparseLu,
    scratch: SparseLuScratch,
    matrix_nnz: usize,
    factor_nnz: usize,
}

impl SparseLuPressureSolver {
    /// Assembles `A`, computes its minimum-degree symbolic ordering, and
    /// performs the initial numeric LU factorisation.
    ///
    /// Returns [`SolveError::Singular`] on a closed box with no open boundary
    /// (where pressure is only determined up to an additive constant).
    pub fn new(system: &PressureSystem) -> Result<Self, SolveError> {
        let matrix = system.to_sparse_matrix();
        let csc = matrix.to_csc();
        let matrix_nnz = csc.values.len();
        let symbolic = SymbolicLu::new(&matrix);
        let n = matrix.cols;
        let mut lu = SparseLu::empty(n);
        let mut scratch = SparseLuScratch::new(n);
        lu.factor_into(&symbolic, &matrix, &mut scratch)?;
        let factor_nnz = lu.l_values.len() + lu.u_values.len();
        Ok(Self {
            matrix,
            symbolic,
            lu,
            scratch,
            matrix_nnz,
            factor_nnz,
        })
    }

    /// Number of non-zero entries in the assembled Poisson matrix `A`.
    pub fn matrix_nnz(&self) -> usize {
        self.matrix_nnz
    }

    /// Number of non-zero entries stored across the `L` and `U` factors.
    pub fn factor_nnz(&self) -> usize {
        self.factor_nnz
    }

    /// Fill-in ratio `factor_nnz / matrix_nnz`.
    pub fn fill_ratio(&self) -> f64 {
        if self.matrix_nnz == 0 {
            0.0
        } else {
            self.factor_nnz as f64 / self.matrix_nnz as f64
        }
    }

    /// Re-factors `A` numerically (reusing symbolic ordering and buffers),
    /// solves `A φ = b`, and subtracts `∇φ` from `u`.
    pub fn factor_and_project(
        &mut self,
        grid: &Grid,
        system: &PressureSystem,
        u: &mut [Vec<f64>; 3],
        phi: &mut [f64],
        sources: &[f64],
    ) -> Result<SparseLuStats, SolveError> {
        self.lu
            .factor_into(&self.symbolic, &self.matrix, &mut self.scratch)?;
        self.factor_nnz = self.lu.l_values.len() + self.lu.u_values.len();
        self.solve_and_project(grid, system, u, phi, sources)
    }

    /// Solves `A φ = b` using the cached LU factors and subtracts `∇φ` from `u`.
    pub fn solve_and_project(
        &mut self,
        grid: &Grid,
        system: &PressureSystem,
        u: &mut [Vec<f64>; 3],
        phi: &mut [f64],
        sources: &[f64],
    ) -> Result<SparseLuStats, SolveError> {
        let h = grid.spacing();
        let mut b_guard = system.b_scratch.borrow_mut();
        build_rhs_simd_into(grid, system, u, sources, h, &mut b_guard);
        self.lu.solve_into(&b_guard, phi, &mut self.scratch)?;
        for (p, &d) in phi.iter_mut().zip(&system.diag) {
            if d == 0.0 {
                *p = 0.0;
            }
        }
        #[cfg(all(target_arch = "wasm32", not(target_os = "wasi")))]
        {
            subtract_gradient_serial(grid, system, u, phi, h);
        }
        #[cfg(not(all(target_arch = "wasm32", not(target_os = "wasi"))))]
        {
            subtract_gradient_on(&Serial, grid, system, u, phi, h);
        }
        let mut residual = 0.0_f64;
        for c in 0..grid.cell_count() {
            if system.diag[c] > 0.0 {
                let wanted = sources.get(c).copied().unwrap_or(0.0);
                let err = (cell_divergence(grid, u, c) - wanted).abs();
                if err > residual {
                    residual = err;
                }
            }
        }
        Ok(SparseLuStats {
            matrix_nnz: self.matrix_nnz,
            factor_nnz: self.factor_nnz,
            fill_ratio: self.fill_ratio(),
            residual,
        })
    }
}

#[cfg(test)]
mod tests {
    use alloc::vec;
    use alloc::vec::Vec;

    use simbiguity_math::linsolve::SolveError;

    use super::*;
    use crate::grid::{Boundaries, Boundary, Grid};
    use crate::poisson::{project_with_sources, Preconditioner, PressureSystem};

    fn open_top_grid(nx: usize, ny: usize, nz: usize) -> Grid {
        let mut b = Boundaries::closed();
        b.y[1] = Boundary::Open;
        Grid::new(nx, ny, nz, 0.1, b).expect("valid open-top grid")
    }

    fn zero_velocities(g: &Grid) -> [Vec<f64>; 3] {
        [
            vec![0.0; g.face_dims(0).iter().product()],
            vec![0.0; g.face_dims(1).iter().product()],
            vec![0.0; g.face_dims(2).iter().product()],
        ]
    }

    /// `PressureSystem::to_sparse_matrix` matches `PressureSystem::apply` on
    /// every fluid cell and places an identity row on solid/unsolved cells.
    #[test]
    fn to_sparse_matrix_matches_apply_on_open_3d_and_solid_grid() {
        let mut g = open_top_grid(5, 4, 4);
        g.set_solid([2, 1, 2], true).expect("valid solid");
        let solid_cell = g.cell(2, 1, 2);
        let sys = PressureSystem::new(&g);
        let mat = sys.to_sparse_matrix();
        let csc = mat.to_csc();
        let cells = g.cell_count();
        let x: Vec<f64> = (0..cells).map(|c| ((c as f64) * 0.37).sin()).collect();
        let mut ax_apply = vec![0.0; cells];
        sys.apply(&x, &mut ax_apply);

        let mut ax_csc = vec![0.0; cells];
        for (col, &xc) in x.iter().enumerate().take(csc.n) {
            let start = csc.col_ptr[col];
            let end = csc.col_ptr[col + 1];
            for idx in start..end {
                ax_csc[csc.row_idx[idx]] += csc.values[idx] * xc;
            }
        }
        for c in 0..cells {
            if c == solid_cell {
                assert!((ax_csc[c] - x[c]).abs() < 1e-12);
            } else {
                assert!(
                    (ax_csc[c] - ax_apply[c]).abs() < 1e-12,
                    "cell {c}: csc={} apply={}",
                    ax_csc[c],
                    ax_apply[c]
                );
            }
        }
    }

    /// `SparseLuPressureSolver` produces the same pressure `phi` and
    /// divergence-free velocity field as MIC(0) CG on an open-top 3D grid,
    /// exhibits fill-in (`factor_nnz > matrix_nnz`, `fill_ratio > 1`), and
    /// agrees between `solve_and_project` and `factor_and_project`.
    #[test]
    fn sparse_lu_projection_matches_cg_and_reports_fill_in() {
        let g = open_top_grid(6, 6, 6);
        let sys = PressureSystem::new_with(&g, Preconditioner::Mic0);
        let mut solver = SparseLuPressureSolver::new(&sys).expect("open-top matrix is SPD");
        assert!(solver.matrix_nnz() > g.cell_count());
        assert!(solver.factor_nnz() > solver.matrix_nnz());
        assert!(solver.fill_ratio() > 1.0);

        let mut u_init = zero_velocities(&g);
        for (idx, v) in u_init[0].iter_mut().enumerate() {
            *v = ((idx as f64) * 0.29).sin() * 0.5;
        }
        for (idx, v) in u_init[1].iter_mut().enumerate() {
            *v = ((idx as f64) * 0.41).cos() * 0.5;
        }
        for (idx, v) in u_init[2].iter_mut().enumerate() {
            *v = ((idx as f64) * 0.17).sin() * 0.5;
        }
        for (axis, field) in u_init.iter_mut().enumerate() {
            g.impose(axis, field);
        }

        let mut u_cg = u_init.clone();
        let mut phi_cg = vec![0.0; g.cell_count()];
        let cg_stats = project_with_sources(&g, &sys, &mut u_cg, &mut phi_cg, &[], 1e-12, 400);
        assert!(cg_stats.converged);

        let mut u_solve = u_init.clone();
        let mut phi_solve = vec![0.0; g.cell_count()];
        let solve_stats = solver
            .solve_and_project(&g, &sys, &mut u_solve, &mut phi_solve, &[])
            .expect("cached solve succeeds");
        assert_eq!(solve_stats.matrix_nnz, solver.matrix_nnz());
        assert_eq!(solve_stats.factor_nnz, solver.factor_nnz());
        assert_eq!(solve_stats.fill_ratio, solver.fill_ratio());
        assert!(
            solve_stats.residual < 1e-11,
            "expected near-zero divergence residual, got {}",
            solve_stats.residual
        );

        let mut u_factor = u_init;
        let mut phi_factor = vec![0.0; g.cell_count()];
        let factor_stats = solver
            .factor_and_project(&g, &sys, &mut u_factor, &mut phi_factor, &[])
            .expect("factor + solve succeeds");
        assert!(
            factor_stats.residual < 1e-11,
            "expected near-zero divergence residual, got {}",
            factor_stats.residual
        );

        for c in 0..g.cell_count() {
            assert!((phi_solve[c] - phi_cg[c]).abs() < 1e-9);
            assert_eq!(phi_solve[c].to_bits(), phi_factor[c].to_bits());
        }
        for axis in 0..3 {
            for (a, b) in u_solve[axis].iter().zip(&u_cg[axis]) {
                assert!((a - b).abs() < 1e-9);
            }
            for (a, b) in u_solve[axis].iter().zip(&u_factor[axis]) {
                assert_eq!(a.to_bits(), b.to_bits());
            }
        }
    }

    /// A sealed closed box has a constant-pressure nullspace, so direct sparse
    /// LU factorisation returns `SolveError::Singular`.
    #[test]
    fn closed_box_returns_singular_error() {
        let g = Grid::new(4, 4, 4, 0.1, Boundaries::closed()).expect("valid closed box");
        let sys = PressureSystem::new(&g);
        let err = SparseLuPressureSolver::new(&sys).expect_err("closed box is singular");
        assert!(
            matches!(err, SolveError::Singular { .. }),
            "expected Singular, got {err:?}"
        );
    }

    /// `SparseLuPressureSolver::solve_and_project` respects divergence sources
    /// and zeroes pressure on unsolved air cells in a liquid mask.
    #[test]
    fn sparse_lu_handles_sources_and_liquid_mask() {
        let g = Grid::new(2, 2, 1, 0.1, Boundaries::closed()).expect("valid tray");
        let liquid: Vec<bool> = (0..g.cell_count()).map(|c| g.cell_ijk(c)[1] == 0).collect();
        let sys = PressureSystem::with_liquid(&g, &liquid);
        let mut solver = SparseLuPressureSolver::new(&sys).expect("air boundary pins pressure");
        let sources: Vec<f64> = liquid.iter().map(|&w| if w { 2.0 } else { 0.0 }).collect();
        let mut u = zero_velocities(&g);
        let mut phi = vec![99.0; g.cell_count()];
        let stats = solver
            .solve_and_project(&g, &sys, &mut u, &mut phi, &sources)
            .expect("solve with sources");
        assert!(stats.residual < 1e-12);
        assert_eq!(phi[g.cell(0, 1, 0)], 0.0);
        assert_eq!(phi[g.cell(1, 1, 0)], 0.0);
        assert!((u[1][g.face(1, 0, 1, 0)] - 0.2).abs() < 1e-12);
    }
}
