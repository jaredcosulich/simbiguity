//! Hands: the acceptance table of the hands plan. Every scene steps a
//! whole [`World`] at 60 Hz, the rate the demos use, moving the hand only
//! through queued [`PhysicsInput`]s, exactly as a player would, and checks
//! the answer against one worked out by hand.

extern crate std;

use simbiguity_math::{Quat, Vec3};

use crate::constraints::Ground;
use crate::hands::{HandSettings, GRIP_STIFFNESS};
use crate::id::{BodyId, HandId};
use crate::joints::Joint;
use crate::rigid::RigidBody;
use crate::world::{PhysicsInput, World};

/// The demos' fixed step.
const DT: f64 = 1.0 / 60.0;
/// Steps in one simulated second.
const SECOND: usize = 60;
/// Standard gravity, m/s².
const G: f64 = 9.81;

fn world_with_gravity() -> World {
    let mut w = World::new();
    w.gravity.acceleration = Vec3::new(0.0, -G, 0.0);
    w
}

fn run(w: &mut World, steps: usize) {
    for _ in 0..steps {
        w.step(DT).expect("a valid step");
    }
}

/// Moves hand 0 in a straight line from where it is to `to`, turned
/// `turn`, over `steps` fixed steps, as a steady hand would.
fn glide(w: &mut World, to: Vec3, turn: Quat, steps: usize) {
    let from = w.hands[0].target;
    for k in 1..=steps {
        let wanted = from + (to - from) * (k as f64 / steps as f64);
        w.apply(PhysicsInput::MoveHand {
            hand: HandId(0),
            eye: wanted,
            wanted,
            turn,
        });
        run(w, 1);
    }
}

/// A 1 kg box (20 cm cube) floating at `at`, held at its centre by one
/// hand.
fn held_box(mass: f64, at: Vec3, settings: HandSettings) -> World {
    let mut w = world_with_gravity();
    let body =
        w.add_body(RigidBody::new_box(mass, Vec3::new(0.1, 0.1, 0.1), at).expect("a valid box"));
    let hand = w.add_hand(settings, at).expect("a valid hand");
    w.grab(hand, body, at).expect("grabbed");
    w
}

/// Hooke's law in the hand: a spring of k = 2000 N/m holding 1 kg still
/// stretches by m·g/k = 9.81/2000 = 4.905 mm, so the book hangs that far
/// below the hand. Acceptance: 4.9 mm ± 0.1 mm.
#[test]
fn held_kilogram_sags_by_weight_over_stiffness() {
    let at = Vec3::new(0.0, 1.0, 0.0);
    let mut w = held_box(1.0, at, HandSettings::ONE_HAND);
    run(&mut w, 3 * SECOND);
    let sag_mm = (at.y - w.bodies[0].position.y) * 1000.0;
    assert!((sag_mm - 4.9).abs() <= 0.1, "sag {sag_mm} mm");
    let expected_mm = 1.0 * G / GRIP_STIFFNESS * 1000.0;
    assert!(
        (sag_mm - expected_mm).abs() < 0.05,
        "sag {sag_mm} mm, expected {expected_mm} mm"
    );
    let strain = w.hands[0].strain;
    assert!(
        (strain - G / 100.0).abs() < 1e-3,
        "9.81 N of a 100 N hand, got {strain}"
    );
}

/// A 30 kg wardrobe weighs 294 N, more than a 250 N two-handed lift:
/// pulling straight up on it for a second, it does not leave the floor.
/// Acceptance: 0 m of lift, ± 1 mm.
#[test]
fn hand_cannot_lift_beyond_its_force_limit() {
    let mut w = world_with_gravity();
    w.ground = Some(Ground {
        y: 0.0,
        restitution: 0.1,
        friction: 0.5,
    });
    let at = Vec3::new(0.0, 0.9, 0.0);
    w.bodies
        .push(RigidBody::new_box(30.0, Vec3::new(0.35, 0.9, 0.25), at).expect("a valid wardrobe"));
    w.add_hand(HandSettings::TWO_HANDS, Vec3::ZERO)
        .expect("a valid hand");
    run(&mut w, SECOND / 2);
    let rest = w.bodies[0].position.y;
    let top = Vec3::new(0.0, 1.8, 0.0);
    w.grab(HandId(0), BodyId(0), top).expect("grabbed");
    glide(
        &mut w,
        top + Vec3::new(0.0, 0.4, 0.0),
        Quat::IDENTITY,
        SECOND,
    );
    let rise = w.bodies[0].position.y - rest;
    assert!(rise.abs() <= 1e-3, "rose {rise} m");
    assert!(rise < 1e-4, "not even a tenth of a millimetre: {rise} m");
    assert!(w.hands[0].strain > 0.99, "straining at the limit");
}

