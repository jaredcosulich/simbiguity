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
use simbiguity_math::float;

use crate::grid::{Boundary, Face, Grid};

mod cg;

pub use cg::{conjugate_gradient, SolveStats};

/// "No neighbour" in the precomputed index tables.
const NONE: u32 = u32::MAX;

/// The pressure (Poisson) system for one grid, assembled once per change of
/// solids and reused every step.
#[derive(Debug, Clone, PartialEq)]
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
    /// `true` when no side is open, so pressure is only defined up to a
    /// constant and the right-hand side must sum to zero.
    singular: bool,
    /// Per velocity component, per face: how much steeper the pressure
    /// gradient is across that face than `Δφ/h`. It is 1 everywhere except
    /// across a free surface placed by the ghost-fluid method, where it is
    /// `1/θ`. Empty when every face is 1.
    scale: [Vec<f64>; 3],
}

/// The smallest fraction of a cell the ghost-fluid method lets the water's
/// surface sit from a liquid cell's centre. Closer than this, `1/θ` would
/// grow without bound and the solve would stiffen.
const THETA_MIN: f64 = 0.1;

impl PressureSystem {
    /// Assembles the system from the grid's faces.
    pub fn new(grid: &Grid) -> PressureSystem {
        PressureSystem::assemble(grid, None, &[])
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
        PressureSystem::assemble(grid, Some(liquid), &[])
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
        PressureSystem::assemble(grid, Some(liquid), level)
    }

