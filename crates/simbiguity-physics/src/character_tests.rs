//! Worked examples for the first-person character controller: each test
//! builds a tiny level and walks a person-sized capsule through it.

extern crate std;

use alloc::vec::Vec;

use simbiguity_geometry::{Transform, TriMesh};
use simbiguity_math::float;
use simbiguity_math::quat::Quat;
use simbiguity_math::vec::Vec3;

use crate::character::{CharacterController, CharacterInput, CharacterSettings, STANDARD_GRAVITY};
use crate::error::PhysicsError;
use crate::mesh_collider::MeshCollider;

/// The controller's fixed step: 60 steps a second.
const DT: f64 = 1.0 / 60.0;

/// A box of `size` centred on `centre`, as a collider.
fn block(centre: Vec3, size: Vec3) -> MeshCollider {
    MeshCollider::new(TriMesh::cuboid(size).transformed(&Transform::from_position(centre))).unwrap()
}

/// A 40 × 40 m floor at y = 0.
fn floor() -> MeshCollider {
    MeshCollider::new(TriMesh::plane(40.0, 40.0)).unwrap()
}

/// Adds the flat convex polygon `corners` (counter-clockwise from outside)
/// as a fan of triangles.
fn face(m: &mut TriMesh, corners: &[Vec3]) {
    let n = (corners[1] - corners[0])
        .cross(corners[2] - corners[0])
        .normalize()
        .unwrap_or(Vec3::Y);
    let first = m.positions.len() as u32;
    for &p in corners {
        m.positions.push(p);
        m.normals.push(n);
    }
    for k in 1..corners.len() as u32 - 1 {
        m.indices
            .extend_from_slice(&[first, first + k, first + k + 1]);
        m.materials.push(0);
    }
}

/// A solid wedge across x = −1.5..1.5 rising toward −Z from the floor at
/// z = −1 at `degrees` up to `height`, with a vertical back.
fn slope(degrees: f64, height: f64) -> MeshCollider {
    let run = height / float::tan(degrees.to_radians());
    let (x0, x1, z_low, z_high) = (-1.5, 1.5, -1.0, -1.0 - run);
    let a = Vec3::new(x0, 0.0, z_low);
    let b = Vec3::new(x1, 0.0, z_low);
    let c = Vec3::new(x1, height, z_high);
    let d = Vec3::new(x0, height, z_high);
    let e = Vec3::new(x0, 0.0, z_high);
    let f = Vec3::new(x1, 0.0, z_high);
    let mut m = TriMesh::default();
    face(&mut m, &[a, b, c, d]);
    face(&mut m, &[f, e, d, c]);
    face(&mut m, &[a, e, f, b]);
    face(&mut m, &[a, d, e]);
    face(&mut m, &[b, f, c]);
    MeshCollider::new(m).unwrap()
}

/// A walker with the standard body, soles at `foot`.
fn walker(foot: Vec3) -> CharacterController {
    CharacterController::new(foot, CharacterSettings::default()).unwrap()
}

/// Holds "forward" (yaw 0 faces −Z) for `steps` fixed steps.
fn walk(c: &mut CharacterController, level: &[MeshCollider], steps: usize) {
    let input = CharacterInput::from_yaw(1.0, 0.0, 0.0);
    for _ in 0..steps {
        c.step(&input, level, DT).unwrap();
    }
}

/// Ten 0.2 m stairs, 0.3 m deep, climbing toward −Z from z = 2, then a
/// 2 m-high landing out to z = −6.
fn staircase() -> Vec<MeshCollider> {
    let mut level = Vec::from([floor()]);
    for i in 1..=10 {
        let top = 0.2 * i as f64;
        let front = 2.0 - 0.3 * (i - 1) as f64;
        level.push(block(
            Vec3::new(0.0, top * 0.5, front - 0.15),
            Vec3::new(2.0, top, 0.3),
        ));
    }
    // The stairs end at z = 2 − 3 = −1; the landing runs on to −6.
    level.push(block(Vec3::new(0.0, 1.0, -3.5), Vec3::new(2.0, 2.0, 5.0)));
    level
}

/// Acceptance: ten risers of 0.2 m (a typical stair) are each exactly one
/// step height, so walking straight at them for 5 s climbs all ten and
/// ends on the landing with the soles 2.0 m up (within 1 cm; the capsule
/// rests one 1 mm skin above the tread).
#[test]
fn walks_up_a_staircase() {
    let level = staircase();
    let mut c = walker(Vec3::new(0.0, 0.0, 3.5));
    walk(&mut c, &level, 300);
    assert!(c.grounded);
    assert!((c.position.y - 2.0).abs() <= 0.01, "{}", c.position.y);
    // It really walked onto the landing rather than stopping on a stair.
    assert!(c.position.z < -1.5, "{}", c.position.z);
}

