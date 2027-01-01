//! Hands: taking hold of a rigid body and moving it with human strength.
//!
//! A [`Hand`] is a point in the world (its *target*) and a way it is
//! turned. Grabbing a body ties a point on that body to the target with a
//! **grip**: a stiff spring and damper in the same sequential-impulse
//! solver as contacts and joints ([`crate::solver`]), not a teleport.
//!
//! - **Strength is a limit on the spring.** The grip pulls with at most
//!   [`HandSettings::max_force`] newtons and twists with at most
//!   [`HandSettings::max_torque`] newton-metres. A book follows the hand
//!   closely; a 25 kg door sags and swings; a 30 kg wardrobe, whose
//!   weight (294 N) is more than a two-handed lift ([`TWO_HAND_LIFT`],
//!   250 N), does not leave the floor at all; it can only be dragged.
//! - **A held weight sags.** A spring of stiffness `k` holding mass `m`
//!   still stretches by `m·g / k` (Hooke's law): 1 kg on the default
//!   2000 N/m grip hangs 4.9 mm below the hand.
//! - **Tilting is turning the hand.** A firm grip also holds the body's
//!   orientation relative to the hand, so turning the hand tilts a box,
//!   and the ball inside it rolls through ordinary contacts.
//! - **Doors are pushed, not twisted.** A body on a joint is held by the
//!   point only, so the hinge decides how it turns and the joint's limits
//!   and springs push back on the hand.
//! - **Precision mode** for fine work: the hand moves a fraction as far
//!   as asked and reaches less far, so a pin can be lined up with a
//!   keyhole. The grip stays a spring, so pushing too hard still slips.
//!
//! Hand moves are [`crate::world::PhysicsInput`]s on the fixed clock, so
//! a recorded playthrough replays bit for bit.

use simbiguity_math::{Quat, Vec3};

use crate::error::PhysicsError;
use crate::id::BodyId;
use crate::rigid::RigidBody;

pub(crate) mod grip;
mod pick;

pub use pick::{pick, pick_with_tolerance, Pick};

/// A comfortable one-handed hold, newtons (about 10 kg). UK HSE manual
/// handling guidance (L23, Appendix 3) puts the two-handed guideline
/// load near the body at 10–25 kg; one hand held out is well under half
/// of that, so 100 N is a fair everyday limit.
pub const ONE_HAND_FORCE: f64 = 100.0;

/// A two-handed lift, newtons (about 25 kg): the HSE guideline weight
/// for a lift close to the waist (L23, 25 kg for men), and close to the
/// NIOSH lifting equation's load constant of 23 kg (Waters et al.,
/// *Ergonomics* 36(7), 1993). Anything heavier than this stays put.
pub const TWO_HAND_LIFT: f64 = 250.0;

/// How hard a wrist can twist a held object, newton-metres. Adult wrist
/// flexion strength is of the order of 10 N·m, so a long plank held at
/// one end droops however hard you try.
pub const WRIST_TORQUE: f64 = 10.0;

/// The default grip stiffness, N/m: 1 kg sags 4.9 mm in the hand.
pub const GRIP_STIFFNESS: f64 = 2000.0;

/// The default twisting stiffness of a firm grip, N·m per radian.
pub const TWIST_STIFFNESS: f64 = 100.0;

/// How far a hand reaches from the eye, metres (a comfortable arm's
/// length in front of the face).
pub const REACH: f64 = 0.7;

/// Reach in precision mode, metres: fine work is done close to the eyes.
pub const PRECISION_REACH: f64 = 0.45;

/// In precision mode the hand moves this fraction of what is asked.
pub const PRECISION_SPEED: f64 = 0.2;

