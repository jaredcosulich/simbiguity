//! Magnetoencephalography (MEG) forward model by the Sarvas (1987) formula.
//!
//! Outside any spherically symmetric conductor centered at the origin
//! (regardless of how many concentric shells or what their conductivities are),
//! a current dipole `p` at `r_0` produces the magnetic field (in tesla):
//!
//! ```text
//! B(r) = (μ_0 / 4π F²) · [ F · (p × r_0) - ((p × r_0) · r) · ∇F ]
//! ```
//!
//! where `a = r - r_0`, `F = a (r·a + a·r)` (with `a = |a|`, `r = |r|`), and
//! `μ_0 / 4π = 10⁻⁷ T·m/A`.
//!
//! Two landmark consequences drop straight out of the factor `p × r_0`:
//! - A **radial dipole** (`p ∥ r_0`) produces **zero** magnetic field outside the sphere.
//! - Any **central dipole** (`r_0 = 0`) produces **zero** magnetic field outside the sphere.
//!
//! Reference: Sarvas, J. (1987), *Basic mathematical and electromagnetic concepts
//! of the biomagnetic inverse problem*, Phys. Med. Biol. 32(1), 11–22
//! (<https://doi.org/10.1088/0031-9155/32/1/004>).

use simbiguity_math::Vec3;

use crate::dipole::CurrentDipole;
use crate::error::BioelectricError;

/// Magnetic constant `μ_0 / (4π)` in T·m/A (exact SI pre-2019 value, accurate to
/// better than 10⁻⁹ against CODATA 2018).
pub const MU_0_OVER_4PI: f64 = 1e-7;

/// Tolerance allowing a sensor placed right on the sphere boundary.
const EXTERIOR_EPS: f64 = 1e-6;

/// Full 3D magnetic field vector `B(r)` (in tesla) outside a spherically
/// symmetric conductor of `conductor_radius` (m), using Sarvas (1987) eq. 25.
///
/// Validates that the dipole lies strictly inside `conductor_radius` and that
/// the magnetometer `sensor` lies on or outside `conductor_radius`.
pub fn sarvas_field(
    dipole: &CurrentDipole,
    sensor: Vec3,
    conductor_radius: f64,
) -> Result<Vec3, BioelectricError> {
    dipole.validate()?;
    if !sensor.is_finite() || !conductor_radius.is_finite() {
        return Err(BioelectricError::NonFiniteInput);
    }
    if conductor_radius <= 0.0 {
        return Err(BioelectricError::InvalidShellRadii);
    }

    let r0_len = dipole.position.length();
    if r0_len >= conductor_radius {
        return Err(BioelectricError::SourceOutsideConductor {
            distance: r0_len,
            limit: conductor_radius,
        });
    }

    let r_len = sensor.length();
    if r_len < conductor_radius * (1.0 - EXTERIOR_EPS) {
        return Err(BioelectricError::SensorInsideConductor {
            distance: r_len,
            radius: conductor_radius,
        });
    }

    // p × r_0 vanishes identically for any radial or central dipole.
    let p_cross_r0 = dipole.moment.cross(dipole.position);
    if p_cross_r0.length_squared() == 0.0 {
        return Ok(Vec3::ZERO);
    }

    let a_vec = sensor - dipole.position;
    let a = a_vec.length();
    if a <= 1e-15 {
        return Err(BioelectricError::SingularObservation);
    }

    let a_dot_r = a_vec.dot(sensor);
    let f = a * (r_len * a + a_dot_r);
    if f <= 0.0 || !f.is_finite() {
        return Err(BioelectricError::SingularObservation);
    }

    let c1 = (a * a) / r_len + a_dot_r / a + 2.0 * a + 2.0 * r_len;
    let c2 = a + 2.0 * r_len + a_dot_r / a;
    let grad_f = sensor * c1 - dipole.position * c2;

    let numerator = p_cross_r0 * f - grad_f * p_cross_r0.dot(sensor);
    Ok(numerator * (MU_0_OVER_4PI / (f * f)))
}

/// Radial component `B_r(r) = B(r) · r̂` (in tesla) of the Sarvas magnetic field
/// at magnetometer position `sensor` (m).
pub fn sarvas_radial_field(
    dipole: &CurrentDipole,
    sensor: Vec3,
    conductor_radius: f64,
) -> Result<f64, BioelectricError> {
    let b = sarvas_field(dipole, sensor, conductor_radius)?;
    let Some(r_hat) = sensor.normalize() else {
        return Err(BioelectricError::SensorInsideConductor {
            distance: 0.0,
            radius: conductor_radius,
        });
    };
    Ok(b.dot(r_hat))
}
