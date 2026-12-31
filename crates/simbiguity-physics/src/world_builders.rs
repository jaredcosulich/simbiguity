//! Entity and subsystem builders on [`World`]: adding particles, balls,
//! springs, rods, attractors, and optional continuum/granular subsystems.

use simbiguity_math::vec::Vec3;

use crate::constraints::Rod;
use crate::error::PhysicsError;
use crate::forces::{Attractor, Spring};
#[cfg(feature = "cloth")]
use crate::id::ClothId;
#[cfg(feature = "softbody")]
use crate::id::SoftBodyId;
use crate::id::{BodyId, ParticleId, StaticBodyId};
#[cfg(feature = "granular")]
use crate::id::{GrainSetId, GroundFieldId};
use crate::rigid::RigidBody;
use crate::world::{Particle, World};

impl World {
    /// Adds a rigid body and returns its [`BodyId`].
    pub fn add_body(&mut self, body: RigidBody) -> BodyId {
        let id = BodyId(self.bodies.len());
        self.bodies.push(body);
        id
    }

    /// Returns the rigid body with identifier `id`, if it exists.
    pub fn body(&self, id: BodyId) -> Option<&RigidBody> {
        self.bodies.get(id.index())
    }

    /// Returns mutable access to the rigid body with identifier `id`, if it exists.
    pub fn body_mut(&mut self, id: BodyId) -> Option<&mut RigidBody> {
        self.bodies.get_mut(id.index())
    }

    /// Adds a static triangle-mesh body and returns its [`StaticBodyId`].
    pub fn add_static(&mut self, body: crate::solver::StaticBody) -> StaticBodyId {
        let id = StaticBodyId(self.statics.len());
        self.statics.push(body);
        id
    }

    /// Returns the static body with identifier `id`, if it exists.
    pub fn static_body(&self, id: StaticBodyId) -> Option<&crate::solver::StaticBody> {
        self.statics.get(id.index())
    }

    /// Returns mutable access to the static body with identifier `id`, if it exists.
    pub fn static_body_mut(&mut self, id: StaticBodyId) -> Option<&mut crate::solver::StaticBody> {
        self.statics.get_mut(id.index())
    }

    /// Returns the particle with identifier `id`, if it exists.
    pub fn particle(&self, id: ParticleId) -> Option<&Particle> {
        self.particles.get(id.index())
    }

    /// Returns mutable access to the particle with identifier `id`, if it exists.
    pub fn particle_mut(&mut self, id: ParticleId) -> Option<&mut Particle> {
        self.particles.get_mut(id.index())
    }

    /// Adds a rope or sheet of cloth and returns its [`ClothId`].
    #[cfg(feature = "cloth")]
    pub fn add_cloth(&mut self, cloth: crate::cloth::Cloth) -> ClothId {
        let id = ClothId(self.cloths.len());
        self.cloths.push(cloth);
        id
    }

    /// Returns the cloth with identifier `id`, if it exists.
    #[cfg(feature = "cloth")]
    pub fn cloth(&self, id: ClothId) -> Option<&crate::cloth::Cloth> {
        self.cloths.get(id.index())
    }

    /// Returns mutable access to the cloth with identifier `id`, if it exists.
    #[cfg(feature = "cloth")]
    pub fn cloth_mut(&mut self, id: ClothId) -> Option<&mut crate::cloth::Cloth> {
        self.cloths.get_mut(id.index())
    }

    /// Adds a volumetric deformable soft body and returns its [`SoftBodyId`].
    #[cfg(feature = "softbody")]
    pub fn add_soft_body(&mut self, body: crate::softbody::SoftBody) -> SoftBodyId {
        let id = SoftBodyId(self.soft_bodies.len());
        self.soft_bodies.push(body);
        id
    }

    /// Returns the soft body with identifier `id`, if it exists.
    #[cfg(feature = "softbody")]
    pub fn soft_body(&self, id: SoftBodyId) -> Option<&crate::softbody::SoftBody> {
        self.soft_bodies.get(id.index())
    }

