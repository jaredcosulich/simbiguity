#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::unreachable
    )
)]
//! # simbiguity-rivers
//!
//! 2D shallow-water river and flood engine solved by a well-balanced
//! finite-volume scheme (HLL fluxes with Audusse et al. 2004 hydrostatic
//! reconstruction), semi-implicit Manning bed friction, and wetting/drying.
//!
//! The bed heightfield is plain caller data (`&[f64]`), so games and demos can
//! supply any terrain without a crate dependency. Implements
//! [`simbiguity_core::Simulation`] and [`simbiguity_core::Snapshot`] for
//! lockstep composition, undo, and deterministic replay.
//!
//! `#![no_std]` with `alloc`; enable the `std` feature for `std::error::Error`.
#![no_std]
#![forbid(unsafe_code)]
#![deny(missing_docs)]

extern crate alloc;

#[cfg(any(test, feature = "std"))]
extern crate std;

pub mod error;
pub mod field;
mod field_adapter;
pub mod friction;
pub mod hll;
pub mod reconstruct;
pub mod wetdry;

pub use error::RiversError;
pub use field::{Boundary, RiverField, RiverInput, RiverSnapshot, RiverState, Source};
pub use friction::{apply_manning_friction, manning_uniform_velocity, ManningSurface};
pub use hll::{hll_flux, physical_flux, wave_speeds, Flux};
pub use reconstruct::{bed_slope_correction, hydrostatic_reconstruct, ReconstructedInterface};
pub use wetdry::{froude_number, recover_velocity, sanitize_cell, wave_celerity, GRAVITY, H_DRY};
