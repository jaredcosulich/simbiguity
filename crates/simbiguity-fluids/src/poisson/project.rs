//! Divergence measurement, pressure projection entry points, RHS assembly,
//! and pressure-gradient subtraction on MAC grids.

use alloc::vec::Vec;
use simbiguity_math::F64x2;

use crate::grid::{Boundary, Face, Grid};

use super::cg::{self, SolveStats};
use super::{Preconditioner, PressureSystem};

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

/// Builds the Poisson right-hand side `b = -h² (∇·u - sources)` into `b` using
/// [`F64x2`].
fn build_rhs_simd_into(
    grid: &Grid,
    system: &PressureSystem,
    u: &[Vec<f64>; 3],
    sources: &[f64],
    h: f64,
    b: &mut [f64],
) {
    let cells = grid.cell_count();
    let [nx, ny, nz] = grid.dims();
    b[..cells].fill(0.0);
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
}

/// Removes the mean from `b` on singular systems and zeroes `phi` in unsolved
/// cells so both SIMD and scalar projections share identical solver inputs.
fn prepare_solve_inputs(system: &PressureSystem, b: &mut [f64], phi: &mut [f64]) {
    let cells = b.len();
    if system.singular {
        let mut sum = 0.0;
        let mut count = 0usize;
        #[allow(clippy::needless_range_loop)]
        for c in 0..cells {
            if system.diag[c] > 0.0 {
                sum += b[c];
                count += 1;
            }
        }
        if count > 0 {
            let mean = sum / count as f64;
            #[allow(clippy::needless_range_loop)]
            for c in 0..cells {
                if system.diag[c] > 0.0 {
                    b[c] -= mean;
                }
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
    let mut b_guard = system.b_scratch.borrow_mut();
    build_rhs_simd_into(grid, system, u, sources, h, &mut b_guard);
    prepare_solve_inputs(system, &mut b_guard, phi);
    let owned_mg;
    let owned_mic;
    let stats = match preconditioner {
        Preconditioner::Multigrid => {
            let mg = if let Some(existing) = &system.multigrid {
                existing
            } else {
                owned_mg = system.build_fallback_multigrid(grid);
                &owned_mg
            };
            let apply_fn: &dyn Fn(&[f64], &mut [f64]) = &|x, out| system.apply(x, out);
            let precon_fn: &dyn Fn(&[f64], &mut [f64]) =
                &|r, out| mg.v_cycle(r, out, &mut mg.scratch.borrow_mut());
            let mut cg_scratch = system.cg_scratch.borrow_mut();
            cg::conjugate_gradient_with_scratch(
                apply_fn,
                precon_fn,
                &b_guard,
                phi,
                tolerance * h * h,
                max_iterations,
                &mut cg_scratch,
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
            let mut cg_scratch = system.cg_scratch.borrow_mut();
            cg::conjugate_gradient_with_scratch(
                apply_fn,
                precon_fn,
                &b_guard,
                phi,
                tolerance * h * h,
                max_iterations,
                &mut cg_scratch,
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
