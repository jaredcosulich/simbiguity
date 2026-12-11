//! Errors returned when building or stepping neuron models with invalid
//! physical parameters or unstable time steps.

use core::fmt;

/// Error returned by fallible constructors and solvers in `simbiguity-neurons`.
#[derive(Debug, Clone, PartialEq)]
pub enum NeuronError {
    /// A physical parameter that must be strictly positive (capacitance,
    /// diameter, length, resistance, time constant, or temperature factor)
    /// was zero, negative, or non-finite.
    NonPositiveParameter {
        /// Name of the offending parameter.
        name: &'static str,
        /// The rejected value.
        value: f64,
    },
    /// A parameter that must be non-negative (conductance, refractory period,
    /// delay, or noise amplitude) was negative or non-finite.
    NegativeParameter {
        /// Name of the offending parameter.
        name: &'static str,
        /// The rejected value.
        value: f64,
    },
    /// A numeric parameter (voltage, temperature, or current) was NaN or infinite.
    NonFiniteParameter {
        /// Name of the offending parameter.
        name: &'static str,
        /// The rejected value.
        value: f64,
    },
    /// The integration step `dt_ms` was zero, negative, or non-finite.
    NonPositiveStep(f64),
    /// The integration step `dt_ms` exceeds the model's documented stability
    /// limit for the chosen parameters and temperature.
    UnstableStep {
        /// The requested time step in milliseconds.
        dt_ms: f64,
        /// The maximum recommended time step in milliseconds.
        max_dt_ms: f64,
    },
    /// Threshold voltage is not strictly above the reset or resting voltage in
    /// a leaky integrate-and-fire neuron.
    InvalidThreshold {
        /// Threshold voltage in mV.
        threshold_mv: f64,
        /// Reset voltage in mV.
        reset_mv: f64,
    },
    /// A compartmental cable or axon was constructed with zero compartments.
    EmptyCable,
    /// A compartment, neuron, or electrode index was out of range.
    IndexOutOfBounds {
        /// What kind of index was checked.
        kind: &'static str,
        /// The requested index.
        index: usize,
        /// Number of available items.
        len: usize,
    },
    /// A tridiagonal linear system had mismatched vector lengths or a zero pivot.
    SingularSystem,
    /// Conduction velocity could not be measured (e.g. electrodes coincide or
    /// the spike did not reach both electrodes within the recording window).
    MeasurementFailed(&'static str),
}

impl fmt::Display for NeuronError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NonPositiveParameter { name, value } => {
                write!(
                    f,
                    "parameter `{name}` must be finite and positive (got {value})"
                )
            }
            Self::NegativeParameter { name, value } => {
                write!(
                    f,
                    "parameter `{name}` must be finite and non-negative (got {value})"
                )
            }
            Self::NonFiniteParameter { name, value } => {
                write!(f, "parameter `{name}` must be finite (got {value})")
            }
            Self::NonPositiveStep(dt) => {
                write!(f, "time step dt_ms must be finite and positive (got {dt})")
            }
            Self::UnstableStep { dt_ms, max_dt_ms } => {
                write!(
                    f,
                    "time step {dt_ms} ms exceeds stability limit {max_dt_ms} ms"
                )
            }
            Self::InvalidThreshold {
                threshold_mv,
                reset_mv,
            } => {
                write!(
                    f,
                    "threshold ({threshold_mv} mV) must be strictly above reset ({reset_mv} mV)"
                )
            }
            Self::EmptyCable => write!(f, "cable must contain at least one compartment"),
            Self::IndexOutOfBounds { kind, index, len } => {
                write!(f, "{kind} index {index} out of bounds for length {len}")
            }
            Self::SingularSystem => write!(f, "tridiagonal cable system is singular or mismatched"),
            Self::MeasurementFailed(reason) => write!(f, "measurement failed: {reason}"),
        }
    }
}

#[cfg(feature = "std")]
impl std::error::Error for NeuronError {}

/// Helper to validate that a parameter is finite and strictly positive.
pub(crate) fn check_positive(name: &'static str, value: f64) -> Result<f64, NeuronError> {
    if !value.is_finite() || value <= 0.0 {
        Err(NeuronError::NonPositiveParameter { name, value })
    } else {
        Ok(value)
    }
}

/// Helper to validate that a parameter is finite and non-negative.
pub(crate) fn check_non_negative(name: &'static str, value: f64) -> Result<f64, NeuronError> {
    if !value.is_finite() || value < 0.0 {
        Err(NeuronError::NegativeParameter { name, value })
    } else {
        Ok(value)
    }
}

/// Helper to validate that a parameter is finite.
pub(crate) fn check_finite(name: &'static str, value: f64) -> Result<f64, NeuronError> {
    if !value.is_finite() {
        Err(NeuronError::NonFiniteParameter { name, value })
    } else {
        Ok(value)
    }
}
