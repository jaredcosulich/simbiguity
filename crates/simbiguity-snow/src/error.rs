//! Errors returned by [`crate::SnowCover`] and [`crate::Ice`].

use core::fmt;

/// Every way a snow or ice constructor or update can refuse its inputs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SnowError {
    /// A numeric parameter was non-finite or outside its physical bounds.
    InvalidParameter(&'static str),
    /// A coverage map was built with zero surface elements.
    EmptyElements,
    /// An element index was out of range.
    IndexOutOfBounds(usize),
    /// A mesh passed to [`crate::SnowCover::from_trimesh`] failed validation.
    InvalidMesh,
}

impl fmt::Display for SnowError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SnowError::InvalidParameter(name) => write!(f, "invalid snow parameter: {name}"),
            SnowError::EmptyElements => write!(f, "snow cover needs at least one surface element"),
            SnowError::IndexOutOfBounds(idx) => {
                write!(f, "snow element index {idx} is out of bounds")
            }
            SnowError::InvalidMesh => write!(f, "triangle mesh is invalid or empty"),
        }
    }
}

#[cfg(feature = "std")]
impl std::error::Error for SnowError {}

/// Checks that `value` is finite and lies in `lo..=hi`.
pub(crate) fn check_range(
    value: f64,
    lo: f64,
    hi: f64,
    name: &'static str,
) -> Result<f64, SnowError> {
    if value.is_finite() && value >= lo && value <= hi {
        Ok(value)
    } else {
        Err(SnowError::InvalidParameter(name))
    }
}

/// Checks that `value` is finite and strictly positive.
pub(crate) fn check_positive(value: f64, name: &'static str) -> Result<f64, SnowError> {
    if value.is_finite() && value > 0.0 {
        Ok(value)
    } else {
        Err(SnowError::InvalidParameter(name))
    }
}
