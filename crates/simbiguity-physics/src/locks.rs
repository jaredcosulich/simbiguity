//! Locks and latches from geometry: a key opens a lock because its bit
//! lifts every lever into its gate, not because a flag says so.
//!
//! ## The lever-tumbler lock
//!
//! Inside a lever lock (the kind on old house doors) sits a stack of flat
//! **levers**, each pressed down by a spring. Each lever has a slot, its
//! **gate**, cut at its own height. A **stump** on the bolt must pass
//! through every gate for the bolt to move. The key's **bit** is cut in
//! steps, one under each lever. Turning the key:
//!
//! 1. lifts each lever by the height of the step under it
//!    ([`crate::mechanisms::Coupling::cam`]: the bit is a cam);
//! 2. then pushes the bolt (another cam on the same bit).
//!
//! If every lever's gate lines up with the stump (within
//! [`LeverLockDesign::tolerance`]), the bolt slides. If even one lever is
//! a millimetre too high or too low, the stump hits the solid lever, the
//! bolt cannot move, and the key stops turning: the hand feels the lock
//! refuse. That is the [`Stump`] rule.
//!
//! ## The warded lock
//!
//! Older and simpler: fixed obstructions (**wards**) inside the lock,
//! and matching cuts in the key's bit. A key turns only if it is cut
//! away wherever a ward stands ([`WardedLock::fits`]).
//!
//! ## The spring latch
//!
//! A door latch is a bolt pushed out by a spring; the handle's spindle
//! drives a cam that pulls it in ([`SpringLatch`]). (Counterweighted
//! levers, the other house mechanism with no key, are in
//! [`crate::balance`].)

use alloc::vec::Vec;

use core::f64::consts::{PI, TAU};

use simbiguity_math::Vec3;

use crate::error::PhysicsError;
use crate::id::{CouplingId, JointId};
use crate::joints::Joint;
use crate::mechanisms::{CamProfile, Coupling, Rule};
use crate::rigid::RigidBody;
use crate::world::World;

/// The rule a lock's stump makes: while the bolt is home (travel under
/// [`Stump::entry`]), it may not move out unless every lever stands at
/// its gate height within [`Stump::tolerance`].
#[derive(Debug, Clone, PartialEq)]
pub struct Stump {
    /// The bolt's slider (joint); travel out is positive.
    pub bolt: JointId,
    /// Each lever's slider and its gate height (m of lift).
    pub levers: Vec<(JointId, f64)>,
    /// How far (m) a lever may be from its gate and still let the stump
    /// through.
    pub tolerance: f64,
    /// Bolt travel (m) past which the stump is already in the gates.
    pub entry: f64,
}

impl Stump {
    /// The joints it watches: the bolt, then each lever.
    pub fn joints(&self) -> Vec<JointId> {
        core::iter::once(self.bolt)
            .chain(self.levers.iter().map(|l| l.0))
            .collect()
    }

    /// Whether every lever's gate lines up, given each joint's
    /// coordinate `q`.
    pub fn aligned(&self, q: &impl Fn(JointId) -> f64) -> bool {
        self.levers
            .iter()
            .all(|&(j, gate)| (q(j) - gate).abs() <= self.tolerance)
    }

    /// The rule now: "bolt travel ≤ 0" while it is blocked, none
    /// otherwise.
    pub(crate) fn rule(&self, q: &impl Fn(JointId) -> f64) -> Option<Rule> {
        let x = q(self.bolt);
        if x < self.entry && !self.aligned(q) {
            Some(Rule::one(self.bolt.index(), -1.0, -x, true))
        } else {
            None
        }
    }
}

/// A key's bit: the height (m) of the step under each lever, in order.
#[derive(Debug, Clone, PartialEq)]
pub struct Key {
    /// Step heights, metres.
    pub bit: Vec<f64>,
}

/// How to build a [`LeverLock`].
#[derive(Debug, Clone, PartialEq)]
pub struct LeverLockDesign {
    /// Where the lock sits.
    pub at: Vec3,
    /// Each lever's gate height (m): the right key's bit.
    pub gates: Vec<f64>,
    /// How far a lever may be from its gate and still pass the stump, m.
    pub tolerance: f64,
    /// How far the bolt throws, m.
    pub throw: f64,
    /// Lever spring stiffness, N/m.
    pub lever_spring: f64,
}

