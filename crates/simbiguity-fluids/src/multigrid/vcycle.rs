//! Symmetric geometric multigrid V-cycle execution (serial and executor-driven).

use simbiguity_core::parallel::Executor;

use super::smooth::{
    post_smooth, post_smooth_on, pre_smooth_and_residual, pre_smooth_and_residual_on, smooth,
    smooth_from_zero,
};
use super::transfer::{prolong, prolong_on, restrict, restrict_on};
use super::{MultigridHierarchy, MultigridScratch};

/// Pre- and post-smoothing weights for 3D 2-stage Chebyshev damped Jacobi on
/// `[1/3, 2]`: roots `c ± d/√2` with `c = 7/6`, `d = 5/6`.
const OMEGA_3D: [f64; 2] = [0.569_501_326_709_092_4, 1.731_868_453_234_632_2];

/// Pre- and post-smoothing weights for 2D 2-stage Chebyshev damped Jacobi on
/// `[1/2, 2]`: roots `c ± d/√2` with `c = 5/4`, `d = 3/4`.
const OMEGA_2D: [f64; 2] = [0.561_693_614_658_930_3, 1.389_525_897_536_191_6];

/// Damping weight for the coarsest-level Jacobi sweeps (strictly in `(0, 1)`
/// so the coarsest solve is unconditionally SPD on singular and non-singular
/// systems alike).
const COARSE_OMEGA_3D: f64 = 6.0 / 7.0;
const COARSE_OMEGA_2D: f64 = 4.0 / 5.0;

/// Fixed damped-Jacobi iterations on the coarsest grid (typically ≤ 32 cells).
const COARSE_SWEEPS: usize = 24;

impl MultigridHierarchy {
    /// Applies one symmetric multigrid V-cycle: `out ≈ A⁻¹ r`.
    pub fn v_cycle(&self, r: &[f64], out: &mut [f64], scratch: &mut MultigridScratch) {
        if self.levels.len() == 1 {
            self.solve_coarsest(0, r, out, &mut scratch.tmp[0]);
            return;
        }
        let weights = if self.is_3d { OMEGA_3D } else { OMEGA_2D };
        let last = self.levels.len() - 1;

        for l in 0..last {
            if l == 0 {
                pre_smooth_and_residual(
                    &self.levels[0],
                    r,
                    out,
                    &mut scratch.tmp[0],
                    &mut scratch.res[0],
                    weights,
                );
            } else {
                pre_smooth_and_residual(
                    &self.levels[l],
                    &scratch.b[l],
                    &mut scratch.x[l],
                    &mut scratch.tmp[l],
                    &mut scratch.res[l],
                    weights,
                );
            }
            let (_, b_hi) = scratch.b.split_at_mut(l + 1);
            restrict(
                &self.levels[l],
                &self.levels[l + 1],
                &scratch.res[l],
                &mut b_hi[0],
                &mut scratch.row_buf,
            );
        }

        self.solve_coarsest(
            last,
            &scratch.b[last],
            &mut scratch.x[last],
            &mut scratch.tmp[last],
        );

        for l in (0..last).rev() {
            if l == 0 {
                prolong(
                    &self.levels[0],
                    &self.levels[1],
                    &scratch.x[1],
                    out,
                    &mut scratch.row_buf,
                );
                post_smooth(&self.levels[0], r, out, &mut scratch.tmp[0], weights);
            } else {
                let (x_lo, x_hi) = scratch.x.split_at_mut(l + 1);
                prolong(
                    &self.levels[l],
                    &self.levels[l + 1],
                    &x_hi[0],
                    &mut x_lo[l],
                    &mut scratch.row_buf,
                );
                post_smooth(
                    &self.levels[l],
                    &scratch.b[l],
                    &mut x_lo[l],
                    &mut scratch.tmp[l],
                    weights,
                );
            }
        }
    }

    /// Executor-driven twin of [`Self::v_cycle`], bit-identical for any thread
    /// count while fast-pathing straight to [`Self::v_cycle`] when `exec` is
    /// single-threaded.
    pub fn v_cycle_on(
        &self,
        exec: &dyn Executor,
        r: &[f64],
        out: &mut [f64],
        scratch: &mut MultigridScratch,
    ) {
        if exec.threads() <= 1 {
            self.v_cycle(r, out, scratch);
            return;
        }
        if self.levels.len() == 1 {
            self.solve_coarsest(0, r, out, &mut scratch.tmp[0]);
            return;
        }
        let weights = if self.is_3d { OMEGA_3D } else { OMEGA_2D };
        let last = self.levels.len() - 1;

        for l in 0..last {
            if l == 0 {
                pre_smooth_and_residual_on(
                    exec,
                    &self.levels[0],
                    r,
                    out,
                    &mut scratch.tmp[0],
                    &mut scratch.res[0],
                    weights,
                );
            } else {
                pre_smooth_and_residual_on(
                    exec,
                    &self.levels[l],
                    &scratch.b[l],
                    &mut scratch.x[l],
                    &mut scratch.tmp[l],
                    &mut scratch.res[l],
                    weights,
                );
            }
            let (_, b_hi) = scratch.b.split_at_mut(l + 1);
            restrict_on(
                exec,
                &self.levels[l],
                &self.levels[l + 1],
                &scratch.res[l],
                &mut b_hi[0],
                &mut scratch.row_buf,
            );
        }

        self.solve_coarsest(
            last,
            &scratch.b[last],
            &mut scratch.x[last],
            &mut scratch.tmp[last],
        );

        for l in (0..last).rev() {
            if l == 0 {
                prolong_on(
                    exec,
                    &self.levels[0],
                    &self.levels[1],
                    &scratch.x[1],
                    out,
                    &mut scratch.row_buf,
                );
                post_smooth_on(exec, &self.levels[0], r, out, &mut scratch.tmp[0], weights);
            } else {
                let (x_lo, x_hi) = scratch.x.split_at_mut(l + 1);
                prolong_on(
                    exec,
                    &self.levels[l],
                    &self.levels[l + 1],
                    &x_hi[0],
                    &mut x_lo[l],
                    &mut scratch.row_buf,
                );
                post_smooth_on(
                    exec,
                    &self.levels[l],
                    &scratch.b[l],
                    &mut x_lo[l],
                    &mut scratch.tmp[l],
                    weights,
                );
            }
        }
    }

    /// Runs a fixed count of damped Jacobi sweeps on the coarsest grid so the
    /// coarsest operator is strictly linear, symmetric and positive-definite.
    fn solve_coarsest(&self, l: usize, b: &[f64], out: &mut [f64], tmp: &mut [f64]) {
        let level = &self.levels[l];
        let omega = if self.is_3d {
            COARSE_OMEGA_3D
        } else {
            COARSE_OMEGA_2D
        };
        smooth_from_zero(level, b, tmp, omega);
        let pairs = (COARSE_SWEEPS - 2) / 2;
        smooth(level, tmp, b, out, omega);
        for _ in 0..pairs {
            smooth(level, out, b, tmp, omega);
            smooth(level, tmp, b, out, omega);
        }
    }
}
