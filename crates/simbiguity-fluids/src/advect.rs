//! Advection: carrying things along with the flow.
//!
//! Smoke, heat and velocity itself all ride the moving air. Stam's
//! **semi-Lagrangian** trick: instead of pushing each value forward (which
//! can overshoot and blow up at large steps), stand at each sample point,
//! trace *backwards* along the flow for one step, and pick up whatever was
//! there. The new value is always an interpolation of old ones, so nothing
//! can grow: stable at any time step, at the price of a little blurring.

use alloc::vec::Vec;

use crate::grid::Grid;

/// Where face `ijk` of component `a` sits, metres.
pub fn face_position(grid: &Grid, a: usize, ijk: [usize; 3]) -> [f64; 3] {
    let h = grid.spacing();
    let mut p = [0.0; 3];
    for b in 0..3 {
        let offset = if b == a { 0.0 } else { 0.5 };
        p[b] = (ijk[b] as f64 + offset) * h;
    }
    p
}

/// A smooth weight: 1 at `centre`, falling to 0 at `radius`.
pub(crate) fn falloff(p: [f64; 3], centre: [f64; 3], radius: f64) -> f64 {
    let d2: f64 = (0..3)
        .map(|a| (p[a] - centre[a]) * (p[a] - centre[a]))
        .sum();
    let r2 = radius * radius;
    if d2 >= r2 {
        0.0
    } else {
        let x = 1.0 - d2 / r2;
        x * x
    }
}

/// Traces back from `p` for one step along `u`, with a midpoint (second
/// order Runge–Kutta) step: look up the velocity half a step back, then
/// take the whole step with it.
fn backtrace(grid: &Grid, u: &[Vec<f64>; 3], p: [f64; 3], dt: f64) -> [f64; 3] {
    let v0 = grid.velocity_at(u, p);
    let mid = [
        p[0] - 0.5 * dt * v0[0],
        p[1] - 0.5 * dt * v0[1],
        p[2] - 0.5 * dt * v0[2],
    ];
    let v1 = grid.velocity_at(u, mid);
    [p[0] - dt * v1[0], p[1] - dt * v1[1], p[2] - dt * v1[2]]
}

/// Semi-Lagrangian advection of a cell-centred field `q` by flow `u`:
/// each cell takes the value found one step upstream.
pub fn advect(grid: &Grid, u: &[Vec<f64>; 3], q: &[f64], dt: f64) -> Vec<f64> {
    (0..grid.cell_count())
        .map(|c| {
            let ijk = grid.cell_ijk(c);
            if grid.is_solid(ijk) {
                return q[c];
            }
            let from = backtrace(grid, u, grid.cell_centre(ijk), dt);
            grid.sample_cell(q, from)
        })
        .collect()
}

/// [`advect`] for two cell-centred fields at once (smoke and heat ride the
/// same flow), sharing each cell's backtrace.
pub fn advect_pair(grid: &Grid, u: &[Vec<f64>; 3], q: [&[f64]; 2], dt: f64) -> [Vec<f64>; 2] {
    let cells = grid.cell_count();
    let mut out = [Vec::with_capacity(cells), Vec::with_capacity(cells)];
    for c in 0..cells {
        let ijk = grid.cell_ijk(c);
        if grid.is_solid(ijk) {
            out[0].push(q[0][c]);
            out[1].push(q[1][c]);
            continue;
        }
        let from = backtrace(grid, u, grid.cell_centre(ijk), dt);
        out[0].push(grid.sample_cell(q[0], from));
        out[1].push(grid.sample_cell(q[1], from));
    }
    out
}

