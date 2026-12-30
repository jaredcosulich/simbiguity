//! Errors returned by fallible constructors and setters in `simbiguity-flocks`.

use core::fmt;

/// An invalid parameter or configuration passed to a flock or Vicsek simulation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlockError {
    /// A named numeric parameter was non-finite, negative, or out of range.
    InvalidParameter(&'static str),
    /// Agent count must be at least 1.
    EmptyFlock,
    /// Bounding box `min` was not strictly less than `max` on every axis.
    InvalidBounds,
    /// Time step `dt` was non-finite or negative.
    InvalidTimeStep,
}

impl fmt::Display for FlockError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            FlockError::InvalidParameter(name) => write!(f, "invalid flock parameter: {name}"),
            FlockError::EmptyFlock => write!(f, "flock must contain at least one agent"),
            FlockError::InvalidBounds => {
                write!(f, "bounds min must be strictly less than bounds max")
            }
            FlockError::InvalidTimeStep => write!(f, "time step dt must be finite and >= 0"),
        }
    }
}

#[cfg(feature = "std")]
impl std::error::Error for FlockError {}

/// Checks that `v` is finite and within `[lo, hi]`.
#[inline(never)]
pub(crate) fn in_range(v: f64, lo: f64, hi: f64, name: &'static str) -> Result<f64, FlockError> {
    if v.is_finite() && v >= lo && v <= hi {
        Ok(v)
    } else {
        Err(FlockError::InvalidParameter(name))
    }
}

/// Checks that `v` is finite and strictly greater than zero.
#[inline(never)]
pub(crate) fn positive(v: f64, name: &'static str) -> Result<f64, FlockError> {
    if v.is_finite() && v > 0.0 {
        Ok(v)
    } else {
        Err(FlockError::InvalidParameter(name))
    }
}
