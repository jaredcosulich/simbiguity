//! Error type and parameter validators for `simbiguity-ice`.

use core::fmt;

/// Error returned when an ice column, pack grid, or physical parameter is invalid.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum IceError {
    /// A scalar physical parameter was non-finite or violated its domain.
    InvalidParameter {
        /// Parameter name.
        name: &'static str,
        /// Rejected value.
        value: f64,
    },
    /// A scalar parameter fell outside its inclusive `[min, max]` range.
    OutOfRange {
        /// Parameter name.
        name: &'static str,
        /// Rejected value.
        value: f64,
        /// Minimum allowed value.
        min: f64,
        /// Maximum allowed value.
        max: f64,
    },
    /// Column layer count was below the minimum required (`>= 2`).
    InvalidLayers(usize),
    /// 2D ice-pack grid dimensions were invalid (`width < 2`, `height < 2`, or overflow).
    InvalidGrid {
        /// Requested grid width.
        width: usize,
        /// Requested grid height.
        height: usize,
    },
}

impl fmt::Display for IceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::InvalidParameter { name, value } => {
                write!(f, "invalid ice parameter `{name}`: {value}")
            }
            Self::OutOfRange {
                name,
                value,
                min,
                max,
            } => write!(
                f,
                "ice parameter `{name}` ({value}) out of range [{min}, {max}]"
            ),
            Self::InvalidLayers(n) => {
                write!(f, "water column requires at least 2 layers, got {n}")
            }
            Self::InvalidGrid { width, height } => {
                write!(f, "invalid ice pack grid dimensions {width}x{height}")
            }
        }
    }
}

#[cfg(feature = "std")]
impl std::error::Error for IceError {}

/// Ensures `value` is finite.
pub(crate) fn check_finite(value: f64, name: &'static str) -> Result<f64, IceError> {
    if value.is_finite() {
        Ok(value)
    } else {
        Err(IceError::InvalidParameter { name, value })
    }
}

/// Ensures `value` is finite and strictly positive (`> 0`).
pub(crate) fn check_positive(value: f64, name: &'static str) -> Result<f64, IceError> {
    if value.is_finite() && value > 0.0 {
        Ok(value)
    } else {
        Err(IceError::InvalidParameter { name, value })
    }
}

/// Ensures `value` is finite and non-negative (`>= 0`).
pub(crate) fn check_non_negative(value: f64, name: &'static str) -> Result<f64, IceError> {
    if value.is_finite() && value >= 0.0 {
        Ok(value)
    } else {
        Err(IceError::InvalidParameter { name, value })
    }
}

/// Ensures `value` is finite and within `[min, max]`.
pub(crate) fn check_range(
    value: f64,
    min: f64,
    max: f64,
    name: &'static str,
) -> Result<f64, IceError> {
    if !value.is_finite() {
        return Err(IceError::InvalidParameter { name, value });
    }
    if value < min || value > max {
        return Err(IceError::OutOfRange {
            name,
            value,
            min,
            max,
        });
    }
    Ok(value)
}
