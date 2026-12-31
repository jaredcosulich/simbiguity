//! Implicit diffusion: viscosity for velocity, spreading for smoke.
//!
//! Diffusion evens things out: momentum leaks from fast fluid to slow
//! (viscosity, `ν`), smoke spreads from thick to thin (`κ`). Both obey
//! `∂q/∂t = ν·∇²q`.
//!
//! Stepping that **explicitly** (`q += dt·ν·∇²q`) is only stable while
//! `ν·dt/h²` stays below about 1/6 in 3D, which syrupy fluids on fine grids
//! break at once. Stam's stable-fluids method steps it **implicitly**
//! instead: it asks which `q_new` would, diffused *backwards* by one step,
//! give back today's `q`,
//!
//! ```text
//! (I − ν·dt·∇²) q_new = q
//! ```
//!
//! That system is symmetric and positive definite, so it is solved by the
//! same conjugate gradient as the pressure, and it is stable for any step.
//!
//! The boundary conditions are built into the matrix:
//! * a **fixed** neighbour (a face beside a wall or solid) is a known value
//!   and moves to the right-hand side;
//! * across a **wall** side, the fluid sticks ("no slip"): an imaginary
//!   ghost value `−q` beyond the wall makes the velocity zero exactly at it;
//!   a **sliding** wall at tangential velocity `U` uses ghost `2U − q`;
//! * across an **open** side the fluid slides freely (zero gradient);
//! * a **periodic** side wraps to the opposite one.

use alloc::vec;
use alloc::vec::Vec;

use crate::grid::{Boundary, Face, Grid};
use crate::poisson::{conjugate_gradient_with_scratch, CgScratch, SolveStats};

/// Adds the ghost-cell viscous stencil contribution for velocity component `a`
/// at a tangential box boundary `side`: zero-gradient on [`Boundary::Open`],
/// ghost `2·U − q` on [`Boundary::Sliding`], and no-slip ghost `−q` on solid
/// walls and inflows.
fn apply_tangential_boundary(
    side: Boundary,
    a: usize,
    c: f64,
    diag: &mut f64,
    fixed_rhs: &mut f64,
) {
    match side {
        Boundary::Open => {}
        Boundary::Sliding(vel) => {
            *diag += 2.0 * c;
            *fixed_rhs += 2.0 * c * vel[a];
        }
        Boundary::Wall | Boundary::Inflow(_) | Boundary::Periodic => {
            *diag += 2.0 * c;
        }
    }
}

/// A symmetric system `A x = b` with at most six off-diagonal entries per
/// row, stored in flat CSR arrays so the solve sweeps contiguously in cache.
#[derive(Debug, Clone)]
pub struct Stencil {
    diag: Vec<f64>,
    inv_diag: Vec<f64>,
    /// Shared off-diagonal coefficient (`-c`).
    neg_c: f64,
    /// Start index into `off_cols` for each row (`len = rows + 1`).
    off_starts: Vec<u32>,
    /// Flat off-diagonal column indices across all rows.
    off_cols: Vec<u32>,
    /// The part of `b` coming from fixed neighbours.
    fixed_rhs: Vec<f64>,
    /// Rows that are not solved (held at their current value).
    held: Vec<bool>,
    cg_scratch: core::cell::RefCell<CgScratch>,
    b_scratch: core::cell::RefCell<Vec<f64>>,
}

impl PartialEq for Stencil {
    fn eq(&self, other: &Self) -> bool {
        self.diag == other.diag
            && self.neg_c == other.neg_c
            && self.off_starts == other.off_starts
            && self.off_cols == other.off_cols
            && self.fixed_rhs == other.fixed_rhs
            && self.held == other.held
    }
}

