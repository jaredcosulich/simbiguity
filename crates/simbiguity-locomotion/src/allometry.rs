//! Allometric scaling laws and built-in animal body plans.
//!
//! Legged animals from mice to horses share the same dimensionless mechanics
//! (Alexander 1989; Farley, Glasheen & McMahon 1993):
//!
//! - Effective leg spring stiffness scales with body mass as
//!   $k_{\text{leg}} \approx 715\,M^{0.67}\ \text{N/m}$ (Farley et al. 1993).
//! - Gait transitions occur at nearly the same Froude number
//!   $\mathrm{Fr} = v^2 / (g L)$ across body sizes (Alexander 1989):
//!   walk → run/trot near $\mathrm{Fr} \approx 0.5$, and trot → gallop near
//!   $\mathrm{Fr} \approx 2.0\text{–}3.0$.

use simbiguity_math::float::{powf, sqrt};

use crate::error::LocomotionError;
use crate::ik::KneeBend;

/// Standard gravitational acceleration in $\text{m/s}^2$.
pub const GRAVITY: f64 = 9.80665;

/// Whether an animal walks on two legs or four.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LimbArrangement {
    /// Two legs: left and right.
    Biped,
    /// Four legs: front-left, front-right, hind-left, hind-right.
    Quadruped,
}

impl LimbArrangement {
    /// Number of legs (`2` for bipeds, `4` for quadrupeds).
    pub const fn leg_count(self) -> usize {
        match self {
            LimbArrangement::Biped => 2,
            LimbArrangement::Quadruped => 4,
        }
    }
}

/// Built-in species presets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Species {
    /// Adult human biped ($M = 70\ \text{kg}$, $L = 0.90\ \text{m}$).
    Human,
    /// Medium-sized domestic dog ($M = 22\ \text{kg}$, $L = 0.45\ \text{m}$).
    Dog,
    /// Adult riding horse ($M = 500\ \text{kg}$, $L = 1.35\ \text{m}$).
    Horse,
    /// Adult domestic cat ($M = 4.5\ \text{kg}$, $L = 0.25\ \text{m}$).
    Cat,
}

/// Physical dimensions and spring-mass properties of a legged animal.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BodyPlan {
    /// Species tag (or closest reference archetype).
    pub species: Species,
    /// Biped or quadruped limb layout.
    pub arrangement: LimbArrangement,
    /// Total body mass in kg.
    pub mass_kg: f64,
    /// Effective leg length (hip/shoulder to ground at standing) in metres.
    pub leg_length_m: f64,
    /// Upper leg segment length (thigh / humerus) in metres.
    pub upper_leg_m: f64,
    /// Lower leg segment length (shin / cannon) in metres.
    pub lower_leg_m: f64,
    /// Fore-to-hind torso length (shoulder to hip) in metres (`0.0` for bipeds).
    pub torso_length_m: f64,
    /// Half-width between left and right hips in metres.
    pub hip_half_width_m: f64,
    /// Effective SLIP leg spring stiffness in N/m (per supporting virtual leg).
    pub leg_stiffness_n_per_m: f64,
    /// Gravity acceleration used by this body plan in $\text{m/s}^2$.
    pub gravity: f64,
    /// Maximum sustainable speed in m/s.
    pub max_speed_m_s: f64,
    /// Primary knee/stifle bend convention for two-link IK.
    pub knee_bend: KneeBend,
    /// Whether quadrupeds of this plan prefer pacing over trotting at intermediate speeds.
    pub prefers_pace: bool,
}

/// Farley, Glasheen & McMahon (1993) mammalian leg-spring stiffness scaling:
/// $k_{\text{leg}} = 715\,M^{0.67}\ \text{N/m}$.
pub fn allometric_leg_stiffness(mass_kg: f64) -> f64 {
    if !mass_kg.is_finite() || mass_kg <= 0.0 {
        return 0.0;
    }
    715.0 * powf(mass_kg, 0.67)
}

/// Natural inverted-pendulum angular frequency $\omega_0 = \sqrt{g / L}$ in rad/s.
pub fn natural_pendulum_omega(leg_length_m: f64, gravity: f64) -> f64 {
    if !leg_length_m.is_finite() || leg_length_m <= 0.0 || !gravity.is_finite() || gravity <= 0.0 {
        return 0.0;
    }
    sqrt(gravity / leg_length_m)
}

impl BodyPlan {
    /// Adult human biped preset ($M = 70\ \text{kg}$, $L = 0.90\ \text{m}$).
    ///
    /// Inverted-pendulum maximum walk speed $\sqrt{g L} \approx 2.971\ \text{m/s}$;
    /// empirical walk → run transition at $\mathrm{Fr} \approx 0.5$ ($\approx 2.10\ \text{m/s}$).
    pub fn human() -> Self {
        let mass_kg = 70.0;
        Self {
            species: Species::Human,
            arrangement: LimbArrangement::Biped,
            mass_kg,
            leg_length_m: 0.90,
            upper_leg_m: 0.46,
            lower_leg_m: 0.44,
            torso_length_m: 0.0,
            hip_half_width_m: 0.11,
            leg_stiffness_n_per_m: allometric_leg_stiffness(mass_kg),
            gravity: GRAVITY,
            max_speed_m_s: 8.5,
            knee_bend: KneeBend::Forward,
            prefers_pace: false,
        }
    }

