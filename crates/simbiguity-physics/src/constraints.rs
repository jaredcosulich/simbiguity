//! Constraints: rules that limit how things may move, instead of forces that
//! push them.

use crate::id::ParticleId;

/// A massless, perfectly stiff rod that keeps two particles a fixed distance
/// apart, like the string of an ideal pendulum that never stretches.
#[derive(Debug, Clone)]
pub struct Rod {
    /// First particle in [`crate::World::particles`].
    pub p1: ParticleId,
    /// Second particle in [`crate::World::particles`].
    pub p2: ParticleId,
    /// The distance the rod holds between the two particles, in metres.
    pub length: f64,
}

/// A flat, infinite floor at height `y` that particles and bodies bounce
/// and slide on.
#[derive(Debug, Clone)]
pub struct Ground {
    /// Height of the floor surface, in metres.
    pub y: f64,
    /// Coefficient of restitution (0 to 1): the fraction of the incoming
    /// speed that survives a bounce. 0 is a dead thud, 1 a perfect bounce.
    pub restitution: f64,
    /// Coulomb friction coefficient (unitless): for particles the largest
    /// sideways impulse is this times the impulse pressing into the floor;
    /// for rigid bodies it multiplies both static (`friction`) and kinetic
    /// (`friction_kinetic`) surface coefficients.
    pub friction: f64,
}
