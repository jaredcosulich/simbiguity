//! Error types for `simbiguity-hurricanes`.

use core::fmt;

/// Error returned when a parameter, grid dimension, or slice length supplied to
/// `simbiguity-hurricanes` is non-finite or outside its valid physical range.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum HurricaneError {
    /// A scalar parameter was non-finite or outside its valid range.
    InvalidParameter {
        /// Parameter name.
        name: &'static str,
        /// Rejected value.
        value: f64,
    },
    /// A 2D grid dimension was zero.
    InvalidGrid {
        /// Requested grid width.
        width: usize,
        /// Requested grid height.
        height: usize,
    },
    /// A caller-supplied field slice did not match the storm grid cell count.
    SliceLengthMismatch {
        /// Slice parameter name.
        name: &'static str,
        /// Expected number of cells (`width * height`).
        expected: usize,
        /// Actual slice length supplied.
        actual: usize,
    },
}

impl fmt::Display for HurricaneError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::InvalidParameter { name, value } => {
                write!(f, "invalid hurricane parameter `{name}`: {value}")
            }
            Self::InvalidGrid { width, height } => {
                write!(f, "invalid hurricane grid dimensions: {width}x{height}")
            }
            Self::SliceLengthMismatch {
                name,
                expected,
                actual,
            } => {
                write!(
                    f,
                    "hurricane slice `{name}` length mismatch: expected {expected}, got {actual}"
                )
            }
        }
    }
}

#[cfg(feature = "std")]
impl std::error::Error for HurricaneError {}
