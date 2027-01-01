//! The [`World`]'s side of joints on rigid bodies: adding a [`Joint`],
//! and turning queued [`PhysicsInput::PushBody`] inputs into a force and
//! a torque on the body pushed.

use alloc::vec::Vec;

use simbiguity_math::Vec3;

use crate::error::PhysicsError;
use crate::id::{BodyId, CouplingId, JointId};
use crate::joints::Joint;
use crate::mechanisms::Coupling;
use crate::rope::{Rope, RopeId};
use crate::world::{PhysicsInput, World};

/// One queued push on a rigid body: `(body id, force N, world point)`.
pub(crate) type BodyPush = (BodyId, Vec3, Vec3);

/// Body pairs joined by intact ropes, so sleeping and waking propagate along a rope.
pub(crate) fn rope_links(ropes: &[Rope], n_bodies: usize) -> Vec<(usize, usize)> {
    let mut links = Vec::new();
    for rope in ropes.iter().filter(|r| !r.parted && r.valid(n_bodies)) {
        let bodies: Vec<usize> = rope
            .a
            .into_iter()
            .chain(rope.pulleys.iter().filter_map(|p| p.body))
            .chain(rope.b)
            .map(BodyId::index)
            .collect();
        for w in bodies.windows(2) {
            if w[0] != w[1] {
                links.push((w[0], w[1]));
            }
        }
    }
    links
}

impl World {
    /// Adds a rope over pulleys ([`Rope`]) and returns its [`RopeId`]. Fails if
    /// it names a body that does not exist, joins a body to itself with no
    /// pulleys, or has no dynamic body attached at any endpoint or pulley.
    pub fn add_rope(&mut self, mut rope: Rope) -> Result<RopeId, PhysicsError> {
        let n = self.bodies.len();
        if !rope.valid(n) {
            return Err(PhysicsError::IndexOutOfBounds);
        }
        if !rope.custom_length {
            let len = rope.current_length(&self.bodies);
            if !(len.is_finite() && len > 0.0) {
                return Err(PhysicsError::InvalidParameter);
            }
            rope.length = len;
        }
        let id = RopeId(self.ropes.len());
        self.ropes.push(rope);
        Ok(id)
    }

    /// The rope with identifier `id`, if it exists.
    pub fn rope(&self, id: RopeId) -> Option<&Rope> {
        self.ropes.get(id.0)
    }

    /// All ropes in the world.
    pub fn ropes(&self) -> &[Rope] {
        &self.ropes
    }

    /// Current tension (newtons) in rope `id` (`0.0` when slack, parted or missing).
    pub fn rope_tension(&self, id: RopeId) -> f64 {
        self.ropes.get(id.0).map_or(0.0, Rope::tension)
    }

    /// Current tension (newtons) in each straight segment of rope `id`.
    pub fn rope_segment_tensions(&self, id: RopeId) -> &[f64] {
        self.ropes.get(id.0).map_or(&[], |r| r.segment_tensions())
    }

    /// Current length (metres) of each straight segment of rope `id`.
    pub fn rope_segment_lengths(&self, id: RopeId) -> Vec<f64> {
        self.ropes
            .get(id.0)
            .map_or_else(Vec::new, |r| r.segment_lengths(&self.bodies))
    }

    /// Current total polyline length (metres) of rope `id`.
    pub fn rope_length(&self, id: RopeId) -> f64 {
        self.ropes
            .get(id.0)
            .map_or(0.0, |r| r.current_length(&self.bodies))
    }

    /// Whether rope `id` has parted (broken past its breaking tension or cut).
    pub fn rope_parted(&self, id: RopeId) -> bool {
        self.ropes.get(id.0).is_some_and(Rope::is_parted)
    }

    /// Parts (cuts) rope `id` immediately and wakes every body it was holding.
    pub fn part_rope(&mut self, id: RopeId) -> Result<(), PhysicsError> {
        let rope = self
            .ropes
            .get_mut(id.0)
            .ok_or(PhysicsError::IndexOutOfBounds)?;
        rope.part();
        let bodies: Vec<BodyId> = rope
            .a
            .into_iter()
            .chain(rope.b)
            .chain(rope.pulleys.iter().filter_map(|p| p.body))
            .collect();
        for idx in bodies {
            if let Some(b) = self.bodies.get_mut(idx.index()) {
                b.wake();
            }
        }
        Ok(())
    }
    /// Adds a joint and returns its [`JointId`].
    pub fn add_joint(&mut self, joint: Joint) -> Result<JointId, PhysicsError> {
        let n = self.bodies.len();
        if joint.b.index() >= n || joint.a.is_some_and(|a| a.index() >= n || a == joint.b) {
            return Err(PhysicsError::IndexOutOfBounds);
        }
        let id = JointId(self.joints.len());
        self.joints.push(joint);
        Ok(id)
    }

