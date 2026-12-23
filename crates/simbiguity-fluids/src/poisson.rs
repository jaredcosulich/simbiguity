//! The pressure solve: the step that makes a fluid incompressible.
//!
//! After advection and forces, the velocity field generally squeezes fluid
//! into some cells and pulls it out of others: its **divergence**
//! `∇·u` (net outflow per unit volume) is not zero. Air at room speeds
//! barely compresses, so the solver finds the pressure that pushes the flow
//! back to divergence-free. Writing `φ = p·dt/ρ`, the corrected velocity is
//! `u − ∇φ`, and asking its divergence to vanish gives the **Poisson
//! equation**
//!
//! ```text
//! ∇²φ = ∇·u
//! ```
//!
//! On the MAC grid this is one equation per fluid cell: for cell `c`,
//! `Σ (φ_c − φ_n) = −h²·(∇·u)_c` over its neighbours `n` across *free*
//! faces. A face held fixed (a wall) contributes nothing (no pressure can
//! push fluid through a wall); an open side contributes a neighbour held at
//! `φ = 0` (still air at ambient pressure).
//!
//! The matrix of that system is sparse (at most seven entries per row),
//! symmetric and positive (semi-)definite, the ideal case for the
//! **conjugate gradient** method. Plain CG needs a number of iterations that
//! grows with the grid's width, so it is **preconditioned** with the
//! modified incomplete Cholesky factorisation MIC(0) (Bridson, *Fluid
//! Simulation for Computer Graphics*, ch. 5), which cuts the iteration count
//! several-fold for the cost of two sweeps through the grid.
//!
//! Why not a direct sparse LU (`simbiguity_math::SparseLu`)? A 3D Laplacian
//! factorises with heavy fill-in: the factors of a 32³ grid hold hundreds of
//! times more entries than the matrix, and the factorisation must be redone
//! whenever an obstacle moves. CG needs only the matrix-vector product, and
//! it can start from last step's pressure, which is usually already close.

use alloc::vec;
use alloc::vec::Vec;
use core::cell::RefCell;

use crate::grid::{Face, Grid};
use crate::multigrid::MultigridHierarchy;

mod apply;
pub mod cg;
mod mic0;
mod project;
mod project_ops;

pub use cg::{conjugate_gradient, conjugate_gradient_with_scratch, CgScratch, SolveStats};
pub use project::{
    cell_divergence, project, project_on, project_with_preconditioner,
    project_with_preconditioner_on, project_with_sources, project_with_sources_scalar,
};

/// Which preconditioner conjugate gradient uses for the pressure solve.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Preconditioner {
    /// Modified incomplete Cholesky MIC(0) (Bridson): compact and fast on
    /// small grids, with iteration count growing with grid width.
    Mic0,
    /// Geometric multigrid V-cycle (MGPCG, McAdams et al. 2010): keeps
    /// conjugate-gradient iterations nearly constant as resolution grows.
    #[default]
    Multigrid,
}

/// "No neighbour" in the precomputed index tables.
const NONE: u32 = u32::MAX;

/// The pressure (Poisson) system for one grid, assembled once per change of
/// solids and reused every step.
#[derive(Debug)]
pub struct PressureSystem {
    /// `A_cc`: the number of free faces around each fluid cell (0 for a
    /// solid cell, which is left out of the solve).
    diag: Vec<f64>,
    /// `A_{c, c+a}` for each axis: −1 when the face to the `+a` neighbour
    /// is free and that neighbour is a fluid cell, else 0. The neighbour
    /// wraps around on a periodic axis.
    plus: [Vec<f64>; 3],
    /// Per axis and cell: the index of the coupled `+a` neighbour
    /// (wrapping on a periodic axis), or [`NONE`] when `plus` is 0.
    up: [Vec<u32>; 3],
    /// Per axis and cell: the `−a` neighbour without wrapping, or [`NONE`]
    /// at the low edge (the preconditioner sweeps in index order, so it
    /// only sees these).
    below: [Vec<u32>; 3],
    /// Per axis and cell: the `+a` neighbour without wrapping, or [`NONE`].
    above: [Vec<u32>; 3],
    /// The MIC(0) preconditioner's diagonal (`1/√e` per cell).
    precon: Vec<f64>,
    /// Precomputed `plus[a][c] * precon[c]` for each axis and cell: exact same
    /// product `precondition` otherwise recomputes every CG iteration.
    l_coeff: [Vec<f64>; 3],
    /// `true` when no side is open, so pressure is only defined up to a
    /// constant and the right-hand side must sum to zero.
    singular: bool,
    /// `true` when every cell is fluid, no axis is periodic, and every interior
    /// face is free (`plus == -1.0`), enabling the compact 7-point SIMD stencil.
    uniform_interior: bool,
    /// Per `(j, k)` row (`len = ny * nz`): `true` when every interior cell
    /// `i in 1..nx-1` on an interior 3D row has `diag == 6.0` and all 6
    /// neighbor couplings equal to `-1.0`.
    row_uniform: Vec<bool>,
    /// Grid dimensions `[nx, ny, nz]`, used to compute regular neighbour
    /// strides in the SIMD Laplacian apply.
    dims: [usize; 3],
    /// Whether each axis wraps periodically.
    periodic: [bool; 3],
    /// Per velocity component, per face: how much steeper the pressure
    /// gradient is across that face than `Δφ/h`. It is 1 everywhere except
    /// across a free surface placed by the ghost-fluid method, where it is
    /// `1/θ`. Empty when every face is 1.
    scale: [Vec<f64>; 3],
    /// Which preconditioner this system was assembled for.
    preconditioner: Preconditioner,
    /// Multigrid hierarchy when `preconditioner == Preconditioner::Multigrid`.
    multigrid: Option<MultigridHierarchy>,
    /// Scratch storage for conjugate gradient iterations.
    cg_scratch: RefCell<cg::CgScratch>,
    /// Scratch storage for Poisson RHS vector.
    b_scratch: RefCell<Vec<f64>>,
}

