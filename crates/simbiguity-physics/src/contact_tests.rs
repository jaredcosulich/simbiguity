//! Rigid bodies touching each other and the room: the acceptance table of
//! the rigid-body contact plan, plus sleeping, waking, materials and
//! determinism. Every scene steps a whole [`World`] at 60 Hz, the rate the
//! demos use.

extern crate std;

use alloc::vec::Vec;
use simbiguity_geometry::{Transform, TriMesh};
use simbiguity_math::{Quat, Vec3};

use crate::constraints::Ground;
use crate::mesh_collider::MeshCollider;
use crate::rigid::{RigidBody, Shape};
use crate::solver::StaticBody;
use crate::world::World;

/// Standard gravity, m/s².
const G: f64 = 9.80665;
/// The demos' fixed step.
const DT: f64 = 1.0 / 60.0;
/// Steps in one simulated second.
const SECOND: usize = 60;

fn world_with_gravity() -> World {
    let mut w = World::new();
    w.gravity.acceleration = Vec3::new(0.0, -G, 0.0);
    w
}

fn run(w: &mut World, steps: usize) {
    for _ in 0..steps {
        w.step(DT).unwrap();
    }
}

/// A flat static floor of `size` metres a side at y = 0.
fn floor(size: f64) -> StaticBody {
    StaticBody::new(MeshCollider::new(TriMesh::plane(size, size)).unwrap())
}

/// A 0.5 m cube resting on a plane tilted `degrees` about z, both with
/// friction `mu`. Returns the world and the unit vector pointing down the
/// slope.
fn incline(mu: f64, degrees: f64) -> (World, Vec3) {
    let mut w = world_with_gravity();
    w.rigid.sleep = false;
    let tilt = Quat::from_axis_angle(Vec3::Z, degrees.to_radians());
    let plane = TriMesh::plane(40.0, 40.0).transformed(&Transform {
        rotation: tilt,
        ..Transform::IDENTITY
    });
    let mut slope = StaticBody::new(MeshCollider::new(plane).unwrap());
    slope.friction = mu;
    w.statics.push(slope);
    let up = tilt.rotate(Vec3::Y);
    let mut b = RigidBody::new_box(1.0, Vec3::new(0.25, 0.25, 0.25), up * 0.25).unwrap();
    b.orientation = tilt;
    b.friction = mu;
    b.restitution = 0.0;
    w.bodies.push(b);
    (w, tilt.rotate(Vec3::new(-1.0, 0.0, 0.0)))
}

/// Ten 1 m cubes stacked straight up on a floor.
fn stack_of_ten() -> World {
    let mut w = world_with_gravity();
    w.rigid.sleep = false;
    w.statics.push(floor(20.0));
    for i in 0..10 {
        let centre = Vec3::new(0.0, 0.5 + i as f64, 0.0);
        let mut b = RigidBody::new_box(1.0, Vec3::new(0.5, 0.5, 0.5), centre).unwrap();
        b.restitution = 0.0;
        w.bodies.push(b);
    }
    w
}

/// A table made of triangles: a 2.4 × 1.6 m top, 5 cm thick, whose upper
/// face is 0.8 m up, on four 10 cm square legs. (`cuboid` takes full sizes.)
fn table() -> StaticBody {
    let mut mesh = TriMesh::cuboid(Vec3::new(2.4, 0.05, 1.6))
        .transformed(&Transform::from_position(Vec3::new(0.0, 0.775, 0.0)));
    for (x, z) in [(-1.1, -0.7), (1.1, -0.7), (-1.1, 0.7), (1.1, 0.7)] {
        let leg = TriMesh::cuboid(Vec3::new(0.1, 0.75, 0.1))
            .transformed(&Transform::from_position(Vec3::new(x, 0.375, z)));
        mesh.append(&leg);
    }
    StaticBody::new(MeshCollider::new(mesh).unwrap())
}

