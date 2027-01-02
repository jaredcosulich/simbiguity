//! Terrain slope/friction setup, initial staggered boundary-layer fluxes,
//! Lagrange-multiplier flux projection, and cell-centre velocity reconstruction
//! for the Sherman (1978) mass-consistent wind solver.

use simbiguity_math::float::{abs, exp};
use simbiguity_math::Vec3;

use crate::profile::{blended_friction_velocity, friction_velocity_from_speed, log_law_speed};
use crate::roughness::SurfaceCover;

use super::{
    cell_idx, e_idx, u_idx, w_idx, MassConsistentField, MassConsistentScratch, BLENDING_HEIGHT_M,
};

/// Near-ground sheltering attenuation on downwind lee slopes.
///
/// Strictly `1.0` on flat terrain, windward slopes, and ridge crests
/// (`slope_along >= 0`), and smoothly reduces initial near-ground velocity on
/// downward-sloping lee sides before the divergence-free projection.
#[inline]
pub(super) fn lee_shelter_factor(slope_along: f64, agl: f64, depth_below_crest: f64) -> f64 {
    if slope_along >= 0.0 || depth_below_crest <= 0.5 {
        return 1.0;
    }
    let steepness = (-slope_along * 5.0).min(1.0);
    let height_decay = exp(-agl / (depth_below_crest.max(15.0) * 1.4));
    1.0 - 0.65 * steepness * height_decay
}

