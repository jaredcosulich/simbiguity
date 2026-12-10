//! Error types for `simbiguity-hemodynamics`.

use core::fmt;

/// Why a hemodynamics configuration, step or deconvolution failed.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum HemodynamicsError {
    /// A time constant (such as transit time, decay or dispersion) was not strictly positive and finite.
    NonPositiveTimeConstant {
        /// Name of the offending time constant.
        name: &'static str,
        /// Value supplied by the caller.
        value: f64,
    },
    /// A blood volume (such as resting venous volume in millilitres) was not strictly positive and finite.
    NonPositiveVolume(f64),
    /// A simulation or sampling time step was not strictly positive and finite.
    NonPositiveStep(f64),
    /// A requested RK4 step exceeded the model's documented stability limit.
    StepExceedsLimit {
        /// Requested step in seconds.
        dt: f64,
        /// Maximum stable step in seconds.
        max_dt: f64,
    },
    /// Another physical parameter (resistance, compliance, shape, ratio, amplitude) was not positive and finite.
    NonPositiveParameter {
        /// Name of the offending parameter.
        name: &'static str,
        /// Value supplied by the caller.
        value: f64,
    },
    /// A parameter expected to be non-negative and finite (such as impedance, onset or regulariser) was invalid.
    NegativeParameter {
        /// Name of the offending parameter.
        name: &'static str,
        /// Value supplied by the caller.
        value: f64,
    },
    /// Resting oxygen extraction fraction was outside the open interval `(0, 1)`.
    InvalidExtractionFraction(f64),
    /// A non-finite number (`NaN` or `±∞`) appeared in an input series or event.
    NonFiniteInput,
    /// An empty signal or kernel was supplied where at least one sample is required.
    EmptySignal,
    /// The regularised least-squares normal matrix was singular and could not be inverted.
    SingularSystem,
}

impl fmt::Display for HemodynamicsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NonPositiveTimeConstant { name, value } => {
                write!(
                    f,
                    "time constant `{name}` must be positive and finite, got {value}"
                )
            }
            Self::NonPositiveVolume(v) => {
                write!(f, "volume must be positive and finite, got {v}")
            }
            Self::NonPositiveStep(dt) => {
                write!(f, "time step must be positive and finite, got {dt}")
            }
            Self::StepExceedsLimit { dt, max_dt } => {
                write!(f, "time step {dt} s exceeds stable RK4 limit {max_dt} s")
            }
            Self::NonPositiveParameter { name, value } => {
                write!(
                    f,
                    "parameter `{name}` must be positive and finite, got {value}"
                )
            }
            Self::NegativeParameter { name, value } => {
                write!(
                    f,
                    "parameter `{name}` must be non-negative and finite, got {value}"
                )
            }
            Self::InvalidExtractionFraction(e0) => {
                write!(
                    f,
                    "resting extraction fraction E0 must lie in (0, 1), got {e0}"
                )
            }
            Self::NonFiniteInput => write!(f, "input contains NaN or infinity"),
            Self::EmptySignal => write!(f, "signal or kernel must contain at least one sample"),
            Self::SingularSystem => write!(f, "deconvolution system is singular; increase lambda"),
        }
    }
}

#[cfg(feature = "std")]
impl std::error::Error for HemodynamicsError {}

pub(crate) fn check_positive_tc(name: &'static str, value: f64) -> Result<f64, HemodynamicsError> {
    if value.is_finite() && value > 0.0 {
        Ok(value)
    } else {
        Err(HemodynamicsError::NonPositiveTimeConstant { name, value })
    }
}

pub(crate) fn check_positive_param(
    name: &'static str,
    value: f64,
) -> Result<f64, HemodynamicsError> {
    if value.is_finite() && value > 0.0 {
        Ok(value)
    } else {
        Err(HemodynamicsError::NonPositiveParameter { name, value })
    }
}

pub(crate) fn check_non_negative(name: &'static str, value: f64) -> Result<f64, HemodynamicsError> {
    if value.is_finite() && value >= 0.0 {
        Ok(value)
    } else {
        Err(HemodynamicsError::NegativeParameter { name, value })
    }
}

pub(crate) fn check_positive_step(dt: f64) -> Result<f64, HemodynamicsError> {
    if dt.is_finite() && dt > 0.0 {
        Ok(dt)
    } else {
        Err(HemodynamicsError::NonPositiveStep(dt))
    }
}

pub(crate) fn check_positive_volume(v: f64) -> Result<f64, HemodynamicsError> {
    if v.is_finite() && v > 0.0 {
        Ok(v)
    } else {
        Err(HemodynamicsError::NonPositiveVolume(v))
    }
}
