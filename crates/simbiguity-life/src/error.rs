//! Error types for `simbiguity-life`.

use core::fmt;

/// Every fallible operation in `simbiguity-life` returns this error enum.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LifeError {
    /// A parameter is negative, zero where positivity is required, or non-finite.
    InvalidParameter(&'static str),
    /// The simulation time step `dt` is negative or non-finite.
    InvalidTimeStep,
    /// A statistical test or cross was invoked with an empty observation set or zero total.
    EmptySample,
}

impl fmt::Display for LifeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LifeError::InvalidParameter(name) => write!(f, "invalid parameter: {name}"),
            LifeError::InvalidTimeStep => {
                write!(f, "time step dt must be finite and non-negative")
            }
            LifeError::EmptySample => {
                write!(f, "sample counts and expected weights must be non-empty")
            }
        }
    }
}

#[cfg(feature = "std")]
impl std::error::Error for LifeError {}

#[inline(never)]
pub(crate) fn check_pos(v: f64, name: &'static str) -> Result<(), LifeError> {
    if !v.is_finite() || v <= 0.0 {
        Err(LifeError::InvalidParameter(name))
    } else {
        Ok(())
    }
}

#[inline(never)]
pub(crate) fn check_non_neg(v: f64, name: &'static str) -> Result<(), LifeError> {
    if !v.is_finite() || v < 0.0 {
        Err(LifeError::InvalidParameter(name))
    } else {
        Ok(())
    }
}

#[inline(never)]
pub(crate) fn check_all_pos(items: &[(f64, &'static str)]) -> Result<(), LifeError> {
    for &(v, name) in items {
        check_pos(v, name)?;
    }
    Ok(())
}