impl Clone for PressureSystem {
    fn clone(&self) -> Self {
        let cells = self.diag.len();
        Self {
            diag: self.diag.clone(),
            plus: self.plus.clone(),
            up: self.up.clone(),
            below: self.below.clone(),
            above: self.above.clone(),
            precon: self.precon.clone(),
            l_coeff: self.l_coeff.clone(),
            singular: self.singular,
            uniform_interior: self.uniform_interior,
            row_uniform: self.row_uniform.clone(),
            dims: self.dims,
            periodic: self.periodic,
            scale: self.scale.clone(),
            preconditioner: self.preconditioner,
            multigrid: self.multigrid.clone(),
            cg_scratch: RefCell::new(cg::CgScratch::new(cells)),
            b_scratch: RefCell::new(vec![0.0; cells]),
        }
    }
}

impl PartialEq for PressureSystem {
    fn eq(&self, other: &Self) -> bool {
        self.diag == other.diag
            && self.plus == other.plus
            && self.up == other.up
            && self.below == other.below
            && self.above == other.above
            && self.precon == other.precon
            && self.l_coeff == other.l_coeff
            && self.singular == other.singular
            && self.uniform_interior == other.uniform_interior
            && self.row_uniform == other.row_uniform
            && self.dims == other.dims
            && self.periodic == other.periodic
            && self.scale == other.scale
            && self.preconditioner == other.preconditioner
            && self.multigrid == other.multigrid
    }
}

/// The smallest fraction of a cell the ghost-fluid method lets the water's
/// surface sit from a liquid cell's centre. Closer than this, `1/θ` would
/// grow without bound and the solve would stiffen.
const THETA_MIN: f64 = 0.1;

impl PressureSystem {
    /// Assembles the system from the grid's faces using MIC(0).
    pub fn new(grid: &Grid) -> PressureSystem {
        PressureSystem::assemble(grid, None, &[], Preconditioner::Mic0)
    }

    /// Assembles the system from the grid's faces with the chosen
    /// [`Preconditioner`].
    pub fn new_with(grid: &Grid, preconditioner: Preconditioner) -> PressureSystem {
        PressureSystem::assemble(grid, None, &[], preconditioner)
    }

    /// Assembles the system for a **liquid with a free surface**: only the
    /// cells marked `true` in `liquid` (one flag per cell) are solved for.
    /// Every other non-solid cell is air at atmospheric pressure, `φ = 0`,
    /// so a liquid cell beside one sees it exactly as it would see an open
    /// side of the box. That single change of boundary condition is what
    /// turns the smoke solver into a water solver: pressure now falls to
    /// zero at the water's surface, and a column of still water carries
    /// `p = ρ·g·depth` below it.
    pub fn with_liquid(grid: &Grid, liquid: &[bool]) -> PressureSystem {
        PressureSystem::assemble(grid, Some(liquid), &[], Preconditioner::Mic0)
    }

    /// Like [`PressureSystem::with_liquid`], selecting the [`Preconditioner`].
    pub fn with_liquid_preconditioner(
        grid: &Grid,
        liquid: &[bool],
        preconditioner: Preconditioner,
    ) -> PressureSystem {
        PressureSystem::assemble(grid, Some(liquid), &[], preconditioner)
    }

