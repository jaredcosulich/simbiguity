//! Error types and input validation helpers for `simbiguity-wildfire`.

use core::fmt;

/// Every way constructing or updating a wildfire simulation can fail.
#[derive(Debug, Clone, PartialEq)]
pub enum WildfireError {
    /// Grid dimensions are invalid (width and height must each be at least 2).
    InvalidDimensions {
        /// Grid column count provided.
        width: usize,
        /// Grid row count provided.
        height: usize,
    },
    /// A per-cell slice length does not match `width * height`.
    SliceLengthMismatch {
        /// Name of the slice parameter.
        field: &'static str,
        /// Expected number of cells (`width * height`).
        expected: usize,
        /// Actual slice length provided.
        actual: usize,
    },
    /// A numeric parameter is non-finite or outside its physically valid domain.
    InvalidParameter {
        /// Name of the invalid parameter.
        name: &'static str,
        /// Explanation of the violated constraint.
        reason: &'static str,
    },
    /// A cell coordinate or world position lies outside the grid domain.
    OutOfBounds {
        /// Requested column index or x coordinate description.
        reason: &'static str,
    },
    /// A fuel model code does not match any standard Anderson or Scott & Burgan model.
    UnknownFuelModel {
        /// Unrecognized fuel model numeric code.
        code: u16,
    },
}

impl fmt::Display for WildfireError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            WildfireError::InvalidDimensions { width, height } => {
                write!(
                    f,
                    "invalid wildfire grid dimensions ({width}x{height}): width and height must be >= 2"
                )
            }
            WildfireError::SliceLengthMismatch {
                field,
                expected,
                actual,
            } => {
                write!(
                    f,
                    "{field} slice length mismatch: expected {expected}, got {actual}"
                )
            }
            WildfireError::InvalidParameter { name, reason } => {
                write!(f, "invalid parameter `{name}`: {reason}")
            }
            WildfireError::OutOfBounds { reason } => {
                write!(f, "out of bounds: {reason}")
            }
            WildfireError::UnknownFuelModel { code } => {
                write!(f, "unknown fuel model code {code}")
            }
        }
    }
}

#[cfg(feature = "std")]
impl std::error::Error for WildfireError {}

#[inline]
pub(crate) fn check_finite(name: &'static str, value: f64) -> Result<(), WildfireError> {
    if !value.is_finite() {
        return Err(WildfireError::InvalidParameter {
            name,
            reason: "must be finite",
        });
    }
    Ok(())
}

#[inline]
pub(crate) fn check_positive(name: &'static str, value: f64) -> Result<(), WildfireError> {
    if !value.is_finite() || value <= 0.0 {
        return Err(WildfireError::InvalidParameter {
            name,
            reason: "must be finite and > 0",
        });
    }
    Ok(())
}

#[inline]
pub(crate) fn check_non_negative(name: &'static str, value: f64) -> Result<(), WildfireError> {
    if !value.is_finite() || value < 0.0 {
        return Err(WildfireError::InvalidParameter {
            name,
            reason: "must be finite and >= 0",
        });
    }
    Ok(())
}
