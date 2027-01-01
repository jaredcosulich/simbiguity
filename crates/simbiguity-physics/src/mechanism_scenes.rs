//! Ready-made mechanisms with their textbook answers: a 21:9 gear pair,
//! a ratchet holding against a back torque, a lever lock tried with the
//! right key and a key one step wrong, a counterweighted balance, and a
//! seconds-pendulum clock. The mechanism tests and the `clockwork`
//! example both run these, so the numbers the example prints are the
//! numbers the tests check.
//!
//! Every scene steps at 60 Hz ([`DT`]) under g = [`G`].

use alloc::vec::Vec;
use core::f64::consts::TAU;

use simbiguity_math::Vec3;

use crate::balance::counterweighted_lever;
use crate::error::PhysicsError;
use crate::escapement::{ClockDesign, ClockMovement};
use crate::id::JointId;
use crate::joints::Joint;
use crate::locks::{Key, LeverLock, LeverLockDesign};
use crate::mechanisms::Coupling;
use crate::rigid::RigidBody;
use crate::world::World;

/// One physics step, seconds (60 Hz).
pub const DT: f64 = 1.0 / 60.0;
/// Gravity, m/s².
pub const G: f64 = 9.81;

/// A world with gravity `G` and nothing in it.
fn world() -> World {
    let mut w = World::new();
    w.gravity.acceleration = Vec3::new(0.0, -G, 0.0);
    w
}

/// A gear wheel's body: a 1 cm thick disc-ish box `r` m in radius, on a
/// hinge about z at `at`. Returns the hinge.
fn gear(w: &mut World, at: Vec3, r: f64, mass: f64) -> Result<JointId, PhysicsError> {
    let b = w.add_body(RigidBody::new_box(mass, Vec3::new(r, r, 0.005), at)?);
    w.add_joint(Joint::hinge(&w.bodies, None, b, at, Vec3::Z)?)
}

/// Puts a motor on joint `joint`: it drives the coordinate towards
/// `speed` (rad/s or m/s) with at most `force` (N·m or N), replacing any
/// motor already there.
fn set_motor(w: &mut World, joint: JointId, speed: f64, force: f64) -> Result<(), PhysicsError> {
    let j = w
        .joint(joint)
        .ok_or(PhysicsError::IndexOutOfBounds)?
        .clone();
    w.joints[joint.index()] = j.with_motor(speed, force)?;
    Ok(())
}

/// What [`gear_pair_turns`] measured.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GearRun {
    /// Turns the driver made.
    pub driver_turns: f64,
    /// Turns the follower made the other way.
    pub follower_turns: f64,
}

impl GearRun {
    /// Follower turns per driver turn.
    pub fn ratio(&self) -> f64 {
        self.follower_turns / self.driver_turns
    }
}

/// A 21-tooth driver turned by a motor at one turn a second for one
/// second, then braked to a stop, meshing with a 9-tooth follower.
/// Textbook: the follower turns
/// 21/9 = 2.3333 times per driver turn, the other way.
pub fn gear_pair_turns() -> Result<GearRun, PhysicsError> {
    let mut w = world();
    // Pitch radii in proportion to the teeth (module 2 mm): 21 mm, 9 mm,
    // and well apart so the proxies never touch.
    let driver = gear(&mut w, Vec3::ZERO, 0.021, 0.05)?;
    let follower = gear(&mut w, Vec3::new(0.2, 0.0, 0.0), 0.009, 0.01)?;
    set_motor(&mut w, driver, TAU, 1.0)?;
    let c = w.add_coupling(Coupling::gear_pair(driver, follower, 21, 9)?)?;
    for _ in 0..60 {
        w.step(DT)?;
    }
    // Brake the train to a stop before reading it, as you would count
    // turns on a real one: a spinning train lags its rule very slightly.
    w.joints[driver.index()].motor = None;
    w.joints[driver.index()] = w.joints[driver.index()]
        .clone()
        .with_spring(0.0, 0.5, 0.0)?;
    for _ in 0..30 {
        w.step(DT)?;
    }
    let turns = |j: JointId| w.couplings[c.index()].coordinate(j).unwrap_or(0.0) / TAU;
    Ok(GearRun {
        driver_turns: turns(driver),
        follower_turns: -turns(follower),
    })
}

/// What [`ratchet_holds`] measured.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RatchetRun {
    /// How far the wheel turned back under the reverse torque, rad.
    pub slipped: f64,
    /// Teeth clicked past while winding.
    pub clicks: i64,
    /// How far it turned back once the pawl was lifted, rad.
    pub released_slip: f64,
}