    /// Like [`PressureSystem::with_liquid`], but places the surface
    /// *between* cells instead of at the centre of the first air cell: the
    /// **ghost-fluid method** (Gibou et al. 2002; Enright, Nguyen, Gibou &
    /// Fedkiw 2003).
    ///
    /// `level` holds one number per cell that is negative in the water,
    /// positive in the air and passes through zero at the surface (for
    /// example ½ minus the smoothed particle density). Across a face from
    /// water cell `w` to air cell `a`, the surface sits a fraction
    /// `θ = level_w / (level_w − level_a)` of the way along, so `φ` must
    /// fall from `φ_w` to 0 over `θ·h`, not `h`: that face counts `1/θ`.
    ///
    /// Why it matters: with the plain rule, the solver only notices the
    /// surface move when it crosses into a new cell, so a ripple smaller
    /// than a cell is pushed back as if it were a whole cell high. Small
    /// waves then run far too fast. With θ, the restoring force grows
    /// smoothly with the surface's real height, and waves travel at the
    /// textbook speed.
    pub fn with_free_surface(grid: &Grid, liquid: &[bool], level: &[f64]) -> PressureSystem {
        PressureSystem::assemble(grid, Some(liquid), level, Preconditioner::Mic0)
    }

    /// Like [`PressureSystem::with_free_surface`], selecting the
    /// [`Preconditioner`].
    pub fn with_free_surface_preconditioner(
        grid: &Grid,
        liquid: &[bool],
        level: &[f64],
        preconditioner: Preconditioner,
    ) -> PressureSystem {
        PressureSystem::assemble(grid, Some(liquid), level, preconditioner)
    }

    /// Which preconditioner this system uses.
    pub fn preconditioner(&self) -> Preconditioner {
        self.preconditioner
    }

    fn assemble(
        grid: &Grid,
        liquid: Option<&[bool]>,
        level: &[f64],
        preconditioner: Preconditioner,
    ) -> PressureSystem {
        let cells = grid.cell_count();
        let n = grid.dims();
        let scale: [Vec<f64>; 3] = if level.len() == cells {
            [
                vec![1.0; grid.face_kinds(0).len()],
                vec![1.0; grid.face_kinds(1).len()],
                vec![1.0; grid.face_kinds(2).len()],
            ]
        } else {
            [Vec::new(), Vec::new(), Vec::new()]
        };
        let periodic = [grid.periodic(0), grid.periodic(1), grid.periodic(2)];
        let uniform_interior = !periodic[0]
            && !periodic[1]
            && !periodic[2]
            && liquid.is_none()
            && grid.solids().iter().all(|&s| !s);
        let mut system = PressureSystem {
            diag: vec![0.0; cells],
            plus: [vec![0.0; cells], vec![0.0; cells], vec![0.0; cells]],
            up: [vec![NONE; cells], vec![NONE; cells], vec![NONE; cells]],
            below: [vec![NONE; cells], vec![NONE; cells], vec![NONE; cells]],
            above: [vec![NONE; cells], vec![NONE; cells], vec![NONE; cells]],
            precon: Vec::new(),
            l_coeff: [Vec::new(), Vec::new(), Vec::new()],
            singular: true,
            uniform_interior,
            row_uniform: Vec::new(),
            dims: n,
            periodic,
            scale,
            preconditioner,
            multigrid: None,
            cg_scratch: RefCell::new(cg::CgScratch::new(cells)),
            b_scratch: RefCell::new(vec![0.0; cells]),
        };
        let level_opt = (level.len() == cells).then_some(level);
        let open = system.populate_stencil(grid, liquid, level_opt);
        system.populate_neighbors(grid);
        system.refresh_row_uniform();
        system.singular = !open;
        match preconditioner {
            Preconditioner::Mic0 => {
                system.precon = vec![0.0; cells];
                system.l_coeff = [vec![0.0; cells], vec![0.0; cells], vec![0.0; cells]];
                system.build_preconditioner();
            }
            Preconditioner::Multigrid => {
                system.multigrid = Some(MultigridHierarchy::build(
                    grid,
                    &system.diag,
                    &system.plus,
                    liquid,
                ));
            }
        }
        system
    }

