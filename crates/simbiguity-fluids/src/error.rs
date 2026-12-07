//! What can go wrong when building or running a fluid simulation.

use core::fmt;

/// Every way a fluid simulation can refuse to start or step.
///
/// Stable fluids has no CFL limit: semi-Lagrangian advection looks
/// *backwards* along the flow, so a large time step blurs the smoke instead
/// of blowing it up. What can still fail is the pressure solve, an
/// iterative method that might not reach its tolerance in the iterations it
/// is allowed; that is reported rather than hidden.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum FluidError {
    /// A size, spacing, rate or time step was zero, negative, NaN or
    /// infinite. The payload names which one.
    InvalidParameter(&'static str),
    /// Periodic boundaries must come in pairs: an axis that wraps around
    /// must wrap on both sides. The payload names the axis.
    UnpairedPeriodic(&'static str),
    /// A position or cell lies outside the grid.
    OutOfBounds,
    /// An iterative solve stopped at its iteration limit before its
    /// residual fell below the tolerance.
    NotConverged {
        /// Iterations used.
        iterations: u32,
        /// The largest remaining residual when it stopped.
        residual: f64,
    },
}

impl fmt::Display for FluidError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            FluidError::InvalidParameter(what) => write!(f, "invalid parameter: {what}"),
            FluidError::UnpairedPeriodic(axis) => write!(
                f,
                "the {axis} axis is periodic on one side only; a wrapping axis must wrap on both"
            ),
            FluidError::OutOfBounds => write!(f, "position is outside the grid"),
            FluidError::NotConverged {
                iterations,
                residual,
            } => write!(
                f,
                "the solver stopped after {iterations} iterations with a residual of \
                 {residual:.3e}; raise the iteration limit or loosen the tolerance"
            ),
        }
    }
}

/// Checks that `value` is a finite number greater than zero.
pub(crate) fn positive(value: f64, what: &'static str) -> Result<f64, FluidError> {
    if value.is_finite() && value > 0.0 {
        Ok(value)
    } else {
        Err(FluidError::InvalidParameter(what))
    }
}

/// Checks that `value` is a finite number at least zero.
pub(crate) fn non_negative(value: f64, what: &'static str) -> Result<f64, FluidError> {
    if value.is_finite() && value >= 0.0 {
        Ok(value)
    } else {
        Err(FluidError::InvalidParameter(what))
    }
}

/// Checks that `value` is a finite number (any sign).
pub(crate) fn finite(value: f64, what: &'static str) -> Result<f64, FluidError> {
    if value.is_finite() {
        Ok(value)
    } else {
        Err(FluidError::InvalidParameter(what))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::string::ToString;

    /// Error messages name what went wrong and how to fix it, because a
    /// learner sees them on the page.
    #[test]
    fn messages_name_the_problem() {
        assert_eq!(
            FluidError::InvalidParameter("time step").to_string(),
            "invalid parameter: time step"
        );
        let msg = FluidError::NotConverged {
            iterations: 7,
            residual: 0.5,
        }
        .to_string();
        assert!(msg.contains("7 iterations") && msg.contains("raise the iteration limit"));
    }

    /// Zero is positive's boundary: refused by `positive`, accepted by
    /// `non_negative`; NaN is refused by all three checks.
    #[test]
    fn the_checks_draw_the_line_at_zero_and_nan() {
        assert!(positive(0.0, "x").is_err());
        assert_eq!(non_negative(0.0, "x"), Ok(0.0));
        assert_eq!(finite(-3.0, "x"), Ok(-3.0));
        for check in [positive, non_negative, finite] {
            assert_eq!(check(f64::NAN, "x"), Err(FluidError::InvalidParameter("x")));
        }
    }
}