/// Two 1 kg balls with perfectly elastic, frictionless surfaces: one rolling
/// at 1 m/s toward the other at rest, in empty space.
fn elastic_pair() -> World {
    let mut w = World::new();
    w.gravity.acceleration = Vec3::ZERO;
    let mut a = RigidBody::new_sphere(1.0, 0.5, Vec3::new(-2.0, 0.0, 0.0)).unwrap();
    a.linear_velocity = Vec3::new(1.0, 0.0, 0.0);
    let b = RigidBody::new_sphere(1.0, 0.5, Vec3::ZERO).unwrap();
    for mut body in [a, b] {
        body.restitution = 1.0;
        body.friction = 0.0;
        w.bodies.push(body);
    }
    w
}

/// A box on a 30° slope with μ = 0.2 slides, and Newton's second law along
/// the slope gives its acceleration: a = g(sin θ − μ cos θ) =
/// 9.80665 × (0.5 − 0.2 × 0.8660) = 3.2048 m/s². The plan asks for 3.205
/// within 1 %; measuring the change in speed between t = 1 s and t = 2 s
/// skips the first moments while the box beds in. Getting this right needs
/// friction that does not twist the box as it slides.
#[test]
fn box_slides_down_incline_mu_0_2() {
    let (mut w, down) = incline(0.2, 30.0);
    run(&mut w, SECOND);
    let v1 = w.bodies[0].linear_velocity.dot(down);
    run(&mut w, SECOND);
    let v2 = w.bodies[0].linear_velocity.dot(down);
    let a = v2 - v1;
    let expected = G * (0.5 - 0.2 * 30f64.to_radians().cos());
    assert!((expected - 3.205).abs() < 1e-3);
    assert!(
        (a / 3.205 - 1.0).abs() < 0.01,
        "a = {a} m/s², expected 3.205 ± 1 %"
    );
}

/// With μ = 0.7 the same box never moves: static friction can hold up to
/// μ·N = 0.7 × cos 30° × mg = 0.61 mg, more than the 0.5 mg pulling it down
/// the slope (tan 30° = 0.577 < 0.7). After 5 s its speed must be zero to
/// within 1e-4 m/s: friction holds exactly, it does not creep.
#[test]
fn box_rests_on_incline_mu_0_7() {
    let (mut w, _) = incline(0.7, 30.0);
    let start = w.bodies[0].position;
    run(&mut w, 5 * SECOND);
    let b = &w.bodies[0];
    assert!(
        b.linear_velocity.length() <= 1e-4,
        "{:?}",
        b.linear_velocity
    );
    assert!((b.position - start).length() < 1e-3);
}

/// Ten 1 m cubes stacked on a floor stand still. A stack is the hardest
/// everyday test of a contact solver: every box's error is passed up to the
/// one above, so a weak solver leans, jitters or sinks. Soft contacts are
/// stiff springs, so the stack squeezes down a little under its own weight
/// (about g/ω² per box resting on each contact, under a millimetre in
/// all). Over 10 s from the moment it is let go, the top box must never be
/// more than 1 mm from where it started, in any direction.
#[test]
fn stack_of_ten_boxes_is_stable() {
    let mut w = stack_of_ten();
    let start = w.bodies[9].position;
    let mut worst: f64 = 0.0;
    for _ in 0..10 * SECOND {
        w.step(DT).unwrap();
        worst = worst.max((w.bodies[9].position - start).length());
    }
    assert!(worst <= 1e-3, "top box drifted {worst} m");
}