    fn assemble(grid: &Grid, liquid: Option<&[bool]>, level: &[f64]) -> PressureSystem {
        let cells = grid.cell_count();
        let n = grid.dims();
        let mut diag = vec![0.0; cells];
        let mut plus = [vec![0.0; cells], vec![0.0; cells], vec![0.0; cells]];
        let mut scale: [Vec<f64>; 3] = if level.len() == cells {
            [
                vec![1.0; grid.face_kinds(0).len()],
                vec![1.0; grid.face_kinds(1).len()],
                vec![1.0; grid.face_kinds(2).len()],
            ]
        } else {
            [Vec::new(), Vec::new(), Vec::new()]
        };
        let mut open = false;
        // Is this cell part of the solve? (Solid cells never are; with a
        // liquid mask, air cells are not either.)
        let solved = |c: usize| match liquid {
            None => true,
            Some(l) => l.get(c).copied().unwrap_or(false),
        };
        for c in 0..cells {
            let ijk = grid.cell_ijk(c);
            if grid.is_solid(ijk) || !solved(c) {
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
                    diag[c] += 1.0;
                    let at_edge = (side == 0 && ijk[a] == 0) || (side == 1 && ijk[a] == n[a] - 1);
                    if at_edge && !grid.periodic(a) {
                        // A free face on the box's edge is an open side:
                        // the neighbour is still air at φ = 0.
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
                        // Air across a free surface: φ = 0 there too.
                        open = true;
                        if !scale[a].is_empty() {
                            let (lw, la) = (level[c], level[m]);
                            let theta = if lw < 0.0 && la > lw {
                                (lw / (lw - la)).clamp(THETA_MIN, 1.0)
                            } else {
                                THETA_MIN
                            };
                            diag[c] += 1.0 / theta - 1.0;
                            scale[a][face] = 1.0 / theta;
                        }
                    } else if side == 1 {
                        plus[a][c] = -1.0;
                    }
                }
            }
        }
        let mut up = [vec![NONE; cells], vec![NONE; cells], vec![NONE; cells]];
        let mut below = up.clone();
        let mut above = up.clone();
        for c in 0..cells {
            let ijk = grid.cell_ijk(c);
            for a in 0..3 {
                if !grid.active(a) {
                    continue;
                }
                if plus[a][c] != 0.0 {
                    let mut nb = ijk;
                    nb[a] = (ijk[a] + 1) % n[a];
                    up[a][c] = grid.cell(nb[0], nb[1], nb[2]) as u32;
                }
                if ijk[a] > 0 {
                    let mut lo = ijk;
                    lo[a] -= 1;
                    below[a][c] = grid.cell(lo[0], lo[1], lo[2]) as u32;
                }
                if ijk[a] + 1 < n[a] {
                    let mut hi = ijk;
                    hi[a] += 1;
                    above[a][c] = grid.cell(hi[0], hi[1], hi[2]) as u32;
                }
            }
        }
        let mut system = PressureSystem {
            diag,
            plus,
            up,
            below,
            above,
            precon: vec![0.0; cells],
            singular: !open,
            scale,
        };
        system.build_preconditioner();
        system
    }

    /// Whether the system has no open side (pressure fixed only up to a
    /// constant).
    pub fn is_singular(&self) -> bool {
        self.singular
    }

    /// `out = A·x`.
    pub fn apply(&self, x: &[f64], out: &mut [f64]) {
        for ((o, d), xv) in out.iter_mut().zip(&self.diag).zip(x) {
            *o = d * xv;
        }
        for a in 0..3 {
            for (c, &nb) in self.up[a].iter().enumerate() {
                if nb != NONE {
                    let nb = nb as usize;
                    let coeff = self.plus[a][c];
                    out[c] += coeff * x[nb];
                    out[nb] += coeff * x[c];
                }
            }
        }
    }

    /// MIC(0): an incomplete Cholesky factor `L` with the same sparsity as
    /// `A`, "modified" so each row of `L·Lᵀ` sums like the row of `A` (which
    /// keeps the smooth, slowly converging error modes in check). Bridson's
    /// tuning: τ = 0.97, and a pivot that would fall below a quarter of the
    /// diagonal is replaced by the diagonal (safety for the singular case).
    fn build_preconditioner(&mut self) {
        const TAU: f64 = 0.97;
        const SIGMA: f64 = 0.25;
        for c in 0..self.diag.len() {
            if self.diag[c] == 0.0 {
                continue;
            }
            let mut e = self.diag[c];
            for a in 0..3 {
                let m = self.below[a][c];
                if m == NONE {
                    continue;
                }
                let m = m as usize;
                let coupling = self.plus[a][m] * self.precon[m];
                e -= coupling * coupling;
                // The modification: the fill-in MIC drops, added back
                // to the diagonal.
                let mut others = 0.0;
                for b in 0..3 {
                    if b != a && self.above[b][m] != NONE {
                        others += self.plus[b][m];
                    }
                }
                e -= TAU * self.plus[a][m] * others * self.precon[m] * self.precon[m];
            }
            if e < SIGMA * self.diag[c] {
                e = self.diag[c];
            }
            self.precon[c] = 1.0 / float::sqrt(e);
        }
    }

    /// `out ≈ A⁻¹·r` using the MIC(0) factor: a forward sweep with `L`,
    /// then a backward sweep with `Lᵀ`.
    pub fn precondition(&self, r: &[f64], out: &mut [f64]) {
        let cells = self.diag.len();
        // Solve L q = r.
        for c in 0..cells {
            if self.diag[c] == 0.0 {
                out[c] = 0.0;
                continue;
            }
            let mut t = r[c];
            for a in 0..3 {
                let m = self.below[a][c];
                if m != NONE {
                    let m = m as usize;
                    t -= self.plus[a][m] * self.precon[m] * out[m];
                }
            }
            out[c] = t * self.precon[c];
        }
        // Solve Lᵀ z = q.
        for c in (0..cells).rev() {
            if self.diag[c] == 0.0 {
                continue;
            }
            let mut t = out[c];
            for a in 0..3 {
                let m = self.above[a][c];
                if m != NONE {
                    t -= self.plus[a][c] * self.precon[c] * out[m as usize];
                }
            }
            out[c] = t * self.precon[c];
        }
    }
}

/// The divergence `∇·u` of cell `c` (1/s): net outflow through its faces
/// divided by its size. Zero for a solid cell.
pub fn cell_divergence(grid: &Grid, u: &[Vec<f64>; 3], c: usize) -> f64 {
    let ijk = grid.cell_ijk(c);
    if grid.is_solid(ijk) {
        return 0.0;
    }
    let mut d = 0.0;
    for (a, field) in u.iter().enumerate() {
        if !grid.active(a) {
            continue;
        }
        let mut hi = ijk;
        hi[a] += 1;
        d += field[grid.face(a, hi[0], hi[1], hi[2])] - field[grid.face(a, ijk[0], ijk[1], ijk[2])];
    }
    d / grid.spacing()
}