    /// Medium domestic dog quadruped preset ($M = 22\ \text{kg}$, $L = 0.45\ \text{m}$).
    pub fn dog() -> Self {
        let mass_kg = 22.0;
        Self {
            species: Species::Dog,
            arrangement: LimbArrangement::Quadruped,
            mass_kg,
            leg_length_m: 0.45,
            upper_leg_m: 0.22,
            lower_leg_m: 0.23,
            torso_length_m: 0.62,
            hip_half_width_m: 0.10,
            leg_stiffness_n_per_m: allometric_leg_stiffness(mass_kg),
            gravity: GRAVITY,
            max_speed_m_s: 12.0,
            knee_bend: KneeBend::Backward,
            prefers_pace: false,
        }
    }

    /// Adult horse quadruped preset ($M = 500\ \text{kg}$, $L = 1.35\ \text{m}$).
    pub fn horse() -> Self {
        let mass_kg = 500.0;
        Self {
            species: Species::Horse,
            arrangement: LimbArrangement::Quadruped,
            mass_kg,
            leg_length_m: 1.35,
            upper_leg_m: 0.66,
            lower_leg_m: 0.69,
            torso_length_m: 1.55,
            hip_half_width_m: 0.22,
            leg_stiffness_n_per_m: allometric_leg_stiffness(mass_kg),
            gravity: GRAVITY,
            max_speed_m_s: 15.0,
            knee_bend: KneeBend::Backward,
            prefers_pace: false,
        }
    }

    /// Domestic cat quadruped preset ($M = 4.5\ \text{kg}$, $L = 0.25\ \text{m}$).
    pub fn cat() -> Self {
        let mass_kg = 4.5;
        Self {
            species: Species::Cat,
            arrangement: LimbArrangement::Quadruped,
            mass_kg,
            leg_length_m: 0.25,
            upper_leg_m: 0.12,
            lower_leg_m: 0.13,
            torso_length_m: 0.36,
            hip_half_width_m: 0.055,
            leg_stiffness_n_per_m: allometric_leg_stiffness(mass_kg),
            gravity: GRAVITY,
            max_speed_m_s: 10.0,
            knee_bend: KneeBend::Backward,
            prefers_pace: false,
        }
    }

    /// Returns the built-in preset for `species`.
    pub fn from_species(species: Species) -> Self {
        match species {
            Species::Human => Self::human(),
            Species::Dog => Self::dog(),
            Species::Horse => Self::horse(),
            Species::Cat => Self::cat(),
        }
    }

    /// Validates that all physical quantities are finite and strictly positive.
    pub fn validate(&self) -> Result<(), LocomotionError> {
        if !self.mass_kg.is_finite() || self.mass_kg <= 0.0 {
            return Err(LocomotionError::InvalidBodyPlan("mass_kg must be positive"));
        }
        if !self.leg_length_m.is_finite() || self.leg_length_m <= 0.0 {
            return Err(LocomotionError::InvalidBodyPlan(
                "leg_length_m must be positive",
            ));
        }
        if !self.upper_leg_m.is_finite() || self.upper_leg_m <= 0.0 {
            return Err(LocomotionError::InvalidBodyPlan(
                "upper_leg_m must be positive",
            ));
        }
        if !self.lower_leg_m.is_finite() || self.lower_leg_m <= 0.0 {
            return Err(LocomotionError::InvalidBodyPlan(
                "lower_leg_m must be positive",
            ));
        }
        if !self.torso_length_m.is_finite() || self.torso_length_m < 0.0 {
            return Err(LocomotionError::InvalidBodyPlan(
                "torso_length_m must be non-negative",
            ));
        }
        if !self.hip_half_width_m.is_finite() || self.hip_half_width_m < 0.0 {
            return Err(LocomotionError::InvalidBodyPlan(
                "hip_half_width_m must be non-negative",
            ));
        }
        if !self.leg_stiffness_n_per_m.is_finite() || self.leg_stiffness_n_per_m <= 0.0 {
            return Err(LocomotionError::InvalidBodyPlan(
                "leg_stiffness_n_per_m must be positive",
            ));
        }
        if !self.gravity.is_finite() || self.gravity <= 0.0 {
            return Err(LocomotionError::InvalidBodyPlan("gravity must be positive"));
        }
        if !self.max_speed_m_s.is_finite() || self.max_speed_m_s <= 0.0 {
            return Err(LocomotionError::InvalidBodyPlan(
                "max_speed_m_s must be positive",
            ));
        }
        Ok(())
    }

    /// Number of legs (`2` or `4`).
    pub const fn leg_count(&self) -> usize {
        self.arrangement.leg_count()
    }
}
