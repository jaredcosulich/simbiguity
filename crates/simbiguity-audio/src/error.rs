//! What can go wrong when describing a room or a sound.

use core::fmt;

/// Every way the audio engine can refuse its inputs.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum AudioError {
    /// A length, area, volume, mass or time was zero, negative, NaN or
    /// infinite where it must be a positive finite number. The payload names
    /// which one.
    InvalidParameter(&'static str),
    /// A material id is not in the shared catalog, or the catalog has no
    /// sound data for it (air does not absorb like a wall; leather has no
    /// standard table). The payload names what was missing.
    Material(&'static str),
    /// A room index (in a [`crate::Scene`]) does not name a room.
    NoSuchRoom,
    /// The room absorbs nothing at all, so a sound in it would ring forever
    /// and its reverberation time is undefined.
    NoAbsorption,
}

impl fmt::Display for AudioError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            AudioError::InvalidParameter(what) => write!(f, "invalid parameter: {what}"),
            AudioError::Material(what) => write!(f, "material problem: {what}"),
            AudioError::NoSuchRoom => write!(f, "there is no room with that index"),
            AudioError::NoAbsorption => write!(
                f,
                "the room absorbs no sound, so it would ring forever: give a surface some absorption"
            ),
        }
    }
}

#[cfg(feature = "std")]
impl std::error::Error for AudioError {}

/// `value` if it is finite and strictly positive, else
/// [`AudioError::InvalidParameter`] naming `what`.
pub(crate) fn positive(value: f64, what: &'static str) -> Result<f64, AudioError> {
    if value.is_finite() && value > 0.0 {
        Ok(value)
    } else {
        Err(AudioError::InvalidParameter(what))
    }
}

/// `value` if it is finite and within `lo..=hi`, else
/// [`AudioError::InvalidParameter`] naming `what`.
pub(crate) fn within(value: f64, lo: f64, hi: f64, what: &'static str) -> Result<f64, AudioError> {
    if value.is_finite() && value >= lo && value <= hi {
        Ok(value)
    } else {
        Err(AudioError::InvalidParameter(what))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::string::ToString;

    /// Error messages name what went wrong in plain words, so the demo can
    /// show them to a learner as they are.
    #[test]
    fn errors_explain_themselves() {
        assert_eq!(
            AudioError::InvalidParameter("room volume").to_string(),
            "invalid parameter: room volume"
        );
        assert!(AudioError::NoAbsorption
            .to_string()
            .contains("ring forever"));
        assert!(AudioError::NoSuchRoom.to_string().contains("no room"));
        assert_eq!(AudioError::Material("x").to_string(), "material problem: x");
    }

    /// `positive` accepts any finite number above zero and refuses zero,
    /// negatives, NaN and infinity.
    #[test]
    fn positive_accepts_only_finite_positive_numbers() {
        assert_eq!(positive(2.5, "x"), Ok(2.5));
        for bad in [0.0, -1.0, f64::NAN, f64::INFINITY] {
            assert_eq!(positive(bad, "x"), Err(AudioError::InvalidParameter("x")));
        }
    }

    /// `within` includes both ends of its range: α = 0 and α = 1 are both
    /// legal absorption coefficients.
    #[test]
    fn within_includes_both_ends() {
        assert_eq!(within(0.0, 0.0, 1.0, "a"), Ok(0.0));
        assert_eq!(within(1.0, 0.0, 1.0, "a"), Ok(1.0));
        assert!(within(1.0001, 0.0, 1.0, "a").is_err());
        assert!(within(f64::NAN, 0.0, 1.0, "a").is_err());
    }
}
