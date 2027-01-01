//! State, input, and snapshot types for [`crate::WindField`].

use alloc::vec::Vec;
use simbiguity_math::{Vec2, Vec3};

use crate::error::{check_finite, check_non_negative, check_positive, WindError};
use crate::mass_consistent::MassConsistentField;
use crate::roughness::estimate_displacement_from_z0;

/// Precomputed steady-field terms for a fixed sample position in a [`crate::WindField`].
///
/// Captures the bilinearly interpolated terrain height, aerodynamic roughness
/// length, local friction velocity, near-ground damping factor, and solved
/// steady base velocity at a point. Valid until the wind field is re-solved via
/// [`crate::WindField::set_mean_wind`], [`crate::WindField::set_roughness_map`],
/// [`simbiguity_core::Snapshot::restore`], or a dirty
/// [`simbiguity_core::Simulation::step`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CachedWindSample {
    /// Steady mass-consistent base wind velocity `(vx, vy, vz)` (m/s).
    pub base_velocity: Vec3,
    /// Bilinearly interpolated terrain elevation `h(x, z)` (m).
    pub terrain_height: f64,
    /// Bilinearly interpolated aerodynamic roughness length `z₀(x, z)` (m).
    pub roughness: f64,
    /// Bilinearly interpolated local friction velocity `u*(x, z)` (m/s).
    pub friction_velocity: f64,
    /// Cached height above ground `pos.y - terrain_height` (m).
    pub(crate) agl: f64,
    /// Cached near-ground turbulence damping factor `((agl - z0) / max(4*z0, 0.5)).clamp(0, 1)`.
    pub(crate) near_ground: f64,
}

/// Validates terrain, roughness, and displacement inputs for [`crate::WindField::with_layers`]
/// and returns the resolved displacement vector.
#[allow(clippy::too_many_arguments)]
#[inline(never)]
pub(crate) fn validate_layer_inputs(
    nx: usize,
    nz: usize,
    ny: usize,
    domain_height: f64,
    heights: &[f64],
    cell_size: f64,
    z0: &[f64],
    displacement: Option<&[f64]>,
) -> Result<Vec<f64>, WindError> {
    if nx < 2 || nz < 2 {
        return Err(WindError::InvalidDimensions {
            reason: "nx and nz must each be >= 2",
        });
    }
    if ny < 2 {
        return Err(WindError::InvalidDimensions {
            reason: "vertical layer count ny must be >= 2",
        });
    }
    let expected = nx.saturating_mul(nz);
    if heights.len() != expected {
        return Err(WindError::InvalidDimensions {
            reason: "heights slice length must equal nx * nz",
        });
    }
    if z0.len() != expected {
        return Err(WindError::InvalidDimensions {
            reason: "z0 slice length must equal nx * nz",
        });
    }
    check_positive("cell_size", cell_size)?;
    check_positive("domain_height", domain_height)?;

    for &h in heights {
        check_finite("height", h)?;
    }
    for &r in z0 {
        check_positive("z0", r)?;
    }
    match displacement {
        Some(d_slice) => {
            if d_slice.len() != expected {
                return Err(WindError::InvalidDimensions {
                    reason: "displacement slice length must equal nx * nz",
                });
            }
            for &d in d_slice {
                check_non_negative("displacement", d)?;
            }
            Ok(d_slice.to_vec())
        }
        None => Ok(z0
            .iter()
            .map(|&r| estimate_displacement_from_z0(r))
            .collect()),
    }
}

/// Observable summary state of a [`crate::WindField`] returned by
/// [`simbiguity_core::Simulation::state`].
#[derive(Debug, Clone, PartialEq)]
pub struct WindState {
    /// Elapsed simulation time (seconds).
    pub elapsed_s: f64,
    /// Configured reference mean wind speed at [`Self::reference_height_m`] (m/s).
    pub mean_speed_m_s: f64,
    /// Meteorological direction the mean wind blows from (degrees clockwise from North).
    pub from_deg: f64,
    /// Reference height above ground for [`Self::mean_speed_m_s`] (m).
    pub reference_height_m: f64,
    /// Horizontal advection offset `(x, z)` accumulated by Taylor's frozen turbulence (m).
    pub advection_m: Vec2,
    /// Maximum discrete divergence `max |∇·v|` of the solved steady base field (s⁻¹).
    pub max_divergence: f64,
}

/// Inputs accepted by [`crate::WindField`] via [`simbiguity_core::Simulation::apply`].
#[derive(Debug, Clone, PartialEq)]
pub enum WindInput {
    /// Updates the regional mean wind speed (m/s), meteorological direction
    /// `from_deg`, and reference height above ground (m), re-solving the
    /// mass-consistent base field.
    SetMeanWind {
        /// Reference speed (m/s, `>= 0`).
        speed_m_s: f64,
        /// Compass bearing the wind blows from (degrees).
        from_deg: f64,
        /// Reference height above ground (m, `> 0`).
        reference_height_m: f64,
    },
    /// Scales the synthetic turbulence amplitude (`1.0` = neutral standard,
    /// `0.0` = laminar steady field).
    SetTurbulenceScale(f64),
}

/// Complete save/restore snapshot of a [`crate::WindField`].
#[derive(Debug, Clone, PartialEq)]
pub struct WindSnapshot {
    pub(crate) state: WindState,
    pub(crate) turbulence_scale: f64,
    pub(crate) dir_x: f64,
    pub(crate) dir_z: f64,
    pub(crate) mean_wind_xz: Vec2,
    pub(crate) solved: MassConsistentField,
    pub(crate) z0: Vec<f64>,
    pub(crate) displacement: Vec<f64>,
    pub(crate) dirty: bool,
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    /// Verifies `validate_layer_inputs` rejects invalid dimensions, lengths, and
    /// negative displacements, and estimates displacement when omitted.
    #[test]
    fn validate_layer_inputs_checks_dimensions_and_estimates_displacement() {
        let h = vec![0.0; 4];
        let z0 = vec![0.03, 0.1, 0.5, 1.0];
        assert!(validate_layer_inputs(1, 2, 2, 100.0, &h, 10.0, &z0, None).is_err());
        assert!(validate_layer_inputs(2, 2, 1, 100.0, &h, 10.0, &z0, None).is_err());
        assert!(validate_layer_inputs(2, 2, 2, 100.0, &[0.0; 3], 10.0, &z0, None).is_err());
        assert!(validate_layer_inputs(2, 2, 2, 100.0, &h, 10.0, &z0, Some(&[-1.0; 4])).is_err());

        let est = validate_layer_inputs(2, 2, 2, 100.0, &h, 10.0, &z0, None).expect("valid");
        let expected_est: Vec<f64> = z0
            .iter()
            .map(|&r| estimate_displacement_from_z0(r))
            .collect();
        assert_eq!(est, expected_est);

        let custom: Vec<f64> = z0.iter().map(|&r| r * 2.5).collect();
        let explicit =
            validate_layer_inputs(2, 2, 2, 100.0, &h, 10.0, &z0, Some(&custom)).expect("valid");
        assert_eq!(explicit, custom);
    }
}
