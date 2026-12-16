//! Configuration, observable state, external inputs, and bit-exact snapshots
//! for [`crate::curtain::AuroraCurtainSim`].

use alloc::vec::Vec;

use simbiguity_core::Rng;
use simbiguity_math::float;

use crate::dipole::DipoleField;
use crate::emission::{EmissionModel, EmissionSample};
use crate::error::AuroraError;

/// Configuration for [`crate::curtain::AuroraCurtainSim`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AuroraConfig {
    /// Number of field-aligned rays along the curtain ribbon (`>= 8`).
    pub ray_count: usize,
    /// Geomagnetic Kp index (`0.0..=9.0`).
    pub kp_index: f64,
    /// Characteristic precipitating electron energy `E0` in keV (`0.2..=25.0`).
    pub electron_energy_kev: f64,
    /// Horizontal Kelvin-Helmholtz shear rate (`rad / s`).
    pub shear_rate: f64,
    /// East-west horizontal span of the curtain in scene units (km-equivalent).
    pub span: f64,
    /// Deterministic RNG seed.
    pub seed: u64,
}

impl Default for AuroraConfig {
    fn default() -> Self {
        Self {
            ray_count: 128,
            kp_index: 2.5,
            electron_energy_kev: 2.5,
            shear_rate: 0.45,
            span: 120.0,
            seed: 0xA050_5A01,
        }
    }
}

impl AuroraConfig {
    /// Validates all parameters against physical domains.
    pub fn validate(&self) -> Result<(), AuroraError> {
        if self.ray_count < 8 {
            return Err(AuroraError::InvalidCount {
                name: "ray_count",
                min: 8,
                got: self.ray_count,
            });
        }
        let _ = EmissionModel::new(self.kp_index, self.electron_energy_kev)?;
        if !(self.shear_rate.is_finite() && self.shear_rate >= 0.0) {
            return Err(AuroraError::InvalidParameter {
                name: "shear_rate",
                reason: "must be finite and non-negative",
            });
        }
        if !(self.span.is_finite() && self.span > 0.0) {
            return Err(AuroraError::InvalidParameter {
                name: "span",
                reason: "must be finite and positive",
            });
        }
        Ok(())
    }
}

/// One field-aligned ray column along an aurora curtain ribbon.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CurtainRay {
    /// Normalized arc coordinate in `[0, 1]`.
    pub arc_u: f64,
    /// Horizontal east-west offset from curtain centre (scene units).
    pub x: f64,
    /// Horizontal north-south displacement from curtain baseline (scene units).
    pub z: f64,
    /// Lateral Kelvin-Helmholtz fold velocity along `x`.
    pub vx: f64,
    /// Lateral Kelvin-Helmholtz fold velocity along `z`.
    pub vz: f64,
    /// Local normalized electron precipitation flux (`>= 0`).
    pub flux: f64,
    /// Travelling Alfvénic wave phase along the curtain.
    pub alfven_phase: f64,
    /// Local vorticity / fold curl magnitude (`>= 0`), brightening folds.
    pub fold_curl: f64,
}

/// Observable state of [`crate::curtain::AuroraCurtainSim`].
#[derive(Debug, Clone, PartialEq)]
pub struct AuroraState {
    /// Elapsed simulated time in seconds.
    pub time_s: f64,
    /// Current geomagnetic Kp index (`0..=9`).
    pub kp_index: f64,
    /// Current characteristic electron energy `E0` (keV).
    pub electron_energy_kev: f64,
    /// Active Kelvin-Helmholtz shear rate (`rad / s`).
    pub shear_rate: f64,
    /// Decaying substorm injection amplitude (`>= 0`).
    pub substorm_pulse: f64,
    /// Horizontal curtain span.
    pub span: f64,
    /// Field-aligned rays forming the folded curtain ribbon.
    pub rays: Vec<CurtainRay>,
}

impl AuroraState {
    /// Returns the emission model matching the current `kp_index` and `electron_energy_kev`.
    pub fn emission_model(&self) -> EmissionModel {
        EmissionModel {
            kp_index: self.kp_index,
            electron_energy_kev: self.electron_energy_kev,
        }
    }

    /// Samples the altitude-stratified spectral emission at ray `ray_index`
    /// and altitude `alt_km`.
    pub fn sample_emission(&self, ray_index: usize, alt_km: f64) -> Option<EmissionSample> {
        let ray = self.rays.get(ray_index)?;
        let model = self.emission_model();
        let boost = 1.0 + 0.45 * ray.fold_curl + 0.55 * self.substorm_pulse;
        Some(model.sample(alt_km, ray.flux * boost))
    }

    /// Hemispheric auroral oval equatorward latitude (degrees) for current `Kp`.
    pub fn oval_latitude_deg(&self) -> f64 {
        DipoleField::auroral_oval_latitude_deg(self.kp_index)
    }

    /// Estimated total precipitating auroral power in gigawatts (GW) across
    /// the oval, following the NOAA/OVATION Kp power scaling (~10 GW quiet to
    /// ~180 GW intense substorm).
    pub fn hemispheric_power_gw(&self) -> f64 {
        let mean_flux = self.mean_flux();
        let base = 8.0 * float::exp(0.36 * float::clamp_f64(self.kp_index, 0.0, 9.0));
        base * (0.65 + 0.55 * mean_flux) * (1.0 + 0.4 * self.substorm_pulse)
    }

    /// Mean local precipitation flux across all curtain rays.
    pub fn mean_flux(&self) -> f64 {
        if self.rays.is_empty() {
            return 0.0;
        }
        self.rays.iter().map(|r| r.flux).sum::<f64>() / (self.rays.len() as f64)
    }
}

/// External control inputs applied to [`crate::curtain::AuroraCurtainSim`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum AuroraInput {
    /// Updates geomagnetic Kp index (clamped to `[0, 9]`).
    SetKp(f64),
    /// Updates characteristic electron energy `E0` in keV (clamped to `[0.2, 25.0]`).
    SetElectronEnergyKev(f64),
    /// Updates Kelvin-Helmholtz shear rate (clamped to `[0, 4.0]`).
    SetShearRate(f64),
    /// Injects a decaying substorm energy pulse (`strength >= 0`).
    TriggerSubstormPulse(f64),
}

/// Complete bit-exact snapshot of [`crate::curtain::AuroraCurtainSim`] (including RNG state).
#[derive(Debug, Clone, PartialEq)]
pub struct AuroraSnapshot {
    pub(crate) state: AuroraState,
    pub(crate) rng: Rng,
    pub(crate) kh_modes: [f64; 4],
    pub(crate) kh_phases: [f64; 4],
}
