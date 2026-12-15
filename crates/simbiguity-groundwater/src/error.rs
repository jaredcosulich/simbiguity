//! Validation and solver error types for [`crate`].

use core::fmt;

/// Errors returned when constructing or stepping groundwater models.
#[derive(Debug, Clone, PartialEq)]
pub enum GroundwaterError {
    /// A grid dimension was zero or below the required minimum.
    InvalidGridSize {
        /// Number of columns requested.
        nx: usize,
        /// Number of rows requested.
        ny: usize,
    },
    /// A scalar parameter was non-finite or outside its valid physical range.
    InvalidParameter {
        /// Name of the offending parameter.
        name: &'static str,
        /// The rejected value.
        value: f64,
    },
    /// A `(col, row)` coordinate was outside the grid bounds.
    OutOfBounds {
        /// Column index.
        col: usize,
        /// Row index.
        row: usize,
        /// Grid column count.
        nx: usize,
        /// Grid row count.
        ny: usize,
    },
    /// A slice length did not match the grid cell count.
    LengthMismatch {
        /// Expected number of elements.
        expected: usize,
        /// Actual number of elements supplied.
        got: usize,
    },
    /// The Darcy or fracture-network linear system was singular (e.g. no fixed-head reference).
    SingularSystem,
    /// An iterative nonlinear solver failed to converge within its iteration cap.
    DidNotConverge {
        /// Solver phase that failed.
        phase: &'static str,
        /// Final residual or step delta.
        residual: f64,
    },
}

impl fmt::Display for GroundwaterError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidGridSize { nx, ny } => {
                write!(f, "invalid groundwater grid size {nx}x{ny}")
            }
            Self::InvalidParameter { name, value } => {
                write!(f, "invalid parameter `{name}` = {value}")
            }
            Self::OutOfBounds { col, row, nx, ny } => {
                write!(f, "cell ({col}, {row}) out of bounds for {nx}x{ny} grid")
            }
            Self::LengthMismatch { expected, got } => {
                write!(f, "expected {expected} values, got {got}")
            }
            Self::SingularSystem => {
                write!(
                    f,
                    "linear system is singular (provide at least one fixed-head cell or spring)"
                )
            }
            Self::DidNotConverge { phase, residual } => {
                write!(f, "{phase} did not converge (residual = {residual:e})")
            }
        }
    }
}

#[cfg(feature = "std")]
impl std::error::Error for GroundwaterError {}

pub(crate) fn check_finite(name: &'static str, value: f64) -> Result<f64, GroundwaterError> {
    if value.is_finite() {
        Ok(value)
    } else {
        Err(GroundwaterError::InvalidParameter { name, value })
    }
}

pub(crate) fn check_positive(name: &'static str, value: f64) -> Result<f64, GroundwaterError> {
    if value.is_finite() && value > 0.0 {
        Ok(value)
    } else {
        Err(GroundwaterError::InvalidParameter { name, value })
    }
}

pub(crate) fn check_non_negative(name: &'static str, value: f64) -> Result<f64, GroundwaterError> {
    if value.is_finite() && value >= 0.0 {
        Ok(value)
    } else {
        Err(GroundwaterError::InvalidParameter { name, value })
    }
}
