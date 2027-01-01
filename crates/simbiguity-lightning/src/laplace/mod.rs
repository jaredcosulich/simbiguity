//! 2D and 3D electrostatic Laplace solvers with Dirichlet boundaries.
//!
//! Solves `∇²φ = 0` on Cartesian grids using red-black successive
//! over-relaxation (SOR) and 2D geometric multigrid V-cycles with zero external
//! dependencies (`#![no_std]` + `alloc`).

#[cfg(test)]
mod exact_tests;
mod grid2d;
mod grid3d;
mod multigrid2d;
mod multigrid3d;
mod multigrid3d_ops;

pub use grid2d::LaplaceGrid2d;
pub use grid3d::LaplaceGrid3d;

/// Summary returned by [`LaplaceGrid2d::solve`] and [`LaplaceGrid3d::solve`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SolveResult {
    /// Number of relaxation iterations (or multigrid cycles) executed.
    pub iterations: usize,
    /// Maximum discrete Laplacian residual across all free cells after solving.
    pub max_residual: f64,
    /// Whether `max_residual <= tolerance` was reached within `max_iters`.
    pub converged: bool,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::LightningError;
    use simbiguity_math::Vec3;

    /// Verifies that the 2D Laplace solver drives max residual <= 1e-8 around a grounded mast.
    #[test]
    fn laplace_solver_residual() {
        let mut grid = LaplaceGrid2d::new(33, 33).expect("valid 2D grid");
        for x in 0..33 {
            grid.set_fixed(x, 0, 1.0).expect("ground electrode");
            grid.set_fixed(x, 32, 0.0).expect("cloud electrode");
        }
        // Add a grounded mast in the centre to break trivial 1D linearity.
        for y in 0..14 {
            grid.set_fixed(16, y, 1.0).expect("grounded mast");
        }
        let res = grid.solve(1e-10, 80).expect("solve succeeds");
        assert!(res.converged, "expected convergence, got {res:?}");
        assert!(
            res.max_residual <= 1e-8,
            "max residual {} exceeded 1e-8",
            res.max_residual
        );
        assert!(grid.max_residual() <= 1e-8);
    }

    /// Verifies exact linear potential, electric field, and bilinear sampling between parallel plates.
    #[test]
    fn laplace_2d_linear_plate_exact() {
        let mut grid = LaplaceGrid2d::new(16, 17).expect("valid 2D grid");
        for x in 0..16 {
            grid.set_fixed(x, 0, 0.0).expect("bottom");
            grid.set_fixed(x, 16, 1.0).expect("top");
        }
        let res = grid.solve(1e-10, 60).expect("solve");
        assert!(res.converged);
        for y in 0..17 {
            let expected = y as f64 / 16.0;
            let got = grid.get(8, y);
            assert!(
                (got - expected).abs() < 1e-7,
                "y={y}: got {got}, expected {expected}"
            );
        }
        let e = grid.field_at_cell(8, 8, 2.0);
        assert!(e.x.abs() < 1e-7);
        assert!((e.y - (-1.0 / 32.0)).abs() < 1e-7);
        let mid = grid.sample_potential(8.5 * 2.0, 8.5 * 2.0, 2.0);
        assert!((mid - 8.5 / 16.0).abs() < 1e-6);
    }

    /// Verifies that the 3D Laplace red-black SOR solver converges below 1e-8 residual.
    #[test]
    fn laplace_3d_solver_converges() {
        let mut grid = LaplaceGrid3d::new(9, 9, 9).expect("valid 3D grid");
        for z in 0..9 {
            for x in 0..9 {
                grid.set_fixed(x, 0, z, 1.0).expect("ground");
                grid.set_fixed(x, 8, z, 0.0).expect("cloud");
            }
        }
        grid.set_fixed(4, 3, 4, 1.0).expect("tip");
        grid.init_vertical_ramp(1.0, 0.0);
        let res = grid.solve(1e-9, 400).expect("3D solve");
        assert!(res.converged, "3D solve did not converge: {res:?}");
        assert!(res.max_residual <= 1e-8);
        let p = grid.sample_potential(Vec3::new(4.0, 4.0, 4.0), 1.0);
        assert!(p > 0.0 && p < 1.0);
        let e = grid.field_at_cell(4, 4, 4, 1.0);
        assert!(e.length() > 0.0);
    }

    /// Verifies that invalid grid sizes, out-of-bounds cells, and non-positive tolerances return errors.
    #[test]
    fn laplace_validation_errors() {
        assert_eq!(
            LaplaceGrid2d::new(2, 10).unwrap_err(),
            LightningError::InvalidGridDimensions {
                width: 2,
                height: 10,
                depth: 1
            }
        );
        assert_eq!(
            LaplaceGrid3d::new(5, 5, 2).unwrap_err(),
            LightningError::InvalidGridDimensions {
                width: 5,
                height: 5,
                depth: 2
            }
        );
        let mut g2 = LaplaceGrid2d::new(5, 5).expect("grid");
        assert_eq!(
            g2.set_fixed(5, 0, 1.0).unwrap_err(),
            LightningError::CellOutOfBounds { x: 5, y: 0, z: 0 }
        );
        assert_eq!(
            g2.solve(0.0, 10).unwrap_err(),
            LightningError::InvalidTolerance { tolerance: 0.0 }
        );
        assert!(matches!(
            g2.solve(f64::NAN, 10),
            Err(LightningError::InvalidTolerance { tolerance }) if tolerance.is_nan()
        ));
    }

    /// Exercises 2D mask mutation, SOR omega/box/sweep, and single multigrid V-cycle helpers directly.
    #[test]
    fn laplace_2d_low_level_operations() {
        let mut g = LaplaceGrid2d::new(16, 16).expect("grid");
        g.set_fixed(0, 0, 1.0).expect("fix corner");
        assert!(g.is_fixed(0, 0));
        assert_eq!(g.fixed_mask()[0], 1);
        g.set_free(0, 0).expect("free corner");
        assert!(!g.is_fixed(0, 0));
        assert_eq!(g.fixed_mask()[0], 0);
        g.set_potential(4, 4, 0.75).expect("set potential");
        assert!((g.get(4, 4) - 0.75).abs() < 1e-12);

        for x in 0..16 {
            g.set_fixed(x, 0, 1.0).expect("ground");
            g.set_fixed(x, 15, 0.0).expect("cloud");
        }
        g.init_vertical_ramp(1.0, 0.0);
        let omega = g.optimal_sor_omega();
        assert!(omega > 1.0 && omega < 2.0);
        let delta = g.red_black_sor_sweep(omega);
        assert!(delta >= 0.0);
        g.red_black_sor_box(2, 2, 12, 12, omega, 2);
        g.multigrid_v_cycle();
        assert!(g.max_residual() < 1e-3);
    }

    /// Exercises 3D mask inspection, SOR omega, full sweep, and local box relaxation directly.
    #[test]
    fn laplace_3d_low_level_operations() {
        let mut g = LaplaceGrid3d::new(7, 7, 7).expect("3d grid");
        g.set_fixed(0, 0, 0, 1.0).expect("fix origin");
        assert!(g.is_fixed(0, 0, 0));
        assert_eq!(g.fixed_mask()[0], 1);
        g.set_fixed(6, 6, 6, 0.0).expect("fix far corner");
        let omega = g.optimal_sor_omega();
        assert!(omega > 1.0 && omega < 2.0);
        let delta = g.red_black_sor_sweep(omega);
        assert!(delta > 0.0);
        g.red_black_sor_box(1, 1, 1, 6, 6, 6, omega, 3);
        assert!(g.get(3, 3, 3).is_finite());
    }
}
