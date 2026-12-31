//! The clock escapement: how a pendulum lets a weight-driven wheel turn
//! one tooth at a time, and gets a little push back each time.
//!
//! A falling weight turns the clock's train as fast as it can; left alone
//! it would spin the hands round in seconds. The **escapement** stops it.
//! An anchor rocks with the pendulum, and its two *pallets* take turns
//! catching the teeth of the **escape wheel**:
//!
//! 1. **Locked.** A tooth rests on a pallet; the wheel cannot turn, and
//!    the pendulum swings freely (a *deadbeat* escapement: no recoil).
//! 2. **Unlock and impulse.** As the pendulum swings back through the
//!    middle, within the *lift angle* `±α` of hanging straight, the
//!    pallet slides off the tooth. The tooth then pushes on the pallet's
//!    sloping face: the wheel turns half a tooth while the pendulum
//!    crosses the zone, and the weight's torque pushes the pendulum along.
//! 3. **Drop.** At the far edge of the zone the tooth drops off, the
//!    other pallet catches the next tooth, and the clock *ticks*.
//!
//! So the wheel advances half a tooth per tick, a tick every half swing,
//! and the clock keeps the pendulum's time: `T = 2π·√(L/g)` for small
//! swings. A "seconds pendulum" (one tick per second) is `L = g/π²`
//! long: 0.994 m at g = 9.81 m/s². Because the push comes symmetrically
//! about the middle of the swing, it changes the period very little
//! (Airy's condition); it just puts back what the pivot's friction took.
//!
//! In code the escapement is a [`crate::mechanisms::Coupling`] between
//! the wheel's hinge and the pendulum's hinge. Locked, its rule is
//! "wheel angle ≤ lock"; during the impulse it is "wheel angle ≤ lock +
//! gain·(pendulum's progress through the zone)", which is exactly the
//! sloping pallet face.

use core::f64::consts::{PI, TAU};

use simbiguity_math::float::{abs, cos, sqrt};
use simbiguity_math::Vec3;

use crate::error::PhysicsError;
use crate::joints::Joint;
use crate::mechanisms::{Coupling, Rule};
use crate::rigid::RigidBody;
use crate::world::World;

/// Which pallet holds (or is about to be pushed by) the wheel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pallet {
    /// The entry pallet: it releases as the pendulum swings towards
    /// positive angles, and the push is in that direction.
    Entry,
    /// The exit pallet: it releases as the pendulum swings towards
    /// negative angles.
    Exit,
}

/// An anchor escapement between an escape wheel's hinge and a
/// pendulum's hinge (joints in [`World::joints`]). The wheel's
/// drive must turn it towards positive angles.
#[derive(Debug, Clone, PartialEq)]
pub struct Escapement {
    /// The escape wheel's hinge.
    pub wheel: crate::id::JointId,
    /// The pendulum's hinge (angle 0 hanging straight down).
    pub pendulum: crate::id::JointId,
    /// Teeth on the escape wheel.
    pub teeth: u32,
    /// Half the impulse zone, radians of pendulum swing: the wheel is
    /// free only while the pendulum is within `±lift` of straight down.
    pub lift: f64,
    /// The wheel angle the waiting tooth rests at, radians.
    pub lock: f64,
    /// The pallet in play.
    pub pallet: Pallet,
    /// Whether that pallet has released and the tooth is pushing it.
    pub impulse: bool,
    /// Ticks so far: one each time a tooth drops.
    pub ticks: u64,
}

impl Escapement {
    /// An escapement with a `teeth`-tooth wheel and a lift angle of
    /// `lift` radians, locked on the exit pallet (ready for a pendulum
    /// pulled to positive angles and let go).
    pub fn new(
        wheel: crate::id::JointId,
        pendulum: crate::id::JointId,
        teeth: u32,
        lift: f64,
    ) -> Result<Self, PhysicsError> {
        if teeth == 0 || !(lift.is_finite() && lift > 0.0 && lift < 0.5) || wheel == pendulum {
            return Err(PhysicsError::InvalidParameter);
        }
        Ok(Escapement {
            wheel,
            pendulum,
            teeth,
            lift,
            lock: 0.0,
            pallet: Pallet::Exit,
            impulse: false,
            ticks: 0,
        })
    }

