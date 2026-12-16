//! Error types and validation helpers for `simbiguity-films`.

use core::fmt;

/// Error returned when a parameter, geometry, or time step supplied to a
/// `simbiguity-films` model is non-finite or outside its valid physical range.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum FilmsError {
    /// A scalar parameter was non-finite or outside its allowed range.
    InvalidParameter {
        /// Parameter name.
        name: &'static str,
        /// Rejected value.
        value: f64,
    },
    /// A discrete grid, mesh resolution, or cell count was too small or invalid.
    InvalidGeometry {
        /// Name of the invalid count or geometry field.
        name: &'static str,
        /// Rejected count.
        value: usize,
    },
}

impl fmt::Display for FilmsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::InvalidParameter { name, value } => {
                write!(f, "invalid films parameter `{name}`: {value}")
            }
            Self::InvalidGeometry { name, value } => {
                write!(f, "invalid films geometry `{name}`: {value}")
            }
        }
    }
}

#[cfg(feature = "std")]
impl std::error::Error for FilmsError {}

/// Checks that `value` is finite and strictly greater than zero.
pub(crate) fn check_positive(name: &'static str, value: f64) -> Result<f64, FilmsError> {
    if value.is_finite() && value > 0.0 {
        Ok(value)
    } else {
        Err(FilmsError::InvalidParameter { name, value })
    }
}

/// Checks that `value` is finite and non-negative (`>= 0`).
pub(crate) fn check_non_negative(name: &'static str, value: f64) -> Result<f64, FilmsError> {
    if value.is_finite() && value >= 0.0 {
        Ok(value)
    } else {
        Err(FilmsError::InvalidParameter { name, value })
    }
}

/// Checks that `value` is finite.
pub(crate) fn check_finite(name: &'static str, value: f64) -> Result<f64, FilmsError> {
    if value.is_finite() {
        Ok(value)
    } else {
        Err(FilmsError::InvalidParameter { name, value })
    }
}
