#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::unreachable
    )
)]
//! # simbiguity-surf
//!
//! Coastal surf-zone hydrodynamics over arbitrary 2D beach bathymetry.
//!
//! # Quickstart
//!
//! See `examples/surf_quickstart.rs` for the full Iribarren classification,
//! McCowan breaking onset, and stepped `SurfZone` example
//! (`cargo run -p simbiguity-surf --example surf_quickstart`).
//!
//! ```
//! use simbiguity_surf::{classify_breaker, iribarren_from_period, BreakerType};
//!
//! let xi = iribarren_from_period(0.10, 1.6, 10.0);
//! assert!((0.5..=3.3).contains(&xi));
//! assert_eq!(classify_breaker(xi), BreakerType::Plunging);
//! ```
//!
//! Models the full coastal transformation from offshore swell to glistening wet
//! sand:
//! - [`dispersion`]: Exact linear gravity-wave dispersion
//!   (`ω² = g · k · tanh(k · h)`), phase and group velocities, shoaling
//!   amplification (`K_s = √(c_{g0} / c_g)`), and Snell's law wave-ray
//!   refraction (`sin θ / c = const`).
//! - [`breaking`]: Deep-water surf-similarity (Iribarren) number
//!   (`ξ₀ = tan β / √(H₀ / L₀)`) separating spilling, plunging, and surging
//!   breakers, McCowan depth-limited breaking (`H_b = γ_b h_b`), and
//!   Battjes–Janssen bore energy dissipation.
//! - [`currents`]: Longuet-Higgins & Stewart radiation stress gradients driving
//!   wave set-down, wave set-up, oblique longshore drift, and offshore rip
//!   currents through sandbar gaps, plus passive foam/dye advection.
//! - [`SurfZone`]: Deterministic 2D surf-zone simulation implementing
//!   [`simbiguity_core::Simulation`] and [`simbiguity_core::Snapshot`], with
//!   bilinear point queries for elevation, current velocity, breaker intensity,
//!   foam, dye, and swash-zone wetness.
//!
//! `#![no_std]` with `alloc`; enable the `std` feature for `std::error::Error`.
#![no_std]
#![forbid(unsafe_code)]
#![deny(missing_docs)]

extern crate alloc;

#[cfg(any(test, feature = "std"))]
extern crate std;

mod bathymetry;
pub mod breaking;
mod circulation;
mod continuity;
pub mod currents;
pub mod dispersion;
pub mod error;
mod momentum_kernels;
mod queries;
pub mod sim;
mod sim_state;
mod surface;
mod tracers;
mod types;
mod wave_field;
mod wave_forcing;

pub use breaking::{
    battjes_janssen_dissipation, battjes_janssen_fraction, breaking_onset_planar, classify_breaker,
    curl_profile, iribarren_from_period, iribarren_number, mccowan_max_height, wave_energy_density,
    BreakerType, DEFAULT_BJ_ALPHA, MCCOWAN_GAMMA,
};
pub use currents::{radiation_stress, wave_setdown, RadiationStress};
pub use dispersion::{
    angular_frequency, angular_frequency_from_period, deep_phase_speed, deep_wavelength,
    deep_wavenumber, group_ratio_n, group_velocity, phase_speed, refract_angle,
    refraction_coefficient, shoaling_coefficient, wavelength, wavenumber, GRAVITY,
    SEAWATER_DENSITY,
};
pub use error::SurfError;
pub use sim::{
    planar_beach, sandbar_rip_beach, SurfInput, SurfParams, SurfSnapshot, SurfState, SurfZone,
    DEFAULT_BOTTOM_FRICTION, DEFAULT_SEED,
};
