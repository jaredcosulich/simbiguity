//! Self-contained 3D multigrid-preconditioned conjugate gradient (MGPCG) solver
//! for [`super::LaplaceGrid3d`], combining a strictly symmetric geometric
//! multigrid V-cycle with [`simbiguity_math::cg::conjugate_gradient`].

use alloc::vec;
use alloc::vec::Vec;
use core::cell::RefCell;

use crate::error::LightningError;

use super::multigrid3d_ops::{
    assemble_coarse_level_3d, build_axis_interp_3d, coarsen_fixed_3d, prolong_3d, restrict_3d,
    MgLevel3d,
};
use super::SolveResult;

/// 2-stage Chebyshev damped Jacobi weights for 3D Laplacian eigenvalues in `[1/3, 2]`.
const OMEGA_3D: [f64; 2] = [0.569_501_326_709_092_4, 1.731_868_453_234_632_2];

/// Damping weight and sweep count for the coarsest-level Jacobi solve.
const COARSE_OMEGA_3D: f64 = 6.0 / 7.0;
const COARSE_SWEEPS: usize = 24;

/// Assembled 3D discrete Laplace system `A φ = b` over free cells.
pub(crate) struct LaplaceSystem3d {
    pub diag: Vec<f64>,
    pub plus: [Vec<f64>; 3],
    pub rhs: Vec<f64>,
}

/// Reusable per-level scratch storage so V-cycles perform zero heap allocations
/// inside CG iterations.
struct MgScratch3d {
    x: Vec<Vec<f64>>,
    tmp: Vec<Vec<f64>>,
    b: Vec<Vec<f64>>,
    res: Vec<Vec<f64>>,
    row_buf: Vec<f64>,
}

/// Self-contained 3D geometric multigrid preconditioner for [`LaplaceSystem3d`].
struct Multigrid3d {
    levels: Vec<MgLevel3d>,
}

/// Assembles the symmetric positive-definite 3D discrete Laplace matrix
/// (`diag`, `plus`) and Dirichlet right-hand side `rhs` for a `w × h × d` grid.
pub(crate) fn assemble_laplace_3d_system(
    w: usize,
    h: usize,
    d: usize,
    potential: &[f64],
    fixed: &[u8],
) -> LaplaceSystem3d {
    let n = w * h * d;
    let stride_z = w * h;
    let mut rhs = vec![0.0; n];
    let mut plus = [vec![0.0; n], vec![0.0; n], vec![0.0; n]];
    let mut diag = vec![0.0; n];

    for z in 0..d {
        let z_off = z * stride_z;
        for y in 0..h {
            let row = z_off + y * w;
            for x in 0..w {
                let i = row + x;
                if fixed[i] != 0 {
                    continue;
                }
                let mut count = 0.0;
                let mut b = 0.0;
                if x > 0 {
                    count += 1.0;
                    if fixed[i - 1] != 0 {
                        b += potential[i - 1];
                    }
                }
                if x + 1 < w {
                    count += 1.0;
                    if fixed[i + 1] != 0 {
                        b += potential[i + 1];
                    } else {
                        plus[0][i] = -1.0;
                    }
                }
                if y > 0 {
                    count += 1.0;
                    if fixed[i - w] != 0 {
                        b += potential[i - w];
                    }
                }
                if y + 1 < h {
                    count += 1.0;
                    if fixed[i + w] != 0 {
                        b += potential[i + w];
                    } else {
                        plus[1][i] = -1.0;
                    }
                }
                if z > 0 {
                    count += 1.0;
                    if fixed[i - stride_z] != 0 {
                        b += potential[i - stride_z];
                    }
                }
                if z + 1 < d {
                    count += 1.0;
                    if fixed[i + stride_z] != 0 {
                        b += potential[i + stride_z];
                    } else {
                        plus[2][i] = -1.0;
                    }
                }
                diag[i] = count;
                rhs[i] = b;
            }
        }
    }

    LaplaceSystem3d { diag, plus, rhs }
}

