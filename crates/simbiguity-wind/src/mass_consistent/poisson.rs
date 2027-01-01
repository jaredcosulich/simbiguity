//! MGPCG driver and RHS / residual helpers for the Sherman (1978)
//! mass-consistent Poisson equation `A λ = b`.

use core::cell::RefCell;

use simbiguity_math::float::abs;

use crate::error::WindError;

use super::level::ShermanLevel;
use super::multigrid::ShermanMultigrid;
use super::{cell_idx, e_idx, u_idx, w_idx, MassConsistentScratch};

/// Assembles the Sherman Poisson right-hand side `b = -(dx² · d_eta) · div_vol(v₀)`
/// directly into `b_out` and returns `||b||₂²`.
#[allow(clippy::too_many_arguments)]
fn assemble_sherman_rhs(
    nx: usize,
    ny: usize,
    nz: usize,
    cell_size: f64,
    d_eta: &[f64],
    u_flux: &[f64],
    w_flux: &[f64],
    eta_flux: &[f64],
    b_out: &mut [f64],
) -> f64 {
    let dx2 = cell_size * cell_size;
    let inv_dx = 1.0 / cell_size;
    let mut b_norm_sq = 0.0;
    for iz in 0..nz {
        for ix in 0..nx {
            for iy in 0..ny {
                let u_l = u_flux[u_idx(nx, ny, ix, iy, iz)];
                let u_r = u_flux[u_idx(nx, ny, ix + 1, iy, iz)];
                let w_b = w_flux[w_idx(nx, ny, ix, iy, iz)];
                let w_f = w_flux[w_idx(nx, ny, ix, iy, iz + 1)];
                let e_d = eta_flux[e_idx(nx, ny, ix, iy, iz)];
                let e_u = eta_flux[e_idx(nx, ny, ix, iy + 1, iz)];
                let div_vol = (u_r - u_l) * inv_dx + (w_f - w_b) * inv_dx + (e_u - e_d) / d_eta[iy];
                let rhs = -(dx2 * d_eta[iy]) * div_vol;
                let idx = cell_idx(nx, ny, ix, iy, iz);
                b_out[idx] = rhs;
                b_norm_sq += rhs * rhs;
            }
        }
    }
    b_norm_sq
}

/// Computes the smallest physical cell volume `dx² · d_eta · J` across the grid.
fn min_cell_volume(nx: usize, ny: usize, nz: usize, dx2: f64, d_eta: &[f64], j_col: &[f64]) -> f64 {
    let min_de = d_eta.iter().take(ny).copied().fold(f64::INFINITY, f64::min);
    let min_j = j_col
        .iter()
        .take(nx * nz)
        .copied()
        .fold(f64::INFINITY, f64::min);
    dx2 * min_de * min_j
}

/// Computes the maximum post-solve physical divergence `max |r_i| / (dx² · d_eta · J)`
/// using preallocated residual buffer `r_buf`.
fn max_physical_divergence(
    level: &ShermanLevel,
    x: &[f64],
    b: &[f64],
    dx2: f64,
    j_col: &[f64],
    r_buf: &mut [f64],
) -> f64 {
    level.compute_residual(x, b, r_buf);
    let mut max_div = 0.0_f64;
    for iz in 0..level.nz {
        for ix in 0..level.nx {
            let j = j_col[iz * level.nx + ix];
            let base = (iz * level.nx + ix) * level.ny;
            for iy in 0..level.ny {
                let d = abs(r_buf[base + iy]) / (dx2 * level.d_eta[iy] * j);
                if d > max_div {
                    max_div = d;
                }
            }
        }
    }
    max_div
}

