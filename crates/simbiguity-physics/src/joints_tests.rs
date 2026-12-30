//! Joints between rigid bodies: the acceptance table of the joints plan.
//! Every scene steps a whole [`World`] at 60 Hz, the rate the demos use,
//! and checks its answer against one worked out by hand.

use simbiguity_math::{Quat, Vec3};

use crate::id::BodyId;
use crate::joints::Joint;
use crate::phase_fit::PhaseRateFit;
use crate::rigid::RigidBody;
use crate::world::{PhysicsInput, World};

/// The demos' fixed step.
const DT: f64 = 1.0 / 60.0;
/// Steps in one simulated second.
const SECOND: usize = 60;

/// A 20 kg door 0.9 m wide, 2 m tall and 4 cm thick, its hinge edge on
/// the world's y axis (hinge pin at (0, 1, 0)), closed along +x.
fn door_world() -> World {
    let mut w = World::new();
    w.bodies.push(
        RigidBody::new_box(20.0, Vec3::new(0.45, 1.0, 0.02), Vec3::new(0.45, 1.0, 0.0))
            .expect("a valid door"),
    );
    w
}

/// The door's hinge: vertical, through the door's left edge.
fn door_hinge(w: &World) -> Joint {
    Joint::hinge(
        &w.bodies,
        None,
        BodyId(0),
        Vec3::new(0.0, 1.0, 0.0),
        Vec3::Y,
    )
    .expect("a valid hinge")
}

/// A hand pushing the door at its handle (0.8 m from the hinge), straight
/// into the door (−z).
fn push_at_handle(newtons: f64) -> PhysicsInput {
    PhysicsInput::PushBody {
        index: BodyId(0),
        force: Vec3::new(0.0, 0.0, -newtons),
        at: Vec3::new(0.8, 1.0, 0.02),
    }
}

/// A uniform rod hung from a hinge at one end is a *physical pendulum*.
/// For small swings its period is `T = 2π√(I/(m·g·d))`, with the rod's
/// inertia about its end `I = m·L²/3` and its centre `d = L/2` below the
/// pin, so `T = 2π√(2L/(3g))`. For L = 1 m and g = 9.81 m/s² that is
/// 1.638 s. The simulated rod, released 5° from vertical, must keep that
/// time within 0.5% over 20 s: a clock built from these joints keeps time.
#[test]
fn hinged_rod_pendulum_period() {
    let mut w = World::new();
    w.rigid.sleep = false;
    let (l, th): (f64, f64) = (1.0, 5f64.to_radians());
    let mut rod = RigidBody::new_box(
        1.0,
        Vec3::new(0.005, l / 2.0, 0.005),
        Vec3::new(th.sin() * l / 2.0, -th.cos() * l / 2.0, 0.0),
    )
    .expect("a valid rod");
    rod.orientation = Quat::from_axis_angle(Vec3::Z, th);
    let rod_id = w.add_body(rod);
    let hinge = Joint::hinge(&w.bodies, None, rod_id, Vec3::ZERO, Vec3::Z).expect("a valid hinge");
    w.add_joint(hinge).expect("bodies exist");

    // Time the downward crossings of the vertical, interpolating between
    // steps.
    let mut prev = th;
    let mut crossings = alloc::vec::Vec::new();
    for i in 0..20 * SECOND {
        w.step(DT).expect("a valid step");
        let a = w.joints[0].coordinate(&w.bodies) + th;
        if prev > 0.0 && a <= 0.0 {
            crossings.push((i as f64 + prev / (prev - a)) * DT);
        }
        prev = a;
    }
    let n = crossings.len();
    assert!(n >= 10, "the rod kept swinging ({n} crossings)");
    let period = (crossings[n - 1] - crossings[0]) / (n - 1) as f64;
    let g = w.gravity.acceleration.length();
    let expected = 2.0 * core::f64::consts::PI * (2.0 * l / (3.0 * g)).sqrt();
    assert!((expected - 1.638).abs() < 0.001, "hand value {expected}");
    let err = (period / expected - 1.0).abs();
    assert!(err < 0.005, "period {period:.5} s vs {expected:.5} s");
}

