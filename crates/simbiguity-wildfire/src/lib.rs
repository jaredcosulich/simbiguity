//! # simbiguity-wildfire
//!
//! Deterministic `#![no_std]` surface wildfire spread engine built on
//! **Rothermel's (1972)** surface spread equations, **Anderson's (1983)**
//! elliptical fire shape, **Finney's (2002)** minimum-travel-time (MTT) grid
//! propagation, and **Byram's (1959)** fireline intensity and flame length.
//!
//! ## Physical models
//!
//! - **Rothermel surface spread** ([`rothermel`]): full multi-class formulation
//!   with all 13 Anderson (1982) and 40 Scott & Burgan (2005) standard fuel
//!   models (including dynamic herbaceous curing), wind factor `φ_w`, slope
//!   factor `φ_s`, and exact zero spread at or above moisture of extinction `M_x`.
//! - **Elliptical expansion** ([`ellipse`]): length-to-breadth ratio `LB(U)`
//!   and rear-focus polar ray speed `R(θ)` from effective wind+slope speed.
//! - **Minimum travel time** ([`mtt`]): event-driven 48-neighbor incremental
//!   Dijkstra front propagation with slope-aware 3D surface distances,
//!   firebreak-impermeable segments, and seeded wind-driven ember spotting.
//! - **Fireline intensity & flame length** ([`byram`]): Byram's `I = H w R`
//!   and `L = 0.0775 · I^0.46`.
//!
//! ## Coupling with other engines
//!
//! `simbiguity-wildfire` depends only on `simbiguity-math` and `simbiguity-core`.
//! Callers pass terrain heights as a plain slice, sample wind from
//! `simbiguity-wind` via [`Wildfire::set_wind_from_fn`] or [`Wildfire::set_wind_field`],
//! and read heat release ([`Wildfire::heat_release_at`]), smoke emission
//! ([`Wildfire::smoke_source_at`]), and burned cells ([`Wildfire::burned_cells`])
//! as plain SI numbers.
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

pub mod byram;
pub mod ellipse;
pub mod error;
mod fuel_models;
mod interventions;
pub mod mtt;
pub mod rothermel;
mod rothermel_weights;
mod sim;
mod spotting;
mod step;
mod types;

pub use byram::{
    fireline_intensity, fireline_intensity_from_heat_per_area, flame_length, BYRAM_FLAME_COEFF,
    BYRAM_FLAME_EXPONENT,
};
pub use ellipse::{
    head_to_back_ratio, length_to_breadth_ratio, FireEllipse, MAX_LENGTH_TO_BREADTH,
};
pub use error::WildfireError;
pub use mtt::{CellBurnState, SPOTTING_FLAME_THRESHOLD_M, SPOTTING_WIND_THRESHOLD_M_S};
pub use rothermel::{
    spread_rate, spread_rate_2d, FuelModel, FuelMoisture, SpreadResult, ANDERSON_13,
    NON_BURNABLE_FUEL, SCOTT_BURGAN_40,
};
pub use sim::Wildfire;
pub use types::{
    BurnSample, FrontCell, TerrainGrid, WildfireInput, WildfireSnapshot, WildfireState,
};
