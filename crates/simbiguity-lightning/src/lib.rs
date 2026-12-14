#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::unreachable
    )
)]
//! # simbiguity-lightning
//!
//! Dielectric Breakdown Model (DBM) engine for branching lightning bolts,
//! Lichtenberg figures, strike-point selection over terrain and buildings,
//! rolling-sphere lightning protection zones, and thunder timing.
//!
//! Based on Niemeyer, Pietronero & Wiesmann (1984), growth proceeds on a 2D or
//! 3D Cartesian grid where the electrostatic potential solves Laplace's equation
//! (`∇²φ = 0`) via red-black SOR and geometric multigrid V-cycles, and perimeter
//! dielectric cells break down with probability proportional to `|E|^η`.
//!
//! Implements [`simbiguity_core::Simulation`] and [`simbiguity_core::Snapshot`]
//! for fixed-step composition, deterministic replay, and bit-exact undo/restore.
//!
//! `#![no_std]` with `alloc`; enable the `std` feature for `std::error::Error`.
#![no_std]
#![forbid(unsafe_code)]
#![deny(missing_docs)]

extern crate alloc;

#[cfg(any(test, feature = "std"))]
extern crate std;

pub mod dbm;
pub mod error;
pub mod fractal;
pub mod laplace;
pub mod strike;
pub mod thunder;

pub use dbm::{
    BranchSegment, Discharge, GridConfig, GridKind, LightningInput, LightningSnapshot,
    LightningState,
};
pub use error::LightningError;
pub use fractal::{box_counting_dimension_2d, box_counting_dimension_3d, BoxCountResult};
pub use laplace::{LaplaceGrid2d, LaplaceGrid3d, SolveResult};
pub use strike::{
    rolling_sphere_height_2d, rolling_sphere_protected, strike_point, strike_point_from_x,
    LightningRod, StrikeOutcome, Structure, ROLLING_SPHERE_RADIUS_M,
};
pub use thunder::{
    thunder_delay, thunder_delay_at_speed, thunder_profile, ThunderProfile, SPEED_OF_SOUND_M_S,
};