/// A door stop is a hinge limit. Flung open at 3 rad/s towards a 90°
/// stop, the door must stop at 90° (within 0.5°), not swing through it
/// and not bounce back off it.
#[test]
fn door_stops_at_hinge_limit() {
    let mut w = door_world();
    let hinge = door_hinge(&w)
        .with_limit(0.0, core::f64::consts::FRAC_PI_2)
        .expect("a valid limit");
    w.add_joint(hinge).expect("bodies exist");
    let spin = Vec3::new(0.0, 3.0, 0.0);
    w.bodies[0].angular_velocity = spin;
    w.bodies[0].linear_velocity = spin.cross(Vec3::new(0.45, 0.0, 0.0));
    let mut widest: f64 = 0.0;
    for _ in 0..2 * SECOND {
        w.step(DT).expect("a valid step");
        widest = widest.max(w.joints[0].coordinate(&w.bodies));
    }
    let angle = w.joints[0].coordinate(&w.bodies).to_degrees();
    assert!((angle - 90.0).abs() < 0.5, "door rests at {angle:.3}°");
    assert!(
        widest.to_degrees() < 90.5,
        "swung to {:.3}°",
        widest.to_degrees()
    );
}

/// A lock is a limit closed to one angle. Pushing a locked door at its
/// handle with 200 N for two seconds (a hard shove) must turn it by no
/// more than 0.5°: the hinge, not a script, holds it. Unlocking it (the
/// puzzle solved) lets the same push swing it open.
#[test]
fn locked_hinge_holds_against_200_newtons() {
    let mut w = door_world();
    let mut hinge = door_hinge(&w);
    hinge.lock_at(0.0);
    assert!(hinge.is_locked());
    w.add_joint(hinge).expect("bodies exist");
    let mut worst: f64 = 0.0;
    for _ in 0..2 * SECOND {
        w.apply(push_at_handle(200.0));
        w.step(DT).expect("a valid step");
        worst = worst.max(w.joints[0].coordinate(&w.bodies).abs());
    }
    assert!(
        worst.to_degrees() <= 0.5,
        "locked door turned {:.4}°",
        worst.to_degrees()
    );

    w.joints[0].set_limit(None);
    for _ in 0..SECOND / 2 {
        w.apply(push_at_handle(200.0));
        w.step(DT).expect("a valid step");
    }
    let open = w.joints[0].coordinate(&w.bodies).abs().to_degrees();
    assert!(open > 10.0, "unlocked door opened only {open:.2}°");
}

/// A door closer is a spring with a damper. With critical damping,
/// `c = 2·√(k·I)` (I = 5.40 kg·m², the door's inertia about its hinge:
/// m·(w² + t²)/12 + m·(w/2)²), a door let go at 60° closes without
/// slamming past shut: it must never overshoot by more than 1°, and must
/// end within 1° of closed.
#[test]
fn door_closer_settles_without_overshoot() {
    let mut w = door_world();
    let inertia = 20.0 * (0.81 + 0.0016) / 12.0 + 20.0 * 0.2025;
    let k: f64 = 20.0;
    let c = 2.0 * (k * inertia).sqrt();
    let hinge = door_hinge(&w)
        .with_spring(k, c, 0.0)
        .expect("a valid spring");
    w.add_joint(hinge).expect("bodies exist");
    let q = Quat::from_axis_angle(Vec3::Y, 60f64.to_radians());
    w.bodies[0].orientation = q;
    w.bodies[0].position = Vec3::new(0.0, 1.0, 0.0) + q.rotate(Vec3::new(0.45, 0.0, 0.0));
    let mut lowest: f64 = 1.0;
    for _ in 0..10 * SECOND {
        w.step(DT).expect("a valid step");
        lowest = lowest.min(w.joints[0].coordinate(&w.bodies));
    }
    let overshoot = (-lowest).max(0.0).to_degrees();
    assert!(overshoot <= 1.0, "closer overshot by {overshoot:.3}°");
    let end = w.joints[0].coordinate(&w.bodies).to_degrees();
    assert!(end.abs() <= 1.0, "door ended {end:.3}° open");
}