/// The same pull on a 10 kg box (98 N, under 250 N) lifts it: strength,
/// not the grip, decided the wardrobe.
#[test]
fn light_enough_is_lifted() {
    let mut w = held_box(10.0, Vec3::new(0.0, 0.5, 0.0), HandSettings::TWO_HANDS);
    glide(&mut w, Vec3::new(0.0, 0.9, 0.0), Quat::IDENTITY, SECOND);
    run(&mut w, SECOND);
    let sag = 10.0 * G / GRIP_STIFFNESS;
    let y = w.bodies[0].position.y;
    assert!((y - (0.9 - sag)).abs() < 1e-3, "box at {y} m");
}

/// A firm grip holds the body's turn: turning the hand 15° about z
/// tilts a box held at its centre by the same 15°.
#[test]
fn turning_the_hand_tilts_what_it_holds() {
    let at = Vec3::new(0.0, 1.0, 0.0);
    let mut w = held_box(1.0, at, HandSettings::ONE_HAND);
    let tilt = Quat::from_axis_angle(Vec3::Z, 15f64.to_radians());
    glide(&mut w, at, tilt, SECOND / 2);
    run(&mut w, SECOND);
    let q = w.bodies[0].orientation;
    let angle = 2.0 * q.xyz().length().atan2(q.w.abs());
    assert!(
        (angle.to_degrees() - 15.0).abs() < 0.5,
        "tilted {}°",
        angle.to_degrees()
    );
    assert!(q.z * q.w > 0.0, "about +z");
}

/// A tray 2 m long held level at its middle, a 0.2 kg ball (3 cm radius)
/// resting on it. Turning the hand 15° tilts the tray and the ball rolls
/// downhill through ordinary contacts. A solid ball rolling down a 15°
/// slope accelerates at (5/7)·g·sin 15° ≈ 1.8 m/s², so in one second it
/// goes well past the required 0.1 m. Acceptance: ≥ 0.1 m.
#[test]
fn tilting_a_box_rolls_the_ball_inside() {
    let at = Vec3::new(0.0, 1.0, 0.0);
    let mut w = world_with_gravity();
    w.bodies
        .push(RigidBody::new_box(2.0, Vec3::new(1.0, 0.01, 0.15), at).expect("a valid tray"));
    let ball_at = at + Vec3::new(0.0, 0.01 + 0.03, 0.0);
    w.bodies
        .push(RigidBody::new_sphere(0.2, 0.03, ball_at).expect("a valid ball"));
    w.add_hand(HandSettings::TWO_HANDS, at)
        .expect("a valid hand");
    w.grab(HandId(0), BodyId(0), at).expect("grabbed");
    run(&mut w, SECOND / 2);
    let start = w.bodies[0].to_local(w.bodies[1].position).x;
    let tilt = Quat::from_axis_angle(Vec3::Z, 15f64.to_radians());
    glide(&mut w, at, tilt, SECOND / 4);
    run(&mut w, SECOND - SECOND / 4);
    let travel = (w.bodies[0].to_local(w.bodies[1].position).x - start).abs();
    assert!(travel >= 0.1, "ball rolled {travel} m");
    assert!(travel < 1.0, "and is still on the 2 m tray: {travel} m");
}

/// A 20 kg door 0.9 m wide on a vertical hinge, with stops at 0 and
/// 1.5 rad, held at its handle by a hand of `force` newtons that is then
/// pulled `dz` metres along z. Returns the door's angle in degrees.
fn door_after_pull(force: f64, dz: f64) -> f64 {
    let mut w = world_with_gravity();
    let door = w.add_body(
        RigidBody::new_box(20.0, Vec3::new(0.45, 1.0, 0.02), Vec3::new(0.45, 1.0, 0.0))
            .expect("a valid door"),
    );
    let hinge = Joint::hinge(&w.bodies, None, door, Vec3::new(0.0, 1.0, 0.0), Vec3::Y)
        .expect("a valid hinge")
        .with_limit(0.0, 1.5)
        .expect("a valid limit");
    w.add_joint(hinge).expect("added");
    let handle = Vec3::new(0.8, 1.0, 0.02);
    let settings = HandSettings {
        max_force: force,
        ..HandSettings::TWO_HANDS
    };
    let hand = w.add_hand(settings, handle).expect("a valid hand");
    w.grab(hand, door, handle).expect("grabbed");
    assert!(
        !w.hands[0].grip.expect("held").holds_turn,
        "point-only grip"
    );
    glide(
        &mut w,
        handle + Vec3::new(0.0, 0.0, dz),
        Quat::IDENTITY,
        SECOND / 2,
    );
    run(&mut w, SECOND / 2);
    w.joints[0].coordinate(&w.bodies).to_degrees()
}

