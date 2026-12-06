//! What can go wrong when building or stepping a thermal network.

use core::fmt;

use simbiguity_materials::MaterialError;
use simbiguity_math::SolveError;

/// Every way the heat engine can refuse its inputs or fail to step.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ThermalError {
    /// A number that must be finite and in range was not. The payload names
    /// it (a heat capacity, an area, a thickness, an emissivity, …).
    InvalidParameter(&'static str),
    /// A node or link id that this network never handed out.
    UnknownId,
    /// A link that joins a node to itself carries no heat and is refused.
    SelfLink,
    /// The material catalog refused the lookup (an unknown id, or a
    /// material with no emissivity data, such as air).
    Material(MaterialError),
    /// The step's equations had no unique answer. This happens when a node
    /// with no heat capacity is not connected, through links, to anything
    /// that does have one or to a fixed temperature: nothing pins it down.
    Solve(SolveError),
}

impl fmt::Display for ThermalError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ThermalError::InvalidParameter(what) => write!(f, "invalid parameter: {what}"),
            ThermalError::UnknownId => write!(f, "no node or link has that id"),
            ThermalError::SelfLink => write!(f, "a link must join two different nodes"),
            ThermalError::Material(e) => write!(f, "material: {e}"),
            ThermalError::Solve(e) => write!(f, "could not solve the heat balance: {e}"),
        }
    }
}

#[cfg(feature = "std")]
impl std::error::Error for ThermalError {}

impl From<MaterialError> for ThermalError {
    fn from(e: MaterialError) -> Self {
        ThermalError::Material(e)
    }
}

impl From<SolveError> for ThermalError {
    fn from(e: SolveError) -> Self {
        ThermalError::Solve(e)
    }
}

/// `value` if it is finite and within `lo..=hi`, else an
/// [`ThermalError::InvalidParameter`] naming `what`.
pub(crate) fn in_range(
    value: f64,
    lo: f64,
    hi: f64,
    what: &'static str,
) -> Result<f64, ThermalError> {
    if value.is_finite() && value >= lo && value <= hi {
        Ok(value)
    } else {
        Err(ThermalError::InvalidParameter(what))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::string::ToString;

    /// A number inside its range, ends included, passes straight through
    /// unchanged, so a caller can check and use it in one expression.
    #[test]
    fn in_range_passes_values_inside_the_range() {
        assert_eq!(in_range(0.5, 0.0, 1.0, "emissivity"), Ok(0.5));
        assert_eq!(in_range(0.0, 0.0, 1.0, "emissivity"), Ok(0.0));
        assert_eq!(in_range(1.0, 0.0, 1.0, "emissivity"), Ok(1.0));
    }

    /// Out of range, NaN and infinity are all refused, and the error names
    /// the parameter so the learner knows which number to fix.
    #[test]
    fn in_range_refuses_and_names_bad_values() {
        let err = Err(ThermalError::InvalidParameter("area"));
        assert_eq!(in_range(-0.1, 0.0, 1.0, "area"), err);
        assert_eq!(in_range(f64::NAN, 0.0, 1.0, "area"), err);
        assert_eq!(in_range(f64::INFINITY, 0.0, f64::MAX, "area"), err);
    }

    /// Every error reads as a plain sentence, and errors from the material
    /// catalog and the linear solver convert into this crate's error so `?`
    /// works across the boundary.
    #[test]
    fn errors_display_and_convert() {
        assert_eq!(
            ThermalError::InvalidParameter("thickness").to_string(),
            "invalid parameter: thickness"
        );
        assert_eq!(
            ThermalError::SelfLink.to_string(),
            "a link must join two different nodes"
        );
        assert_eq!(
            ThermalError::UnknownId.to_string(),
            "no node or link has that id"
        );
        let m: ThermalError = MaterialError::NoData("emissivity").into();
        assert!(matches!(m, ThermalError::Material(_)));
        assert!(m.to_string().starts_with("material: "));
        let s: ThermalError = SolveError::Singular { pivot_row: 0 }.into();
        assert!(s
            .to_string()
            .starts_with("could not solve the heat balance: "));
    }
}
