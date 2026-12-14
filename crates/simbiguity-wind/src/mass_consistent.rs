//! Sherman (1978) mass-consistent 3D wind solver on a terrain-following grid.
//!
//! Given a terrain heightfield `h(x, z)` and an initial logarithmic boundary-layer
//! wind field `v₀`, this module minimizes the weighted variational adjustment
//!
//! ```text
//! E(v, λ) = ∫ [ α₁² ((u − u₀)² + (w − w₀)²) + α₂² (v_y − v_{y0})² + λ (∇ · v) ] dV
//! ```
//!
//! subject to zero flow through the ground (`W = 0` at `η = 0`) and open
//! boundaries (`λ = 0`) at the domain lid and lateral edges. Solving the
//! resulting symmetric positive-definite elliptic Poisson system via
//! vertical-line preconditioned conjugate gradient (PCG) drives discrete
//! divergence below `10⁻⁶ s⁻¹`, bends flow smoothly around and over hills, and
//! accelerates flow over ridge crests by `ΔS ≈ (α₂/α₁) · H/L` (Sherman 1978;
//! Taylor & Lee 1984).

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_math::float::{abs, exp, ln, sqrt};
use simbiguity_math::Vec3;

use crate::error::WindError;
use crate::profile::{blended_friction_velocity, log_law_speed, stretched_eta_faces};
use crate::roughness::SurfaceCover;

/// Default horizontal-to-vertical precision ratio `α₂ / α₁` calibrated to
/// Taylor & Lee (1984) neutral ridge speed-up (`ΔS ≈ 1.6 · H / L`).
pub const DEFAULT_ALPHA_RATIO: f64 = 1.25;

/// Default vertical stretching exponent for near-ground layer clustering.
pub const DEFAULT_VERTICAL_STRETCH: f64 = 1.75;

/// Blending height (m) at which horizontally varying roughness profiles match
/// the regional upper-layer wind (Wieringa 1986).
pub const BLENDING_HEIGHT_M: f64 = 80.0;

/// Solved steady 3D mass-consistent wind field on a terrain-following staggered
/// grid.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct MassConsistentField {
    pub nx: usize,
    pub ny: usize,
    pub nz: usize,
    pub cell_size: f64,
    pub y_top: f64,
    pub eta_faces: Vec<f64>,
    pub eta_centers: Vec<f64>,
    pub d_eta: Vec<f64>,
    /// Column thickness `J(ix, iz) = y_top - h(ix, iz)` (m).
    pub j_col: Vec<f64>,
    /// Staggered X-face Jacobian fluxes `U = J_x * u`, size `(nx + 1) * ny * nz`.
    pub u_flux: Vec<f64>,
    /// Staggered Z-face Jacobian fluxes `V = J_z * w`, size `nx * ny * (nz + 1)`.
    pub w_flux: Vec<f64>,
    /// Staggered η-face contravariant vertical fluxes `W`, size `nx * (ny + 1) * nz`.
    pub eta_flux: Vec<f64>,
    /// Cell-centered reconstructed physical velocity `(u, v_y, w)` (m/s),
    /// indexed as `(iz * nx + ix) * ny + iy`.
    pub cell_vel: Vec<Vec3>,
    /// Local friction velocity `u*(ix, iz)` (m/s) per horizontal cell.
    pub u_star: Vec<f64>,
    /// Maximum discrete divergence `max |∇·v|` across all cells (s⁻¹).
    pub max_divergence: f64,
}

