//! Error type for `simbiguity-terrain`.

use core::fmt;

/// Every way a terrain simulation call can refuse invalid input.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TerrainError {
    /// Grid dimensions are too small (must be at least `3 × 3`) or overflow.
    InvalidGridSize,
    /// A numeric parameter was non-finite or out of its physical range.
    InvalidParameter(&'static str),
    /// A height or uplift slice did not match the grid cell count `width * height`.
    LengthMismatch,
    /// No rock strata were provided for a layered landscape.
    EmptyLayers,
    /// A catalog rock id had no geological erodibility / talus data.
    UnknownRock,
}

impl fmt::Display for TerrainError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TerrainError::InvalidGridSize => {
                write!(f, "terrain grid must be at least 3x3 cells")
            }
            TerrainError::InvalidParameter(name) => {
                write!(f, "invalid terrain parameter: {name}")
            }
            TerrainError::LengthMismatch => {
                write!(f, "slice length does not match terrain grid cell count")
            }
            TerrainError::EmptyLayers => {
                write!(f, "layered rock stack must contain at least one layer")
            }
            TerrainError::UnknownRock => {
                write!(f, "material catalog entry has no geological erosion data")
            }
        }
    }
}

#[cfg(feature = "std")]
impl std::error::Error for TerrainError {}
