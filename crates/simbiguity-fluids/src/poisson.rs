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

/// "No neighbour" in the precomputed index tables.
const NONE: u32 = u32::MAX;

/// How a solve went: shown to learners and checked by tests.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct SolveStats {
    /// Iterations used.
    pub iterations: u32,
    /// The largest remaining residual (for the pressure solve, the largest
    /// leftover divergence in any cell, in 1/s).
    pub residual: f64,
    /// Whether the residual reached the tolerance.
    pub converged: bool,
}

/// Solves `A x = b` for a symmetric positive (semi-)definite `A` given only
/// as a product `apply(x, out)` (out = A·x), with preconditioner
/// `precondition(r, out)` (out ≈ A⁻¹·r). `x` holds the starting guess and
/// receives the answer. Stops when every component of the residual
/// `b − A·x` is within `tolerance`, or after `max_iterations`.
///
/// This is the textbook preconditioned conjugate gradient (Shewchuk, *An
/// Introduction to the Conjugate Gradient Method Without the Agonizing
/// Pain*, 1994, §B3). Each iteration walks along a search direction that is
/// "conjugate" (A-orthogonal) to all previous ones, so in exact arithmetic
/// it never undoes earlier progress.
pub fn conjugate_gradient(
    apply: impl Fn(&[f64], &mut [f64]),
    precondition: impl Fn(&[f64], &mut [f64]),
    b: &[f64],
    x: &mut [f64],
    tolerance: f64,
    max_iterations: u32,
) -> SolveStats {
    let n = b.len();
    let mut r = vec![0.0; n];
    apply(x, &mut r);
    for (ri, bi) in r.iter_mut().zip(b) {
        *ri = bi - *ri;
    }
    let mut residual = max_abs(&r);
    if residual <= tolerance {
        return SolveStats {
            iterations: 0,
            residual,
            converged: true,
        };
    }
    let mut z = vec![0.0; n];
    precondition(&r, &mut z);
    let mut s = z.clone();
    let mut sigma = dot(&z, &r);
    let mut q = vec![0.0; n];
    for it in 1..=max_iterations {
        apply(&s, &mut q);
        let sq = dot(&s, &q);
        if sq.is_nan() || sq <= 0.0 {
            // The direction carries no energy: nothing more to gain.
            return SolveStats {
                iterations: it,
                residual,
                converged: residual <= tolerance,
            };
        }
        let alpha = sigma / sq;
        for i in 0..n {
            x[i] += alpha * s[i];
            r[i] -= alpha * q[i];
        }
        residual = max_abs(&r);
        if residual <= tolerance {
            return SolveStats {
                iterations: it,
                residual,
                converged: true,
            };
        }
        precondition(&r, &mut z);
        let sigma_new = dot(&z, &r);
        let beta = sigma_new / sigma;
        sigma = sigma_new;
        for i in 0..n {
            s[i] = z[i] + beta * s[i];
        }
    }
    SolveStats {
        iterations: max_iterations,
        residual,
        converged: false,
    }
}

/// The dot product `a·b`, summed in a fixed order (so it is deterministic).
pub(crate) fn dot(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

/// The largest absolute entry.
pub(crate) fn max_abs(a: &[f64]) -> f64 {
    a.iter().fold(0.0, |m, v| m.max(float::abs(*v)))
}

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
}

impl PressureSystem {
    /// Assembles the system from the grid's faces.
    pub fn new(grid: &Grid) -> PressureSystem {
        let cells = grid.cell_count();
        let n = grid.dims();
        let mut diag = vec![0.0; cells];
        let mut plus = [vec![0.0; cells], vec![0.0; cells], vec![0.0; cells]];
        let mut open = false;
        for c in 0..cells {
            let ijk = grid.cell_ijk(c);
            if grid.is_solid(ijk) {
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
                    if kinds[grid.face(a, f[0], f[1], f[2])] != Face::Free {
                        continue;
                    }
                    diag[c] += 1.0;
                    let at_edge = (side == 0 && ijk[a] == 0) || (side == 1 && ijk[a] == n[a] - 1);
                    if at_edge && !grid.periodic(a) {
                        // A free face on the box's edge is an open side:
                        // the neighbour is still air at φ = 0.
                        open = true;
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
    let h = grid.spacing();
    let cells = grid.cell_count();
    let mut b: Vec<f64> = (0..cells)
        .map(|c| -h * h * cell_divergence(grid, u, c))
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
                    field[f] -= (side(hi) - side(lo)) / h;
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
    use super::*;
    use crate::grid::{Boundaries, Boundary};

    /// The textbook 3 × 3 system with tridiagonal (−1, 2, −1) matrix and
    /// right-hand side (1, 0, 1): every x = 1 satisfies it (2 − 1 = 1,
    /// −1 + 2 − 1 = 0). Conjugate gradient on n unknowns finishes in at
    /// most n steps, here within 3.
    #[test]
    fn conjugate_gradient_solves_a_small_system_in_n_steps() {
        let apply = |x: &[f64], out: &mut [f64]| {
            out[0] = 2.0 * x[0] - x[1];
            out[1] = -x[0] + 2.0 * x[1] - x[2];
            out[2] = -x[1] + 2.0 * x[2];
        };
        let identity = |r: &[f64], out: &mut [f64]| out.copy_from_slice(r);
        let mut x = [0.0; 3];
        let stats = conjugate_gradient(apply, identity, &[1.0, 0.0, 1.0], &mut x, 1e-12, 50);
        assert!(stats.converged);
        assert!(stats.iterations <= 3);
        for v in x {
            assert!((v - 1.0).abs() < 1e-12);
        }
    }

    /// Starting from the exact answer, there is nothing to do: zero
    /// iterations, which is why warm-starting from last step's pressure pays.
    #[test]
    fn conjugate_gradient_stops_at_once_on_the_answer() {
        let apply = |x: &[f64], out: &mut [f64]| out.copy_from_slice(x);
        let identity = |r: &[f64], out: &mut [f64]| out.copy_from_slice(r);
        let mut x = [4.0, 5.0];
        let stats = conjugate_gradient(apply, identity, &[4.0, 5.0], &mut x, 1e-12, 50);
        assert_eq!(stats.iterations, 0);
        assert!(stats.converged);
    }

    /// Given too few iterations, the solver says it did not converge
    /// rather than pretending.
    #[test]
    fn conjugate_gradient_reports_running_out_of_iterations() {
        let apply = |x: &[f64], out: &mut [f64]| {
            for i in 0..x.len() {
                let l = if i > 0 { x[i - 1] } else { 0.0 };
                let r = if i + 1 < x.len() { x[i + 1] } else { 0.0 };
                out[i] = 2.0 * x[i] - l - r;
            }
        };
        let identity = |r: &[f64], out: &mut [f64]| out.copy_from_slice(r);
        let mut x = [0.0; 10];
        let stats = conjugate_gradient(apply, identity, &[1.0; 10], &mut x, 1e-14, 2);
        assert!(!stats.converged);
        assert_eq!(stats.iterations, 2);
    }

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
}
