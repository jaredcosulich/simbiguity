//! The [`World`]'s side of joints and hands on rigid bodies: adding a
//! [`Joint`], and turning queued [`PhysicsInput::PushBody`] inputs into a
//! force and a torque on the body pushed.

use alloc::vec::Vec;

use simbiguity_math::Vec3;

use crate::error::PhysicsError;
use crate::joints::Joint;
use crate::world::{PhysicsInput, World};

/// One queued push on a rigid body: `(body index, force N, world point)`.
pub(crate) type BodyPush = (usize, Vec3, Vec3);

impl World {
    /// Adds a joint and returns its index in [`World::joints`]. Fails if
    /// it names a body that does not exist, or joins a body to itself.
    pub fn add_joint(&mut self, joint: Joint) -> Result<usize, PhysicsError> {
        let n = self.bodies.len();
        if joint.b >= n || joint.a.is_some_and(|a| a >= n || a == joint.b) {
            return Err(PhysicsError::IndexOutOfBounds);
        }
        self.joints.push(joint);
        Ok(self.joints.len() - 1)
    }

    /// The [`PhysicsInput::PushBody`] inputs waiting in the queue, in
    /// order. They are read before the queue is processed because the
    /// forces they add must outlive the force passes that reset every
    /// body's loads.
    pub(crate) fn queued_body_pushes(&self) -> Vec<BodyPush> {
        self.input_queue
            .iter()
            .filter_map(|i| match *i {
                PhysicsInput::PushBody { index, force, at } => Some((index, force, at)),
                _ => None,
            })
            .collect()
    }

    /// Lands each push on its body: the force, and the torque
    /// `(at − centre) × force` that turns a door pushed at its handle. A
    /// pushed body wakes; a kinematic one (moved by script) ignores it,
    /// and an index past the last body is skipped.
    pub(crate) fn apply_body_pushes(&mut self, pushes: &[BodyPush]) {
        for &(index, force, at) in pushes {
            if let Some(b) = self.bodies.get_mut(index) {
                if b.kinematic {
                    continue;
                }
                b.wake();
                b.force += force;
                b.torque += (at - b.position).cross(force);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rigid::RigidBody;

    fn world_with_box() -> World {
        let mut w = World::new();
        w.bodies
            .push(RigidBody::new_box(2.0, Vec3::new(0.5, 0.5, 0.5), Vec3::ZERO).unwrap());
        w
    }

    /// A joint between bodies that exist is accepted and numbered from
    /// zero, so a demo can find "the door's hinge" again by its index.
    #[test]
    fn add_joint_returns_its_index() {
        let mut w = world_with_box();
        let j = Joint::ball(&w.bodies, None, 0, Vec3::Y).unwrap();
        assert_eq!(w.add_joint(j.clone()), Ok(0));
        assert_eq!(w.add_joint(j), Ok(1));
    }

    /// A joint built for a bigger world (its body no longer exists here)
    /// is refused instead of crashing the solver later.
    #[test]
    fn add_joint_refuses_a_missing_body() {
        let mut big = world_with_box();
        big.bodies
            .push(RigidBody::new_box(1.0, Vec3::new(0.1, 0.1, 0.1), Vec3::X).unwrap());
        let j = Joint::ball(&big.bodies, None, 1, Vec3::Y).unwrap();
        let mut small = world_with_box();
        assert_eq!(small.add_joint(j), Err(PhysicsError::IndexOutOfBounds));
    }

    /// Only body pushes are picked out of the queue; particle pushes are
    /// left for the particle step.
    #[test]
    fn queued_body_pushes_picks_only_body_pushes() {
        let mut w = world_with_box();
        w.apply(PhysicsInput::Push {
            index: 0,
            force: Vec3::X,
        });
        w.apply(PhysicsInput::PushBody {
            index: 0,
            force: Vec3::Z,
            at: Vec3::Y,
        });
        assert_eq!(w.queued_body_pushes(), alloc::vec![(0, Vec3::Z, Vec3::Y)]);
    }

    /// Torque is lever arm × force: 10 N along x, pushed 0.5 m above the
    /// centre, gives (0, 0.5, 0) × (10, 0, 0) = (0, 0, −5) N·m. That is
    /// why a door pushed at its handle turns, and pushed at its hinge
    /// does not.
    #[test]
    fn an_off_centre_push_adds_force_and_torque() {
        let mut w = world_with_box();
        w.bodies[0].sleeping = true;
        w.apply_body_pushes(&[(0, Vec3::new(10.0, 0.0, 0.0), Vec3::new(0.0, 0.5, 0.0))]);
        let b = &w.bodies[0];
        assert_eq!(b.force, Vec3::new(10.0, 0.0, 0.0));
        assert!((b.torque - Vec3::new(0.0, 0.0, -5.0)).length() < 1e-12);
        assert!(!b.sleeping, "a pushed body wakes up");
    }

    /// A kinematic body is moved by script, not by forces, and a push on
    /// a body that does not exist is skipped without a panic.
    #[test]
    fn pushes_on_kinematic_or_missing_bodies_do_nothing() {
        let mut w = world_with_box();
        w.bodies[0].kinematic = true;
        w.apply_body_pushes(&[(0, Vec3::X, Vec3::Y), (9, Vec3::X, Vec3::Y)]);
        assert_eq!(w.bodies[0].force, Vec3::ZERO);
        assert_eq!(w.bodies[0].torque, Vec3::ZERO);
    }
}