/// A door shut against its stop, pushed at the handle with 200 N into
/// that stop, stays shut: the joint's limit wins over the hand because
/// the solver sees the hand first and the limit after. Acceptance:
/// ≤ 0.5°.
#[test]
fn door_pushed_against_a_closed_limit_stays_shut() {
    let angle = door_after_pull(200.0, 0.5);
    assert!(angle.abs() <= 0.5, "door at {angle}°");
}

/// The same 200 N pulled the other way swings the door open: the stop,
/// not weakness, held it shut above.
#[test]
fn door_pulled_away_from_its_stop_opens() {
    let angle = door_after_pull(200.0, -0.5);
    assert!(angle > 10.0, "door at {angle}°");
}

/// Opening the hand adds nothing: a box being carried sideways at speed,
/// released, keeps exactly the velocity it had (with no gravity or
/// contact to change it). Acceptance: change 0 ± 1e-9.
#[test]
fn released_body_keeps_its_velocity() {
    let at = Vec3::new(0.0, 1.0, 0.0);
    let mut w = held_box(1.0, at, HandSettings::ONE_HAND);
    w.gravity.acceleration = Vec3::ZERO;
    glide(
        &mut w,
        at + Vec3::new(0.5, 0.0, 0.0),
        Quat::IDENTITY,
        SECOND / 2,
    );
    let v = w.bodies[0].linear_velocity;
    let spin = w.bodies[0].angular_velocity;
    assert!(v.length() > 0.1, "moving when let go");
    w.apply(PhysicsInput::Release { hand: HandId(0) });
    run(&mut w, 1);
    let dp = (w.bodies[0].linear_velocity - v).length() * w.bodies[0].mass;
    assert!(dp <= 1e-9, "momentum changed by {dp} kg·m/s");
    assert_eq!(w.bodies[0].linear_velocity, v);
    assert_eq!(w.bodies[0].angular_velocity, spin);
}

/// `step_held_bodies` with no hands is exactly `step_bodies`; with a hand
/// holding a 1 kg box against gravity, the box hangs from the hand
/// instead of falling.
#[test]
fn step_held_bodies_holds_what_the_hands_grip() {
    use crate::solver::{step_bodies, step_held_bodies, ContactCache, RigidSettings};
    let at = Vec3::new(0.0, 1.0, 0.0);
    let falling = || {
        let mut b = RigidBody::new_box(1.0, Vec3::new(0.1, 0.1, 0.1), at).expect("a valid box");
        b.force = Vec3::new(0.0, -G, 0.0);
        alloc::vec![b]
    };
    let settings = RigidSettings::default();
    let (mut a, mut b) = (falling(), falling());
    let (mut ca, mut cb) = (ContactCache::default(), ContactCache::default());
    step_bodies(&mut a, &[], None, DT, &settings, &mut ca, &mut []);
    step_held_bodies(&mut b, &[], None, DT, &settings, &mut cb, &mut [], &mut []);
    assert_eq!(a[0].position, b[0].position, "no hands: identical step");

    let mut held = falling();
    let mut hands =
        alloc::vec![crate::hands::Hand::new(HandSettings::ONE_HAND, at).expect("a valid hand")];
    hands[0]
        .grab(&mut held, BodyId(0), at, false)
        .expect("grabbed");
    let mut cache = ContactCache::default();
    for _ in 0..SECOND {
        for b in held.iter_mut() {
            b.force = Vec3::new(0.0, -G, 0.0);
        }
        step_held_bodies(
            &mut held,
            &[],
            None,
            DT,
            &settings,
            &mut cache,
            &mut [],
            &mut hands,
        );
    }
    let drop = at.y - held[0].position.y;
    assert!(drop < 0.01, "hangs within a centimetre: dropped {drop} m");
    assert!(hands[0].strain > 0.0, "the hand felt the weight");
}

