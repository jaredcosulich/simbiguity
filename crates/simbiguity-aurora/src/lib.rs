#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::unreachable
    )
)]
//! # simbiguity-aurora
//!
//! Polar aurora and magnetospheric curtains: solar-wind electrons spiralling
//! along Earth's magnetic dipole field lines into the polar thermosphere,
//! mirroring or precipitating through the pitch-angle loss cone, and exciting
//! altitude-layered atomic oxygen and molecular nitrogen spectral emission
//! curtains folded by Kelvin-Helmholtz shear waves.
//!
//! - [`dipole`] — exact Earth magnetic dipole field `B(r)`, McIlwain L-shell
//!   field-line geometry, mirror latitudes, auroral oval scaling with `Kp`,
//!   and exact analytical pitch-angle loss cone `sin²(α_lc) = B_eq / B_atm`.
//! - [`boris`] — volume-preserving symplectic Boris pusher for charged
//!   particles in a dipole field, conserving kinetic energy to floating-point
//!   precision and tracking the first adiabatic invariant `μ = m v_⊥² / (2 B)`.
//! - [`emission`] — Chapman electron energy deposition vs altitude (85–350 km)
//!   and Stern–Volmer collisional quenching for atomic oxygen `557.7 nm` green
//!   (`τ = 0.74 s`), forbidden atomic oxygen `630.0 nm` crimson (`τ = 110 s`),
//!   and prompt molecular nitrogen `427.8 nm` violet-blue fringes.
//! - [`curtain`] — deterministic Kelvin-Helmholtz folding aurora curtain
//!   ribbon implementing `simbiguity_core::Simulation` and `Snapshot`.
//!
//! `#![no_std]` with `alloc`; depends only on `simbiguity-math` and
//! `simbiguity-core`.
#![no_std]
#![forbid(unsafe_code)]
#![deny(missing_docs)]

extern crate alloc;
#[cfg(any(test, feature = "std"))]
extern crate std;

pub mod boris;
pub mod curtain;
mod curtain_state;
pub mod dipole;
pub mod emission;
pub mod error;

pub use boris::{ChargedParticle, TrajectoryOutcome};
pub use curtain::{
    AuroraConfig, AuroraCurtainSim, AuroraInput, AuroraSnapshot, AuroraState, CurtainRay,
};
pub use dipole::{
    DipoleField, DEFAULT_ATMOSPHERE_ALT_KM, EARTH_EQUATORIAL_B0_T, EARTH_RADIUS_M,
    ELECTRON_CHARGE_OVER_MASS, ELECTRON_MASS_KG, ELEMENTARY_CHARGE_C,
};
pub use emission::{
    EmissionModel, EmissionSample, ThermosphereDensity, LAMBDA_N2_VIOLET_NM, LAMBDA_O_GREEN_NM,
    LAMBDA_O_RED_NM, TAU_N2_VIOLET_S, TAU_O_GREEN_S, TAU_O_RED_S,
};
pub use error::AuroraError;