/// Two equal balls in a perfectly elastic head-on collision swap
/// velocities: momentum (m·1 + m·0) and kinetic energy (½m·1²) are both
/// kept only if the moving ball stops dead and the other leaves at exactly
/// 1 m/s (Newton's cradle in miniature). Required to 1e-6 m/s.
#[test]
fn elastic_sphere_pair_swaps_velocity() {
    let mut w = elastic_pair();
    run(&mut w, 3 * SECOND);
    let (a, b) = (w.bodies[0].linear_velocity, w.bodies[1].linear_velocity);
    assert!((b.x - 1.0).abs() <= 1e-6, "struck ball leaves at {b:?}");
    assert!(a.length() <= 1e-6, "striking ball keeps {a:?}");
    assert!(b.y.abs() <= 1e-6 && b.z.abs() <= 1e-6);
}

/// A book-sized box dropped onto a table built from triangles settles and
/// stays put: after 5 s it moves slower than 1e-4 m/s, resting on the top
/// (0.8 m up) at its half-height of 0.05 m above it. Triangle-mesh room
/// geometry has to hold objects as well as a perfect plane does.
#[test]
fn box_on_static_mesh_table_rests() {
    let mut w = world_with_gravity();
    w.rigid.sleep = false;
    w.statics.push(table());
    let mut b =
        RigidBody::new_box(0.5, Vec3::new(0.1, 0.05, 0.15), Vec3::new(0.2, 0.85, 0.1)).unwrap();
    b.restitution = 0.0;
    w.bodies.push(b);
    run(&mut w, 5 * SECOND);
    let b = &w.bodies[0];
    assert!(
        b.linear_velocity.length() <= 1e-4,
        "{:?}",
        b.linear_velocity
    );
    assert!(
        (b.position.y - 0.85).abs() < 1e-3,
        "rests at y = {}",
        b.position.y
    );
}

/// The older scenes still work: a box dropped onto the infinite ground
/// plane (the [`Ground`] the box-drop example uses) lands, stops bouncing
/// and rests with its bottom face on y = 0, as it did before contacts were
/// solved with impulses. The original rigid-body tests in this crate run
/// unchanged alongside this one.
#[test]
fn existing_rigid_tests_still_pass() {
    let mut w = world_with_gravity();
    w.ground = Some(Ground {
        y: 0.0,
        restitution: 0.5,
        friction: 0.5,
    });
    w.bodies
        .push(RigidBody::new_box(1.0, Vec3::new(0.5, 0.5, 0.5), Vec3::new(0.0, 3.0, 0.0)).unwrap());
    run(&mut w, 5 * SECOND);
    let b = &w.bodies[0];
    assert!((b.position.y - 0.5).abs() < 2e-3, "y = {}", b.position.y);
    assert!(b.linear_velocity.length() < 1e-3);
}

/// One hundred boxes resting on a floor fall asleep, and a step of a world
/// where everything sleeps does no contact work at all: no manifolds, no
/// points, no awake bodies: the solver sees nothing is awake and returns
/// after one pass over the bodies. That is why it is cheap: the step must
/// take no more than the plan's 0.05 ms (about 0.002 ms measured, even
/// unoptimised). The step is timed in five batches of 100 and the fastest
/// batch is the one checked: other work on a busy machine can only add time
/// to a batch, never take it away, so the fastest batch is the closest
/// reading of the step's own cost, while a slower step slows every batch.
/// Under `cargo llvm-cov` (built with `cfg(coverage)`) every line also
/// records a hit counter, so the time measures the instrumentation rather
/// than the engine: there the budget is not checked, but the world must
/// still sleep through the timed steps.
#[test]
fn hundred_sleeping_bodies_step_time() {
    let mut w = world_with_gravity();
    w.statics.push(floor(40.0));
    for i in 0..100 {
        let at = Vec3::new((i % 10) as f64 - 5.0, 0.2, (i / 10) as f64 - 5.0);
        w.bodies
            .push(RigidBody::new_box(1.0, Vec3::new(0.2, 0.2, 0.2), at).unwrap());
    }
    run(&mut w, 3 * SECOND);
    let stats = w.contacts.stats;
    assert_eq!(stats.sleeping, 100);
    assert_eq!((stats.awake, stats.manifolds, stats.points), (0, 0, 0));
    let per_step_ms = (0..5)
        .map(|_| {
            let start = std::time::Instant::now();
            run(&mut w, 100);
            start.elapsed().as_secs_f64() * 1000.0 / 100.0
        })
        .fold(f64::INFINITY, f64::min);
    assert_eq!(w.contacts.stats.sleeping, 100);
    if cfg!(not(coverage)) {
        assert!(per_step_ms <= 0.05, "{per_step_ms} ms per step");
    }
}

