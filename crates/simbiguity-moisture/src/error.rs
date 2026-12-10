//! Errors returned by [`crate::Sheet`] and its helpers.

use core::fmt;
use simbiguity_materials::MaterialError;

/// Every way a moisture sheet or helper can refuse its inputs.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum MoistureError {
    /// A number that must be finite and in range was not (grid size, cell
    /// size, thickness, sorptivity, humidity, volume, …).
    InvalidParameter(&'static str),
    /// A point in metres or grid coordinates fell outside the sheet.
    OutOfBounds,
    /// Looking up the material in `simbiguity-materials` failed.
    Material(MaterialError),
}

impl From<MaterialError> for MoistureError {
    fn from(err: MaterialError) -> Self {
        MoistureError::Material(err)
    }
}

impl fmt::Display for MoistureError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            MoistureError::InvalidParameter(what) => write!(f, "invalid parameter: {what}"),
            MoistureError::OutOfBounds => write!(f, "point lies outside the sheet"),
            MoistureError::Material(e) => write!(f, "{e}"),
        }
    }
}

#[cfg(feature = "std")]
impl std::error::Error for MoistureError {}