/// A body held still never falls asleep in the hand, even with sleeping
/// switched on: the hand could move at any moment.
#[test]
fn a_held_body_never_sleeps() {
    let mut w = held_box(1.0, Vec3::new(0.0, 1.0, 0.0), HandSettings::ONE_HAND);
    w.rigid.sleep = true;
    run(&mut w, 5 * SECOND);
    assert!(!w.bodies[0].sleeping);
}

/// Precision mode for fine work: with precision on, asking the hand to
/// move 10 cm moves the held box only 2 cm (0.2 of the way).
#[test]
fn precision_mode_moves_the_held_body_a_fraction() {
    let at = Vec3::new(0.0, 1.0, 0.0);
    let mut w = held_box(1.0, at, HandSettings::ONE_HAND);
    w.gravity.acceleration = Vec3::ZERO;
    w.apply(PhysicsInput::SetPrecision {
        hand: HandId(0),
        on: true,
        wanted: at,
    });
    w.apply(PhysicsInput::MoveHand {
        hand: HandId(0),
        eye: at,
        wanted: at + Vec3::new(0.1, 0.0, 0.0),
        turn: Quat::IDENTITY,
    });
    run(&mut w, 2 * SECOND);
    let moved = w.bodies[0].position.x - at.x;
    assert!((moved - 0.02).abs() < 1e-4, "moved {moved} m");
}

/// Deterministic: the same moves at the same steps give bit-identical
/// bodies, so a recorded playthrough replays exactly.
#[test]
fn the_same_moves_replay_bit_for_bit() {
    let play = || {
        let at = Vec3::new(0.0, 1.0, 0.0);
        let mut w = held_box(1.0, at, HandSettings::ONE_HAND);
        let tilt = Quat::from_axis_angle(Vec3::X, 0.2);
        glide(&mut w, at + Vec3::new(0.2, 0.3, 0.0), tilt, SECOND);
        (
            w.bodies[0].position,
            w.bodies[0].orientation,
            w.hands[0].strain,
        )
    };
    assert_eq!(play(), play());
}

/// Advisory real-time budget: one fixed-step solve of a held body's 6-DOF
/// grab constraint stays within `<= 0.05 ms` per held body on native
/// (raw per-step p99 measured via `FramePacingStats::record`, isolated
/// under `#[ignore = "realtime_budget"]` for serial execution). Exercises
/// both linear pull under gravity and angular twist while gliding and
/// tilting a 1 kg box.
#[test]
#[ignore = "realtime_budget"]
fn grab_constraint_cost() {
    const BUDGET_MS: f64 = 0.05;
    const STEPS: usize = 240;

    let at = Vec3::new(0.0, 1.0, 0.0);
    let mut w = held_box(1.0, at, HandSettings::ONE_HAND);
    // Warm up caches on the first step before sampling individual steps.
    w.step(DT).expect("a valid step");

    let stats = simbiguity_core::timing::FramePacingStats::record(STEPS, |frame| {
        let phase = (frame + 1) as f64 / STEPS as f64;
        let wanted = at + Vec3::new(0.15 * phase, 0.05 * phase, 0.0);
        let turn = Quat::from_axis_angle(Vec3::Z, 0.25 * phase);
        w.apply(PhysicsInput::MoveHand {
            hand: HandId(0),
            eye: wanted,
            wanted,
            turn,
        });
        w.step(DT).expect("a valid step");
    });
    std::eprintln!("{}", stats.summary("grab_constraint_cost"));

    assert!(!w.bodies[0].sleeping, "held body stays awake");
    assert!(
        w.bodies[0].position.is_finite(),
        "held body position is finite"
    );
    assert!(w.hands[0].strain > 0.0, "hand feels the weight");
    let expected = at + Vec3::new(0.15, 0.05, 0.0);
    assert!(
        (w.bodies[0].position - expected).length() < 0.02,
        "body followed hand to {:?}, expected near {expected:?}",
        w.bodies[0].position,
    );

    stats
        .check_budget(BUDGET_MS, false, "grab_constraint_cost")
        .unwrap_or_else(|e| panic!("{e}"));
    if cfg!(not(coverage)) {
        assert!(
            stats.p99_ms <= 0.05,
            "{} exceeded {BUDGET_MS:.3} ms p99 budget",
            stats.summary("grab_constraint_cost"),
        );
    }
}