    /// Populates `diag`, `plus`, and optional ghost-fluid `scale` in place.
    /// Returns `true` if any solved cell touches an open boundary or air cell.
    fn populate_stencil(
        &mut self,
        grid: &Grid,
        liquid: Option<&[bool]>,
        level: Option<&[f64]>,
    ) -> bool {
        let cells = grid.cell_count();
        let n = grid.dims();
        let mut open = false;
        let solved = |c: usize| match liquid {
            None => true,
            Some(l) => l.get(c).copied().unwrap_or(false),
        };
        for c in 0..cells {
            let ijk = grid.cell_ijk(c);
            if grid.solids()[c] || !solved(c) {
                continue;
            }
            for a in 0..3 {
                if !grid.active(a) {
                    continue;
                }
                let kinds = grid.face_kinds(a);
                for side in 0..2 {
                    let mut f = ijk;
                    f[a] += side;
                    let face = grid.face(a, f[0], f[1], f[2]);
                    if kinds[face] != Face::Free {
                        continue;
                    }
                    self.diag[c] += 1.0;
                    let at_edge = (side == 0 && ijk[a] == 0) || (side == 1 && ijk[a] == n[a] - 1);
                    if at_edge && !grid.periodic(a) {
                        open = true;
                        continue;
                    }
                    let mut nb = ijk;
                    nb[a] = if side == 1 {
                        (ijk[a] + 1) % n[a]
                    } else {
                        (ijk[a] + n[a] - 1) % n[a]
                    };
                    let m = grid.cell(nb[0], nb[1], nb[2]);
                    if !solved(m) {
                        open = true;
                        if let Some(lvl) = level {
                            if !self.scale[a].is_empty() {
                                let (lw, la) = (lvl[c], lvl[m]);
                                let theta = if lw < 0.0 && la > lw {
                                    (lw / (lw - la)).clamp(THETA_MIN, 1.0)
                                } else {
                                    THETA_MIN
                                };
                                self.diag[c] += 1.0 / theta - 1.0;
                                self.scale[a][face] = 1.0 / theta;
                            }
                        }
                    } else if side == 1 {
                        self.plus[a][c] = -1.0;
                    }
                }
            }
        }
        open
    }

    /// Populates `up`, `below`, and `above` neighbor index tables in place from
    /// `self.plus` (caller must pre-fill them with [`NONE`]).
    fn populate_neighbors(&mut self, grid: &Grid) {
        let cells = grid.cell_count();
        let n = grid.dims();
        for c in 0..cells {
            let ijk = grid.cell_ijk(c);
            for a in 0..3 {
                if !grid.active(a) {
                    continue;
                }
                if self.plus[a][c] != 0.0 {
                    let mut nb = ijk;
                    nb[a] = (ijk[a] + 1) % n[a];
                    self.up[a][c] = grid.cell(nb[0], nb[1], nb[2]) as u32;
                }
                if ijk[a] > 0 {
                    let mut lo = ijk;
                    lo[a] -= 1;
                    self.below[a][c] = grid.cell(lo[0], lo[1], lo[2]) as u32;
                }
                if ijk[a] + 1 < n[a] {
                    let mut hi = ijk;
                    hi[a] += 1;
                    self.above[a][c] = grid.cell(hi[0], hi[1], hi[2]) as u32;
                }
            }
        }
    }

    /// Whether the system has no open side (pressure fixed only up to a
    /// constant).
    pub fn is_singular(&self) -> bool {
        self.singular
    }

    /// Computes per-row 7-point uniformity flags for fast 3D `apply`.
    fn refresh_row_uniform(&mut self) {
        let [nx, ny, nz] = self.dims;
        self.row_uniform.resize(ny * nz, false);
        self.row_uniform.fill(false);
        if self.periodic[0] || self.periodic[1] || self.periodic[2] || nx < 4 || ny < 3 || nz < 3 {
            return;
        }
        let s1 = nx;
        let s2 = nx * ny;
        for k in 1..nz - 1 {
            for j in 1..ny - 1 {
                let row = nx * (j + ny * k);
                let mut ok = true;
                for i in 1..nx - 1 {
                    let c = row + i;
                    if self.diag[c] != 6.0
                        || self.plus[0][c - 1] != -1.0
                        || self.plus[0][c] != -1.0
                        || self.plus[1][c - s1] != -1.0
                        || self.plus[1][c] != -1.0
                        || self.plus[2][c - s2] != -1.0
                        || self.plus[2][c] != -1.0
                    {
                        ok = false;
                        break;
                    }
                }
                self.row_uniform[j + ny * k] = ok;
            }
        }
    }

