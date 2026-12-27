//! The [`World`]'s side of hands: adding a [`Hand`], picking with a look
//! ray, taking hold, and carrying out the queued hand inputs
//! ([`PhysicsInput::Grab`], [`PhysicsInput::MoveHand`],
//! [`PhysicsInput::SetPrecision`], [`PhysicsInput::Release`]) on the fixed
//! clock.

use simbiguity_math::Vec3;

use crate::error::PhysicsError;
use crate::hands::{pick, pick_with_tolerance, Hand, HandSettings, Pick};
use crate::joints::JointKind;
use crate::world::{PhysicsInput, World};

impl World {
    /// Adds an empty hand at `at` and returns its index in
    /// [`World::hands`].
    pub fn add_hand(&mut self, settings: HandSettings, at: Vec3) -> Result<usize, PhysicsError> {
        self.hands.push(Hand::new(settings, at)?);
        Ok(self.hands.len() - 1)
    }

    /// The first body or wall a look ray from `origin` along `dir` touches
    /// within `max_distance` metres (see [`crate::hands::pick`]).
    pub fn pick(&self, origin: Vec3, dir: Vec3, max_distance: f64) -> Option<Pick> {
        pick(&self.bodies, &self.statics, origin, dir, max_distance)
    }

    /// Like [`World::pick`], accepting an angular `tolerance` (radians)
    /// around movable bodies (see [`crate::hands::pick_with_tolerance`]).
    pub fn pick_with_tolerance(
        &self,
        origin: Vec3,
        dir: Vec3,
        max_distance: f64,
        tolerance: f64,
    ) -> Option<Pick> {
        pick_with_tolerance(
            &self.bodies,
            &self.statics,
            origin,
            dir,
            max_distance,
            tolerance,
        )
    }

    /// Hand `hand` takes hold of body `body` at world point `at` now. A
    /// body on a moving joint (a door's hinge, a drawer's slider) is held
    /// by the point only, so its joint decides how it turns.
    pub fn grab(&mut self, hand: usize, body: usize, at: Vec3) -> Result<(), PhysicsError> {
        let jointed = self.is_jointed(body);
        self.hands
            .get_mut(hand)
            .ok_or(PhysicsError::IndexOutOfBounds)?
            .grab(&mut self.bodies, body, at, jointed)
    }

    /// Whether a joint that lets `body` move (anything but a weld) touches
    /// it. A weld does not count: the walls welded to a box's floor are
    /// one object, and a firm grip on it should still tilt it.
    pub fn is_jointed(&self, body: usize) -> bool {
        self.joints
            .iter()
            .any(|j| j.kind != JointKind::Fixed && (j.b == body || j.a == Some(body)))
    }