/// Updates `field.y_top`, `field.j_col`, terrain slopes `scratch.dh_dx` /
/// `scratch.dh_dz`, and local friction velocities `field.u_star`.
/// Returns `h_max`, the peak terrain elevation across the domain.
#[allow(clippy::too_many_arguments)]
#[inline(never)]
pub(super) fn compute_terrain_and_friction(
    field: &mut MassConsistentField,
    scratch: &mut MassConsistentScratch,
    domain_height: f64,
    heights: &[f64],
    z0: &[f64],
    displacement: &[f64],
    mean_speed: f64,
    ref_height: f64,
) -> f64 {
    let nx = field.nx;
    let nz = field.nz;
    let cell_size = field.cell_size;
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
    field.y_top = h_max + domain_height.max(relief * 2.5).max(80.0);

    for (j, &h) in field.j_col.iter_mut().zip(heights.iter()) {
        *j = field.y_top - h;
    }

    // Compute terrain slopes dh/dx and dh/dz at cell centers.
    for iz in 0..nz {
        for ix in 0..nx {
            let xm = ix.saturating_sub(1);
            let xp = (ix + 1).min(nx - 1);
            let zm = iz.saturating_sub(1);
            let zp = (iz + 1).min(nz - 1);
            let span_x = ((xp - xm).max(1) as f64) * cell_size;
            let span_z = ((zp - zm).max(1) as f64) * cell_size;
            scratch.dh_dx[iz * nx + ix] = (heights[iz * nx + xp] - heights[iz * nx + xm]) / span_x;
            scratch.dh_dz[iz * nx + ix] = (heights[zp * nx + ix] - heights[zm * nx + ix]) / span_z;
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

    #[cfg(not(target_arch = "wasm32"))]
    if uniform_roughness
        && displacement
            .iter()
            .all(|&d| d.to_bits() == displacement[0].to_bits())
    {
        let us = friction_velocity_from_speed(mean_speed, ref_height, z0[0], displacement[0]);
        field.u_star.fill(us);
        return h_max;
    }
    for i in 0..h_count {
        let us = if uniform_roughness {
            friction_velocity_from_speed(mean_speed, ref_height, z0[i], displacement[i])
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
        field.u_star[i] = us;
    }
    h_max
}

/// Populates initial staggered X-face Jacobian fluxes `U0 = J_x * u0`.
#[allow(clippy::too_many_arguments)]
#[inline(never)]
pub(super) fn populate_x_fluxes(
    field: &MassConsistentField,
    scratch: &mut MassConsistentScratch,
    heights: &[f64],
    z0: &[f64],
    displacement: &[f64],
    dir_x: f64,
    dir_z: f64,
    h_max: f64,
) {
    let nx = field.nx;
    let ny = field.ny;
    let nz = field.nz;
    for iz in 0..nz {
        for ix in 0..=nx {
            let c_l = ix.saturating_sub(1);
            let c_r = ix.min(nx - 1);
            let il = iz * nx + c_l;
            let ir = iz * nx + c_r;
            let j_face = 0.5 * (field.j_col[il] + field.j_col[ir]);
            let z0_face = 0.5 * (z0[il] + z0[ir]);
            let d_face = 0.5 * (displacement[il] + displacement[ir]);
            let us_face = 0.5 * (field.u_star[il] + field.u_star[ir]);
            let slope_along = 0.5 * (scratch.dh_dx[il] + scratch.dh_dx[ir]) * dir_x
                + 0.5 * (scratch.dh_dz[il] + scratch.dh_dz[ir]) * dir_z;
            let h_face = 0.5 * (heights[il] + heights[ir]);
            let depth = h_max - h_face;
            let has_lee = slope_along < 0.0 && depth > 0.5;
            let base = u_idx(nx, ny, ix, 0, iz);
            let dst = &mut scratch.u_flux[base..base + ny];
            let eta = &field.eta_centers[..ny];
            #[cfg(not(target_arch = "wasm32"))]
            if has_lee {
                for iy in 0..ny {
                    let agl = j_face * eta[iy];
                    let speed = log_law_speed(agl, us_face, z0_face, d_face)
                        * lee_shelter_factor(slope_along, agl, depth);
                    dst[iy] = j_face * speed * dir_x;
                }
            } else {
                for iy in 0..ny {
                    let agl = j_face * eta[iy];
                    let speed = log_law_speed(agl, us_face, z0_face, d_face);
                    dst[iy] = j_face * speed * dir_x;
                }
            }
            #[cfg(target_arch = "wasm32")]
            for iy in 0..ny {
                let agl = j_face * eta[iy];
                let lee = if has_lee {
                    lee_shelter_factor(slope_along, agl, depth)
                } else {
                    1.0
                };
                let speed = log_law_speed(agl, us_face, z0_face, d_face) * lee;
                dst[iy] = j_face * speed * dir_x;
            }
        }
    }
}

/// Populates initial staggered Z-face Jacobian fluxes `V0 = J_z * w0`.
#[allow(clippy::too_many_arguments)]
#[inline(never)]
pub(super) fn populate_z_fluxes(
    field: &MassConsistentField,
    scratch: &mut MassConsistentScratch,
    heights: &[f64],
    z0: &[f64],
    displacement: &[f64],
    dir_x: f64,
    dir_z: f64,
    h_max: f64,
) {
    let nx = field.nx;
    let ny = field.ny;
    let nz = field.nz;
    for iz in 0..=nz {
        let r_l = iz.saturating_sub(1);
        let r_r = iz.min(nz - 1);
        for ix in 0..nx {
            let il = r_l * nx + ix;
            let ir = r_r * nx + ix;
            let j_face = 0.5 * (field.j_col[il] + field.j_col[ir]);
            let z0_face = 0.5 * (z0[il] + z0[ir]);
            let d_face = 0.5 * (displacement[il] + displacement[ir]);
            let us_face = 0.5 * (field.u_star[il] + field.u_star[ir]);
            let slope_along = 0.5 * (scratch.dh_dx[il] + scratch.dh_dx[ir]) * dir_x
                + 0.5 * (scratch.dh_dz[il] + scratch.dh_dz[ir]) * dir_z;
            let h_face = 0.5 * (heights[il] + heights[ir]);
            let depth = h_max - h_face;
            let has_lee = slope_along < 0.0 && depth > 0.5;
            let base = w_idx(nx, ny, ix, 0, iz);
            let dst = &mut scratch.w_flux[base..base + ny];
            let eta = &field.eta_centers[..ny];
            #[cfg(not(target_arch = "wasm32"))]
            if has_lee {
                for iy in 0..ny {
                    let agl = j_face * eta[iy];
                    let speed = log_law_speed(agl, us_face, z0_face, d_face)
                        * lee_shelter_factor(slope_along, agl, depth);
                    dst[iy] = j_face * speed * dir_z;
                }
            } else {
                for iy in 0..ny {
                    let agl = j_face * eta[iy];
                    let speed = log_law_speed(agl, us_face, z0_face, d_face);
                    dst[iy] = j_face * speed * dir_z;
                }
            }
            #[cfg(target_arch = "wasm32")]
            for iy in 0..ny {
                let agl = j_face * eta[iy];
                let lee = if has_lee {
                    lee_shelter_factor(slope_along, agl, depth)
                } else {
                    1.0
                };
                let speed = log_law_speed(agl, us_face, z0_face, d_face) * lee;
                dst[iy] = j_face * speed * dir_z;
            }
        }
    }
}

/// Populates initial staggered X-face Jacobian fluxes `U0 = J_x * u0` for a
/// spatially uniform horizontal velocity component `u0` without lee sheltering.
#[cfg(test)]
#[inline(never)]
pub(super) fn populate_uniform_x_fluxes(
    field: &MassConsistentField,
    scratch: &mut MassConsistentScratch,
    u0: f64,
) {
    let nx = field.nx;
    let ny = field.ny;
    let nz = field.nz;
    for iz in 0..nz {
        for ix in 0..=nx {
            let c_l = ix.saturating_sub(1);
            let c_r = ix.min(nx - 1);
            let j_face = 0.5 * (field.j_col[iz * nx + c_l] + field.j_col[iz * nx + c_r]);
            let base = u_idx(nx, ny, ix, 0, iz);
            scratch.u_flux[base..base + ny].fill(j_face * u0);
        }
    }
}

/// Populates initial staggered Z-face Jacobian fluxes `V0 = J_z * w0` for a
/// spatially uniform horizontal velocity component `w0` without lee sheltering.
#[cfg(test)]
#[inline(never)]
pub(super) fn populate_uniform_z_fluxes(
    field: &MassConsistentField,
    scratch: &mut MassConsistentScratch,
    w0: f64,
) {
    let nx = field.nx;
    let ny = field.ny;
    let nz = field.nz;
    for iz in 0..=nz {
        let r_l = iz.saturating_sub(1);
        let r_r = iz.min(nz - 1);
        for ix in 0..nx {
            let j_face = 0.5 * (field.j_col[r_l * nx + ix] + field.j_col[r_r * nx + ix]);
            let base = w_idx(nx, ny, ix, 0, iz);
            scratch.w_flux[base..base + ny].fill(j_face * w0);
        }
    }
}

/// Populates initial contravariant vertical fluxes `W0` across `η`-faces:
/// `W0 = 0` at impermeable ground (`iy = 0`) and `-(1 - η)(u0·dh/dx + w0·dh/dz)` above.
#[inline(never)]
pub(super) fn populate_eta_fluxes(
    field: &MassConsistentField,
    scratch: &mut MassConsistentScratch,
) {
    let nx = field.nx;
    let ny = field.ny;
    let nz = field.nz;
    for iz in 0..nz {
        for ix in 0..nx {
            let c = iz * nx + ix;
            let j = field.j_col[c];
            let sx = scratch.dh_dx[c];
            let sz = scratch.dh_dz[c];
            scratch.eta_flux[e_idx(nx, ny, ix, 0, iz)] = 0.0;
            for iy in 1..=ny {
                let eta = field.eta_faces[iy];
                let (u_h, w_h) = if iy < ny {
                    let u_below = 0.5
                        * (scratch.u_flux[u_idx(nx, ny, ix, iy - 1, iz)]
                            + scratch.u_flux[u_idx(nx, ny, ix + 1, iy - 1, iz)])
                        / j;
                    let u_above = 0.5
                        * (scratch.u_flux[u_idx(nx, ny, ix, iy, iz)]
                            + scratch.u_flux[u_idx(nx, ny, ix + 1, iy, iz)])
                        / j;
                    let w_below = 0.5
                        * (scratch.w_flux[w_idx(nx, ny, ix, iy - 1, iz)]
                            + scratch.w_flux[w_idx(nx, ny, ix, iy - 1, iz + 1)])
                        / j;
                    let w_above = 0.5
                        * (scratch.w_flux[w_idx(nx, ny, ix, iy, iz)]
                            + scratch.w_flux[w_idx(nx, ny, ix, iy, iz + 1)])
                        / j;
                    (0.5 * (u_below + u_above), 0.5 * (w_below + w_above))
                } else {
                    (0.0, 0.0)
                };
                scratch.eta_flux[e_idx(nx, ny, ix, iy, iz)] = -(1.0 - eta) * (u_h * sx + w_h * sz);
            }
        }
    }
}

/// Projects staggered fluxes `u_flux`, `w_flux`, and `eta_flux` using the
/// solved Lagrange multiplier `scratch.x`.
#[inline(never)]
pub(super) fn project_fluxes(
    field: &MassConsistentField,
    scratch: &mut MassConsistentScratch,
    k_v: f64,
) {
    let nx = field.nx;
    let ny = field.ny;
    let nz = field.nz;
    let inv_dx = 1.0 / field.cell_size;

    for iz in 0..nz {
        for ix in 0..=nx {
            let c_l = ix.saturating_sub(1);
            let c_r = ix.min(nx - 1);
            let j_face = 0.5 * (field.j_col[iz * nx + c_l] + field.j_col[iz * nx + c_r]);
            for iy in 0..ny {
                let lam_l = if ix == 0 {
                    0.0
                } else {
                    scratch.x[cell_idx(nx, ny, ix - 1, iy, iz)]
                };
                let lam_r = if ix == nx {
                    0.0
                } else {
                    scratch.x[cell_idx(nx, ny, ix, iy, iz)]
                };
                scratch.u_flux[u_idx(nx, ny, ix, iy, iz)] -= j_face * (lam_r - lam_l) * inv_dx;
            }
        }
    }

    for iz in 0..=nz {
        let r_l = iz.saturating_sub(1);
        let r_r = iz.min(nz - 1);
        for ix in 0..nx {
            let j_face = 0.5 * (field.j_col[r_l * nx + ix] + field.j_col[r_r * nx + ix]);
            for iy in 0..ny {
                let lam_b = if iz == 0 {
                    0.0
                } else {
                    scratch.x[cell_idx(nx, ny, ix, iy, iz - 1)]
                };
                let lam_f = if iz == nz {
                    0.0
                } else {
                    scratch.x[cell_idx(nx, ny, ix, iy, iz)]
                };
                scratch.w_flux[w_idx(nx, ny, ix, iy, iz)] -= j_face * (lam_f - lam_b) * inv_dx;
            }
        }
    }

    for iz in 0..nz {
        for ix in 0..nx {
            let j = field.j_col[iz * nx + ix];
            let k_col = k_v / j;
            // Ground face (iy = 0) stays impermeable W = 0.
            for iy in 1..ny {
                let d_ec = field.eta_centers[iy] - field.eta_centers[iy - 1];
                let lam_d = scratch.x[cell_idx(nx, ny, ix, iy - 1, iz)];
                let lam_u = scratch.x[cell_idx(nx, ny, ix, iy, iz)];
                scratch.eta_flux[e_idx(nx, ny, ix, iy, iz)] -= k_col * (lam_u - lam_d) / d_ec;
            }
            // Top lid (iy = ny): Dirichlet λ_top = 0.
            let d_top = 1.0 - field.eta_centers[ny - 1];
            let lam_d = scratch.x[cell_idx(nx, ny, ix, ny - 1, iz)];
            scratch.eta_flux[e_idx(nx, ny, ix, ny, iz)] -= k_col * (0.0 - lam_d) / d_top;
        }
    }
}

/// Reconstructs cell-centred Cartesian velocities `(u, v_y, w)` into
/// `field.cell_vel` and returns the post-projection `max |∇·v|`.
#[inline(never)]
pub(super) fn reconstruct_cell_velocities(
    field: &mut MassConsistentField,
    scratch: &MassConsistentScratch,
) -> f64 {
    let nx = field.nx;
    let ny = field.ny;
    let nz = field.nz;
    let inv_dx = 1.0 / field.cell_size;
    let mut max_divergence = 0.0_f64;
    for iz in 0..nz {
        for ix in 0..nx {
            let c = iz * nx + ix;
            let j = field.j_col[c];
            let sx = scratch.dh_dx[c];
            let sz = scratch.dh_dz[c];
            for iy in 0..ny {
                let u_l = scratch.u_flux[u_idx(nx, ny, ix, iy, iz)];
                let u_r = scratch.u_flux[u_idx(nx, ny, ix + 1, iy, iz)];
                let w_b = scratch.w_flux[w_idx(nx, ny, ix, iy, iz)];
                let w_f = scratch.w_flux[w_idx(nx, ny, ix, iy, iz + 1)];
                let e_d = scratch.eta_flux[e_idx(nx, ny, ix, iy, iz)];
                let e_u = scratch.eta_flux[e_idx(nx, ny, ix, iy + 1, iz)];

                let div_vol =
                    (u_r - u_l) * inv_dx + (w_f - w_b) * inv_dx + (e_u - e_d) / field.d_eta[iy];
                let div_phys = abs(div_vol / j);
                if div_phys > max_divergence {
                    max_divergence = div_phys;
                }

                let u_c = 0.5 * (u_l + u_r) / j;
                let w_c = 0.5 * (w_b + w_f) / j;
                let eta_c = field.eta_centers[iy];
                let w_contra = 0.5 * (e_d + e_u);
                let vy_c = w_contra + (1.0 - eta_c) * (u_c * sx + w_c * sz);
                field.cell_vel[cell_idx(nx, ny, ix, iy, iz)] = Vec3::new(u_c, vy_c, w_c);
            }
        }
    }
    max_divergence
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    /// Verifies `lee_shelter_factor` is unity on flat/windward slopes and
    /// strictly attenuates downwind lee slopes near the ground.
    #[test]
    fn lee_shelter_factor_attenuates_only_lee_slopes() {
        assert_eq!(lee_shelter_factor(0.0, 5.0, 40.0), 1.0);
        assert_eq!(lee_shelter_factor(0.2, 5.0, 40.0), 1.0);
        assert_eq!(lee_shelter_factor(-0.2, 5.0, 0.2), 1.0);
        let sheltered = lee_shelter_factor(-0.2, 5.0, 40.0);
        let high = lee_shelter_factor(-0.2, 200.0, 40.0);
        assert!(sheltered > 0.35 && sheltered < 1.0);
        assert!(high > sheltered);
    }

    /// Verifies `compute_terrain_and_friction` computes exact linear slopes and
    /// positive column thicknesses across a sloped ramp.
    #[test]
    fn compute_terrain_and_friction_measures_ramp_slopes() {
        let (nx, ny, nz) = (4, 4, 4);
        let cell = 10.0;
        let mut heights = vec![0.0; nx * nz];
        for iz in 0..nz {
            for ix in 0..nx {
                heights[iz * nx + ix] = ix as f64 * 2.0; // dh/dx = 0.2
            }
        }
        let z0 = vec![0.03; nx * nz];
        let disp = vec![0.0; nx * nz];
        let mut field = MassConsistentField::new(nx, ny, nz, cell);
        let mut scratch = MassConsistentScratch::new(nx, ny, nz);
        let h_max = compute_terrain_and_friction(
            &mut field,
            &mut scratch,
            100.0,
            &heights,
            &z0,
            &disp,
            8.0,
            10.0,
        );
        assert_eq!(h_max, 6.0);
        assert!((scratch.dh_dx[1] - 0.2).abs() < 1e-12);
        assert!(scratch.dh_dz[1].abs() < 1e-12);
        assert!(field.u_star.iter().all(|&u| u > 0.0));
    }

    /// Verifies `populate_uniform_x_fluxes` and `populate_uniform_z_fluxes`
    /// fill every staggered face with `J_face * u0` / `J_face * w0` across
    /// positive, negative, and zero winds over sloped terrain without lee
    /// sheltering.
    #[test]
    fn populate_uniform_fluxes_match_face_jacobian_times_speed() {
        let (nx, ny, nz) = (4, 5, 3);
        let cell = 20.0;
        let mut heights = vec![0.0; nx * nz];
        for iz in 0..nz {
            for ix in 0..nx {
                heights[iz * nx + ix] = (ix as f64) * 3.0 - (iz as f64) * 1.5;
            }
        }
        let z0 = vec![0.03; nx * nz];
        let disp = vec![0.0; nx * nz];
        let mut field = MassConsistentField::new(nx, ny, nz, cell);
        let mut scratch = MassConsistentScratch::new(nx, ny, nz);
        compute_terrain_and_friction(
            &mut field,
            &mut scratch,
            100.0,
            &heights,
            &z0,
            &disp,
            10.0,
            10.0,
        );

        for (u0, w0) in [(10.0, -4.0), (0.0, 0.0), (-7.5, 2.25)] {
            populate_uniform_x_fluxes(&field, &mut scratch, u0);
            populate_uniform_z_fluxes(&field, &mut scratch, w0);

            for iz in 0..nz {
                for ix in 0..=nx {
                    let c_l = ix.saturating_sub(1);
                    let c_r = ix.min(nx - 1);
                    let j_face = 0.5 * (field.j_col[iz * nx + c_l] + field.j_col[iz * nx + c_r]);
                    for iy in 0..ny {
                        let got = scratch.u_flux[u_idx(nx, ny, ix, iy, iz)];
                        assert!((got - j_face * u0).abs() < 1e-12);
                    }
                }
            }

            for iz in 0..=nz {
                let r_l = iz.saturating_sub(1);
                let r_r = iz.min(nz - 1);
                for ix in 0..nx {
                    let j_face = 0.5 * (field.j_col[r_l * nx + ix] + field.j_col[r_r * nx + ix]);
                    for iy in 0..ny {
                        let got = scratch.w_flux[w_idx(nx, ny, ix, iy, iz)];
                        assert!((got - j_face * w0).abs() < 1e-12);
                    }
                }
            }
        }
    }
}