    /// Re-assembles matrix coefficients and preconditioners for a liquid with
    /// free surface in place without allocating memory.
    pub fn rebuild_liquid(&mut self, grid: &Grid, liquid: &[bool], level: Option<&[f64]>) {
        let cells = grid.cell_count();
        self.diag.fill(0.0);
        self.plus[0].fill(0.0);
        self.plus[1].fill(0.0);
        self.plus[2].fill(0.0);
        let level_opt = level.filter(|l| l.len() == cells);
        for a in 0..3 {
            if level_opt.is_some() {
                if self.scale[a].len() != grid.face_kinds(a).len() {
                    self.scale[a].resize(grid.face_kinds(a).len(), 1.0);
                } else {
                    self.scale[a].fill(1.0);
                }
            } else {
                self.scale[a].clear();
            }
        }
        let open = self.populate_stencil(grid, Some(liquid), level_opt);
        for a in 0..3 {
            self.up[a].fill(NONE);
            self.below[a].fill(NONE);
            self.above[a].fill(NONE);
        }
        self.populate_neighbors(grid);
        self.refresh_row_uniform();
        self.singular = !open;
        self.uniform_interior = false;
        match self.preconditioner {
            Preconditioner::Mic0 => {
                if self.precon.len() != cells {
                    self.precon.resize(cells, 0.0);
                    self.l_coeff[0].resize(cells, 0.0);
                    self.l_coeff[1].resize(cells, 0.0);
                    self.l_coeff[2].resize(cells, 0.0);
                } else {
                    self.precon.fill(0.0);
                    self.l_coeff[0].fill(0.0);
                    self.l_coeff[1].fill(0.0);
                    self.l_coeff[2].fill(0.0);
                }
                self.build_preconditioner();
            }
            Preconditioner::Multigrid => {
                if let Some(ref mut mg) = self.multigrid {
                    mg.rebuild(grid, &self.diag, &self.plus, Some(liquid));
                } else {
                    self.multigrid = Some(MultigridHierarchy::build(
                        grid,
                        &self.diag,
                        &self.plus,
                        Some(liquid),
                    ));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::cg::dot;
    use super::*;
    use crate::grid::{Boundaries, Boundary};

    /// In a sealed box, pressure only matters up to a constant (adding
    /// 1 Pa everywhere pushes nothing), so the system is singular. Open one
    /// side to the room and the room's pressure pins it down.
    #[test]
    fn a_closed_box_is_singular_and_an_open_one_is_not() {
        let closed = Grid::new(4, 4, 1, 0.1, Boundaries::closed()).expect("valid grid");
        assert!(PressureSystem::new(&closed).is_singular());
        let mut b = Boundaries::closed();
        b.y[1] = Boundary::Open;
        let open = Grid::new(4, 4, 1, 0.1, b).expect("valid grid");
        assert!(!PressureSystem::new(&open).is_singular());
    }

    /// The divergence of one cell is net outflow over cell size: 1 m/s out
    /// of the right face of a 0.5 m cell and nothing in is 2 per second.
    #[test]
    fn cell_divergence_is_net_outflow_over_size() {
        let g = Grid::new(3, 3, 1, 0.5, Boundaries::closed()).expect("valid grid");
        let mut u = [
            vec![0.0; g.face_dims(0).iter().product()],
            vec![0.0; g.face_dims(1).iter().product()],
            vec![0.0; g.face_dims(2).iter().product()],
        ];
        u[0][g.face(0, 2, 1, 0)] = 1.0;
        assert_eq!(cell_divergence(&g, &u, g.cell(1, 1, 0)), 2.0);
        assert_eq!(cell_divergence(&g, &u, g.cell(2, 1, 0)), -2.0);
    }

    /// The MIC(0) preconditioner must leave a positive residual pointing
    /// the same way (rᵀ·M⁻¹r > 0), or conjugate gradient could not use it.
    #[test]
    fn the_preconditioner_keeps_directions_positive() {
        let g = Grid::new(6, 5, 1, 0.1, Boundaries::closed()).expect("valid grid");
        let s = PressureSystem::new(&g);
        let r: Vec<f64> = (0..g.cell_count())
            .map(|c| (c as f64 * 0.37).sin())
            .collect();
        let mut z = vec![0.0; r.len()];
        s.precondition(&r, &mut z);
        assert!(dot(&r, &z) > 0.0);
    }

    /// Projection on a sealed box: whatever divergent velocity goes in,
    /// what comes out has none (to the requested tolerance).
    #[test]
    fn project_removes_divergence() {
        let g = Grid::new(8, 8, 1, 0.1, Boundaries::closed()).expect("valid grid");
        let s = PressureSystem::new(&g);
        let mut u = [
            vec![0.0; g.face_dims(0).iter().product()],
            vec![0.0; g.face_dims(1).iter().product()],
            vec![0.0; g.face_dims(2).iter().product()],
        ];
        u[0][g.face(0, 4, 4, 0)] = 1.0;
        u[1][g.face(1, 2, 3, 0)] = -0.5;
        let mut phi = vec![0.0; g.cell_count()];
        let stats = project(&g, &s, &mut u, &mut phi, 1e-10, 200);
        assert!(stats.converged);
        for c in 0..g.cell_count() {
            assert!(cell_divergence(&g, &u, c).abs() <= 1e-10);
        }
    }

    /// A tiny sealed tank, 2 cells wide and 2 high, with water in the
    /// bottom row and air in the top row, whose water surface moves up at
    /// `v`. Returns the grid, the water mask and the velocities.
    fn shallow_tray(v: f64) -> (Grid, Vec<bool>, [Vec<f64>; 3]) {
        let g = Grid::new(2, 2, 1, 0.1, Boundaries::closed()).expect("valid grid");
        let liquid: Vec<bool> = (0..g.cell_count()).map(|c| g.cell_ijk(c)[1] == 0).collect();
        let mut u = [
            vec![0.0; g.face_dims(0).iter().product()],
            vec![0.0; g.face_dims(1).iter().product()],
            vec![0.0; g.face_dims(2).iter().product()],
        ];
        u[1][g.face(1, 0, 1, 0)] = v;
        u[1][g.face(1, 1, 1, 0)] = v;
        (g, liquid, u)
    }

    /// Water on the floor of a sealed tank cannot rise as a block: there
    /// is nothing below to fill the gap. A plain sealed box would be
    /// singular, but with a liquid mask the air above counts as "open at
    /// 0 Pa", so the pressure is pinned down. Worked by hand for h = 0.1 m,
    /// v = 0.3 m/s: each water cell has two free faces (its neighbour and
    /// the air), so 2φ₀ − φ₁ = −h·v and the symmetric answer is
    /// φ = −h·v = −0.03. Subtracting the gradient (0 − φ)/h = v stops the
    /// surface dead, and the air cells are never solved (φ stays 0).
    #[test]
    fn with_liquid_treats_air_as_open_and_stops_a_rising_floor_of_water() {
        let (g, liquid, mut u) = shallow_tray(0.3);
        assert!(PressureSystem::new(&g).is_singular());
        let s = PressureSystem::with_liquid(&g, &liquid);
        assert!(!s.is_singular());
        let mut phi = vec![0.0; g.cell_count()];
        let stats = project(&g, &s, &mut u, &mut phi, 1e-12, 50);
        assert!(stats.converged);
        assert!((phi[g.cell(0, 0, 0)] + 0.03).abs() < 1e-12);
        assert!((phi[g.cell(1, 0, 0)] + 0.03).abs() < 1e-12);
        assert_eq!(phi[g.cell(0, 1, 0)], 0.0);
        assert_eq!(phi[g.cell(1, 1, 0)], 0.0);
        assert!(u[1][g.face(1, 0, 1, 0)].abs() < 1e-12);
        assert!(u[1][g.face(1, 1, 1, 0)].abs() < 1e-12);
    }

    /// The ghost-fluid method places the surface between cell centres.
    /// With level −0.25 in the water and +0.25 in the air, the surface is
    /// θ = 0.25/(0.25 + 0.25) = ½ of the way across, so pressure must fall
    /// to 0 over half a cell: that face counts 1/θ = 2. The same rising
    /// tray then needs only half the pressure (φ = −h·v/2 = −0.015) to stop
    /// it, because the same φ makes a gradient twice as steep. A surface
    /// almost touching the cell centre is clamped at θ = 0.1, so a face
    /// never counts more than 10.
    #[test]
    fn with_free_surface_steepens_the_face_by_one_over_theta() {
        let (g, liquid, mut u) = shallow_tray(0.3);
        let level: Vec<f64> = liquid
            .iter()
            .map(|&w| if w { -0.25 } else { 0.25 })
            .collect();
        let s = PressureSystem::with_free_surface(&g, &liquid, &level);
        assert_eq!(s.scale[1][g.face(1, 0, 1, 0)], 2.0);
        let mut phi = vec![0.0; g.cell_count()];
        assert!(project(&g, &s, &mut u, &mut phi, 1e-12, 50).converged);
        assert!((phi[g.cell(0, 0, 0)] + 0.015).abs() < 1e-12);
        assert!(u[1][g.face(1, 0, 1, 0)].abs() < 1e-12);

        let near: Vec<f64> = liquid
            .iter()
            .map(|&w| if w { -0.01 } else { 0.99 })
            .collect();
        let clamped = PressureSystem::with_free_surface(&g, &liquid, &near);
        assert!((clamped.scale[1][g.face(1, 0, 1, 0)] - 1.0 / THETA_MIN).abs() < 1e-12);
    }

    /// A source asks a cell to push water out instead of keeping
    /// divergence at zero. Starting from still water in the tray, a source
    /// of 2 /s in both water cells (h = 0.1 m) must make the surface rise
    /// at 2 × 0.1 = 0.2 m/s, since outflow over cell size is the
    /// divergence. This is how the liquid spreads out particles that have
    /// bunched together.
    #[test]
    fn project_with_sources_makes_a_cell_push_out_what_it_was_asked() {
        let (g, liquid, mut u) = shallow_tray(0.0);
        let s = PressureSystem::with_liquid(&g, &liquid);
        let sources: Vec<f64> = liquid.iter().map(|&w| if w { 2.0 } else { 0.0 }).collect();
        let mut phi = vec![0.0; g.cell_count()];
        let stats = project_with_sources(&g, &s, &mut u, &mut phi, &sources, 1e-12, 50);
        assert!(stats.converged);
        for c in [g.cell(0, 0, 0), g.cell(1, 0, 0)] {
            assert!((cell_divergence(&g, &u, c) - 2.0).abs() < 1e-10);
        }
        assert!((u[1][g.face(1, 0, 1, 0)] - 0.2).abs() < 1e-12);
    }

    /// Vectorised `apply`, `precondition` and `project_with_sources` (covering
    /// uniform-interior 3D, solid-obstacle 3D, 2D, periodic and ghost-fluid
    /// free-surface paths) must match their scalar reference twins bit for bit.
    #[test]
    fn simd_poisson_paths_match_scalar_bit_for_bit() {
        let g_uniform = Grid::new(5, 4, 4, 0.2, Boundaries::closed()).expect("3d uniform");
        let mut g_solid = Grid::new(5, 4, 3, 0.2, Boundaries::closed()).expect("3d solid");
        g_solid.set_solid([2, 1, 1], true).expect("solid");
        let g_2d = Grid::new(7, 5, 1, 0.2, Boundaries::closed()).expect("2d");
        let mut pb = Boundaries::closed();
        pb.x = [Boundary::Periodic; 2];
        let g_periodic = Grid::new(4, 4, 3, 0.25, pb).expect("periodic");

        let cases: Vec<(Grid, PressureSystem, Vec<f64>)> = vec![
            (g_uniform.clone(), PressureSystem::new(&g_uniform), vec![]),
            (
                g_solid.clone(),
                PressureSystem::new(&g_solid),
                (0..g_solid.cell_count())
                    .map(|c| ((c as f64) * 0.19).sin() * 0.2)
                    .collect(),
            ),
            (g_2d.clone(), PressureSystem::new(&g_2d), vec![]),
            (g_periodic.clone(), PressureSystem::new(&g_periodic), vec![]),
            {
                let g = Grid::new(5, 4, 1, 0.2, Boundaries::closed()).expect("free surface");
                let liquid: Vec<bool> = (0..g.cell_count()).map(|c| g.cell_ijk(c)[1] < 2).collect();
                let level: Vec<f64> = (0..g.cell_count())
                    .map(|c| if g.cell_ijk(c)[1] < 2 { -0.3 } else { 0.45 })
                    .collect();
                let sys = PressureSystem::with_free_surface(&g, &liquid, &level);
                (g, sys, vec![])
            },
        ];

        for (g, sys, sources) in cases {
            let cells = g.cell_count();
            let x: Vec<f64> = (0..cells).map(|c| ((c as f64) * 0.41).sin()).collect();
            let mut a_simd = vec![0.0; cells];
            let mut a_scal = vec![0.0; cells];
            sys.apply(&x, &mut a_simd);
            sys.apply_scalar(&x, &mut a_scal);
            for (a, b) in a_simd.iter().zip(&a_scal) {
                assert_eq!(a.to_bits(), b.to_bits());
            }

            let mut p_simd = vec![0.0; cells];
            let mut p_scal = vec![0.0; cells];
            sys.precondition(&x, &mut p_simd);
            sys.precondition_scalar(&x, &mut p_scal);
            for (a, b) in p_simd.iter().zip(&p_scal) {
                assert_eq!(a.to_bits(), b.to_bits());
            }

            let u0 = [
                (0..g.face_dims(0).iter().product())
                    .map(|f| ((f as f64) * 0.23).sin())
                    .collect::<Vec<_>>(),
                (0..g.face_dims(1).iter().product())
                    .map(|f| ((f as f64) * 0.37).cos())
                    .collect::<Vec<_>>(),
                (0..g.face_dims(2).iter().product())
                    .map(|f| ((f as f64) * 0.53).sin())
                    .collect::<Vec<_>>(),
            ];
            let mut u_simd = u0.clone();
            let mut u_scal = u0;
            let mut phi_simd = vec![0.0; cells];
            let mut phi_scal = vec![0.0; cells];
            let st_simd =
                project_with_sources(&g, &sys, &mut u_simd, &mut phi_simd, &sources, 1e-10, 60);
            let st_scal = project_with_sources_scalar(
                &g,
                &sys,
                &mut u_scal,
                &mut phi_scal,
                &sources,
                1e-10,
                60,
            );
            assert_eq!(st_simd.iterations, st_scal.iterations);
            assert_eq!(st_simd.converged, st_scal.converged);
            assert_eq!(st_simd.residual.to_bits(), st_scal.residual.to_bits());
            for (a, b) in phi_simd.iter().zip(&phi_scal) {
                assert_eq!(a.to_bits(), b.to_bits());
            }
            for axis in 0..3 {
                for (a, b) in u_simd[axis].iter().zip(&u_scal[axis]) {
                    assert_eq!(a.to_bits(), b.to_bits());
                }
            }
        }
    }

    /// `project_with_preconditioner` supports both direct preconditioner
    /// selection and cross-fallback (e.g. solving with Multigrid on a MIC(0)
    /// system and vice versa), and returns immediately in 0 iterations on an
    /// empty divergence-free box.
    #[test]
    fn project_with_preconditioner_supports_selection_fallback_and_zero_rhs() {
        let g = Grid::new(8, 8, 1, 0.1, Boundaries::closed()).expect("valid");
        let sys_mic = PressureSystem::new_with(&g, Preconditioner::Mic0);
        let sys_mg = PressureSystem::new_with(&g, Preconditioner::Multigrid);
        assert_eq!(sys_mic.preconditioner(), Preconditioner::Mic0);
        assert_eq!(sys_mg.preconditioner(), Preconditioner::Multigrid);

        let mut u_zero = [
            vec![0.0; g.face_dims(0).iter().product()],
            vec![0.0; g.face_dims(1).iter().product()],
            vec![0.0; g.face_dims(2).iter().product()],
        ];
        let mut phi = vec![0.0; g.cell_count()];
        let st_zero = project_with_preconditioner(
            &g,
            &sys_mg,
            &mut u_zero,
            &mut phi,
            &[],
            Preconditioner::Multigrid,
            1e-10,
            100,
        );
        assert!(st_zero.converged);
        assert_eq!(st_zero.iterations, 0);

        let mut u_a = u_zero.clone();
        u_a[0][g.face(0, 4, 4, 0)] = 1.0;
        let mut u_b = u_a.clone();
        let mut phi_a = vec![0.0; g.cell_count()];
        let mut phi_b = vec![0.0; g.cell_count()];
        let st_a = project_with_preconditioner(
            &g,
            &sys_mic,
            &mut u_a,
            &mut phi_a,
            &[],
            Preconditioner::Multigrid,
            1e-10,
            200,
        );
        let st_b = project_with_preconditioner(
            &g,
            &sys_mg,
            &mut u_b,
            &mut phi_b,
            &[],
            Preconditioner::Mic0,
            1e-10,
            200,
        );
        assert!(st_a.converged && st_b.converged);
        for c in 0..g.cell_count() {
            assert!(cell_divergence(&g, &u_a, c).abs() <= 1e-9);
            assert!(cell_divergence(&g, &u_b, c).abs() <= 1e-9);
        }

        let (gt, liq, mut ut) = shallow_tray(0.3);
        let st_liq =
            PressureSystem::with_liquid_preconditioner(&gt, &liq, Preconditioner::Multigrid);
        assert_eq!(st_liq.preconditioner(), Preconditioner::Multigrid);
        let mut phit = vec![0.0; gt.cell_count()];
        assert!(project(&gt, &st_liq, &mut ut, &mut phit, 1e-12, 50).converged);
        assert!((phit[gt.cell(0, 0, 0)] + 0.03).abs() < 1e-11);

        let (gfs, liq_fs, mut u_fs) = shallow_tray(0.3);
        let level: Vec<f64> = liq_fs.iter().map(|&l| if l { -0.5 } else { 0.5 }).collect();
        let sys_fs = PressureSystem::with_free_surface_preconditioner(
            &gfs,
            &liq_fs,
            &level,
            Preconditioner::Multigrid,
        );
        assert_eq!(sys_fs.preconditioner(), Preconditioner::Multigrid);
        let mut phi_fs = vec![0.0; gfs.cell_count()];
        assert!(project(&gfs, &sys_fs, &mut u_fs, &mut phi_fs, 1e-12, 50).converged);
        // Surface at cell face (theta = 0.5) halves the distance to phi = 0.
        assert!((phi_fs[gfs.cell(0, 0, 0)] + 0.015).abs() < 1e-11);
    }

    /// `rebuild_liquid` updates a `PressureSystem` in place to match a freshly
    /// assembled liquid or ghost-fluid free-surface system under both MIC(0)
    /// and Multigrid preconditioners.
    #[test]
    fn rebuild_liquid_matches_fresh_assembly_for_mic0_and_multigrid() {
        let g = Grid::new(6, 6, 1, 0.1, Boundaries::closed()).expect("valid");
        let cells = g.cell_count();
        let empty = vec![false; cells];
        let liquid: Vec<bool> = (0..cells).map(|c| g.cell_ijk(c)[1] < 3).collect();
        let level: Vec<f64> = (0..cells)
            .map(|c| if g.cell_ijk(c)[1] < 3 { -0.35 } else { 0.45 })
            .collect();

        for prec in [Preconditioner::Mic0, Preconditioner::Multigrid] {
            let mut sys = PressureSystem::with_liquid_preconditioner(&g, &empty, prec);
            sys.rebuild_liquid(&g, &liquid, Some(&level));
            let fresh_fs =
                PressureSystem::with_free_surface_preconditioner(&g, &liquid, &level, prec);
            assert_eq!(sys, fresh_fs);

            sys.rebuild_liquid(&g, &liquid, None);
            let fresh_liq = PressureSystem::with_liquid_preconditioner(&g, &liquid, prec);
            assert_eq!(sys, fresh_liq);
        }
    }
}
