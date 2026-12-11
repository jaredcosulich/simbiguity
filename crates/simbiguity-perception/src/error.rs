//! Error types for `simbiguity-perception`.

use core::fmt;

/// Why a perception calculation or simulation configuration failed.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PerceptionError {
    /// A probability, hit rate, false-alarm rate or quantile lay outside `(0, 1)`.
    RateOutOfRange {
        /// Name of the offending rate or probability.
        name: &'static str,
        /// Value supplied by the caller.
        value: f64,
    },
    /// A parameter expected to be strictly positive and finite was zero, negative, or non-finite.
    NonPositiveValue {
        /// Name of the offending parameter.
        name: &'static str,
        /// Value supplied by the caller.
        value: f64,
    },
    /// A parameter expected to be non-negative and finite was negative or non-finite.
    NegativeValue {
        /// Name of the offending parameter.
        name: &'static str,
        /// Value supplied by the caller.
        value: f64,
    },
    /// A non-finite number (`NaN` or `±∞`) appeared in an input.
    NonFiniteInput {
        /// Name of the offending parameter.
        name: &'static str,
    },
    /// A visual-field eccentricity lay outside the modelled monocular/binocular field `[0, max_deg]`.
    EccentricityOutOfRange {
        /// Supplied eccentricity in degrees.
        value_deg: f64,
        /// Upper bound of the modelled field in degrees.
        max_deg: f64,
    },
    /// A cortical coordinate lay outside the modelled V1 sheet.
    CorticalPointOutOfRange {
        /// Posterior-to-anterior cortical coordinate in millimetres.
        u_mm: f64,
        /// Dorsal-ventral cortical coordinate in millimetres.
        v_mm: f64,
    },
    /// A choice-reaction task was given zero choices or an invalid probability vector.
    InvalidChoiceCount(usize),
    /// A Levitt up-down staircase rule had zero consecutive steps in either direction.
    InvalidStaircaseRule {
        /// Required consecutive correct responses to step down.
        down: u32,
        /// Required consecutive incorrect responses to step up.
        up: u32,
    },
    /// A stimulus range had `min >= max` or non-finite bounds.
    InvalidRange {
        /// Lower bound supplied.
        lo: f64,
        /// Upper bound supplied.
        hi: f64,
    },
    /// An empty slice of trials or visual-field points was passed where at least one is required.
    EmptySample,
}

impl fmt::Display for PerceptionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::RateOutOfRange { name, value } => {
                write!(f, "rate `{name}` must lie strictly in (0, 1), got {value}")
            }
            Self::NonPositiveValue { name, value } => {
                write!(
                    f,
                    "parameter `{name}` must be positive and finite, got {value}"
                )
            }
            Self::NegativeValue { name, value } => {
                write!(
                    f,
                    "parameter `{name}` must be non-negative and finite, got {value}"
                )
            }
            Self::NonFiniteInput { name } => {
                write!(f, "parameter `{name}` must be finite")
            }
            Self::EccentricityOutOfRange { value_deg, max_deg } => {
                write!(
                    f,
                    "visual eccentricity {value_deg} deg is outside [0, {max_deg}] deg"
                )
            }
            Self::CorticalPointOutOfRange { u_mm, v_mm } => {
                write!(
                    f,
                    "cortical point ({u_mm} mm, {v_mm} mm) lies outside the modelled V1 sheet"
                )
            }
            Self::InvalidChoiceCount(n) => {
                write!(f, "choice count must be at least 1, got {n}")
            }
            Self::InvalidStaircaseRule { down, up } => {
                write!(
                    f,
                    "staircase rule must have positive down and up counts, got {down}-down {up}-up"
                )
            }
            Self::InvalidRange { lo, hi } => {
                write!(f, "invalid stimulus range [{lo}, {hi}]")
            }
            Self::EmptySample => write!(f, "sample must contain at least one element"),
        }
    }
}

#[cfg(feature = "std")]
impl std::error::Error for PerceptionError {}

pub(crate) fn check_finite(name: &'static str, value: f64) -> Result<f64, PerceptionError> {
    if value.is_finite() {
        Ok(value)
    } else {
        Err(PerceptionError::NonFiniteInput { name })
    }
}

pub(crate) fn check_positive(name: &'static str, value: f64) -> Result<f64, PerceptionError> {
    if value.is_finite() && value > 0.0 {
        Ok(value)
    } else {
        Err(PerceptionError::NonPositiveValue { name, value })
    }
}

pub(crate) fn check_non_negative(name: &'static str, value: f64) -> Result<f64, PerceptionError> {
    if value.is_finite() && value >= 0.0 {
        Ok(value)
    } else {
        Err(PerceptionError::NegativeValue { name, value })
    }
}

pub(crate) fn check_open_rate(name: &'static str, value: f64) -> Result<f64, PerceptionError> {
    if value.is_finite() && value > 0.0 && value < 1.0 {
        Ok(value)
    } else {
        Err(PerceptionError::RateOutOfRange { name, value })
    }
}