    /// Returns mutable access to the soft body with identifier `id`, if it exists.
    #[cfg(feature = "softbody")]
    pub fn soft_body_mut(&mut self, id: SoftBodyId) -> Option<&mut crate::softbody::SoftBody> {
        self.soft_bodies.get_mut(id.index())
    }

    /// Adds a granular particle set and returns its [`GrainSetId`].
    #[cfg(feature = "granular")]
    pub fn add_grain_set(&mut self, grains: crate::granular::GrainSet) -> GrainSetId {
        let id = GrainSetId(self.grain_sets.len());
        self.grain_sets.push(grains);
        id
    }

    /// Returns the granular particle set with identifier `id`, if it exists.
    #[cfg(feature = "granular")]
    pub fn grain_set(&self, id: GrainSetId) -> Option<&crate::granular::GrainSet> {
        self.grain_sets.get(id.index())
    }

    /// Returns mutable access to the granular particle set with identifier `id`.
    #[cfg(feature = "granular")]
    pub fn grain_set_mut(&mut self, id: GrainSetId) -> Option<&mut crate::granular::GrainSet> {
        self.grain_sets.get_mut(id.index())
    }

    /// Adds a deformable ground height-field patch and returns its
    /// [`GroundFieldId`].
    #[cfg(feature = "granular")]
    pub fn add_ground_field(&mut self, field: crate::ground_field::GroundField) -> GroundFieldId {
        let id = GroundFieldId(self.ground_fields.len());
        self.ground_fields.push(field);
        id
    }

    /// Returns the deformable ground field with identifier `id`, if it exists.
    #[cfg(feature = "granular")]
    pub fn ground_field(&self, id: GroundFieldId) -> Option<&crate::ground_field::GroundField> {
        self.ground_fields.get(id.index())
    }

    /// Returns mutable access to the deformable ground field with identifier `id`.
    #[cfg(feature = "granular")]
    pub fn ground_field_mut(
        &mut self,
        id: GroundFieldId,
    ) -> Option<&mut crate::ground_field::GroundField> {
        self.ground_fields.get_mut(id.index())
    }

    /// Adds a point mass of `mass` kg at `position` (m), at rest, and returns
    /// its [`ParticleId`]. A pinned particle with no valid mass is given 1 kg;
    /// an unpinned one returns [`PhysicsError::NonPositiveMass`].
    pub fn add_particle(
        &mut self,
        mass: f64,
        position: Vec3,
        pinned: bool,
    ) -> Result<ParticleId, PhysicsError> {
        let mass = if pinned && (mass.is_nan() || mass <= 0.0) {
            1.0
        } else {
            mass
        };
        if mass.is_nan() || mass <= 0.0 {
            return Err(PhysicsError::NonPositiveMass);
        }
        let id = ParticleId(self.particles.len());
        self.particles.push(Particle {
            mass,
            position,
            velocity: Vec3::ZERO,
            force: Vec3::ZERO,
            pinned,
            radius: 0.0,
            restitution: 0.0,
        });
        Ok(id)
    }

    /// Adds a colliding ball of `mass` kg, `radius` m and bounciness
    /// `restitution` (0 to 1) at `position`, at rest, and returns its
    /// [`ParticleId`].
    pub fn add_ball(
        &mut self,
        mass: f64,
        position: Vec3,
        radius: f64,
        restitution: f64,
    ) -> Result<ParticleId, PhysicsError> {
        let mass = if mass.is_nan() || mass <= 0.0 {
            return Err(PhysicsError::NonPositiveMass);
        } else {
            mass
        };
        let id = ParticleId(self.particles.len());
        self.particles.push(Particle {
            mass,
            position,
            velocity: Vec3::ZERO,
            force: Vec3::ZERO,
            pinned: false,
            radius,
            restitution,
        });
        Ok(id)
    }

