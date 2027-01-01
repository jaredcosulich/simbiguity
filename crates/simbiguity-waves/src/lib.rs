//! # simbiguity-waves
//!
//! Waves you can see and hear: vibrating strings, air columns in pipes, and a
//! 2D ripple tank with interference and diffraction.
//!
//! # Quickstart
//!
//! See `examples/waves_quickstart.rs` for the full plucked guitar-string example
//! (`cargo run -p simbiguity-waves --example waves_quickstart`).
//!
//! ```
//! use simbiguity_waves::audio::SAMPLE_RATE;
//! use simbiguity_waves::{StringParams, WaveString};
//!
//! let params = StringParams::for_audio(0.65, 143.0, SAMPLE_RATE).unwrap();
//! let string = WaveString::new(params).unwrap();
//! assert!((string.fundamental() - 110.0).abs() < 1e-9);
//! ```
//!
//! Every medium here is solved the same way: the **wave equation** on a fixed
//! grid, stepped by the explicit, second-order **leapfrog** finite-difference
//! scheme. Three ideas carry over to almost every simulation a learner will
//! meet next:
//!
//! * **Discretisation**: a continuous string becomes a row of nodes, time
//!   becomes ticks, and derivatives become differences between neighbours.
//! * **Stability** (the CFL condition): an explicit scheme may not let a wave
//!   cross more than one cell per step. Ask for a bigger step and you get a
//!   [`WaveError::CflViolated`] explaining why, not an explosion of numbers.
//! * **Checking against the textbook**: harmonics `n·c/2L`, a stopped pipe's
//!   odd-only harmonics, the end correction `0.61·r`, and Young's fringe
//!   spacing `λL/d` are all measured from the simulation in the tests.
//!
//! The 1D media ([`WaveString`], [`Pipe`]) step once per audio sample, so
//! their output is sound: see [`audio`].
//!
//! All engines implement [`simbiguity_core::Simulation`] and
//! [`simbiguity_core::Snapshot`]; they read no clock and use no randomness,
//! so the same inputs always give bit-identical results.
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

pub mod audio;
pub mod cascades;
mod cascades4;
#[cfg(any(not(target_arch = "wasm32"), target_os = "wasi"))]
mod cascades_parallel;
mod double_slit;
pub mod error;
pub mod line;
pub mod ocean;
#[cfg(any(not(target_arch = "wasm32"), target_os = "wasi"))]
mod ocean_band_f64;
pub mod ocean_f32;
mod ocean_grid;
mod ocean_normals_f32;
mod ocean_normals_f64;
pub mod ocean_params;
mod ocean_phasor_f32;
mod ocean_phasor_f64;
mod ocean_phasor_state_f64;
mod ocean_query;
mod ocean_spectrum;
pub mod pipe;
pub mod spectrum;
pub mod string;
mod string_prewarp;
pub mod tank;
#[cfg(test)]
mod tank_drum_tests;
#[cfg(test)]
mod tank_modes_helpers;
#[cfg(test)]
mod tank_modes_tests;
mod tank_params;
#[cfg(test)]
mod tank_sponge_tests;
mod tank_step;

pub use cascades::{
    OceanCascades, OceanCascades4F32, OceanCascadesF32, DEFAULT_CASCADE_SIZES,
    DEFAULT_CASCADE_SIZES_4,
};
pub use error::WaveError;
pub use line::{End, Line, LineInput, LineParams};
pub use ocean::Ocean;
pub use ocean_f32::OceanF32;
pub use ocean_params::{OceanParams, OceanSnapshot};
pub use pipe::{Pipe, PipeEnd, PipeParams, END_CORRECTION, SPEED_OF_SOUND};
pub use spectrum::{
    dispersion_omega, group_velocity, jonswap, phase_speed, pierson_moskowitz, wavelength,
    SpectrumKind, GRAVITY,
};
pub use string::{StringParams, WaveString};
pub use tank::{fringe_spacing, DoubleSlit, Source, Tank, TankInput, TankParams, TANK_CFL_LIMIT};
