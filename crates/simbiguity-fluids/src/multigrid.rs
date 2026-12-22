//! Geometric multigrid preconditioner (MGPCG) for the MAC-grid pressure solve.
//!
//! Conjugate gradient with MIC(0) needs an iteration count that grows with the
//! grid width `N`, so doubling a 3D grid from 32³ to 64³ costs far more than
//! 8× the work. Preconditioning CG with a symmetric geometric multigrid
//! V-cycle (McAdams, Sifakis & Teran 2010) removes low-frequency error on
//! coarse grids in `O(N³)` total work, keeping CG iterations nearly constant
//! as resolution grows.
//!
//! Each level stores the discrete Poisson stencil (`diag`, `plus`) over cells
//! classified as [`CellKind::Interior`] (active fluid), [`CellKind::Dirichlet`]
//! (air / free surface, `φ = 0`), or [`CellKind::Neumann`] (solid obstacle,
//! zero flux). Coarse cell types follow McAdams' rule: any Dirichlet child
//! makes the coarse cell Dirichlet, else any Interior child makes it Interior,
//! else Neumann.
//!
//! **Symmetry & positive-definiteness.** Conjugate gradient requires a
//! symmetric positive-definite preconditioner. Here:
//! - Prolongation `P` is separable trilinear interpolation with precomputed
//!   1D weights (`3/4`, `1/4`) clamped at walls, zeroed at open sides and
//!   wrapped on periodic axes, masked to Interior cells on both levels.
//! - Restriction `R = (4 / 2^d) Pᵀ` is the exact algebraic transpose of `P`
//!   scaled for the unscaled coarse Laplacian (`A_c = -h_c² ∇²` is 4× larger
//!   than `A_f` for the same smooth field).
//! - Smoothing uses 2-stage Chebyshev-weighted damped Jacobi (`F64x2`
//!   vectorised on interior rows) before and after the coarse correction, and
//!   fixed-count damped Jacobi on the coarsest grid. Because every eigenvalue
//!   of `D⁻¹ A` lies in `[0, 2]`, the resulting V-cycle operator is
//!   unconditionally symmetric positive-definite even on singular closed boxes
//!   and irregular obstacle or ghost-fluid domains.

use alloc::vec;
use alloc::vec::Vec;

use crate::grid::Grid;

mod coarsen;
mod smooth;
mod transfer;

use coarsen::{
    assemble_coarse_level, build_axis_interp, can_coarsen, coarsen_dims, coarsen_kinds,
    coarsen_kinds_into, update_coarse_level,
};
use smooth::{post_smooth, pre_smooth_and_residual, smooth, smooth_from_zero};
use transfer::{prolong, restrict};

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

/// McAdams et al. (2010) cell classification for multigrid coarsening.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CellKind {
    /// Active fluid cell solved for in the pressure system.
    Interior,
    /// Fixed zero-pressure cell (air above a free surface).
    Dirichlet,
    /// Zero-flux solid obstacle cell.
    Neumann,
}

/// Precomputed 1D trilinear interpolation weights mapping a fine index `i`
/// to up to two coarse indices `(c0, c1)`. Both [`prolong`] and [`restrict`]
/// read this same table, guaranteeing `R = scale · Pᵀ` on every grid.
#[derive(Debug, Clone, Copy, PartialEq)]
struct AxisInterp {
    c0: usize,
    w0: f64,
    c1: usize,
    w1: f64,
}

