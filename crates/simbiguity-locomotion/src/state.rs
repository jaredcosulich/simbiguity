//! Observable state, input, and limb-contact types for [`crate::Animal`].

use simbiguity_math::{Quat, Vec3};

use crate::allometry::LimbArrangement;
use crate::cpg::Gait;

/// Identifies a specific limb on a biped or quadruped.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LegId {
    /// Left leg of a biped.
    Left,
    /// Right leg of a biped.
    Right,
    /// Front-left foreleg of a quadruped.
    FrontLeft,
    /// Front-right foreleg of a quadruped.
    FrontRight,
    /// Hind-left leg of a quadruped.
    HindLeft,
    /// Hind-right leg of a quadruped.
    HindRight,
}

impl LegId {
    /// Returns the canonical leg labels for `arrangement` (first `leg_count` entries valid).
    pub const fn for_arrangement(arrangement: LimbArrangement) -> [LegId; 4] {
        match arrangement {
            LimbArrangement::Biped => {
                [LegId::Left, LegId::Right, LegId::HindLeft, LegId::HindRight]
            }
            LimbArrangement::Quadruped => [
                LegId::FrontLeft,
                LegId::FrontRight,
                LegId::HindLeft,
                LegId::HindRight,
            ],
        }
    }
}

/// Ground-contact state of one foot at the current simulation instant.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FootContact {
    /// Which limb this contact describes.
    pub leg: LegId,
    /// `true` while the foot is planted on the ground (stance phase).
    pub in_contact: bool,
    /// Current CPG cycle phase in `[0, 1)`.
    pub phase: f64,
    /// World-space foot position in metres (`y` up).
    pub position: Vec3,
    /// Ground elevation sampled directly beneath this foot in metres.
    pub ground_height: f64,
    /// Elastic leg spring compression in metres (`0` during swing or walking).
    pub spring_compression: f64,
}

/// Articulated two-link joint state of one leg, ready for character skinning.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LegAngles {
    /// Which limb these angles belong to.
    pub leg: LegId,
    /// Upper-leg (hip/shoulder) angle from straight-down vertical in radians (positive forward).
    pub hip_rad: f64,
    /// Knee/hock flexion angle in radians (`0` = straight, positive = bent).
    pub knee_rad: f64,
    /// World-space hip/shoulder attachment point in metres.
    pub hip_position: Vec3,
    /// World-space knee/hock joint position in metres.
    pub knee_position: Vec3,
    /// World-space foot position in metres.
    pub foot_position: Vec3,
}

/// External input delivered to [`crate::Animal`] via [`simbiguity_core::Simulation::apply`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum AnimalInput {
    /// Commands a new desired forward speed in m/s (clamped to `[0, max_speed]`).
    SetTargetSpeed(f64),
    /// Commands a new heading angle in radians (`0` = `+X`, positive counter-clockwise around `+Y`).
    SetHeading(f64),
    /// Forces a specific gait (if compatible with the body plan) or `None` for automatic Froude switching.
    SetGaitOverride(Option<Gait>),
    /// Sets the default flat-ground elevation used when stepped via [`simbiguity_core::Simulation::step`].
    SetGroundHeight(f64),
}

/// Complete observable state of a simulated [`crate::Animal`].
#[derive(Debug, Clone, PartialEq)]
pub struct AnimalState {
    /// Elapsed simulation time in seconds.
    pub time: f64,
    /// World-space centre-of-mass position in metres (`y` up).
    pub position: Vec3,
    /// World-space centre-of-mass velocity in m/s.
    pub velocity: Vec3,
    /// Heading angle in radians (`0` = `+X`).
    pub heading_rad: f64,
    /// Body pitch angle in radians (positive = nose up over an uphill slope).
    pub pitch_rad: f64,
    /// Full 3D body orientation (heading yaw composed with terrain pitch).
    pub orientation: Quat,
    /// Current forward horizontal speed in m/s.
    pub speed: f64,
    /// Commanded target forward speed in m/s.
    pub target_speed: f64,
    /// Dimensionless Froude number $\mathrm{Fr} = v^2 / (g L)$.
    pub froude_number: f64,
    /// Active gait selected by Froude number or explicit override.
    pub gait: Gait,
    /// Active duty factor $\beta \in (0, 1]$ (fraction of stride in stance).
    pub duty_factor: f64,
    /// Current stride frequency in Hz.
    pub stride_frequency_hz: f64,
    /// Number of active legs (`2` for bipeds, `4` for quadrupeds).
    pub leg_count: usize,
    /// Per-leg contact records (first `leg_count` elements are active).
    pub foot_contacts: [FootContact; 4],
    /// Per-leg two-link IK joint angles (first `leg_count` elements are active).
    pub leg_angles: [LegAngles; 4],
}

impl AnimalState {
    /// Active foot contacts slice (`len == leg_count`).
    pub fn foot_contacts(&self) -> &[FootContact] {
        &self.foot_contacts[..self.leg_count]
    }

    /// Active leg IK angles slice (`len == leg_count`).
    pub fn leg_angles(&self) -> &[LegAngles] {
        &self.leg_angles[..self.leg_count]
    }
}