impl LeverLockDesign {
    /// A five-lever lock cut for `gates`, with ½ mm tolerance and a
    /// 12 mm bolt throw.
    pub fn five_lever(at: Vec3, gates: [f64; 5]) -> LeverLockDesign {
        LeverLockDesign {
            at,
            gates: gates.to_vec(),
            tolerance: 0.0005,
            throw: 0.012,
            lever_spring: 40.0,
        }
    }
}

/// Key angle (rad) the levers are fully lifted by.
pub const LIFT_FROM: f64 = PI / 6.0;
/// Key angle (rad) the bolt starts to move at.
pub const THROW_FROM: f64 = PI / 4.0;
/// Key angle (rad) the bolt is fully thrown by.
pub const THROW_BY: f64 = PI / 2.0;
/// Key angle (rad) the levers fall back from.
pub const LIFT_UNTIL: f64 = 2.0 * PI / 3.0;
/// How far the key can turn, radians (150°).
pub const KEY_TURN: f64 = 5.0 * PI / 6.0;

/// Samples per turn in the key's cam profiles (5° apart).
const SAMPLES: usize = 72;

/// A profile sampled from `f` at `SAMPLES` equal steps round a turn.
fn profile(f: impl Fn(f64) -> f64) -> Result<CamProfile, PhysicsError> {
    CamProfile::new(
        (0..SAMPLES)
            .map(|k| f(k as f64 * TAU / SAMPLES as f64))
            .collect(),
    )
}

/// Straight-line ramp from 0 at `a` to 1 at `b`.
fn ramp(x: f64, a: f64, b: f64) -> f64 {
    ((x - a) / (b - a)).clamp(0.0, 1.0)
}

/// The cam a key step of `height` makes for its lever: up by
/// [`LIFT_FROM`], held, and down again after [`LIFT_UNTIL`].
pub fn lever_profile(height: f64) -> Result<CamProfile, PhysicsError> {
    profile(|t| height * (ramp(t, 0.0, LIFT_FROM) - ramp(t, LIFT_UNTIL, KEY_TURN)))
}

/// The cam the key's bit makes on the bolt: out by `throw` between
/// [`THROW_FROM`] and [`THROW_BY`], then held (the last sample returns
/// to zero, a part of the turn the key never reaches).
pub fn bolt_profile(throw: f64) -> Result<CamProfile, PhysicsError> {
    profile(|t| {
        if t > TAU - TAU / SAMPLES as f64 {
            0.0
        } else {
            throw * ramp(t, THROW_FROM, THROW_BY)
        }
    })
}

/// A lever-tumbler lock with a key in it, built in a [`World`] from
/// bodies, joints and couplings.
#[derive(Debug, Clone, PartialEq)]
pub struct LeverLock {
    /// The key's hinge (turned by [`LeverLock::turn_key`]).
    pub key: JointId,
    /// Each lever's slider.
    pub levers: Vec<JointId>,
    /// The bolt's slider.
    pub bolt: JointId,
    /// The stump, in [`World::couplings`].
    pub stump: CouplingId,
    /// The bolt's full throw, m.
    pub throw: f64,
}

/// Bodies of a lock are laid out this far apart (m) so they never touch:
/// they act on each other through couplings, not contacts.
const SPACING: f64 = 0.1;

/// The direction a bolt or latch slides: −x, out of the lock's left side.
const OUT: Vec3 = Vec3::new(-1.0, 0.0, 0.0);

/// A 50 g key with a 2 cm square bow, its barrel along z through `at`.
/// The bow matters: a key is turned by its bow, and its inertia keeps the
/// hand's torque from overpowering the soft rules that stop it.
fn key_body_at(at: Vec3) -> Result<RigidBody, PhysicsError> {
    RigidBody::new_box(0.05, Vec3::new(0.01, 0.01, 0.03), at)
}

/// Puts a key in the lock at `at`: the key's body on a hinge about z
/// that turns from 0 to `turn` radians. Returns the hinge.
fn add_key(world: &mut World, at: Vec3, turn: f64) -> Result<JointId, PhysicsError> {
    let body = world.add_body(key_body_at(at)?);
    world.add_joint(Joint::hinge(&world.bodies, None, body, at, Vec3::Z)?.with_limit(0.0, turn)?)
}