    /// Joins particles `p1` and `p2` with a spring of natural length
    /// `rest_length` (m), stiffness `k` (N/m) and `damping` (N·s/m). Errors
    /// on a bad index, a negative or NaN parameter, or `p1 == p2`.
    pub fn add_spring(
        &mut self,
        p1: ParticleId,
        p2: ParticleId,
        rest_length: f64,
        k: f64,
        damping: f64,
    ) -> Result<(), PhysicsError> {
        if p1.index() >= self.particles.len() || p2.index() >= self.particles.len() {
            return Err(PhysicsError::IndexOutOfBounds);
        }
        if rest_length.is_nan()
            || rest_length < 0.0
            || k.is_nan()
            || k < 0.0
            || damping.is_nan()
            || damping < 0.0
        {
            return Err(PhysicsError::InvalidParameter);
        }
        if p1 == p2 {
            return Err(PhysicsError::SelfConnectedSpring);
        }
        self.springs.push(Spring {
            p1,
            p2,
            rest_length,
            k,
            damping,
        });
        Ok(())
    }

    /// Joins particles `p1` and `p2` with a rigid rod of `length` metres.
    /// Errors on a bad index, a non-positive length, or `p1 == p2`.
    pub fn add_rod(
        &mut self,
        p1: ParticleId,
        p2: ParticleId,
        length: f64,
    ) -> Result<(), PhysicsError> {
        if p1.index() >= self.particles.len() || p2.index() >= self.particles.len() {
            return Err(PhysicsError::IndexOutOfBounds);
        }
        if length.is_nan() || length <= 0.0 {
            return Err(PhysicsError::InvalidParameter);
        }
        if p1 == p2 {
            return Err(PhysicsError::SelfConnectedRod);
        }
        self.rods.push(Rod { p1, p2, length });
        Ok(())
    }

    /// Adds a fixed attractor at `position` (m) with gravitational parameter
    /// `gm` (G·M, m³/s²) and `softening` length (m).
    pub fn add_attractor(&mut self, position: Vec3, gm: f64, softening: f64) {
        self.attractors.push(Attractor {
            position,
            gm,
            softening,
        });
    }
}

#[cfg(test)]
mod tests {
    use simbiguity_math::vec::Vec3;

    use crate::error::PhysicsError;
    use crate::id::ParticleId;
    use crate::world::World;

    /// Verifies `add_particle` defaults invalid mass on pinned particles to
    /// 1 kg while rejecting NaN and non-positive mass on unpinned particles.
    #[test]
    fn add_particle_handles_pinned_fallback_and_rejects_bad_mass() {
        let mut w = World::new();
        let pinned_zero = w.add_particle(0.0, Vec3::ZERO, true).unwrap();
        let pinned_nan = w.add_particle(f64::NAN, Vec3::X, true).unwrap();
        assert_eq!(w.particles[pinned_zero.index()].mass, 1.0);
        assert_eq!(w.particles[pinned_nan.index()].mass, 1.0);
        assert!(w.particles[pinned_zero.index()].pinned);
        assert_eq!(
            w.add_particle(f64::NAN, Vec3::ZERO, false).unwrap_err(),
            PhysicsError::NonPositiveMass
        );
        assert_eq!(
            w.add_particle(-2.0, Vec3::ZERO, false).unwrap_err(),
            PhysicsError::NonPositiveMass
        );
    }

    /// Verifies `add_ball` stores radius and restitution and rejects NaN or
    /// non-positive mass.
    #[test]
    fn add_ball_stores_properties_and_rejects_bad_mass() {
        let mut w = World::new();
        let idx = w
            .add_ball(2.5, Vec3::new(1.0, 2.0, 3.0), 0.25, 0.7)
            .unwrap();
        assert_eq!(idx, ParticleId(0));
        assert_eq!(w.particles[idx.index()].mass, 2.5);
        assert_eq!(w.particles[idx.index()].radius, 0.25);
        assert_eq!(w.particles[idx.index()].restitution, 0.7);
        assert!(!w.particles[idx.index()].pinned);
        assert_eq!(
            w.add_ball(0.0, Vec3::ZERO, 0.1, 0.5).unwrap_err(),
            PhysicsError::NonPositiveMass
        );
        assert_eq!(
            w.add_ball(f64::NAN, Vec3::ZERO, 0.1, 0.5).unwrap_err(),
            PhysicsError::NonPositiveMass
        );
    }