/// A riser taller than the 0.2 m step height is a wall: walking into a
/// 0.6 m crate for 3 s leaves the walker on the floor in front of it.
#[test]
fn cannot_step_onto_a_crate() {
    let level = [
        floor(),
        block(Vec3::new(0.0, 0.3, -1.0), Vec3::new(1.0, 0.6, 0.6)),
    ];
    let mut c = walker(Vec3::new(0.0, 0.0, 1.0));
    walk(&mut c, &level, 180);
    assert!(c.position.y < 0.01, "{}", c.position.y);
    // Stopped one radius (0.3 m) in front of the crate's face at z = −0.7.
    assert!((c.position.z - -0.4).abs() < 0.01, "{}", c.position.z);
}

/// Acceptance: a 50° slope is steeper than the 45° the body can stand on,
/// so it pushes back like a wall. Walking straight into it for 3 s gains
/// at most 5 cm of height.
#[test]
fn cannot_climb_a_50_degree_slope() {
    let level = [floor(), slope(50.0, 1.5)];
    let mut c = walker(Vec3::new(0.0, 0.0, 1.0));
    walk(&mut c, &level, 180);
    assert!(c.position.y <= 0.05, "{}", c.position.y);
}

/// The same walk up a 20° ramp, gentle enough to stand on, climbs it:
/// after 3 s at 1.4 m/s the walker is well up the slope.
#[test]
fn walks_up_a_20_degree_ramp() {
    let level = [floor(), slope(20.0, 1.0)];
    let mut c = walker(Vec3::new(0.0, 0.0, 1.0));
    walk(&mut c, &level, 180);
    assert!(c.grounded);
    assert!(c.position.y > 0.5, "{}", c.position.y);
}

/// Acceptance: walking at 1.4 m/s into a wall that runs at 45° to your
/// path, the part of your motion into the wall is removed and the part
/// along it is kept: 1.4 × cos 45° ≈ 0.99 m/s (within 0.02), measured
/// over the second second while sliding.
#[test]
fn slides_along_a_wall_at_45_degrees() {
    let wall = MeshCollider::new(TriMesh::cuboid(Vec3::new(8.0, 2.0, 0.2)).transformed(
        &Transform {
            position: Vec3::new(0.0, 1.0, -1.0),
            rotation: Quat::from_axis_angle(Vec3::Y, core::f64::consts::FRAC_PI_4),
            ..Transform::IDENTITY
        },
    ))
    .unwrap();
    let level = [floor(), wall];
    let mut c = walker(Vec3::new(0.0, 0.0, 0.5));
    walk(&mut c, &level, 60);
    let before = c.position;
    walk(&mut c, &level, 60);
    let d = c.position - before;
    let speed = Vec3::new(d.x, 0.0, d.z).length();
    assert!((speed - 0.99).abs() <= 0.02, "{speed}");
}

/// Acceptance: with nothing underfoot, each step moves the walker by
/// v·dt − ½·g·dt², which is exact for constant gravity. After 60 steps of
/// 1/60 s it has fallen ½ · 9.80665 · 1² = 4.903 m (within 1 cm) and is
/// falling at g · 1 s = 9.807 m/s.
#[test]
fn falls_with_g() {
    let mut c = walker(Vec3::new(0.0, 10.0, 0.0));
    let still = CharacterInput::default();
    for _ in 0..60 {
        c.step(&still, &[], DT).unwrap();
    }
    let dropped = 10.0 - c.position.y;
    assert!((dropped - 4.903).abs() <= 0.01, "{dropped}");
    assert!((c.velocity.y + STANDARD_GRAVITY).abs() < 1e-9);
    assert!(!c.grounded);
}

/// Walking off a 2 m ledge: once the soles are more than a body radius
/// past the edge (here 0.9 m past it, after 1 s) nothing holds the walker
/// up, so it is in the air; it falls and lands on the floor below,
/// standing again with its soles within 1 cm of the floor.
#[test]
fn walks_off_a_ledge_and_lands() {
    let level = [
        floor(),
        block(Vec3::new(0.0, 1.0, 0.0), Vec3::new(4.0, 2.0, 4.0)),
    ];
    let mut c = walker(Vec3::new(0.0, 2.0, -1.5));
    walk(&mut c, &level, 60);
    assert!(!c.grounded, "still on the ledge at z = {}", c.position.z);
    assert!(c.position.y < 2.0, "{}", c.position.y);
    walk(&mut c, &level, 90);
    assert!(c.grounded);
    assert!(c.position.y.abs() < 0.01, "{}", c.position.y);
}

