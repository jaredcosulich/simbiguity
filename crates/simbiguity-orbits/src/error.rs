//! Error type for `simbiguity-orbits` solvers, systems, and transfers.

use core::fmt;

/// Error returned when an orbital parameter, solver, or n-body operation
/// receives invalid input or fails to converge.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum OrbitsError {
    /// A scalar parameter was non-finite or outside its valid physical domain.
    InvalidParameter {
        /// Parameter name.
        name: &'static str,
        /// Rejected value.
        value: f64,
    },
    /// An iterative solver reached its iteration limit without meeting tolerance.
    NoConvergence {
        /// Name of the solver (`"solve_kepler"`, `"propagate_universal"`, `"lagrange_points"`).
        solver: &'static str,
        /// Number of iterations performed.
        iterations: u32,
        /// Final residual magnitude.
        residual: f64,
    },
    /// A body index was out of range for the system.
    InvalidBodyIndex {
        /// Requested body index.
        index: usize,
        /// Number of massive bodies in the system.
        count: usize,
    },
    /// Eccentricity was outside the valid range for the requested operation.
    InvalidEccentricity(f64),
    /// Semi-major axis was non-positive or non-finite.
    InvalidSemiMajorAxis(f64),
    /// Restricted three-body mass ratio `mu` was outside `(0, 0.5]`.
    InvalidMassRatio(f64),
    /// An orbital state was degenerate (e.g. zero radius or zero angular momentum).
    DegenerateOrbit,
    /// An operation required at least one massive body or sample, but none was present.
    EmptySystem,
}

impl fmt::Display for OrbitsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::InvalidParameter { name, value } => {
                write!(f, "invalid orbits parameter `{name}`: {value}")
            }
            Self::NoConvergence {
                solver,
                iterations,
                residual,
            } => write!(
                f,
                "{solver} failed to converge after {iterations} iterations (residual {residual:.3e})"
            ),
            Self::InvalidBodyIndex { index, count } => {
                write!(f, "body index {index} out of range for system of {count} bodies")
            }
            Self::InvalidEccentricity(e) => write!(f, "invalid orbital eccentricity: {e}"),
            Self::InvalidSemiMajorAxis(a) => write!(f, "invalid semi-major axis: {a}"),
            Self::InvalidMassRatio(mu) => write!(f, "invalid three-body mass ratio: {mu}"),
            Self::DegenerateOrbit => write!(f, "degenerate orbital state (zero radius or angular momentum)"),
            Self::EmptySystem => write!(f, "operation requires at least one body or sample"),
        }
    }
}

#[cfg(feature = "std")]
impl std::error::Error for OrbitsError {}