    /// Verifies `add_spring` and `add_rod` reject NaN parameters as
    /// `InvalidParameter` and record valid constraints.
    #[test]
    fn add_spring_and_rod_validate_nan_and_store_constraints() {
        let mut w = World::new();
        let a = w.add_particle(1.0, Vec3::ZERO, false).unwrap();
        let b = w.add_particle(1.0, Vec3::X, false).unwrap();

        assert_eq!(
            w.add_spring(a, b, f64::NAN, 1.0, 0.0).unwrap_err(),
            PhysicsError::InvalidParameter
        );
        assert_eq!(
            w.add_spring(a, b, 1.0, f64::NAN, 0.0).unwrap_err(),
            PhysicsError::InvalidParameter
        );
        assert_eq!(
            w.add_spring(a, b, 1.0, 1.0, f64::NAN).unwrap_err(),
            PhysicsError::InvalidParameter
        );
        assert_eq!(
            w.add_rod(a, b, f64::NAN).unwrap_err(),
            PhysicsError::InvalidParameter
        );

        w.add_spring(a, b, 1.0, 10.0, 0.5).unwrap();
        w.add_rod(a, b, 1.0).unwrap();
        w.add_attractor(Vec3::Y, 9.8, 0.1);
        assert_eq!(w.springs.len(), 1);
        assert_eq!(w.rods.len(), 1);
        assert_eq!(w.attractors.len(), 1);
    }

    /// Typed `World` getters return references and mutable references for live
    /// `BodyId` and `ParticleId` handles, and `None` when out of bounds.
    #[test]
    fn typed_body_and_particle_getters_round_trip_and_check_bounds() {
        use crate::id::BodyId;
        use crate::rigid::RigidBody;

        let mut w = World::new();
        let pid = w
            .add_particle(2.0, Vec3::new(1.0, 2.0, 3.0), false)
            .unwrap();
        let bid = w.add_body(RigidBody::new_box(3.0, Vec3::new(1.0, 1.0, 1.0), Vec3::Y).unwrap());

        assert_eq!(w.particle(pid).unwrap().mass, 2.0);
        w.particle_mut(pid).unwrap().mass = 4.0;
        assert_eq!(w.particle(pid).unwrap().mass, 4.0);
        assert!(w.particle(ParticleId(99)).is_none());
        assert!(w.particle_mut(ParticleId(99)).is_none());

        assert_eq!(w.body(bid).unwrap().position, Vec3::Y);
        w.body_mut(bid).unwrap().position = Vec3::Z;
        assert_eq!(w.body(bid).unwrap().position, Vec3::Z);
        assert!(w.body(BodyId(99)).is_none());
        assert!(w.body_mut(BodyId(99)).is_none());
    }

    /// Typed `add_static`, `static_body`, and `static_body_mut` return sequential
    /// `StaticBodyId` handles, allow mutating live static surfaces, and return
    /// `None` for out-of-bounds handles.
    #[test]
    fn typed_static_body_getters_round_trip_and_check_bounds() {
        use crate::id::StaticBodyId;
        use crate::mesh_collider::MeshCollider;
        use crate::solver::StaticBody;
        use simbiguity_geometry::TriMesh;

        let mut w = World::new();
        let mesh_a = MeshCollider::new(TriMesh::plane(2.0, 2.0)).unwrap();
        let mesh_b = MeshCollider::new(TriMesh::plane(4.0, 4.0)).unwrap();
        let s0 = w.add_static(StaticBody::new(mesh_a));
        let s1 = w.add_static(StaticBody::new(mesh_b));

        assert_eq!(s0, StaticBodyId(0));
        assert_eq!(s1, StaticBodyId(1));
        assert_eq!(w.static_body(s0).unwrap().material, None);
        w.static_body_mut(s0).unwrap().material = Some("granite");
        assert_eq!(w.static_body(s0).unwrap().material, Some("granite"));
        assert_eq!(w.static_body(s1).unwrap().material, None);
        assert!(w.static_body(StaticBodyId(99)).is_none());
        assert!(w.static_body_mut(StaticBodyId(99)).is_none());
    }

