//! Error type for [`crate`].

use core::fmt;

/// Validation error returned when constructing or configuring an aurora or
/// magnetospheric simulation with out-of-range or non-finite parameters.
#[derive(Debug, Clone, PartialEq)]
pub enum AuroraError {
    /// A numeric parameter was NaN, infinite, or outside its physical domain.
    InvalidParameter {
        /// Parameter name.
        name: &'static str,
        /// Human-readable reason.
        reason: &'static str,
    },
    /// A requested ray index or grid count was out of bounds.
    InvalidCount {
        /// Parameter name.
        name: &'static str,
        /// Minimum allowed count.
        min: usize,
        /// Actual value supplied.
        got: usize,
    },
}

impl fmt::Display for AuroraError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            AuroraError::InvalidParameter { name, reason } => {
                write!(f, "invalid aurora parameter `{name}`: {reason}")
            }
            AuroraError::InvalidCount { name, min, got } => {
                write!(
                    f,
                    "invalid aurora count `{name}`: need at least {min}, got {got}"
                )
            }
        }
    }
}

#[cfg(feature = "std")]
impl std::error::Error for AuroraError {}