/// A 20-tooth ratchet on a 2 kg winding drum 10 cm in radius (a well's
/// windlass) is wound forward one turn, then left with 5 N·m (a 5 kg
/// bucket on the rope) trying to turn it back for two seconds: it falls
/// back onto the pawl at the last tooth and stays there. Then the pawl is
/// lifted and the same torque runs it back.
pub fn ratchet_holds() -> Result<RatchetRun, PhysicsError> {
    let mut w = world();
    let wheel = gear(&mut w, Vec3::ZERO, 0.1, 2.0)?;
    let c = w.add_coupling(Coupling::ratchet(wheel, 20)?)?;
    // Wind forward one turn (one turn a second).
    set_motor(&mut w, wheel, TAU, 10.0)?;
    for _ in 0..60 {
        w.step(DT)?;
    }
    // Let the load pull back: the wheel falls back onto the pawl at the
    // last tooth it clicked past, and stays there.
    set_motor(&mut w, wheel, -1.0e3, 5.0)?;
    for _ in 0..120 {
        w.step(DT)?;
    }
    let clicks = w.couplings[c.index()].clicks();
    let held_at = TAU * clicks as f64 / 20.0;
    let after = w.couplings[c.index()].coordinate(wheel).unwrap_or(0.0);
    let slipped = (held_at - after).abs();
    w.set_engaged(c, false)?;
    for _ in 0..30 {
        w.step(DT)?;
    }
    let released = w.couplings[c.index()].coordinate(wheel).unwrap_or(0.0);
    Ok(RatchetRun {
        slipped,
        clicks,
        released_slip: after - released,
    })
}

/// The gate heights of the demo's five-lever lock, metres.
pub const GATES: [f64; 5] = [0.004, 0.007, 0.005, 0.006, 0.008];

/// The right key for [`GATES`], and one cut a millimetre high at its
/// third step.
pub fn keys() -> (Key, Key) {
    let right = Key {
        bit: GATES.to_vec(),
    };
    let mut wrong = right.clone();
    wrong.bit[2] += 0.001;
    (right, wrong)
}

/// What [`try_key`] saw.
#[derive(Debug, Clone, PartialEq)]
pub struct LockRun {
    /// Whether the bolt was thrown.
    pub thrown: bool,
    /// How far the key turned, rad.
    pub key_angle: f64,
    /// How far the bolt moved, m.
    pub bolt_travel: f64,
    /// The highest each lever was lifted, m.
    pub lifts: Vec<f64>,
}

impl LockRun {
    /// The highest each lever was lifted, in millimetres (the unit a
    /// locksmith cuts a key in).
    pub fn lifts_mm(&self) -> Vec<f64> {
        self.lifts.iter().map(|l| l * 1e3).collect()
    }
}

/// Puts `key` in the [`GATES`] lock and turns it for two seconds with a
/// hand's 0.1 N·m (four times what lifting the levers and throwing the
/// bolt takes).
pub fn try_key(key: &Key) -> Result<LockRun, PhysicsError> {
    let mut w = world();
    let design = LeverLockDesign::five_lever(Vec3::ZERO, GATES);
    let lock = LeverLock::build(&mut w, &design, key)?;
    lock.turn_key(&mut w, 1.5, 0.1)?;
    let mut lifts = alloc::vec![0.0; GATES.len()];
    for _ in 0..120 {
        w.step(DT)?;
        for (m, l) in lifts.iter_mut().zip(lock.lever_lifts(&w)) {
            *m = l.max(*m);
        }
    }
    Ok(LockRun {
        thrown: lock.bolt_thrown(&w),
        key_angle: lock.key_angle(&w),
        bolt_travel: lock.bolt_travel(&w),
        lifts,
    })
}

/// A 0.1 kg beam 0.8 m long, pivoted at its middle, with 0.2 kg at
/// 0.3 m one side and 0.3 kg at 0.2 m the other, let go level. Returns
/// its angular acceleration (rad/s²) averaged over one second: zero,
/// because the moments cancel.
pub fn counterweighted_lever_acceleration(weights: &[(f64, f64)]) -> Result<f64, PhysicsError> {
    let mut w = world();
    let pivot = Vec3::new(0.0, 1.0, 0.0);
    let beam = w.add_body(counterweighted_lever(pivot, 0.1, 0.4, weights)?);
    let j = w.add_joint(Joint::hinge(&w.bodies, None, beam, pivot, Vec3::Z)?)?;
    w.rigid.sleep = false;
    for _ in 0..60 {
        w.step(DT)?;
    }
    Ok(w.joints[j.index()].coordinate_speed(&w.bodies) / 1.0)
}

/// A door latch drawn by its handle: the handle is turned to 0.5 rad
/// and held, then let go. Returns `(drawn while held, drawn after
/// release)` in metres. With a 20 mm/rad cam the held latch is drawn
/// 0.5 × 20 = 10 mm; let go, the springs push it back out to 0.
pub fn latch_drawn() -> Result<(f64, f64), PhysicsError> {
    let mut w = world();
    let latch = crate::locks::SpringLatch::build(&mut w, Vec3::ZERO, 0.02, 0.012)?;
    set_motor(&mut w, latch.handle, 2.0, 2.0)?;
    let mut held = 0.0;
    for _ in 0..90 {
        if latch.handle_angle(&w) >= 0.5 {
            w.joints[latch.handle.index()].motor = None;
            w.joints[latch.handle.index()].lock_at(0.5);
        }
        w.step(DT)?;
        held = latch.drawn(&w);
    }
    w.joints[latch.handle.index()].set_limit(Some(crate::joints::JointLimit {
        lower: 0.0,
        upper: 1.2,
    }));
    for _ in 0..120 {
        w.step(DT)?;
    }
    Ok((held, latch.drawn(&w)))
}