    /// How far the wheel turns per tick: half a tooth, `π / teeth`.
    pub fn step_angle(&self) -> f64 {
        PI / f64::from(self.teeth)
    }

    /// Wheel radians per pendulum radian while the tooth pushes: half a
    /// tooth across the whole zone, `(π / teeth) / (2·lift)`.
    pub fn gain(&self) -> f64 {
        self.step_angle() / (2.0 * self.lift)
    }

    /// Moves to the next state for pendulum angle `phi`.
    pub(crate) fn update(&mut self, phi: f64) {
        let a = self.lift;
        match (self.pallet, self.impulse) {
            (Pallet::Entry, false) if phi > -a => self.impulse = true,
            (Pallet::Exit, false) if phi < a => self.impulse = true,
            (Pallet::Entry, true) if phi >= a => self.drop(Pallet::Exit),
            (Pallet::Exit, true) if phi <= -a => self.drop(Pallet::Entry),
            _ => {}
        }
    }

    /// The tooth drops off one pallet and is caught by the other.
    fn drop(&mut self, next: Pallet) {
        self.lock += self.step_angle();
        self.pallet = next;
        self.impulse = false;
        self.ticks += 1;
    }

    /// The rule now, given each joint's coordinate `q`.
    pub(crate) fn rule(&self, q: &impl Fn(crate::id::JointId) -> f64) -> Rule {
        let theta = q(self.wheel);
        if !self.impulse {
            return Rule::one(self.wheel.index(), -1.0, self.lock - theta, true);
        }
        let phi = q(self.pendulum);
        let (progress, sign) = match self.pallet {
            Pallet::Entry => (phi + self.lift, 1.0),
            Pallet::Exit => (self.lift - phi, -1.0),
        };
        let zone = 2.0 * self.lift;
        let inside = (0.0..=zone).contains(&progress);
        let c = self.lock + self.gain() * simbiguity_math::clamp_f64(progress, 0.0, zone) - theta;
        let coef = if inside { sign * self.gain() } else { 0.0 };
        Rule::two(
            (self.wheel.index(), -1.0),
            (self.pendulum.index(), coef),
            c,
            true,
        )
    }
}

/// The small-swing period of a pendulum `length` m long under gravity
/// `g` m/s²: `T = 2π·√(L/g)`.
pub fn pendulum_period(length: f64, g: f64) -> f64 {
    TAU * sqrt(length / g)
}

/// Arithmetic–geometric mean of two positive numbers `a` and `b`.
fn agm(mut a: f64, mut b: f64) -> f64 {
    for _ in 0..16 {
        let next_a = 0.5 * (a + b);
        let next_b = sqrt(a * b);
        if abs(next_a - next_b) <= 1e-15 * next_a {
            return next_a;
        }
        a = next_a;
        b = next_b;
    }
    0.5 * (a + b)
}

/// The exact period of a simple pendulum `length` m long under gravity
/// `g` m/s² released from rest at `amplitude_rad` radians:
/// `T = T₀ · (2/π) · K(sin(θ₀/2)) = T₀ / AGM(1, cos(θ₀/2))`.
///
/// Reduces to [`pendulum_period`] as `amplitude_rad → 0`, and diverges to
/// `f64::INFINITY` at `|amplitude_rad| ≥ π` (an inverted pendulum).
pub fn pendulum_period_at_amplitude(length: f64, g: f64, amplitude_rad: f64) -> f64 {
    let t0 = pendulum_period(length, g);
    let theta = abs(amplitude_rad);
    if !theta.is_finite() {
        return f64::NAN;
    }
    if theta >= PI {
        return f64::INFINITY;
    }
    let c = cos(0.5 * theta);
    if c <= 0.0 {
        return f64::INFINITY;
    }
    t0 / agm(1.0, c)
}

