#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::unreachable
    )
)]
//! # simbiguity-evolution
//!
//! Population genetics for deterministic simulation: Hardy-Weinberg equilibrium,
//! exact seeded Wright-Fisher genetic drift (BINV + BTPE binomial sampling),
//! diploid natural selection and Kimura's fixation formulas, mutation-selection
//! balance, spatial stepping-stone clines, and the peppered moth (*Biston
//! betularia*) bark-camouflage predation model.
//!
//! `#![no_std]` with `alloc`; enable the `std` feature for `std::error::Error`.
//!
//! # Quickstart
//!
//! See `examples/evolution_quickstart.rs` for a standalone peppered moth sweep
//! (`cargo run -p simbiguity-evolution --example evolution_quickstart`).
//!
//! ```
//! use simbiguity_evolution::{
//!     expected_genotypes, random_mating, GenotypeFreqs,
//! };
//!
//! let start = GenotypeFreqs::new(0.5, 0.0, 0.5).expect("valid frequencies");
//! let next = random_mating(start).expect("random mating");
//! assert!((next.het - 0.5).abs() < 1e-15);
//! assert_eq!(next, expected_genotypes(0.5).expect("p = 0.5"));
//! ```
#![no_std]
#![forbid(unsafe_code)]
#![deny(missing_docs)]

extern crate alloc;

#[cfg(any(test, feature = "std"))]
extern crate std;

pub mod balance;
pub mod binomial;
pub mod camouflage;
pub mod cline;
mod cline_theory;
pub mod error;
pub mod hardy_weinberg;
mod moth_sim;
pub mod selection;
pub mod wright_fisher;

pub use balance::{
    iterate_balance, overdominant_contraction, overdominant_equilibrium,
    partially_dominant_equilibrium, recessive_equilibrium,
};
pub use binomial::sample_binomial;
pub use camouflage::{
    bark_lightness_from_soot, camouflage_fitness, haldane_sweep_generations,
    manchester_soot_for_year, predation_survival, selection_against_carbonaria,
    selection_against_typica, MothMorph, PepperedMoth, PepperedMothInput, PepperedMothSnapshot,
    PepperedMothState, PredatorModel,
};
pub use cline::{
    step_cline_frequency, step_cline_width, Cline, ClineInput, ClineSnapshot, ClineState,
};
pub use error::EvolutionError;
pub use hardy_weinberg::{
    allele_frequency, chi_squared_hw, expected_genotypes, heterozygote_deficit, random_mating,
    GenotypeFreqs, HwTest,
};
pub use selection::{
    delta_p, deterministic_step, fixation_probability, mean_fixation_time_neutral, selection_step,
    Fitness, Mutation,
};
pub use wright_fisher::{Population, PopulationInput, PopulationSnapshot, PopulationState};
