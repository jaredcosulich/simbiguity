//! Deterministic experiments backing the `simbiguity-learn` interactive demo.

use simbiguity_learn::LearnError;

pub type RunResult = Result<(Vec<f64>, [f64; 10], i32), LearnError>;

pub use crate::masked_scaling::{run_masked_restore, run_scaling_law};
pub use crate::probes_overfit::{run_overfit_sweep, run_probe_compare};

#[cfg(test)]
#[path = "experiments_tests.rs"]
mod tests;