/// A drawer runs on a slider: it may move in and out along its runner
/// and nothing else. Pulled for a second by a hand that also tugs it
/// sideways and off-centre, its runner must not wander off the axis by
/// more than 0.1 mm, and it must stop at its 0.4 m end stop.
#[test]
fn drawer_slides_only_along_its_axis() {
    let mut w = World::new();
    let drawer = w.add_body(
        RigidBody::new_box(5.0, Vec3::new(0.25, 0.08, 0.25), Vec3::new(0.0, 0.8, 0.0))
            .expect("a valid drawer"),
    );
    let slider = Joint::slider(&w.bodies, None, drawer, Vec3::new(0.0, 0.8, 0.25), Vec3::Z)
        .expect("a valid slider")
        .with_limit(0.0, 0.4)
        .expect("a valid limit");
    w.add_joint(slider).expect("bodies exist");
    let mut drift: f64 = 0.0;
    for s in 0..3 * SECOND {
        if s < SECOND {
            w.apply(PhysicsInput::PushBody {
                index: drawer,
                force: Vec3::new(3.0, 0.0, 30.0),
                at: Vec3::new(0.1, 0.85, 0.25),
            });
        }
        w.step(DT).expect("a valid step");
        let (pa, pb) = w.joints[0].anchors(&w.bodies);
        let axis = w.joints[0].axis(&w.bodies);
        let d = pb - pa;
        drift = drift.max((d - axis * d.dot(axis)).length());
    }
    assert!(
        drift <= 1e-4,
        "drawer wandered {drift:.2e} m off its runner"
    );
    let travel = w.joints[0].coordinate(&w.bodies);
    assert!((travel - 0.4).abs() < 0.01, "drawer out {travel:.4} m");
}

/// A motor turns a hinge at its set speed when it is strong enough, and
/// stalls when it is not. A 2 kg lever 0.6 m long held out sideways needs
/// m·g·(L/2) = 2·9.81·0.3 ≈ 5.9 N·m just to hold it up: a 50 N·m motor
/// lifts it at 1 rad/s; a 2 N·m motor cannot.
#[test]
fn motor_turns_a_lever_unless_overloaded() {
    let run = |max_torque: f64| {
        let mut w = World::new();
        w.rigid.sleep = false;
        let lever = w.add_body(
            RigidBody::new_box(2.0, Vec3::new(0.3, 0.03, 0.03), Vec3::new(0.3, 1.0, 0.0))
                .expect("a valid lever"),
        );
        let hinge = Joint::hinge(&w.bodies, None, lever, Vec3::new(0.0, 1.0, 0.0), Vec3::Z)
            .expect("a valid hinge")
            .with_motor(1.0, max_torque)
            .expect("a valid motor");
        w.add_joint(hinge).expect("bodies exist");
        for _ in 0..SECOND {
            w.step(DT).expect("a valid step");
        }
        (
            w.joints[0].coordinate_speed(&w.bodies),
            w.joints[0].coordinate(&w.bodies),
        )
    };
    let (speed, angle) = run(50.0);
    assert!(
        (speed - 1.0).abs() < 0.01,
        "strong motor at {speed:.4} rad/s"
    );
    assert!(
        angle > 0.9,
        "strong motor lifted the lever to {angle:.3} rad"
    );
    // The weak motor loses: gravity swings the lever down below level.
    let (_, angle) = run(2.0);
    assert!(
        angle < -0.3,
        "weak motor should be dragged down, lever at {angle:.3} rad"
    );
}

/// A ball joint keeps one point together and lets the body turn any way:
/// a lamp on a 1 m cord, bumped sideways, swings for ten seconds while
/// its cord stays 1 m long to within a millimetre.
#[test]
fn ball_joint_keeps_a_lamp_on_its_cord() {
    let mut w = World::new();
    w.rigid.sleep = false;
    let lamp = w.add_body(
        RigidBody::new_sphere(2.0, 0.15, Vec3::new(0.0, 1.5, 0.0)).expect("a valid lamp"),
    );
    let ball = Joint::ball(&w.bodies, None, lamp, Vec3::new(0.0, 2.5, 0.0)).expect("a valid joint");
    w.add_joint(ball).expect("bodies exist");
    w.bodies[0].apply_impulse(Vec3::new(2.0, 0.0, 1.0), Vec3::new(0.0, 1.5, 0.0));
    let mut widest: f64 = 0.0;
    for _ in 0..10 * SECOND {
        w.step(DT).expect("a valid step");
        widest = widest.max(w.bodies[0].position.x.abs());
        let cord = (w.bodies[0].position - Vec3::new(0.0, 2.5, 0.0)).length();
        assert!((cord - 1.0).abs() < 1e-3, "cord stretched to {cord:.5} m");
    }
    assert!(widest > 0.2, "the lamp swung ({widest:.3} m)");
}

