//! Vertical-line preconditioned conjugate gradient (PCG) Poisson solver for the
//! Sherman (1978) mass-consistent wind projection.

use simbiguity_math::float::{abs, sqrt};

use crate::error::WindError;

use super::{cell_idx, e_idx, u_idx, w_idx, MassConsistentScratch};

/// Exact left-to-right inner product `Σ a_i b_i`.
#[inline]
fn dot(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b.iter()).map(|(x, y)| x * y).sum()
}

/// Applies the vertical-column Thomas tridiagonal preconditioner `z = M⁻¹ r`.
#[inline]
#[allow(clippy::too_many_arguments)]
fn apply_precond(
    nx: usize,
    ny: usize,
    nz: usize,
    j_col: &[f64],
    cy_unit: &[f64],
    thomas_inv_denom: &[f64],
    thomas_c_prime: &[f64],
    r: &[f64],
    z: &mut [f64],
) {
    for iz in 0..nz {
        for ix in 0..nx {
            let j_inv = 1.0 / j_col[iz * nx + ix];
            let base = (iz * nx + ix) * ny;
            // Forward sweep.
            z[base] = r[base] * thomas_inv_denom[base];
            for iy in 1..ny {
                let a_sub = -cy_unit[iy] * j_inv;
                z[base + iy] =
                    (r[base + iy] - a_sub * z[base + iy - 1]) * thomas_inv_denom[base + iy];
            }
            // Back substitution.
            for iy in (0..(ny - 1)).rev() {
                z[base + iy] -= thomas_c_prime[base + iy] * z[base + iy + 1];
            }
        }
    }
}

/// Evaluates the 7-point terrain-following Sherman Poisson operator `ax = A x`.
#[inline]
#[allow(clippy::too_many_arguments)]
fn apply_a(
    nx: usize,
    ny: usize,
    nz: usize,
    d_eta: &[f64],
    j_col: &[f64],
    jx: &[f64],
    jz: &[f64],
    diag: &[f64],
    cy_unit: &[f64],
    x: &[f64],
    ax: &mut [f64],
) {
    for iz in 0..nz {
        for ix in 0..nx {
            let j_inv = 1.0 / j_col[iz * nx + ix];
            let jxl = jx[iz * (nx + 1) + ix];
            let jxr = jx[iz * (nx + 1) + ix + 1];
            let jzb = jz[iz * nx + ix];
            let jzf = jz[(iz + 1) * nx + ix];
            let base = (iz * nx + ix) * ny;
            #[allow(clippy::needless_range_loop)]
            for iy in 0..ny {
                let idx = base + iy;
                let mut acc = diag[idx] * x[idx];
                let de = d_eta[iy];
                if ix > 0 {
                    acc -= de * jxl * x[idx - ny];
                }
                if ix + 1 < nx {
                    acc -= de * jxr * x[idx + ny];
                }
                if iz > 0 {
                    acc -= de * jzb * x[idx - nx * ny];
                }
                if iz + 1 < nz {
                    acc -= de * jzf * x[idx + nx * ny];
                }
                if iy > 0 {
                    acc -= cy_unit[iy] * j_inv * x[idx - 1];
                }
                if iy + 1 < ny {
                    acc -= cy_unit[iy + 1] * j_inv * x[idx + 1];
                }
                ax[idx] = acc;
            }
        }
    }
}

/// Precomputes vertical coupling `scratch.cy_unit` and right-hand side
/// `scratch.r = -(dx² d_η) div_vol(v₀)`, returning `‖r‖₂²`.
#[allow(clippy::too_many_arguments)]
fn assemble_poisson_rhs(
    nx: usize,
    ny: usize,
    nz: usize,
    cell_size: f64,
    eta_centers: &[f64],
    d_eta: &[f64],
    k_v: f64,
    scratch: &mut MassConsistentScratch,
) -> f64 {
    let dx2 = cell_size * cell_size;
    let inv_dx = 1.0 / cell_size;

    scratch.cy_unit[0] = 0.0;
    for iy in 1..ny {
        scratch.cy_unit[iy] = dx2 * k_v / (eta_centers[iy] - eta_centers[iy - 1]);
    }
    scratch.cy_unit[ny] = dx2 * k_v / (1.0 - eta_centers[ny - 1]);

    let mut b_norm_sq = 0.0;
    for iz in 0..nz {
        for ix in 0..nx {
            #[allow(clippy::needless_range_loop)]
            for iy in 0..ny {
                let u_l = scratch.u_flux[u_idx(nx, ny, ix, iy, iz)];
                let u_r = scratch.u_flux[u_idx(nx, ny, ix + 1, iy, iz)];
                let w_b = scratch.w_flux[w_idx(nx, ny, ix, iy, iz)];
                let w_f = scratch.w_flux[w_idx(nx, ny, ix, iy, iz + 1)];
                let e_d = scratch.eta_flux[e_idx(nx, ny, ix, iy, iz)];
                let e_u = scratch.eta_flux[e_idx(nx, ny, ix, iy + 1, iz)];
                let div_vol = (u_r - u_l) * inv_dx + (w_f - w_b) * inv_dx + (e_u - e_d) / d_eta[iy];
                let rhs = -(dx2 * d_eta[iy]) * div_vol;
                let idx = cell_idx(nx, ny, ix, iy, iz);
                scratch.r[idx] = rhs;
                b_norm_sq += rhs * rhs;
            }
        }
    }
    b_norm_sq
}