/// One level of the geometric multigrid hierarchy.
#[derive(Debug, Clone, PartialEq)]
struct MgLevel {
    dims: [usize; 3],
    periodic: [bool; 3],
    uniform_interior: bool,
    /// Per `(j, k)` row (`len = ny * nz`): `true` when every interior cell
    /// `i in 1..nx-1` on an interior 3D row (`0 < j < ny-1, 0 < k < nz-1`) has
    /// `diag == 6.0` and all 6 neighbor couplings equal to `-1.0`.
    row_uniform: Vec<bool>,
    /// `CellKind` per cell (`Interior`, `Dirichlet`, `Neumann`).
    kinds: Vec<CellKind>,
    /// Matrix diagonal `A_cc` (0 on non-Interior cells).
    diag: Vec<f64>,
    /// `1 / diag[c]` when `diag[c] > 0`, else `0.0`.
    inv_diag: Vec<f64>,
    /// Off-diagonal couplings `A_{c, c+a}` (`-1.0` or `0.0`).
    plus: [Vec<f64>; 3],
    /// 1D prolongation/restriction tables from the next coarser level to this
    /// level (empty on the coarsest level).
    interp: [Vec<AxisInterp>; 3],
    /// Restriction scaling factor `4 / 2^d` where `d` is the number of axes
    /// that coarsened between this level and the next coarser level.
    restrict_scale: f64,
}

/// Reusable per-level scratch buffers so CG iterations do zero heap
/// allocations inside the V-cycle.
#[derive(Debug, Clone, PartialEq)]
pub struct MultigridScratch {
    x: Vec<Vec<f64>>,
    tmp: Vec<Vec<f64>>,
    b: Vec<Vec<f64>>,
    res: Vec<Vec<f64>>,
    row_buf: Vec<f64>,
}

impl MultigridScratch {
    /// Allocates reusable scratch storage for levels.
    fn alloc(levels: &[MgLevel]) -> Self {
        let mut x = Vec::with_capacity(levels.len());
        let mut tmp = Vec::with_capacity(levels.len());
        let mut b = Vec::with_capacity(levels.len());
        let mut res = Vec::with_capacity(levels.len());
        let mut max_nx = 0usize;
        for (idx, level) in levels.iter().enumerate() {
            let n = level.diag.len();
            max_nx = max_nx.max(level.dims[0]);
            x.push(if idx == 0 { Vec::new() } else { vec![0.0; n] });
            b.push(if idx == 0 { Vec::new() } else { vec![0.0; n] });
            tmp.push(vec![0.0; n]);
            res.push(vec![0.0; n]);
        }
        MultigridScratch {
            x,
            tmp,
            b,
            res,
            row_buf: vec![0.0; max_nx],
        }
    }
}

/// A hierarchy of coarsened Poisson grids for MGPCG preconditioning.
#[derive(Debug)]
pub struct MultigridHierarchy {
    levels: Vec<MgLevel>,
    is_3d: bool,
    /// Reusable scratch space for V-cycles.
    pub scratch: core::cell::RefCell<MultigridScratch>,
}

impl Clone for MultigridHierarchy {
    fn clone(&self) -> Self {
        let levels = self.levels.clone();
        let scratch = core::cell::RefCell::new(MultigridScratch::alloc(&levels));
        Self {
            levels,
            is_3d: self.is_3d,
            scratch,
        }
    }
}

impl PartialEq for MultigridHierarchy {
    fn eq(&self, other: &Self) -> bool {
        self.levels == other.levels && self.is_3d == other.is_3d
    }
}