/// Standing still on a floor stays put: once the first steps have settled
/// the soles inside the 1 mm skin, another 2 s of standing moves them not
/// at all — no drift, no creeping — grounded with zero velocity.
#[test]
fn stands_still_on_a_floor() {
    let level = [floor()];
    let mut c = walker(Vec3::new(1.0, 0.001, 2.0));
    let still = CharacterInput::default();
    for _ in 0..10 {
        c.step(&still, &level, DT).unwrap();
    }
    let settled = c.position;
    assert!(settled.y > 0.0 && settled.y <= 0.002, "{}", settled.y);
    for _ in 0..120 {
        c.step(&still, &level, DT).unwrap();
    }
    assert!(c.grounded);
    assert!((c.position - settled).length() < 1e-9);
    assert!(c.velocity.length() < 1e-6);
}

/// Determinism: two walkers given the same inputs at the same steps end
/// in bit-identical states, which is what makes replays and saved games
/// reproduce a walk exactly.
#[test]
fn same_walk_twice_is_bit_identical() {
    let level = staircase();
    let mut a = walker(Vec3::new(0.0, 0.0, 3.5));
    let mut b = walker(Vec3::new(0.0, 0.0, 3.5));
    walk(&mut a, &level, 200);
    walk(&mut b, &level, 200);
    assert_eq!(a, b);
    assert_eq!(a.position.y.to_bits(), b.position.y.to_bits());
}

/// The first-person convention: yaw 0 faces −Z and a quarter turn left
/// (yaw +90°) faces −X; strafing right at yaw 0 is +X. A wish longer than
/// 1 (forward and sideways at once) is cut to walking speed.
#[test]
fn input_from_yaw_follows_the_camera() {
    let ahead = CharacterInput::from_yaw(1.0, 0.0, 0.0).wish;
    assert!((ahead - Vec3::new(0.0, 0.0, -1.0)).length() < 1e-12);
    let left = CharacterInput::from_yaw(1.0, 0.0, core::f64::consts::FRAC_PI_2).wish;
    assert!((left - Vec3::new(-1.0, 0.0, 0.0)).length() < 1e-12);
    let right = CharacterInput::from_yaw(0.0, 1.0, 0.0).wish;
    assert!((right - Vec3::X).length() < 1e-12);
    // Diagonal on open floor: still 1.4 m/s, not 1.4·√2.
    let level = [floor()];
    let mut c = walker(Vec3::new(0.0, 0.001, 0.0));
    let diagonal = CharacterInput::from_yaw(1.0, 1.0, 0.0);
    for _ in 0..30 {
        c.step(&diagonal, &level, DT).unwrap();
    }
    let v = Vec3::new(c.velocity.x, 0.0, c.velocity.z).length();
    assert!((v - 1.4).abs() < 1e-6, "{v}");
}

/// The defaults are real-world figures: 0.3 m radius, 1.75 m tall, eyes
/// at 1.6 m, 1.4 m/s, 0.2 m step, 45° and standard gravity. They pass
/// validation, and the eye sits 1.6 m above the soles.
#[test]
fn default_settings_are_a_person() {
    let s = CharacterSettings::default();
    assert_eq!((s.radius, s.height, s.eye_height), (0.3, 1.75, 1.6));
    assert_eq!((s.walk_speed, s.step_height), (1.4, 0.2));
    assert!((s.min_ground_normal_y() - core::f64::consts::FRAC_1_SQRT_2).abs() < 1e-12);
    assert_eq!(s.validate(), Ok(()));
    let c = walker(Vec3::new(1.0, 2.0, 3.0));
    assert_eq!(c.eye(), Vec3::new(1.0, 3.6, 3.0));
}

