//! Error type for `simbiguity-locomotion`.

use core::fmt;

/// Every error the locomotion engine can return on invalid configuration or input.
#[derive(Debug, Clone, PartialEq)]
pub enum LocomotionError {
    /// A time step `dt` was non-positive or non-finite.
    NonPositiveStep(f64),
    /// A scalar parameter was outside its valid physical domain.
    InvalidParameter {
        /// Name of the offending parameter.
        name: &'static str,
        /// Value supplied by the caller.
        value: f64,
    },
    /// A [`crate::BodyPlan`] had non-positive mass, segment lengths, or stiffness.
    InvalidBodyPlan(&'static str),
    /// A requested gait override is incompatible with the body plan's limb count
    /// (for example requesting a quadruped gallop on a biped).
    IncompatibleGait {
        /// Human-readable reason for the mismatch.
        reason: &'static str,
    },
}

impl fmt::Display for LocomotionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LocomotionError::NonPositiveStep(dt) => {
                write!(f, "time step must be finite and positive, got {dt}")
            }
            LocomotionError::InvalidParameter { name, value } => {
                write!(f, "invalid parameter `{name}`: {value}")
            }
            LocomotionError::InvalidBodyPlan(reason) => {
                write!(f, "invalid body plan: {reason}")
            }
            LocomotionError::IncompatibleGait { reason } => {
                write!(f, "incompatible gait: {reason}")
            }
        }
    }
}

#[cfg(feature = "std")]
impl std::error::Error for LocomotionError {}