/// Precomputes horizontal face conductances (`jx`, `jz`), system diagonal `diag`,
/// and exact vertical-column Thomas tridiagonal factors (`thomas_inv_denom`, `thomas_c_prime`).
fn build_thomas_preconditioner(
    nx: usize,
    ny: usize,
    nz: usize,
    d_eta: &[f64],
    j_col: &[f64],
    scratch: &mut MassConsistentScratch,
) {
    for iz in 0..nz {
        for ix in 0..=nx {
            let cl = ix.saturating_sub(1);
            let cr = ix.min(nx - 1);
            scratch.jx[iz * (nx + 1) + ix] = 0.5 * (j_col[iz * nx + cl] + j_col[iz * nx + cr]);
        }
    }
    for iz in 0..=nz {
        let rl = iz.saturating_sub(1);
        let rr = iz.min(nz - 1);
        for ix in 0..nx {
            scratch.jz[iz * nx + ix] = 0.5 * (j_col[rl * nx + ix] + j_col[rr * nx + ix]);
        }
    }

    for iz in 0..nz {
        for ix in 0..nx {
            let j_inv = 1.0 / j_col[iz * nx + ix];
            let jxl = scratch.jx[iz * (nx + 1) + ix];
            let jxr = scratch.jx[iz * (nx + 1) + ix + 1];
            let jzb = scratch.jz[iz * nx + ix];
            let jzf = scratch.jz[(iz + 1) * nx + ix];
            let j_horiz = jxl + jxr + jzb + jzf;
            #[allow(clippy::needless_range_loop)]
            for iy in 0..ny {
                let c_dn = if iy == 0 {
                    0.0
                } else {
                    scratch.cy_unit[iy] * j_inv
                };
                let c_up = scratch.cy_unit[iy + 1] * j_inv;
                scratch.diag[cell_idx(nx, ny, ix, iy, iz)] = d_eta[iy] * j_horiz + c_dn + c_up;
            }
        }
    }

    for iz in 0..nz {
        for ix in 0..nx {
            let j_inv = 1.0 / j_col[iz * nx + ix];
            let base = (iz * nx + ix) * ny;
            let mut prev_c = 0.0;
            #[allow(clippy::needless_range_loop)]
            for iy in 0..ny {
                let a_sub = if iy == 0 {
                    0.0
                } else {
                    -scratch.cy_unit[iy] * j_inv
                };
                let c_sup = if iy + 1 == ny {
                    0.0
                } else {
                    -scratch.cy_unit[iy + 1] * j_inv
                };
                let denom = scratch.diag[base + iy] - a_sub * prev_c;
                let inv_d = 1.0 / denom;
                scratch.thomas_inv_denom[base + iy] = inv_d;
                prev_c = c_sup * inv_d;
                scratch.thomas_c_prime[base + iy] = prev_c;
            }
        }
    }
}

/// Computes `max |r_i| / (dx² · d_η · J)` across all cells (physical divergence in s⁻¹).
fn max_physical_divergence(
    nx: usize,
    ny: usize,
    nz: usize,
    dx2: f64,
    d_eta: &[f64],
    j_col: &[f64],
    r: &[f64],
) -> f64 {
    let mut max_div = 0.0_f64;
    for iz in 0..nz {
        for ix in 0..nx {
            let j = j_col[iz * nx + ix];
            let base = (iz * nx + ix) * ny;
            #[allow(clippy::needless_range_loop)]
            for iy in 0..ny {
                let d = abs(r[base + iy]) / (dx2 * d_eta[iy] * j);
                if d > max_div {
                    max_div = d;
                }
            }
        }
    }
    max_div
}