/// The standing capsule is the body's shape: with soles at height 2 m, a
/// 0.3 m radius and 1.75 m height, its lower sphere centre is 0.3 m above
/// the soles (2.3 m) and its upper one 0.3 m below the head (3.45 m), so
/// the capsule spans exactly the soles to the top of the head.
#[test]
fn capsule_at_spans_soles_to_head() {
    let s = CharacterSettings::default();
    let c = s.capsule_at(Vec3::new(1.0, 2.0, -1.0));
    assert_eq!(c.radius, 0.3);
    assert!((c.a - Vec3::new(1.0, 2.3, -1.0)).length() < 1e-12);
    assert!((c.b - Vec3::new(1.0, 3.45, -1.0)).length() < 1e-12);
    assert!((c.a.y - c.radius - 2.0).abs() < 1e-12);
    assert!((c.b.y + c.radius - 3.75).abs() < 1e-12);
}

/// Settings no body could have are refused: a capsule shorter than its
/// own width, a slope limit of 90°, a step taller than the body, or a
/// non-finite start. A step of zero or negative time is refused too.
#[test]
fn impossible_bodies_and_steps_are_refused() {
    let base = CharacterSettings::default();
    for bad in [
        CharacterSettings {
            height: 0.5,
            ..base
        },
        CharacterSettings {
            max_slope: core::f64::consts::FRAC_PI_2,
            ..base
        },
        CharacterSettings {
            step_height: 2.0,
            ..base
        },
        CharacterSettings {
            radius: f64::NAN,
            ..base
        },
    ] {
        assert_eq!(bad.validate(), Err(PhysicsError::InvalidParameter));
    }
    assert!(CharacterController::new(Vec3::new(f64::INFINITY, 0.0, 0.0), base).is_err());
    let mut c = walker(Vec3::ZERO);
    let still = CharacterInput::default();
    assert_eq!(c.step(&still, &[], 0.0), Err(PhysicsError::InvalidTimeStep));
    assert_eq!(
        c.step(&still, &[], f64::NAN),
        Err(PhysicsError::InvalidTimeStep)
    );
}

/// A 100 × 100 grid of 10 cm floor squares, 10 × 10 m centred on the
/// origin: 20 000 triangles, a room-sized mesh.
fn big_room() -> MeshCollider {
    let (nx, nz, cell) = (100usize, 100usize, 0.1);
    let mut m = TriMesh::default();
    for j in 0..=nz {
        for i in 0..=nx {
            m.positions
                .push(Vec3::new(i as f64 * cell - 5.0, 0.0, j as f64 * cell - 5.0));
            m.normals.push(Vec3::Y);
        }
    }
    let row = (nx + 1) as u32;
    for j in 0..nz as u32 {
        for i in 0..nx as u32 {
            let a = j * row + i;
            m.indices
                .extend_from_slice(&[a, a + row, a + row + 1, a, a + row + 1, a + 1]);
            m.materials.extend_from_slice(&[0, 0]);
        }
    }
    MeshCollider::new(m).unwrap()
}

/// Advisory real-time budget: one controller step on a 20 000-triangle room
/// stays within `<= 0.2 ms` (raw per-step p99 measured via
/// `FramePacingStats::record`, isolated under `#[ignore = "realtime_budget"]`
/// for serial execution), because the BVH limits each query to the few
/// triangles near the capsule. Also verifies the 4 s walk itself.
#[test]
#[ignore = "realtime_budget"]
fn controller_step_time_room_mesh() {
    const BUDGET_MS: f64 = 0.2;
    const STEPS: usize = 240;

    let room = [big_room()];
    assert_eq!(room[0].triangle_count(), 20_000);
    let mut c = walker(Vec3::new(0.0, 0.001, 2.0));
    let input = CharacterInput::from_yaw(1.0, 0.0, 0.0);
    // Warm up caches on the first step before sampling individual steps.
    c.step(&input, &room, DT).unwrap();
    let stats = simbiguity_core::timing::FramePacingStats::record(STEPS - 1, |_| {
        c.step(&input, &room, DT).unwrap();
    });
    std::eprintln!("{}", stats.summary("controller_step_time_room_mesh"));
    assert!(c.grounded);
    // 4 s (240 steps at 60 Hz) at 1.4 m/s toward −Z.
    assert!(
        (c.position.z - (2.0 - 5.6)).abs() < 1e-6,
        "{}",
        c.position.z
    );
    stats
        .check_budget(BUDGET_MS, false, "controller_step_time_room_mesh")
        .unwrap_or_else(|e| panic!("{e}"));
    if cfg!(not(coverage)) {
        assert!(
            stats.p99_ms <= 0.2,
            "{} exceeded {BUDGET_MS:.3} ms p99 budget",
            stats.summary("controller_step_time_room_mesh"),
        );
    }
}
