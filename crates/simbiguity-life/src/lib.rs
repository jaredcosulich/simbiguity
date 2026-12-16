#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::unreachable
    )
)]
//! # simbiguity-life
//!
//! Living things as deterministic simulations: predator–prey population cycles,
//! a three-species Conservatory garden food chain, Watson & Lovelock's
//! Daisyworld climate–albedo feedback, and Mendelian inheritance:
//!
//! - [`LotkaVolterra`] — classic two-species predator–prey equations stepped by
//!   fourth-order Runge–Kutta (RK4), conserving the Lotka–Volterra Hamiltonian
//!   invariant and matching the textbook small-cycle period `2π / √(α·γ)`.
//! - [`Garden`] — three-species Conservatory food chain (aphids with logistic
//!   carrying capacity, ladybirds, and insectivorous birds) with an absorbing
//!   single-individual extinction floor (`< 1.0 → 0.0`).
//! - [`Daisyworld`] — Watson & Lovelock (1983) black- and white-daisy planet
//!   coupled to Stefan–Boltzmann radiation balance, stabilizing planetary
//!   temperature as its star brightens.
//! - [`spatial`] — [`SpatialPopulations`] reaction–diffusion dynamics on a 2D
//!   [`HabitatGrid`] with Fisher–KPP invasion waves, predator–prey spirals and
//!   patches, predator-free prey refuges, seasonal habitat-gradient migration,
//!   and optional PCG32-seeded demographic noise.
//! - [`genetics`] — [`Genotype`], [`Gene`], [`Dominance`] (complete and
//!   incomplete dominance), exact rational Punnett-square [`cross`] and
//!   [`expected_ratios`], and PCG32-seeded [`offspring`].
//! - [`stats`] — Pearson's [`chi_squared`] goodness-of-fit test and Mendel's
//!   1866 historical pea counts (`5474 : 1850`).
//!
//! # Quickstart
//!
//! See `examples/life_quickstart.rs` for the full Lotka–Volterra equilibrium
//! example (`cargo run -p simbiguity-life --example life_quickstart`).
//!
//! ```
//! use simbiguity_core::{Seconds, Simulation};
//! use simbiguity_life::{LotkaVolterra, LotkaVolterraParams};
//!
//! let params = LotkaVolterraParams::classic();
//! let (x_star, y_star) = (params.gamma / params.delta, params.alpha / params.beta);
//! let mut lv = LotkaVolterra::new(params, x_star, y_star).unwrap();
//! for _ in 0..100 {
//!     lv.step(Seconds(0.1));
//! }
//! assert!((lv.prey() - 4.0).abs() < 1e-12);
//! assert!((lv.predators() - 2.75).abs() < 1e-12);
//! ```
//!
//! ## Model card (what is modelled vs. simplified)
//!
//! Population models treat species as well-mixed over a single patch without
//! spatial refuges or seasonal temperature forcing; the three-species garden
//! adds logistic prey self-limitation and an absorbing `< 1` individual
//! extinction threshold. Mendelian crosses model independent assortment of
//! unlinked diploid loci (`1..=4` genes) under complete or incomplete dominance;
//! chromosomal linkage, crossing-over, and multi-gene epistasis are out of scope.
//!
//! `#![no_std]` with `alloc`; zero external dependencies.
#![no_std]
#![forbid(unsafe_code)]
#![deny(missing_docs)]

extern crate alloc;
#[cfg(any(test, feature = "std"))]
extern crate std;

pub mod daisyworld;
pub mod error;
pub mod garden;
pub mod genetics;
pub mod populations;
pub mod rational;
pub mod spatial;
pub mod stats;

#[cfg(test)]
mod tests;

pub use daisyworld::{
    bare_planet_temperature_k, growth_rate, DaisySpecies, Daisyworld, DaisyworldInput,
    DaisyworldParams, DaisyworldState, DaisyworldSweepPoint, CLASSIC_BLACK_ALBEDO,
    CLASSIC_DEATH_RATE, CLASSIC_GROUND_ALBEDO, CLASSIC_INSULATION, CLASSIC_OPTIMUM_TEMP_C,
    CLASSIC_SOLAR_FLUX, CLASSIC_TOLERANCE_HALF_WIDTH_C, CLASSIC_WHITE_ALBEDO, STEFAN_BOLTZMANN,
    ZERO_CELSIUS,
};
pub use error::LifeError;
pub use garden::{
    Garden, GardenInput, GardenParams, GardenState, DEFAULT_SEASON_DAYS, EXTINCTION_THRESHOLD,
};
pub use genetics::{
    cross, expected_genotype_ratios, expected_ratios, offspring, offspring_with_rng, Allele,
    Dominance, Gene, Genotype, Phenotype, PunnettSquare, Rational, TraitExpression, MAX_LOCI,
};
pub use populations::{LotkaVolterra, LotkaVolterraInput, LotkaVolterraParams, LotkaVolterraState};
pub use spatial::{
    fisher_wave_speed, HabitatCell, HabitatGrid, LocalDynamics, RosenzweigMacArthurParams,
    SpatialInput, SpatialPopulations, SpatialState, SpeciesConfig, SpeciesRole,
};
pub use stats::{
    chi_squared, chi_squared_ratios, MENDEL_GREEN_PEAS, MENDEL_ROUND_PEAS, MENDEL_WRINKLED_PEAS,
    MENDEL_YELLOW_PEAS,
};