    /// Returns the joint with identifier `id`, if it exists.
    pub fn joint(&self, id: JointId) -> Option<&Joint> {
        self.joints.get(id.index())
    }

    /// Returns mutable access to the joint with identifier `id`, if it exists.
    pub fn joint_mut(&mut self, id: JointId) -> Option<&mut Joint> {
        self.joints.get_mut(id.index())
    }

    /// Adds a coupling and returns its [`CouplingId`].
    pub fn add_coupling(&mut self, coupling: Coupling) -> Result<CouplingId, PhysicsError> {
        if !coupling.valid(&self.joints, self.bodies.len()) {
            return Err(PhysicsError::IndexOutOfBounds);
        }
        let id = CouplingId(self.couplings.len());
        self.couplings.push(coupling);
        Ok(id)
    }

    /// Returns the coupling with identifier `id`, if it exists.
    pub fn coupling(&self, id: CouplingId) -> Option<&Coupling> {
        self.couplings.get(id.index())
    }

    /// Returns mutable access to the coupling with identifier `id`, if it exists.
    pub fn coupling_mut(&mut self, id: CouplingId) -> Option<&mut Coupling> {
        self.couplings.get_mut(id.index())
    }

    /// Puts coupling `id` in or out of action and wakes the bodies it ties.
    pub fn set_engaged(&mut self, id: CouplingId, on: bool) -> Result<(), PhysicsError> {
        let c = self
            .couplings
            .get_mut(id.index())
            .ok_or(PhysicsError::IndexOutOfBounds)?;
        c.engaged = on;
        let joints = c.joints();
        self.wake_joint_bodies(&joints);
        Ok(())
    }

    fn wake_joint_bodies(&mut self, joints: &[JointId]) {
        for &j in joints {
            let Some(j) = self.joints.get(j.index()) else {
                continue;
            };
            for b in core::iter::once(j.b).chain(j.a) {
                if let Some(body) = self.bodies.get_mut(b.index()) {
                    body.wake();
                }
            }
        }
    }

    /// Joint `joint`'s free coordinate now: a hinge's angle (rad) or slider's travel (m).
    pub fn joint_coordinate(&self, joint: JointId) -> f64 {
        self.joints
            .get(joint.index())
            .map_or(0.0, |j| j.coordinate(&self.bodies))
    }

    /// The [`PhysicsInput::PushBody`] inputs waiting in the queue, in order.
    pub(crate) fn queued_body_pushes(&self) -> Vec<BodyPush> {
        self.input_queue
            .iter()
            .filter_map(|i| match *i {
                PhysicsInput::PushBody { index, force, at } => Some((index, force, at)),
                _ => None,
            })
            .collect()
    }