/// Evaluates the 3D Laplace operator `ax = A x` over free cells (zeroing fixed
/// Dirichlet cells).
#[allow(clippy::too_many_arguments)]
pub(crate) fn apply_laplace_3d(
    w: usize,
    h: usize,
    d: usize,
    fixed: &[u8],
    diag: &[f64],
    plus: &[Vec<f64>; 3],
    x: &[f64],
    ax: &mut [f64],
) {
    let stride_z = w * h;
    for z in 0..d {
        let z_off = z * stride_z;
        for y in 0..h {
            let row = z_off + y * w;
            for x_idx in 0..w {
                let i = row + x_idx;
                if fixed[i] != 0 {
                    ax[i] = 0.0;
                    continue;
                }
                let mut acc = diag[i] * x[i];
                if x_idx > 0 && fixed[i - 1] == 0 {
                    acc += plus[0][i - 1] * x[i - 1];
                }
                if x_idx + 1 < w && fixed[i + 1] == 0 {
                    acc += plus[0][i] * x[i + 1];
                }
                if y > 0 && fixed[i - w] == 0 {
                    acc += plus[1][i - w] * x[i - w];
                }
                if y + 1 < h && fixed[i + w] == 0 {
                    acc += plus[1][i] * x[i + w];
                }
                if z > 0 && fixed[i - stride_z] == 0 {
                    acc += plus[2][i - stride_z] * x[i - stride_z];
                }
                if z + 1 < d && fixed[i + stride_z] == 0 {
                    acc += plus[2][i] * x[i + stride_z];
                }
                ax[i] = acc;
            }
        }
    }
}

/// Applies one damped Jacobi sweep `x_out = x_in + omega * D⁻¹ (b - A x_in)`.
fn jacobi_sweep_3d(level: &MgLevel3d, x_in: &[f64], b: &[f64], x_out: &mut [f64], omega: f64) {
    let [w, h, d] = level.dims;
    apply_laplace_3d(w, h, d, &level.fixed, &level.diag, &level.plus, x_in, x_out);
    for i in 0..x_out.len() {
        let inv_d = level.inv_diag[i];
        x_out[i] = if inv_d > 0.0 {
            x_in[i] + omega * inv_d * (b[i] - x_out[i])
        } else {
            0.0
        };
    }
}

/// Pre-smooths from zero with two Chebyshev sweeps and computes `res = b - A x`.
fn pre_smooth_and_residual_3d(
    level: &MgLevel3d,
    b: &[f64],
    x_out: &mut [f64],
    tmp: &mut [f64],
    res: &mut [f64],
) {
    for i in 0..tmp.len() {
        tmp[i] = OMEGA_3D[0] * level.inv_diag[i] * b[i];
    }
    jacobi_sweep_3d(level, tmp, b, x_out, OMEGA_3D[1]);
    let [w, h, d] = level.dims;
    apply_laplace_3d(w, h, d, &level.fixed, &level.diag, &level.plus, x_out, res);
    for i in 0..res.len() {
        res[i] = if level.fixed[i] == 0 {
            b[i] - res[i]
        } else {
            0.0
        };
    }
}

/// Post-smooths with Chebyshev sweeps in reverse order `(ω₁, ω₀)` for exact symmetry.
fn post_smooth_3d(level: &MgLevel3d, b: &[f64], x: &mut [f64], tmp: &mut [f64]) {
    jacobi_sweep_3d(level, x, b, tmp, OMEGA_3D[1]);
    jacobi_sweep_3d(level, tmp, b, x, OMEGA_3D[0]);
}

