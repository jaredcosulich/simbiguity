//! # simbiguity-aeolian
//!
//! Wind-blown sand and snow transport: Bagnold saltation threshold and cube-law
//! mass flux, coupled to a Werner (1995) heightfield transport model with 15°
//! leeward shadow zones and mass-conserving angle-of-repose avalanching.
//!
//! # Quickstart
//!
//! See `examples/aeolian_quickstart.rs` for the full stepped `DuneField`
//! example (`cargo run -p simbiguity-aeolian --example aeolian_quickstart`).
//!
//! ```
//! use simbiguity_aeolian::{bagnold_flux, threshold_friction_velocity, GrainMaterial};
//!
//! let sand = GrainMaterial::sand();
//! let u_t = threshold_friction_velocity(&sand);
//! let q_04 = bagnold_flux(&sand, 0.4);
//! let q_08 = bagnold_flux(&sand, 0.8);
//! assert!((u_t - 0.230).abs() <= 0.002);
//! assert!((q_04 - 0.01439).abs() <= 1e-4);
//! assert!((q_08 / q_04 - 8.0).abs() <= 1e-9);
//! ```
//!
//! ## Physical models
//!
//! - **Threshold & flux** ([`transport`]): Bagnold's fluid threshold
//!   `u*t = A · √(((ρs − ρ) / ρ) · g · d)` (`0.230 m/s` for `0.25 mm` quartz
//!   sand) and cube-law mass flux `q = C · √(d / D) · (ρ / g) · u*³` (`0` below
//!   threshold). Snow is represented through the same laws with lower grain
//!   density and sintering cohesion that increases with age (Li & Pomeroy 1997).
//! - **Heightfield dune evolution** ([`werner`]): Werner (1995) cellular slab
//!   hopping driven by local friction velocity `u*`, upwind-swept 15° shadow
//!   zones (cast by both dune crests and non-erodible obstacles such as snow
//!   fences), and active-queue D8 avalanching that keeps slip faces at or below
//!   the angle of repose (`≤ 34°`).
//!
//! ## Composition
//!
//! Wind is a plain numeric input (`set_friction_velocity(&[f64])` and
//! `set_wind_direction(Vec2)`), so callers can pass constant wind or sample
//! `simbiguity-wind` without introducing a crate dependency. [`DuneField`]
//! implements [`simbiguity_core::Simulation`] and [`simbiguity_core::Snapshot`]
//! for fixed-step lockstep composition and bit-exact save/restore.
#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::unreachable
    )
)]
#![no_std]
#![forbid(unsafe_code)]
#![deny(missing_docs)]

extern crate alloc;
#[cfg(any(test, feature = "std"))]
extern crate std;

mod avalanche;
mod avalanche_cell;
// Kept native-only to stay inside the 221,500 B `simbiguity_aeolian_wasm.wasm` size budget.
#[cfg(not(target_arch = "wasm32"))]
mod avalanche_flat;
pub mod error;
mod field;
mod field_step;
mod query;
mod shadow;
mod slope;
#[cfg(test)]
mod tests;
pub mod transport;
pub mod werner;
mod werner_flat_x;
#[cfg(not(target_arch = "wasm32"))]
mod werner_flat_x_hops;
mod werner_flat_x_splash;
#[cfg(not(target_arch = "wasm32"))]
mod werner_flat_x_stream;

pub use error::AeolianError;
pub use field::DuneField;
pub use transport::{
    bagnold_flux, saltation_hop_cells, snow_age_cohesion_pa, threshold_friction_velocity,
    volumetric_flux, GrainMaterial, BAGNOLD_REFERENCE_DIAMETER_M, SHADOW_ANGLE_DEG,
    STANDARD_AIR_DENSITY, STANDARD_GRAVITY, TAN_SHADOW_ANGLE,
};
pub use werner::{
    compute_shadow_zone, max_slope_deg, relax_repose, step_slab_transport, BoundaryMode,
};

use alloc::vec::Vec;
use simbiguity_math::Vec2;

/// Default deterministic RNG seed for [`DuneField`].
pub const DEFAULT_SEED: u64 = 0xAE01_1A42_u64;

/// Observable summary state of a [`DuneField`] returned by
/// [`simbiguity_core::Simulation::state`].
#[derive(Debug, Clone, PartialEq)]
pub struct AeolianState {
    /// Elapsed simulation time (seconds).
    pub elapsed_s: f64,
    /// Total conserved loose sand/snow volume across the domain (m³).
    pub total_volume_m3: f64,
    /// Peak surface elevation `max(bedrock + sand)` (m).
    pub max_height_m: f64,
    /// Steepest D8 slope angle across the surface (degrees).
    pub max_slope_deg: f64,
    /// Domain-averaged active Bagnold mass flux from the last step (kg/(m·s)).
    pub mean_flux_kg_m_s: f64,
    /// Fraction of cells in the 15° lee shadow zone (`0..=1`).
    pub shadowed_fraction: f64,
}

/// Inputs accepted by [`DuneField`] via [`simbiguity_core::Simulation::apply`].
#[derive(Debug, Clone, PartialEq)]
pub enum AeolianInput {
    /// Sets uniform friction velocity `u*` (m/s) and horizontal wind direction.
    SetUniformWind {
        /// Friction velocity `u*` (m/s, `>= 0`).
        u_star: f64,
        /// Horizontal direction the wind blows toward `(wx, wz)`.
        wind_dir_xz: Vec2,
    },
    /// Sets per-cell friction velocity `u*` (m/s, length `nx * nz`) and wind direction.
    SetWindField {
        /// Per-cell friction velocity `u*` (m/s, `>= 0`).
        u_star: Vec<f64>,
        /// Horizontal direction the wind blows toward `(wx, wz)`.
        wind_dir_xz: Vec2,
    },
    /// Updates the horizontal direction the wind blows toward `(wx, wz)`.
    SetWindDirection(Vec2),
    /// Switches the transported grain material (e.g. sand to fresh snow).
    SetMaterial(GrainMaterial),
}

/// Complete bit-exact save/restore snapshot of a [`DuneField`].
#[derive(Debug, Clone, PartialEq)]
pub struct AeolianSnapshot {
    pub(crate) field: DuneField,
}
