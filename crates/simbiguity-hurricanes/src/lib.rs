#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::unreachable
    )
)]
//! # simbiguity-hurricanes
//!
//! Parametric tropical-cyclone physics for teaching and real-time 3D
//! visualisation:
//!
//! - **Coriolis parameter** (`f = 2 Ω sin φ`) and **gradient-wind balance**
//!   ([`balance`]);
//! - **Holland (1980)** radial pressure and wind profile with boundary-layer
//!   inflow, surface reduction, and translation asymmetry ([`vortex`]);
//! - **Hydrostatic warm-core** surface pressure reduction ([`balance::hydrostatic_warm_core_pressure_drop`]);
//! - **Emanuel potential intensity**, **Atkinson & Holliday (1977)**
//!   pressure–wind relation, **Kaplan & DeMaria (1995)** landfall decay, and
//!   **Saffir–Simpson** classification ([`intensity`]);
//! - First-order **storm-surge** estimation: inverse barometer plus steady
//!   continental-shelf wind setup with Powell et al. (2003) drag saturation
//!   ([`surge`]);
//! - Time-evolving 2D [`Storm`] implementing [`simbiguity_core::Simulation`]
//!   and [`simbiguity_core::Snapshot`], emitting wind, pressure, rain-rate, and
//!   logarithmic-spiral cloud-coverage grids ([`storm`]).
//!
//! `#![no_std]` with `alloc`; enable the `std` feature for `std::error::Error`.
//! Moist thermodynamics stays in `simbiguity-weather` and is coupled by the
//! caller so engines never depend on engines.
//!
//! # Quickstart
//!
//! See `examples/hurricanes_quickstart.rs` (`cargo run -p simbiguity-hurricanes --example hurricanes_quickstart`).
//!
//! ```
//! use simbiguity_hurricanes::{
//!     coriolis_parameter, potential_intensity, HollandVortex,
//! };
//!
//! let f = coriolis_parameter(45.0);
//! assert!((f - 1.0313e-4).abs() < 1e-8);
//!
//! let vortex = HollandVortex::new(950.0, 1010.0, 40_000.0, 1.5, 20.0).expect("valid vortex");
//! assert!((vortex.pressure_at(40_000.0) - 972.07).abs() < 0.05);
//!
//! let pi = potential_intensity(0.9, 300.0, 200.0, 12_000.0).expect("valid PI");
//! assert!((pi - 73.48).abs() < 0.01);
//! ```
#![no_std]
#![forbid(unsafe_code)]
#![deny(missing_docs)]

extern crate alloc;

#[cfg(any(test, feature = "std"))]
extern crate std;

pub mod balance;
pub mod error;
pub mod intensity;
mod rainbands;
mod rainbands_cell;
mod rainbands_grid;
pub mod storm;
mod storm_queries;
mod storm_types;
pub mod surge;
pub mod vortex;

pub use balance::{
    coriolis_parameter, cyclostrophic_wind, geostrophic_wind, gradient_wind,
    hydrostatic_warm_core_pressure_drop, inertial_period_s, rossby_number, DEFAULT_AIR_DENSITY,
    DEFAULT_GRAVITY, DRY_AIR_GAS_CONSTANT, OMEGA_EARTH,
};
pub use error::HurricaneError;
pub use intensity::{
    atkinson_holliday_central_pressure_hpa, atkinson_holliday_vmax_kt, kaplan_demaria_decay,
    potential_intensity, SaffirSimpson, DEFAULT_INTENSIFICATION_TAU_H, KAPLAN_DEMARIA_ALPHA_PER_H,
    KAPLAN_DEMARIA_R, KAPLAN_DEMARIA_VB_KT, KNOTS_TO_M_S, M_S_TO_KNOTS,
};
pub use storm::{
    Storm, StormConfig, StormEnvironment, StormInput, StormSnapshot, StormState,
    DEFAULT_BAND_PITCH_DEG, DEFAULT_DOMAIN_SIZE_M, DEFAULT_SHELF_DEPTH_M, DEFAULT_SHELF_WIDTH_M,
};
pub use surge::{
    inverse_barometer, surface_drag_coefficient, surge_estimate, wind_setup, wind_stress,
    SurgeBreakdown, DRAG_CAP_POWELL, SEAWATER_DENSITY, SURGE_AIR_DENSITY,
};
pub use vortex::{
    HollandVortex, DEFAULT_AMBIENT_PRESSURE_HPA, DEFAULT_HOLLAND_B, DEFAULT_INFLOW_ANGLE_DEG,
    DEFAULT_SURFACE_REDUCTION, DEFAULT_TRANSLATION_FACTOR,
};

#[cfg(test)]
mod tests;
