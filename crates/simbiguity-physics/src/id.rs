//! Typed handle newtypes for entities inside a [`crate::World`] and
//! [`crate::GrainSet`].
//!
//! Each entity kind gets its own newtype so a [`ParticleId`], [`BodyId`],
//! [`JointId`], [`HandId`] or [`CouplingId`] can never be mixed up with each
//! other or with a plain count.

/// Identifier of a [`crate::Particle`] in [`crate::World::particles`],
/// returned by [`crate::World::add_particle`] and [`crate::World::add_ball`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ParticleId(pub usize);

impl ParticleId {
    /// The zero-based index into [`crate::World::particles`].
    pub const fn index(self) -> usize {
        self.0
    }
}

/// Identifier of a [`crate::RigidBody`] in [`crate::World::bodies`],
/// returned by [`crate::World::add_body`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct BodyId(pub usize);

impl BodyId {
    /// The zero-based index into [`crate::World::bodies`].
    pub const fn index(self) -> usize {
        self.0
    }
}

/// Identifier of a cloth in [`crate::World::cloths`], returned by
/// `World::add_cloth`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ClothId(pub usize);

impl ClothId {
    /// The zero-based index into [`crate::World::cloths`].
    pub const fn index(self) -> usize {
        self.0
    }
}

/// Identifier of a soft body in [`crate::World::soft_bodies`], returned by
/// `World::add_soft_body`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SoftBodyId(pub usize);

impl SoftBodyId {
    /// The zero-based index into [`crate::World::soft_bodies`].
    pub const fn index(self) -> usize {
        self.0
    }
}

/// Identifier of a granular particle set in [`crate::World::grain_sets`],
/// returned by `World::add_grain_set`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct GrainSetId(pub usize);

impl GrainSetId {
    /// The zero-based index into [`crate::World::grain_sets`].
    pub const fn index(self) -> usize {
        self.0
    }
}

/// Identifier of a ground height-field patch in [`crate::World::ground_fields`],
/// returned by `World::add_ground_field`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct GroundFieldId(pub usize);

impl GroundFieldId {
    /// The zero-based index into [`crate::World::ground_fields`].
    pub const fn index(self) -> usize {
        self.0
    }
}

/// Identifier of a grain inside a `GrainSet`, returned by
/// `GrainSet::add_grain`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct GrainId(pub usize);

impl GrainId {
    /// The zero-based index into the grain set's particle arrays.
    pub const fn index(self) -> usize {
        self.0
    }
}

/// Identifier of a [`crate::Hand`] in [`crate::World::hands`], returned by
/// [`crate::World::add_hand`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct HandId(pub usize);

impl HandId {
    /// The zero-based index into [`crate::World::hands`].
    pub const fn index(self) -> usize {
        self.0
    }
}

/// Identifier of a [`crate::Joint`] in [`crate::World::joints`], returned by
/// [`crate::World::add_joint`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct JointId(pub usize);

impl JointId {
    /// The zero-based index into [`crate::World::joints`].
    pub const fn index(self) -> usize {
        self.0
    }
}

/// Identifier of a [`crate::Coupling`] in [`crate::World::couplings`],
/// returned by [`crate::World::add_coupling`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CouplingId(pub usize);

impl CouplingId {
    /// The zero-based index into [`crate::World::couplings`].
    pub const fn index(self) -> usize {
        self.0
    }
}

/// Identifier of a [`crate::StaticBody`] in [`crate::World::statics`],
/// returned by [`crate::World::add_static`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct StaticBodyId(pub usize);

impl StaticBodyId {
    /// The zero-based index into [`crate::World::statics`].
    pub const fn index(self) -> usize {
        self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every typed entity ID preserves its zero-based index, equality, and
    /// ordering semantics.
    #[test]
    fn typed_ids_preserve_index_and_ordering() {
        assert_eq!(ParticleId(2).index(), 2);
        assert_eq!(BodyId(3).index(), 3);
        assert_eq!(ClothId(4).index(), 4);
        assert_eq!(SoftBodyId(5).index(), 5);
        assert_eq!(GrainSetId(6).index(), 6);
        assert_eq!(GroundFieldId(7).index(), 7);
        assert_eq!(GrainId(8).index(), 8);
        assert_eq!(HandId(9).index(), 9);
        assert_eq!(JointId(10).index(), 10);
        assert_eq!(CouplingId(11).index(), 11);
        assert_eq!(StaticBodyId(12).index(), 12);

        assert!(ParticleId(0) < ParticleId(1));
        assert!(BodyId(1) < BodyId(2));
        assert!(StaticBodyId(0) < StaticBodyId(3));
        assert_ne!(JointId(0), JointId(1));
        assert_ne!(StaticBodyId(0), StaticBodyId(1));
        assert_eq!(CouplingId(3), CouplingId(3));
        assert_eq!(StaticBodyId(4), StaticBodyId(4));
    }
}
