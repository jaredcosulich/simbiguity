//! Deterministic Kermack–McKendrick SIR and SEIR compartmental models, plus
//! exact analytical formulas for final outbreak size and herd immunity.

mod seir;
mod sir;
#[cfg(test)]
mod tests;

pub use crate::{
    basic_reproduction_number, effective_reproduction_number, final_size,
    final_susceptible_fraction_with_immunity, herd_immunity_threshold,
};
pub use seir::{Seir, SeirInput, SeirParams, SeirState};
pub use sir::{Sir, SirInput, SirParams, SirState};
