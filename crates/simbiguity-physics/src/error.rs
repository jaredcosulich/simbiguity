//! The one error type every fallible physics call returns.

/// Everything that can go wrong when building or stepping a physics world.
///
/// Errors are returned instead of panicking, so a bad slider value in a demo
/// is reported rather than crashing the simulation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PhysicsError {
    /// A mass was zero, negative or NaN. Newton's second law, a = F / m,
    /// needs a positive mass in kilograms.
    NonPositiveMass,
    /// A spring was asked to join a particle to itself, which has no length
    /// to stretch.
    SelfConnectedSpring,
    /// A rod was asked to join a particle to itself, which has no length to
    /// hold fixed.
    SelfConnectedRod,
    /// A particle, body or cloth index pointed past the end of its list.
    IndexOutOfBounds,
    /// A parameter was NaN or outside its allowed range (for example a
    /// negative spring stiffness or a zero-length rod).
    InvalidParameter,
    /// The time step `dt` was zero, negative or NaN; time must move forward
    /// by a positive number of seconds.
    InvalidTimeStep,
    /// A collision mesh whose lists disagree (indices that are not whole
    /// triangles, or that name a vertex that does not exist).
    InvalidMesh,
    /// Triangle `n` of a collision mesh has (almost) no area: its corners
    /// lie on one line, so it has no facing and no normal to push along.
    DegenerateTriangle(usize),
    /// No solid material with that id in the `simbiguity-materials`
    /// catalog (or it is a fluid, which has no friction).
    UnknownMaterial,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Verifies that the PhysicsError enum formats or equates correctly.
    #[test]
    fn test_physics_error_eq() {
        assert_eq!(PhysicsError::NonPositiveMass, PhysicsError::NonPositiveMass);
        assert_ne!(
            PhysicsError::NonPositiveMass,
            PhysicsError::SelfConnectedSpring
        );
    }
}
