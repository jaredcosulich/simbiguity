//! The [`World`]'s side of hands: adding a [`Hand`], picking with a look
//! ray, taking hold, and carrying out the queued hand inputs
//! ([`PhysicsInput::Grab`], [`PhysicsInput::MoveHand`],
//! [`PhysicsInput::SetPrecision`], [`PhysicsInput::Release`]) on the fixed
//! clock.

use simbiguity_math::Vec3;

use crate::error::PhysicsError;
use crate::hands::{pick, pick_with_tolerance, Hand, HandSettings, Pick};
use crate::id::{BodyId, HandId};
use crate::joints::JointKind;
use crate::world::{PhysicsInput, World};

impl World {
    /// Adds an empty hand at `at` and returns its [`HandId`].
    pub fn add_hand(&mut self, settings: HandSettings, at: Vec3) -> Result<HandId, PhysicsError> {
        let id = HandId(self.hands.len());
        self.hands.push(Hand::new(settings, at)?);
        Ok(id)
    }

    /// Returns the hand with identifier `id`, if it exists.
    pub fn hand(&self, id: HandId) -> Option<&Hand> {
        self.hands.get(id.index())
    }

    /// Returns mutable access to the hand with identifier `id`, if it exists.
    pub fn hand_mut(&mut self, id: HandId) -> Option<&mut Hand> {
        self.hands.get_mut(id.index())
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
    pub fn grab(&mut self, hand: HandId, body: BodyId, at: Vec3) -> Result<(), PhysicsError> {
        let jointed = self.is_jointed(body);
        self.hands
            .get_mut(hand.index())
            .ok_or(PhysicsError::IndexOutOfBounds)?
            .grab(&mut self.bodies, body, at, jointed)
    }

    /// Whether a joint that lets `body` move (anything but a weld) touches
    /// it. A weld does not count: the walls welded to a box's floor are
    /// one object, and a firm grip on it should still tilt it.
    pub fn is_jointed(&self, body: BodyId) -> bool {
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
                if let Some(h) = self.hands.get_mut(hand.index()) {
                    h.move_to(eye, wanted, turn);
                }
            }
            PhysicsInput::SetPrecision { hand, on, wanted } => {
                if let Some(h) = self.hands.get_mut(hand.index()) {
                    h.set_precision(on, wanted);
                }
            }
            PhysicsInput::Release { hand } => {
                if let Some(h) = self.hands.get_mut(hand.index()) {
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

    use crate::id::{BodyId, HandId};
    use crate::joints::Joint;
    use crate::rigid::RigidBody;
    use crate::world::{PhysicsInput, World};
    use crate::HandSettings;

    /// Two boxes side by side and one hand above them.
    fn two_boxes() -> World {
        let mut w = World::new();
        for x in [0.0, 1.0] {
            w.add_body(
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
        assert_eq!(
            w.add_hand(HandSettings::ONE_HAND, Vec3::ZERO),
            Ok(HandId(0))
        );
        assert_eq!(
            w.add_hand(HandSettings::TWO_HANDS, Vec3::ZERO),
            Ok(HandId(1))
        );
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
        assert!(!w.is_jointed(BodyId(0)));
        let weld = Joint::fixed(&w.bodies, Some(BodyId(0)), BodyId(1)).expect("valid weld");
        w.add_joint(weld).expect("added");
        assert!(
            !w.is_jointed(BodyId(0)) && !w.is_jointed(BodyId(1)),
            "a weld is one object"
        );
        let hinge = Joint::hinge(
            &w.bodies,
            Some(BodyId(0)),
            BodyId(1),
            Vec3::new(0.5, 0.0, 0.0),
            Vec3::Y,
        )
        .expect("valid hinge");
        w.add_joint(hinge).expect("added");
        assert!(w.is_jointed(BodyId(0)), "the hinge's `a` end");
        assert!(w.is_jointed(BodyId(1)), "the hinge's `b` end");
    }

    /// Grabbing a hinged body makes a point-only grip; grabbing a free one
    /// makes a firm grip that also holds its turn.
    #[test]
    fn grab_holds_jointed_bodies_by_the_point_only() {
        let mut w = two_boxes();
        let hinge = Joint::hinge(
            &w.bodies,
            None,
            BodyId(1),
            Vec3::new(1.1, 0.0, 0.0),
            Vec3::Y,
        )
        .expect("valid hinge");
        w.add_joint(hinge).expect("added");
        w.grab(HandId(0), BodyId(1), Vec3::new(1.0, 0.1, 0.0))
            .expect("grabbed");
        assert!(!w.hands[0].grip.expect("held").holds_turn);
        w.grab(HandId(0), BodyId(0), Vec3::new(0.0, 0.1, 0.0))
            .expect("grabbed");
        assert!(w.hands[0].grip.expect("held").holds_turn);
    }

    /// A grab by a hand that does not exist is an index error, not a
    /// panic.
    #[test]
    fn grab_with_a_missing_hand_is_an_error() {
        let mut w = two_boxes();
        assert!(w.grab(HandId(3), BodyId(0), Vec3::ZERO).is_err());
    }

    /// The four hand inputs each reach the hand they name: grab takes
    /// hold, move moves, precision switches on, release lets go.
    #[test]
    fn apply_hand_input_carries_out_each_hand_input() {
        let mut w = two_boxes();
        w.apply_hand_input(PhysicsInput::Grab {
            hand: HandId(0),
            body: BodyId(0),
            at: Vec3::new(0.0, 0.1, 0.0),
        });
        assert_eq!(w.hands[0].grip.map(|g| g.body), Some(BodyId(0)));
        w.apply_hand_input(PhysicsInput::MoveHand {
            hand: HandId(0),
            eye: Vec3::new(0.0, 0.3, 0.0),
            wanted: Vec3::new(0.0, 0.5, 0.0),
            turn: Quat::IDENTITY,
        });
        assert_eq!(w.hands[0].target, Vec3::new(0.0, 0.5, 0.0));
        w.apply_hand_input(PhysicsInput::SetPrecision {
            hand: HandId(0),
            on: true,
            wanted: Vec3::ZERO,
        });
        assert!(w.hands[0].precision.is_some());
        w.apply_hand_input(PhysicsInput::Release { hand: HandId(0) });
        assert!(w.hands[0].grip.is_none());
    }

    /// Inputs for a hand that does not exist, a grab of a missing body,
    /// and non-hand inputs change nothing.
    #[test]
    fn apply_hand_input_ignores_what_it_cannot_do() {
        let mut w = two_boxes();
        let before = w.hands.clone();
        w.apply_hand_input(PhysicsInput::Grab {
            hand: HandId(0),
            body: BodyId(9),
            at: Vec3::ZERO,
        });
        w.apply_hand_input(PhysicsInput::Release { hand: HandId(4) });
        w.apply_hand_input(PhysicsInput::SetPrecision {
            hand: HandId(4),
            on: true,
            wanted: Vec3::ZERO,
        });
        w.apply_hand_input(PhysicsInput::MoveHand {
            hand: HandId(4),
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
            hand: HandId(0),
            body: BodyId(1),
            at: Vec3::new(1.0, 0.1, 0.0),
        });
        assert!(w.hands[0].grip.is_none(), "nothing happens until the step");
        w.step(1.0 / 60.0).expect("stepped");
        assert_eq!(w.hands[0].grip.map(|g| g.body), Some(BodyId(1)));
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
            Some(crate::Pick::Body {
                index: BodyId(0),
                ..
            })
        ));
    }

    /// Typed `hand` and `hand_mut` getters look up live hands and return
    /// `None` for out-of-bounds `HandId` handles.
    #[test]
    fn typed_hand_getters_round_trip_and_check_bounds() {
        let mut w = two_boxes();
        let h = HandId(0);
        assert!(w.hand(h).is_some());
        w.hand_mut(h).unwrap().target = Vec3::new(1.0, 2.0, 3.0);
        assert_eq!(w.hand(h).unwrap().target, Vec3::new(1.0, 2.0, 3.0));
        assert!(w.hand(HandId(99)).is_none());
        assert!(w.hand_mut(HandId(99)).is_none());
    }
}