/// A weld (fixed joint) makes two parts one: an L-shaped lever, its two
/// arms welded together and hinged to the world, falls as one piece. The
/// second arm must not slip on the first by more than a millimetre.
#[test]
fn fixed_joint_holds_two_parts_as_one() {
    let mut w = World::new();
    w.rigid.sleep = false;
    let arm0 = w.add_body(
        RigidBody::new_box(1.0, Vec3::new(0.25, 0.05, 0.05), Vec3::new(0.25, 1.0, 0.0))
            .expect("a valid arm"),
    );
    let arm1 = w.add_body(
        RigidBody::new_box(1.0, Vec3::new(0.05, 0.25, 0.05), Vec3::new(0.55, 1.0, 0.0))
            .expect("a valid arm"),
    );
    let hinge = Joint::hinge(&w.bodies, None, arm0, Vec3::new(0.0, 1.0, 0.0), Vec3::Z)
        .expect("a valid hinge");
    w.add_joint(hinge).expect("bodies exist");
    let weld = Joint::fixed(&w.bodies, Some(arm0), arm1).expect("a valid weld");
    w.add_joint(weld).expect("bodies exist");
    let start = w.bodies[0].to_local(w.bodies[1].position);
    let mut worst: f64 = 0.0;
    for _ in 0..5 * SECOND {
        w.step(DT).expect("a valid step");
        worst = worst.max((w.bodies[0].to_local(w.bodies[1].position) - start).length());
    }
    assert!(worst < 1e-3, "weld slipped {worst:.2e} m");
    assert!(
        w.joints[0].coordinate(&w.bodies).abs() > 0.5,
        "the lever swung down"
    );
}

/// Bad joints are refused up front: a body joined to itself, a missing
/// body, an axis of zero length, an upside-down limit and a negative
/// spring each give an error instead of a solver that silently misbehaves.
#[test]
fn bad_joints_are_refused() {
    let w = door_world();
    let b = &w.bodies;
    assert!(Joint::hinge(b, Some(BodyId(0)), BodyId(0), Vec3::ZERO, Vec3::Y).is_err());
    assert!(Joint::hinge(b, None, BodyId(3), Vec3::ZERO, Vec3::Y).is_err());
    assert!(Joint::hinge(b, None, BodyId(0), Vec3::ZERO, Vec3::ZERO).is_err());
    assert!(door_hinge(&w).with_limit(1.0, 0.0).is_err());
    assert!(door_hinge(&w).with_spring(-1.0, 0.0, 0.0).is_err());
    assert!(door_hinge(&w).with_motor(1.0, -1.0).is_err());
}

/// Two worlds given the same joints and the same pushes at the same
/// steps end bit-for-bit identical: replay and puzzle checking rely on
/// it.
#[test]
fn joints_are_deterministic() {
    let run = || {
        let mut w = door_world();
        let hinge = door_hinge(&w)
            .with_spring(20.0, 10.0, 0.0)
            .expect("a valid spring");
        w.add_joint(hinge).expect("bodies exist");
        for s in 0..2 * SECOND {
            if s < 20 {
                w.apply(push_at_handle(60.0));
            }
            w.step(DT).expect("a valid step");
        }
        (w.bodies[0].position, w.bodies[0].orientation)
    };
    assert_eq!(run(), run());
}

/// A wheel on a damped hinge spun up by a motor, then the motor taken
/// off: the damper should stop it within a second (decay rate c/I = 7.5
/// /s). Before the fix, the removed motor's last impulse kept being
/// replayed every sub-step and the wheel spun on as if still driven.
#[test]
fn a_removed_motor_stops_pushing() {
    let mut w = World::new();
    let wheel = w.add_body(RigidBody::new_box(1.0, Vec3::new(0.1, 0.1, 0.1), Vec3::ZERO).unwrap());
    w.rigid.sleep = false;
    let hinge = Joint::hinge(&w.bodies, None, wheel, Vec3::ZERO, Vec3::Z)
        .unwrap()
        .with_spring(0.0, 0.05, 0.0)
        .unwrap()
        .with_motor(5.0, 10.0)
        .unwrap();
    let j = w.add_joint(hinge).unwrap();
    for _ in 0..SECOND {
        w.step(DT).unwrap();
    }
    assert!((w.joints[j.index()].coordinate_speed(&w.bodies) - 5.0).abs() < 0.1);
    w.joints[j.index()].motor = None;
    for _ in 0..SECOND {
        w.step(DT).unwrap();
    }
    let speed = w.joints[j.index()].coordinate_speed(&w.bodies);
    assert!(speed.abs() < 0.05, "still turning at {speed} rad/s");
}