impl MultigridHierarchy {
    /// Builds the multigrid hierarchy from a fine [`Grid`] and its assembled
    /// Poisson diagonal, off-diagonals and optional liquid mask.
    pub fn build(
        grid: &Grid,
        diag: &[f64],
        plus: &[Vec<f64>; 3],
        liquid: Option<&[bool]>,
    ) -> MultigridHierarchy {
        let dims = grid.dims();
        let periodic = [grid.periodic(0), grid.periodic(1), grid.periodic(2)];
        let boundaries = *grid.boundaries();
        let cells = grid.cell_count();
        let is_3d = dims[2] > 1;

        let mut kinds = Vec::with_capacity(cells);
        for (c, &d) in diag.iter().enumerate() {
            let kind = if grid.solids()[c] {
                CellKind::Neumann
            } else if d > 0.0 {
                CellKind::Interior
            } else {
                CellKind::Dirichlet
            };
            kinds.push(kind);
        }

        let uniform_interior = !periodic[0]
            && !periodic[1]
            && !periodic[2]
            && liquid.is_none()
            && grid.solids().iter().all(|&s| !s);

        let inv_diag: Vec<f64> = diag
            .iter()
            .map(|&d| if d > 0.0 { 1.0 / d } else { 0.0 })
            .collect();

        let mut level0 = MgLevel {
            dims,
            periodic,
            uniform_interior,
            row_uniform: Vec::new(),
            kinds,
            diag: diag.to_vec(),
            inv_diag,
            plus: [plus[0].clone(), plus[1].clone(), plus[2].clone()],
            interp: [Vec::new(), Vec::new(), Vec::new()],
            restrict_scale: 1.0,
        };
        level0.refresh_row_uniform();
        let mut levels = Vec::new();
        levels.push(level0);

        loop {
            let fine_dims = levels[levels.len() - 1].dims;
            if !can_coarsen(fine_dims) {
                break;
            }
            let coarse_dims = coarsen_dims(fine_dims);
            let coarsened_axes = (0..3).filter(|&a| coarse_dims[a] < fine_dims[a]).count();
            let restrict_scale = 4.0 / (1usize << coarsened_axes) as f64;
            let interp = [
                build_axis_interp(fine_dims[0], coarse_dims[0], boundaries.x),
                build_axis_interp(fine_dims[1], coarse_dims[1], boundaries.y),
                build_axis_interp(fine_dims[2], coarse_dims[2], boundaries.z),
            ];
            let last = levels.len() - 1;
            levels[last].interp = interp;
            levels[last].restrict_scale = restrict_scale;

            let coarse_kinds = coarsen_kinds(&levels[last].kinds, fine_dims, coarse_dims);
            let coarse_level = assemble_coarse_level(
                coarse_dims,
                boundaries,
                periodic,
                coarse_kinds,
                levels[last].uniform_interior,
            );
            levels.push(coarse_level);
        }

        let scratch = core::cell::RefCell::new(MultigridScratch::alloc(&levels));
        MultigridHierarchy {
            levels,
            is_3d,
            scratch,
        }
    }

    /// Number of grid levels in the hierarchy (including the finest level).
    pub fn levels(&self) -> usize {
        self.levels.len()
    }

    /// Dimensions `[nx, ny, nz]` of level `level`.
    pub fn level_dims(&self, level: usize) -> Option<[usize; 3]> {
        self.levels.get(level).map(|l| l.dims)
    }

    /// Allocates reusable scratch storage for [`Self::v_cycle`].
    pub fn new_scratch(&self) -> MultigridScratch {
        MultigridScratch::alloc(&self.levels)
    }

    /// Rebuilds matrix coefficients and cell kinds across the hierarchy without allocating.
    pub fn rebuild(
        &mut self,
        grid: &Grid,
        diag: &[f64],
        plus: &[Vec<f64>; 3],
        liquid: Option<&[bool]>,
    ) {
        let boundaries = *grid.boundaries();
        let periodic = [grid.periodic(0), grid.periodic(1), grid.periodic(2)];

        let level0 = &mut self.levels[0];
        level0.kinds.clear();
        for (c, &d) in diag.iter().enumerate() {
            let kind = if grid.solids()[c] {
                CellKind::Neumann
            } else if d > 0.0 {
                CellKind::Interior
            } else {
                CellKind::Dirichlet
            };
            level0.kinds.push(kind);
        }
        level0.uniform_interior = !periodic[0]
            && !periodic[1]
            && !periodic[2]
            && liquid.is_none()
            && grid.solids().iter().all(|&s| !s);
        level0.diag.copy_from_slice(diag);
        for (inv, &d) in level0.inv_diag.iter_mut().zip(diag) {
            *inv = if d > 0.0 { 1.0 / d } else { 0.0 };
        }
        level0.plus[0].copy_from_slice(&plus[0]);
        level0.plus[1].copy_from_slice(&plus[1]);
        level0.plus[2].copy_from_slice(&plus[2]);
        level0.refresh_row_uniform();

        for l in 1..self.levels.len() {
            let fine_dims = self.levels[l - 1].dims;
            let coarse_dims = self.levels[l].dims;
            let parent_uniform = self.levels[l - 1].uniform_interior;

            let (fine_slice, coarse_slice) = self.levels.split_at_mut(l);
            coarsen_kinds_into(
                &fine_slice[l - 1].kinds,
                fine_dims,
                coarse_dims,
                &mut coarse_slice[0].kinds,
            );
            update_coarse_level(&mut coarse_slice[0], boundaries, parent_uniform);
        }
    }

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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::grid::{Boundaries, Boundary};
    use crate::poisson::{
        cell_divergence, project, project_with_sources, Preconditioner, PressureSystem,
    };
    use simbiguity_core::Rng;