impl Multigrid3d {
    /// Builds the 3D geometric multigrid hierarchy from an assembled system.
    fn build(dims: [usize; 3], fixed: &[u8], sys: &LaplaceSystem3d) -> Self {
        let inv_diag = sys
            .diag
            .iter()
            .map(|&v| if v > 0.0 { 1.0 / v } else { 0.0 })
            .collect();
        let mut levels = vec![MgLevel3d {
            dims,
            fixed: fixed.to_vec(),
            diag: sys.diag.clone(),
            inv_diag,
            plus: [
                sys.plus[0].clone(),
                sys.plus[1].clone(),
                sys.plus[2].clone(),
            ],
            interp: [Vec::new(), Vec::new(), Vec::new()],
            restrict_scale: 1.0,
        }];

        loop {
            let fine_dims = levels[levels.len() - 1].dims;
            let active_min = fine_dims
                .iter()
                .copied()
                .filter(|&n| n > 1)
                .min()
                .unwrap_or(1);
            let cells = fine_dims[0] * fine_dims[1] * fine_dims[2];
            if active_min <= 2 || cells <= 16 {
                break;
            }
            let coarse_dims = [
                if fine_dims[0] > 1 {
                    fine_dims[0].div_ceil(2)
                } else {
                    1
                },
                if fine_dims[1] > 1 {
                    fine_dims[1].div_ceil(2)
                } else {
                    1
                },
                if fine_dims[2] > 1 {
                    fine_dims[2].div_ceil(2)
                } else {
                    1
                },
            ];
            let coarsened_axes = (0..3).filter(|&a| coarse_dims[a] < fine_dims[a]).count();
            let last = levels.len() - 1;
            levels[last].interp = [
                build_axis_interp_3d(fine_dims[0], coarse_dims[0]),
                build_axis_interp_3d(fine_dims[1], coarse_dims[1]),
                build_axis_interp_3d(fine_dims[2], coarse_dims[2]),
            ];
            levels[last].restrict_scale = 4.0 / (1usize << coarsened_axes) as f64;
            let coarse_fixed = coarsen_fixed_3d(&levels[last].fixed, fine_dims, coarse_dims);
            levels.push(assemble_coarse_level_3d(coarse_dims, coarse_fixed));
        }

        Self { levels }
    }

    /// Allocates reusable scratch storage matching all levels of this hierarchy.
    fn new_scratch(&self) -> MgScratch3d {
        let mut x = Vec::with_capacity(self.levels.len());
        let mut tmp = Vec::with_capacity(self.levels.len());
        let mut b = Vec::with_capacity(self.levels.len());
        let mut res = Vec::with_capacity(self.levels.len());
        let mut max_w = 0usize;
        for (idx, level) in self.levels.iter().enumerate() {
            let n = level.diag.len();
            max_w = max_w.max(level.dims[0]);
            x.push(if idx == 0 { Vec::new() } else { vec![0.0; n] });
            b.push(if idx == 0 { Vec::new() } else { vec![0.0; n] });
            tmp.push(vec![0.0; n]);
            res.push(vec![0.0; n]);
        }
        MgScratch3d {
            x,
            tmp,
            b,
            res,
            row_buf: vec![0.0; max_w],
        }
    }

    /// Applies one symmetric V-cycle: `out ≈ A⁻¹ r`.
    fn v_cycle(&self, r: &[f64], out: &mut [f64], scratch: &mut MgScratch3d) {
        if self.levels.len() == 1 {
            self.solve_coarsest(0, r, out, &mut scratch.tmp[0]);
            return;
        }
        let last = self.levels.len() - 1;
        for l in 0..last {
            if l == 0 {
                pre_smooth_and_residual_3d(
                    &self.levels[0],
                    r,
                    out,
                    &mut scratch.tmp[0],
                    &mut scratch.res[0],
                );
            } else {
                pre_smooth_and_residual_3d(
                    &self.levels[l],
                    &scratch.b[l],
                    &mut scratch.x[l],
                    &mut scratch.tmp[l],
                    &mut scratch.res[l],
                );
            }
            let (_, b_hi) = scratch.b.split_at_mut(l + 1);
            restrict_3d(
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
                prolong_3d(
                    &self.levels[0],
                    &self.levels[1],
                    &scratch.x[1],
                    out,
                    &mut scratch.row_buf,
                );
                post_smooth_3d(&self.levels[0], r, out, &mut scratch.tmp[0]);
            } else {
                let (x_lo, x_hi) = scratch.x.split_at_mut(l + 1);
                prolong_3d(
                    &self.levels[l],
                    &self.levels[l + 1],
                    &x_hi[0],
                    &mut x_lo[l],
                    &mut scratch.row_buf,
                );
                post_smooth_3d(
                    &self.levels[l],
                    &scratch.b[l],
                    &mut x_lo[l],
                    &mut scratch.tmp[l],
                );
            }
        }
    }