/// Runs a 1 kg square plate (half extents 0.01 × 0.1 × 0.1 m, symmetry axis
/// along +x, I₃ = 1/150 kg·m²) hung on a ball joint at the world origin with
/// its centre at (0.15, 0, 0) and steady horizontal precession initial
/// velocities (`ω₃ = 150 rad/s`, `Ω = m g r / (I₃ ω₃) = 1.4715 rad/s`) for
/// `duration` seconds at time step `dt`. Returns `(fitted_omega, max_y_drift)`
/// in `(rad/s, m)`.
fn run_horizontal_top(dt: f64, duration: f64) -> (f64, f64) {
    let mut w = World::new();
    w.rigid.sleep = false;

    let mass = 1.0;
    let r = 0.15;
    let omega_spin = 150.0;
    let mut plate = RigidBody::new_box(mass, Vec3::new(0.01, 0.1, 0.1), Vec3::new(r, 0.0, 0.0))
        .expect("a valid plate");
    let i3 = 1.0 / plate.inv_inertia_body.x;
    let g = w.gravity.acceleration.length();
    let omega_prec = mass * g * r / (i3 * omega_spin);

    plate.angular_velocity = Vec3::new(omega_spin, omega_prec, 0.0);
    plate.linear_velocity = Vec3::new(0.0, omega_prec, 0.0).cross(Vec3::new(r, 0.0, 0.0));

    let plate_id = w.add_body(plate);
    let ball = Joint::ball(&w.bodies, None, plate_id, Vec3::ZERO).expect("a valid ball joint");
    w.add_joint(ball).expect("bodies exist");

    let steps = (duration / dt).round() as usize;
    let mut fit = PhaseRateFit::new(0.0);
    let mut max_y_drift = 0.0_f64;

    for step in 1..=steps {
        w.step(dt).expect("a valid step");
        let b = &w.bodies[plate_id.index()];
        max_y_drift = max_y_drift.max(b.position.y.abs());

        let axis = b.orientation.rotate(Vec3::X);
        fit.record(step as f64 * dt, (-axis.z).atan2(axis.x));
    }

    (fit.slope(), max_y_drift)
}

/// A fast-spinning heavy top held at one point with its axis horizontal
/// precesses at the exact classical rate `Ω = m g r / (I₃ ω₃)`. For a 1 kg
/// square plate with half extents 0.1 × 0.1 × 0.01 m (`I₃ = 1/150 kg·m²`),
/// centre 0.15 m from the ball joint and `ω₃ = 150 rad/s` (`I₃ ω₃ = 1.0`),
/// `Ω = 1.4715 rad/s`. Over 10 s at 240 Hz the fitted azimuth rate matches
/// within 2% and the centre of mass stays within 2 mm of its starting height;
/// at the demos' 60 Hz step it matches within 5%.
#[test]
fn horizontal_top_precesses_at_mgr_over_i3_omega3() {
    let expected = 1.4715;

    let (omega_240, max_y_drift) = run_horizontal_top(1.0 / 240.0, 10.0);
    let err_240 = (omega_240 - expected).abs() / expected;
    assert!(
        err_240 <= 0.02,
        "240 Hz precession rate {omega_240:.5} rad/s vs {expected:.5} rad/s (rel err {err_240:.4})"
    );
    let max_y_drift_mm = max_y_drift * 1e3;
    assert!(
        max_y_drift_mm <= 2.0,
        "240 Hz centre-of-mass height drifted by {max_y_drift_mm:.3} mm (limit 2 mm)"
    );

    let (omega_60, _) = run_horizontal_top(DT, 10.0);
    let err_60 = (omega_60 - expected).abs() / expected;
    assert!(
        err_60 <= 0.05,
        "60 Hz precession rate {omega_60:.5} rad/s vs {expected:.5} rad/s (rel err {err_60:.4})"
    );
}
