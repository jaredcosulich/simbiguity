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
use simbiguity_math::{float, F64x2};

use crate::grid::{Boundary, Face, Grid};
use crate::multigrid::MultigridHierarchy;

mod cg;

pub use cg::{conjugate_gradient, SolveStats};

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
    /// Precomputed `plus[a][c] * precon[c]` for each axis and cell: exact same
    /// product `precondition` otherwise recomputes every CG iteration.
    l_coeff: [Vec<f64>; 3],
    /// `true` when no side is open, so pressure is only defined up to a
    /// constant and the right-hand side must sum to zero.
    singular: bool,
    /// `true` when every cell is fluid, no axis is periodic, and every interior
    /// face is free (`plus == -1.0`), enabling the compact 7-point SIMD stencil.
    uniform_interior: bool,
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
        let periodic = [grid.periodic(0), grid.periodic(1), grid.periodic(2)];
        let uniform_interior = !periodic[0]
            && !periodic[1]
            && !periodic[2]
            && liquid.is_none()
            && grid.solids().iter().all(|&s| !s);
        let mut system = PressureSystem {
            diag,
            plus,
            up,
            below,
            above,
            precon: Vec::new(),
            l_coeff: [Vec::new(), Vec::new(), Vec::new()],
            singular: !open,
            uniform_interior,
            dims: n,
            periodic,
            scale,
            preconditioner,
            multigrid: None,
        };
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

    /// Whether the system has no open side (pressure fixed only up to a
    /// constant).
    pub fn is_singular(&self) -> bool {
        self.singular
    }

    /// `out = A·x`, vectorised with [`F64x2`] in a single contiguous pass over
    /// non-periodic grids and bit-identical to [`Self::apply_scalar`].
    pub fn apply(&self, x: &[f64], out: &mut [f64]) {
        if self.periodic[0] || self.periodic[1] || self.periodic[2] {
            self.apply_scalar(x, out);
            return;
        }
        let cells = self.diag.len();
        let s1 = self.dims[0];
        let s2 = self.dims[0] * self.dims[1];
        let has_z = self.dims[2] > 1;
        if self.uniform_interior
            && has_z
            && self.dims[0] >= 4
            && self.dims[1] >= 3
            && self.dims[2] >= 3
        {
            self.apply_uniform_3d(x, out);
            return;
        }
        let inner_start = if has_z { s2 } else { s1 };
        let inner_end = cells.saturating_sub(inner_start);
        let lo_end = inner_start.min(cells);
        for (c, o) in out.iter_mut().enumerate().take(lo_end) {
            *o = self.apply_cell_non_periodic(x, c, s1, s2, has_z);
        }
        let mut c = self.apply_general_interior(x, out, lo_end, inner_end, s1, s2, has_z);
        while c < cells {
            out[c] = self.apply_cell_non_periodic(x, c, s1, s2, has_z);
            c += 1;
        }
    }

    /// Evaluates one cell of `A·x` on a non-periodic grid in the exact
    /// accumulation order of [`Self::apply_scalar`].
    #[inline(always)]
    fn apply_cell_non_periodic(
        &self,
        x: &[f64],
        c: usize,
        s1: usize,
        s2: usize,
        has_z: bool,
    ) -> f64 {
        let cells = self.diag.len();
        let p0 = &self.plus[0];
        let p1 = &self.plus[1];
        let p2 = &self.plus[2];
        let mut acc = self.diag[c] * x[c];
        if c >= 1 {
            let coeff = p0[c - 1];
            if coeff != 0.0 {
                acc += coeff * x[c - 1];
            }
        }
        if c + 1 < cells {
            let coeff = p0[c];
            if coeff != 0.0 {
                acc += coeff * x[c + 1];
            }
        }
        if c >= s1 {
            let coeff = p1[c - s1];
            if coeff != 0.0 {
                acc += coeff * x[c - s1];
            }
        }
        if c + s1 < cells {
            let coeff = p1[c];
            if coeff != 0.0 {
                acc += coeff * x[c + s1];
            }
        }
        if has_z {
            if c >= s2 {
                let coeff = p2[c - s2];
                if coeff != 0.0 {
                    acc += coeff * x[c - s2];
                }
            }
            if c + s2 < cells {
                let coeff = p2[c];
                if coeff != 0.0 {
                    acc += coeff * x[c + s2];
                }
            }
        }
        acc
    }

    /// Compact 7-point [`F64x2`] Laplacian pass for all-fluid non-periodic 3D
    /// grids, keeping boundary planes and edges scalar.
    #[inline]
    fn apply_uniform_3d(&self, x: &[f64], out: &mut [f64]) {
        let [nx, ny, nz] = self.dims;
        let s1 = nx;
        let s2 = nx * ny;
        let six = F64x2::splat(6.0);
        for k in 0..nz {
            for j in 0..ny {
                let row = nx * (j + ny * k);
                if k == 0 || k + 1 == nz || j == 0 || j + 1 == ny {
                    for i in 0..nx {
                        out[row + i] = self.apply_cell_non_periodic(x, row + i, s1, s2, true);
                    }
                    continue;
                }
                out[row] = self.apply_cell_non_periodic(x, row, s1, s2, true);
                let x_cur = &x[row..row + nx];
                let x_lo_y = &x[row - s1..row - s1 + nx];
                let x_hi_y = &x[row + s1..row + s1 + nx];
                let x_lo_z = &x[row - s2..row - s2 + nx];
                let x_hi_z = &x[row + s2..row + s2 + nx];
                let out_row = &mut out[row..row + nx];
                let mut i = 1;
                while i + 2 < nx {
                    let mut acc = six * F64x2::from_array([x_cur[i], x_cur[i + 1]]);
                    acc -= F64x2::from_array([x_cur[i - 1], x_cur[i]]);
                    acc -= F64x2::from_array([x_cur[i + 1], x_cur[i + 2]]);
                    acc -= F64x2::from_array([x_lo_y[i], x_lo_y[i + 1]]);
                    acc -= F64x2::from_array([x_hi_y[i], x_hi_y[i + 1]]);
                    acc -= F64x2::from_array([x_lo_z[i], x_lo_z[i + 1]]);
                    acc -= F64x2::from_array([x_hi_z[i], x_hi_z[i + 1]]);
                    let [o0, o1] = acc.to_array();
                    out_row[i] = o0;
                    out_row[i + 1] = o1;
                    i += 2;
                }
                while i < nx {
                    out[row + i] = self.apply_cell_non_periodic(x, row + i, s1, s2, true);
                    i += 1;
                }
            }
        }
    }

    /// Vectorised interior Laplacian pass for general non-periodic grids (with
    /// solids, free surfaces, or 2D layouts). Returns the first unvisited cell.
    #[allow(clippy::too_many_arguments)]
    #[inline]
    fn apply_general_interior(
        &self,
        x: &[f64],
        out: &mut [f64],
        start: usize,
        end: usize,
        s1: usize,
        s2: usize,
        has_z: bool,
    ) -> usize {
        let p0 = &self.plus[0];
        let p1 = &self.plus[1];
        let p2 = &self.plus[2];
        let zero = F64x2::splat(0.0);
        let neg_zero = F64x2::splat(-0.0);
        let mut c = start;
        if has_z {
            while c + 2 <= end {
                let mut acc = F64x2::load(&self.diag[c..]) * F64x2::load(&x[c..]);
                acc = add_if_nonzero(
                    acc,
                    F64x2::load(&p0[c - 1..]),
                    F64x2::load(&x[c - 1..]),
                    zero,
                    neg_zero,
                );
                acc = add_if_nonzero(
                    acc,
                    F64x2::load(&p0[c..]),
                    F64x2::load(&x[c + 1..]),
                    zero,
                    neg_zero,
                );
                acc = add_if_nonzero(
                    acc,
                    F64x2::load(&p1[c - s1..]),
                    F64x2::load(&x[c - s1..]),
                    zero,
                    neg_zero,
                );
                acc = add_if_nonzero(
                    acc,
                    F64x2::load(&p1[c..]),
                    F64x2::load(&x[c + s1..]),
                    zero,
                    neg_zero,
                );
                acc = add_if_nonzero(
                    acc,
                    F64x2::load(&p2[c - s2..]),
                    F64x2::load(&x[c - s2..]),
                    zero,
                    neg_zero,
                );
                acc = add_if_nonzero(
                    acc,
                    F64x2::load(&p2[c..]),
                    F64x2::load(&x[c + s2..]),
                    zero,
                    neg_zero,
                );
                acc.store(&mut out[c..c + 2]);
                c += 2;
            }
        } else {
            while c + 2 <= end {
                let mut acc = F64x2::load(&self.diag[c..]) * F64x2::load(&x[c..]);
                acc = add_if_nonzero(
                    acc,
                    F64x2::load(&p0[c - 1..]),
                    F64x2::load(&x[c - 1..]),
                    zero,
                    neg_zero,
                );
                acc = add_if_nonzero(
                    acc,
                    F64x2::load(&p0[c..]),
                    F64x2::load(&x[c + 1..]),
                    zero,
                    neg_zero,
                );
                acc = add_if_nonzero(
                    acc,
                    F64x2::load(&p1[c - s1..]),
                    F64x2::load(&x[c - s1..]),
                    zero,
                    neg_zero,
                );
                acc = add_if_nonzero(
                    acc,
                    F64x2::load(&p1[c..]),
                    F64x2::load(&x[c + s1..]),
                    zero,
                    neg_zero,
                );
                acc.store(&mut out[c..c + 2]);
                c += 2;
            }
        }
        c
    }

    /// Scalar reference twin of [`Self::apply`], used by determinism tests and
    /// SIMD-vs-scalar benchmarks.
    pub fn apply_scalar(&self, x: &[f64], out: &mut [f64]) {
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
        for a in 0..3 {
            for c in 0..self.diag.len() {
                self.l_coeff[a][c] = self.plus[a][c] * self.precon[c];
            }
        }
    }

    /// `out ≈ A⁻¹·r` using the configured preconditioner (MIC(0) or a
    /// geometric multigrid V-cycle).
    pub fn precondition(&self, r: &[f64], out: &mut [f64]) {
        if let Some(mg) = &self.multigrid {
            let mut scratch = mg.new_scratch();
            mg.v_cycle(r, out, &mut scratch);
        } else {
            self.precondition_mic0(r, out);
        }
    }

    /// `out ≈ A⁻¹·r` using the MIC(0) factor: a forward sweep with `L`,
    /// then a backward sweep with `Lᵀ`.
    fn precondition_mic0(&self, r: &[f64], out: &mut [f64]) {
        if self.periodic[0] || self.periodic[1] || self.periodic[2] {
            self.precondition_periodic(r, out);
        } else if self.uniform_interior && self.dims[2] > 1 {
            self.precondition_uniform_3d(r, out);
        } else {
            self.precondition_non_periodic(r, out);
        }
    }

    /// MIC(0) sweeps using explicit `below`/`above` tables for periodic grids.
    #[inline]
    fn precondition_periodic(&self, r: &[f64], out: &mut [f64]) {
        let cells = self.diag.len();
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
                    t -= self.l_coeff[a][m] * out[m];
                }
            }
            out[c] = t * self.precon[c];
        }
        for c in (0..cells).rev() {
            if self.diag[c] == 0.0 {
                continue;
            }
            let mut t = out[c];
            for a in 0..3 {
                let m = self.above[a][c];
                if m != NONE {
                    t -= self.l_coeff[a][c] * out[m as usize];
                }
            }
            out[c] = t * self.precon[c];
        }
    }

    /// MIC(0) forward/backward sweeps for all-fluid non-periodic 3D grids,
    /// hoisting boundary checks out of the inner x loop and reusing
    /// `l_coeff[a][m] = -precon[m]` on interior faces to halve memory traffic.
    #[inline]
    fn precondition_uniform_3d(&self, r: &[f64], out: &mut [f64]) {
        let [nx, ny, nz] = self.dims;
        let s1 = nx;
        let s2 = nx * ny;
        let precon = &self.precon;
        // Forward sweep L q = r.
        for k in 0..nz {
            for j in 0..ny {
                let row = nx * (j + ny * k);
                let r_row = &r[row..row + nx];
                let p_row = &precon[row..row + nx];
                if j > 0 && k > 0 {
                    let p_lo_y = &precon[row - s1..row - s1 + nx];
                    let p_lo_z = &precon[row - s2..row - s2 + nx];
                    let (prev_out, cur_out) = out.split_at_mut(row);
                    let out_lo_y = &prev_out[row - s1..row - s1 + nx];
                    let out_lo_z = &prev_out[row - s2..row - s2 + nx];
                    let out_row = &mut cur_out[..nx];
                    let mut t = r_row[0] - (-p_lo_y[0]) * out_lo_y[0];
                    t -= (-p_lo_z[0]) * out_lo_z[0];
                    let mut prev = t * p_row[0];
                    out_row[0] = prev;
                    let mut i = 1;
                    while i + 1 < nx {
                        let ly = (-F64x2::from_array([p_lo_y[i], p_lo_y[i + 1]]))
                            * F64x2::from_array([out_lo_y[i], out_lo_y[i + 1]]);
                        let lz = (-F64x2::from_array([p_lo_z[i], p_lo_z[i + 1]]))
                            * F64x2::from_array([out_lo_z[i], out_lo_z[i + 1]]);
                        let [ly0, ly1] = ly.to_array();
                        let [lz0, lz1] = lz.to_array();
                        let t0 = ((r_row[i] - (-p_row[i - 1]) * prev) - ly0) - lz0;
                        let prev0 = t0 * p_row[i];
                        out_row[i] = prev0;
                        let t1 = ((r_row[i + 1] - (-p_row[i]) * prev0) - ly1) - lz1;
                        prev = t1 * p_row[i + 1];
                        out_row[i + 1] = prev;
                        i += 2;
                    }
                    if i < nx {
                        let t = ((r_row[i] - (-p_row[i - 1]) * prev) - (-p_lo_y[i]) * out_lo_y[i])
                            - (-p_lo_z[i]) * out_lo_z[i];
                        out_row[i] = t * p_row[i];
                    }
                } else {
                    let mut prev = 0.0;
                    for i in 0..nx {
                        let c = row + i;
                        let mut t = r_row[i];
                        if i > 0 {
                            t -= (-p_row[i - 1]) * prev;
                        }
                        if j > 0 {
                            t -= (-precon[c - s1]) * out[c - s1];
                        }
                        if k > 0 {
                            t -= (-precon[c - s2]) * out[c - s2];
                        }
                        prev = t * p_row[i];
                        out[c] = prev;
                    }
                }
            }
        }
        // Backward sweep Lᵀ z = q.
        for k in (0..nz).rev() {
            for j in (0..ny).rev() {
                let row = nx * (j + ny * k);
                let p_row = &precon[row..row + nx];
                if j + 1 < ny && k + 1 < nz {
                    let (cur_slice, next_out) = out.split_at_mut(row + nx);
                    let out_row = &mut cur_slice[row..row + nx];
                    let out_hi_y = &next_out[s1 - nx..s1];
                    let out_hi_z = &next_out[s2 - nx..s2];
                    let last = nx - 1;
                    let neg_pl = -p_row[last];
                    let mut t = out_row[last] - neg_pl * out_hi_y[last];
                    t -= neg_pl * out_hi_z[last];
                    let mut next = t * p_row[last];
                    out_row[last] = next;
                    let mut i = last;
                    while i >= 2 {
                        let lo = i - 2;
                        let hi = i - 1;
                        let neg_p = -F64x2::from_array([p_row[lo], p_row[hi]]);
                        let ly = neg_p * F64x2::from_array([out_hi_y[lo], out_hi_y[hi]]);
                        let lz = neg_p * F64x2::from_array([out_hi_z[lo], out_hi_z[hi]]);
                        let [np0, np1] = neg_p.to_array();
                        let [ly0, ly1] = ly.to_array();
                        let [lz0, lz1] = lz.to_array();
                        let t1 = ((out_row[hi] - np1 * next) - ly1) - lz1;
                        let next1 = t1 * p_row[hi];
                        out_row[hi] = next1;
                        let t0 = ((out_row[lo] - np0 * next1) - ly0) - lz0;
                        next = t0 * p_row[lo];
                        out_row[lo] = next;
                        i -= 2;
                    }
                    if i == 1 {
                        let np0 = -p_row[0];
                        let t = ((out_row[0] - np0 * next) - np0 * out_hi_y[0]) - np0 * out_hi_z[0];
                        out_row[0] = t * p_row[0];
                    }
                } else {
                    let mut next = 0.0;
                    for i in (0..nx).rev() {
                        let c = row + i;
                        let np = -p_row[i];
                        let mut t = out[c];
                        if i + 1 < nx {
                            t -= np * next;
                        }
                        if j + 1 < ny {
                            t -= np * out[c + s1];
                        }
                        if k + 1 < nz {
                            t -= np * out[c + s2];
                        }
                        next = t * p_row[i];
                        out[c] = next;
                    }
                }
            }
        }
    }

    /// MIC(0) forward/backward sweeps for general non-periodic grids using
    /// regular index strides without indirection tables.
    #[inline]
    fn precondition_non_periodic(&self, r: &[f64], out: &mut [f64]) {
        let cells = self.diag.len();
        let s1 = self.dims[0];
        let s2 = self.dims[0] * self.dims[1];
        let has_z = self.dims[2] > 1;
        let l0 = &self.l_coeff[0];
        let l1 = &self.l_coeff[1];
        let l2 = &self.l_coeff[2];
        let precon = &self.precon;
        let diag = &self.diag;
        for c in 0..cells {
            if diag[c] == 0.0 {
                out[c] = 0.0;
                continue;
            }
            let mut t = r[c];
            if c >= 1 {
                let lc = l0[c - 1];
                if lc != 0.0 {
                    t -= lc * out[c - 1];
                }
            }
            if c >= s1 {
                let lc = l1[c - s1];
                if lc != 0.0 {
                    t -= lc * out[c - s1];
                }
            }
            if has_z && c >= s2 {
                let lc = l2[c - s2];
                if lc != 0.0 {
                    t -= lc * out[c - s2];
                }
            }
            out[c] = t * precon[c];
        }
        for c in (0..cells).rev() {
            if diag[c] == 0.0 {
                continue;
            }
            let mut t = out[c];
            if c + 1 < cells {
                let lc = l0[c];
                if lc != 0.0 {
                    t -= lc * out[c + 1];
                }
            }
            if c + s1 < cells {
                let lc = l1[c];
                if lc != 0.0 {
                    t -= lc * out[c + s1];
                }
            }
            if has_z && c + s2 < cells {
                let lc = l2[c];
                if lc != 0.0 {
                    t -= lc * out[c + s2];
                }
            }
            out[c] = t * precon[c];
        }
    }

    /// Lazily builds a [`MultigridHierarchy`] when `project_with_preconditioner`
    /// requests multigrid on a system assembled for MIC(0).
    fn build_fallback_multigrid(&self, grid: &Grid) -> MultigridHierarchy {
        let has_air = self
            .diag
            .iter()
            .enumerate()
            .any(|(c, &d)| d == 0.0 && !grid.solids()[c]);
        let liquid_mask: Option<Vec<bool>> =
            has_air.then(|| self.diag.iter().map(|&d| d > 0.0).collect());
        MultigridHierarchy::build(grid, &self.diag, &self.plus, liquid_mask.as_deref())
    }

    /// Lazily factors a MIC(0) copy when `project_with_preconditioner` requests
    /// MIC(0) on a system assembled for multigrid.
    fn build_fallback_mic0(&self) -> PressureSystem {
        let mut mic = self.clone();
        let cells = mic.diag.len();
        mic.precon = vec![0.0; cells];
        mic.l_coeff = [vec![0.0; cells], vec![0.0; cells], vec![0.0; cells]];
        mic.build_preconditioner();
        mic
    }

    /// Original scalar reference twin of [`Self::precondition`], used by
    /// bit-identity tests and SIMD-vs-scalar projection benchmarks.
    pub fn precondition_scalar(&self, r: &[f64], out: &mut [f64]) {
        let cells = self.diag.len();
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

/// Adds `coeff * nb` to `acc` only on lanes where `coeff != 0.0`, preserving
/// IEEE-754 signed-zero bits by adding `-0.0` on skipped lanes.
#[inline(always)]
fn add_if_nonzero(acc: F64x2, coeff: F64x2, nb: F64x2, zero: F64x2, neg_zero: F64x2) -> F64x2 {
    acc + F64x2::select(coeff.ne(zero), coeff * nb, neg_zero)
}

/// Builds the Poisson right-hand side `b = -h² (∇·u - sources)` using [`F64x2`].
fn build_rhs_simd(
    grid: &Grid,
    system: &PressureSystem,
    u: &[Vec<f64>; 3],
    sources: &[f64],
    h: f64,
) -> Vec<f64> {
    let cells = grid.cell_count();
    let [nx, ny, nz] = grid.dims();
    let mut b = vec![0.0; cells];
    let scale_rhs = F64x2::splat(-h * h);
    let hv = F64x2::splat(h);
    let zero = F64x2::splat(0.0);
    let act0 = grid.active(0);
    let act1 = grid.active(1);
    let act2 = grid.active(2);
    let d0 = grid.face_dims(0);
    let d1 = grid.face_dims(1);
    let d2 = grid.face_dims(2);
    let solids = grid.solids();
    for k in 0..nz {
        for j in 0..ny {
            let row_c = nx * (j + ny * k);
            let row_f0 = d0[0] * (j + d0[1] * k);
            let row_f1 = d1[0] * (j + d1[1] * k);
            let row_f2 = d2[0] * (j + d2[1] * k);
            let mut i = 0;
            while i + 2 <= nx {
                let c = row_c + i;
                let dv = F64x2::load(&system.diag[c..]);
                let active_mask = dv.ne(zero)
                    & simbiguity_math::simd::Mask64x2::from_bools([!solids[c], !solids[c + 1]]);
                if active_mask.any() {
                    let mut div = zero;
                    if act0 {
                        let f = row_f0 + i;
                        div += F64x2::load(&u[0][f + 1..]) - F64x2::load(&u[0][f..]);
                    }
                    if act1 {
                        let f = row_f1 + i;
                        div += F64x2::load(&u[1][f + d1[0]..]) - F64x2::load(&u[1][f..]);
                    }
                    if act2 {
                        let f = row_f2 + i;
                        div += F64x2::load(&u[2][f + d2[0] * d2[1]..]) - F64x2::load(&u[2][f..]);
                    }
                    div /= hv;
                    let w0 = sources.get(c).copied().unwrap_or(0.0);
                    let w1 = sources.get(c + 1).copied().unwrap_or(0.0);
                    let rhs = scale_rhs * (div - F64x2::new(w0, w1));
                    F64x2::select(active_mask, rhs, zero).store(&mut b[c..c + 2]);
                }
                i += 2;
            }
            while i < nx {
                let c = row_c + i;
                if system.diag[c] != 0.0 && !solids[c] {
                    let wanted = sources.get(c).copied().unwrap_or(0.0);
                    b[c] = -h * h * (cell_divergence(grid, u, c) - wanted);
                }
                i += 1;
            }
        }
    }
    b
}

/// Removes the mean from `b` on singular systems and zeroes `phi` in unsolved
/// cells so both SIMD and scalar projections share identical solver inputs.
fn prepare_solve_inputs(system: &PressureSystem, b: &mut [f64], phi: &mut [f64]) {
    let cells = b.len();
    if system.singular {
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
    project_with_preconditioner(
        grid,
        system,
        u,
        phi,
        sources,
        system.preconditioner,
        tolerance,
        max_iterations,
    )
}

/// Like [`project_with_sources`], explicitly selecting which
/// [`Preconditioner`] conjugate gradient uses.
#[allow(clippy::too_many_arguments)]
pub fn project_with_preconditioner(
    grid: &Grid,
    system: &PressureSystem,
    u: &mut [Vec<f64>; 3],
    phi: &mut [f64],
    sources: &[f64],
    preconditioner: Preconditioner,
    tolerance: f64,
    max_iterations: u32,
) -> SolveStats {
    let h = grid.spacing();
    let mut b = build_rhs_simd(grid, system, u, sources, h);
    prepare_solve_inputs(system, &mut b, phi);
    let owned_mg;
    let owned_mic;
    let scratch_cell;
    let stats = match preconditioner {
        Preconditioner::Multigrid => {
            let mg = if let Some(existing) = &system.multigrid {
                existing
            } else {
                owned_mg = system.build_fallback_multigrid(grid);
                &owned_mg
            };
            scratch_cell = RefCell::new(mg.new_scratch());
            let apply_fn: &dyn Fn(&[f64], &mut [f64]) = &|x, out| system.apply(x, out);
            let precon_fn: &dyn Fn(&[f64], &mut [f64]) =
                &|r, out| mg.v_cycle(r, out, &mut scratch_cell.borrow_mut());
            conjugate_gradient(
                apply_fn,
                precon_fn,
                &b,
                phi,
                tolerance * h * h,
                max_iterations,
            )
        }
        Preconditioner::Mic0 => {
            let mic_sys = if system.precon.is_empty() {
                owned_mic = system.build_fallback_mic0();
                &owned_mic
            } else {
                system
            };
            let apply_fn: &dyn Fn(&[f64], &mut [f64]) = &|x, out| mic_sys.apply(x, out);
            let precon_fn: &dyn Fn(&[f64], &mut [f64]) =
                &|r, out| mic_sys.precondition_mic0(r, out);
            conjugate_gradient(
                apply_fn,
                precon_fn,
                &b,
                phi,
                tolerance * h * h,
                max_iterations,
            )
        }
    };
    subtract_gradient(grid, system, u, phi, h);
    SolveStats {
        residual: stats.residual / (h * h),
        ..stats
    }
}

/// Scalar reference twin of [`project_with_sources`], used by determinism
/// tests and SIMD-vs-scalar benchmarks.
pub fn project_with_sources_scalar(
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
    prepare_solve_inputs(system, &mut b, phi);
    let stats = cg::conjugate_gradient_scalar(
        |x, out| system.apply_scalar(x, out),
        |r, out| system.precondition_scalar(r, out),
        &b,
        phi,
        tolerance * h * h,
        max_iterations,
    );
    let n = grid.dims();
    for (a, field) in u.iter_mut().enumerate() {
        if !grid.active(a) {
            continue;
        }
        let kinds = grid.face_kinds(a);
        let d = grid.face_dims(a);
        let scales = &system.scale[a];
        for k in 0..d[2] {
            for j in 0..d[1] {
                for i in 0..d[0] {
                    let f = grid.face(a, i, j, k);
                    subtract_face_scalar(grid, a, [i, j, k], n, f, kinds, scales, phi, field, h);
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

/// Subtracts `∇φ` across a single face if it is free.
#[allow(clippy::too_many_arguments)]
#[inline]
fn subtract_face_scalar(
    grid: &Grid,
    a: usize,
    ijk: [usize; 3],
    n: [usize; 3],
    f: usize,
    kinds: &[Face],
    scales: &[f64],
    phi: &[f64],
    field: &mut [f64],
    h: f64,
) {
    if kinds[f] != Face::Free {
        return;
    }
    let (lo, hi) = face_cells(grid, a, ijk, n);
    let plo = lo.map_or(0.0, |q| phi[grid.cell(q[0], q[1], q[2])]);
    let phi_v = hi.map_or(0.0, |q| phi[grid.cell(q[0], q[1], q[2])]);
    let steeper = scales.get(f).copied().unwrap_or(1.0);
    field[f] -= steeper * (phi_v - plo) / h;
}

/// Vectorised `∇φ` subtraction along one interior row `(j, k)` of axis `a`.
#[allow(clippy::too_many_arguments)]
#[inline]
fn subtract_gradient_interior_row(
    grid: &Grid,
    a: usize,
    j: usize,
    k: usize,
    n: [usize; 3],
    d: [usize; 3],
    kinds: &[Face],
    scales: &[f64],
    phi: &[f64],
    field: &mut [f64],
    h: f64,
) {
    let [nx, ny, _nz] = n;
    let hv = F64x2::splat(h);
    let one = F64x2::splat(1.0);
    let has_scales = !scales.is_empty();
    let row_f = d[0] * (j + d[1] * k);
    let i_lo = usize::from(a == 0);
    let i_hi = if a == 0 { n[0] } else { d[0] };
    for i in 0..i_lo {
        subtract_face_scalar(
            grid,
            a,
            [i, j, k],
            n,
            row_f + i,
            kinds,
            scales,
            phi,
            field,
            h,
        );
    }
    let c_hi_row = nx * (j + ny * k);
    let c_lo_row = match a {
        0 => c_hi_row,
        1 => nx * ((j - 1) + ny * k),
        _ => nx * (j + ny * (k - 1)),
    };
    let mut i = i_lo;
    while i + 2 <= i_hi {
        let f = row_f + i;
        if kinds[f] == Face::Free && kinds[f + 1] == Face::Free {
            let c_hi = c_hi_row + i;
            let c_lo = if a == 0 {
                c_lo_row + i - 1
            } else {
                c_lo_row + i
            };
            let diff = F64x2::load(&phi[c_hi..]) - F64x2::load(&phi[c_lo..]);
            let steeper = if has_scales {
                F64x2::load(&scales[f..])
            } else {
                one
            };
            let cur = F64x2::load(&field[f..]);
            (cur - (steeper * diff) / hv).store(&mut field[f..f + 2]);
        } else {
            for off in 0..2 {
                let ff = f + off;
                if kinds[ff] == Face::Free {
                    let c_hi = c_hi_row + i + off;
                    let c_lo = if a == 0 {
                        c_lo_row + i + off - 1
                    } else {
                        c_lo_row + i + off
                    };
                    let steeper = scales.get(ff).copied().unwrap_or(1.0);
                    field[ff] -= steeper * (phi[c_hi] - phi[c_lo]) / h;
                }
            }
        }
        i += 2;
    }
    while i < d[0] {
        subtract_face_scalar(
            grid,
            a,
            [i, j, k],
            n,
            row_f + i,
            kinds,
            scales,
            phi,
            field,
            h,
        );
        i += 1;
    }
}

/// Subtracts `∇φ` across every free face, vectorising interior rows with
/// [`F64x2`] and matching the scalar loop bit for bit.
fn subtract_gradient(
    grid: &Grid,
    system: &PressureSystem,
    u: &mut [Vec<f64>; 3],
    phi: &[f64],
    h: f64,
) {
    let n = grid.dims();
    for (a, field) in u.iter_mut().enumerate() {
        if !grid.active(a) {
            continue;
        }
        let kinds = grid.face_kinds(a);
        let d = grid.face_dims(a);
        let scales = &system.scale[a];
        for k in 0..d[2] {
            for j in 0..d[1] {
                let interior_jk = match a {
                    0 => true,
                    1 => j > 0 && j < n[1],
                    _ => k > 0 && k < n[2],
                };
                if interior_jk {
                    subtract_gradient_interior_row(
                        grid, a, j, k, n, d, kinds, scales, phi, field, h,
                    );
                } else {
                    let row_f = d[0] * (j + d[1] * k);
                    for i in 0..d[0] {
                        subtract_face_scalar(
                            grid,
                            a,
                            [i, j, k],
                            n,
                            row_f + i,
                            kinds,
                            scales,
                            phi,
                            field,
                            h,
                        );
                    }
                }
            }
        }
        grid.impose(a, field);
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
}