/// How strong and how stiff a hand is. Every number is adjustable by a
/// game (a child's hands, a robot's).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HandSettings {
    /// Grip stiffness `k`, N/m: how far a weight sags (`m·g / k`).
    pub stiffness: f64,
    /// Damping as a fraction of critical (1 = fastest settle, no wobble).
    pub damping_ratio: f64,
    /// Strongest pull, newtons.
    pub max_force: f64,
    /// Twisting stiffness, N·m per radian.
    pub twist_stiffness: f64,
    /// Strongest twist, newton-metres.
    pub max_torque: f64,
    /// Furthest the hand reaches from the eye, metres.
    pub reach: f64,
    /// Reach in precision mode, metres.
    pub precision_reach: f64,
    /// Fraction of each move made in precision mode.
    pub precision_speed: f64,
}

impl HandSettings {
    /// One hand ([`ONE_HAND_FORCE`]).
    pub const ONE_HAND: HandSettings = HandSettings {
        stiffness: GRIP_STIFFNESS,
        damping_ratio: 1.0,
        max_force: ONE_HAND_FORCE,
        twist_stiffness: TWIST_STIFFNESS,
        max_torque: WRIST_TORQUE,
        reach: REACH,
        precision_reach: PRECISION_REACH,
        precision_speed: PRECISION_SPEED,
    };

    /// Both hands together ([`TWO_HAND_LIFT`], twice the wrist torque).
    pub const TWO_HANDS: HandSettings = HandSettings {
        max_force: TWO_HAND_LIFT,
        max_torque: 2.0 * WRIST_TORQUE,
        ..HandSettings::ONE_HAND
    };

    /// Whether every number is finite and positive (damping may be 0,
    /// precision speed at most 1).
    pub fn is_valid(&self) -> bool {
        let pos = |x: f64| x.is_finite() && x > 0.0;
        pos(self.stiffness)
            && self.damping_ratio.is_finite()
            && self.damping_ratio >= 0.0
            && pos(self.max_force)
            && pos(self.twist_stiffness)
            && pos(self.max_torque)
            && pos(self.reach)
            && pos(self.precision_reach)
            && pos(self.precision_speed)
            && self.precision_speed <= 1.0
    }
}

impl Default for HandSettings {
    fn default() -> Self {
        HandSettings::ONE_HAND
    }
}

/// What a hand is holding and where.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Grip {
    /// The body held, in [`crate::World::bodies`].
    pub body: BodyId,
    /// The point held, in the body's own frame.
    pub local_point: Vec3,
    /// The body's orientation relative to the hand's when grabbed.
    pub relative: Quat,
    /// Whether the grip also holds the body's orientation (a firm grip),
    /// or only the point (a hand on a door handle).
    pub holds_turn: bool,
}

/// One hand: where it is, how it is turned, and what it holds.
#[derive(Debug, Clone, PartialEq)]
pub struct Hand {
    /// Strength and stiffness.
    pub settings: HandSettings,
    /// Where the hand is, world metres. A held point is pulled here.
    pub target: Vec3,
    /// How the hand is turned. A firm grip turns the body with it.
    pub turn: Quat,
    /// What it holds, if anything.
    pub grip: Option<Grip>,
    /// Precision mode: where it was switched on, as (asked-for point,
    /// hand target) at that moment.
    pub precision: Option<(Vec3, Vec3)>,
    /// How hard the grip pulled in the last sub-step, as a fraction of
    /// [`HandSettings::max_force`] (1 = straining at its limit).
    pub strain: f64,
}

impl Hand {
    /// An empty hand at `target`, turned like the world.
    pub fn new(settings: HandSettings, target: Vec3) -> Result<Hand, PhysicsError> {
        if !settings.is_valid() || !target.is_finite() {
            return Err(PhysicsError::InvalidParameter);
        }
        Ok(Hand {
            settings,
            target,
            turn: Quat::IDENTITY,
            grip: None,
            precision: None,
            strain: 0.0,
        })
    }

    /// Moves the hand toward `wanted`, seen from `eye`, and turns it to
    /// `turn`. The hand never reaches further than its reach from the
    /// eye; in precision mode it moves only a fraction of the way and
    /// reaches less far.
    pub fn move_to(&mut self, eye: Vec3, wanted: Vec3, turn: Quat) {
        if !eye.is_finite() || !wanted.is_finite() || !turn.is_finite() {
            return;
        }
        let (goal, reach) = self.goal(wanted);
        self.target = clamp_reach(eye, goal, reach);
        self.turn = turn.normalize();
    }