    /// Runs a fixed even number of damped Jacobi sweeps on the coarsest grid.
    fn solve_coarsest(&self, l: usize, b: &[f64], out: &mut [f64], tmp: &mut [f64]) {
        let level = &self.levels[l];
        for i in 0..tmp.len() {
            tmp[i] = COARSE_OMEGA_3D * level.inv_diag[i] * b[i];
        }
        jacobi_sweep_3d(level, tmp, b, out, COARSE_OMEGA_3D);
        let pairs = (COARSE_SWEEPS - 2) / 2;
        for _ in 0..pairs {
            jacobi_sweep_3d(level, out, b, tmp, COARSE_OMEGA_3D);
            jacobi_sweep_3d(level, tmp, b, out, COARSE_OMEGA_3D);
        }
    }
}

/// Solves `∇²φ = 0` on a 3D grid with Dirichlet electrodes using geometric
/// multigrid-preconditioned conjugate gradient, writing free potentials in place.
pub(crate) fn solve_laplace_3d_mgpcg(
    w: usize,
    h: usize,
    d: usize,
    potential: &mut [f64],
    fixed: &[u8],
    tolerance: f64,
    max_iters: usize,
) -> Result<SolveResult, LightningError> {
    if w == 0 || h == 0 || d == 0 {
        return Err(LightningError::InvalidGridDimensions {
            width: w,
            height: h,
            depth: d,
        });
    }
    let sys = assemble_laplace_3d_system(w, h, d, potential, fixed);
    let mg = Multigrid3d::build([w, h, d], fixed, &sys);
    let scratch_cell = RefCell::new(mg.new_scratch());

    let mut x: Vec<f64> = potential
        .iter()
        .zip(fixed.iter())
        .map(|(&p, &f)| if f == 0 { p } else { 0.0 })
        .collect();
    let stats = simbiguity_math::cg::conjugate_gradient(
        |v, out| apply_laplace_3d(w, h, d, fixed, &sys.diag, &sys.plus, v, out),
        |r, z| mg.v_cycle(r, z, &mut scratch_cell.borrow_mut()),
        &sys.rhs,
        &mut x,
        tolerance,
        max_iters as u32,
    );

    for (dst, (&xi, &f)) in potential.iter_mut().zip(x.iter().zip(fixed.iter())) {
        if f == 0 {
            *dst = xi;
        }
    }

    Ok(SolveResult {
        iterations: stats.iterations as usize,
        max_residual: stats.residual,
        converged: stats.converged,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Verifies that `assemble_laplace_3d_system` and `apply_laplace_3d`
    /// produce zero residual on an exact linear vertical potential ramp
    /// between parallel 3D plates.
    #[test]
    fn laplace_3d_system_and_operator_annihilate_linear_ramp() {
        let (w, h, d) = (5, 5, 5);
        let n = w * h * d;
        let mut potential = vec![0.0; n];
        let mut fixed = vec![0u8; n];
        for z in 0..d {
            for y in 0..h {
                let val = y as f64 / (h - 1) as f64;
                for x in 0..w {
                    let i = (z * h + y) * w + x;
                    potential[i] = val;
                    if y == 0 || y == h - 1 {
                        fixed[i] = 1;
                    }
                }
            }
        }
        let sys = assemble_laplace_3d_system(w, h, d, &potential, &fixed);
        let mut ax = vec![0.0; n];
        apply_laplace_3d(w, h, d, &fixed, &sys.diag, &sys.plus, &potential, &mut ax);
        for i in 0..n {
            if fixed[i] == 0 {
                assert!(
                    (ax[i] - sys.rhs[i]).abs() < 1e-12,
                    "cell {i}: Ax={} != rhs={}",
                    ax[i],
                    sys.rhs[i]
                );
            } else {
                assert_eq!(ax[i], 0.0);
                assert_eq!(sys.diag[i], 0.0);
            }
        }
    }

    /// Verifies that the self-contained 3D V-cycle preconditioner is strictly
    /// symmetric (`<M⁻¹x, y> == <x, M⁻¹y>`) and positive-definite (`<M⁻¹x, x> > 0`).
    #[test]
    fn multigrid_3d_v_cycle_is_symmetric_positive_definite() {
        let (w, h, d) = (9, 9, 9);
        let n = w * h * d;
        let potential = vec![0.0; n];
        let mut fixed = vec![0u8; n];
        for z in 0..d {
            for x in 0..w {
                fixed[z * h * w + x] = 1;
                fixed[(z * h + (h - 1)) * w + x] = 1;
            }
        }
        fixed[(4 * h + 3) * w + 4] = 1;
        let sys = assemble_laplace_3d_system(w, h, d, &potential, &fixed);
        let mg = Multigrid3d::build([w, h, d], &fixed, &sys);
        let mut scratch = mg.new_scratch();

        let x: Vec<f64> = (0..n)
            .map(|i| {
                if fixed[i] == 0 {
                    ((i * 7 + 3) % 19) as f64 - 9.0
                } else {
                    0.0
                }
            })
            .collect();
        let y: Vec<f64> = (0..n)
            .map(|i| {
                if fixed[i] == 0 {
                    ((i * 11 + 5) % 23) as f64 - 11.0
                } else {
                    0.0
                }
            })
            .collect();
        let mut mx = vec![0.0; n];
        let mut my = vec![0.0; n];
        mg.v_cycle(&x, &mut mx, &mut scratch);
        mg.v_cycle(&y, &mut my, &mut scratch);

        let xy: f64 = mx.iter().zip(&y).map(|(a, b)| a * b).sum();
        let yx: f64 = x.iter().zip(&my).map(|(a, b)| a * b).sum();
        let xx: f64 = x.iter().zip(&mx).map(|(a, b)| a * b).sum();
        assert!(
            (xy - yx).abs() <= 1e-11 * (xy.abs() + yx.abs() + 1.0),
            "V-cycle not symmetric: {xy} vs {yx}"
        );
        assert!(xx > 0.0, "V-cycle not positive-definite: {xx}");
    }

    /// Verifies that `solve_laplace_3d_mgpcg` converges on a 17×17×17 grid
    /// with an internal conducting needle in far fewer iterations than SOR
    /// while preserving all fixed Dirichlet electrodes untouched.
    #[test]
    fn solve_laplace_3d_mgpcg_converges_fast_with_internal_electrode() {
        let (w, h, d) = (17, 17, 17);
        let n = w * h * d;
        let mut potential = vec![0.0; n];
        let mut fixed = vec![0u8; n];
        for z in 0..d {
            for x in 0..w {
                let bot = z * h * w + x;
                let top = (z * h + (h - 1)) * w + x;
                fixed[bot] = 1;
                potential[bot] = 1.0;
                fixed[top] = 1;
                potential[top] = 0.0;
            }
        }
        for y in 1..8 {
            let tip = ((d / 2) * h + y) * w + (w / 2);
            fixed[tip] = 1;
            potential[tip] = 1.0;
        }
        let res =
            solve_laplace_3d_mgpcg(w, h, d, &mut potential, &fixed, 1e-9, 50).expect("mgpcg solve");
        assert!(res.converged, "expected convergence, got {res:?}");
        assert!(
            res.iterations <= 20,
            "expected MGPCG <= 20 iterations, got {}",
            res.iterations
        );
        // Check electrodes were never mutated.
        for i in 0..n {
            if fixed[i] != 0 {
                assert!(potential[i] == 0.0 || potential[i] == 1.0);
            } else {
                assert!(potential[i] >= 0.0 && potential[i] <= 1.0);
            }
        }
    }
}
