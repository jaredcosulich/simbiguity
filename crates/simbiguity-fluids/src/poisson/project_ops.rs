//! RHS assembly and pressure-gradient subtraction kernels for MAC-grid
//! pressure projection.

use alloc::vec::Vec;
use core::ops::Range;
use simbiguity_core::parallel::{parallel_for_chunks_mut, Chunks, Executor};
use simbiguity_math::F64x2;

use crate::grid::{Boundary, Face, Grid};

use super::project::cell_divergence;
use super::PressureSystem;

/// Builds the Poisson right-hand side `b = -h² (∇·u - sources)` into `b` using
/// [`F64x2`].
pub(super) fn build_rhs_simd_into(
    grid: &Grid,
    system: &PressureSystem,
    u: &[Vec<f64>; 3],
    sources: &[f64],
    h: f64,
    b: &mut [f64],
) {
    let nz = grid.dims()[2];
    build_rhs_simd_range(grid, &system.diag, u, sources, h, 0..nz, b);
}

/// Executor-driven twin of [`build_rhs_simd_into`], splitting 3D grids into
/// disjoint z-slabs that match [`build_rhs_simd_into`] bit for bit.
pub(super) fn build_rhs_simd_into_on(
    exec: &dyn Executor,
    grid: &Grid,
    system: &PressureSystem,
    u: &[Vec<f64>; 3],
    sources: &[f64],
    h: f64,
    b: &mut [f64],
) {
    let [nx, ny, nz] = grid.dims();
    if exec.threads() <= 1 || nz <= 1 {
        build_rhs_simd_into(grid, system, u, sources, h, b);
        return;
    }
    let diag = &system.diag;
    let s2 = nx * ny;
    let cells = grid.cell_count();
    let chunks = Chunks::for_len(nz, 4);
    parallel_for_chunks_mut(exec, &mut b[..cells], &chunks, s2, cells, |_, kr, dst| {
        build_rhs_simd_range(grid, diag, u, sources, h, kr, dst);
    });
}

fn build_rhs_simd_range(
    grid: &Grid,
    diag: &[f64],
    u: &[Vec<f64>; 3],
    sources: &[f64],
    h: f64,
    k_range: Range<usize>,
    b_slab: &mut [f64],
) {
    let [nx, ny, _nz] = grid.dims();
    let base_cell = k_range.start * nx * ny;
    b_slab.fill(0.0);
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
    for k in k_range {
        for j in 0..ny {
            let row_c = nx * (j + ny * k);
            let local_row = row_c - base_cell;
            let row_f0 = d0[0] * (j + d0[1] * k);
            let row_f1 = d1[0] * (j + d1[1] * k);
            let row_f2 = d2[0] * (j + d2[1] * k);
            let mut i = 0;
            while i + 2 <= nx {
                let c = row_c + i;
                let lc = local_row + i;
                let dv = F64x2::load(&diag[c..]);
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
                    F64x2::select(active_mask, rhs, zero).store(&mut b_slab[lc..lc + 2]);
                }
                i += 2;
            }
            while i < nx {
                let c = row_c + i;
                let lc = local_row + i;
                if diag[c] != 0.0 && !solids[c] {
                    let wanted = sources.get(c).copied().unwrap_or(0.0);
                    b_slab[lc] = -h * h * (cell_divergence(grid, u, c) - wanted);
                }
                i += 1;
            }
        }
    }
}

/// Subtracts `∇φ` across a slab `k_range` of velocity component `a`.
#[allow(clippy::too_many_arguments)]
fn subtract_gradient_axis_range(
    grid: &Grid,
    a: usize,
    n: [usize; 3],
    d: [usize; 3],
    kinds: &[Face],
    scales: &[f64],
    phi: &[f64],
    slab: &mut [f64],
    k_range: Range<usize>,
    h: f64,
) {
    let base_f = k_range.start * d[0] * d[1];
    for k in k_range {
        for j in 0..d[1] {
            let interior_jk = match a {
                0 => true,
                1 => j > 0 && j < n[1],
                _ => k > 0 && k < n[2],
            };
            let row_f = d[0] * (j + d[1] * k);
            let local_row = row_f - base_f;
            if interior_jk {
                subtract_gradient_interior_row_local(
                    grid, a, j, k, n, d, kinds, scales, phi, slab, local_row, h,
                );
            } else {
                for i in 0..d[0] {
                    subtract_face_scalar_local(
                        grid,
                        a,
                        [i, j, k],
                        n,
                        row_f + i,
                        kinds,
                        scales,
                        phi,
                        &mut slab[local_row + i],
                        h,
                    );
                }
            }
        }
    }
}

