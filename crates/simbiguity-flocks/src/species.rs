//! Species presets: real speed limits, turning rates, topological neighbour
//! counts and visual scales for starlings, sardines and midges.

use crate::error::{in_range, positive, FlockError};

/// Named animal preset for [`Species`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpeciesKind {
    /// European starling (*Sturnus vulgaris*): ~7 topological neighbours
    /// (Ballerini et al. 2008), crisp banked wheeling at 8–18 m/s.
    Starling,
    /// European sardine (*Sardina pilchardus*): tight, fast-turning school
    /// swimming at 1.2–4.5 m/s with strong flash-expansion under attack.
    Sardine,
    /// Non-biting midge (*Chironomus*): hovering, jittery swarm in a sunbeam
    /// with weak alignment and strong cohesion around a swarm marker.
    Midge,
}

/// Behavioural and kinematic parameters of a flocking species.
///
/// All lengths are in metres, speeds in m/s, angular rates in rad/s and
/// accelerations in m/s².
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Species {
    /// Which preset this configuration was derived from.
    pub kind: SpeciesKind,
    /// Minimum forward speed, m/s.
    pub min_speed: f64,
    /// Preferred cruising speed, m/s.
    pub cruise_speed: f64,
    /// Maximum forward speed (e.g. during predator evasion), m/s.
    pub max_speed: f64,
    /// Maximum angular turning rate, rad/s.
    pub max_turn_rate: f64,
    /// Maximum linear acceleration magnitude, m/s².
    pub max_accel: f64,
    /// Personal space radius inside which separation acts strongly, m.
    pub separation_radius: f64,
    /// Number of nearest topological neighbours tracked (Ballerini et al. 2008: ~7).
    pub topological_k: usize,
    /// Maximum distance at which neighbours are considered, m.
    pub perception_radius: f64,
    /// Cosine of half the field-of-view angle (`-1.0` = 360°, `-0.75` ≈ 277°).
    pub fov_cos: f64,
    /// Steering weight for separation.
    pub separation_weight: f64,
    /// Steering weight for velocity alignment.
    pub alignment_weight: f64,
    /// Steering weight for centre-of-mass cohesion.
    pub cohesion_weight: f64,
    /// Steering weight for soft bounding-volume and ground turn-back.
    pub boundary_weight: f64,
    /// Steering weight for predator evasion / flash-expansion.
    pub predator_weight: f64,
    /// Steering weight for obstacle avoidance.
    pub obstacle_weight: f64,
    /// Scale factor from lateral acceleration `atan2(a_lat, g)` to roll bank angle.
    pub bank_gain: f64,
    /// Random angular wander amplitude per second, rad/√s.
    pub wander_noise: f64,
    /// Representative body length for instanced rendering, m.
    pub body_scale: f64,
}

impl Species {
    /// Preset for European starlings (*Sturnus vulgaris*): 7 topological
    /// neighbours, 8–18 m/s flight speed, dramatic banked murmurations.
    pub const fn starling() -> Species {
        Species {
            kind: SpeciesKind::Starling,
            min_speed: 8.0,
            cruise_speed: 12.5,
            max_speed: 18.0,
            max_turn_rate: 3.4,
            max_accel: 28.0,
            separation_radius: 1.4,
            topological_k: 7,
            perception_radius: 26.0,
            fov_cos: -0.75,
            separation_weight: 3.2,
            alignment_weight: 1.75,
            cohesion_weight: 1.15,
            boundary_weight: 2.6,
            predator_weight: 8.5,
            obstacle_weight: 6.0,
            bank_gain: 1.1,
            wander_noise: 0.14,
            body_scale: 0.34,
        }
    }

    /// Preset for European sardines (*Sardina pilchardus*): 6 topological
    /// neighbours, 1.2–4.5 m/s swimming speed, sharp predator split-and-rejoin.
    pub const fn sardine() -> Species {
        Species {
            kind: SpeciesKind::Sardine,
            min_speed: 1.2,
            cruise_speed: 2.4,
            max_speed: 4.5,
            max_turn_rate: 5.2,
            max_accel: 14.0,
            separation_radius: 0.45,
            topological_k: 6,
            perception_radius: 10.0,
            fov_cos: -0.82,
            separation_weight: 3.6,
            alignment_weight: 2.2,
            cohesion_weight: 1.45,
            boundary_weight: 2.8,
            predator_weight: 10.5,
            obstacle_weight: 5.5,
            bank_gain: 0.35,
            wander_noise: 0.08,
            body_scale: 0.24,
        }
    }

    /// Preset for swarming midges (*Chironomus*): 5 topological neighbours,
    /// 0.3–1.8 m/s jittery hovering swarm with strong cohesion and high noise.
    pub const fn midge() -> Species {
        Species {
            kind: SpeciesKind::Midge,
            min_speed: 0.3,
            cruise_speed: 0.85,
            max_speed: 1.8,
            max_turn_rate: 7.5,
            max_accel: 6.5,
            separation_radius: 0.22,
            topological_k: 5,
            perception_radius: 4.0,
            fov_cos: -0.9,
            separation_weight: 2.6,
            alignment_weight: 0.55,
            cohesion_weight: 2.2,
            boundary_weight: 3.2,
            predator_weight: 5.5,
            obstacle_weight: 4.0,
            bank_gain: 0.2,
            wander_noise: 0.65,
            body_scale: 0.10,
        }
    }

    /// Returns the preset matching `kind`.
    pub const fn from_kind(kind: SpeciesKind) -> Species {
        match kind {
            SpeciesKind::Starling => Species::starling(),
            SpeciesKind::Sardine => Species::sardine(),
            SpeciesKind::Midge => Species::midge(),
        }
    }

    /// Validates that all parameters are finite and physically consistent.
    #[inline(never)]
    pub fn validate(self) -> Result<Species, FlockError> {
        for &(val, name) in &[
            (self.min_speed, "min_speed"),
            (self.cruise_speed, "cruise_speed"),
            (self.max_speed, "max_speed"),
            (self.max_turn_rate, "max_turn_rate"),
            (self.max_accel, "max_accel"),
            (self.separation_radius, "separation_radius"),
            (self.perception_radius, "perception_radius"),
            (self.body_scale, "body_scale"),
        ] {
            positive(val, name)?;
        }
        if self.min_speed > self.cruise_speed || self.cruise_speed > self.max_speed {
            return Err(FlockError::InvalidParameter("speed ordering"));
        }
        if self.topological_k == 0 {
            return Err(FlockError::InvalidParameter("topological_k"));
        }
        for &(val, lo, hi, name) in &[
            (self.fov_cos, -1.0, 1.0, "fov_cos"),
            (self.separation_weight, 0.0, 1e6, "separation_weight"),
            (self.alignment_weight, 0.0, 1e6, "alignment_weight"),
            (self.cohesion_weight, 0.0, 1e6, "cohesion_weight"),
            (self.boundary_weight, 0.0, 1e6, "boundary_weight"),
            (self.predator_weight, 0.0, 1e6, "predator_weight"),
            (self.obstacle_weight, 0.0, 1e6, "obstacle_weight"),
            (self.bank_gain, 0.0, 10.0, "bank_gain"),
            (self.wander_noise, 0.0, 20.0, "wander_noise"),
        ] {
            in_range(val, lo, hi, name)?;
        }
        Ok(self)
    }
}