/// Semi-Lagrangian advection of velocity component `a` by flow `u`
/// (velocity carries itself: the `(u·∇)u` term).
pub fn advect_faces(grid: &Grid, u: &[Vec<f64>; 3], a: usize, dt: f64) -> Vec<f64> {
    let d = grid.face_dims(a);
    (0..d[0] * d[1] * d[2])
        .map(|f| {
            let p = face_position(grid, a, grid.face_ijk(a, f));
            let from = backtrace(grid, u, p, dt);
            grid.sample_face(a, &u[a], from)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::grid::{Boundaries, Boundary};
    use alloc::vec;

    /// A 2D grid of `nx × ny` 1 m cells that wraps around in both
    /// directions, so nothing is lost at the edges.
    fn wrapped(nx: usize, ny: usize) -> Grid {
        let mut b = Boundaries::closed();
        b.x = [Boundary::Periodic; 2];
        b.y = [Boundary::Periodic; 2];
        Grid::new(nx, ny, 1, 1.0, b).expect("valid grid")
    }

    /// A flow of `vx` everywhere along x on `g`.
    fn uniform(g: &Grid, vx: f64) -> [Vec<f64>; 3] {
        [
            vec![vx; g.face_dims(0).iter().product()],
            vec![0.0; g.face_dims(1).iter().product()],
            vec![0.0; g.face_dims(2).iter().product()],
        ]
    }

    /// Face (2, 3, 0) of the x velocity sits on the left edge of cell
    /// (2, 3): x = 2 h, but halfway up the cell in y and z.
    #[test]
    fn face_position_sits_on_the_cell_edge() {
        let g = Grid::new(4, 4, 1, 0.5, Boundaries::closed()).expect("valid grid");
        assert_eq!(face_position(&g, 0, [2, 3, 0]), [1.0, 1.75, 0.25]);
        assert_eq!(face_position(&g, 1, [2, 3, 0]), [1.25, 1.5, 0.25]);
    }

    /// The falloff weight is 1 at the centre, (1 − ¼)² = 0.5625 halfway
    /// out, and exactly 0 at and beyond the radius.
    #[test]
    fn falloff_fades_from_one_to_zero() {
        let c = [0.0; 3];
        assert_eq!(falloff(c, c, 2.0), 1.0);
        assert_eq!(falloff([1.0, 0.0, 0.0], c, 2.0), 0.5625);
        assert_eq!(falloff([2.0, 0.0, 0.0], c, 2.0), 0.0);
        assert_eq!(falloff([0.0, 3.0, 0.0], c, 2.0), 0.0);
    }

    /// A smoke field that is the same everywhere stays the same however
    /// the air moves: picking up "whatever was upstream" finds the same
    /// value.
    #[test]
    fn a_uniform_field_is_unchanged_by_advection() {
        let g = wrapped(6, 6);
        let u = uniform(&g, 0.7);
        let q = vec![3.0; g.cell_count()];
        assert!(advect(&g, &u, &q, 0.4).iter().all(|&v| v == 3.0));
    }

    /// Air moving right at 1 cell per second for 1 s moves a puff of smoke
    /// exactly one cell to the right: the backtrace lands on a cell centre,
    /// so there is no blurring at all.
    #[test]
    fn a_whole_cell_shift_moves_a_puff_exactly() {
        let g = wrapped(6, 4);
        let u = uniform(&g, 1.0);
        let mut q = vec![0.0; g.cell_count()];
        q[g.cell(2, 1, 0)] = 1.0;
        let moved = advect(&g, &u, &q, 1.0);
        assert_eq!(moved[g.cell(3, 1, 0)], 1.0);
        assert_eq!(moved[g.cell(2, 1, 0)], 0.0);
        assert_eq!(moved.iter().sum::<f64>(), 1.0);
    }

    /// Half a cell's shift splits the puff evenly between two cells: the
    /// blurring of linear interpolation, the cost of unconditional
    /// stability.
    #[test]
    fn a_half_cell_shift_splits_a_puff_in_two() {
        let g = wrapped(6, 4);
        let u = uniform(&g, 0.5);
        let mut q = vec![0.0; g.cell_count()];
        q[g.cell(2, 1, 0)] = 1.0;
        let moved = advect(&g, &u, &q, 1.0);
        assert!((moved[g.cell(2, 1, 0)] - 0.5).abs() < 1e-12);
        assert!((moved[g.cell(3, 1, 0)] - 0.5).abs() < 1e-12);
    }

    /// Advecting two fields together gives the same numbers as advecting
    /// each on its own: the shared backtrace is only a saving.
    #[test]
    fn advect_pair_matches_two_single_advections() {
        let g = wrapped(5, 5);
        let u = uniform(&g, 0.3);
        let a: Vec<f64> = (0..g.cell_count()).map(|c| c as f64).collect();
        let b: Vec<f64> = (0..g.cell_count()).map(|c| (c * c) as f64).collect();
        let [pa, pb] = advect_pair(&g, &u, [&a, &b], 0.7);
        assert_eq!(pa, advect(&g, &u, &a, 0.7));
        assert_eq!(pb, advect(&g, &u, &b, 0.7));
    }

    /// Solid cells are not fluid, so advection leaves their values alone.
    #[test]
    fn solid_cells_keep_their_values() {
        let mut g = wrapped(4, 4);
        g.set_solid([1, 1, 0], true).expect("in range");
        let u = uniform(&g, 0.0);
        let mut q = vec![0.0; g.cell_count()];
        q[g.cell(1, 1, 0)] = 9.0;
        assert_eq!(advect(&g, &u, &q, 1.0)[g.cell(1, 1, 0)], 9.0);
    }

    /// A steady uniform wind carries itself unchanged: `(u·∇)u` is zero
    /// when nothing varies.
    #[test]
    fn a_uniform_wind_carries_itself_unchanged() {
        let g = wrapped(4, 4);
        let u = uniform(&g, 0.8);
        assert!(advect_faces(&g, &u, 0, 0.5)
            .iter()
            .all(|&v| (v - 0.8).abs() < 1e-12));
    }
}