    /// Where the hand heads when the player asks for `wanted`, and how far
    /// it may reach. Normally that is `wanted` itself at full reach; in
    /// precision mode the hand moves only `precision_speed` of the way the
    /// pointer has moved since precision was switched on, and reaches
    /// `precision_reach`.
    pub fn goal(&self, wanted: Vec3) -> (Vec3, f64) {
        match self.precision {
            Some((from, start)) => (
                start + (wanted - from) * self.settings.precision_speed,
                self.settings.precision_reach,
            ),
            None => (wanted, self.settings.reach),
        }
    }

    /// The pointer position that sends the hand to `target`: the inverse
    /// of [`Hand::goal`]. A scripted visitor (a demo preset, a replay)
    /// uses it to steer the hand precisely even in precision mode.
    pub fn pointer_for(&self, target: Vec3) -> Vec3 {
        match self.precision {
            Some((from, start)) => from + (target - start) * (1.0 / self.settings.precision_speed),
            None => target,
        }
    }

    /// Switches precision mode on or off. `wanted` is where the player is
    /// pointing now: from here on, moves are measured from it.
    pub fn set_precision(&mut self, on: bool, wanted: Vec3) {
        self.precision = on.then_some((wanted, self.target));
    }

    /// Takes hold of `bodies[body]` at world point `at`. Kinematic bodies
    /// (moved by script) cannot be held. `jointed` bodies are held by the
    /// point only.
    pub fn grab(
        &mut self,
        bodies: &mut [RigidBody],
        body: BodyId,
        at: Vec3,
        jointed: bool,
    ) -> Result<(), PhysicsError> {
        let b = bodies
            .get_mut(body.index())
            .ok_or(PhysicsError::IndexOutOfBounds)?;
        if b.kinematic || !at.is_finite() {
            return Err(PhysicsError::InvalidParameter);
        }
        b.wake();
        self.grip = Some(Grip {
            body,
            local_point: b.to_local(at),
            relative: self.turn.conjugate() * b.orientation,
            holds_turn: !jointed,
        });
        self.target = at;
        self.strain = 0.0;
        Ok(())
    }

    /// Lets go. The body keeps exactly the velocity it had: nothing is
    /// added or taken away by opening the hand.
    pub fn release(&mut self) -> Option<Grip> {
        self.strain = 0.0;
        self.grip.take()
    }
}