impl Stencil {
    /// `out = A·x`.
    #[cfg_attr(target_arch = "wasm32", inline(never))]
    fn apply(&self, x: &[f64], out: &mut [f64]) {
        let cols = &self.off_cols;
        let starts = &self.off_starts;
        let neg_c = self.neg_c;
        for (r, o) in out.iter_mut().enumerate() {
            let mut s = self.diag[r] * x[r];
            let lo = starts[r] as usize;
            let hi = starts[r + 1] as usize;
            for &col in &cols[lo..hi] {
                s += neg_c * x[col as usize];
            }
            *o = s;
        }
    }

    /// Solves `A x = field + fixed` in place, starting from `field`.
    pub fn solve(&self, field: &mut [f64], tolerance: f64, max_iterations: u32) -> SolveStats {
        if self.neg_c == 0.0 {
            return SolveStats {
                iterations: 0,
                residual: 0.0,
                converged: true,
            };
        }
        let n = field.len();
        let mut b_guard = self.b_scratch.borrow_mut();
        b_guard[..n].copy_from_slice(field);
        let b = &mut b_guard[..n];
        for (r, bv) in b.iter_mut().enumerate() {
            if !self.held[r] {
                *bv += self.fixed_rhs[r];
            }
        }
        let mut cg = self.cg_scratch.borrow_mut();
        let inv_diag = &self.inv_diag;
        conjugate_gradient_with_scratch(
            |x, out| self.apply(x, out),
            |r, out| {
                for i in 0..r.len() {
                    out[i] = r[i] * inv_diag[i];
                }
            },
            b,
            field,
            tolerance,
            max_iterations,
            &mut cg,
        )
    }

    /// The implicit viscosity system for velocity component `a`, with
    /// `c = ν·dt/h²`.
    #[cfg_attr(target_arch = "wasm32", inline(never))]
    pub fn for_velocity(grid: &Grid, a: usize, c: f64) -> Stencil {
        let d = grid.face_dims(a);
        let n = grid.dims();
        let kinds = grid.face_kinds(a);
        let count = d[0] * d[1] * d[2];
        let mut diag = vec![1.0; count];
        let mut off_starts = Vec::with_capacity(count + 1);
        let mut off_cols = Vec::with_capacity(count * 6);
        let mut fixed_rhs = vec![0.0; count];
        let mut held = vec![true; count];
        let periodic_alias = grid.periodic(a);
        for f in 0..count {
            off_starts.push(off_cols.len() as u32);
            let ijk = grid.face_ijk(a, f);
            if kinds[f] != Face::Free || (periodic_alias && ijk[a] == n[a]) {
                continue;
            }
            held[f] = false;
            for b in 0..3 {
                if !grid.active(b) {
                    continue;
                }
                // Distinct samples along b: a periodic face axis has n.
                let len = if grid.periodic(b) { n[b] } else { d[b] };
                for step in [-1i64, 1] {
                    let pos = ijk[b] as i64 + step;
                    let mut q = ijk;
                    if pos >= 0 && (pos as usize) < len {
                        q[b] = pos as usize;
                    } else if grid.periodic(b) {
                        q[b] = (pos.rem_euclid(len as i64)) as usize;
                    } else if b == a {
                        // Beyond an open end face: zero gradient.
                        continue;
                    } else {
                        let side = grid.boundaries().axis(b)[usize::from(step > 0)];
                        apply_tangential_boundary(side, a, c, &mut diag[f], &mut fixed_rhs[f]);
                        continue;
                    }
                    let col = grid.face(a, q[0], q[1], q[2]);
                    diag[f] += c;
                    match kinds[col] {
                        Face::Free => {
                            off_cols.push(col as u32);
                        }
                        Face::Fixed(v) => fixed_rhs[f] += c * v,
                    }
                }
            }
        }
        off_starts.push(off_cols.len() as u32);
        let inv_diag = diag.iter().map(|&d| 1.0 / d).collect();
        Stencil {
            diag,
            inv_diag,
            neg_c: -c,
            off_starts,
            off_cols,
            fixed_rhs,
            held,
            cg_scratch: core::cell::RefCell::new(CgScratch::new(count)),
            b_scratch: core::cell::RefCell::new(vec![0.0; count]),
        }
    }

