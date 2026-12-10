//! Error types for `simbiguity-signals`.

use core::fmt;

/// Every reason a signal-processing operation refused its inputs.
///
/// Fallible functions in this crate return `Result<_, SignalError>` instead
/// of panicking on bad rates, out-of-range cutoffs, empty slices, or
/// non-finite values.
#[derive(Debug, Clone, PartialEq)]
pub enum SignalError {
    /// An input signal slice contained zero samples.
    EmptySignal,
    /// A sampling rate was non-positive or non-finite.
    InvalidSampleRate(f64),
    /// A filter cutoff or centre frequency was not strictly inside `(0, nyquist)`.
    InvalidCutoff {
        /// Requested frequency in hertz.
        freq_hz: f64,
        /// Nyquist limit (`rate_hz / 2`) in hertz.
        nyquist_hz: f64,
    },
    /// A band specification did not satisfy `0 < low_hz < high_hz < nyquist_hz`
    /// (or `0 <= low_hz <= high_hz` for PSD band integration).
    InvalidBand {
        /// Lower band edge in hertz.
        low_hz: f64,
        /// Upper band edge in hertz.
        high_hz: f64,
        /// Upper bound (Nyquist limit) in hertz, if applicable.
        nyquist_hz: f64,
    },
    /// A filter quality factor `Q` was non-positive or non-finite.
    InvalidQ(f64),
    /// A filter order was zero or not an even positive integer where required.
    InvalidOrder(usize),
    /// An FFT/Welch segment or window size was invalid for the given signal.
    InvalidWindowSize(usize),
    /// Two inputs expected to have the same length did not match.
    LengthMismatch {
        /// Expected length.
        expected: usize,
        /// Actual length supplied.
        got: usize,
    },
    /// An epoch extraction or baseline window was invalid or produced no epochs.
    InvalidEpoch {
        /// Human-readable reason.
        reason: &'static str,
    },
    /// A numeric parameter or sample was non-finite or out of range.
    InvalidParameter(&'static str),
}

impl fmt::Display for SignalError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SignalError::EmptySignal => write!(f, "signal must contain at least one sample"),
            SignalError::InvalidSampleRate(r) => {
                write!(f, "sampling rate must be positive and finite, got {r} Hz")
            }
            SignalError::InvalidCutoff {
                freq_hz,
                nyquist_hz,
            } => write!(
                f,
                "frequency {freq_hz} Hz must lie strictly between 0 and Nyquist ({nyquist_hz} Hz)"
            ),
            SignalError::InvalidBand {
                low_hz,
                high_hz,
                nyquist_hz,
            } => write!(
                f,
                "invalid frequency band [{low_hz}, {high_hz}] Hz for Nyquist {nyquist_hz} Hz"
            ),
            SignalError::InvalidQ(q) => {
                write!(f, "quality factor Q must be positive and finite, got {q}")
            }
            SignalError::InvalidOrder(order) => {
                write!(
                    f,
                    "filter order must be a positive even integer, got {order}"
                )
            }
            SignalError::InvalidWindowSize(n) => {
                write!(f, "invalid window or segment length: {n}")
            }
            SignalError::LengthMismatch { expected, got } => {
                write!(f, "length mismatch: expected {expected}, got {got}")
            }
            SignalError::InvalidEpoch { reason } => write!(f, "invalid epoch: {reason}"),
            SignalError::InvalidParameter(msg) => write!(f, "invalid parameter: {msg}"),
        }
    }
}

#[cfg(feature = "std")]
impl std::error::Error for SignalError {}

/// Validates a sampling rate and returns its Nyquist frequency (`rate_hz / 2`).
pub(crate) fn validate_rate(rate_hz: f64) -> Result<f64, SignalError> {
    if !rate_hz.is_finite() || rate_hz <= 0.0 {
        return Err(SignalError::InvalidSampleRate(rate_hz));
    }
    Ok(rate_hz * 0.5)
}

/// Validates that a signal slice is non-empty and contains only finite numbers.
pub(crate) fn validate_samples(samples: &[f64]) -> Result<(), SignalError> {
    if samples.is_empty() {
        return Err(SignalError::EmptySignal);
    }
    if samples.iter().any(|x| !x.is_finite()) {
        return Err(SignalError::InvalidParameter(
            "signal contains non-finite values",
        ));
    }
    Ok(())
}
