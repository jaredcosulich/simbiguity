//! Error types for the shallow-water rivers engine.

use core::fmt;

/// Errors returned by [`crate::RiverField`] construction and mutation calls.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum RiversError {
    /// Grid dimensions must both be at least 1.
    InvalidGridDimensions {
        /// Requested grid width in cells.
        width: usize,
        /// Requested grid height in cells.
        height: usize,
    },
    /// Supplied bed elevation slice length did not match `width * height`.
    BedLengthMismatch {
        /// Expected number of cells (`width * height`).
        expected: usize,
        /// Actual slice length supplied.
        actual: usize,
    },
    /// Cell spacing must be finite and strictly positive.
    InvalidCellSize {
        /// Supplied cell size in metres.
        cell_size: f64,
    },
    /// Manning's roughness coefficient `n` must be finite and non-negative.
    InvalidManningN {
        /// Supplied Manning roughness value.
        value: f64,
    },
    /// Supplied per-cell Manning slice length did not match `width * height`.
    ManningLengthMismatch {
        /// Expected number of cells (`width * height`).
        expected: usize,
        /// Actual slice length supplied.
        actual: usize,
    },
    /// Supplied bed elevation contains a non-finite value.
    NonFiniteBed {
        /// Cell index with a non-finite elevation.
        index: usize,
    },
    /// Water depth must be finite and non-negative.
    InvalidDepth {
        /// Supplied water depth in metres.
        depth: f64,
    },
    /// Flow rate or rainfall rate must be finite (and non-negative where required).
    InvalidRate {
        /// Supplied rate value.
        rate: f64,
    },
    /// Supplied rainfall field length did not match `width * height`.
    RainLengthMismatch {
        /// Expected number of cells (`width * height`).
        expected: usize,
        /// Actual slice length supplied.
        actual: usize,
    },
    /// Requested grid coordinate is outside `0..width` or `0..height`.
    CellOutOfBounds {
        /// Requested x cell index.
        x: usize,
        /// Requested z cell index.
        z: usize,
        /// Grid width.
        width: usize,
        /// Grid height.
        height: usize,
    },
    /// Time step must be finite and non-negative.
    InvalidTimeStep {
        /// Supplied time step in seconds.
        dt: f64,
    },
}

impl fmt::Display for RiversError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RiversError::InvalidGridDimensions { width, height } => {
                write!(
                    f,
                    "grid dimensions must be at least 1x1 (got {width}x{height})"
                )
            }
            RiversError::BedLengthMismatch { expected, actual } => {
                write!(
                    f,
                    "bed slice length mismatch: expected {expected}, got {actual}"
                )
            }
            RiversError::InvalidCellSize { .. } => {
                f.write_str("cell size must be finite and strictly positive")
            }
            RiversError::InvalidManningN { .. } => {
                f.write_str("Manning roughness n must be finite and non-negative")
            }
            RiversError::ManningLengthMismatch { expected, actual } => {
                write!(
                    f,
                    "Manning slice length mismatch: expected {expected}, got {actual}"
                )
            }
            RiversError::NonFiniteBed { index } => {
                write!(f, "bed elevation at cell {index} is not finite")
            }
            RiversError::InvalidDepth { .. } => {
                f.write_str("water depth must be finite and non-negative")
            }
            RiversError::InvalidRate { .. } => f.write_str("rain or source rate is invalid"),
            RiversError::RainLengthMismatch { expected, actual } => {
                write!(
                    f,
                    "rain slice length mismatch: expected {expected}, got {actual}"
                )
            }
            RiversError::CellOutOfBounds {
                x,
                z,
                width,
                height,
            } => {
                write!(f, "cell ({x}, {z}) is outside {width}x{height} grid")
            }
            RiversError::InvalidTimeStep { .. } => {
                f.write_str("time step dt must be finite and non-negative")
            }
        }
    }
}

#[cfg(feature = "std")]
impl std::error::Error for RiversError {}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::format;

    /// Every RiversError variant formats to a clear, non-empty message.
    #[test]
    fn error_variants_display_non_empty_messages() {
        let cases = [
            RiversError::InvalidGridDimensions {
                width: 0,
                height: 4,
            },
            RiversError::BedLengthMismatch {
                expected: 16,
                actual: 12,
            },
            RiversError::InvalidCellSize { cell_size: 0.0 },
            RiversError::InvalidManningN { value: -0.1 },
            RiversError::ManningLengthMismatch {
                expected: 16,
                actual: 4,
            },
            RiversError::NonFiniteBed { index: 3 },
            RiversError::InvalidDepth { depth: -1.0 },
            RiversError::InvalidRate { rate: f64::NAN },
            RiversError::RainLengthMismatch {
                expected: 16,
                actual: 2,
            },
            RiversError::CellOutOfBounds {
                x: 9,
                z: 1,
                width: 4,
                height: 4,
            },
            RiversError::InvalidTimeStep { dt: -0.5 },
        ];
        for err in cases {
            let msg = format!("{err}");
            assert!(!msg.is_empty(), "empty Display for {err:?}");
        }
    }
}
