//! What can go wrong when asking a lens, pinhole or mirror for an image.

use core::fmt;

/// Every way an optics calculation can refuse its inputs.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum OpticsError {
    /// A number that must be finite and in range was not: the payload
    /// names it (a focal length of zero, a negative hole, a NaN distance).
    InvalidParameter(&'static str),
    /// The object sits exactly at the focal point, so the rays leave
    /// parallel and the image is at infinity: there is nowhere to put it.
    ImageAtInfinity,
    /// A traced ray never reaches the surface it was aimed at.
    RayMissed,
    /// A traced ray met a surface too steeply to leave the glass: total
    /// internal reflection.
    TotalInternalReflection,
}

impl fmt::Display for OpticsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            OpticsError::InvalidParameter(what) => write!(f, "invalid parameter: {what}"),
            OpticsError::ImageAtInfinity => {
                write!(
                    f,
                    "the object is at the focal point, so the image is at infinity"
                )
            }
            OpticsError::RayMissed => write!(f, "the ray misses the surface"),
            OpticsError::TotalInternalReflection => {
                write!(f, "the ray is totally internally reflected")
            }
        }
    }
}

#[cfg(feature = "std")]
impl std::error::Error for OpticsError {}

/// `value` if it is finite and strictly positive, else
/// [`OpticsError::InvalidParameter`] naming `what`.
pub(crate) fn positive(value: f64, what: &'static str) -> Result<f64, OpticsError> {
    if value.is_finite() && value > 0.0 {
        Ok(value)
    } else {
        Err(OpticsError::InvalidParameter(what))
    }
}

/// `value` if it is finite and not zero, else
/// [`OpticsError::InvalidParameter`] naming `what`.
pub(crate) fn nonzero(value: f64, what: &'static str) -> Result<f64, OpticsError> {
    if value.is_finite() && value != 0.0 {
        Ok(value)
    } else {
        Err(OpticsError::InvalidParameter(what))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::string::ToString;

    /// Each error reads as a sentence, so a learner who puts the object at
    /// the focal point is told why there is no image rather than handed a
    /// division by zero.
    #[test]
    fn errors_explain_themselves() {
        assert_eq!(
            OpticsError::InvalidParameter("focal length").to_string(),
            "invalid parameter: focal length"
        );
        assert_eq!(
            OpticsError::ImageAtInfinity.to_string(),
            "the object is at the focal point, so the image is at infinity"
        );
        assert_eq!(
            OpticsError::RayMissed.to_string(),
            "the ray misses the surface"
        );
        assert_eq!(
            OpticsError::TotalInternalReflection.to_string(),
            "the ray is totally internally reflected"
        );
    }

    /// `positive` accepts only finite numbers above zero and `nonzero` any
    /// finite number but zero; NaN and infinity are refused by both.
    #[test]
    fn checks_refuse_nonsense_numbers() {
        assert_eq!(positive(2.0, "x"), Ok(2.0));
        assert!(positive(0.0, "x").is_err());
        assert!(positive(f64::NAN, "x").is_err());
        assert_eq!(nonzero(-2.0, "x"), Ok(-2.0));
        assert!(nonzero(0.0, "x").is_err());
        assert!(nonzero(f64::INFINITY, "x").is_err());
    }
}