/// Adds a 50 g bolt beside the key at `at`, sliding [`OUT`] up to
/// `throw` m, thrown by the key's bit ([`bolt_profile`]). Returns the
/// bolt's slider.
fn add_bolt(
    world: &mut World,
    at: Vec3,
    throw: f64,
    key: JointId,
) -> Result<JointId, PhysicsError> {
    let p = at + Vec3::new(-SPACING, 0.0, 0.0);
    let body = world.add_body(RigidBody::new_box(0.05, Vec3::new(0.03, 0.006, 0.004), p)?);
    let bolt = world
        .add_joint(Joint::slider(&world.bodies, None, body, p, OUT)?.with_limit(0.0, throw)?)?;
    world.add_coupling(Coupling::cam(key, bolt, bolt_profile(throw)?)?)?;
    Ok(bolt)
}

/// Each lever's mass, kg: a 5 g brass plate.
const LEVER_MASS: f64 = 0.005;

/// A touch over critical damping (`2·√(k·m)`) for a lever of `mass` kg
/// on a spring of `spring` N/m, so it follows the key without bouncing
/// off the bit.
fn lever_damping(spring: f64, mass: f64) -> f64 {
    2.2 * simbiguity_math::float::sqrt(spring * mass)
}

/// Adds one lever at `p`: a plate sliding up (+y) to `top` m on a spring
/// of `spring` N/m, lifted by the key's step of `step` m. Returns its
/// slider.
fn add_lever(
    world: &mut World,
    p: Vec3,
    top: f64,
    spring: f64,
    step: f64,
    key: JointId,
) -> Result<JointId, PhysicsError> {
    let body = world.add_body(RigidBody::new_box(
        LEVER_MASS,
        Vec3::new(0.02, 0.004, 0.001),
        p,
    )?);
    let lever = world.add_joint(
        Joint::slider(&world.bodies, None, body, p, Vec3::Y)?
            .with_limit(0.0, top)?
            .with_spring(spring, lever_damping(spring, LEVER_MASS), 0.0)?,
    )?;
    world.add_coupling(Coupling::cam(key, lever, lever_profile(step)?)?)?;
    Ok(lever)
}

/// Whether `key` can go in a lock of `design`: one step per lever, at
/// least one lever, and a sensible tolerance, throw and spring.
fn check_design(design: &LeverLockDesign, key: &Key) -> Result<(), PhysicsError> {
    let sane = design.tolerance >= 0.0 && design.throw > 0.0 && design.lever_spring > 0.0;
    if key.bit.len() != design.gates.len() || design.gates.is_empty() || !sane {
        return Err(PhysicsError::InvalidParameter);
    }
    Ok(())
}

impl LeverLock {
    /// Builds the lock of `design` with `key` inserted. A key with a
    /// different number of steps than the lock has levers is refused.
    pub fn build(
        world: &mut World,
        design: &LeverLockDesign,
        key: &Key,
    ) -> Result<Self, PhysicsError> {
        check_design(design, key)?;
        let at = design.at;
        let key_joint = add_key(world, at, KEY_TURN)?;
        let top = design.gates.iter().fold(0.0f64, |m, &g| m.max(g)) + 0.01;
        let mut levers = Vec::new();
        for (i, &step) in key.bit.iter().enumerate() {
            let p = at + Vec3::new(SPACING * (i + 1) as f64, 0.0, 0.0);
            levers.push(add_lever(
                world,
                p,
                top,
                design.lever_spring,
                step,
                key_joint,
            )?);
        }
        let bolt = add_bolt(world, at, design.throw, key_joint)?;
        let stump = world.add_coupling(Coupling::stump(Stump {
            bolt,
            levers: levers
                .iter()
                .copied()
                .zip(design.gates.iter().copied())
                .collect(),
            tolerance: design.tolerance,
            entry: 0.25 * design.throw,
        }))?;
        Ok(LeverLock {
            key: key_joint,
            levers,
            bolt,
            stump,
            throw: design.throw,
        })
    }

    /// A hand turning the key at `speed` rad/s with at most `torque` N·m.
    pub fn turn_key(&self, world: &mut World, speed: f64, torque: f64) -> Result<(), PhysicsError> {
        let j = world
            .joint_mut(self.key)
            .ok_or(PhysicsError::IndexOutOfBounds)?;
        *j = j.clone().with_motor(speed, torque)?;
        Ok(())
    }

