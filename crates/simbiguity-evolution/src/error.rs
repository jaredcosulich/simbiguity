//! Error type for [`crate`] population-genetics models and simulations.

use core::fmt;

/// Error returned when a parameter, allele frequency, fitness, mutation rate,
/// or population size supplied to `simbiguity-evolution` is non-finite or
/// outside its valid domain.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum EvolutionError {
    /// Diploid population size `N` must be at least 1.
    InvalidPopulationSize,
    /// Number of replicate lines must be at least 1.
    InvalidLineCount,
    /// Number of demes in a spatial cline must be at least 2.
    InvalidDemeCount,
    /// Observed genotype counts summed to zero in a Hardy-Weinberg test.
    ZeroTotalCount,
    /// A frequency or probability was non-finite or outside `[0, 1]`.
    InvalidFrequency {
        /// Parameter name.
        name: &'static str,
        /// Rejected value.
        value: f64,
    },
    /// A genotype fitness value was non-finite or negative.
    InvalidFitness {
        /// Parameter name.
        name: &'static str,
        /// Rejected value.
        value: f64,
    },
    /// A mutation rate was non-finite or outside `[0, 1]`.
    InvalidMutationRate {
        /// Parameter name.
        name: &'static str,
        /// Rejected value.
        value: f64,
    },
    /// A scalar parameter was non-finite or out of range.
    InvalidParameter {
        /// Parameter name.
        name: &'static str,
        /// Rejected value.
        value: f64,
    },
}

impl fmt::Display for EvolutionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::InvalidPopulationSize => write!(f, "diploid population size N must be >= 1"),
            Self::InvalidLineCount => write!(f, "replicate line count must be >= 1"),
            Self::InvalidDemeCount => write!(f, "spatial cline must have at least 2 demes"),
            Self::ZeroTotalCount => write!(f, "observed genotype counts must sum to > 0"),
            Self::InvalidFrequency { name, value } => {
                write!(f, "invalid frequency `{name}`: {value} (expected 0..=1)")
            }
            Self::InvalidFitness { name, value } => {
                write!(
                    f,
                    "invalid fitness `{name}`: {value} (expected finite >= 0)"
                )
            }
            Self::InvalidMutationRate { name, value } => {
                write!(
                    f,
                    "invalid mutation rate `{name}`: {value} (expected 0..=1)"
                )
            }
            Self::InvalidParameter { name, value } => {
                write!(f, "invalid evolution parameter `{name}`: {value}")
            }
        }
    }
}

#[cfg(feature = "std")]
impl std::error::Error for EvolutionError {}