    fn dot(a: &[f64], b: &[f64]) -> f64 {
        a.iter().zip(b).map(|(x, y)| x * y).sum()
    }

    fn build_room_velocity(g: &Grid, seed: u64) -> [Vec<f64>; 3] {
        let mut rng = Rng::new(seed);
        let [nx, ny, nz] = g.dims();
        let mut u = [
            (0..g.face_dims(0).iter().product::<usize>())
                .map(|_| rng.next_f64() * 0.2 - 0.1)
                .collect::<Vec<_>>(),
            (0..g.face_dims(1).iter().product::<usize>())
                .map(|f| {
                    let [i, j, k] = g.face_ijk(1, f);
                    let dx = i as f64 / nx as f64 - 0.5;
                    let dz = if nz > 1 {
                        k as f64 / nz as f64 - 0.5
                    } else {
                        0.0
                    };
                    let r2 = dx * dx + dz * dz;
                    let plume = if r2 < 0.05 && j > ny / 8 && j < (ny * 3) / 4 {
                        1.0 - r2 / 0.05
                    } else {
                        0.0
                    };
                    plume + (rng.next_f64() * 0.2 - 0.1)
                })
                .collect::<Vec<_>>(),
            (0..g.face_dims(2).iter().product::<usize>())
                .map(|_| rng.next_f64() * 0.2 - 0.1)
                .collect::<Vec<_>>(),
        ];
        for (a, field) in u.iter_mut().enumerate() {
            g.impose(a, field);
        }
        u
    }

    /// Prolongation and restriction must satisfy `<P x_c, r_f> = (1/scale) <x_c, R r_f>`
    /// to machine precision so the V-cycle is strictly symmetric for CG.
    #[test]
    fn restrict_is_exact_scaled_transpose_of_prolong() {
        let mut b = Boundaries::closed();
        b.y[1] = Boundary::Open;
        let mut g = Grid::new(8, 8, 8, 0.1, b).expect("valid");
        g.add_solid_box([0.2, 0.0, 0.2], [0.4, 0.4, 0.4]);
        let sys = PressureSystem::new_with(&g, Preconditioner::Multigrid);
        let mg = MultigridHierarchy::build(
            &g,
            &{
                let mut d = vec![0.0; g.cell_count()];
                let mut e = vec![0.0; g.cell_count()];
                for c in 0..g.cell_count() {
                    if !g.solids()[c] {
                        let mut x = vec![0.0; g.cell_count()];
                        x[c] = 1.0;
                        sys.apply_scalar(&x, &mut e);
                        d[c] = e[c];
                    }
                }
                d
            },
            &[
                vec![0.0; g.cell_count()],
                vec![0.0; g.cell_count()],
                vec![0.0; g.cell_count()],
            ],
            None,
        );
        assert_eq!(mg.levels(), 3);
        assert_eq!(mg.level_dims(0), Some([8, 8, 8]));
        assert_eq!(mg.level_dims(1), Some([4, 4, 4]));
        assert_eq!(mg.level_dims(99), None);
        let fine = &mg.levels[0];
        let coarse = &mg.levels[1];
        let mut rng = Rng::new(99);
        let xc: Vec<f64> = coarse
            .inv_diag
            .iter()
            .map(|&d| if d > 0.0 { rng.next_f64() - 0.5 } else { 0.0 })
            .collect();
        let rf: Vec<f64> = fine
            .inv_diag
            .iter()
            .map(|&d| if d > 0.0 { rng.next_f64() - 0.5 } else { 0.0 })
            .collect();
        let mut px = vec![0.0; fine.diag.len()];
        let mut r_rf = vec![0.0; coarse.diag.len()];
        let mut row_buf = vec![0.0; fine.dims[0]];
        prolong(fine, coarse, &xc, &mut px, &mut row_buf);
        restrict(fine, coarse, &rf, &mut r_rf, &mut row_buf);
        let lhs = dot(&px, &rf);
        let rhs = dot(&xc, &r_rf) / fine.restrict_scale;
        assert!(
            (lhs - rhs).abs() < 1e-12,
            "transpose mismatch: lhs={lhs}, rhs={rhs}"
        );

        let mut scratch = mg.new_scratch();
        let mut out = vec![0.0; fine.diag.len()];
        mg.v_cycle(&rf, &mut out, &mut scratch);
        assert!(dot(&rf, &out) > 0.0);
    }

