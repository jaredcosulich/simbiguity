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
use simbiguity_math::F64x2;

use crate::grid::{Boundaries, Boundary, Grid};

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
#[derive(Debug, Clone)]
pub struct MultigridScratch {
    x: Vec<Vec<f64>>,
    tmp: Vec<Vec<f64>>,
    b: Vec<Vec<f64>>,
    res: Vec<Vec<f64>>,
    row_buf: Vec<f64>,
}

/// A hierarchy of coarsened Poisson grids for MGPCG preconditioning.
#[derive(Debug, Clone, PartialEq)]
pub struct MultigridHierarchy {
    levels: Vec<MgLevel>,
    is_3d: bool,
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

        let mut levels = Vec::new();
        levels.push(MgLevel {
            dims,
            periodic,
            uniform_interior,
            kinds,
            diag: diag.to_vec(),
            inv_diag,
            plus: [plus[0].clone(), plus[1].clone(), plus[2].clone()],
            interp: [Vec::new(), Vec::new(), Vec::new()],
            restrict_scale: 1.0,
        });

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

        MultigridHierarchy { levels, is_3d }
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
        let mut x = Vec::with_capacity(self.levels.len());
        let mut tmp = Vec::with_capacity(self.levels.len());
        let mut b = Vec::with_capacity(self.levels.len());
        let mut res = Vec::with_capacity(self.levels.len());
        let mut max_nx = 0usize;
        for (idx, level) in self.levels.iter().enumerate() {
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

/// Runs the 2-stage Chebyshev pre-smoother from zero and computes `res = b - A out`.
fn pre_smooth_and_residual(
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
fn post_smooth(level: &MgLevel, b: &[f64], out: &mut [f64], tmp: &mut [f64], weights: [f64; 2]) {
    smooth(level, out, b, tmp, weights[1]);
    smooth(level, tmp, b, out, weights[0]);
}

/// Whether `dims` can be coarsened another level while keeping every active
/// axis at least 2 cells wide.
fn can_coarsen(dims: [usize; 3]) -> bool {
    let active_min = dims.iter().copied().filter(|&n| n > 1).min().unwrap_or(1);
    let cells = dims[0] * dims[1] * dims[2];
    active_min > 2 && cells > 16
}

/// Halves each active axis with ceiling rounding (`(n + 1) / 2`); a flat
/// axis (`n == 1`) stays `1`.
fn coarsen_dims(dims: [usize; 3]) -> [usize; 3] {
    [
        if dims[0] > 1 { dims[0].div_ceil(2) } else { 1 },
        if dims[1] > 1 { dims[1].div_ceil(2) } else { 1 },
        if dims[2] > 1 { dims[2].div_ceil(2) } else { 1 },
    ]
}

/// Precomputes 1D trilinear weights `(c0, w0, c1, w1)` for each fine cell
/// along an axis of length `nf` coarsened to `nc`.
fn build_axis_interp(nf: usize, nc: usize, bounds: [Boundary; 2]) -> Vec<AxisInterp> {
    if nf == 1 || nc == 1 {
        return vec![
            AxisInterp {
                c0: 0,
                w0: 1.0,
                c1: 0,
                w1: 0.0,
            };
            nf
        ];
    }
    let periodic = bounds[0] == Boundary::Periodic;
    let mut out = Vec::with_capacity(nf);
    for i in 0..nf {
        let parent = (i / 2).min(nc - 1);
        let even = i % 2 == 0;
        let (c1, w0, w1) = if even {
            if parent > 0 {
                (parent - 1, 0.75, 0.25)
            } else if periodic {
                (nc - 1, 0.75, 0.25)
            } else if bounds[0] == Boundary::Open {
                (0, 0.75, 0.0)
            } else {
                (0, 1.0, 0.0)
            }
        } else if parent + 1 < nc {
            (parent + 1, 0.75, 0.25)
        } else if periodic {
            (0, 0.75, 0.25)
        } else if bounds[1] == Boundary::Open {
            (parent, 0.75, 0.0)
        } else {
            (parent, 1.0, 0.0)
        };
        out.push(AxisInterp {
            c0: parent,
            w0,
            c1,
            w1,
        });
    }
    out
}

/// Classifies each coarse cell from its up to 2×2×2 fine children using
/// McAdams' priority rule: `Dirichlet` > `Interior` > `Neumann`.
fn coarsen_kinds(
    fine: &[CellKind],
    fine_dims: [usize; 3],
    coarse_dims: [usize; 3],
) -> Vec<CellKind> {
    let [fnx, fny, fnz] = fine_dims;
    let [cnx, cny, cnz] = coarse_dims;
    let mut out = vec![CellKind::Neumann; cnx * cny * cnz];
    for ck in 0..cnz {
        let fk_lo = if fnz > 1 { ck * 2 } else { 0 };
        let fk_hi = if fnz > 1 { (fk_lo + 2).min(fnz) } else { 1 };
        for cj in 0..cny {
            let fj_lo = if fny > 1 { cj * 2 } else { 0 };
            let fj_hi = if fny > 1 { (fj_lo + 2).min(fny) } else { 1 };
            for ci in 0..cnx {
                let fi_lo = if fnx > 1 { ci * 2 } else { 0 };
                let fi_hi = if fnx > 1 { (fi_lo + 2).min(fnx) } else { 1 };
                let mut has_dirichlet = false;
                let mut has_interior = false;
                for fk in fk_lo..fk_hi {
                    for fj in fj_lo..fj_hi {
                        let base = fnx * (fj + fny * fk);
                        for fi in fi_lo..fi_hi {
                            match fine[base + fi] {
                                CellKind::Dirichlet => has_dirichlet = true,
                                CellKind::Interior => has_interior = true,
                                CellKind::Neumann => {}
                            }
                        }
                    }
                }
                let c = ci + cnx * (cj + cny * ck);
                out[c] = if has_dirichlet {
                    CellKind::Dirichlet
                } else if has_interior {
                    CellKind::Interior
                } else {
                    CellKind::Neumann
                };
            }
        }
    }
    out
}

/// Assembles the coarse-level Poisson stencil (`diag`, `inv_diag`, `plus`)
/// from the coarse [`CellKind`] flags and box [`Boundaries`].
fn assemble_coarse_level(
    dims: [usize; 3],
    boundaries: Boundaries,
    periodic: [bool; 3],
    kinds: Vec<CellKind>,
    parent_uniform: bool,
) -> MgLevel {
    let [nx, ny, nz] = dims;
    let cells = nx * ny * nz;
    let mut diag = vec![0.0; cells];
    let mut plus = [vec![0.0; cells], vec![0.0; cells], vec![0.0; cells]];
    let active = [nx > 1, ny > 1, nz > 1];

    for k in 0..nz {
        for j in 0..ny {
            for i in 0..nx {
                let c = i + nx * (j + ny * k);
                if kinds[c] != CellKind::Interior {
                    continue;
                }
                let ijk = [i, j, k];
                for a in 0..3 {
                    if !active[a] {
                        continue;
                    }
                    let [lo_b, hi_b] = boundaries.axis(a);
                    for side in 0..2 {
                        let at_edge =
                            (side == 0 && ijk[a] == 0) || (side == 1 && ijk[a] == dims[a] - 1);
                        if at_edge && !periodic[a] {
                            let b = if side == 0 { lo_b } else { hi_b };
                            if b == Boundary::Open {
                                diag[c] += 1.0;
                            }
                            continue;
                        }
                        let mut nb = ijk;
                        nb[a] = if side == 1 {
                            (ijk[a] + 1) % dims[a]
                        } else {
                            (ijk[a] + dims[a] - 1) % dims[a]
                        };
                        let m = nb[0] + nx * (nb[1] + ny * nb[2]);
                        match kinds[m] {
                            CellKind::Interior => {
                                diag[c] += 1.0;
                                if side == 1 {
                                    plus[a][c] = -1.0;
                                }
                            }
                            CellKind::Dirichlet => {
                                diag[c] += 1.0;
                            }
                            CellKind::Neumann => {}
                        }
                    }
                }
            }
        }
    }

    let inv_diag: Vec<f64> = diag
        .iter()
        .map(|&d| if d > 0.0 { 1.0 / d } else { 0.0 })
        .collect();
    let uniform_interior = parent_uniform && kinds.iter().all(|&k| k == CellKind::Interior);

    MgLevel {
        dims,
        periodic,
        uniform_interior,
        kinds,
        diag,
        inv_diag,
        plus,
        interp: [Vec::new(), Vec::new(), Vec::new()],
        restrict_scale: 1.0,
    }
}

/// Evaluates `A x` for a single non-periodic cell.
#[inline(always)]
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
    let [nx, ny, nz] = level.dims;
    let has_z = nz > 1;
    if level.periodic[0] || level.periodic[1] || level.periodic[2] {
        apply_level_periodic(level, x, out);
    } else if level.uniform_interior && has_z && nx >= 4 && ny >= 3 && nz >= 3 {
        apply_level_uniform_3d(level, x, out);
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

/// Fast 7-point `F64x2` Laplacian apply on uniform all-fluid 3D levels.
fn apply_level_uniform_3d(level: &MgLevel, x: &[f64], out: &mut [f64]) {
    let [nx, ny, nz] = level.dims;
    let s1 = nx;
    let s2 = nx * ny;
    let six = F64x2::splat(6.0);
    for k in 0..nz {
        for j in 0..ny {
            let row = nx * (j + ny * k);
            if k == 0 || k + 1 == nz || j == 0 || j + 1 == ny {
                for i in 0..nx {
                    out[row + i] = ax_cell_non_periodic(level, x, row + i, s1, s2, true);
                }
                continue;
            }
            out[row] = ax_cell_non_periodic(level, x, row, s1, s2, true);
            let x_cur = &x[row..row + nx];
            let x_lo_y = &x[row - s1..row - s1 + nx];
            let x_hi_y = &x[row + s1..row + s1 + nx];
            let x_lo_z = &x[row - s2..row - s2 + nx];
            let x_hi_z = &x[row + s2..row + s2 + nx];
            let out_row = &mut out[row..row + nx];
            let mut i = 1;
            while i + 2 < nx {
                let ax = six * F64x2::from_array([x_cur[i], x_cur[i + 1]])
                    - F64x2::from_array([x_cur[i - 1], x_cur[i]])
                    - F64x2::from_array([x_cur[i + 1], x_cur[i + 2]])
                    - F64x2::from_array([x_lo_y[i], x_lo_y[i + 1]])
                    - F64x2::from_array([x_hi_y[i], x_hi_y[i + 1]])
                    - F64x2::from_array([x_lo_z[i], x_lo_z[i + 1]])
                    - F64x2::from_array([x_hi_z[i], x_hi_z[i + 1]]);
                let [a0, a1] = ax.to_array();
                out_row[i] = a0;
                out_row[i + 1] = a1;
                i += 2;
            }
            while i < nx {
                out[row + i] = ax_cell_non_periodic(level, x, row + i, s1, s2, true);
                i += 1;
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
fn smooth_from_zero(level: &MgLevel, b: &[f64], out: &mut [f64], omega: f64) {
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
fn smooth(level: &MgLevel, x: &[f64], b: &[f64], out: &mut [f64], omega: f64) {
    let [nx, ny, nz] = level.dims;
    let has_z = nz > 1;
    if !level.periodic[0]
        && !level.periodic[1]
        && !level.periodic[2]
        && level.uniform_interior
        && has_z
        && nx >= 4
        && ny >= 3
        && nz >= 3
    {
        smooth_uniform_3d(level, x, b, out, omega);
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

/// Fast fused `F64x2` damped Jacobi on uniform all-fluid 3D interiors:
/// `out = (1 - ω) x + (ω / 6) (b + x_{i±1} + x_{j±1} + x_{k±1})`.
#[inline(never)]
fn smooth_uniform_3d(level: &MgLevel, x: &[f64], b: &[f64], out: &mut [f64], omega: f64) {
    let [nx, ny, nz] = level.dims;
    let s1 = nx;
    let s2 = nx * ny;
    let keep = F64x2::splat(1.0 - omega);
    let step = F64x2::splat(omega / 6.0);
    for k in 0..nz {
        for j in 0..ny {
            let row = nx * (j + ny * k);
            if k == 0 || k + 1 == nz || j == 0 || j + 1 == ny {
                for i in 0..nx {
                    let c = row + i;
                    let ax = ax_cell_non_periodic(level, x, c, s1, s2, true);
                    out[c] = x[c] + omega * level.inv_diag[c] * (b[c] - ax);
                }
                continue;
            }
            let ax0 = ax_cell_non_periodic(level, x, row, s1, s2, true);
            out[row] = x[row] + omega * level.inv_diag[row] * (b[row] - ax0);
            let x_cur = &x[row..row + nx];
            let b_cur = &b[row..row + nx];
            let x_lo_y = &x[row - s1..row - s1 + nx];
            let x_hi_y = &x[row + s1..row + s1 + nx];
            let x_lo_z = &x[row - s2..row - s2 + nx];
            let x_hi_z = &x[row + s2..row + s2 + nx];
            let out_row = &mut out[row..row + nx];
            let mut i = 1;
            while i + 2 < nx {
                let xc = F64x2::from_array([x_cur[i], x_cur[i + 1]]);
                let sum = F64x2::from_array([b_cur[i], b_cur[i + 1]])
                    + F64x2::from_array([x_cur[i - 1], x_cur[i]])
                    + F64x2::from_array([x_cur[i + 1], x_cur[i + 2]])
                    + F64x2::from_array([x_lo_y[i], x_lo_y[i + 1]])
                    + F64x2::from_array([x_hi_y[i], x_hi_y[i + 1]])
                    + F64x2::from_array([x_lo_z[i], x_lo_z[i + 1]])
                    + F64x2::from_array([x_hi_z[i], x_hi_z[i + 1]]);
                let next = keep * xc + step * sum;
                let [o0, o1] = next.to_array();
                out_row[i] = o0;
                out_row[i + 1] = o1;
                i += 2;
            }
            while i < nx {
                let c = row + i;
                let ax = ax_cell_non_periodic(level, x, c, s1, s2, true);
                out[c] = x[c] + omega * level.inv_diag[c] * (b[c] - ax);
                i += 1;
            }
        }
    }
}

/// Computes the residual `res = b - A x` (0 on non-Interior cells).
#[inline(never)]
fn residual(level: &MgLevel, x: &[f64], b: &[f64], res: &mut [f64]) {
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

/// Full-weighting restriction `coarse_b = scale · Pᵀ · fine_res`, computed
/// separably row-by-row so it is the exact transpose of [`prolong`].
#[inline(never)]
fn restrict(
    fine: &MgLevel,
    coarse: &MgLevel,
    fine_res: &[f64],
    coarse_b: &mut [f64],
    row_buf: &mut [f64],
) {
    coarse_b.fill(0.0);
    let [fnx, fny, fnz] = fine.dims;
    let [cnx, cny, _cnz] = coarse.dims;
    let ix = &fine.interp[0];
    let iy = &fine.interp[1];
    let iz = &fine.interp[2];
    let scale = fine.restrict_scale;
    let rx = &mut row_buf[..cnx];

    for (fk, &zk) in iz.iter().enumerate().take(fnz) {
        for (fj, &yj) in iy.iter().enumerate().take(fny) {
            rx.fill(0.0);
            let f_row = &fine_res[fnx * (fj + fny * fk)..fnx * (fj + fny * fk) + fnx];
            for (&v, &xi) in f_row.iter().zip(ix.iter()) {
                if v != 0.0 {
                    rx[xi.c0] += xi.w0 * v;
                    if xi.w1 != 0.0 {
                        rx[xi.c1] += xi.w1 * v;
                    }
                }
            }
            let z_pairs = [(zk.c0, zk.w0), (zk.c1, zk.w1)];
            let y_pairs = [(yj.c0, yj.w0), (yj.c1, yj.w1)];
            for &(ck, wz) in &z_pairs {
                if wz == 0.0 {
                    continue;
                }
                for &(cj, wy) in &y_pairs {
                    if wy == 0.0 {
                        continue;
                    }
                    let w = scale * wy * wz;
                    let c_row = cnx * (cj + cny * ck);
                    axpy_row(&mut coarse_b[c_row..c_row + cnx], rx, w);
                }
            }
        }
    }

    for (cb, &inv_d) in coarse_b.iter_mut().zip(&coarse.inv_diag) {
        if inv_d == 0.0 {
            *cb = 0.0;
        }
    }
}

/// Trilinear prolongation `fine_x += P · coarse_x`, computed separably
/// row-by-row using the same 1D tables as [`restrict`].
#[inline(never)]
fn prolong(
    fine: &MgLevel,
    coarse: &MgLevel,
    coarse_x: &[f64],
    fine_x: &mut [f64],
    row_buf: &mut [f64],
) {
    let [fnx, fny, fnz] = fine.dims;
    let [cnx, cny, _cnz] = coarse.dims;
    let ix = &fine.interp[0];
    let iy = &fine.interp[1];
    let iz = &fine.interp[2];
    let uniform = fine.uniform_interior;
    let cx = &mut row_buf[..cnx];

    for (fk, &zk) in iz.iter().enumerate().take(fnz) {
        for (fj, &yj) in iy.iter().enumerate().take(fny) {
            let r00 = cnx * (yj.c0 + cny * zk.c0);
            let w00 = yj.w0 * zk.w0;
            scale_row(cx, &coarse_x[r00..r00 + cnx], w00);
            if yj.w1 != 0.0 {
                let r10 = cnx * (yj.c1 + cny * zk.c0);
                axpy_row(cx, &coarse_x[r10..r10 + cnx], yj.w1 * zk.w0);
            }
            if zk.w1 != 0.0 {
                let r01 = cnx * (yj.c0 + cny * zk.c1);
                axpy_row(cx, &coarse_x[r01..r01 + cnx], yj.w0 * zk.w1);
                if yj.w1 != 0.0 {
                    let r11 = cnx * (yj.c1 + cny * zk.c1);
                    axpy_row(cx, &coarse_x[r11..r11 + cnx], yj.w1 * zk.w1);
                }
            }

            let f_off = fnx * (fj + fny * fk);
            let f_row = &mut fine_x[f_off..f_off + fnx];
            if uniform {
                for (fv, &xi) in f_row.iter_mut().zip(ix.iter()) {
                    let val =
                        xi.w0 * cx[xi.c0] + if xi.w1 != 0.0 { xi.w1 * cx[xi.c1] } else { 0.0 };
                    *fv += val;
                }
            } else {
                let inv_row = &fine.inv_diag[f_off..f_off + fnx];
                for ((fv, &inv_d), &xi) in f_row.iter_mut().zip(inv_row.iter()).zip(ix.iter()) {
                    if inv_d != 0.0 {
                        let val =
                            xi.w0 * cx[xi.c0] + if xi.w1 != 0.0 { xi.w1 * cx[xi.c1] } else { 0.0 };
                        *fv += val;
                    }
                }
            }
        }
    }
}

/// `dst[i] = w * src[i]`, vectorised with [`F64x2`].
fn scale_row(dst: &mut [f64], src: &[f64], w: f64) {
    let n = dst.len();
    let wv = F64x2::splat(w);
    let mut i = 0;
    while i + 2 <= n {
        (wv * F64x2::load(&src[i..])).store(&mut dst[i..i + 2]);
        i += 2;
    }
    while i < n {
        dst[i] = w * src[i];
        i += 1;
    }
}

/// `dst[i] += w * src[i]`, vectorised with [`F64x2`].
fn axpy_row(dst: &mut [f64], src: &[f64], w: f64) {
    let n = dst.len();
    let wv = F64x2::splat(w);
    let mut i = 0;
    while i + 2 <= n {
        let next = F64x2::load(&dst[i..]) + wv * F64x2::load(&src[i..]);
        next.store(&mut dst[i..i + 2]);
        i += 2;
    }
    while i < n {
        dst[i] += w * src[i];
        i += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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

    /// `can_coarsen` stops once any active axis hits 2 or total cells drop to
    /// 16, and `coarsen_dims` halves active axes with ceiling rounding while
    /// keeping a flat z axis at 1.
    #[test]
    fn coarsen_dims_and_can_coarsen_handle_2d_3d_and_odd_sizes() {
        assert!(can_coarsen([16, 16, 16]));
        assert!(can_coarsen([16, 16, 1]));
        assert!(!can_coarsen([2, 16, 16]));
        assert!(!can_coarsen([4, 4, 1]));
        assert_eq!(coarsen_dims([15, 16, 1]), [8, 8, 1]);
        assert_eq!(coarsen_dims([9, 7, 5]), [5, 4, 3]);
    }

    /// 1D interpolation weights clamp at walls (w0=1, w1=0), zero the ghost
    /// neighbor at open boundaries (w0=0.75, w1=0), wrap on periodic axes,
    /// and collapse to identity on flat axes.
    #[test]
    fn build_axis_interp_respects_wall_open_periodic_and_flat() {
        let wall = build_axis_interp(4, 2, [Boundary::Wall, Boundary::Wall]);
        assert_eq!((wall[0].c0, wall[0].w0, wall[0].w1), (0, 1.0, 0.0));
        assert_eq!(
            (wall[1].c0, wall[1].c1, wall[1].w0, wall[1].w1),
            (0, 1, 0.75, 0.25)
        );
        assert_eq!((wall[3].c0, wall[3].w0, wall[3].w1), (1, 1.0, 0.0));

        let open = build_axis_interp(4, 2, [Boundary::Open, Boundary::Open]);
        assert_eq!((open[0].w0, open[0].w1), (0.75, 0.0));
        assert_eq!((open[3].w0, open[3].w1), (0.75, 0.0));

        let per = build_axis_interp(4, 2, [Boundary::Periodic, Boundary::Periodic]);
        assert_eq!((per[0].c0, per[0].c1, per[0].w1), (0, 1, 0.25));
        assert_eq!((per[3].c0, per[3].c1, per[3].w1), (1, 0, 0.25));

        let flat = build_axis_interp(1, 1, [Boundary::Wall, Boundary::Wall]);
        assert_eq!(flat.len(), 1);
        assert_eq!((flat[0].w0, flat[0].w1), (1.0, 0.0));
    }

    /// McAdams coarsening gives Dirichlet priority over Interior, and Interior
    /// priority over Neumann, so coarse cells never trap pressure behind solids.
    #[test]
    fn coarsen_kinds_follows_mcadams_priority() {
        let fine = vec![
            CellKind::Neumann,
            CellKind::Neumann,
            CellKind::Neumann,
            CellKind::Interior,
            CellKind::Interior,
            CellKind::Dirichlet,
            CellKind::Neumann,
            CellKind::Neumann,
        ];
        // 4 x 2 x 1 -> 2 x 1 x 1
        // coarse 0 children: (0,0)=N, (1,0)=N, (0,1)=I, (1,1)=D -> Dirichlet
        // coarse 1 children: (2,0)=N, (3,0)=I, (2,1)=N, (3,1)=N -> Interior
        let coarse = coarsen_kinds(&fine, [4, 2, 1], [2, 1, 1]);
        assert_eq!(coarse, vec![CellKind::Dirichlet, CellKind::Interior]);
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