/// The length of a pendulum that ticks once a second (a full swing,
/// there and back, in 2 s): `L = g/π²`.
pub fn seconds_pendulum_length(g: f64) -> f64 {
    g / (PI * PI)
}

/// A pendulum clock's movement in a [`World`]: a bob on a hinge, an
/// escape wheel on another, driven by a falling weight, and the
/// escapement between them.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ClockMovement {
    /// The bob's body.
    pub bob: crate::id::BodyId,
    /// The escape wheel's body.
    pub wheel_body: crate::id::BodyId,
    /// The pendulum's hinge.
    pub pendulum: crate::id::JointId,
    /// The escape wheel's hinge.
    pub wheel: crate::id::JointId,
    /// The escapement, in [`World::couplings`].
    pub escapement: crate::id::CouplingId,
}

/// How to build a [`ClockMovement`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ClockDesign {
    /// Where the pendulum hangs from.
    pub pivot: Vec3,
    /// Pivot to the bob's centre, metres.
    pub length: f64,
    /// The bob's mass, kg.
    pub bob_mass: f64,
    /// The bob's radius, m (it is a small solid sphere).
    pub bob_radius: f64,
    /// Pivot friction, as a damper, N·m·s/rad.
    pub pivot_damping: f64,
    /// Teeth on the escape wheel (30 for a seconds clock: one turn a
    /// minute).
    pub teeth: u32,
    /// Half the impulse zone, radians.
    pub lift: f64,
    /// The weight's pull on the wheel: torque, N·m (`m·g·r` for a weight
    /// of `m` kg on a drum of radius `r`).
    pub drive_torque: f64,
    /// Where the pendulum is let go from, radians.
    pub start_angle: f64,
}

impl ClockDesign {
    /// A seconds clock: 1 kg bob on a `g/π²` pendulum, 30-tooth wheel,
    /// a 2° lift, and a weight just strong enough to keep a 4.5° swing
    /// going against a little pivot friction.
    pub fn seconds(pivot: Vec3, g: f64) -> ClockDesign {
        ClockDesign {
            pivot,
            length: seconds_pendulum_length(g),
            bob_mass: 1.0,
            bob_radius: 0.02,
            pivot_damping: 0.01,
            teeth: 30,
            lift: 0.035,
            drive_torque: 0.003,
            start_angle: 0.08,
        }
    }
}

impl ClockMovement {
    /// Adds the movement to `world`: the bob hangs `length` below the
    /// pivot, pulled aside to `start_angle`; the wheel sits beside the
    /// pivot (far enough that the two never touch).
    pub fn build(world: &mut World, d: &ClockDesign) -> Result<ClockMovement, PhysicsError> {
        if !(d.length > 0.0 && d.bob_radius > 0.0 && d.drive_torque >= 0.0) {
            return Err(PhysicsError::InvalidParameter);
        }
        let (s, c) = simbiguity_math::float::sin_cos(d.start_angle);
        let bob_at = d.pivot + Vec3::new(s * d.length, -c * d.length, 0.0);
        let bob = world.add_body(RigidBody::new_sphere(d.bob_mass, d.bob_radius, bob_at)?);
        let wheel_at = d.pivot + Vec3::new(0.4, 0.0, 0.0);
        let wheel_body = world.add_body(RigidBody::new_box(
            0.05,
            Vec3::new(0.03, 0.03, 0.002),
            wheel_at,
        )?);
        let pendulum = world.add_joint(pendulum_hinge(&world.bodies, bob, d)?)?;
        let wheel = world.add_joint(
            Joint::hinge(&world.bodies, None, wheel_body, wheel_at, Vec3::Z)?
                .with_motor(1.0e3, d.drive_torque)?,
        )?;
        let esc = Escapement::new(wheel, pendulum, d.teeth, d.lift)?;
        let escapement = world.add_coupling(Coupling::escapement(esc))?;
        Ok(ClockMovement {
            bob,
            wheel_body,
            pendulum,
            wheel,
            escapement,
        })
    }

