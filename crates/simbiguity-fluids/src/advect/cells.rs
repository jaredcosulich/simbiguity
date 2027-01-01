//! Semi-Lagrangian advection of cell-centred scalar fields (single field and
//! paired smoke + temperature).

use alloc::vec;
use alloc::vec::Vec;
use core::ops::Range;
use simbiguity_core::parallel::{parallel_for_chunks_pair_mut, Chunks, Executor};
use simbiguity_math::F64x2;

use crate::grid::Grid;

use super::{backtrace, backtrace_x2, finish_backtrace_2d_x2};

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
#[cfg_attr(target_arch = "wasm32", inline(never))]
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
/// same flow), sharing each cell's backtrace. Populates `out0` and `out1` in
/// place without allocating.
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
