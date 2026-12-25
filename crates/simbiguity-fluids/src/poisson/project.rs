//! Divergence measurement and pressure projection entry points on MAC grids.

use alloc::vec::Vec;
use simbiguity_core::parallel::Executor;
#[cfg(not(all(target_arch = "wasm32", not(target_os = "wasi"))))]
use simbiguity_core::parallel::Serial;

use crate::grid::Grid;

use super::cg::{self, SolveStats};
#[cfg(all(target_arch = "wasm32", not(target_os = "wasi")))]
use super::project_ops::{build_rhs_simd_into, subtract_gradient_serial};
use super::project_ops::{build_rhs_simd_into_on, subtract_face_scalar, subtract_gradient_on};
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

/// Executor-driven twin of [`project`], running the multigrid V-cycle and
/// Laplacian `apply` on `exec` while keeping CG dot products serial for
/// bit-identical results across thread counts.
pub fn project_on(
    exec: &dyn Executor,
    grid: &Grid,
    system: &PressureSystem,
    u: &mut [Vec<f64>; 3],
    phi: &mut [f64],
    tolerance: f64,
    max_iterations: u32,
) -> SolveStats {
    project_with_preconditioner_on(
        exec,
        grid,
        system,
        u,
        phi,
        &[],
        system.preconditioner,
        tolerance,
        max_iterations,
    )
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
    #[cfg(all(target_arch = "wasm32", not(target_os = "wasi")))]
    {
        project_with_preconditioner_serial(
            grid,
            system,
            u,
            phi,
            sources,
            preconditioner,
            tolerance,
            max_iterations,
        )
    }
    #[cfg(not(all(target_arch = "wasm32", not(target_os = "wasi"))))]
    {
        project_with_preconditioner_on(
            &Serial,
            grid,
            system,
            u,
            phi,
            sources,
            preconditioner,
            tolerance,
            max_iterations,
        )
    }
}

#[cfg(all(target_arch = "wasm32", not(target_os = "wasi")))]
#[allow(clippy::too_many_arguments)]
fn project_with_preconditioner_serial(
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
    subtract_gradient_serial(grid, system, u, phi, h);
    SolveStats {
        residual: stats.residual / (h * h),
        ..stats
    }
}

/// Executor-driven twin of [`project_with_preconditioner`], bit-identical to
/// single-threaded execution for any [`Executor`].
#[allow(clippy::too_many_arguments)]
pub fn project_with_preconditioner_on(
    exec: &dyn Executor,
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
    build_rhs_simd_into_on(exec, grid, system, u, sources, h, &mut b_guard);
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
            let apply_fn: &dyn Fn(&[f64], &mut [f64]) = &|x, out| system.apply_on(exec, x, out);
            let precon_fn: &dyn Fn(&[f64], &mut [f64]) =
                &|r, out| mg.v_cycle_on(exec, r, out, &mut mg.scratch.borrow_mut());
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
            let apply_fn: &dyn Fn(&[f64], &mut [f64]) = &|x, out| mic_sys.apply_on(exec, x, out);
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
    subtract_gradient_on(exec, grid, system, u, phi, h);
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
