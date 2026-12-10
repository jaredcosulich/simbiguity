//! Errors returned by [`crate`] when parameters or inputs are out of range.

use core::fmt;

/// Why a plant simulation call failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlantError {
    /// A numeric parameter was NaN, infinite, or outside its valid range.
    InvalidParameter(&'static str),
    /// A supplied light direction vector had zero length or non-finite components.
    InvalidLightDirection,
    /// The requested day of year was outside `1.0..=366.0` or non-finite.
    InvalidDayOfYear,
    /// A species parameter set contained an invalid radius, height, or weight.
    InvalidSpecies(&'static str),
}

impl fmt::Display for PlantError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            PlantError::InvalidParameter(msg) => write!(f, "invalid parameter: {msg}"),
            PlantError::InvalidLightDirection => {
                write!(f, "light direction must be finite and non-zero")
            }
            PlantError::InvalidDayOfYear => {
                write!(f, "day of year must be finite and in 1..=366")
            }
            PlantError::InvalidSpecies(msg) => write!(f, "invalid species parameter: {msg}"),
        }
    }
}

#[cfg(feature = "std")]
impl std::error::Error for PlantError {}
