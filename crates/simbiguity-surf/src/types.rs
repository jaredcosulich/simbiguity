//! Configuration parameters, inputs, diagnostics, snapshots, and parameter
//! validation for [`crate::SurfZone`].

use alloc::vec::Vec;

use simbiguity_core::Rng;

use crate::breaking::{BreakerType, MCCOWAN_GAMMA};
use crate::error::SurfError;

/// Default RNG seed for deterministic wave-group phase modulation.
pub const DEFAULT_SEED: u64 = 0x50AF_C0A5_7A11_2026;

/// Default quadratic bottom friction coefficient `c_f` in the surf zone.
pub const DEFAULT_BOTTOM_FRICTION: f64 = 0.0065;

/// Construction parameters for [`crate::SurfZone`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SurfParams {
    /// Cross-shore grid resolution (`ix = 0` offshore → `width - 1` dry beach).
    pub width: usize,
    /// Alongshore grid resolution (`iz = 0..height`, periodic).
    pub height: usize,
    /// Uniform horizontal cell spacing `Δx` (`m`).
    pub cell_size: f64,
    /// Deep-water / offshore significant wave height `H₀` (`m`).
    pub offshore_height: f64,
    /// Peak swell period `T` (`s`).
    pub wave_period: f64,
    /// Offshore wave incidence angle `θ₀` (`rad`, `0` = straight-in shore-normal).
    pub offshore_angle_rad: f64,
    /// Characteristic beach face slope `tan(β)` used for Iribarren classification.
    pub beach_slope: f64,
    /// McCowan depth-limited breaking ratio `γ_b = H_b / h_b` (default `0.78`).
    pub gamma_b: f64,
    /// Quadratic bottom friction coefficient `c_f` (default `0.0065`).
    pub bottom_friction: f64,
    /// Deterministic RNG seed.
    pub seed: u64,
}

impl Default for SurfParams {
    fn default() -> Self {
        Self {
            width: 64,
            height: 48,
            cell_size: 1.25,
            offshore_height: 1.5,
            wave_period: 10.0,
            offshore_angle_rad: 0.0,
            beach_slope: 0.08,
            gamma_b: MCCOWAN_GAMMA,
            bottom_friction: DEFAULT_BOTTOM_FRICTION,
            seed: DEFAULT_SEED,
        }
    }
}

/// Interactive inputs applied to [`crate::SurfZone`] via [`simbiguity_core::Simulation::apply`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SurfInput {
    /// Updates incoming offshore swell height (`m`), period (`s`), and incidence
    /// angle (`rad`), immediately recomputing shoaling, refraction, and
    /// radiation-stress forcing.
    SetSwell {
        /// Offshore wave height `H₀` (`m`).
        offshore_height: f64,
        /// Swell period `T` (`s`).
        wave_period: f64,
        /// Offshore incidence angle `θ₀` (`rad`).
        offshore_angle_rad: f64,
    },
    /// Injects a circular Gaussian fluorescent dye patch at world coordinates
    /// `(x_m, z_m)` with radius `radius_m` and peak concentration `amount`.
    InjectDye {
        /// Cross-shore world coordinate (`m`).
        x_m: f64,
        /// Alongshore world coordinate (`m`).
        z_m: f64,
        /// Gaussian patch radius (`m`).
        radius_m: f64,
        /// Peak tracer concentration (`0..=1.5`).
        amount: f64,
    },
    /// Clears all dye tracers from the surf zone.
    ClearDye,
}

/// Summary diagnostics exposed by [`simbiguity_core::Simulation::state`] on [`crate::SurfZone`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SurfState {
    /// Total elapsed simulation time (`s`).
    pub time: f64,
    /// Deep-water Iribarren surf-similarity number `ξ₀ = tan(β) / √(H₀ / L₀)`.
    pub iribarren: f64,
    /// Classified breaker regime (`Spilling`, `Plunging`, or `Surging`).
    pub breaker_type: BreakerType,
    /// Depth `h_b` (`m`) at first wave-breaking onset along the center transect.
    pub breaking_depth: f64,
    /// Wave height `H_b` (`m`) at first wave-breaking onset along the center transect.
    pub breaking_height: f64,
    /// Maximum positive wave set-up `η̄_max` (`m`).
    pub max_setup: f64,
    /// Peak offshore-directed rip current speed (`m/s`, magnitude of negative `u_x`).
    pub max_rip_speed: f64,
    /// Peak alongshore current speed (`m/s`, magnitude of `u_z`).
    pub max_longshore_speed: f64,
    /// Mean foam coverage across the active surf zone (`0..=1`).
    pub mean_foam: f64,
}

/// Exact save/restore snapshot of [`crate::SurfZone`] for [`simbiguity_core::Snapshot`].
#[derive(Debug, Clone, PartialEq)]
pub struct SurfSnapshot {
    pub(crate) params: SurfParams,
    pub(crate) time: f64,
    pub(crate) rng: Rng,
    pub(crate) bed: Vec<f64>,
    pub(crate) setup: Vec<f64>,
    pub(crate) vel_x: Vec<f64>,
    pub(crate) vel_z: Vec<f64>,
    pub(crate) surface_elevation: Vec<f64>,
    pub(crate) foam: Vec<f64>,
    pub(crate) dye: Vec<f64>,
    pub(crate) wetness: Vec<f64>,
}

/// Validates [`SurfParams`] ranges and returns the checked cell count `width * height`.
pub(crate) fn validate_params(p: &SurfParams) -> Result<usize, SurfError> {
    if p.width < 4 || p.height < 4 {
        return Err(SurfError::InvalidDimensions {
            reason: "width and height must each be at least 4",
        });
    }
    let len = p
        .width
        .checked_mul(p.height)
        .ok_or(SurfError::InvalidDimensions {
            reason: "width * height overflows usize",
        })?;
    if !p.cell_size.is_finite() || p.cell_size <= 0.0 {
        return Err(SurfError::InvalidParameter {
            name: "cell_size",
            value: p.cell_size,
        });
    }
    if !p.offshore_height.is_finite() || p.offshore_height <= 0.0 {
        return Err(SurfError::InvalidParameter {
            name: "offshore_height",
            value: p.offshore_height,
        });
    }
    if !p.wave_period.is_finite() || p.wave_period <= 0.5 {
        return Err(SurfError::InvalidParameter {
            name: "wave_period",
            value: p.wave_period,
        });
    }
    if !p.offshore_angle_rad.is_finite() || p.offshore_angle_rad.abs() >= 1.45 {
        return Err(SurfError::InvalidParameter {
            name: "offshore_angle_rad",
            value: p.offshore_angle_rad,
        });
    }
    if !p.beach_slope.is_finite() || p.beach_slope <= 0.0 || p.beach_slope > 1.5 {
        return Err(SurfError::InvalidParameter {
            name: "beach_slope",
            value: p.beach_slope,
        });
    }
    if !p.gamma_b.is_finite() || p.gamma_b <= 0.1 || p.gamma_b > 1.5 {
        return Err(SurfError::InvalidParameter {
            name: "gamma_b",
            value: p.gamma_b,
        });
    }
    if !p.bottom_friction.is_finite() || p.bottom_friction <= 0.0 {
        return Err(SurfError::InvalidParameter {
            name: "bottom_friction",
            value: p.bottom_friction,
        });
    }
    Ok(len)
}
