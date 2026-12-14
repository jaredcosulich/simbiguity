//! Error types and parameter validation helpers for `simbiguity-wind`.

use core::fmt;

/// Errors returned when constructing or configuring a [`crate::WindField`].
#[derive(Debug, Clone, PartialEq)]
pub enum WindError {
    /// Grid dimensions are too small or slices do not match `nx * nz`.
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
    /// The mass-consistent Poisson solver did not converge cleanly.
    SolverFailed {
        /// Final maximum discrete divergence (s⁻¹).
        residual: f64,
    },
}

impl fmt::Display for WindError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            WindError::InvalidDimensions { reason } => {
                write!(f, "invalid wind grid dimensions: {reason}")
            }
            WindError::InvalidParameter {
                name,
                value,
                expected,
            } => write!(
                f,
                "invalid wind parameter `{name}` = {value} (expected {expected})"
            ),
            WindError::SolverFailed { residual } => {
                write!(
                    f,
                    "mass-consistent wind solver failed to converge (residual {residual:.3e} s^-1)"
                )
            }
        }
    }
}

#[cfg(feature = "std")]
impl std::error::Error for WindError {}

/// Validates that `value` is finite and strictly positive.
pub(crate) fn check_positive(name: &'static str, value: f64) -> Result<f64, WindError> {
    if value.is_finite() && value > 0.0 {
        Ok(value)
    } else {
        Err(WindError::InvalidParameter {
            name,
            value,
            expected: "finite and > 0",
        })
    }
}

/// Validates that `value` is finite and non-negative.
pub(crate) fn check_non_negative(name: &'static str, value: f64) -> Result<f64, WindError> {
    if value.is_finite() && value >= 0.0 {
        Ok(value)
    } else {
        Err(WindError::InvalidParameter {
            name,
            value,
            expected: "finite and >= 0",
        })
    }
}

/// Validates that `value` is finite.
pub(crate) fn check_finite(name: &'static str, value: f64) -> Result<f64, WindError> {
    if value.is_finite() {
        Ok(value)
    } else {
        Err(WindError::InvalidParameter {
            name,
            value,
            expected: "finite",
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::format;

    /// Confirms positive, non-negative and finite validators accept valid inputs
    /// and produce informative error displays on invalid ones.
    #[test]
    fn validators_reject_non_finite_and_out_of_range() {
        assert_eq!(check_positive("cell_size", 10.0), Ok(10.0));
        assert!(check_positive("cell_size", 0.0).is_err());
        assert!(check_positive("cell_size", -1.0).is_err());
        assert!(check_positive("cell_size", f64::NAN).is_err());

        assert_eq!(check_non_negative("speed", 0.0), Ok(0.0));
        assert!(check_non_negative("speed", -0.1).is_err());
        assert!(check_non_negative("speed", f64::INFINITY).is_err());

        assert_eq!(check_finite("from_deg", -45.0), Ok(-45.0));
        assert!(check_finite("from_deg", f64::NAN).is_err());

        let msg = format!(
            "{}",
            WindError::InvalidDimensions {
                reason: "nx must be >= 2"
            }
        );
        assert!(msg.contains("nx must be >= 2"));
        let msg2 = format!("{}", WindError::SolverFailed { residual: 1e-3 });
        assert!(msg2.contains("failed to converge"));
    }
}