    /// The V-cycle preconditioner must be symmetric (`<M⁻¹x, y> == <x, M⁻¹y>`)
    /// and strictly positive-definite (`<M⁻¹x, x> > 0`) across closed boxes,
    /// obstacle boxes, periodic boxes, and free-surface liquid domains.
    #[test]
    fn v_cycle_is_symmetric_positive_definite_across_domains() {
        let g_closed = Grid::new(8, 8, 8, 0.1, Boundaries::closed()).expect("closed");
        let mut b_open = Boundaries::closed();
        b_open.y[1] = Boundary::Open;
        let mut g_obs = Grid::new(8, 8, 8, 0.1, b_open).expect("obs");
        g_obs.add_solid_box([0.2, 0.0, 0.2], [0.5, 0.5, 0.5]);
        let mut b_per = Boundaries::closed();
        b_per.x = [Boundary::Periodic; 2];
        let g_per = Grid::new(8, 8, 4, 0.1, b_per).expect("periodic");
        let g_2d = Grid::new(16, 12, 1, 0.1, b_open).expect("2d");

        let systems = [
            PressureSystem::new_with(&g_closed, Preconditioner::Multigrid),
            PressureSystem::new_with(&g_obs, Preconditioner::Multigrid),
            PressureSystem::new_with(&g_per, Preconditioner::Multigrid),
            PressureSystem::new_with(&g_2d, Preconditioner::Multigrid),
        ];
        let mut rng = Rng::new(1234);
        for (idx, sys) in systems.iter().enumerate() {
            let n = match idx {
                0 => g_closed.cell_count(),
                1 => g_obs.cell_count(),
                2 => g_per.cell_count(),
                _ => g_2d.cell_count(),
            };
            let x: Vec<f64> = (0..n).map(|_| rng.next_f64() - 0.5).collect();
            let y: Vec<f64> = (0..n).map(|_| rng.next_f64() - 0.5).collect();
            let mut mx = vec![0.0; n];
            let mut my = vec![0.0; n];
            sys.precondition(&x, &mut mx);
            sys.precondition(&y, &mut my);
            let xy = dot(&mx, &y);
            let yx = dot(&x, &my);
            let xx = dot(&x, &mx);
            assert!(
                (xy - yx).abs() <= 1e-11 * (xy.abs() + yx.abs() + 1.0),
                "case {idx} not symmetric: {xy} vs {yx}"
            );
            assert!(xx > 0.0, "case {idx} not positive-definite: {xx}");
        }
    }

