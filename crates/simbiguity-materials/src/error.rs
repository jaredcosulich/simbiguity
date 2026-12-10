//! Error type and range validation helper for `simbiguity-materials`.

use core::fmt;

/// Every way a material lookup or helper can refuse its inputs.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum MaterialError {
    /// No material has this id. Ids are lowercase words joined by `-`
    /// (`"oak"`, `"cast-iron"`).
    UnknownMaterial,
    /// A number that must be finite and in range was not. The payload names
    /// it (a wetness, a volume, an index of refraction, …).
    InvalidParameter(&'static str),
    /// The material has no data for what was asked, e.g. the sound
    /// absorption of air or the look of a gas.
    NoData(&'static str),
}

impl fmt::Display for MaterialError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            MaterialError::UnknownMaterial => write!(f, "no material has that id"),
            MaterialError::InvalidParameter(what) => write!(f, "invalid parameter: {what}"),
            MaterialError::NoData(what) => write!(f, "this material has no {what} data"),
        }
    }
}

#[cfg(feature = "std")]
impl std::error::Error for MaterialError {}

/// `value` if it is finite and within `lo..=hi`, else an
/// [`MaterialError::InvalidParameter`] naming `what`.
pub(crate) fn in_range(
    value: f64,
    lo: f64,
    hi: f64,
    what: &'static str,
) -> Result<f64, MaterialError> {
    if value.is_finite() && value >= lo && value <= hi {
        Ok(value)
    } else {
        Err(MaterialError::InvalidParameter(what))
    }
}
