//! Deterministic Kermack–McKendrick SIR and SEIR compartmental models, plus
//! exact analytical formulas for final outbreak size and herd immunity.

mod seir;
#[cfg(test)]
mod tests;

pub use crate::{
    basic_reproduction_number, effective_reproduction_number, final_size, herd_immunity_threshold,
    Sir, SirInput, SirParams, SirState,
};
pub use seir::{Seir, SeirInput, SeirParams, SeirState};