/// `goal`, pulled back to within `reach` of `eye`.
fn clamp_reach(eye: Vec3, goal: Vec3, reach: f64) -> Vec3 {
    eye + (goal - eye).clamp_length(reach)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rigid::Shape;

    fn hand() -> Hand {
        Hand::new(HandSettings::ONE_HAND, Vec3::ZERO).expect("valid hand")
    }

    fn close(a: Vec3, b: Vec3) -> bool {
        (a - b).length() < 1e-12
    }

    /// Both built-in hands are valid, and the two-handed lift is the
    /// stronger: 250 N and twice the wrist torque.
    #[test]
    fn built_in_settings_are_valid() {
        assert!(HandSettings::ONE_HAND.is_valid());
        assert!(HandSettings::TWO_HANDS.is_valid());
        assert_eq!(HandSettings::TWO_HANDS.max_force, 250.0);
        assert_eq!(HandSettings::TWO_HANDS.max_torque, 20.0);
        assert_eq!(HandSettings::default(), HandSettings::ONE_HAND);
    }

    /// A hand with no strength, a NaN stiffness, negative damping or a
    /// precision speed above 1 makes no sense and is refused; zero
    /// damping (a bouncy grip) is allowed.
    #[test]
    fn invalid_settings_are_refused() {
        let base = HandSettings::ONE_HAND;
        for bad in [
            HandSettings {
                max_force: 0.0,
                ..base
            },
            HandSettings {
                stiffness: f64::NAN,
                ..base
            },
            HandSettings {
                damping_ratio: -0.1,
                ..base
            },
            HandSettings {
                precision_speed: 1.5,
                ..base
            },
            HandSettings {
                reach: f64::INFINITY,
                ..base
            },
        ] {
            assert!(!bad.is_valid(), "{bad:?}");
            assert!(Hand::new(bad, Vec3::ZERO).is_err());
        }
        assert!(HandSettings {
            damping_ratio: 0.0,
            ..base
        }
        .is_valid());
    }

    /// A hand cannot start at a NaN position.
    #[test]
    fn new_hand_rejects_a_non_finite_target() {
        let at = Vec3::new(0.0, f64::NAN, 0.0);
        assert!(Hand::new(HandSettings::ONE_HAND, at).is_err());
    }

    /// Within reach, the hand goes exactly where it is asked and turns as
    /// told (normalised).
    #[test]
    fn move_to_within_reach_goes_where_asked() {
        let mut h = hand();
        let turn = Quat::from_axis_angle(Vec3::Z, 0.3);
        h.move_to(Vec3::ZERO, Vec3::new(0.3, 0.4, 0.0), turn);
        assert!(close(h.target, Vec3::new(0.3, 0.4, 0.0)));
        assert!((h.turn.dot(turn) - 1.0).abs() < 1e-12);
    }

    /// Asking for a point 5 m away (a 3-4-5 direction) stops the hand at
    /// arm's length, 0.7 m, along the same line: (0.42, 0.56, 0).
    #[test]
    fn move_to_is_clamped_to_reach() {
        let mut h = hand();
        h.move_to(Vec3::ZERO, Vec3::new(3.0, 4.0, 0.0), Quat::IDENTITY);
        assert!(close(h.target, Vec3::new(0.42, 0.56, 0.0)));
    }

    /// A NaN anywhere in a move is ignored: the hand stays put rather than
    /// poisoning the simulation.
    #[test]
    fn move_to_ignores_non_finite_input() {
        let mut h = hand();
        let nan = Vec3::new(f64::NAN, 0.0, 0.0);
        h.move_to(nan, Vec3::X * 0.1, Quat::IDENTITY);
        h.move_to(Vec3::ZERO, nan, Quat::IDENTITY);
        h.move_to(
            Vec3::ZERO,
            Vec3::X * 0.1,
            Quat::new(f64::NAN, 0.0, 0.0, 0.0),
        );
        assert_eq!(h.target, Vec3::ZERO);
        assert_eq!(h.turn, Quat::IDENTITY);
    }

    /// Normally the goal is the pointer itself at full reach.
    #[test]
    fn goal_without_precision_is_the_pointer() {
        let h = hand();
        assert_eq!(
            h.goal(Vec3::new(0.1, 0.2, 0.3)),
            (Vec3::new(0.1, 0.2, 0.3), REACH)
        );
    }

    /// In precision mode, moving the pointer 10 cm moves the hand only
    /// 0.2 × 10 = 2 cm from where it was when precision began, and the
    /// reach shrinks to 0.45 m.
    #[test]
    fn goal_in_precision_mode_moves_a_fraction() {
        let mut h = hand();
        h.target = Vec3::new(0.0, 0.5, 0.0);
        h.set_precision(true, Vec3::new(1.0, 1.0, 1.0));
        let (goal, reach) = h.goal(Vec3::new(1.1, 1.0, 1.0));
        assert!(close(goal, Vec3::new(0.02, 0.5, 0.0)));
        assert_eq!(reach, PRECISION_REACH);
    }

    /// `pointer_for` undoes `goal`: the pointer it gives sends the hand
    /// exactly to the target, with precision on or off.
    #[test]
    fn pointer_for_is_the_inverse_of_goal() {
        let mut h = hand();
        let target = Vec3::new(0.05, 0.3, -0.1);
        assert!(close(h.goal(h.pointer_for(target)).0, target));
        h.target = Vec3::new(0.0, 0.2, 0.0);
        h.set_precision(true, Vec3::new(2.0, 0.0, 0.0));
        assert!(close(h.goal(h.pointer_for(target)).0, target));
        assert!(close(h.pointer_for(h.target), Vec3::new(2.0, 0.0, 0.0)));
    }

    /// Switching precision off forgets where it started: moves are whole
    /// again.
    #[test]
    fn set_precision_off_restores_full_moves() {
        let mut h = hand();
        h.set_precision(true, Vec3::ZERO);
        h.set_precision(false, Vec3::ZERO);
        assert!(h.precision.is_none());
        assert_eq!(h.goal(Vec3::X * 0.1).0, Vec3::X * 0.1);
    }

    /// Grabbing records the held point in the body's own frame, moves the
    /// hand to it, wakes the body and clears the strain.
    #[test]
    fn grab_records_the_local_point_and_wakes_the_body() {
        let mut bodies = alloc::vec![RigidBody::new_box(
            1.0,
            Vec3::new(0.1, 0.1, 0.1),
            Vec3::new(1.0, 0.0, 0.0)
        )
        .expect("valid box")];
        bodies[0].sleeping = true;
        let mut h = hand();
        h.strain = 0.4;
        h.grab(&mut bodies, BodyId(0), Vec3::new(1.0, 0.1, 0.0), false)
            .expect("grabbed");
        let g = h.grip.expect("held");
        assert!(close(g.local_point, Vec3::new(0.0, 0.1, 0.0)));
        assert!(g.holds_turn);
        assert_eq!(h.target, Vec3::new(1.0, 0.1, 0.0));
        assert_eq!(h.strain, 0.0);
        assert!(!bodies[0].sleeping);
    }

    /// A kinematic body (moved by script, like the fixed table) cannot be
    /// held, a missing body is an index error, and a NaN point is refused.
    #[test]
    fn grab_refuses_kinematic_missing_and_nan() {
        let table = RigidBody::new_kinematic(
            Shape::Box {
                half_extents: Vec3::new(0.5, 0.1, 0.5),
            },
            Vec3::ZERO,
        )
        .expect("valid table");
        let mut bodies = alloc::vec![table];
        let mut h = hand();
        assert_eq!(
            h.grab(&mut bodies, BodyId(0), Vec3::ZERO, false),
            Err(PhysicsError::InvalidParameter)
        );
        assert_eq!(
            h.grab(&mut bodies, BodyId(3), Vec3::ZERO, false),
            Err(PhysicsError::IndexOutOfBounds)
        );
        bodies[0].kinematic = false;
        let nan = Vec3::new(f64::NAN, 0.0, 0.0);
        assert!(h.grab(&mut bodies, BodyId(0), nan, false).is_err());
        assert!(h.grip.is_none());
    }

    /// Releasing hands back what was held and empties the hand; releasing
    /// an empty hand gives nothing.
    #[test]
    fn release_returns_the_grip_and_empties_the_hand() {
        let mut bodies = alloc::vec![
            RigidBody::new_box(1.0, Vec3::new(0.1, 0.1, 0.1), Vec3::ZERO).expect("valid box")
        ];
        let mut h = hand();
        h.grab(&mut bodies, BodyId(0), Vec3::ZERO, true)
            .expect("grabbed");
        h.strain = 0.9;
        assert_eq!(h.release().map(|g| g.body), Some(BodyId(0)));
        assert!(h.grip.is_none());
        assert_eq!(h.strain, 0.0);
        assert_eq!(h.release(), None);
    }

    /// `clamp_reach` measures from the eye, not the origin.
    #[test]
    fn clamp_reach_measures_from_the_eye() {
        let eye = Vec3::new(10.0, 0.0, 0.0);
        assert!(close(
            clamp_reach(eye, Vec3::new(12.0, 0.0, 0.0), 0.5),
            Vec3::new(10.5, 0.0, 0.0)
        ));
        assert!(close(
            clamp_reach(eye, Vec3::new(10.2, 0.0, 0.0), 0.5),
            Vec3::new(10.2, 0.0, 0.0)
        ));
    }
}
