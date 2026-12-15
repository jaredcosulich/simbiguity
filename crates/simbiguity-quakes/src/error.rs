//! Error types for [`crate`] (`simbiguity-quakes`).

use core::fmt;

/// Every validation or domain error returned by `simbiguity-quakes`.
#[derive(Debug, Clone, PartialEq)]
pub enum QuakesError {
    /// A numeric parameter was non-finite (`NaN` or infinite).
    NonFiniteParameter {
        /// Name of the offending parameter.
        name: &'static str,
    },
    /// A parameter that must be strictly positive was zero or negative.
    NonPositiveParameter {
        /// Name of the offending parameter.
        name: &'static str,
    },
    /// A parameter that must be non-negative was negative.
    NegativeParameter {
        /// Name of the offending parameter.
        name: &'static str,
    },
    /// A parameter fell outside its physically valid closed interval.
    OutOfRange {
        /// Name of the offending parameter.
        name: &'static str,
        /// Inclusive lower bound.
        min: f64,
        /// Inclusive upper bound.
        max: f64,
    },
    /// Static friction must strictly exceed dynamic friction for stick-slip.
    InvalidFrictionOrder,
    /// P-wave speed must strictly exceed S-wave speed (`v_p > v_s > 0`).
    InvalidWaveSpeeds,
    /// Grid dimensions or block count were too small or mismatched with a slice.
    InvalidGrid {
        /// Short explanation of the mismatch.
        reason: &'static str,
    },
    /// Not enough samples or observations above the completeness threshold.
    InsufficientData {
        /// Short explanation of what was missing.
        reason: &'static str,
    },
    /// Seismic stations were degenerate (collinear or coincident) so triangulation failed.
    DegenerateGeometry,
    /// Building storey count must be at least 1 and within structural bounds.
    InvalidStoreys,
    /// Structural damping ratio must be finite and within `[0, 1)`.
    InvalidDamping,
}

impl fmt::Display for QuakesError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            QuakesError::NonFiniteParameter { name } => {
                write!(f, "parameter `{name}` must be finite")
            }
            QuakesError::NonPositiveParameter { name } => {
                write!(f, "parameter `{name}` must be strictly positive")
            }
            QuakesError::NegativeParameter { name } => {
                write!(f, "parameter `{name}` must be non-negative")
            }
            QuakesError::OutOfRange { name, min, max } => {
                write!(f, "parameter `{name}` must lie within [{min}, {max}]")
            }
            QuakesError::InvalidFrictionOrder => {
                write!(
                    f,
                    "static_friction must be strictly greater than dynamic_friction"
                )
            }
            QuakesError::InvalidWaveSpeeds => {
                write!(
                    f,
                    "P-wave speed must strictly exceed S-wave speed (vp > vs > 0)"
                )
            }
            QuakesError::InvalidGrid { reason } => write!(f, "invalid fault grid: {reason}"),
            QuakesError::InsufficientData { reason } => write!(f, "insufficient data: {reason}"),
            QuakesError::DegenerateGeometry => {
                write!(
                    f,
                    "seismic stations are collinear or coincident; cannot triangulate"
                )
            }
            QuakesError::InvalidStoreys => {
                write!(f, "building storey count must be between 1 and 200")
            }
            QuakesError::InvalidDamping => {
                write!(
                    f,
                    "structural damping ratio must be finite and within [0, 1)"
                )
            }
        }
    }
}

#[cfg(feature = "std")]
impl std::error::Error for QuakesError {}

/// Validates that `value` is finite and strictly positive.
#[inline]
pub(crate) fn require_positive(name: &'static str, value: f64) -> Result<f64, QuakesError> {
    if !value.is_finite() {
        return Err(QuakesError::NonFiniteParameter { name });
    }
    if value <= 0.0 {
        return Err(QuakesError::NonPositiveParameter { name });
    }
    Ok(value)
}

/// Validates that `value` is finite and non-negative.
#[inline]
pub(crate) fn require_non_negative(name: &'static str, value: f64) -> Result<f64, QuakesError> {
    if !value.is_finite() {
        return Err(QuakesError::NonFiniteParameter { name });
    }
    if value < 0.0 {
        return Err(QuakesError::NegativeParameter { name });
    }
    Ok(value)
}

/// Validates that `value` is finite and lies in `[min, max]`.
#[inline]
pub(crate) fn require_range(
    name: &'static str,
    value: f64,
    min: f64,
    max: f64,
) -> Result<f64, QuakesError> {
    if !value.is_finite() {
        return Err(QuakesError::NonFiniteParameter { name });
    }
    if value < min || value > max {
        return Err(QuakesError::OutOfRange { name, min, max });
    }
    Ok(value)
}