    /// Lands each push on its body: the force, and the torque `(at − centre) × force`.
    pub(crate) fn apply_body_pushes(&mut self, pushes: &[BodyPush]) {
        for &(index, force, at) in pushes {
            if let Some(b) = self.bodies.get_mut(index.index()) {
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
    use crate::id::ParticleId;
    use crate::rigid::RigidBody;

    fn world_with_box() -> World {
        let mut w = World::new();
        w.add_body(RigidBody::new_box(2.0, Vec3::new(0.5, 0.5, 0.5), Vec3::ZERO).unwrap());
        w
    }

    /// A joint between bodies that exist is accepted and numbered from zero.
    #[test]
    fn add_joint_returns_its_index() {
        let mut w = world_with_box();
        let j = Joint::ball(&w.bodies, None, BodyId(0), Vec3::Y).unwrap();
        assert_eq!(w.add_joint(j.clone()), Ok(JointId(0)));
        assert_eq!(w.add_joint(j), Ok(JointId(1)));
    }

    /// A joint naming a body that does not exist is refused.
    #[test]
    fn add_joint_refuses_a_missing_body() {
        let mut big = world_with_box();
        let second =
            big.add_body(RigidBody::new_box(1.0, Vec3::new(0.1, 0.1, 0.1), Vec3::X).unwrap());
        let j = Joint::ball(&big.bodies, None, second, Vec3::Y).unwrap();
        let mut small = world_with_box();
        assert_eq!(small.add_joint(j), Err(PhysicsError::IndexOutOfBounds));
    }

    /// Only body pushes are picked out of the queue.
    #[test]
    fn queued_body_pushes_picks_only_body_pushes() {
        let mut w = world_with_box();
        w.apply(PhysicsInput::Push {
            index: ParticleId(0),
            force: Vec3::X,
        });
        w.apply(PhysicsInput::PushBody {
            index: BodyId(0),
            force: Vec3::Z,
            at: Vec3::Y,
        });
        assert_eq!(
            w.queued_body_pushes(),
            alloc::vec![(BodyId(0), Vec3::Z, Vec3::Y)]
        );
    }

    /// Off-centre push adds force and torque `(at − centre) × force` and wakes the body.
    #[test]
    fn an_off_centre_push_adds_force_and_torque() {
        let mut w = world_with_box();
        w.bodies[0].sleeping = true;
        w.apply_body_pushes(&[(
            BodyId(0),
            Vec3::new(10.0, 0.0, 0.0),
            Vec3::new(0.0, 0.5, 0.0),
        )]);
        let b = &w.bodies[0];
        assert_eq!(b.force, Vec3::new(10.0, 0.0, 0.0));
        assert!((b.torque - Vec3::new(0.0, 0.0, -5.0)).length() < 1e-12);
        assert!(!b.sleeping, "a pushed body wakes up");
    }

    /// A push on a kinematic body (one moved by script, not by forces) and a
    /// push naming a body that does not exist are both ignored: no force or
    /// torque is recorded and nothing panics.
    #[test]
    fn pushes_on_kinematic_or_missing_bodies_do_nothing() {
        let mut w = world_with_box();
        w.bodies[0].kinematic = true;
        w.apply_body_pushes(&[(BodyId(0), Vec3::X, Vec3::Y), (BodyId(9), Vec3::X, Vec3::Y)]);
        assert_eq!(w.bodies[0].force, Vec3::ZERO);
        assert_eq!(w.bodies[0].torque, Vec3::ZERO);
    }

    /// A box on a slider along x, moved 0.25 m along it, reads 0.25 m of
    /// travel; a joint number that does not exist reads 0.
    #[test]
    fn joint_coordinate_reads_a_sliders_travel() {
        let mut w = world_with_box();
        let j = w
            .add_joint(Joint::slider(&w.bodies, None, BodyId(0), Vec3::ZERO, Vec3::X).unwrap())
            .unwrap();
        w.bodies[0].position = Vec3::new(0.25, 0.0, 0.0);
        assert!((w.joint_coordinate(j) - 0.25).abs() < 1e-12);
        assert_eq!(w.joint_coordinate(JointId(5)), 0.0);
    }

    /// Lifting a ratchet's pawl wakes the wheel it held asleep, so it runs
    /// back at once instead of waiting for something else to bump it.
    #[test]
    fn disengaging_a_coupling_wakes_its_bodies() {
        let mut w = world_with_box();
        let j = w
            .add_joint(Joint::hinge(&w.bodies, None, BodyId(0), Vec3::ZERO, Vec3::Z).unwrap())
            .unwrap();
        let c = w.add_coupling(Coupling::ratchet(j, 20).unwrap()).unwrap();
        w.bodies[0].sleeping = true;
        w.set_engaged(c, false).unwrap();
        assert!(!w.coupling(c).unwrap().engaged);
        assert!(!w.bodies[0].sleeping);
    }

    /// A coupling naming a joint that does not exist is refused.
    #[test]
    fn a_coupling_on_a_missing_joint_is_refused() {
        let mut w = world_with_box();
        let c = Coupling::ratchet(JointId(3), 20).unwrap();
        assert_eq!(w.add_coupling(c), Err(PhysicsError::IndexOutOfBounds));
        assert_eq!(
            w.set_engaged(CouplingId(0), true),
            Err(PhysicsError::IndexOutOfBounds)
        );
    }

    fn atwood_world(m1: f64, m2: f64, mu: f64, wrap: f64) -> (World, RopeId) {
        use crate::rope::Pulley;
        let mut w = World::new();
        w.rigid.sleep = false;
        let half = Vec3::new(0.05, 0.05, 0.05);
        let (a, b) = (Vec3::new(-0.2, 1.0, 0.0), Vec3::new(0.2, 1.0, 0.0));
        let ba = w.add_body(RigidBody::new_box(m1, half, a).unwrap());
        let bb = w.add_body(RigidBody::new_box(m2, half, b).unwrap());
        let p0 = Pulley::fixed(Vec3::new(-0.2, 2.0, 0.0))
            .unwrap()
            .with_friction(mu, wrap)
            .unwrap();
        let p1 = Pulley::fixed(Vec3::new(0.2, 2.0, 0.0)).unwrap();
        let rope = Rope::between(&w.bodies, ba, a, bb, b)
            .unwrap()
            .with_pulleys([p0, p1])
            .unwrap();
        let id = w.add_rope(rope).unwrap();
        (w, id)
    }

    /// 2 kg and 1 kg over a free pulley accelerate at g(m₁ − m₂)/(m₁ + m₂) = 3.270 m/s².
    #[test]
    fn atwood_machine_accelerates_at_textbook_rate() {
        let (mut w, _) = atwood_world(2.0, 1.0, 0.0, 0.0);
        for _ in 0..30 {
            w.step(1.0 / 60.0).unwrap();
        }
        let accel = -w.bodies[0].linear_velocity.y / w.time();
        let expected = 3.270;
        assert!(
            (accel - expected).abs() / expected <= 0.01,
            "accel {accel} vs {expected}"
        );
    }

    /// 2 kg and 1 kg over a free pulley have rope tension 2·m₁·m₂·g/(m₁ + m₂) = 13.08 N.
    #[test]
    fn atwood_tension() {
        let (mut w, id) = atwood_world(2.0, 1.0, 0.0, 0.0);
        w.step(1.0 / 60.0).unwrap();
        let tension = w.rope_tension(id);
        let expected = 13.08;
        assert!(
            (tension - expected).abs() / expected <= 0.01,
            "tension {tension} vs {expected}"
        );
    }

    /// A 6 kg sash on two 3 kg counterweights, moved up and released, stays put (0 m drift over 5 s).
    #[test]
    fn balanced_sash_stays_where_it_is_left() {
        use crate::rope::Pulley;
        let mut w = World::new();
        w.rigid.sleep = false;
        let sash = w.add_body(RigidBody::new_box(6.0, Vec3::new(0.4, 0.3, 0.03), Vec3::Y).unwrap());
        let w1 = w.add_body(
            RigidBody::new_box(3.0, Vec3::new(0.04, 0.1, 0.04), Vec3::new(-0.5, 1.0, 0.0)).unwrap(),
        );
        let w2 = w.add_body(
            RigidBody::new_box(3.0, Vec3::new(0.04, 0.1, 0.04), Vec3::new(0.5, 1.0, 0.0)).unwrap(),
        );
        w.add_joint(Joint::slider(&w.bodies, None, sash, Vec3::Y, Vec3::Y).unwrap())
            .unwrap();
        for (weight, x, wx) in [(w1, -0.4, -0.5), (w2, 0.4, 0.5)] {
            let p0 = Pulley::fixed(Vec3::new(x, 2.2, 0.0)).unwrap();
            let p1 = Pulley::fixed(Vec3::new(wx, 2.2, 0.0)).unwrap();
            let rope = Rope::between(
                &w.bodies,
                sash,
                Vec3::new(x, 1.3, 0.0),
                weight,
                Vec3::new(wx, 1.0, 0.0),
            )
            .unwrap()
            .with_pulleys([p0, p1])
            .unwrap();
            w.add_rope(rope).unwrap();
        }
        w.bodies[0].position.y += 0.25;
        w.bodies[1].position.y -= 0.25;
        w.bodies[2].position.y -= 0.25;
        let released_y = w.bodies[0].position.y;
        for _ in 0..300 {
            w.step(1.0 / 60.0).unwrap();
        }
        let drift = (w.bodies[0].position.y - released_y).abs();
        assert!((drift - 0.0).abs() <= 1e-3, "drift {drift}");
    }

    /// A 40 kg load on a four-fall block and tackle is held still by 98.1 N of rope tension.
    #[test]
    fn four_falls_lift_with_a_quarter_of_the_weight() {
        use crate::rope::Pulley;
        let mut w = World::new();
        w.rigid.sleep = false;
        let load = w.add_body(RigidBody::new_box(40.0, Vec3::new(0.2, 0.2, 0.2), Vec3::Y).unwrap());
        let p1 = Pulley::on_body(&w.bodies, load, Vec3::new(-0.06, 1.2, 0.0)).unwrap();
        let p2 = Pulley::fixed(Vec3::new(-0.02, 2.2, 0.0)).unwrap();
        let p3 = Pulley::on_body(&w.bodies, load, Vec3::new(0.02, 1.2, 0.0)).unwrap();
        let p4 = Pulley::fixed(Vec3::new(0.06, 2.2, 0.0)).unwrap();
        let rope = Rope::new(
            &w.bodies,
            None,
            Vec3::new(-0.06, 2.2, 0.0),
            None,
            Vec3::new(0.06, 1.0, 0.0),
        )
        .unwrap()
        .with_pulleys([p1, p2, p3, p4])
        .unwrap();
        let id = w.add_rope(rope).unwrap();
        for _ in 0..30 {
            w.step(1.0 / 60.0).unwrap();
        }
        let tension = w.rope_tension(id);
        let expected = 98.1;
        assert!(
            (tension - expected).abs() / expected <= 0.01,
            "tension {tension} vs {expected}"
        );
    }

    /// Capstan equation round a post (μ = 0.3, wrap π): tension ratio is e^(μθ) = 2.566.
    #[test]
    fn capstan_holds_a_bigger_load() {
        let (mut w, id) = atwood_world(4.0, 1.0, 0.3, core::f64::consts::PI);
        w.step(1.0 / 60.0).unwrap();
        let segs = w.rope_segment_tensions(id);
        let ratio = segs[0] / segs[1];
        let expected = 2.566;
        assert!(
            (ratio - expected).abs() / expected <= 0.01,
            "ratio {ratio} vs {expected}"
        );
    }

    /// Lifted from below, a rope goes slack and never pushes (tension = 0 N exact).
    #[test]
    fn rope_never_pushes() {
        let mut w = world_with_box();
        let top = Vec3::new(0.0, 2.0, 0.0);
        let id = w
            .add_rope(Rope::new(&w.bodies, None, top, Some(BodyId(0)), Vec3::ZERO).unwrap())
            .unwrap();
        w.apply(PhysicsInput::PushBody {
            index: BodyId(0),
            force: Vec3::new(0.0, 40.0, 0.0),
            at: Vec3::ZERO,
        });
        w.step(1.0 / 60.0).unwrap();
        assert_eq!(w.rope_tension(id), 0.0);
    }

    /// A sash cord rated at 300 N loaded with 40 kg (392.4 N) parts and stays parted.
    #[test]
    fn rope_parts_past_its_breaking_tension() {
        let mut w = World::new();
        let load =
            w.add_body(RigidBody::new_box(40.0, Vec3::new(0.1, 0.1, 0.1), Vec3::ZERO).unwrap());
        let top = Vec3::new(0.0, 2.0, 0.0);
        let rope = Rope::new(&w.bodies, None, top, Some(load), Vec3::ZERO)
            .unwrap()
            .with_breaking_tension(300.0)
            .unwrap();
        let id = w.add_rope(rope).unwrap();
        w.step(1.0 / 60.0).unwrap();
        w.step(1.0 / 60.0).unwrap();
        assert_eq!(u8::from(w.rope_parted(id)), 1);
        assert_eq!(w.rope_tension(id), 0.0);
    }

    /// Two runs of the Atwood machine with the same inputs produce bit-identical motion.
    #[test]
    fn same_inputs_same_motion() {
        let run = || {
            let (mut w, id) = atwood_world(2.0, 1.0, 0.0, 0.0);
            for _ in 0..60 {
                w.step(1.0 / 60.0).unwrap();
            }
            (
                w.bodies[0].position.y.to_bits(),
                w.bodies[1].position.y.to_bits(),
                w.rope_tension(id).to_bits(),
            )
        };
        let same = run() == run();
        assert_eq!(u8::from(same), 1);
    }

    /// Typed `joint`, `joint_mut`, `coupling`, and `coupling_mut` getters
    /// look up live entities and return `None` for out-of-bounds handles.
    #[test]
    fn typed_joint_and_coupling_getters_check_bounds() {
        let mut w = world_with_box();
        let j = w
            .add_joint(Joint::hinge(&w.bodies, None, BodyId(0), Vec3::ZERO, Vec3::Z).unwrap())
            .unwrap();
        let c = w.add_coupling(Coupling::ratchet(j, 12).unwrap()).unwrap();

        assert!(w.joint(j).is_some());
        assert!(w.joint_mut(j).is_some());
        assert!(w.joint(JointId(99)).is_none());
        assert!(w.joint_mut(JointId(99)).is_none());

        assert!(w.coupling(c).unwrap().engaged);
        w.coupling_mut(c).unwrap().engaged = false;
        assert!(!w.coupling(c).unwrap().engaged);
        assert!(w.coupling(CouplingId(99)).is_none());
        assert!(w.coupling_mut(CouplingId(99)).is_none());
    }
}