/// Serial `∇φ` subtraction across every free face (used directly on
/// non-threads `wasm32-unknown-unknown` to avoid `dyn Executor` codegen bloat).
#[cfg(all(target_arch = "wasm32", not(target_os = "wasi")))]
pub(super) fn subtract_gradient_serial(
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
        subtract_gradient_axis_range(grid, a, n, d, kinds, scales, phi, field, 0..d[2], h);
        grid.impose(a, field);
    }
}

/// Executor-driven `∇φ` subtraction across every free face, splitting each 3D
/// face component into disjoint z-slabs and matching the scalar loop bit for bit.
pub(super) fn subtract_gradient_on(
    exec: &dyn Executor,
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
        if exec.threads() > 1 && d[2] > 1 {
            let plane = d[0] * d[1];
            let chunks = Chunks::for_len(d[2], 4);
            parallel_for_chunks_mut(exec, field, &chunks, plane, plane * d[2], |_, kr, dst| {
                subtract_gradient_axis_range(grid, a, n, d, kinds, scales, phi, dst, kr, h);
            });
        } else {
            subtract_gradient_axis_range(grid, a, n, d, kinds, scales, phi, field, 0..d[2], h);
        }
        grid.impose(a, field);
    }
}

/// Subtracts `∇φ` across a single face if it is free.
#[allow(clippy::too_many_arguments)]
#[inline]
pub(super) fn subtract_face_scalar(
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
    subtract_face_scalar_local(grid, a, ijk, n, f, kinds, scales, phi, &mut field[f], h);
}

#[allow(clippy::too_many_arguments)]
#[inline]
fn subtract_face_scalar_local(
    grid: &Grid,
    a: usize,
    ijk: [usize; 3],
    n: [usize; 3],
    f: usize,
    kinds: &[Face],
    scales: &[f64],
    phi: &[f64],
    slot: &mut f64,
    h: f64,
) {
    if kinds[f] != Face::Free {
        return;
    }
    let (lo, hi) = face_cells(grid, a, ijk, n);
    let plo = lo.map_or(0.0, |q| phi[grid.cell(q[0], q[1], q[2])]);
    let phi_v = hi.map_or(0.0, |q| phi[grid.cell(q[0], q[1], q[2])]);
    let steeper = scales.get(f).copied().unwrap_or(1.0);
    *slot -= steeper * (phi_v - plo) / h;
}

#[allow(clippy::too_many_arguments)]
#[inline(never)]
fn subtract_gradient_interior_row_local(
    grid: &Grid,
    a: usize,
    j: usize,
    k: usize,
    n: [usize; 3],
    d: [usize; 3],
    kinds: &[Face],
    scales: &[f64],
    phi: &[f64],
    slab: &mut [f64],
    local_row: usize,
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
        subtract_face_scalar_local(
            grid,
            a,
            [i, j, k],
            n,
            row_f + i,
            kinds,
            scales,
            phi,
            &mut slab[local_row + i],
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
        let lf = local_row + i;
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
            let cur = F64x2::load(&slab[lf..]);
            (cur - (steeper * diff) / hv).store(&mut slab[lf..lf + 2]);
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
                    slab[lf + off] -= steeper * (phi[c_hi] - phi[c_lo]) / h;
                }
            }
        }
        i += 2;
    }
    while i < d[0] {
        subtract_face_scalar_local(
            grid,
            a,
            [i, j, k],
            n,
            row_f + i,
            kinds,
            scales,
            phi,
            &mut slab[local_row + i],
            h,
        );
        i += 1;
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
