#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PhysicsError {
    NonPositiveMass,
    SelfConnectedSpring,
    SelfConnectedRod,
    IndexOutOfBounds,
    InvalidParameter,
    InvalidTimeStep,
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