impl MassConsistentField {
    /// Builds and solves the mass-consistent wind field over `heights` and
    /// roughness map `z0` / `displacement`.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn solve(
        nx: usize,
        ny: usize,
        nz: usize,
        cell_size: f64,
        domain_height: f64,
        heights: &[f64],
        z0: &[f64],
        displacement: &[f64],
        mean_speed: f64,
        dir_x: f64,
        dir_z: f64,
        ref_height: f64,
        alpha_ratio: f64,
    ) -> Result<Self, WindError> {
        let h_count = nx * nz;
        let mut h_min = f64::INFINITY;
        let mut h_max = f64::NEG_INFINITY;
        for &h in heights {
            if h < h_min {
                h_min = h;
            }
            if h > h_max {
                h_max = h;
            }
        }
        let relief = (h_max - h_min).max(0.0);
        let y_top = h_max + domain_height.max(relief * 2.5).max(80.0);

        let eta_faces = stretched_eta_faces(ny, DEFAULT_VERTICAL_STRETCH);
        let mut eta_centers = Vec::with_capacity(ny);
        let mut d_eta = Vec::with_capacity(ny);
        for iy in 0..ny {
            eta_centers.push(0.5 * (eta_faces[iy] + eta_faces[iy + 1]));
            d_eta.push(eta_faces[iy + 1] - eta_faces[iy]);
        }

        let mut j_col = Vec::with_capacity(h_count);
        for &h in heights {
            j_col.push(y_top - h);
        }

        // Compute terrain slopes dh/dx and dh/dz at cell centers.
        let mut dh_dx = vec![0.0; h_count];
        let mut dh_dz = vec![0.0; h_count];
        for iz in 0..nz {
            for ix in 0..nx {
                let xm = ix.saturating_sub(1);
                let xp = (ix + 1).min(nx - 1);
                let zm = iz.saturating_sub(1);
                let zp = (iz + 1).min(nz - 1);
                let span_x = ((xp - xm).max(1) as f64) * cell_size;
                let span_z = ((zp - zm).max(1) as f64) * cell_size;
                dh_dx[iz * nx + ix] = (heights[iz * nx + xp] - heights[iz * nx + xm]) / span_x;
                dh_dz[iz * nx + ix] = (heights[zp * nx + ix] - heights[zm * nx + ix]) / span_z;
            }
        }

        // Reference roughness for blending: use the upwind/domain median-like
        // roughness (or open short grass if roughness varies across the domain).
        let (z0_min, z0_max) = z0.iter().fold((f64::INFINITY, 0.0_f64), |(lo, hi), &v| {
            (lo.min(v), hi.max(v))
        });
        let uniform_roughness = (z0_max - z0_min) <= 1e-9 * z0_max.max(1.0);
        let ref_z0 = if uniform_roughness {
            z0[0]
        } else {
            z0_min.max(SurfaceCover::ShortGrass.roughness_length_m().min(z0_min))
        };

        let mut u_star = Vec::with_capacity(h_count);
        for i in 0..h_count {
            let us = if uniform_roughness {
                crate::profile::friction_velocity_from_speed(
                    mean_speed,
                    ref_height,
                    z0[i],
                    displacement[i],
                )
            } else {
                blended_friction_velocity(
                    mean_speed,
                    ref_height,
                    ref_z0,
                    z0[i],
                    displacement[i],
                    BLENDING_HEIGHT_M,
                )
            };
            u_star.push(us);
        }

        // Initial staggered fluxes U0, V0, W0 from log-law profile over terrain.
        let mut u_flux = vec![0.0; (nx + 1) * ny * nz];
        let mut w_flux = vec![0.0; nx * ny * (nz + 1)];
        let mut eta_flux = vec![0.0; nx * (ny + 1) * nz];

        // If mean wind is effectively zero, the zero field is already divergence-free.
        if mean_speed <= 1e-12 {
            let cell_vel = vec![Vec3::ZERO; h_count * ny];
            return Ok(Self {
                nx,
                ny,
                nz,
                cell_size,
                y_top,
                eta_faces,
                eta_centers,
                d_eta,
                j_col,
                u_flux,
                w_flux,
                eta_flux,
                cell_vel,
                u_star,
                max_divergence: 0.0,
            });
        }

        // Populate X-face fluxes U0.
        for iz in 0..nz {
            for ix in 0..=nx {
                let c_l = ix.saturating_sub(1);
                let c_r = ix.min(nx - 1);
                let il = iz * nx + c_l;
                let ir = iz * nx + c_r;
                let j_face = 0.5 * (j_col[il] + j_col[ir]);
                let z0_face = 0.5 * (z0[il] + z0[ir]);
                let d_face = 0.5 * (displacement[il] + displacement[ir]);
                let us_face = 0.5 * (u_star[il] + u_star[ir]);
                let slope_along =
                    0.5 * (dh_dx[il] + dh_dx[ir]) * dir_x + 0.5 * (dh_dz[il] + dh_dz[ir]) * dir_z;
                let h_face = 0.5 * (heights[il] + heights[ir]);
                for iy in 0..ny {
                    let agl = j_face * eta_centers[iy];
                    let speed = log_law_speed(agl, us_face, z0_face, d_face)
                        * lee_shelter_factor(slope_along, agl, h_max - h_face);
                    u_flux[u_idx(nx, ny, ix, iy, iz)] = j_face * speed * dir_x;
                }
            }
        }

        // Populate Z-face fluxes V0.
        for iz in 0..=nz {
            let r_l = iz.saturating_sub(1);
            let r_r = iz.min(nz - 1);
            for ix in 0..nx {
                let il = r_l * nx + ix;
                let ir = r_r * nx + ix;
                let j_face = 0.5 * (j_col[il] + j_col[ir]);
                let z0_face = 0.5 * (z0[il] + z0[ir]);
                let d_face = 0.5 * (displacement[il] + displacement[ir]);
                let us_face = 0.5 * (u_star[il] + u_star[ir]);
                let slope_along =
                    0.5 * (dh_dx[il] + dh_dx[ir]) * dir_x + 0.5 * (dh_dz[il] + dh_dz[ir]) * dir_z;
                let h_face = 0.5 * (heights[il] + heights[ir]);
                for iy in 0..ny {
                    let agl = j_face * eta_centers[iy];
                    let speed = log_law_speed(agl, us_face, z0_face, d_face)
                        * lee_shelter_factor(slope_along, agl, h_max - h_face);
                    w_flux[w_idx(nx, ny, ix, iy, iz)] = j_face * speed * dir_z;
                }
            }
        }

        // Populate η-face initial contravariant vertical fluxes W0:
        // W0 = 0 at impermeable ground (iy = 0), and for iy >= 1:
        // W0 = -(1 - η) * (u0 * dh/dx + w0 * dh/dz) representing a horizontal
        // initial velocity crossing sloped constant-η surfaces.
        for iz in 0..nz {
            for ix in 0..nx {
                let c = iz * nx + ix;
                let j = j_col[c];
                let sx = dh_dx[c];
                let sz = dh_dz[c];
                eta_flux[e_idx(nx, ny, ix, 0, iz)] = 0.0;
                for iy in 1..=ny {
                    let eta = eta_faces[iy];
                    let (u_h, w_h) = if iy < ny {
                        let u_below = 0.5
                            * (u_flux[u_idx(nx, ny, ix, iy - 1, iz)]
                                + u_flux[u_idx(nx, ny, ix + 1, iy - 1, iz)])
                            / j;
                        let u_above = 0.5
                            * (u_flux[u_idx(nx, ny, ix, iy, iz)]
                                + u_flux[u_idx(nx, ny, ix + 1, iy, iz)])
                            / j;
                        let w_below = 0.5
                            * (w_flux[w_idx(nx, ny, ix, iy - 1, iz)]
                                + w_flux[w_idx(nx, ny, ix, iy - 1, iz + 1)])
                            / j;
                        let w_above = 0.5
                            * (w_flux[w_idx(nx, ny, ix, iy, iz)]
                                + w_flux[w_idx(nx, ny, ix, iy, iz + 1)])
                            / j;
                        (0.5 * (u_below + u_above), 0.5 * (w_below + w_above))
                    } else {
                        (0.0, 0.0)
                    };
                    eta_flux[e_idx(nx, ny, ix, iy, iz)] = -(1.0 - eta) * (u_h * sx + w_h * sz);
                }
            }
        }

        // Solve symmetric positive-definite Poisson system A * lambda = b
        // where b = d_eta * dx^2 * div_vol(v0).
        let k_v = 1.0 / (alpha_ratio * alpha_ratio);
        let lambda = solve_poisson_pcg(
            nx,
            ny,
            nz,
            cell_size,
            &eta_centers,
            &d_eta,
            &j_col,
            &u_flux,
            &w_flux,
            &eta_flux,
            k_v,
        )?;

        // Project staggered fluxes using the solved Lagrange multiplier λ:
        // U = U0 - J_x * (λ_r - λ_l) / dx
        // V = V0 - J_z * (λ_f - λ_b) / dx
        // W = W0 - (k_v / J) * (λ_up - λ_down) / d_eta_face
        let inv_dx = 1.0 / cell_size;
        for iz in 0..nz {
            for ix in 0..=nx {
                let c_l = ix.saturating_sub(1);
                let c_r = ix.min(nx - 1);
                let j_face = 0.5 * (j_col[iz * nx + c_l] + j_col[iz * nx + c_r]);
                for iy in 0..ny {
                    let lam_l = if ix == 0 {
                        0.0
                    } else {
                        lambda[cell_idx(nx, ny, ix - 1, iy, iz)]
                    };
                    let lam_r = if ix == nx {
                        0.0
                    } else {
                        lambda[cell_idx(nx, ny, ix, iy, iz)]
                    };
                    u_flux[u_idx(nx, ny, ix, iy, iz)] -= j_face * (lam_r - lam_l) * inv_dx;
                }
            }
        }

        for iz in 0..=nz {
            let r_l = iz.saturating_sub(1);
            let r_r = iz.min(nz - 1);
            for ix in 0..nx {
                let j_face = 0.5 * (j_col[r_l * nx + ix] + j_col[r_r * nx + ix]);
                for iy in 0..ny {
                    let lam_b = if iz == 0 {
                        0.0
                    } else {
                        lambda[cell_idx(nx, ny, ix, iy, iz - 1)]
                    };
                    let lam_f = if iz == nz {
                        0.0
                    } else {
                        lambda[cell_idx(nx, ny, ix, iy, iz)]
                    };
                    w_flux[w_idx(nx, ny, ix, iy, iz)] -= j_face * (lam_f - lam_b) * inv_dx;
                }
            }
        }

        for iz in 0..nz {
            for ix in 0..nx {
                let j = j_col[iz * nx + ix];
                let k_col = k_v / j;
                // Ground face (iy = 0) stays impermeable W = 0.
                for iy in 1..ny {
                    let d_ec = eta_centers[iy] - eta_centers[iy - 1];
                    let lam_d = lambda[cell_idx(nx, ny, ix, iy - 1, iz)];
                    let lam_u = lambda[cell_idx(nx, ny, ix, iy, iz)];
                    eta_flux[e_idx(nx, ny, ix, iy, iz)] -= k_col * (lam_u - lam_d) / d_ec;
                }
                // Top lid (iy = ny): Dirichlet λ_top = 0.
                let d_top = 1.0 - eta_centers[ny - 1];
                let lam_d = lambda[cell_idx(nx, ny, ix, ny - 1, iz)];
                eta_flux[e_idx(nx, ny, ix, ny, iz)] -= k_col * (0.0 - lam_d) / d_top;
            }
        }

        // Measure post-projection discrete divergence and reconstruct cell-center
        // Cartesian velocities (u, v_y, w).
        let mut max_divergence = 0.0_f64;
        let mut cell_vel = vec![Vec3::ZERO; h_count * ny];
        for iz in 0..nz {
            for ix in 0..nx {
                let c = iz * nx + ix;
                let j = j_col[c];
                let sx = dh_dx[c];
                let sz = dh_dz[c];
                for iy in 0..ny {
                    let u_l = u_flux[u_idx(nx, ny, ix, iy, iz)];
                    let u_r = u_flux[u_idx(nx, ny, ix + 1, iy, iz)];
                    let w_b = w_flux[w_idx(nx, ny, ix, iy, iz)];
                    let w_f = w_flux[w_idx(nx, ny, ix, iy, iz + 1)];
                    let e_d = eta_flux[e_idx(nx, ny, ix, iy, iz)];
                    let e_u = eta_flux[e_idx(nx, ny, ix, iy + 1, iz)];

                    let div_vol =
                        (u_r - u_l) * inv_dx + (w_f - w_b) * inv_dx + (e_u - e_d) / d_eta[iy];
                    let div_phys = abs(div_vol / j);
                    if div_phys > max_divergence {
                        max_divergence = div_phys;
                    }

                    let u_c = 0.5 * (u_l + u_r) / j;
                    let w_c = 0.5 * (w_b + w_f) / j;
                    let eta_c = eta_centers[iy];
                    let w_contra = 0.5 * (e_d + e_u);
                    let vy_c = w_contra + (1.0 - eta_c) * (u_c * sx + w_c * sz);
                    cell_vel[cell_idx(nx, ny, ix, iy, iz)] = Vec3::new(u_c, vy_c, w_c);
                }
            }
        }

        Ok(Self {
            nx,
            ny,
            nz,
            cell_size,
            y_top,
            eta_faces,
            eta_centers,
            d_eta,
            j_col,
            u_flux,
            w_flux,
            eta_flux,
            cell_vel,
            u_star,
            max_divergence,
        })
    }

    /// Trilinearly interpolates the solved steady wind velocity (m/s) at world
    /// position `pos` over heightfield `heights`.
    pub(crate) fn sample(&self, pos: Vec3, heights: &[f64]) -> Vec3 {
        let fx_raw = pos.x / self.cell_size - 0.5;
        let fz_raw = pos.z / self.cell_size - 0.5;
        let fx = fx_raw.clamp(0.0, (self.nx - 1) as f64);
        let fz = fz_raw.clamp(0.0, (self.nz - 1) as f64);

        let ix0 = (fx as usize).min(self.nx - 1);
        let iz0 = (fz as usize).min(self.nz - 1);
        let ix1 = (ix0 + 1).min(self.nx - 1);
        let iz1 = (iz0 + 1).min(self.nz - 1);
        let tx = fx - ix0 as f64;
        let tz = fz - iz0 as f64;

        let h00 = heights[iz0 * self.nx + ix0];
        let h10 = heights[iz0 * self.nx + ix1];
        let h01 = heights[iz1 * self.nx + ix0];
        let h11 = heights[iz1 * self.nx + ix1];
        let h0 = h00 + (h10 - h00) * tx;
        let h1 = h01 + (h11 - h01) * tx;
        let terrain_h = h0 + (h1 - h0) * tz;

        let agl = pos.y - terrain_h;
        if agl <= 0.0 {
            return Vec3::ZERO;
        }
        let local_j = (self.y_top - terrain_h).max(1e-6);
        let eta = (agl / local_j).clamp(0.0, 1.0);

        // Locate bracketing vertical layer centers and interpolate in ln(η)
        // so neutral logarithmic wind profiles are reconstructed without
        // linear-interpolation sag between stretched vertical layers.
        if eta <= self.eta_centers[0] {
            let frac = (eta / self.eta_centers[0].max(1e-12)).clamp(0.0, 1.0);
            let v_top = self.sample_horiz_layer((ix0, ix1), (iz0, iz1), (tx, tz), 0);
            return v_top * frac;
        }
        if eta >= self.eta_centers[self.ny - 1] {
            return self.sample_horiz_layer((ix0, ix1), (iz0, iz1), (tx, tz), self.ny - 1);
        }

        let mut iy0 = 0;
        for k in 0..(self.ny - 1) {
            if eta <= self.eta_centers[k + 1] {
                iy0 = k;
                break;
            }
        }
        let iy1 = iy0 + 1;
        let e0 = self.eta_centers[iy0].max(1e-12);
        let e1 = self.eta_centers[iy1].max(e0 + 1e-12);
        let ty = (ln(eta / e0) / ln(e1 / e0)).clamp(0.0, 1.0);
        let v0 = self.sample_horiz_layer((ix0, ix1), (iz0, iz1), (tx, tz), iy0);
        let v1 = self.sample_horiz_layer((ix0, ix1), (iz0, iz1), (tx, tz), iy1);
        v0 + (v1 - v0) * ty
    }

    #[inline]
    fn sample_horiz_layer(
        &self,
        ix: (usize, usize),
        iz: (usize, usize),
        t: (f64, f64),
        iy: usize,
    ) -> Vec3 {
        let (ix0, ix1) = ix;
        let (iz0, iz1) = iz;
        let (tx, tz) = t;
        let v00 = self.cell_vel[cell_idx(self.nx, self.ny, ix0, iy, iz0)];
        let v10 = self.cell_vel[cell_idx(self.nx, self.ny, ix1, iy, iz0)];
        let v01 = self.cell_vel[cell_idx(self.nx, self.ny, ix0, iy, iz1)];
        let v11 = self.cell_vel[cell_idx(self.nx, self.ny, ix1, iy, iz1)];
        let v0 = v00 + (v10 - v00) * tx;
        let v1 = v01 + (v11 - v01) * tx;
        v0 + (v1 - v0) * tz
    }
}

