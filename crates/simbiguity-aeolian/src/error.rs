//! Error types and parameter validation helpers for `simbiguity-aeolian`.

use core::fmt;

/// Errors returned when constructing or configuring a [`crate::DuneField`] or
/// validating a [`crate::GrainMaterial`].
#[derive(Debug, Clone, PartialEq)]
pub enum AeolianError {
    /// Grid dimensions are too small or an input slice length does not match `nx * nz`.
    InvalidDimensions {
        /// Human-readable description of the dimension mismatch.
        reason: &'static str,
    },
    /// A physical parameter is non-finite or outside its valid domain.
    InvalidParameter {
        /// Parameter name.
        name: &'static str,
        /// Value that failed validation.
        value: f64,
        /// Human-readable valid range.
        expected: &'static str,
    },
}

impl fmt::Display for AeolianError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            AeolianError::InvalidDimensions { reason } => {
                write!(f, "invalid aeolian grid dimensions: {reason}")
            }
            AeolianError::InvalidParameter {
                name,
                value,
                expected,
            } => write!(
                f,
                "invalid aeolian parameter `{name}` = {value} (expected {expected})"
            ),
        }
    }
}

#[cfg(feature = "std")]
impl std::error::Error for AeolianError {}

/// Validates that `value` is finite and strictly positive.
pub(crate) fn check_positive(name: &'static str, value: f64) -> Result<f64, AeolianError> {
    if value.is_finite() && value > 0.0 {
        Ok(value)
    } else {
        Err(AeolianError::InvalidParameter {
            name,
            value,
            expected: "finite and > 0",
        })
    }
}

/// Validates that `value` is finite and non-negative.
pub(crate) fn check_non_negative(name: &'static str, value: f64) -> Result<f64, AeolianError> {
    if value.is_finite() && value >= 0.0 {
        Ok(value)
    } else {
        Err(AeolianError::InvalidParameter {
            name,
            value,
            expected: "finite and >= 0",
        })
    }
}

/// Validates that `value` is finite and within `[lo, hi]`.
pub(crate) fn check_range(
    name: &'static str,
    value: f64,
    lo: f64,
    hi: f64,
    expected: &'static str,
) -> Result<f64, AeolianError> {
    if value.is_finite() && value >= lo && value <= hi {
        Ok(value)
    } else {
        Err(AeolianError::InvalidParameter {
            name,
            value,
            expected,
        })
    }
}
