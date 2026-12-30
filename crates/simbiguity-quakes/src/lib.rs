#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::unreachable
    )
)]
//! Earthquakes from sticking faults: spring-block models, the Gutenberg–Richter
//! law, and analytic seismic waves.
//!
//! Faults stick under static friction, load slowly under tectonic creep, and
//! slip suddenly. This crate provides three deterministic fault models and an
//! analytic seismic wave layer:
//!
//! - [`SingleBlock`]: a single spring-block oscillator with exact analytical
//!   stick-slip dynamics (`T_stick = 2(Fs - Fd)/(k * v)`).
//! - [`OfcFault`]: the Olami–Feder–Christensen (1992) 2D cellular fault model,
//!   strictly conservative at `alpha = 0.25` with periodic boundaries and
//!   self-organized critical (Gutenberg–Richter power law, `b ≈ 1`) at
//!   `alpha ≈ 0.20` with open boundaries.
//! - [`BurridgeKnopoff`]: a 1D chain of coupled blocks (Burridge & Knopoff 1967,
//!   Carlson & Langer 1989) with velocity-weakening friction and interactive
//!   tectonic loader pulling.
//! - [`moment_magnitude`], [`aki_b_value`], [`magnitude_histogram`]: Hanks–Kanamori
//!   moment magnitude `Mw = (2/3)(log10 M0 - 9.1)` and Aki's (1965) maximum-likelihood
//!   *b*-value estimator.
//! - [`arrival_times`], [`epicentre_from_sp`], [`peak_ground_velocity`],
//!   [`ground_shaking_at`]: crustal P- and S-wave arrivals, S−P epicentre
//!   triangulation, Joyner–Boore (1981) peak ground velocity attenuation, and
//!   causal shaking waveforms for games and seismograms.
//! - [`Fault`]: unified [`simbiguity_core::Simulation`] + [`simbiguity_core::Snapshot`]
//!   facade exposing `step(dt)`, `events()`, and `shaking_at(pos, t)`.
//! - [`SdofOscillator`], [`Building`], [`BuildingRow`], [`response_spectrum`]:
//!   Newmark average-acceleration SDOF structural dynamics showing height-dependent
//!   building resonance (`T_n ≈ 0.1 · N` s), where mid-rise buildings tuned near
//!   the S-wave carrier (`1.6 Hz`, `T ≈ 0.625 s`) amplify roof drift hardest.
//!
//! # Quickstart
//!
//! See `examples/quakes_quickstart.rs` for the full moment-magnitude, S−P
//! arrival, and stepped `SingleBlock` stick-slip example
//! (`cargo run -p simbiguity-quakes --example quakes_quickstart`).
//!
//! ```
//! use simbiguity_quakes::{arrival_times_for_distance, moment_magnitude, WaveModel};
//!
//! let mw = moment_magnitude(1.0e18).unwrap();
//! let model = WaveModel::new(6.0, 3.5).unwrap();
//! let arr = arrival_times_for_distance(100.0, model).unwrap();
//! assert!((mw - 5.933).abs() <= 1e-3);
//! assert!((arr.s_minus_p_s - 11.905).abs() <= 1e-3);
//! ```

#![no_std]
#![forbid(unsafe_code)]
#![deny(missing_docs)]

extern crate alloc;
#[cfg(feature = "std")]
extern crate std;

pub mod block;
mod building_row;
pub mod burridge_knopoff;
pub mod error;
pub mod fault;
pub mod magnitude;
pub mod ofc;
mod ofc_types;
pub mod structures;
pub mod waves;

pub use block::{
    BlockPhase, SingleBlock, SingleBlockConfig, SingleBlockInput, SingleBlockSnapshot,
    SingleBlockState,
};
pub use burridge_knopoff::{
    velocity_weakening_friction, BkBoundary, BkConfig, BkInput, BkSnapshot, BkState,
    BurridgeKnopoff,
};
pub use error::QuakesError;
pub use fault::{Fault, FaultInput, FaultModel, FaultSnapshot, FaultState, FaultStateKind};
pub use magnitude::{
    aki_b_value, aki_b_value_estimate, log_linear_fit, magnitude_histogram, moment_magnitude,
    sample_gutenberg_richter, seismic_moment, seismic_moment_from_magnitude, BValueEstimate,
    MagnitudeBin, PowerLawFit, QuakeEvent,
};
pub use ofc::{OfcBoundary, OfcConfig, OfcFault, OfcInput, OfcSnapshot, OfcState};
pub use structures::{
    response_spectrum, Building, BuildingRow, BuildingRowInput, BuildingRowSnapshot,
    BuildingRowState, SdofOscillator, DEFAULT_DAMPING_RATIO, MAX_STOREYS, PERIOD_PER_STOREY_S,
    STOREY_HEIGHT_M,
};
pub use waves::{
    arrival_times, arrival_times_for_distance, epicentre_from_sp, ground_shaking_at,
    peak_ground_velocity, peak_ground_velocity_with_depth, EpicentreEstimate, GroundMotion,
    StationSpObservation, WaveArrivals, WaveModel,
};