/// `step_bodies` is the contact solver on its own, without a `World`: given
/// bodies whose forces already hold gravity, it moves them and resolves
/// their contacts. A box released just above a floor triangle mesh lands
/// and stays on it. The floor is two triangles and the box straddles the
/// diagonal between them, so each triangle holds up part of it: two
/// manifolds, each with its own contact points.
#[test]
fn step_bodies_solves_contacts_without_a_world() {
    use crate::solver::{step_bodies, ContactCache, RigidSettings};
    let statics = [floor(10.0)];
    let mut bodies =
        [RigidBody::new_box(1.0, Vec3::new(0.2, 0.2, 0.2), Vec3::new(0.0, 0.25, 0.0)).unwrap()];
    let settings = RigidSettings {
        sleep: false,
        ..RigidSettings::default()
    };
    let mut cache = ContactCache::default();
    for _ in 0..SECOND {
        bodies[0].force = Vec3::new(0.0, -G * bodies[0].mass, 0.0);
        step_bodies(
            &mut bodies,
            &statics,
            None,
            DT,
            &settings,
            &mut cache,
            &mut [],
        );
    }
    assert!(
        (bodies[0].position.y - 0.2).abs() < 1e-3,
        "y = {}",
        bodies[0].position.y
    );
    assert!(bodies[0].linear_velocity.length() < 1e-3);
    assert_eq!(cache.stats.manifolds, 2);
    assert!(cache.stats.points >= 4, "{:?}", cache.stats);
}

/// A box resting on the floor falls asleep after half a second of keeping
/// still ([`crate::rigid::TIME_TO_SLEEP`]); asleep, it stops moving
/// entirely, and its velocity reads exactly zero.
#[test]
fn resting_box_falls_asleep() {
    let mut w = world_with_gravity();
    w.statics.push(floor(10.0));
    w.bodies
        .push(RigidBody::new_box(1.0, Vec3::new(0.2, 0.2, 0.2), Vec3::new(0.0, 0.2, 0.0)).unwrap());
    run(&mut w, SECOND / 4);
    assert!(!w.bodies[0].sleeping, "too soon to sleep");
    run(&mut w, SECOND);
    let b = &w.bodies[0];
    assert!(b.sleeping);
    assert_eq!(b.linear_velocity, Vec3::ZERO);
    let y = b.position.y;
    run(&mut w, SECOND);
    assert_eq!(w.bodies[0].position.y, y);
}

/// A sleeping box wakes when an awake one hits it: a ball rolled into a
/// sleeping crate sets it moving. Sleep must never make an object ignore
/// a collision.
#[test]
fn sleeping_box_wakes_when_hit() {
    let mut w = world_with_gravity();
    w.statics.push(floor(20.0));
    w.bodies
        .push(RigidBody::new_box(1.0, Vec3::new(0.2, 0.2, 0.2), Vec3::new(0.0, 0.2, 0.0)).unwrap());
    run(&mut w, 2 * SECOND);
    assert!(w.bodies[0].sleeping);
    let mut ball = RigidBody::new_sphere(2.0, 0.15, Vec3::new(-1.0, 0.15, 0.0)).unwrap();
    ball.linear_velocity = Vec3::new(4.0, 0.0, 0.0);
    w.bodies.push(ball);
    run(&mut w, SECOND / 2);
    assert!(
        w.bodies[0].position.x > 0.05,
        "crate at {:?}",
        w.bodies[0].position
    );
}

