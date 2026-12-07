//! What can go wrong when describing or stepping reactions.

use core::fmt;

/// Every way the chemistry engine can refuse its inputs.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ChemistryError {
    /// A number that must be finite and in range was not. The payload names
    /// it (a half-life, a temperature, an illuminance, …).
    InvalidParameter(&'static str),
    /// A reaction id that this set of reactions never handed out.
    UnknownReaction,
}

impl fmt::Display for ChemistryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ChemistryError::InvalidParameter(what) => write!(f, "invalid parameter: {what}"),
            ChemistryError::UnknownReaction => write!(f, "no reaction has that id"),
        }
    }
}

#[cfg(feature = "std")]
impl std::error::Error for ChemistryError {}

/// `value` if it is finite and within `lo..=hi`, else an
/// [`ChemistryError::InvalidParameter`] naming `what`.
pub(crate) fn in_range(
    value: f64,
    lo: f64,
    hi: f64,
    what: &'static str,
) -> Result<f64, ChemistryError> {
    if value.is_finite() && value >= lo && value <= hi {
        Ok(value)
    } else {
        Err(ChemistryError::InvalidParameter(what))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::string::ToString;

    /// A value is accepted on both ends of its range and refused outside it
    /// or when it is not a number at all, with the parameter named.
    #[test]
    fn in_range_accepts_the_ends_and_refuses_the_rest() {
        assert_eq!(in_range(0.0, 0.0, 1.0, "p"), Ok(0.0));
        assert_eq!(in_range(1.0, 0.0, 1.0, "p"), Ok(1.0));
        assert_eq!(
            in_range(1.1, 0.0, 1.0, "p"),
            Err(ChemistryError::InvalidParameter("p"))
        );
        assert!(in_range(f64::NAN, 0.0, 1.0, "p").is_err());
        assert!(in_range(f64::INFINITY, 0.0, f64::MAX, "p").is_err());
    }

    /// The error reads as a sentence a learner can act on.
    #[test]
    fn errors_explain_themselves() {
        assert_eq!(
            ChemistryError::InvalidParameter("temperature").to_string(),
            "invalid parameter: temperature"
        );
        assert_eq!(
            ChemistryError::UnknownReaction.to_string(),
            "no reaction has that id"
        );
    }
}
