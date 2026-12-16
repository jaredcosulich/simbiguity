//! Error types returned by `simbiguity-morphogenesis`.

use core::fmt;

/// Every way a morphogenesis parameter, domain, or query can be rejected.
#[derive(Debug, Clone, PartialEq)]
pub enum MorphogenesisError {
    /// Grid dimensions must be at least `2 × 2`.
    InvalidGridDimensions {
        /// Requested grid width (columns).
        width: usize,
        /// Requested grid height (rows).
        height: usize,
    },
    /// A model or domain parameter was non-finite or outside its valid range.
    InvalidParameter {
        /// Parameter name.
        name: &'static str,
        /// Rejected value.
        value: f64,
    },
    /// Time step must be finite and non-negative.
    InvalidTimeStep {
        /// Rejected time step.
        dt: f64,
    },
    /// FFT wavelength analysis requires power-of-two grid dimensions.
    NonPowerOfTwoGrid {
        /// Grid width.
        width: usize,
        /// Grid height.
        height: usize,
    },
    /// A caller-supplied slice did not match the grid cell count.
    DimensionMismatch {
        /// Expected number of cells (`width * height`).
        expected: usize,
        /// Actual slice length supplied.
        got: usize,
    },
}

impl fmt::Display for MorphogenesisError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            MorphogenesisError::InvalidGridDimensions { width, height } => {
                write!(
                    f,
                    "grid dimensions must be at least 2x2, got {width}x{height}"
                )
            }
            MorphogenesisError::InvalidParameter { name, value } => {
                write!(f, "invalid morphogenesis parameter `{name}`: {value}")
            }
            MorphogenesisError::InvalidTimeStep { dt } => {
                write!(f, "time step dt must be finite and >= 0, got {dt}")
            }
            MorphogenesisError::NonPowerOfTwoGrid { width, height } => {
                write!(
                    f,
                    "wavelength FFT requires power-of-two dimensions, got {width}x{height}"
                )
            }
            MorphogenesisError::DimensionMismatch { expected, got } => {
                write!(f, "buffer length mismatch: expected {expected}, got {got}")
            }
        }
    }
}

#[cfg(feature = "std")]
impl std::error::Error for MorphogenesisError {}
