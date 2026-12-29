//! Advection: carrying things along with the flow.
//!
//! Smoke, heat and velocity itself all ride the moving air. Stam's
//! **semi-Lagrangian** trick: instead of pushing each value forward (which
//! can overshoot and blow up at large steps), stand at each sample point,
//! trace *backwards* along the flow for one step, and pick up whatever was
//! there. The new value is always an interpolation of old ones, so nothing
//! can grow: stable at any time step, at the price of a little blurring.

use alloc::vec;
use alloc::vec::Vec;
use core::ops::Range;
use simbiguity_core::parallel::{
    parallel_for_chunks_mut, parallel_for_chunks_pair_mut, Chunks, Executor,
};
use simbiguity_math::F64x2;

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
#[cfg_attr(target_arch = "wasm32", inline(never))]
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

/// Finishes a 2D RK2 midpoint backtrace from known initial velocity `v0`,
/// skipping the first bilinear lookup when `v0` sits on grid nodes/faces.
#[cfg_attr(target_arch = "wasm32", inline(never))]
#[cfg_attr(not(target_arch = "wasm32"), inline)]
fn finish_backtrace_2d_x2(
    grid: &Grid,
    u: &[Vec<f64>; 3],
    p: [F64x2; 3],
    v0: [F64x2; 2],
    dt: f64,
) -> [F64x2; 3] {
    let zero = F64x2::splat(0.0);
    if (v0[0].eq(zero) & v0[1].eq(zero)).all() {
        return p;
    }
    let half_dt = F64x2::splat(0.5 * dt);
    let mid = [p[0] - half_dt * v0[0], p[1] - half_dt * v0[1]];
    let v1 = grid.velocity_xy_x2(u, mid);
    let dtv = F64x2::splat(dt);
    [p[0] - dtv * v1[0], p[1] - dtv * v1[1], p[2]]
}

/// Two-lane SIMD [`backtrace`], bit-identical to calling [`backtrace`] on each
/// lane independently.
#[cfg_attr(target_arch = "wasm32", inline(never))]
#[cfg_attr(not(target_arch = "wasm32"), inline)]
fn backtrace_x2(grid: &Grid, u: &[Vec<f64>; 3], p: [F64x2; 3], dt: f64) -> [F64x2; 3] {
    if grid.dims()[2] == 1 {
        let v0 = grid.velocity_xy_x2(u, [p[0], p[1]]);
        return finish_backtrace_2d_x2(grid, u, p, v0, dt);
    }
    let zero = F64x2::splat(0.0);
    let v0 = grid.velocity_at_x2(u, p);
    if (v0[0].eq(zero) & v0[1].eq(zero) & v0[2].eq(zero)).all() {
        return p;
    }
    let half_dt = F64x2::splat(0.5 * dt);
    let mid = [
        p[0] - half_dt * v0[0],
        p[1] - half_dt * v0[1],
        p[2] - half_dt * v0[2],
    ];
    let v1 = grid.velocity_at_x2(u, mid);
    let dtv = F64x2::splat(dt);
    [p[0] - dtv * v1[0], p[1] - dtv * v1[1], p[2] - dtv * v1[2]]
}

/// Advects a single cell `(ijk, c)` of `q`, leaving solid cells unchanged.
#[cfg_attr(target_arch = "wasm32", inline(never))]
#[cfg_attr(not(target_arch = "wasm32"), inline)]
fn advect_cell(
    grid: &Grid,
    u: &[Vec<f64>; 3],
    q: &[f64],
    solids: &[bool],
    ijk: [usize; 3],
    c: usize,
    dt: f64,
) -> f64 {
    if solids[c] {
        q[c]
    } else {
        let from = backtrace(grid, u, grid.cell_centre(ijk), dt);
        grid.sample_cell(q, from)
    }
}

/// Advects a single cell `(ijk, c)` of two cell-centred fields simultaneously.
#[cfg_attr(target_arch = "wasm32", inline(never))]
#[cfg_attr(not(target_arch = "wasm32"), inline)]
fn advect_pair_cell(
    grid: &Grid,
    u: &[Vec<f64>; 3],
    q: [&[f64]; 2],
    solids: &[bool],
    ijk: [usize; 3],
    c: usize,
    dt: f64,
) -> [f64; 2] {
    if solids[c] {
        [q[0][c], q[1][c]]
    } else {
        let from = backtrace(grid, u, grid.cell_centre(ijk), dt);
        [grid.sample_cell(q[0], from), grid.sample_cell(q[1], from)]
    }
}

