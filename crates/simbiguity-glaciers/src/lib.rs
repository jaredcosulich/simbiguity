#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::unreachable
    )
)]
//! # simbiguity-glaciers
//!
//! Shallow-ice glacier dynamics over arbitrary terrain heightfields.
//!
//! A glacier is a slow river of ice: snow accumulates above the
//! equilibrium-line altitude (ELA), ice deforms under its own weight via
//! Glen's flow law (`n = 3`) with the Cuffey & Paterson (2010) Arrhenius rate
//! factor `A(T)` and slides over its bed via Weertman sliding, and ice melts
//! below the ELA. Basal sliding produces a bedrock abrasion rate field that a
//! caller can feed into any terrain engine (such as `simbiguity-terrain`) to
//! carve U-shaped valleys, cirques, and fjords without introducing a crate
//! dependency between engines.
//!
//! Core components:
//! - [`sia`]: Shallow-Ice Approximation (SIA) physics — Glen's flow law,
//!   temperature-dependent rate factor `A(T)`, inclined-slab surface velocity,
//!   nonlinear diffusivity, the analytical Vialov (1958) ice-cap profile, and
//!   the Halfar (1983) time-dependent spreading dome solution.
//! - [`balance`]: Linear elevation mass balance around the ELA with climate
//!   temperature anomaly (via atmospheric lapse rate) and precipitation scaling.
//! - [`sliding`]: Weertman (1957) basal sliding law and Hallet (1979)
//!   sliding-proportional glacial bedrock abrasion.
//! - [`Glacier`]: Conservative 2D staggered-grid finite-volume solver with
//!   adaptive CFL substepping, positive-preserving flux limiting, deterministic
//!   [`simbiguity_core::Rng`] support, bilinear point queries (`thickness_at`,
//!   `surface_velocity_at`, `abrasion_rate_at`), and
//!   [`simbiguity_core::Simulation`] / [`simbiguity_core::Snapshot`] traits.
//!
//! `#![no_std]` with `alloc`; enable the `std` feature for `std::error::Error`.
//!
//! # Quickstart
//!
//! See `examples/glaciers_quickstart.rs` for the full inclined-slab Glen's-law
//! and stepped `Glacier` example
//! (`cargo run -p simbiguity-glaciers --example glaciers_quickstart`).
//!
//! ```
//! use simbiguity_glaciers::{
//!     deformational_mean_velocity, slab_surface_velocity, SECONDS_PER_YEAR, TEMPERATE_A,
//! };
//!
//! let sin_alpha = 5.0_f64.to_radians().sin();
//! let u_surface_m_yr = slab_surface_velocity(100.0, sin_alpha, TEMPERATE_A) * SECONDS_PER_YEAR;
//! let u_mean_m_yr = deformational_mean_velocity(100.0, sin_alpha, TEMPERATE_A) * SECONDS_PER_YEAR;
//! assert!((u_surface_m_yr - 1.825).abs() < 0.002);
//! assert!((u_mean_m_yr / u_surface_m_yr - 0.8).abs() < 1e-12);
//! ```
#![no_std]
#![forbid(unsafe_code)]
#![deny(missing_docs)]

extern crate alloc;

#[cfg(any(test, feature = "std"))]
extern crate std;

pub mod balance;
mod diagnostics;
pub mod error;
mod glacier;
mod params;
mod queries;
mod setters;
pub mod sia;
pub mod sliding;
mod solver;
mod solver_fast;
mod solver_legacy;
mod state;
mod update;
mod update_fast;
mod update_scalar;

pub use balance::{
    MassBalanceParams, DEFAULT_BALANCE_GRADIENT_PER_YR, DEFAULT_ELA_M, DEFAULT_LAPSE_RATE_C_PER_M,
};
pub use error::GlacierError;
pub use glacier::Glacier;
pub use params::{Boundary, GlacierParams, DEFAULT_SEED};
pub use sia::{
    deformational_diffusivity, deformational_mean_velocity, driving_stress, halfar_t0,
    halfar_thickness, rate_factor_a, sin_slope, slab_surface_velocity, vialov_dome_height,
    vialov_thickness, GLEN_N, GRAVITY, H_DRY, ICE_DENSITY, MELTING_TEMP_K, SECONDS_PER_YEAR,
    TEMPERATE_A,
};
pub use sliding::{
    abrasion_rate, basal_sliding_speed, sliding_diffusivity, SlidingParams, DEFAULT_ABRASION_COEFF,
    DEFAULT_SLIDING_COEFF, DEFAULT_WEERTMAN_M,
};
pub use state::{GlacierInput, GlacierSnapshot, GlacierState, Terminus};

#[cfg(test)]
mod tests;
