//! Soil water retention curve (Campbell 1974) and Feddes water-stress response.

use simbiguity_math::float;

use crate::error::PlantError;

/// Permanent wilting point water potential (MPa), standard Feddes threshold.
pub const PERMANENT_WILTING_MPA: f64 = -1.5;

#[inline]
pub(crate) fn clamp_f64(x: f64, lo: f64, hi: f64) -> f64 {
    if x < lo {
        lo
    } else if x > hi {
        hi
    } else {
        x
    }
}

/// Campbell (1974) soil water retention curve relating volumetric water
/// content `θ` (`m³/m³`) and soil matric water potential `ψ` (`MPa`, `<= 0`).
///
/// `ψ(θ) = ψ_e · S_e^(−b)` where `S_e = (θ − θ_r) / (θ_s − θ_r)`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SoilRetention {
    /// Residual volumetric water content `θ_r` (`m³/m³`).
    pub theta_residual: f64,
    /// Saturated volumetric water content `θ_s` (`m³/m³`).
    pub theta_saturated: f64,
    /// Air-entry matric potential `ψ_e` (`MPa`, `< 0`).
    pub psi_air_entry_mpa: f64,
    /// Campbell pore-size distribution exponent `b` (`> 0`).
    pub b_exponent: f64,
}

impl SoilRetention {
    /// Typical garden loam (`θ_r = 0.04`, `θ_s = 0.45`, `ψ_e = −0.004 MPa`, `b = 4.5`).
    pub const fn loam() -> SoilRetention {
        SoilRetention {
            theta_residual: 0.04,
            theta_saturated: 0.45,
            psi_air_entry_mpa: -0.004,
            b_exponent: 4.5,
        }
    }

    /// Free-draining sandy loam (`θ_r = 0.03`, `θ_s = 0.41`, `ψ_e = −0.0022 MPa`, `b = 3.6`).
    pub const fn sandy_loam() -> SoilRetention {
        SoilRetention {
            theta_residual: 0.03,
            theta_saturated: 0.41,
            psi_air_entry_mpa: -0.0022,
            b_exponent: 3.6,
        }
    }

    /// Water-retentive clay loam (`θ_r = 0.07`, `θ_s = 0.48`, `ψ_e = −0.006 MPa`, `b = 5.4`).
    pub const fn clay_loam() -> SoilRetention {
        SoilRetention {
            theta_residual: 0.07,
            theta_saturated: 0.48,
            psi_air_entry_mpa: -0.006,
            b_exponent: 5.4,
        }
    }

    /// Validates that retention curve parameters are finite and physically ordered.
    pub fn validate(&self) -> Result<(), PlantError> {
        if !(self.theta_residual.is_finite()
            && self.theta_saturated.is_finite()
            && self.theta_residual >= 0.0
            && self.theta_saturated > self.theta_residual
            && self.theta_saturated <= 1.0)
        {
            return Err(PlantError::InvalidParameter(
                "soil theta_residual/theta_saturated out of range",
            ));
        }
        if !(self.psi_air_entry_mpa.is_finite() && self.psi_air_entry_mpa < 0.0) {
            return Err(PlantError::InvalidParameter(
                "soil psi_air_entry_mpa must be finite and < 0",
            ));
        }
        if !(self.b_exponent.is_finite() && self.b_exponent > 0.2) {
            return Err(PlantError::InvalidParameter(
                "soil b_exponent must be finite and > 0.2",
            ));
        }
        Ok(())
    }

    /// Converts volumetric water content `θ` (`m³/m³`) to matric potential `ψ` (`MPa`).
    pub fn potential_from_content(&self, theta: f64) -> f64 {
        if !theta.is_finite() {
            return -20.0;
        }
        if theta >= self.theta_saturated {
            return self.psi_air_entry_mpa;
        }
        let span = self.theta_saturated - self.theta_residual;
        let se = clamp_f64((theta - self.theta_residual) / span, 1.0e-4, 1.0);
        let psi = self.psi_air_entry_mpa * float::powf(se, -self.b_exponent);
        clamp_f64(psi, -20.0, self.psi_air_entry_mpa)
    }

    /// Converts matric water potential `ψ` (`MPa`, `<= 0`) to volumetric water content `θ`.
    pub fn content_from_potential(&self, psi_mpa: f64) -> f64 {
        if !psi_mpa.is_finite() {
            return self.theta_residual;
        }
        if psi_mpa >= self.psi_air_entry_mpa {
            return self.theta_saturated;
        }
        let ratio = (psi_mpa / self.psi_air_entry_mpa).max(1.0);
        let se = float::powf(ratio, -1.0 / self.b_exponent);
        let span = self.theta_saturated - self.theta_residual;
        clamp_f64(
            self.theta_residual + se * span,
            self.theta_residual,
            self.theta_saturated,
        )
    }
}

/// Feddes water-stress reduction factor `α(ψ) ∈ [0, 1]`.
///
/// Returns `1.0` in unstressed wet soil (`ψ >= stress_onset_mpa`), strictly
/// `0.0` at or drier than the permanent wilting point (`ψ <= wilting_mpa`,
/// default `−1.5 MPa`), and ramps linearly in between.
pub fn feddes_alpha(psi_mpa: f64, stress_onset_mpa: f64, wilting_mpa: f64) -> f64 {
    if !psi_mpa.is_finite() || psi_mpa <= wilting_mpa {
        return 0.0;
    }
    if psi_mpa >= stress_onset_mpa {
        return 1.0;
    }
    let denom = stress_onset_mpa - wilting_mpa;
    if denom <= 0.0 {
        return 0.0;
    }
    clamp_f64((psi_mpa - wilting_mpa) / denom, 0.0, 1.0)
}