/// Makes `u` divergence-free: solves for `φ` (warm-started from its
/// current contents) and subtracts its gradient across every free face.
pub fn project(
    grid: &Grid,
    system: &PressureSystem,
    u: &mut [Vec<f64>; 3],
    phi: &mut [f64],
    tolerance: f64,
    max_iterations: u32,
) -> SolveStats {
    project_with_sources(grid, system, u, phi, &[], tolerance, max_iterations)
}

/// Like [`project`], but asks for divergence `sources[c]` (1/s) in cell
/// `c` instead of zero: a cell with a positive source is made to push
/// fluid out. The liquid solver uses this to spread apart particles that
/// have bunched up, so the water keeps its volume. An empty slice means
/// no sources.
pub fn project_with_sources(
    grid: &Grid,
    system: &PressureSystem,
    u: &mut [Vec<f64>; 3],
    phi: &mut [f64],
    sources: &[f64],
    tolerance: f64,
    max_iterations: u32,
) -> SolveStats {
    let h = grid.spacing();
    let cells = grid.cell_count();
    // Cells outside the solve (solid, or air above a liquid) get no
    // equation: their φ stays 0.
    let mut b: Vec<f64> = (0..cells)
        .map(|c| {
            if system.diag[c] == 0.0 {
                0.0
            } else {
                let wanted = sources.get(c).copied().unwrap_or(0.0);
                -h * h * (cell_divergence(grid, u, c) - wanted)
            }
        })
        .collect();
    if system.singular {
        // A closed box: pressure is defined up to a constant, and only
        // flows with zero net outflow are possible. Remove any net source
        // (rounding, or an inflow with nowhere to go) so the system is
        // solvable.
        let fluid: Vec<usize> = (0..cells).filter(|&c| system.diag[c] > 0.0).collect();
        if !fluid.is_empty() {
            let mean = fluid.iter().map(|&c| b[c]).sum::<f64>() / fluid.len() as f64;
            for &c in &fluid {
                b[c] -= mean;
            }
        }
    }
    for (p, d) in phi.iter_mut().zip(&system.diag) {
        if *d == 0.0 {
            *p = 0.0;
        }
    }
    let stats = conjugate_gradient(
        |x, out| system.apply(x, out),
        |r, out| system.precondition(r, out),
        &b,
        phi,
        tolerance * h * h,
        max_iterations,
    );
    // Subtract ∇φ across every free face.
    let n = grid.dims();
    for (a, field) in u.iter_mut().enumerate() {
        if !grid.active(a) {
            continue;
        }
        let kinds = grid.face_kinds(a);
        let d = grid.face_dims(a);
        for k in 0..d[2] {
            for j in 0..d[1] {
                for i in 0..d[0] {
                    let f = grid.face(a, i, j, k);
                    if kinds[f] != Face::Free {
                        continue;
                    }
                    let ijk = [i, j, k];
                    let side = |cell: Option<[usize; 3]>| {
                        cell.map_or(0.0, |q| phi[grid.cell(q[0], q[1], q[2])])
                    };
                    let (lo, hi) = face_cells(grid, a, ijk, n);
                    let steeper = system.scale[a].get(f).copied().unwrap_or(1.0);
                    field[f] -= steeper * (side(hi) - side(lo)) / h;
                }
            }
        }
        grid.impose(a, field);
    }
    SolveStats {
        residual: stats.residual / (h * h),
        ..stats
    }
}

/// The cells below and above face `ijk` of component `a`; `None` for
/// outside an open side. Periodic axes wrap.
fn face_cells(
    grid: &Grid,
    a: usize,
    ijk: [usize; 3],
    n: [usize; 3],
) -> (Option<[usize; 3]>, Option<[usize; 3]>) {
    let periodic = grid.boundaries().axis(a)[0] == Boundary::Periodic;
    let mut lo = ijk;
    let mut hi = ijk;
    let below = if ijk[a] == 0 {
        if periodic {
            lo[a] = n[a] - 1;
            Some(lo)
        } else {
            None
        }
    } else {
        lo[a] -= 1;
        Some(lo)
    };
    let above = if ijk[a] == n[a] {
        if periodic {
            hi[a] = 0;
            Some(hi)
        } else {
            None
        }
    } else {
        Some(hi)
    };
    (below, above)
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
}
