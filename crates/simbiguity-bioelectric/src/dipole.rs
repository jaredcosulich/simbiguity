//! Current dipoles and electric potential in an infinite homogeneous medium.
//!
//! A **current dipole** is the macroscopic equivalent of a small patch of
//! aligned neural or cardiac current: a source and sink separated by a tiny
//! displacement, described by its location `r_0` (in metres) and dipole moment
//! vector `p` (in A·m; typical cortical activity is on the order of 10 nA·m).
//!
//! In an unbounded homogeneous isotropic conductor of conductivity `σ` (S/m),
//! quasi-static conservation of current (`∇ · J = 0`) yields the closed-form
//! potential:
//!
//! ```text
//! V(r) = (p · (r - r_0)) / (4π σ |r - r_0|³)
//! ```
//!
//! Reference: Malmivuo & Plonsey, *Bioelectromagnetism*, ch. 7–8
//! (<https://www.bem.fi/book/>).

use core::f64::consts::PI;
use simbiguity_math::Vec3;

use crate::error::BioelectricError;

/// Typical grey-matter / brain conductivity in S/m (Geddes & Baker 1967;
/// Rush & Driscoll 1968; Malmivuo & Plonsey).
pub const BRAIN_CONDUCTIVITY: f64 = 0.33;

/// Typical cerebrospinal fluid (CSF) conductivity in S/m (Baumann et al. 1997).
pub const CSF_CONDUCTIVITY: f64 = 1.79;

/// Typical human skull conductivity in S/m (~1/80 of brain conductivity,
/// Rush & Driscoll 1968).
pub const SKULL_CONDUCTIVITY: f64 = 0.0042;

/// Typical scalp conductivity in S/m (Rush & Driscoll 1968; Malmivuo & Plonsey).
pub const SCALP_CONDUCTIVITY: f64 = 0.33;

/// Typical homogeneous torso conductivity in S/m for ECG models
/// (Malmivuo & Plonsey, ch. 15).
pub const TORSO_CONDUCTIVITY: f64 = 0.22;

/// A point current dipole inside a conducting volume.
///
/// `position` is measured in metres from the conductor origin, and `moment` is
/// measured in ampere-metres (A·m).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CurrentDipole {
    /// Location of the dipole in metres.
    pub position: Vec3,
    /// Dipole moment vector in A·m (pointing from sink to source).
    pub moment: Vec3,
}

impl CurrentDipole {
    /// Creates a current dipole at `position` (m) with moment `moment` (A·m).
    pub const fn new(position: Vec3, moment: Vec3) -> Self {
        Self { position, moment }
    }

    /// Magnitude `|p|` of the dipole moment in A·m.
    pub fn moment_magnitude(&self) -> f64 {
        self.moment.length()
    }

    /// Validates that both position and moment have finite components.
    pub(crate) fn validate(&self) -> Result<(), BioelectricError> {
        if self.position.is_finite() && self.moment.is_finite() {
            Ok(())
        } else {
            Err(BioelectricError::NonFiniteInput)
        }
    }

    /// Radial component of the dipole moment along `position` (in A·m).
    /// Returns `0.0` for a dipole at the origin (where no radial direction is defined).
    pub fn radial_component(&self) -> f64 {
        match self.position.normalize() {
            Some(r_hat) => self.moment.dot(r_hat),
            None => 0.0,
        }
    }

    /// Tangential component of the dipole moment perpendicular to `position` (in A·m).
    /// For a dipole at the origin, returns the full moment vector.
    pub fn tangential_component(&self) -> Vec3 {
        match self.position.normalize() {
            Some(r_hat) => self.moment - r_hat * self.moment.dot(r_hat),
            None => self.moment,
        }
    }
}

/// Validates a strictly positive finite conductivity (S/m).
pub(crate) fn validate_conductivity(conductivity: f64) -> Result<(), BioelectricError> {
    if !conductivity.is_finite() {
        return Err(BioelectricError::NonFiniteInput);
    }
    if conductivity <= 0.0 {
        return Err(BioelectricError::NonPositiveConductivity { conductivity });
    }
    Ok(())
}

/// Electric potential (in volts) produced by `dipole` at `sensor` (in metres)
/// inside an infinite homogeneous isotropic medium of `conductivity` (S/m).
///
/// Uses `V(r) = (p · d) / (4π σ |d|³)` where `d = r - r_0`.
pub fn infinite_medium_potential(
    dipole: &CurrentDipole,
    sensor: Vec3,
    conductivity: f64,
) -> Result<f64, BioelectricError> {
    dipole.validate()?;
    if !sensor.is_finite() {
        return Err(BioelectricError::NonFiniteInput);
    }
    validate_conductivity(conductivity)?;

    let d = sensor - dipole.position;
    let dist_sq = d.length_squared();
    let dist = d.length();
    if dist <= 1e-15 {
        return Err(BioelectricError::SingularObservation);
    }
    Ok(dipole.moment.dot(d) / (4.0 * PI * conductivity * dist_sq * dist))
}