    /// How far the key has turned, radians.
    pub fn key_angle(&self, world: &World) -> f64 {
        world.joint_coordinate(self.key)
    }

    /// How far each lever is lifted, metres.
    pub fn lever_lifts(&self, world: &World) -> Vec<f64> {
        self.levers
            .iter()
            .map(|&j| world.joint_coordinate(j))
            .collect()
    }

    /// How far the bolt has moved out, metres.
    pub fn bolt_travel(&self, world: &World) -> f64 {
        world.joint_coordinate(self.bolt)
    }

    /// Whether the bolt is thrown (more than half way out).
    pub fn bolt_thrown(&self, world: &World) -> bool {
        self.bolt_travel(world) > 0.5 * self.throw
    }
}

/// A warded lock: fixed wards, each at a slot along the key's bit, that
/// the bit must be cut at least `depth` deep to clear.
#[derive(Debug, Clone, PartialEq)]
pub struct WardedLock {
    /// `(slot, depth m)` for each ward.
    pub wards: Vec<(usize, f64)>,
}

/// A key for a warded lock: how deep (m) its bit is cut at each slot.
#[derive(Debug, Clone, PartialEq)]
pub struct WardedKey {
    /// Cut depth at each slot, metres (0 = uncut).
    pub cuts: Vec<f64>,
}

impl WardedLock {
    /// Whether `key` clears every ward: cut at least as deep as the ward
    /// stands at its slot. A slot the key does not reach is uncut.
    pub fn fits(&self, key: &WardedKey) -> bool {
        self.wards
            .iter()
            .all(|&(slot, depth)| key.cuts.get(slot).copied().unwrap_or(0.0) >= depth)
    }

    /// Builds the lock at `at` with `key` inserted: a key hinge whose
    /// turn the wards allow (all of it, or none), driving a bolt of
    /// `throw` m through the same bit cam as a lever lock. Returns the
    /// key's hinge and the bolt's slider.
    pub fn build(
        &self,
        world: &mut World,
        at: Vec3,
        key: &WardedKey,
        throw: f64,
    ) -> Result<(JointId, JointId), PhysicsError> {
        let turn = if self.fits(key) { KEY_TURN } else { 0.0 };
        let key_joint = add_key(world, at, turn)?;
        let bolt = add_bolt(world, at, throw, key_joint)?;
        Ok((key_joint, bolt))
    }
}

/// A door latch: a bolt sprung outwards, drawn in by the handle's cam.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SpringLatch {
    /// The handle's hinge (turn it positive to draw the latch).
    pub handle: JointId,
    /// The latch bolt's slider; travel is how far it is drawn *in*, m.
    pub latch: JointId,
    /// How far the handle's cam draws the latch per radian, m/rad.
    pub draw: f64,
}

impl SpringLatch {
    /// Builds a latch at `at`: a 0.2 kg lever handle on a hinge that
    /// springs back level, and a latch bolt (drawn in by up to `depth` m)
    /// held out by a spring, drawn in `draw` m per radian of handle turn.
    pub fn build(world: &mut World, at: Vec3, draw: f64, depth: f64) -> Result<Self, PhysicsError> {
        if !(draw > 0.0 && depth > 0.0) {
            return Err(PhysicsError::InvalidParameter);
        }
        let handle_body = world.add_body(RigidBody::new_box(0.2, Vec3::new(0.06, 0.01, 0.01), at)?);
        let max_turn = (depth / draw).min(1.2);
        let handle = world.add_joint(
            Joint::hinge(&world.bodies, None, handle_body, at, Vec3::Z)?
                .with_limit(0.0, max_turn)?
                .with_spring(0.5, 0.05, 0.0)?,
        )?;
        let p = at + Vec3::new(SPACING, 0.0, 0.0);
        let latch_body =
            world.add_body(RigidBody::new_box(0.02, Vec3::new(0.01, 0.006, 0.004), p)?);
        let latch = world.add_joint(
            Joint::slider(&world.bodies, None, latch_body, p, OUT)?
                .with_limit(0.0, depth)?
                .with_spring(200.0, 4.0, 0.0)?,
        )?;
        world.add_coupling(Coupling::cam(
            handle,
            latch,
            latch_profile(draw, max_turn)?,
        )?)?;
        Ok(SpringLatch {
            handle,
            latch,
            draw,
        })
    }

