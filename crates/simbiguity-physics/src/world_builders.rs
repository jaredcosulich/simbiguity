//! Entity and subsystem builders on [`World`]: adding particles, balls,
//! springs, rods, attractors, and optional continuum/granular subsystems.

use simbiguity_math::vec::Vec3;

use crate::constraints::Rod;
use crate::error::PhysicsError;
use crate::forces::{Attractor, Spring};
use crate::world::{Particle, World};

impl World {
    /// Adds a rope or sheet of cloth and returns its index in
    /// [`World::cloths`].
    #[cfg(feature = "cloth")]
    pub fn add_cloth(&mut self, cloth: crate::cloth::Cloth) -> usize {
        self.cloths.push(cloth);
        self.cloths.len() - 1
    }

    /// Adds a volumetric deformable soft body and returns its index in
    /// [`World::soft_bodies`].
    #[cfg(feature = "softbody")]
    pub fn add_soft_body(&mut self, body: crate::softbody::SoftBody) -> usize {
        self.soft_bodies.push(body);
        self.soft_bodies.len() - 1
    }

    /// Adds a granular particle set and returns its index in
    /// [`World::grain_sets`].
    #[cfg(feature = "granular")]
    pub fn add_grain_set(&mut self, grains: crate::granular::GrainSet) -> usize {
        self.grain_sets.push(grains);
        self.grain_sets.len() - 1
    }

    /// Adds a deformable ground height-field patch and returns its index in
    /// [`World::ground_fields`].
    #[cfg(feature = "granular")]
    pub fn add_ground_field(&mut self, field: crate::ground_field::GroundField) -> usize {
        self.ground_fields.push(field);
        self.ground_fields.len() - 1
    }

    /// Adds a point mass of `mass` kg at `position` (m), at rest, and returns
    /// its index. A pinned particle with no valid mass is given 1 kg; an
    /// unpinned one returns [`PhysicsError::NonPositiveMass`].
    pub fn add_particle(
        &mut self,
        mass: f64,
        position: Vec3,
        pinned: bool,
    ) -> Result<usize, PhysicsError> {
        let mass = if pinned && (mass.is_nan() || mass <= 0.0) {
            1.0
        } else {
            mass
        };
        if mass.is_nan() || mass <= 0.0 {
            return Err(PhysicsError::NonPositiveMass);
        }
        let index = self.particles.len();
        self.particles.push(Particle {
            mass,
            position,
            velocity: Vec3::ZERO,
            force: Vec3::ZERO,
            pinned,
            radius: 0.0,
            restitution: 0.0,
        });
        Ok(index)
    }

    /// Adds a colliding ball of `mass` kg, `radius` m and bounciness
    /// `restitution` (0 to 1) at `position`, at rest, and returns its index.
    pub fn add_ball(
        &mut self,
        mass: f64,
        position: Vec3,
        radius: f64,
        restitution: f64,
    ) -> Result<usize, PhysicsError> {
        let mass = if mass.is_nan() || mass <= 0.0 {
            return Err(PhysicsError::NonPositiveMass);
        } else {
            mass
        };
        let index = self.particles.len();
        self.particles.push(Particle {
            mass,
            position,
            velocity: Vec3::ZERO,
            force: Vec3::ZERO,
            pinned: false,
            radius,
            restitution,
        });
        Ok(index)
    }

    /// Joins particles `p1` and `p2` with a spring of natural length
    /// `rest_length` (m), stiffness `k` (N/m) and `damping` (N·s/m). Errors
    /// on a bad index, a negative or NaN parameter, or `p1 == p2`.
    pub fn add_spring(
        &mut self,
        p1: usize,
        p2: usize,
        rest_length: f64,
        k: f64,
        damping: f64,
    ) -> Result<(), PhysicsError> {
        if p1 >= self.particles.len() || p2 >= self.particles.len() {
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
    pub fn add_rod(&mut self, p1: usize, p2: usize, length: f64) -> Result<(), PhysicsError> {
        if p1 >= self.particles.len() || p2 >= self.particles.len() {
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
    use crate::world::World;

    /// Verifies `add_particle` defaults invalid mass on pinned particles to
    /// 1 kg while rejecting NaN and non-positive mass on unpinned particles.
    #[test]
    fn add_particle_handles_pinned_fallback_and_rejects_bad_mass() {
        let mut w = World::new();
        let pinned_zero = w.add_particle(0.0, Vec3::ZERO, true).unwrap();
        let pinned_nan = w.add_particle(f64::NAN, Vec3::X, true).unwrap();
        assert_eq!(w.particles[pinned_zero].mass, 1.0);
        assert_eq!(w.particles[pinned_nan].mass, 1.0);
        assert!(w.particles[pinned_zero].pinned);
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
        assert_eq!(idx, 0);
        assert_eq!(w.particles[idx].mass, 2.5);
        assert_eq!(w.particles[idx].radius, 0.25);
        assert_eq!(w.particles[idx].restitution, 0.7);
        assert!(!w.particles[idx].pinned);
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
}