/// Semi-Lagrangian advection of a cell-centred field `q` by flow `u`, writing
/// into preallocated slice `out` without allocating. Vectorised per row with
/// [`F64x2`] and bit-identical to [`advect_scalar`].
pub fn advect_into(grid: &Grid, u: &[Vec<f64>; 3], q: &[f64], dt: f64, out: &mut [f64]) {
    let [nx, ny, nz] = grid.dims();
    let h = grid.spacing();
    let solids = grid.solids();
    for k in 0..nz {
        let pz = F64x2::splat((k as f64 + 0.5) * h);
        for j in 0..ny {
            let py = F64x2::splat((j as f64 + 0.5) * h);
            let row = nx * (j + ny * k);
            let mut i = 0;
            while i + 2 <= nx {
                let c = row + i;
                let s0 = solids[c];
                let s1 = solids[c + 1];
                if s0 && s1 {
                    out[c] = q[c];
                    out[c + 1] = q[c + 1];
                } else if !s0 && !s1 {
                    let px = F64x2::new((i as f64 + 0.5) * h, ((i + 1) as f64 + 0.5) * h);
                    let from = backtrace_x2(grid, u, [px, py, pz], dt);
                    grid.sample_cell_x2(q, from).store(&mut out[c..c + 2]);
                } else {
                    for off in 0..2 {
                        out[c + off] =
                            advect_cell(grid, u, q, solids, [i + off, j, k], c + off, dt);
                    }
                }
                i += 2;
            }
            while i < nx {
                let c = row + i;
                out[c] = advect_cell(grid, u, q, solids, [i, j, k], c, dt);
                i += 1;
            }
        }
    }
}

/// Semi-Lagrangian advection of a cell-centred field `q` by flow `u`:
/// each cell takes the value found one step upstream. Vectorised per row with
/// [`F64x2`] and bit-identical to [`advect_scalar`].
pub fn advect(grid: &Grid, u: &[Vec<f64>; 3], q: &[f64], dt: f64) -> Vec<f64> {
    let mut out = vec![0.0; grid.cell_count()];
    advect_into(grid, u, q, dt, &mut out);
    out
}

