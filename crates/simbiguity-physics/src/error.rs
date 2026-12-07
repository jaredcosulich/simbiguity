#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PhysicsError {
    NonPositiveMass,
    SelfConnectedSpring,
    SelfConnectedRod,
    IndexOutOfBounds,
    InvalidParameter,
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
