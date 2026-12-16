//! Error type for `simbiguity-epidemics`.

use core::fmt;

/// Failures returned when constructing or configuring epidemic models and networks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EpidemicsError {
    /// A numerical parameter was NaN, infinite, negative, or outside its valid range.
    InvalidParameter(&'static str),
    /// A time step was non-finite or negative.
    InvalidTimeStep,
    /// A population or contact graph contained zero individuals.
    EmptyPopulation,
    /// A referenced [`crate::PersonId`] was outside the network's population.
    InvalidPerson(u32),
    /// A contact network could not be constructed with the given parameters.
    InvalidNetwork(&'static str),
    /// Caller-supplied coordinates did not match the network's person count.
    PositionCountMismatch {
        /// Expected number of positions (equal to the network size).
        expected: usize,
        /// Number of positions provided by the caller.
        actual: usize,
    },
}

impl fmt::Display for EpidemicsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::InvalidParameter(name) => {
                f.write_str("invalid epidemic parameter: ")?;
                f.write_str(name)
            }
            Self::InvalidTimeStep => f.write_str("time step must be finite and non-negative"),
            Self::EmptyPopulation => f.write_str("population must contain at least one individual"),
            Self::InvalidPerson(id) => write!(f, "person id {id} is out of bounds"),
            Self::InvalidNetwork(reason) => {
                f.write_str("invalid contact network: ")?;
                f.write_str(reason)
            }
            Self::PositionCountMismatch { expected, actual } => {
                write!(
                    f,
                    "position count mismatch: expected {expected}, got {actual}"
                )
            }
        }
    }
}

#[cfg(feature = "std")]
impl std::error::Error for EpidemicsError {}

#[cfg(test)]
mod tests {
    use alloc::format;

    use super::EpidemicsError;

    /// `Display` produces informative messages for every `EpidemicsError` variant.
    #[test]
    fn error_display_covers_all_variants() {
        assert!(format!("{}", EpidemicsError::InvalidParameter("r0")).contains("r0"));
        assert!(format!("{}", EpidemicsError::InvalidTimeStep).contains("time step"));
        assert!(format!("{}", EpidemicsError::EmptyPopulation).contains("at least one"));
        assert!(format!("{}", EpidemicsError::InvalidPerson(7)).contains("7"));
        assert!(format!("{}", EpidemicsError::InvalidNetwork("bad")).contains("bad"));
        assert!(format!(
            "{}",
            EpidemicsError::PositionCountMismatch {
                expected: 10,
                actual: 3
            }
        )
        .contains("expected 10, got 3"));
    }
}