/// Vertical-line preconditioned conjugate gradient solver for the symmetric
/// positive-definite Sherman Poisson equation `A λ = b`.
///
/// Preconditioning each vertical column with an exact Thomas tridiagonal solve
/// removes the vertical-to-horizontal grid-aspect stiffness (`dy << dx`),
/// converging to discrete divergence `< 10⁻⁸ s⁻¹` in ~20–60 iterations.
#[allow(clippy::too_many_arguments)]
pub(super) fn solve_poisson_pcg(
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
    let n = nx * ny * nz;
    let dx2 = cell_size * cell_size;

    let b_norm_sq = assemble_poisson_rhs(nx, ny, nz, cell_size, eta_centers, d_eta, k_v, scratch);
    if b_norm_sq <= 1e-30 {
        scratch.x.fill(0.0);
        return Ok(());
    }

    build_thomas_preconditioner(nx, ny, nz, d_eta, j_col, scratch);

    scratch.x.fill(0.0);
    scratch.z.fill(0.0);
    apply_precond(
        nx,
        ny,
        nz,
        j_col,
        &scratch.cy_unit,
        &scratch.thomas_inv_denom,
        &scratch.thomas_c_prime,
        &scratch.r,
        &mut scratch.z,
    );
    scratch.p.copy_from_slice(&scratch.z);
    scratch.ap.fill(0.0);

    let mut rz = dot(&scratch.r, &scratch.z);
    let tol_phys = 1e-8;
    let max_iters = (nx + nz + ny).saturating_mul(6).clamp(120, 600);

    for _iter in 0..max_iters {
        if max_physical_divergence(nx, ny, nz, dx2, d_eta, j_col, &scratch.r) <= tol_phys {
            return Ok(());
        }

        apply_a(
            nx,
            ny,
            nz,
            d_eta,
            j_col,
            &scratch.jx,
            &scratch.jz,
            &scratch.diag,
            &scratch.cy_unit,
            &scratch.p,
            &mut scratch.ap,
        );
        let p_ap = dot(&scratch.p, &scratch.ap);
        if p_ap <= 1e-30 || !p_ap.is_finite() {
            break;
        }
        let alpha = rz / p_ap;
        for i in 0..n {
            scratch.x[i] += alpha * scratch.p[i];
            scratch.r[i] -= alpha * scratch.ap[i];
        }

        apply_precond(
            nx,
            ny,
            nz,
            j_col,
            &scratch.cy_unit,
            &scratch.thomas_inv_denom,
            &scratch.thomas_c_prime,
            &scratch.r,
            &mut scratch.z,
        );
        let rz_new = dot(&scratch.r, &scratch.z);
        if !rz_new.is_finite() {
            return Err(WindError::SolverFailed {
                residual: sqrt(b_norm_sq),
            });
        }
        let beta = if rz.abs() > 1e-30 { rz_new / rz } else { 0.0 };
        for i in 0..n {
            scratch.p[i] = scratch.z[i] + beta * scratch.p[i];
        }
        rz = rz_new;
    }

    let max_div = max_physical_divergence(nx, ny, nz, dx2, d_eta, j_col, &scratch.r);
    if max_div > 1e-6 || !max_div.is_finite() {
        return Err(WindError::SolverFailed { residual: max_div });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    /// Verifies `max_physical_divergence` scales cell residuals by `dx² · d_η · J`
    /// and returns zero for a zero residual vector.
    #[test]
    fn max_physical_divergence_scales_residuals_by_cell_volume() {
        let d_eta = [0.5, 0.5];
        let j_col = [100.0; 4];
        let zeros = vec![0.0; 8];
        assert_eq!(
            max_physical_divergence(2, 2, 2, 4.0, &d_eta, &j_col, &zeros),
            0.0
        );

        let mut r = vec![0.0; 8];
        r[3] = -400.0; // 400 / (4 * 0.5 * 100) = 2.0
        assert!((max_physical_divergence(2, 2, 2, 4.0, &d_eta, &j_col, &r) - 2.0).abs() < 1e-12);
    }

    /// Verifies `solve_poisson_pcg` returns immediately with zero potential when
    /// initial fluxes already have zero divergence, and solves a nonzero
    /// divergence source below 1e-8 s⁻¹.
    #[test]
    fn solve_poisson_pcg_handles_zero_and_divergent_fluxes() {
        let (nx, ny, nz) = (4, 4, 4);
        let cell = 10.0;
        let eta_centers = [0.125, 0.375, 0.625, 0.875];
        let d_eta = [0.25; 4];
        let j_col = vec![100.0; nx * nz];
        let mut scratch = MassConsistentScratch::new(nx, ny, nz);

        // Zero fluxes -> zero RHS -> zero solution.
        scratch.x.fill(7.0);
        solve_poisson_pcg(
            nx,
            ny,
            nz,
            cell,
            &eta_centers,
            &d_eta,
            &j_col,
            0.64,
            &mut scratch,
        )
        .expect("zero RHS succeeds");
        assert!(scratch.x.iter().all(|&v| v == 0.0));

        // Perturb one interior X-face flux to create a dipole divergence source.
        scratch.u_flux[u_idx(nx, ny, 2, 1, 2)] = 500.0;
        solve_poisson_pcg(
            nx,
            ny,
            nz,
            cell,
            &eta_centers,
            &d_eta,
            &j_col,
            0.64,
            &mut scratch,
        )
        .expect("dipole RHS converges");
        let max_div = max_physical_divergence(nx, ny, nz, cell * cell, &d_eta, &j_col, &scratch.r);
        assert!(max_div <= 1e-8, "residual divergence too large: {max_div}");
        assert!(scratch.x.iter().any(|&v| v != 0.0));
    }
}
