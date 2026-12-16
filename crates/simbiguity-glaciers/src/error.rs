//! Error type for [`crate::Glacier`] construction and configuration.

use core::fmt;

/// Error returned when glacier grid dimensions, slices, or physical parameters
/// are invalid.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum GlacierError {
    /// Grid width or height is smaller than 2, or `width * height` overflows.
    InvalidDimensions {
        /// Human-readable reason the dimensions were rejected.
        reason: &'static str,
    },
    /// A caller-supplied grid slice did not match `width * height`.
    SliceLengthMismatch {
        /// Expected number of cells (`width * height`).
        expected: usize,
        /// Actual slice length provided.
        actual: usize,
    },
    /// A scalar physical parameter was non-finite or outside its valid range.
    InvalidParameter {
        /// Name of the rejected parameter.
        name: &'static str,
        /// Rejected value.
        value: f64,
    },
    /// A cell entry in a bed or thickness slice was non-finite or negative
    /// where non-negative values are required.
    InvalidCellValue {
        /// Flat row-major cell index (`iz * width + ix`).
        index: usize,
        /// Rejected cell value.
        value: f64,
    },
}

impl fmt::Display for GlacierError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::InvalidDimensions { reason } => {
                write!(f, "invalid glacier grid dimensions: {reason}")
            }
            Self::SliceLengthMismatch { expected, actual } => {
                write!(
                    f,
                    "slice length mismatch: expected {expected} cells, got {actual}"
                )
            }
            Self::InvalidParameter { name, value } => {
                write!(f, "invalid glacier parameter `{name}`: {value}")
            }
            Self::InvalidCellValue { index, value } => {
                write!(f, "invalid cell value at index {index}: {value}")
            }
        }
    }
}

#[cfg(feature = "std")]
impl std::error::Error for GlacierError {}