    /// How far the latch is drawn in, metres.
    pub fn drawn(&self, world: &World) -> f64 {
        world.joint_coordinate(self.latch)
    }

    /// How far the handle is turned, radians.
    pub fn handle_angle(&self, world: &World) -> f64 {
        world.joint_coordinate(self.handle)
    }
}

/// The handle's cam: draws the latch `draw` m per radian up to
/// `max_turn` rad and holds it there to half a turn; past that (a part
/// of the turn the handle never reaches) it ramps back to zero, so the
/// profile closes round the full turn.
fn latch_profile(draw: f64, max_turn: f64) -> Result<CamProfile, PhysicsError> {
    profile(|t| {
        if t <= PI {
            draw * t.min(max_turn)
        } else {
            draw * max_turn * ramp(t, TAU, PI)
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A warded key turns only if cut at least as deep as each ward:
    /// cut too shallow at one ward and it is stopped.
    #[test]
    fn a_warded_key_must_clear_every_ward() {
        let lock = WardedLock {
            wards: alloc::vec![(1, 0.003), (3, 0.002)],
        };
        let good = WardedKey {
            cuts: alloc::vec![0.0, 0.004, 0.0, 0.002],
        };
        let shallow = WardedKey {
            cuts: alloc::vec![0.0, 0.004, 0.0, 0.001],
        };
        assert!(lock.fits(&good));
        assert!(!lock.fits(&shallow));
    }

    /// The bit lifts a lever by its full step once the key is 30° round,
    /// and lets it down by 150°.
    #[test]
    fn a_lever_cam_lifts_by_the_step_height() {
        let p = lever_profile(0.006).unwrap();
        assert!(p.lift(0.0).abs() < 1e-12);
        assert!((p.lift(PI / 3.0) - 0.006).abs() < 1e-12);
        assert!(p.lift(KEY_TURN).abs() < 1e-12);
    }

    /// Critical damping for a 5 g lever on a 40 N/m spring is
    /// 2·√(40·0.005) = 0.894 N·s/m; the lock uses 10% more, 0.984.
    #[test]
    fn levers_are_damped_a_touch_over_critical() {
        let c = lever_damping(40.0, 0.005);
        assert!((c - 2.2 * 0.2f64.sqrt()).abs() < 1e-12, "{c}");
    }

    /// A 20 mm/rad handle cam draws the latch 10 mm at half a radian,
    /// stops drawing at the handle's 0.6 rad stop (12 mm), and lets it go
    /// again by the end of the turn.
    #[test]
    fn the_latch_cam_draws_in_proportion_to_the_turn() {
        let p = latch_profile(0.02, 0.6).unwrap();
        assert!((p.lift(0.5) - 0.010).abs() < 1e-3, "{}", p.lift(0.5));
        assert!((p.lift(PI / 2.0) - 0.012).abs() < 1e-12);
        assert!(p.lift(TAU - 1e-9) < 1e-3);
    }

    /// A key with four steps does not fit a five-lever lock, and a lock
    /// with no levers or a zero throw is refused.
    #[test]
    fn a_key_must_match_the_locks_levers() {
        let design = LeverLockDesign::five_lever(Vec3::ZERO, [0.004; 5]);
        let short = Key {
            bit: alloc::vec![0.004; 4],
        };
        let right = Key {
            bit: alloc::vec![0.004; 5],
        };
        assert_eq!(
            check_design(&design, &short),
            Err(PhysicsError::InvalidParameter)
        );
        assert_eq!(check_design(&design, &right), Ok(()));
        let no_throw = LeverLockDesign {
            throw: 0.0,
            ..design
        };
        assert!(check_design(&no_throw, &right).is_err());
    }

    /// A lever lock adds its key hinge first, then a slider per lever,
    /// then the bolt, and a stump that watches the bolt and every lever.
    #[test]
    fn a_lever_lock_builds_key_levers_bolt_and_stump() {
        let mut w = World::new();
        let design = LeverLockDesign::five_lever(Vec3::ZERO, [0.004; 5]);
        let key = Key {
            bit: alloc::vec![0.004; 5],
        };
        let lock = LeverLock::build(&mut w, &design, &key).unwrap();
        assert_eq!(lock.key, JointId(0));
        assert_eq!(
            lock.levers,
            alloc::vec![JointId(1), JointId(2), JointId(3), JointId(4), JointId(5)]
        );
        assert_eq!(lock.bolt, JointId(6));
        // Five lever cams, the bolt cam, then the stump.
        assert_eq!(lock.stump, CouplingId(6));
        let stump = w.coupling(lock.stump).unwrap().as_stump().unwrap();
        assert_eq!(
            stump.joints(),
            alloc::vec![
                JointId(6),
                JointId(1),
                JointId(2),
                JointId(3),
                JointId(4),
                JointId(5)
            ]
        );
    }

    /// A warded key that fits gets the key's full 150° turn; one that does
    /// not gets none, so it cannot even start to throw the bolt.
    #[test]
    fn a_warded_lock_lets_only_a_fitting_key_turn() {
        let lock = WardedLock {
            wards: alloc::vec![(0, 0.003)],
        };
        let turn = |cut: f64| {
            let mut w = World::new();
            let key = WardedKey {
                cuts: alloc::vec![cut],
            };
            let (k, _) = lock.build(&mut w, Vec3::ZERO, &key, 0.012).unwrap();
            w.joint(k).unwrap().limit.unwrap().upper
        };
        assert!((turn(0.004) - KEY_TURN).abs() < 1e-15);
        assert_eq!(turn(0.001), 0.0);
    }

    /// The bolt cam is home at angle 0, half out half way between 45° and
    /// 90° of key turn, and fully thrown (12 mm) from 90° on.
    #[test]
    fn the_bolt_cam_throws_between_45_and_90_degrees() {
        let p = bolt_profile(0.012).unwrap();
        assert!(p.lift(0.0).abs() < 1e-15);
        assert!((p.lift(0.5 * (THROW_FROM + THROW_BY)) - 0.006).abs() < 1e-3);
        assert!((p.lift(THROW_BY) - 0.012).abs() < 1e-12);
        assert!((p.lift(KEY_TURN) - 0.012).abs() < 1e-12);
    }

    /// Turning the right key for a second (`turn_key`) lifts the levers
    /// (`lever_lifts`) and throws the bolt (`bolt_thrown`): the lock's
    /// readouts follow the parts they name.
    #[test]
    fn turning_the_right_key_lifts_the_levers_and_throws_the_bolt() {
        let mut w = World::new();
        let gates = [0.004, 0.007, 0.005, 0.006, 0.008];
        let design = LeverLockDesign::five_lever(Vec3::ZERO, gates);
        let key = Key {
            bit: gates.to_vec(),
        };
        let lock = LeverLock::build(&mut w, &design, &key).unwrap();
        assert!(!lock.bolt_thrown(&w));
        lock.turn_key(&mut w, 1.5, 0.1).unwrap();
        let mut highest = 0.0f64;
        for _ in 0..120 {
            w.step(1.0 / 60.0).unwrap();
            highest = highest.max(lock.lever_lifts(&w)[1]);
        }
        assert!((highest - 0.007).abs() < 0.0005, "lever 2 at {highest}");
        assert!(lock.bolt_thrown(&w), "bolt {}", lock.bolt_travel(&w));
    }

    /// A key turned in a lock that is not in this world is refused.
    #[test]
    fn turning_a_missing_key_is_refused() {
        let lock = LeverLock {
            key: JointId(3),
            levers: Vec::new(),
            bolt: JointId(4),
            stump: CouplingId(0),
            throw: 0.012,
        };
        let mut w = World::new();
        assert_eq!(
            lock.turn_key(&mut w, 1.0, 0.1),
            Err(PhysicsError::IndexOutOfBounds)
        );
    }

    /// A latch's handle starts level (`handle_angle` 0) and turns when
    /// pushed; the latch it draws starts fully out.
    #[test]
    fn a_latch_handle_reads_its_turn() {
        let mut w = World::new();
        let latch = SpringLatch::build(&mut w, Vec3::ZERO, 0.02, 0.012).unwrap();
        assert!(latch.handle_angle(&w).abs() < 1e-12);
        assert!(latch.drawn(&w).abs() < 1e-12);
        let h = latch.handle.index();
        w.joints[h] = w.joints[h].clone().with_motor(2.0, 2.0).unwrap();
        for _ in 0..10 {
            w.step(1.0 / 60.0).unwrap();
        }
        assert!(latch.handle_angle(&w) > 0.1, "{}", latch.handle_angle(&w));
    }
}