    /// Ticks so far.
    pub fn ticks(&self, world: &World) -> u64 {
        world
            .coupling(self.escapement)
            .and_then(Coupling::as_escapement)
            .map_or(0, |e| e.ticks)
    }

    /// The pendulum's angle from straight down, radians.
    pub fn swing(&self, world: &World) -> f64 {
        world.joint_coordinate(self.pendulum)
    }
}

/// The hinge `bob` swings on, about z at the design's pivot, with the
/// pivot's friction as a damper. A hinge measures from where its body
/// stood when it was made; the bob starts pulled aside to `start_angle`,
/// so the hinge's reference is turned back by that much to measure the
/// swing from straight down.
fn pendulum_hinge(
    bodies: &[RigidBody],
    bob: crate::id::BodyId,
    d: &ClockDesign,
) -> Result<Joint, PhysicsError> {
    let mut hang = Joint::hinge(bodies, None, bob, d.pivot, Vec3::Z)?;
    let pulled_aside = simbiguity_math::Quat::from_axis_angle(Vec3::Z, d.start_angle);
    hang.reference = pulled_aside.conjugate() * hang.reference;
    hang.with_spring(0.0, d.pivot_damping, 0.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A seconds pendulum at g = 9.81 m/s² is g/π² = 0.99396 m long, and
    /// that length swings there and back in 2 s.
    #[test]
    fn a_seconds_pendulum_is_just_under_a_metre() {
        let l = seconds_pendulum_length(9.81);
        assert!((l - 0.993_96).abs() < 1e-5, "{l}");
        assert!((pendulum_period(l, 9.81) - 2.0).abs() < 1e-12);
    }

    /// The exact finite-amplitude period reduces to the small-angle formula
    /// as the swing goes to zero and is symmetric in release sign.
    #[test]
    fn pendulum_period_at_amplitude_reduces_to_small_angle_limit() {
        let l = seconds_pendulum_length(9.81);
        let t0 = pendulum_period(l, 9.81);
        assert_eq!(pendulum_period_at_amplitude(l, 9.81, 0.0), t0);
        let tiny = pendulum_period_at_amplitude(l, 9.81, 1e-6);
        assert!((tiny - t0).abs() < 1e-12, "tiny={tiny} vs t0={t0}");
        let small = pendulum_period_at_amplitude(l, 9.81, 5f64.to_radians());
        assert!(small > t0 && (small / t0 - 1.000476).abs() < 1e-5);
        assert_eq!(
            pendulum_period_at_amplitude(l, 9.81, -30f64.to_radians()),
            pendulum_period_at_amplitude(l, 9.81, 30f64.to_radians())
        );
    }

    /// Finite-amplitude period ratios match the elliptic-integral values
    /// `(2/π)·K(sin(θ₀/2))` at 30°, 90° and 150° and grow monotonically.
    #[test]
    fn pendulum_period_at_amplitude_matches_elliptic_integral_ratios() {
        let l = seconds_pendulum_length(9.81);
        let t0 = pendulum_period(l, 9.81);
        let mut prev_ratio = 1.0;
        for (deg, expected_ratio) in [(30.0_f64, 1.01741), (90.0, 1.18034), (150.0, 1.76220)] {
            let ratio = pendulum_period_at_amplitude(l, 9.81, deg.to_radians()) / t0;
            assert!(ratio > prev_ratio, "{deg}° should exceed previous ratio");
            assert!(
                (ratio - expected_ratio).abs() < 1e-5,
                "{deg}°: ratio {ratio:.6} vs {expected_ratio:.5}"
            );
            prev_ratio = ratio;
        }
    }

    /// An inverted release (`|θ₀| ≥ π`) diverges to infinity, while non-finite
    /// amplitudes return `NaN` rather than silently producing a finite period.
    #[test]
    fn pendulum_period_at_amplitude_handles_boundary_and_non_finite_angles() {
        let l = seconds_pendulum_length(9.81);
        assert!(pendulum_period_at_amplitude(l, 9.81, PI).is_infinite());
        assert!(pendulum_period_at_amplitude(l, 9.81, -PI).is_infinite());
        assert!(pendulum_period_at_amplitude(l, 9.81, PI + 0.5).is_infinite());
        assert!(pendulum_period_at_amplitude(l, 9.81, f64::NAN).is_nan());
        assert!(pendulum_period_at_amplitude(l, 9.81, f64::INFINITY).is_nan());
        assert!(pendulum_period_at_amplitude(l, 9.81, f64::NEG_INFINITY).is_nan());
    }

    /// A 30-tooth wheel turns half a tooth (6°) per tick, so 60 ticks
    /// make one turn: one turn a minute, the seconds hand's arbor.
    #[test]
    fn thirty_teeth_turn_once_in_sixty_ticks() {
        let e = Escapement::new(crate::id::JointId(0), crate::id::JointId(1), 30, 0.035).unwrap();
        assert!((60.0 * e.step_angle() - TAU).abs() < 1e-12);
    }

    /// Through one swing out and back the anchor goes locked → impulse →
    /// drop (tick) on the exit pallet, then the same on the entry pallet:
    /// two ticks per full swing, the lock moving on half a tooth each.
    #[test]
    fn a_full_swing_ticks_twice() {
        let mut e =
            Escapement::new(crate::id::JointId(0), crate::id::JointId(1), 30, 0.035).unwrap();
        for phi in [0.08, 0.02, -0.02, -0.08, -0.02, 0.02, 0.08] {
            e.update(phi);
        }
        assert_eq!(e.ticks, 2);
        assert!((e.lock - 2.0 * e.step_angle()).abs() < 1e-12);
        assert_eq!(e.pallet, Pallet::Exit);
    }

    /// A bob let go from 0.08 rad reads 0.08 rad on its hinge at once:
    /// the swing is measured from straight down, not from where it
    /// started.
    #[test]
    fn the_pendulum_reads_its_swing_from_straight_down() {
        let mut w = World::new();
        let d = ClockDesign::seconds(Vec3::new(0.0, 2.0, 0.0), 9.81);
        let clock = ClockMovement::build(&mut w, &d).unwrap();
        assert!((clock.swing(&w) - 0.08).abs() < 1e-9, "{}", clock.swing(&w));
        assert_eq!(
            w.joint(clock.pendulum).unwrap().spring.unwrap().damping,
            0.01
        );
    }

    /// Locked on the exit pallet, the rule holds the wheel at its lock
    /// angle: "θ ≤ lock", one-sided, on the wheel alone.
    #[test]
    fn a_locked_escapement_holds_the_wheel_at_its_lock() {
        let e = Escapement::new(crate::id::JointId(0), crate::id::JointId(1), 30, 0.035).unwrap();
        let rule = e.rule(&|j| {
            if j == crate::id::JointId(0) {
                -0.01
            } else {
                0.08
            }
        });
        assert!(rule.one_sided);
        assert!((rule.c - 0.01).abs() < 1e-15);
        assert_eq!(rule.len, 1);
    }

    /// Half way through the impulse zone on the exit pallet the wheel may
    /// have turned a quarter tooth: lock + gain·lift = π/30 / 2.
    #[test]
    fn mid_impulse_the_wheel_is_free_by_a_quarter_tooth() {
        let mut e =
            Escapement::new(crate::id::JointId(0), crate::id::JointId(1), 30, 0.035).unwrap();
        e.update(0.0);
        assert!(e.impulse);
        // Wheel at 0 and pendulum hanging straight: half way through.
        let rule = e.rule(&|_| 0.0);
        assert!((rule.c - 0.5 * e.step_angle()).abs() < 1e-12);
        assert!((rule.terms[1].1 + e.gain()).abs() < 1e-12);
    }
}