/// Near-ground sheltering attenuation on downwind lee slopes.
///
/// Strictly `1.0` on flat terrain, windward slopes, and ridge crests
/// (`slope_along >= 0`), and smoothly reduces initial near-ground velocity on
/// downward-sloping lee sides before the divergence-free projection.
#[inline]
fn lee_shelter_factor(slope_along: f64, agl: f64, depth_below_crest: f64) -> f64 {
    if slope_along >= 0.0 || depth_below_crest <= 0.5 {
        return 1.0;
    }
    let steepness = (-slope_along * 5.0).min(1.0);
    let height_decay = exp(-agl / (depth_below_crest.max(15.0) * 1.4));
    1.0 - 0.65 * steepness * height_decay
}

#[inline]
fn cell_idx(nx: usize, ny: usize, ix: usize, iy: usize, iz: usize) -> usize {
    (iz * nx + ix) * ny + iy
}

#[inline]
fn u_idx(nx: usize, ny: usize, ix: usize, iy: usize, iz: usize) -> usize {
    (iz * (nx + 1) + ix) * ny + iy
}

#[inline]
fn w_idx(nx: usize, ny: usize, ix: usize, iy: usize, iz: usize) -> usize {
    (iz * nx + ix) * ny + iy
}

#[inline]
fn e_idx(nx: usize, ny: usize, ix: usize, iy: usize, iz: usize) -> usize {
    (iz * nx + ix) * (ny + 1) + iy
}