    /// Carries out one queued hand input. Inputs naming a hand that does
    /// not exist, or a grab of something that cannot be held (a missing
    /// or kinematic body), are a hand closing on nothing: ignored. Any
    /// other input is not a hand's and is ignored here too.
    pub(crate) fn apply_hand_input(&mut self, input: PhysicsInput) {
        match input {
            PhysicsInput::Grab { hand, body, at } => {
                let _ = self.grab(hand, body, at);
            }
            PhysicsInput::MoveHand {
                hand,
                eye,
                wanted,
                turn,
            } => {
                if let Some(h) = self.hands.get_mut(hand) {
                    h.move_to(eye, wanted, turn);
                }
            }
            PhysicsInput::SetPrecision { hand, on, wanted } => {
                if let Some(h) = self.hands.get_mut(hand) {
                    h.set_precision(on, wanted);
                }
            }
            PhysicsInput::Release { hand } => {
                if let Some(h) = self.hands.get_mut(hand) {
                    h.release();
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use simbiguity_math::{Quat, Vec3};

    use crate::joints::Joint;
    use crate::rigid::RigidBody;
    use crate::world::{PhysicsInput, World};
    use crate::HandSettings;

    /// Two boxes side by side and one hand above them.
    fn two_boxes() -> World {
        let mut w = World::new();
        for x in [0.0, 1.0] {
            w.bodies.push(
                RigidBody::new_box(1.0, Vec3::new(0.1, 0.1, 0.1), Vec3::new(x, 0.0, 0.0))
                    .expect("valid box"),
            );
        }
        w.add_hand(HandSettings::ONE_HAND, Vec3::new(0.0, 0.5, 0.0))
            .expect("valid hand");
        w
    }

    /// `add_hand` returns each new hand's index in order, and refuses
    /// settings that make no sense (a zero-strength hand).
    #[test]
    fn add_hand_returns_indices_and_rejects_bad_settings() {
        let mut w = World::new();
        assert_eq!(w.add_hand(HandSettings::ONE_HAND, Vec3::ZERO), Ok(0));
        assert_eq!(w.add_hand(HandSettings::TWO_HANDS, Vec3::ZERO), Ok(1));
        let weak = HandSettings {
            max_force: 0.0,
            ..HandSettings::ONE_HAND
        };
        assert!(w.add_hand(weak, Vec3::ZERO).is_err());
        assert_eq!(w.hands.len(), 2);
    }

    /// A hinge makes a body "jointed" (held by the point only), from
    /// either end of the joint; a weld does not, and an unjoined body is
    /// free.
    #[test]
    fn is_jointed_counts_moving_joints_not_welds() {
        let mut w = two_boxes();
        assert!(!w.is_jointed(0));
        let weld = Joint::fixed(&w.bodies, Some(0), 1).expect("valid weld");
        w.add_joint(weld).expect("added");
        assert!(!w.is_jointed(0) && !w.is_jointed(1), "a weld is one object");
        let hinge = Joint::hinge(&w.bodies, Some(0), 1, Vec3::new(0.5, 0.0, 0.0), Vec3::Y)
            .expect("valid hinge");
        w.add_joint(hinge).expect("added");
        assert!(w.is_jointed(0), "the hinge's `a` end");
        assert!(w.is_jointed(1), "the hinge's `b` end");
    }

    /// Grabbing a hinged body makes a point-only grip; grabbing a free one
    /// makes a firm grip that also holds its turn.
    #[test]
    fn grab_holds_jointed_bodies_by_the_point_only() {
        let mut w = two_boxes();
        let hinge = Joint::hinge(&w.bodies, None, 1, Vec3::new(1.1, 0.0, 0.0), Vec3::Y)
            .expect("valid hinge");
        w.add_joint(hinge).expect("added");
        w.grab(0, 1, Vec3::new(1.0, 0.1, 0.0)).expect("grabbed");
        assert!(!w.hands[0].grip.expect("held").holds_turn);
        w.grab(0, 0, Vec3::new(0.0, 0.1, 0.0)).expect("grabbed");
        assert!(w.hands[0].grip.expect("held").holds_turn);
    }

    /// A grab by a hand that does not exist is an index error, not a
    /// panic.
    #[test]
    fn grab_with_a_missing_hand_is_an_error() {
        let mut w = two_boxes();
        assert!(w.grab(3, 0, Vec3::ZERO).is_err());
    }

    /// The four hand inputs each reach the hand they name: grab takes
    /// hold, move moves, precision switches on, release lets go.
    #[test]
    fn apply_hand_input_carries_out_each_hand_input() {
        let mut w = two_boxes();
        w.apply_hand_input(PhysicsInput::Grab {
            hand: 0,
            body: 0,
            at: Vec3::new(0.0, 0.1, 0.0),
        });
        assert_eq!(w.hands[0].grip.map(|g| g.body), Some(0));
        w.apply_hand_input(PhysicsInput::MoveHand {
            hand: 0,
            eye: Vec3::new(0.0, 0.3, 0.0),
            wanted: Vec3::new(0.0, 0.5, 0.0),
            turn: Quat::IDENTITY,
        });
        assert_eq!(w.hands[0].target, Vec3::new(0.0, 0.5, 0.0));
        w.apply_hand_input(PhysicsInput::SetPrecision {
            hand: 0,
            on: true,
            wanted: Vec3::ZERO,
        });
        assert!(w.hands[0].precision.is_some());
        w.apply_hand_input(PhysicsInput::Release { hand: 0 });
        assert!(w.hands[0].grip.is_none());
    }

    /// Inputs for a hand that does not exist, a grab of a missing body,
    /// and non-hand inputs change nothing.
    #[test]
    fn apply_hand_input_ignores_what_it_cannot_do() {
        let mut w = two_boxes();
        let before = w.hands.clone();
        w.apply_hand_input(PhysicsInput::Grab {
            hand: 0,
            body: 9,
            at: Vec3::ZERO,
        });
        w.apply_hand_input(PhysicsInput::Release { hand: 4 });
        w.apply_hand_input(PhysicsInput::SetPrecision {
            hand: 4,
            on: true,
            wanted: Vec3::ZERO,
        });
        w.apply_hand_input(PhysicsInput::MoveHand {
            hand: 4,
            eye: Vec3::ZERO,
            wanted: Vec3::X,
            turn: Quat::IDENTITY,
        });
        w.apply_hand_input(PhysicsInput::SetGravity {
            acceleration: Vec3::ZERO,
        });
        assert_eq!(w.hands, before);
    }

    /// Queued hand inputs go through `process_inputs` on the fixed clock:
    /// after one step, the queued grab has taken hold.
    #[test]
    fn queued_grab_takes_hold_on_the_next_step() {
        let mut w = two_boxes();
        w.apply(PhysicsInput::Grab {
            hand: 0,
            body: 1,
            at: Vec3::new(1.0, 0.1, 0.0),
        });
        assert!(w.hands[0].grip.is_none(), "nothing happens until the step");
        w.step(1.0 / 60.0).expect("stepped");
        assert_eq!(w.hands[0].grip.map(|g| g.body), Some(1));
    }

    /// `World::pick_with_tolerance` catches a movable body just outside an
    /// exact look ray when angular tolerance covers the offset.
    #[test]
    fn world_pick_with_tolerance_catches_near_miss() {
        let w = two_boxes();
        let eye = Vec3::new(0.0, 0.0, 2.0);
        let miss = Vec3::new(0.115, 0.0, -2.0);
        assert_eq!(w.pick(eye, miss, 5.0), None);
        assert!(matches!(
            w.pick_with_tolerance(eye, miss, 5.0, 0.02),
            Some(crate::Pick::Body { index: 0, .. })
        ));
    }
}
