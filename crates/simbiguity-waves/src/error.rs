//! What can go wrong when building or running a wave simulation.

use core::fmt;

/// Every way a wave simulation can refuse to start or step.
///
/// The most important one is [`WaveError::CflViolated`]. An explicit finite
/// difference scheme can only move information one grid cell per time step.
/// If the real wave would travel further than that in one step, the scheme
/// cannot keep up and its errors grow exponentially until the numbers
/// overflow. Rather than let a learner watch the simulation explode, the
/// engine refuses the time step and says why.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum WaveError {
    /// A length, speed, count or time step was zero, negative, NaN or
    /// infinite. The payload names which one.
    InvalidParameter(&'static str),
    /// The time step breaks the Courant–Friedrichs–Lewy stability limit.
    ///
    /// `courant` is the scheme's stability number for the chosen step
    /// (for a plain wave, `c·dt/dx`) and `limit` is the largest value
    /// that stays stable (1 for a 1D line, √3/2 for the 2D tank).
    CflViolated {
        /// The stability number the requested time step gives.
        courant: f64,
        /// The largest stable stability number for this scheme.
        limit: f64,
    },
    /// Stiffness (bending) was asked of a line with a free end. The
    /// bending model here assumes both ends are held, as a piano or guitar
    /// string's are.
    StiffnessNeedsFixedEnds,
    /// A position or cell lies outside the medium.
    OutOfBounds,
}

impl fmt::Display for WaveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            WaveError::InvalidParameter(what) => write!(f, "invalid parameter: {what}"),
            WaveError::CflViolated { courant, limit } => write!(
                f,
                "time step too large: the wave would cross {courant:.3} grid cells per step, \
                 but this scheme is only stable up to {limit:.3}. Shrink the time step or \
                 use a coarser grid."
            ),
            WaveError::StiffnessNeedsFixedEnds => {
                write!(f, "stiffness needs both ends of the line to be fixed")
            }
            WaveError::OutOfBounds => write!(f, "position is outside the medium"),
        }
    }
}

/// Checks that `value` is a finite number greater than zero.
pub(crate) fn positive(value: f64, what: &'static str) -> Result<f64, WaveError> {
    if value.is_finite() && value > 0.0 {
        Ok(value)
    } else {
        Err(WaveError::InvalidParameter(what))
    }
}

/// Checks that `value` is a finite number at least zero.
pub(crate) fn non_negative(value: f64, what: &'static str) -> Result<f64, WaveError> {
    if value.is_finite() && value >= 0.0 {
        Ok(value)
    } else {
        Err(WaveError::InvalidParameter(what))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::string::ToString;

    /// The CFL message tells a learner what went wrong in plain numbers: a
    /// Courant number of 1.2 against a limit of 0.866 reads "cross 1.200 grid
    /// cells per step … only stable up to 0.866".
    #[test]
    fn cfl_message_names_both_numbers() {
        let text = WaveError::CflViolated {
            courant: 1.2,
            limit: 0.866,
        }
        .to_string();
        assert!(text.contains("1.200 grid cells per step"), "{text}");
        assert!(text.contains("stable up to 0.866"), "{text}");
    }

    /// `positive` accepts 2.5 but turns away zero, a negative number, NaN
    /// and infinity, naming the parameter it was checking.
    #[test]
    fn positive_rejects_zero_negative_and_non_finite() {
        assert_eq!(positive(2.5, "length"), Ok(2.5));
        for bad in [0.0, -1.0, f64::NAN, f64::INFINITY] {
            assert_eq!(
                positive(bad, "length"),
                Err(WaveError::InvalidParameter("length"))
            );
        }
    }

    /// `non_negative` lets zero through (no damping is a fine choice) but
    /// still refuses negatives and NaN.
    #[test]
    fn non_negative_allows_zero() {
        assert_eq!(non_negative(0.0, "damping"), Ok(0.0));
        assert!(non_negative(-0.1, "damping").is_err());
        assert!(non_negative(f64::NAN, "damping").is_err());
    }
}