/// Vertical-line preconditioned conjugate gradient solver for the symmetric
/// positive-definite Sherman Poisson equation `A λ = b`.
///
/// Preconditioning each vertical column with an exact Thomas tridiagonal solve
/// removes the vertical-to-horizontal grid-aspect stiffness (`dy << dx`),
/// converging to discrete divergence `< 10⁻⁸ s⁻¹` in ~20–60 iterations.
#[allow(clippy::too_many_arguments)]
fn solve_poisson_pcg(
    nx: usize,
    ny: usize,
    nz: usize,
    cell_size: f64,
    eta_centers: &[f64],
    d_eta: &[f64],
    j_col: &[f64],
    u_flux: &[f64],
    w_flux: &[f64],
    eta_flux: &[f64],
    k_v: f64,
) -> Result<Vec<f64>, WindError> {
    let n = nx * ny * nz;
    let dx2 = cell_size * cell_size;
    let inv_dx = 1.0 / cell_size;

    // Precompute vertical coupling coefficients per layer interface.
    let mut cy_unit = vec![0.0; ny + 1];
    for iy in 1..ny {
        cy_unit[iy] = dx2 * k_v / (eta_centers[iy] - eta_centers[iy - 1]);
    }
    cy_unit[ny] = dx2 * k_v / (1.0 - eta_centers[ny - 1]);

    // Assemble RHS: b = -(dx^2 * d_eta) * div_vol(v0) so that A λ = b yields
    // div_vol(v0 - K ∇λ) = 0 with SPD A (positive diagonal, negative off-diagonals).
    let mut b = vec![0.0; n];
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
                b[idx] = rhs;
                b_norm_sq += rhs * rhs;
            }
        }
    }

    if b_norm_sq <= 1e-30 {
        return Ok(vec![0.0; n]);
    }

    // Precompute horizontal face conductances (column-averaged J).
    let mut jx = vec![0.0; (nx + 1) * nz];
    for iz in 0..nz {
        for ix in 0..=nx {
            let cl = ix.saturating_sub(1);
            let cr = ix.min(nx - 1);
            jx[iz * (nx + 1) + ix] = 0.5 * (j_col[iz * nx + cl] + j_col[iz * nx + cr]);
        }
    }
    let mut jz = vec![0.0; nx * (nz + 1)];
    for iz in 0..=nz {
        let rl = iz.saturating_sub(1);
        let rr = iz.min(nz - 1);
        for ix in 0..nx {
            jz[iz * nx + ix] = 0.5 * (j_col[rl * nx + ix] + j_col[rr * nx + ix]);
        }
    }

    // Precompute vertical Thomas preconditioner diagonals per cell.
    // The column matrix M_{iz,ix} keeps the full diagonal of A and the exact
    // vertical sub/super-diagonals.
    let mut diag = vec![0.0; n];
    for iz in 0..nz {
        for ix in 0..nx {
            let j_inv = 1.0 / j_col[iz * nx + ix];
            let jxl = jx[iz * (nx + 1) + ix];
            let jxr = jx[iz * (nx + 1) + ix + 1];
            let jzb = jz[iz * nx + ix];
            let jzf = jz[(iz + 1) * nx + ix];
            let j_horiz = jxl + jxr + jzb + jzf;
            for iy in 0..ny {
                let c_dn = if iy == 0 { 0.0 } else { cy_unit[iy] * j_inv };
                let c_up = cy_unit[iy + 1] * j_inv;
                diag[cell_idx(nx, ny, ix, iy, iz)] = d_eta[iy] * j_horiz + c_dn + c_up;
            }
        }
    }

    // Pre-factor each vertical column tridiagonal matrix for O(ny) Thomas solves.
    let mut thomas_c_prime = vec![0.0; n];
    let mut thomas_inv_denom = vec![0.0; n];
    for iz in 0..nz {
        for ix in 0..nx {
            let j_inv = 1.0 / j_col[iz * nx + ix];
            let base = (iz * nx + ix) * ny;
            let mut prev_c = 0.0;
            for iy in 0..ny {
                let a_sub = if iy == 0 { 0.0 } else { -cy_unit[iy] * j_inv };
                let c_sup = if iy + 1 == ny {
                    0.0
                } else {
                    -cy_unit[iy + 1] * j_inv
                };
                let denom = diag[base + iy] - a_sub * prev_c;
                let inv_d = 1.0 / denom;
                thomas_inv_denom[base + iy] = inv_d;
                prev_c = c_sup * inv_d;
                thomas_c_prime[base + iy] = prev_c;
            }
        }
    }

    let apply_precond = |r: &[f64], z: &mut [f64]| {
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
    };

    let apply_a = |x: &[f64], ax: &mut [f64]| {
        for iz in 0..nz {
            for ix in 0..nx {
                let j_inv = 1.0 / j_col[iz * nx + ix];
                let jxl = jx[iz * (nx + 1) + ix];
                let jxr = jx[iz * (nx + 1) + ix + 1];
                let jzb = jz[iz * nx + ix];
                let jzf = jz[(iz + 1) * nx + ix];
                let base = (iz * nx + ix) * ny;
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
    };

    let mut x = vec![0.0; n];
    let mut r = b;
    let mut z = vec![0.0; n];
    apply_precond(&r, &mut z);
    let mut p = z.clone();
    let mut ap = vec![0.0; n];

    let mut rz: f64 = r.iter().zip(z.iter()).map(|(ri, zi)| ri * zi).sum();
    let tol_phys = 1e-8;
    let max_iters = (nx + nz + ny).saturating_mul(6).clamp(120, 600);

    for _iter in 0..max_iters {
        // Check physical max divergence |r_i| / (dx^2 * d_eta * J).
        let mut max_div = 0.0_f64;
        for iz in 0..nz {
            for ix in 0..nx {
                let j = j_col[iz * nx + ix];
                let base = (iz * nx + ix) * ny;
                for iy in 0..ny {
                    let d = abs(r[base + iy]) / (dx2 * d_eta[iy] * j);
                    if d > max_div {
                        max_div = d;
                    }
                }
            }
        }
        if max_div <= tol_phys {
            return Ok(x);
        }

        apply_a(&p, &mut ap);
        let p_ap: f64 = p.iter().zip(ap.iter()).map(|(pi, api)| pi * api).sum();
        if p_ap <= 1e-30 || !p_ap.is_finite() {
            break;
        }
        let alpha = rz / p_ap;
        for i in 0..n {
            x[i] += alpha * p[i];
            r[i] -= alpha * ap[i];
        }

        apply_precond(&r, &mut z);
        let rz_new: f64 = r.iter().zip(z.iter()).map(|(ri, zi)| ri * zi).sum();
        if !rz_new.is_finite() {
            return Err(WindError::SolverFailed {
                residual: sqrt(b_norm_sq),
            });
        }
        let beta = if rz.abs() > 1e-30 { rz_new / rz } else { 0.0 };
        for i in 0..n {
            p[i] = z[i] + beta * p[i];
        }
        rz = rz_new;
    }

    // Final divergence check; accept anything strictly under 1e-6 s^-1.
    let mut max_div = 0.0_f64;
    for iz in 0..nz {
        for ix in 0..nx {
            let j = j_col[iz * nx + ix];
            let base = (iz * nx + ix) * ny;
            for iy in 0..ny {
                let d = abs(r[base + iy]) / (dx2 * d_eta[iy] * j);
                if d > max_div {
                    max_div = d;
                }
            }
        }
    }
    if max_div > 1e-6 || !max_div.is_finite() {
        return Err(WindError::SolverFailed { residual: max_div });
    }
    Ok(x)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Verifies that over flat terrain the mass-consistent solver preserves
    /// the exact neutral logarithmic profile with zero discrete divergence.
    #[test]
    fn flat_terrain_preserves_log_law_with_zero_divergence() {
        let nx = 16;
        let nz = 16;
        let ny = 12;
        let heights = vec![0.0; nx * nz];
        let z0 = vec![0.03; nx * nz];
        let disp = vec![0.0; nx * nz];
        let field = MassConsistentField::solve(
            nx,
            ny,
            nz,
            20.0,
            200.0,
            &heights,
            &z0,
            &disp,
            7.08432,
            1.0,
            0.0,
            10.0,
            DEFAULT_ALPHA_RATIO,
        )
        .expect("flat solve should succeed");
        assert!(
            field.max_divergence < 1e-12,
            "div = {}",
            field.max_divergence
        );
        let v = field.sample(Vec3::new(160.0, 10.0, 160.0), &heights);
        assert!((v.x - 7.08432).abs() < 0.05, "got u = {}", v.x);
        assert!(v.y.abs() < 1e-9);
    }

    /// Confirms that a 2D ridge accelerates flow at the crest, shelters the lee
    /// behind it, and satisfies discrete divergence <= 1e-6 s^-1 everywhere.
    #[test]
    fn ridge_crest_speeds_up_and_lee_is_sheltered() {
        let nx = 48;
        let nz = 12;
        let ny = 16;
        let cell_size = 40.0;
        let h_peak = 50.0;
        let half_len = 250.0;
        let cx = (nx as f64 * 0.5) * cell_size;
        let mut heights = vec![0.0; nx * nz];
        for iz in 0..nz {
            for ix in 0..nx {
                let x = (ix as f64 + 0.5) * cell_size - cx;
                let r = x / half_len;
                heights[iz * nx + ix] = h_peak / (1.0 + r * r);
            }
        }
        let z0 = vec![0.03; nx * nz];
        let disp = vec![0.0; nx * nz];
        let field = MassConsistentField::solve(
            nx,
            ny,
            nz,
            cell_size,
            400.0,
            &heights,
            &z0,
            &disp,
            10.0,
            1.0,
            0.0,
            10.0,
            DEFAULT_ALPHA_RATIO,
        )
        .expect("ridge solve should succeed");

        assert!(
            field.max_divergence <= 1e-6,
            "max divergence {} exceeded 1e-6",
            field.max_divergence
        );

        let mid_z = (nz as f64 * 0.5) * cell_size;
        let u_upwind = field
            .sample(Vec3::new(2.0 * cell_size, 10.0, mid_z), &heights)
            .x;
        let u_crest = field
            .sample(Vec3::new(cx, h_peak + 10.0, mid_z), &heights)
            .x;
        let lee_x = cx + 1.1 * half_len;
        let lee_ix = ((lee_x / cell_size) as usize).min(nx - 1);
        let lee_h = heights[(nz / 2) * nx + lee_ix];
        let u_lee = field
            .sample(Vec3::new(lee_x, lee_h + 10.0, mid_z), &heights)
            .x;

        let delta_s = (u_crest - u_upwind) / u_upwind;
        assert!(
            (delta_s - 0.32).abs() <= 0.08,
            "expected ΔS = 0.32 ± 0.08, got {delta_s:.3} (upwind={u_upwind:.2}, crest={u_crest:.2})"
        );
        assert!(
            u_lee < u_upwind,
            "lee wind ({u_lee:.2}) should be slower than upwind ({u_upwind:.2})"
        );
    }
}