/// Allocation-free horizontal-multigrid preconditioned conjugate gradient
/// (MGPCG) solver writing the Lagrange multiplier λ into `scratch.x`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn solve_poisson_mgpcg(
    nx: usize,
    ny: usize,
    nz: usize,
    cell_size: f64,
    eta_centers: &[f64],
    d_eta: &[f64],
    j_col: &[f64],
    k_v: f64,
    scratch: &mut MassConsistentScratch,
) -> Result<(), WindError> {
    let dx2 = cell_size * cell_size;
    let b_norm_sq = assemble_sherman_rhs(
        nx,
        ny,
        nz,
        cell_size,
        d_eta,
        &scratch.u_flux,
        &scratch.w_flux,
        &scratch.eta_flux,
        &mut scratch.r,
    );
    scratch.x.fill(0.0);
    if b_norm_sq <= 1e-30 {
        scratch.last_pcg_iterations = 0;
        return Ok(());
    }

    let rebuild_mg = scratch
        .mg
        .as_ref()
        .map_or(true, |mg| !mg.matches(nx, ny, nz, cell_size, k_v, j_col));
    if rebuild_mg {
        let mg = ShermanMultigrid::build(nx, ny, nz, cell_size, eta_centers, d_eta, j_col, k_v);
        scratch.mg_scratch = Some(mg.new_scratch());
        scratch.mg = Some(mg);
    }

    let Some(mg) = scratch.mg.as_ref() else {
        return Err(WindError::SolverFailed {
            residual: f64::INFINITY,
        });
    };
    let Some(mg_sc) = scratch.mg_scratch.as_mut() else {
        return Err(WindError::SolverFailed {
            residual: f64::INFINITY,
        });
    };
    let fine = mg.fine();
    let mg_sc_cell = RefCell::new(mg_sc);

    let apply_a = |x: &[f64], ax: &mut [f64]| fine.apply_a(x, ax);
    let apply_precond = |r: &[f64], z: &mut [f64]| {
        mg.v_cycle(r, z, &mut mg_sc_cell.borrow_mut());
    };

    let min_vol = min_cell_volume(nx, ny, nz, dx2, d_eta, j_col);
    let cg_tol = 1e-8 * min_vol;
    let max_iters = (nx + nz + ny).saturating_mul(4).clamp(60, 300);

    let stats = simbiguity_math::cg::conjugate_gradient_with_scratch(
        apply_a,
        apply_precond,
        &scratch.r,
        &mut scratch.x,
        cg_tol,
        max_iters as u32,
        &mut scratch.cg_scratch,
    );
    scratch.last_pcg_iterations = stats.iterations;

    let max_div =
        max_physical_divergence(fine, &scratch.x, &scratch.r, dx2, j_col, &mut scratch.ap);
    if max_div > 1e-6 || !max_div.is_finite() {
        return Err(WindError::SolverFailed { residual: max_div });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profile::stretched_eta_faces;
    use alloc::vec;
    use alloc::vec::Vec;

    /// Verifies that MGPCG converges in few iterations (under 25) on a 32×12×32
    /// hill grid and reduces the residual below 1e-8.
    #[test]
    fn sherman_mgpcg_converges_rapidly_on_stretched_hill_grid() {
        let (nx, ny, nz) = (32, 12, 32);
        let faces = stretched_eta_faces(ny, 1.75);
        let eta_centers: Vec<f64> = (0..ny).map(|i| 0.5 * (faces[i] + faces[i + 1])).collect();
        let d_eta: Vec<f64> = (0..ny).map(|i| faces[i + 1] - faces[i]).collect();
        let mut j_col = vec![0.0; nx * nz];
        for iz in 0..nz {
            for ix in 0..nx {
                let rx = (ix as f64 - 16.0) / 6.0;
                let rz = (iz as f64 - 16.0) / 6.0;
                j_col[iz * nx + ix] = 300.0 - 50.0 / (1.0 + rx * rx + rz * rz);
            }
        }
        let mg = ShermanMultigrid::build(nx, ny, nz, 30.0, &eta_centers, &d_eta, &j_col, 0.64);
        let fine = mg.fine();
        let n = nx * ny * nz;
        let b: Vec<f64> = (0..n).map(|i| ((i as f64) * 0.13).sin() * 100.0).collect();
        let mut x = vec![0.0; n];
        let scratch = RefCell::new(mg.new_scratch());
        let stats = simbiguity_math::cg::conjugate_gradient(
            |v, out| fine.apply_a(v, out),
            |r, z| mg.v_cycle(r, z, &mut scratch.borrow_mut()),
            &b,
            &mut x,
            1e-8,
            40,
        );
        assert!(stats.converged, "MGPCG failed to converge: {stats:?}");
        assert!(
            stats.iterations <= 25,
            "expected MGPCG <= 25 iterations, took {}",
            stats.iterations
        );
    }

    /// Verifies that zero initial flux divergence short-circuits cleanly and
    /// returns an all-zero Lagrange multiplier field.
    #[test]
    fn solve_poisson_mgpcg_zero_rhs_returns_zero_lambda() {
        let (nx, ny, nz) = (4, 4, 4);
        let faces = stretched_eta_faces(ny, 1.75);
        let eta_centers: Vec<f64> = (0..ny).map(|i| 0.5 * (faces[i] + faces[i + 1])).collect();
        let d_eta: Vec<f64> = (0..ny).map(|i| faces[i + 1] - faces[i]).collect();
        let j_col = vec![100.0; nx * nz];
        let mut scratch = MassConsistentScratch::new(nx, ny, nz);
        scratch.x.fill(5.0);
        solve_poisson_mgpcg(
            nx,
            ny,
            nz,
            20.0,
            &eta_centers,
            &d_eta,
            &j_col,
            0.64,
            &mut scratch,
        )
        .expect("zero rhs should succeed");
        assert!(scratch.x.iter().all(|&v| v == 0.0));
    }
}