/// Scalar reference twin of [`advect`].
pub fn advect_scalar(grid: &Grid, u: &[Vec<f64>; 3], q: &[f64], dt: f64) -> Vec<f64> {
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
/// same flow), sharing each cell's backtrace. Populates `out0` and `out1` in place without allocating.
pub fn advect_pair_into(
    grid: &Grid,
    u: &[Vec<f64>; 3],
    q: [&[f64]; 2],
    dt: f64,
    out0: &mut [f64],
    out1: &mut [f64],
) {
    let nz = grid.dims()[2];
    advect_pair_into_range(grid, u, q, dt, 0..nz, out0, out1);
}

/// Executor-driven twin of [`advect_pair_into`], splitting 3D grids into
/// disjoint z-slabs that match [`advect_pair_into`] bit for bit.
#[allow(clippy::too_many_arguments)]
pub fn advect_pair_into_on(
    exec: &dyn Executor,
    grid: &Grid,
    u: &[Vec<f64>; 3],
    q: [&[f64]; 2],
    dt: f64,
    out0: &mut [f64],
    out1: &mut [f64],
) {
    let [nx, ny, nz] = grid.dims();
    if exec.threads() <= 1 || nz <= 1 {
        advect_pair_into(grid, u, q, dt, out0, out1);
        return;
    }
    let s2 = nx * ny;
    let chunks = Chunks::for_len(nz, 4);
    parallel_for_chunks_pair_mut(
        exec,
        out0,
        out1,
        &chunks,
        s2,
        grid.cell_count(),
        |_, kr, d0, d1| {
            advect_pair_into_range(grid, u, q, dt, kr, d0, d1);
        },
    );
}

/// Evaluates [`advect_pair_into`] over z-planes `k_range`, writing into the
/// slab-local slices `out0` and `out1`.
fn advect_pair_into_range(
    grid: &Grid,
    u: &[Vec<f64>; 3],
    q: [&[f64]; 2],
    dt: f64,
    k_range: Range<usize>,
    out0: &mut [f64],
    out1: &mut [f64],
) {
    let [nx, ny, nz] = grid.dims();
    let h = grid.spacing();
    let solids = grid.solids();
    let base_cell = k_range.start * nx * ny;
    let fast_2d = nz == 1 && !grid.periodic(0) && !grid.periodic(1);
    let half = F64x2::splat(0.5);
    let uniform_q1 = q[1]
        .first()
        .copied()
        .filter(|&v| q[1].iter().all(|&x| x == v));
    if let Some(v1) = uniform_q1 {
        out1.fill(v1);
    }
    for k in k_range {
        let pz = F64x2::splat((k as f64 + 0.5) * h);
        for j in 0..ny {
            let py = F64x2::splat((j as f64 + 0.5) * h);
            let row = nx * (j + ny * k);
            let local_row = row - base_cell;
            let u0_row = j * (nx + 1);
            let u1_row0 = j * nx;
            let u1_row1 = (j + 1) * nx;
            let mut i = 0;
            while i + 2 <= nx {
                let c = row + i;
                let lc = local_row + i;
                let s0 = solids[c];
                let s1 = solids[c + 1];
                if s0 && s1 {
                    out0[lc] = q[0][c];
                    out0[lc + 1] = q[0][c + 1];
                    out1[lc] = q[1][c];
                    out1[lc + 1] = q[1][c + 1];
                } else if !s0 && !s1 {
                    let px = F64x2::new((i as f64 + 0.5) * h, ((i + 1) as f64 + 0.5) * h);
                    let from = if fast_2d {
                        let vx = half * F64x2::load(&u[0][u0_row + i..])
                            + half * F64x2::load(&u[0][u0_row + i + 1..]);
                        let vy = half * F64x2::load(&u[1][u1_row0 + i..])
                            + half * F64x2::load(&u[1][u1_row1 + i..]);
                        finish_backtrace_2d_x2(grid, u, [px, py, pz], [vx, vy], dt)
                    } else {
                        backtrace_x2(grid, u, [px, py, pz], dt)
                    };
                    if uniform_q1.is_some() {
                        grid.sample_cell_x2(q[0], from).store(&mut out0[lc..lc + 2]);
                    } else {
                        let [v0, v1] = grid.sample_cell_pair_x2(q[0], q[1], from);
                        v0.store(&mut out0[lc..lc + 2]);
                        v1.store(&mut out1[lc..lc + 2]);
                    }
                } else {
                    for off in 0..2 {
                        let [v0, v1] =
                            advect_pair_cell(grid, u, q, solids, [i + off, j, k], c + off, dt);
                        out0[lc + off] = v0;
                        out1[lc + off] = v1;
                    }
                }
                i += 2;
            }
            while i < nx {
                let c = row + i;
                let lc = local_row + i;
                let [v0, v1] = advect_pair_cell(grid, u, q, solids, [i, j, k], c, dt);
                out0[lc] = v0;
                out1[lc] = v1;
                i += 1;
            }
        }
    }
}

/// [`advect`] for two cell-centred fields at once (smoke and heat ride the
/// same flow), sharing each cell's backtrace. Vectorised per row with [`F64x2`]
/// and bit-identical to [`advect_pair_scalar`].
pub fn advect_pair(grid: &Grid, u: &[Vec<f64>; 3], q: [&[f64]; 2], dt: f64) -> [Vec<f64>; 2] {
    let cells = grid.cell_count();
    let mut out = [vec![0.0; cells], vec![0.0; cells]];
    let (out0, out1) = out.split_at_mut(1);
    advect_pair_into(grid, u, q, dt, &mut out0[0], &mut out1[0]);
    out
}

/// Scalar reference twin of [`advect_pair`].
pub fn advect_pair_scalar(
    grid: &Grid,
    u: &[Vec<f64>; 3],
    q: [&[f64]; 2],
    dt: f64,
) -> [Vec<f64>; 2] {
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

/// Semi-Lagrangian advection of velocity component `a` by flow `u`, populating `out` in place without allocating.
pub fn advect_faces_into(grid: &Grid, u: &[Vec<f64>; 3], a: usize, dt: f64, out: &mut [f64]) {
    let d = grid.face_dims(a);
    advect_faces_into_range(grid, u, a, dt, 0..d[2], out);
}

/// Executor-driven twin of [`advect_faces_into`], splitting 3D face grids into
/// disjoint z-slabs that match [`advect_faces_into`] bit for bit.
pub fn advect_faces_into_on(
    exec: &dyn Executor,
    grid: &Grid,
    u: &[Vec<f64>; 3],
    a: usize,
    dt: f64,
    out: &mut [f64],
) {
    let d = grid.face_dims(a);
    if exec.threads() <= 1 || d[2] <= 1 {
        advect_faces_into(grid, u, a, dt, out);
        return;
    }
    let plane = d[0] * d[1];
    let total = plane * d[2];
    let chunks = Chunks::for_len(d[2], 4);
    parallel_for_chunks_mut(
        exec,
        &mut out[..total],
        &chunks,
        plane,
        total,
        |_, kr, dst| {
            advect_faces_into_range(grid, u, a, dt, kr, dst);
        },
    );
}

/// Evaluates [`advect_faces_into`] over z-planes `k_range`, writing into `out`.
fn advect_faces_into_range(
    grid: &Grid,
    u: &[Vec<f64>; 3],
    a: usize,
    dt: f64,
    k_range: Range<usize>,
    out: &mut [f64],
) {
    let d = grid.face_dims(a);
    let [nx, ny, nz] = grid.dims();
    let h = grid.spacing();
    let ox = if a == 0 { 0.0 } else { 0.5 };
    let oy = if a == 1 { 0.0 } else { 0.5 };
    let oz = if a == 2 { 0.0 } else { 0.5 };
    let base_face = k_range.start * d[0] * d[1];
    let fast_2d = nz == 1 && !grid.periodic(0) && !grid.periodic(1);
    let qtr = F64x2::splat(0.25);
    for k in k_range {
        let pz = F64x2::splat((k as f64 + oz) * h);
        for j in 0..d[1] {
            let py = F64x2::splat((j as f64 + oy) * h);
            let row = d[0] * (j + d[1] * k);
            let local_row = row - base_face;
            let mut i = 0;
            while i + 2 <= d[0] {
                let lf = local_row + i;
                let px = F64x2::new((i as f64 + ox) * h, ((i + 1) as f64 + ox) * h);
                let from = if fast_2d && a == 0 && i >= 1 && i + 1 < nx {
                    let vx = F64x2::load(&u[0][row + i..]);
                    let r0 = j * nx + i;
                    let r1 = (j + 1) * nx + i;
                    let vy = qtr * F64x2::load(&u[1][r0 - 1..])
                        + qtr * F64x2::load(&u[1][r0..])
                        + qtr * F64x2::load(&u[1][r1 - 1..])
                        + qtr * F64x2::load(&u[1][r1..]);
                    finish_backtrace_2d_x2(grid, u, [px, py, pz], [vx, vy], dt)
                } else if fast_2d && a == 1 && j >= 1 && j < ny {
                    let vy = F64x2::load(&u[1][row + i..]);
                    let r0 = (j - 1) * (nx + 1) + i;
                    let r1 = j * (nx + 1) + i;
                    let vx = qtr * F64x2::load(&u[0][r0..])
                        + qtr * F64x2::load(&u[0][r0 + 1..])
                        + qtr * F64x2::load(&u[0][r1..])
                        + qtr * F64x2::load(&u[0][r1 + 1..]);
                    finish_backtrace_2d_x2(grid, u, [px, py, pz], [vx, vy], dt)
                } else {
                    backtrace_x2(grid, u, [px, py, pz], dt)
                };
                grid.sample_face_x2(a, &u[a], from)
                    .store(&mut out[lf..lf + 2]);
                i += 2;
            }
            while i < d[0] {
                let lf = local_row + i;
                let p = face_position(grid, a, [i, j, k]);
                let from = backtrace(grid, u, p, dt);
                out[lf] = grid.sample_face(a, &u[a], from);
                i += 1;
            }
        }
    }
}

/// Semi-Lagrangian advection of velocity component `a` by flow `u`
/// (velocity carries itself: the `(u·∇)u` term). Vectorised per row with
/// [`F64x2`] and bit-identical to [`advect_faces_scalar`].
pub fn advect_faces(grid: &Grid, u: &[Vec<f64>; 3], a: usize, dt: f64) -> Vec<f64> {
    let d = grid.face_dims(a);
    let mut out = vec![0.0; d[0] * d[1] * d[2]];
    advect_faces_into(grid, u, a, dt, &mut out);
    out
}

/// Scalar reference twin of [`advect_faces`].
pub fn advect_faces_scalar(grid: &Grid, u: &[Vec<f64>; 3], a: usize, dt: f64) -> Vec<f64> {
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

    /// Vectorised `advect`, `advect_pair` and `advect_faces` must match their
    /// scalar reference twins bit for bit on 3D grids with odd widths, adjacent
    /// solid pairs, mixed solid/fluid pairs and non-uniform velocities.
    #[test]
    fn simd_advection_matches_scalar_bit_for_bit() {
        let mut g = Grid::new(5, 4, 3, 0.25, Boundaries::closed()).expect("3d grid");
        g.set_solid([0, 1, 1], true).expect("solid pair 0");
        g.set_solid([1, 1, 1], true).expect("solid pair 1");
        g.set_solid([2, 2, 1], true).expect("mixed solid");
        let u = [
            (0..g.face_dims(0).iter().product())
                .map(|f| ((f as f64) * 0.31).sin() * 0.6)
                .collect::<Vec<_>>(),
            (0..g.face_dims(1).iter().product())
                .map(|f| ((f as f64) * 0.47).cos() * 0.6)
                .collect::<Vec<_>>(),
            (0..g.face_dims(2).iter().product())
                .map(|f| ((f as f64) * 0.61).sin() * 0.4)
                .collect::<Vec<_>>(),
        ];
        let q0: Vec<f64> = (0..g.cell_count())
            .map(|c| ((c as f64) * 0.29).cos())
            .collect();
        let q1: Vec<f64> = (0..g.cell_count())
            .map(|c| ((c as f64) * 0.53).sin())
            .collect();

        let simd_q = advect(&g, &u, &q0, 0.15);
        let scal_q = advect_scalar(&g, &u, &q0, 0.15);
        let mut into_q = vec![0.0; g.cell_count()];
        advect_into(&g, &u, &q0, 0.15, &mut into_q);
        for ((a, b), c) in simd_q.iter().zip(&scal_q).zip(&into_q) {
            assert_eq!(a.to_bits(), b.to_bits());
            assert_eq!(a.to_bits(), c.to_bits());
        }

        let [sp0, sp1] = advect_pair(&g, &u, [&q0, &q1], 0.15);
        let [cp0, cp1] = advect_pair_scalar(&g, &u, [&q0, &q1], 0.15);
        let mut ip0 = vec![0.0; g.cell_count()];
        let mut ip1 = vec![0.0; g.cell_count()];
        advect_pair_into(&g, &u, [&q0, &q1], 0.15, &mut ip0, &mut ip1);
        for ((a, b), c) in sp0
            .iter()
            .zip(&cp0)
            .zip(&ip0)
            .chain(sp1.iter().zip(&cp1).zip(&ip1))
        {
            assert_eq!(a.to_bits(), b.to_bits());
            assert_eq!(a.to_bits(), c.to_bits());
        }

        for a in 0..3 {
            let sf = advect_faces(&g, &u, a, 0.15);
            let cf = advect_faces_scalar(&g, &u, a, 0.15);
            let mut into_f = vec![0.0; sf.len()];
            advect_faces_into(&g, &u, a, 0.15, &mut into_f);
            for ((x, y), z) in sf.iter().zip(&cf).zip(&into_f) {
                assert_eq!(x.to_bits(), y.to_bits());
                assert_eq!(x.to_bits(), z.to_bits());
            }
        }
    }
}
