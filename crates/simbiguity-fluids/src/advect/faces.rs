//! Semi-Lagrangian advection of staggered MAC velocity faces.

use alloc::vec;
use alloc::vec::Vec;
use core::ops::Range;
use simbiguity_core::parallel::{parallel_for_chunks_mut, Chunks, Executor};
use simbiguity_math::F64x2;

use crate::grid::Grid;

use super::{backtrace, backtrace_x2, face_position, finish_backtrace_2d_x2};

/// Semi-Lagrangian advection of velocity component `a` by flow `u`, populating
/// `out` in place without allocating.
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
    advect_face_field_into_range(grid, u, a, &u[a], dt, k_range, out);
}

/// Semi-Lagrangian advection of an arbitrary face-centred slice `field` of
/// component `a` along flow `u`, writing into `out` without allocating.
pub(super) fn advect_face_field_into(
    grid: &Grid,
    u: &[Vec<f64>; 3],
    a: usize,
    field: &[f64],
    dt: f64,
    out: &mut [f64],
) {
    let d = grid.face_dims(a);
    advect_face_field_into_range(grid, u, a, field, dt, 0..d[2], out);
}

/// Evaluates semi-Lagrangian advection of `field` on faces of component `a`
/// over z-planes `k_range`, writing into `out`.
#[cfg_attr(target_arch = "wasm32", inline(never))]
fn advect_face_field_into_range(
    grid: &Grid,
    u: &[Vec<f64>; 3],
    a: usize,
    field: &[f64],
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
                grid.sample_face_x2(a, field, from)
                    .store(&mut out[lf..lf + 2]);
                i += 2;
            }
            while i < d[0] {
                let lf = local_row + i;
                let p = face_position(grid, a, [i, j, k]);
                let from = backtrace(grid, u, p, dt);
                out[lf] = grid.sample_face(a, field, from);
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
