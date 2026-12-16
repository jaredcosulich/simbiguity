//! Error types for [`crate`] construction and parameter validation.

use core::fmt;

/// Errors returned when constructing or configuring an avalanche simulation.
#[derive(Debug, Clone, PartialEq)]
pub enum AvalancheError {
    /// Grid dimensions must each be at least `2` cells.
    InvalidGridSize {
        /// Requested grid width in cells.
        width: usize,
        /// Requested grid height in cells.
        height: usize,
    },
    /// Cell spacing must be finite and strictly positive.
    InvalidCellSize(f64),
    /// A physical or numerical parameter is non-finite or outside its valid range.
    InvalidParameter {
        /// Parameter name.
        name: &'static str,
        /// Offending value.
        value: f64,
    },
    /// A supplied grid slice did not match `width * height`.
    BufferLengthMismatch {
        /// Expected number of cells (`width * height`).
        expected: usize,
        /// Actual slice length supplied.
        actual: usize,
    },
    /// A requested time step was non-finite or negative.
    InvalidTimestep(f64),
}

impl fmt::Display for AvalancheError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidGridSize { width, height } => {
                write!(
                    f,
                    "invalid avalanche grid size {width}x{height} (need >= 2x2)"
                )
            }
            Self::InvalidCellSize(dx) => {
                write!(
                    f,
                    "invalid avalanche cell size {dx} m (must be finite and > 0)"
                )
            }
            Self::InvalidParameter { name, value } => {
                write!(f, "invalid avalanche parameter `{name}`: {value}")
            }
            Self::BufferLengthMismatch { expected, actual } => {
                write!(
                    f,
                    "avalanche field buffer length mismatch: expected {expected}, got {actual}"
                )
            }
            Self::InvalidTimestep(dt) => {
                write!(
                    f,
                    "invalid avalanche timestep {dt} s (must be finite and >= 0)"
                )
            }
        }
    }
}

#[cfg(feature = "std")]
impl std::error::Error for AvalancheError {}