/// A rack and pinion: a 2 cm pinion turned by a motor at 1 rad/s for
/// one second slides its 1 kg rack `x = r·θ`. Returns `(θ rad, x m)`.
pub fn rack_travel() -> Result<(f64, f64), PhysicsError> {
    let mut w = world();
    let pinion = gear(&mut w, Vec3::ZERO, 0.02, 0.05)?;
    let at = Vec3::new(0.3, 0.0, 0.0);
    let b = w.add_body(RigidBody::new_box(1.0, Vec3::new(0.1, 0.01, 0.01), at)?);
    let rack = w.add_joint(Joint::slider(&w.bodies, None, b, at, Vec3::X)?)?;
    set_motor(&mut w, pinion, 1.0, 5.0)?;
    let c = w.add_coupling(Coupling::rack_and_pinion(pinion, rack, 0.02)?)?;
    for _ in 0..60 {
        w.step(DT)?;
    }
    let q = |j: JointId| w.couplings[c.index()].coordinate(j).unwrap_or(0.0);
    Ok((q(pinion), q(rack)))
}

/// What [`clock_ticks`] measured.
#[derive(Debug, Clone, PartialEq)]
pub struct ClockRun {
    /// Seconds between ticks, after the first few.
    pub intervals: Vec<f64>,
    /// The swing's amplitude at the end, rad.
    pub amplitude: f64,
}

impl ClockRun {
    /// The mean tick interval, s.
    pub fn mean_interval(&self) -> f64 {
        if self.intervals.is_empty() {
            return 0.0;
        }
        self.intervals.iter().sum::<f64>() / self.intervals.len() as f64
    }
}

/// A seconds-pendulum clock ([`ClockDesign::seconds`]) run for `seconds`
/// s, recording when each tick happens.
pub fn clock_ticks(seconds: f64) -> Result<ClockRun, PhysicsError> {
    let mut w = world();
    w.rigid.sleep = false;
    let clock = ClockMovement::build(&mut w, &ClockDesign::seconds(Vec3::new(0.0, 2.0, 0.0), G))?;
    let mut times = Vec::new();
    let mut last = 0;
    let mut amplitude = 0.0f64;
    let steps = (seconds / DT) as usize;
    for i in 0..steps {
        w.step(DT)?;
        let t = clock.ticks(&w);
        if t != last {
            times.push(w.time);
            last = t;
        }
        if i > steps / 2 {
            amplitude = amplitude.max(clock.swing(&w).abs());
        }
    }
    let intervals = times.windows(2).skip(4).map(|p| p[1] - p[0]).collect();
    Ok(ClockRun {
        intervals,
        amplitude,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A motor set on a hinge drives it at the asked speed with the asked
    /// torque, replacing the one before.
    #[test]
    fn set_motor_replaces_a_joints_motor() {
        let mut w = world();
        let j = gear(&mut w, Vec3::ZERO, 0.02, 0.05).unwrap();
        set_motor(&mut w, j, 1.0, 5.0).unwrap();
        set_motor(&mut w, j, -2.0, 3.0).unwrap();
        let m = w.joint(j).unwrap().motor.unwrap();
        assert_eq!((m.speed, m.max_force), (-2.0, 3.0));
    }

    /// A motor on a joint that does not exist is refused, not a panic.
    #[test]
    fn set_motor_on_a_missing_joint_is_refused() {
        let mut w = world();
        assert_eq!(
            set_motor(&mut w, JointId(4), 1.0, 1.0),
            Err(PhysicsError::IndexOutOfBounds)
        );
    }

    /// A lever lifted 4 mm (0.004 m) reads 4 in millimetres.
    #[test]
    fn lifts_read_in_millimetres() {
        let run = LockRun {
            thrown: false,
            key_angle: 0.0,
            bolt_travel: 0.0,
            lifts: alloc::vec![0.004, 0.0075],
        };
        let mm = run.lifts_mm();
        assert!((mm[0] - 4.0).abs() < 1e-12 && (mm[1] - 7.5).abs() < 1e-12);
    }

    /// A clock run with no ticks has no mean interval rather than a
    /// division by zero; 1.0 s and 1.002 s average to 1.001 s.
    #[test]
    fn mean_interval_averages_the_ticks() {
        let none = ClockRun {
            intervals: Vec::new(),
            amplitude: 0.0,
        };
        assert_eq!(none.mean_interval(), 0.0);
        let two = ClockRun {
            intervals: alloc::vec![1.0, 1.002],
            amplitude: 0.0,
        };
        assert!((two.mean_interval() - 1.001).abs() < 1e-12);
    }
}
