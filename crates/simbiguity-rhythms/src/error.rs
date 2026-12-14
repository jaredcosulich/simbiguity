//! Error types returned by `simbiguity-rhythms` constructors and helpers.

use core::fmt;

/// Every error a call in `simbiguity-rhythms` can return.
#[derive(Debug, Clone, PartialEq)]
pub enum RhythmsError {
    /// A network was constructed with zero oscillators or empty data.
    EmptyNetwork,
    /// A coupling matrix or phase vector did not match the oscillator count.
    MatrixDimensionMismatch {
        /// Expected element count.
        expected: usize,
        /// Actual element count supplied.
        got: usize,
    },
    /// A time step or sample interval was non-positive or non-finite.
    NonPositiveStep(f64),
    /// A model parameter fell outside its valid finite domain.
    InvalidParameter {
        /// Parameter name.
        name: &'static str,
        /// Rejected value.
        value: f64,
    },
    /// An oscillator index was out of range for the network.
    IndexOutOfRange {
        /// Requested index.
        index: usize,
        /// Total oscillator count.
        len: usize,
    },
}

impl fmt::Display for RhythmsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RhythmsError::EmptyNetwork => write!(f, "oscillator network must not be empty"),
            RhythmsError::MatrixDimensionMismatch { expected, got } => {
                write!(f, "expected {expected} entries, got {got}")
            }
            RhythmsError::NonPositiveStep(dt) => {
                write!(f, "time step must be finite and positive, got {dt}")
            }
            RhythmsError::InvalidParameter { name, value } => {
                write!(f, "invalid parameter `{name}`: {value}")
            }
            RhythmsError::IndexOutOfRange { index, len } => {
                write!(
                    f,
                    "oscillator index {index} out of range for network of length {len}"
                )
            }
        }
    }
}

#[cfg(feature = "std")]
impl std::error::Error for RhythmsError {}

pub(crate) fn check_finite(name: &'static str, value: f64) -> Result<f64, RhythmsError> {
    if value.is_finite() {
        Ok(value)
    } else {
        Err(RhythmsError::InvalidParameter { name, value })
    }
}

pub(crate) fn check_positive(name: &'static str, value: f64) -> Result<f64, RhythmsError> {
    if value.is_finite() && value > 0.0 {
        Ok(value)
    } else {
        Err(RhythmsError::InvalidParameter { name, value })
    }
}

pub(crate) fn check_non_negative(name: &'static str, value: f64) -> Result<f64, RhythmsError> {
    if value.is_finite() && value >= 0.0 {
        Ok(value)
    } else {
        Err(RhythmsError::InvalidParameter { name, value })
    }
}

#[cfg(test)]
mod tests {
    use alloc::string::ToString;

    use super::*;

    /// Every `RhythmsError` variant formats a clear diagnostic message and the
    /// numeric validators accept finite/positive/non-negative values while
    /// rejecting invalid ones.
    #[test]
    fn display_messages_and_validators_cover_all_variants() {
        assert!(RhythmsError::EmptyNetwork.to_string().contains("empty"));
        assert!(RhythmsError::MatrixDimensionMismatch {
            expected: 4,
            got: 3,
        }
        .to_string()
        .contains("expected 4"));
        assert!(RhythmsError::NonPositiveStep(-0.1)
            .to_string()
            .contains("positive"));
        assert!(RhythmsError::InvalidParameter {
            name: "gamma",
            value: -1.0,
        }
        .to_string()
        .contains("gamma"));
        assert!(RhythmsError::IndexOutOfRange { index: 5, len: 3 }
            .to_string()
            .contains("out of range"));

        assert_eq!(check_finite("a", 1.5), Ok(1.5));
        assert!(check_finite("a", f64::NAN).is_err());
        assert_eq!(check_positive("b", 0.1), Ok(0.1));
        assert!(check_positive("b", 0.0).is_err());
        assert_eq!(check_non_negative("c", 0.0), Ok(0.0));
        assert!(check_non_negative("c", -0.01).is_err());
    }
}