    /// The implicit diffusion system for a cell-centred scalar, with
    /// `c = κ·dt/h²`. Nothing diffuses into solids or out through walls.
    #[cfg_attr(target_arch = "wasm32", inline(never))]
    pub fn for_cells(grid: &Grid, c: f64) -> Stencil {
        let n = grid.dims();
        let count = grid.cell_count();
        let mut diag = vec![1.0; count];
        let mut off_starts = Vec::with_capacity(count + 1);
        let mut off_cols = Vec::with_capacity(count * 6);
        let fixed_rhs = vec![0.0; count];
        let mut held = vec![true; count];
        for cell in 0..count {
            off_starts.push(off_cols.len() as u32);
            let ijk = grid.cell_ijk(cell);
            if grid.is_solid(ijk) {
                continue;
            }
            held[cell] = false;
            for b in 0..3 {
                if !grid.active(b) {
                    continue;
                }
                for step in [-1i64, 1] {
                    let pos = ijk[b] as i64 + step;
                    let mut q = ijk;
                    if pos >= 0 && (pos as usize) < n[b] {
                        q[b] = pos as usize;
                    } else if grid.periodic(b) {
                        q[b] = (pos.rem_euclid(n[b] as i64)) as usize;
                    } else {
                        continue;
                    }
                    if grid.is_solid(q) {
                        continue;
                    }
                    diag[cell] += c;
                    off_cols.push(grid.cell(q[0], q[1], q[2]) as u32);
                }
            }
        }
        off_starts.push(off_cols.len() as u32);
        let inv_diag = diag.iter().map(|&d| 1.0 / d).collect();
        Stencil {
            diag,
            inv_diag,
            neg_c: -c,
            off_starts,
            off_cols,
            fixed_rhs,
            held,
            cg_scratch: core::cell::RefCell::new(CgScratch::new(count)),
            b_scratch: core::cell::RefCell::new(vec![0.0; count]),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::grid::Boundaries;

    /// With `c = 0` (no diffusion) the system is the identity: nothing
    /// changes.
    #[test]
    fn no_diffusion_leaves_a_field_alone() {
        let g = Grid::new(4, 4, 1, 0.1, Boundaries::closed()).expect("valid grid");
        let s = Stencil::for_cells(&g, 0.0);
        let mut q: Vec<f64> = (0..16).map(|c| c as f64).collect();
        let before = q.clone();
        s.solve(&mut q, 1e-12, 50);
        assert_eq!(q, before);
    }

    /// Smoke spreading in a sealed box only moves around: the total stays
    /// the same, while the peak drops as it shares itself with neighbours.
    #[test]
    fn spreading_conserves_the_total_and_lowers_the_peak() {
        let g = Grid::new(5, 5, 1, 0.1, Boundaries::closed()).expect("valid grid");
        let s = Stencil::for_cells(&g, 0.5);
        let mut q = vec![0.0; 25];
        q[g.cell(2, 2, 0)] = 1.0;
        let stats = s.solve(&mut q, 1e-13, 200);
        assert!(stats.converged);
        assert!((q.iter().sum::<f64>() - 1.0).abs() < 1e-10);
        assert!(q[g.cell(2, 2, 0)] < 1.0);
        assert!(q[g.cell(1, 2, 0)] > 0.0);
    }

    /// Hand-solved 1D implicit step: two cells, c = 1, values (1, 0). The
    /// system is [[2, −1], [−1, 2]]·x = (1, 0), so x = (2/3, 1/3): half
    /// way to even, and the total of 1 is kept.
    #[test]
    fn two_cells_share_by_the_implicit_formula() {
        let g = Grid::new(2, 2, 1, 1.0, Boundaries::closed()).expect("valid grid");
        let s = Stencil::for_cells(&g, 1.0);
        // Two rows that are identical in y behave as two cells in x.
        let mut q = vec![1.0, 0.0, 1.0, 0.0];
        s.solve(&mut q, 1e-14, 50);
        assert!((q[0] - 2.0 / 3.0).abs() < 1e-12);
        assert!((q[1] - 1.0 / 3.0).abs() < 1e-12);
    }

    /// Viscosity slows a lone fast face: its momentum leaks to its
    /// neighbours, so its speed falls but stays positive.
    #[test]
    fn viscosity_slows_a_fast_face() {
        let g = Grid::new(6, 6, 1, 0.1, Boundaries::closed()).expect("valid grid");
        let s = Stencil::for_velocity(&g, 0, 0.5);
        let mut u = vec![0.0; g.face_dims(0).iter().product()];
        let f = g.face(0, 3, 3, 0);
        u[f] = 1.0;
        s.solve(&mut u, 1e-13, 200);
        assert!(u[f] > 0.0 && u[f] < 1.0);
        assert!(u[g.face(0, 3, 4, 0)] > 0.0);
    }

    /// A sliding top lid over still fluid drags the first interior row in the
    /// lid's direction on a single implicit diffusion step, decaying with depth
    /// below the lid and flipping sign symmetrically when the lid reverses.
    #[test]
    fn sliding_lid_drags_adjacent_fluid_in_lid_direction() {
        let mut b_pos = Boundaries::closed();
        b_pos.y[1] = Boundary::Sliding([1.0, 0.0, 0.0]);
        let g_pos = Grid::new(8, 8, 1, 0.1, b_pos).expect("positive lid grid");
        let s_pos = Stencil::for_velocity(&g_pos, 0, 0.5);
        let mut u_pos = vec![0.0; g_pos.face_dims(0).iter().product()];
        let stats = s_pos.solve(&mut u_pos, 1e-13, 200);
        assert!(stats.converged);

        let top = u_pos[g_pos.face(0, 4, 7, 0)];
        let mid = u_pos[g_pos.face(0, 4, 6, 0)];
        let bot = u_pos[g_pos.face(0, 4, 0, 0)];
        assert!(top > 0.0 && top < 1.0, "top row dragged positively: {top}");
        assert!(top > mid && mid > bot && bot > 0.0);

        let mut b_neg = Boundaries::closed();
        b_neg.y[1] = Boundary::Sliding([-1.0, 0.0, 0.0]);
        let g_neg = Grid::new(8, 8, 1, 0.1, b_neg).expect("negative lid grid");
        let s_neg = Stencil::for_velocity(&g_neg, 0, 0.5);
        let mut u_neg = vec![0.0; g_neg.face_dims(0).iter().product()];
        s_neg.solve(&mut u_neg, 1e-13, 200);
        assert!((u_neg[g_neg.face(0, 4, 7, 0)] + top).abs() < 1e-12);
    }

    /// Directly verifies tangential ghost contributions across open, sliding,
    /// wall, inflow, and periodic boundary kinds.
    #[test]
    fn apply_tangential_boundary_covers_all_boundary_kinds() {
        let mut diag = 1.0;
        let mut rhs = 0.0;
        apply_tangential_boundary(Boundary::Open, 0, 0.5, &mut diag, &mut rhs);
        assert_eq!(diag, 1.0);
        assert_eq!(rhs, 0.0);

        apply_tangential_boundary(
            Boundary::Sliding([2.0, -3.0, 0.0]),
            0,
            0.5,
            &mut diag,
            &mut rhs,
        );
        assert!((diag - 2.0).abs() < 1e-12);
        assert!((rhs - 2.0).abs() < 1e-12);

        apply_tangential_boundary(Boundary::Wall, 0, 0.5, &mut diag, &mut rhs);
        assert!((diag - 3.0).abs() < 1e-12);
        assert!((rhs - 2.0).abs() < 1e-12);

        apply_tangential_boundary(Boundary::Inflow(1.0), 0, 0.25, &mut diag, &mut rhs);
        assert!((diag - 3.5).abs() < 1e-12);

        apply_tangential_boundary(Boundary::Periodic, 0, 0.25, &mut diag, &mut rhs);
        assert!((diag - 4.0).abs() < 1e-12);
    }
}