    /// Typed `cloth` and `cloth_mut` getters look up live cloths and return
    /// `None` for out-of-bounds `ClothId` handles.
    #[cfg(feature = "cloth")]
    #[test]
    fn typed_cloth_getters_round_trip_and_check_bounds() {
        use crate::cloth::Cloth;
        use crate::id::ClothId;

        let mut w = World::new();
        let cloth = Cloth::rope(Vec3::ZERO, Vec3::X, 1.0, 4, 0.5).unwrap();
        let cid = w.add_cloth(cloth);
        assert_eq!(cid, ClothId(0));
        assert!(w.cloth(cid).is_some());
        w.cloth_mut(cid).unwrap().damping = 1.5;
        assert_eq!(w.cloth(cid).unwrap().damping, 1.5);
        assert!(w.cloth(ClothId(99)).is_none());
        assert!(w.cloth_mut(ClothId(99)).is_none());
    }

    /// Typed `soft_body` and `soft_body_mut` getters look up live soft bodies
    /// and return `None` for out-of-bounds `SoftBodyId` handles.
    #[cfg(feature = "softbody")]
    #[test]
    fn typed_soft_body_getters_round_trip_and_check_bounds() {
        use crate::id::SoftBodyId;
        use crate::softbody::{SoftBody, SoftBodyMaterial};
        use simbiguity_geometry::TetMesh;

        let mut w = World::new();
        let mesh = TetMesh::box_grid(Vec3::new(0.1, 0.1, 0.1), 1, 1, 1).unwrap();
        let mat = SoftBodyMaterial::new(1000.0, 1.0e5, 0.3, 0.05, None).unwrap();
        let sb = SoftBody::new(mesh, mat).unwrap();
        let sid = w.add_soft_body(sb);
        assert_eq!(sid, SoftBodyId(0));
        assert!(w.soft_body(sid).is_some());
        assert!(w.soft_body_mut(sid).is_some());
        assert!(w.soft_body(SoftBodyId(99)).is_none());
        assert!(w.soft_body_mut(SoftBodyId(99)).is_none());
    }

    /// Typed `grain_set`, `grain_set_mut`, `ground_field`, and `ground_field_mut`
    /// getters look up live granular entities and return `None` when out of bounds.
    #[cfg(feature = "granular")]
    #[test]
    fn typed_granular_getters_round_trip_and_check_bounds() {
        use crate::granular::GrainSet;
        use crate::ground_field::GroundField;
        use crate::id::{GrainSetId, GroundFieldId};

        let mut w = World::new();
        let gs = GrainSet::made_of("dry-sand").unwrap();
        let gsid = w.add_grain_set(gs);
        assert_eq!(gsid, GrainSetId(0));
        assert!(w.grain_set(gsid).is_some());
        w.grain_set_mut(gsid).unwrap().substeps = 4;
        assert_eq!(w.grain_set(gsid).unwrap().substeps, 4);
        assert!(w.grain_set(GrainSetId(99)).is_none());
        assert!(w.grain_set_mut(GrainSetId(99)).is_none());

        let gf = GroundField::made_of("dry-sand", 8, 8, 0.1, -0.4, -0.4, 0.1, 0.0).unwrap();
        let gfid = w.add_ground_field(gf);
        assert_eq!(gfid, GroundFieldId(0));
        assert!(w.ground_field(gfid).is_some());
        assert!(w.ground_field_mut(gfid).is_some());
        assert!(w.ground_field(GroundFieldId(99)).is_none());
        assert!(w.ground_field_mut(GroundFieldId(99)).is_none());
    }
}
