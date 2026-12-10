//! What can go wrong when asking for a colour.

use core::fmt;

/// Every way a colour calculation can refuse its inputs.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ColourError {
    /// A number that must be finite and in range was not: the payload
    /// names it (a temperature of zero kelvin, a negative weight, a NaN).
    InvalidParameter(&'static str),
    /// No pigment has this id. Ids are stable lower-case strings such as
    /// `"vermilion"` or `"lead_white"`; [`crate::pigments::PIGMENTS`] lists them.
    UnknownPigment,
    /// No metal has this id. Ids are stable lower-case strings such as
    /// `"gold"` or `"copper"`; [`crate::metals::METALS`] lists them.
    UnknownMetal,
    /// A light gives off no visible light at all, so there is no white to
    /// measure colours against.
    NoLight,
    /// Mixing could not reach the requested colour with the pigments
    /// given: the payload is the closest ΔE₀₀ it found.
    NoMatch(f64),
}

impl fmt::Display for ColourError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ColourError::InvalidParameter(what) => write!(f, "invalid parameter: {what}"),
            ColourError::UnknownPigment => write!(f, "no pigment has that id"),
            ColourError::UnknownMetal => write!(f, "no metal has that id"),
            ColourError::NoLight => write!(f, "the light gives off no visible light"),
            ColourError::NoMatch(de) => {
                write!(f, "no mix of those pigments gets closer than ΔE00 {de:.2}")
            }
        }
    }
}

#[cfg(feature = "std")]
impl std::error::Error for ColourError {}

/// `value` if it is finite and strictly positive, else
/// [`ColourError::InvalidParameter`] naming `what`.
pub(crate) fn positive(value: f64, what: &'static str) -> Result<f64, ColourError> {
    if value.is_finite() && value > 0.0 {
        Ok(value)
    } else {
        Err(ColourError::InvalidParameter(what))
    }
}

/// `value` if it is finite and in `0..=1`, else
/// [`ColourError::InvalidParameter`] naming `what`.
pub(crate) fn fraction(value: f64, what: &'static str) -> Result<f64, ColourError> {
    if value.is_finite() && (0.0..=1.0).contains(&value) {
        Ok(value)
    } else {
        Err(ColourError::InvalidParameter(what))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::string::ToString;

    /// Each error reads as a sentence, so a learner who asks for the
    /// colour of a body at 0 K is told what was wrong, not handed a NaN.
    #[test]
    fn errors_explain_themselves() {
        assert_eq!(
            ColourError::InvalidParameter("temperature").to_string(),
            "invalid parameter: temperature"
        );
        assert_eq!(
            ColourError::UnknownPigment.to_string(),
            "no pigment has that id"
        );
        assert_eq!(
            ColourError::NoLight.to_string(),
            "the light gives off no visible light"
        );
        assert_eq!(
            ColourError::NoMatch(3.456).to_string(),
            "no mix of those pigments gets closer than ΔE00 3.46"
        );
    }

    /// `positive` accepts only finite numbers above zero and `fraction`
    /// only finite numbers from 0 to 1; NaN is refused by both.
    #[test]
    fn checks_refuse_nonsense_numbers() {
        assert_eq!(positive(2.0, "x"), Ok(2.0));
        assert!(positive(0.0, "x").is_err());
        assert!(positive(f64::NAN, "x").is_err());
        assert_eq!(fraction(0.0, "x"), Ok(0.0));
        assert_eq!(fraction(1.0, "x"), Ok(1.0));
        assert!(fraction(1.5, "x").is_err());
        assert!(fraction(f64::NAN, "x").is_err());
    }
}
