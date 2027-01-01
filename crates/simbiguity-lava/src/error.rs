//! Error types and input validation helpers for `simbiguity-lava`.

use core::fmt;

/// Every way constructing or configuring a [`crate::LavaFlow`] can fail.
#[derive(Debug, Clone, PartialEq)]
pub enum LavaError {
    /// Grid dimensions are too small (`width < 2` or `height < 2`) or overflow `usize`.
    InvalidDimensions {
        /// Human-readable reason.
        reason: &'static str,
    },
    /// A slice length did not match `width * height`.
    SliceLengthMismatch {
        /// Expected number of cells.
        expected: usize,
        /// Actual slice length supplied.
        actual: usize,
    },
    /// A scalar parameter was non-finite, non-positive, or out of valid physical range.
    InvalidParameter {
        /// Parameter name.
        name: &'static str,
        /// Rejected value.
        value: f64,
    },
    /// A grid coordinate fell outside `0..width` or `0..height`.
    OutOfBounds {
        /// Cell x coordinate.
        x: usize,
        /// Cell z coordinate.
        z: usize,
        /// Grid width.
        width: usize,
        /// Grid height.
        height: usize,
    },
    /// A bed or thickness array contained a non-finite or invalid entry.
    InvalidCellValue {
        /// Linear cell index (`z * width + x`).
        index: usize,
        /// Rejected value.
        value: f64,
    },
}

impl fmt::Display for LavaError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LavaError::InvalidDimensions { reason } => {
                write!(f, "invalid grid dimensions: {reason}")
            }
            LavaError::SliceLengthMismatch { expected, actual } => {
                write!(f, "expected {expected} cells, got {actual}")
            }
            LavaError::InvalidParameter { name, value } => {
                write!(f, "invalid parameter `{name}`: {value}")
            }
            LavaError::OutOfBounds {
                x,
                z,
                width,
                height,
            } => write!(f, "cell ({x}, {z}) is outside grid bounds {width}x{height}"),
            LavaError::InvalidCellValue { index, value } => {
                write!(f, "invalid cell value at index {index}: {value}")
            }
        }
    }
}

#[cfg(feature = "std")]
impl std::error::Error for LavaError {}

/// Checks that `value` is finite and strictly greater than zero.
#[inline]
pub(crate) fn check_positive(name: &'static str, value: f64) -> Result<f64, LavaError> {
    if value.is_finite() && value > 0.0 {
        Ok(value)
    } else {
        Err(LavaError::InvalidParameter { name, value })
    }
}

/// Checks that `value` is finite and `>= 0.0`.
#[inline]
pub(crate) fn check_non_negative(name: &'static str, value: f64) -> Result<f64, LavaError> {
    if value.is_finite() && value >= 0.0 {
        Ok(value)
    } else {
        Err(LavaError::InvalidParameter { name, value })
    }
}

/// Validates grid dimensions, bed slice length/finiteness, and cell spacing,
/// returning the total cell count `width * height`.
pub(crate) fn validate_grid_inputs(
    width: usize,
    height: usize,
    bed: &[f64],
    cell_size: f64,
) -> Result<usize, LavaError> {
    if width < 2 || height < 2 {
        return Err(LavaError::InvalidDimensions {
            reason: "width and height must both be >= 2",
        });
    }
    let n = width
        .checked_mul(height)
        .ok_or(LavaError::InvalidDimensions {
            reason: "width * height overflows usize",
        })?;
    if bed.len() != n {
        return Err(LavaError::SliceLengthMismatch {
            expected: n,
            actual: bed.len(),
        });
    }
    check_positive("cell_size", cell_size)?;
    for (index, &b) in bed.iter().enumerate() {
        if !b.is_finite() {
            return Err(LavaError::InvalidCellValue { index, value: b });
        }
    }
    Ok(n)
}
