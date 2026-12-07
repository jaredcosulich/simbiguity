//! What can go wrong when setting up the weather.

use core::fmt;

/// Every way the weather engine can refuse its inputs.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum WeatherError {
    /// A number that must be finite and in range was not. The payload names
    /// it (a temperature, a cloudiness, a keyframe's rain rate, …).
    InvalidParameter(&'static str),
    /// A weather script with no keyframes: there is nothing to follow.
    EmptyScript,
    /// A weather script whose keyframes are not in time order. The payload
    /// is the index of the first keyframe that comes before the one above it.
    ScriptOutOfOrder(usize),
}

impl fmt::Display for WeatherError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            WeatherError::InvalidParameter(what) => write!(f, "invalid parameter: {what}"),
            WeatherError::EmptyScript => write!(f, "a weather script needs at least one keyframe"),
            WeatherError::ScriptOutOfOrder(i) => {
                write!(f, "keyframe {i} comes before the keyframe above it")
            }
        }
    }
}

#[cfg(feature = "std")]
impl std::error::Error for WeatherError {}

/// `value` if it is finite and within `lo..=hi`, else `err`.
pub(crate) fn in_range(
    value: f64,
    lo: f64,
    hi: f64,
    err: WeatherError,
) -> Result<f64, WeatherError> {
    if value.is_finite() && value >= lo && value <= hi {
        Ok(value)
    } else {
        Err(err)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::string::ToString;

    /// Each error reads as a sentence, so a learner whose script is out of
    /// order is told which keyframe to move.
    #[test]
    fn errors_explain_themselves() {
        assert_eq!(
            WeatherError::InvalidParameter("cloudiness").to_string(),
            "invalid parameter: cloudiness"
        );
        assert_eq!(
            WeatherError::EmptyScript.to_string(),
            "a weather script needs at least one keyframe"
        );
        assert_eq!(
            WeatherError::ScriptOutOfOrder(2).to_string(),
            "keyframe 2 comes before the keyframe above it"
        );
    }

    /// `in_range` passes finite values inside the bounds (ends included)
    /// and turns anything else, NaN included, into the given error.
    #[test]
    fn in_range_accepts_only_finite_values_inside_the_bounds() {
        let err = WeatherError::InvalidParameter("v");
        assert_eq!(in_range(1.0, 1.0, 2.0, err), Ok(1.0));
        assert_eq!(in_range(2.5, 1.0, 2.0, err), Err(err));
        assert_eq!(in_range(f64::NAN, 1.0, 2.0, err), Err(err));
    }
}
