//! Observable state, terminus summary, external input, and snapshot types for
//! [`crate::Glacier`].

use alloc::vec::Vec;

use simbiguity_core::Rng;

use crate::params::{Boundary, GlacierParams};

/// Location and elevation of the glacier terminus (lowest-elevation snout).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Terminus {
    /// Grid column index (`0..width`).
    pub ix: usize,
    /// Grid row index (`0..height`).
    pub iz: usize,
    /// World `x` coordinate (`ix * cell_size`), metres.
    pub x: f64,
    /// World `z` coordinate (`iz * cell_size`), metres.
    pub z: f64,
    /// Bedrock elevation at the terminus cell, metres.
    pub bed_elevation: f64,
    /// Ice surface elevation (`bed + thickness`) at the terminus cell, metres.
    pub surface_elevation: f64,
    /// Ice thickness at the terminus cell, metres.
    pub thickness: f64,
}

/// Observable per-cell state of a [`crate::Glacier`] simulation.
///
/// Every grid field is stored in row-major order (`iz * width + ix`) of length
/// `width * height`.
#[derive(Debug, Clone, PartialEq)]
pub struct GlacierState {
    /// Number of grid columns (`>= 2`).
    pub width: usize,
    /// Number of grid rows (`>= 2`).
    pub height: usize,
    /// Horizontal spacing between adjacent cell centres, metres.
    pub cell_size: f64,
    /// Cumulative simulated time elapsed, seconds.
    pub time_s: f64,
    /// Bedrock elevation `b(x, z)`, metres.
    pub bed: Vec<f64>,
    /// Ice thickness `H(x, z) >= 0`, metres.
    pub thickness: Vec<f64>,
    /// Horizontal ice surface velocity `u_x`, `m/s`.
    pub surface_vx: Vec<f64>,
    /// Horizontal ice surface velocity `u_z`, `m/s`.
    pub surface_vz: Vec<f64>,
    /// Basal sliding speed `u_b`, `m/s`.
    pub basal_sliding: Vec<f64>,
    /// Instantaneous bedrock abrasion rate `ė = K_a · u_b`, `m/s`.
    pub abrasion_rate: Vec<f64>,
    /// Climatic mass-balance rate `b(z)` at each cell's current surface, `m/s`.
    pub mass_balance: Vec<f64>,
    /// Initial total ice volume at construction or last `set_thickness`, `m³`.
    pub initial_volume_m3: f64,
    /// Cumulative realized surface mass-balance volume integrated over time, `m³`.
    pub cumulative_mass_balance_m3: f64,
    /// Cumulative ice volume calved across open boundaries, `m³`.
    pub calving_outflow_volume_m3: f64,
    /// Number of adaptive CFL substeps executed during the most recent step.
    pub substeps_last_step: usize,
}

/// External inputs applied to [`crate::Glacier`] via
/// [`simbiguity_core::Simulation::apply`].
#[derive(Debug, Clone, PartialEq)]
pub enum GlacierInput {
    /// Update the baseline equilibrium-line altitude (ELA), metres.
    SetEla(f64),
    /// Update the linear vertical mass-balance gradient, `yr⁻¹`.
    SetBalanceGradient(f64),
    /// Update climate temperature anomaly (`°C`) and precipitation scale.
    SetClimate {
        /// Climate temperature offset (`°C`, positive warms and raises ELA).
        temp_offset_c: f64,
        /// Multiplicative scaling on positive accumulation (`>= 0`).
        precip_scale: f64,
    },
    /// Update ice temperature (`K`) used for Glen's rate factor `A(T)`.
    SetIceTemperature(f64),
    /// Replace the bedrock elevation grid (e.g. after carving with
    /// `simbiguity-terrain`).
    SetBed(Vec<f64>),
    /// Add a small deterministic snow-patch perturbation using the internal RNG
    /// (amplitude in metres, applied above the effective ELA).
    PerturbSnow {
        /// Maximum random snow-depth addition above the ELA, metres.
        amplitude_m: f64,
    },
}

/// Complete bit-exact snapshot of a [`crate::Glacier`] simulation (including
/// RNG state) for undo, replay, and lockstep networking.
#[derive(Debug, Clone, PartialEq)]
pub struct GlacierSnapshot {
    pub(crate) state: GlacierState,
    pub(crate) params: GlacierParams,
    pub(crate) boundary: Boundary,
    pub(crate) rng: Rng,
}