    /// Plan acceptance (required): MGPCG matches MIC(0) pressure to within
    /// 1e-6 max relative difference on a 32³ room with solid obstacles.
    #[test]
    fn mgpcg_matches_mic0_pressure() {
        let mut b = Boundaries::closed();
        b.y[1] = Boundary::Open;
        let mut g = Grid::new(32, 32, 32, 1.0 / 32.0, b).expect("32^3");
        g.add_solid_box([0.25, 0.0, 0.25], [0.45, 0.45, 0.45]);
        g.add_solid_box([0.60, 0.20, 0.55], [0.80, 0.65, 0.80]);

        let u_init = build_room_velocity(&g, 0x3232_0001);
        let mut u_mic = u_init.clone();
        let mut u_mg = u_init;
        let mut phi_mic = vec![0.0; g.cell_count()];
        let mut phi_mg = vec![0.0; g.cell_count()];

        let sys_mic = PressureSystem::new_with(&g, Preconditioner::Mic0);
        let sys_mg = PressureSystem::new_with(&g, Preconditioner::Multigrid);
        let stats_mic = project(&g, &sys_mic, &mut u_mic, &mut phi_mic, 1e-10, 400);
        let stats_mg = project(&g, &sys_mg, &mut u_mg, &mut phi_mg, 1e-10, 400);
        assert!(stats_mic.converged, "mic0 failed: {stats_mic:?}");
        assert!(stats_mg.converged, "mgpcg failed: {stats_mg:?}");

        let max_phi = phi_mic.iter().map(|v| v.abs()).fold(0.0f64, f64::max);
        let max_diff = phi_mic
            .iter()
            .zip(&phi_mg)
            .map(|(a, b)| (a - b).abs())
            .fold(0.0f64, f64::max);
        let rel = max_diff / max_phi.max(1e-12);
        assert!(
            rel <= 1e-6,
            "MGPCG vs MIC(0) relative pressure diff {rel} > 1e-6 (iters mic={}, mg={})",
            stats_mic.iterations,
            stats_mg.iterations
        );
    }

    /// Plan acceptance (target): MGPCG converges on a 64³ grid in <= 30
    /// iterations to relative residual 1e-6.
    #[test]
    fn mgpcg_64_iterations() {
        let mut b = Boundaries::closed();
        b.y[1] = Boundary::Open;
        let g = Grid::new(64, 64, 64, 1.0 / 64.0, b).expect("64^3");
        let mut u = build_room_velocity(&g, 0x6464_0002);
        let mut phi = vec![0.0; g.cell_count()];
        let sys = PressureSystem::new_with(&g, Preconditioner::Multigrid);
        let max_div0 = (0..g.cell_count())
            .map(|c| cell_divergence(&g, &u, c).abs())
            .fold(0.0f64, f64::max);
        let tol = 1e-6 * max_div0;
        let stats = project_with_sources(&g, &sys, &mut u, &mut phi, &[], tol, 100);
        assert!(stats.converged, "64^3 failed: {stats:?}");
        assert!(
            stats.iterations <= 30,
            "64^3 MGPCG took {} iterations (> 30)",
            stats.iterations
        );
    }

    /// Plan acceptance (required): MGPCG iteration count stays nearly constant
    /// as resolution quadruples from 32³ to 128³ (ratio <= 1.5x at tol 1e-6).
    #[test]
    fn mgpcg_iterations_nearly_constant() {
        let solve_at = |n: usize| -> u32 {
            let mut b = Boundaries::closed();
            b.y[1] = Boundary::Open;
            let g = Grid::new(n, n, n, 1.0 / n as f64, b).expect("grid");
            let mut u = build_room_velocity(&g, 0x128_0003);
            let mut phi = vec![0.0; g.cell_count()];
            let sys = PressureSystem::new_with(&g, Preconditioner::Multigrid);
            let max_div0 = (0..g.cell_count())
                .map(|c| cell_divergence(&g, &u, c).abs())
                .fold(0.0f64, f64::max);
            let stats = project(&g, &sys, &mut u, &mut phi, 1e-6 * max_div0, 100);
            assert!(stats.converged, "{n}^3 did not converge: {stats:?}");
            stats.iterations
        };
        let it_32 = solve_at(32);
        let it_128 = solve_at(128);
        let ratio = it_128 as f64 / it_32.max(1) as f64;
        assert!(
            ratio <= 1.5,
            "MGPCG iteration ratio 128^3 / 32^3 = {it_128}/{it_32} = {ratio:.2} > 1.5"
        );
    }
}
