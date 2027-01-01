//! Forces: the pushes and pulls that change how particles move (F = m·a).

use simbiguity_math::vec::Vec3;

use crate::id::ParticleId;

/// Uniform gravity, the same pull everywhere, as near Earth's surface.
#[derive(Debug, Clone)]
pub struct Gravity {
    /// Acceleration due to gravity, in m/s². Earth's is about (0, −9.81, 0).
    pub acceleration: Vec3,
}

/// A fixed point mass that pulls particles toward it with inverse-square
/// gravity, like a sun holding a planet in orbit.
#[derive(Debug, Clone)]
pub struct Attractor {
    /// Where the attractor sits, in metres.
    pub position: Vec3,
    /// The gravitational parameter G·M (constant times attractor mass), in
    /// m³/s². The force on a particle of mass m is G·M·m / r².
    pub gm: f64,
    /// Softening length, in metres, added in quadrature to the distance so the
    /// force stays finite when a particle passes very close. 0 means none.
    pub softening: f64,
}

/// A Hooke's-law spring with damping joining two particles.
///
/// It pulls with force k·(stretch) along the line between them, plus a
/// damping force proportional to how fast they move apart or together.
#[derive(Debug, Clone)]
pub struct Spring {
    /// First particle in [`crate::World::particles`].
    pub p1: ParticleId,
    /// Second particle in [`crate::World::particles`].
    pub p2: ParticleId,
    /// Length at which the spring exerts no force, in metres.
    pub rest_length: f64,
    /// Stiffness (spring constant), in newtons per metre of stretch.
    pub k: f64,
    /// Damping coefficient, in N·s/m: force per unit of closing speed.
    pub damping: f64,
}

/// The shape over time of a [`Drive`] force.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DriveKind {
    /// A sinusoid, amplitude·sin(ω·t + φ): used to shake a system and study
    /// resonance.
    Sine,
    /// A constant force of size `amplitude` switched on from t = 0: used to
    /// study the step response.
    Step,
}

/// A time-varying external force applied to one particle, like a hand
/// shaking one end of a spring.
#[derive(Debug, Clone)]
pub struct Drive {
    /// Direction of the force. It is multiplied by the force size, so use a
    /// unit vector for `amplitude` to be in newtons.
    pub axis: Vec3,
    /// Peak (sine) or constant (step) size of the force, in newtons.
    pub amplitude: f64,
    /// Angular frequency ω of the sine drive, in radians per second.
    pub omega: f64,
    /// Phase offset φ of the sine drive, in radians.
    pub phase: f64,
    /// Whether the force is a sine wave or a step.
    pub kind: DriveKind,
}
