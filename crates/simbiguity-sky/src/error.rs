//! What can go wrong when asking where the sun is or what the sky looks like.

use core::fmt;

/// Every way a sky calculation can refuse its inputs.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SkyError {
    /// A calendar date or clock time that does not exist (month 13, the
    /// 31st of April, 25 o'clock) or lies outside the years the solar
    /// formulas are good for. The payload names which part.
    InvalidDate(&'static str),
    /// A latitude outside −90°..=90° or a longitude outside −180°..=180°.
    InvalidPlace(&'static str),
    /// A number that must be finite and in range was not: the payload
    /// names it (turbidity, a grid size, …).
    InvalidParameter(&'static str),
    /// A line of a star catalogue that could not be read: the payload is
    /// its line number, counting from 1.
    InvalidCatalog(usize),
}

impl fmt::Display for SkyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SkyError::InvalidDate(what) => write!(f, "invalid date or time: {what}"),
            SkyError::InvalidPlace(what) => write!(f, "invalid place: {what}"),
            SkyError::InvalidParameter(what) => write!(f, "invalid parameter: {what}"),
            SkyError::InvalidCatalog(line) => write!(f, "unreadable star catalogue line {line}"),
        }
    }
}

#[cfg(feature = "std")]
impl std::error::Error for SkyError {}

/// `value` if it is finite and within `lo..=hi`, else `err`.
pub(crate) fn in_range(value: f64, lo: f64, hi: f64, err: SkyError) -> Result<f64, SkyError> {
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

    /// Each error reads as a sentence naming what was wrong, so a learner
    /// who passes month 13 sees why it was refused.
    #[test]
    fn errors_explain_themselves() {
        assert_eq!(
            SkyError::InvalidDate("month must be 1..=12").to_string(),
            "invalid date or time: month must be 1..=12"
        );
        assert_eq!(SkyError::InvalidPlace("x").to_string(), "invalid place: x");
        assert_eq!(
            SkyError::InvalidParameter("y").to_string(),
            "invalid parameter: y"
        );
        assert_eq!(
            SkyError::InvalidCatalog(12).to_string(),
            "unreadable star catalogue line 12"
        );
    }

    /// `in_range` passes finite values inside the bounds (ends included)
    /// and turns anything else, NaN included, into the given error.
    #[test]
    fn in_range_accepts_only_finite_values_inside_the_bounds() {
        let err = SkyError::InvalidParameter("v");
        assert_eq!(in_range(1.0, 1.0, 2.0, err), Ok(1.0));
        assert_eq!(in_range(2.5, 1.0, 2.0, err), Err(err));
        assert_eq!(in_range(f64::NAN, 1.0, 2.0, err), Err(err));
    }
}