/// A kinematic body (the walker's capsule) is moved by the program, not by
/// forces: it pushes a box out of its way and is not pushed back, as if it
/// were infinitely heavy.
#[test]
fn kinematic_body_pushes_a_box() {
    let mut w = world_with_gravity();
    w.statics.push(floor(20.0));
    let mut pusher = RigidBody::new_kinematic(
        Shape::Capsule {
            half_height: 0.5,
            r: 0.3,
        },
        Vec3::new(-1.0, 0.8, 0.0),
    )
    .unwrap();
    pusher.linear_velocity = Vec3::new(1.0, 0.0, 0.0);
    w.bodies.push(pusher);
    w.bodies
        .push(RigidBody::new_box(5.0, Vec3::new(0.2, 0.2, 0.2), Vec3::new(0.0, 0.2, 0.0)).unwrap());
    for _ in 0..SECOND {
        let v = w.bodies[0].linear_velocity;
        w.bodies[0].position += v * DT;
        w.step(DT).unwrap();
    }
    assert!(
        w.bodies[1].position.x > 0.3,
        "box at {:?}",
        w.bodies[1].position
    );
    assert_eq!(w.bodies[0].linear_velocity, Vec3::new(1.0, 0.0, 0.0));
}

/// Friction comes from what things are made of. An oak box on a pine slope
/// at 20° grips with μ = √(0.62 × 0.40) ≈ 0.50 > tan 20° ≈ 0.36 and stays;
/// soaking the slope keeps 60 % of that, μ ≈ 0.30 < 0.36, and the same box
/// slides. This is the walk demo's "wet the ramp" crate.
#[test]
fn wet_slope_lets_an_oak_box_slide() {
    use simbiguity_materials::Finish;
    let slide_speed = |wetness: f64| {
        let mut w = world_with_gravity();
        let tilt = Quat::from_axis_angle(Vec3::Z, 20f64.to_radians());
        let plane = TriMesh::plane(40.0, 40.0).transformed(&Transform {
            rotation: tilt,
            ..Transform::IDENTITY
        });
        let slope = StaticBody::new(MeshCollider::new(plane).unwrap())
            .made_of("pine", Finish::Raw, wetness)
            .unwrap();
        w.statics.push(slope);
        let mut b = RigidBody::new_box(
            1.0,
            Vec3::new(0.15, 0.15, 0.15),
            tilt.rotate(Vec3::Y) * 0.15,
        )
        .unwrap()
        .made_of("oak", Finish::Raw, 0.0)
        .unwrap();
        b.orientation = tilt;
        b.restitution = 0.0;
        w.bodies.push(b);
        run(&mut w, 2 * SECOND);
        w.bodies[0].linear_velocity.length()
    };
    assert!(slide_speed(0.0) < 1e-3, "dry slope should hold the box");
    assert!(slide_speed(1.0) > 0.5, "soaked slope should let it slide");
}

/// The same scene stepped twice from the same start gives bit-identical
/// results: every loop runs in a fixed order and nothing is random. Replay,
/// undo and puzzle checking depend on this.
#[test]
fn contacts_are_deterministic() {
    let positions = || {
        let mut w = stack_of_ten();
        w.bodies[9].linear_velocity = Vec3::new(0.7, 0.0, 0.2);
        run(&mut w, 2 * SECOND);
        w.bodies
            .iter()
            .map(|b| (b.position, b.orientation))
            .collect::<Vec<_>>()
    };
    let (a, b) = (positions(), positions());
    for ((pa, qa), (pb, qb)) in a.iter().zip(&b) {
        assert_eq!(pa.x.to_bits(), pb.x.to_bits());
        assert_eq!(pa.y.to_bits(), pb.y.to_bits());
        assert_eq!(pa.z.to_bits(), pb.z.to_bits());
        assert_eq!(qa.w.to_bits(), qb.w.to_bits());
    }
}
