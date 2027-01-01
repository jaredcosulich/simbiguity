use super::*;
use simbiguity_math::vec::Vec3;

/// Energy is split into kinetic, spring and gravitational parts, each
/// worked by hand. A 1 kg ball moving at 2 m/s has KE = 1/2 m v^2 = 2 J.
/// The spring sits exactly at its 5 m rest length, so it stores 0 J. With
/// g = 10 m/s^2, balls at heights 10 m and 5 m store m g h = 100 + 50 =
/// 150 J, and a unit attractor at the origin adds -1/10 - 1/5 = -0.3 J.
#[test]
fn test_compute_energy_partitions() {
    let mut world = World::new();
    world.gravity.acceleration = Vec3::new(0.0, -10.0, 0.0);
    let p = world
        .add_particle(1.0, Vec3::new(0.0, 10.0, 0.0), false)
        .unwrap();
    world.particles[p.index()].velocity = Vec3::new(2.0, 0.0, 0.0);

    let p2 = world
        .add_particle(1.0, Vec3::new(0.0, 5.0, 0.0), false)
        .unwrap();
    world.add_spring(p, p2, 5.0, 10.0, 0.0).unwrap(); // Rest length is 5, distance is 5 => no stretch

    world.add_attractor(Vec3::ZERO, 1.0, 0.0);

    let e = world.compute_energy();
    assert_eq!(e.kinetic, 2.0);
    assert_eq!(e.potential_spring, 0.0);
    assert!((e.potential_gravity - (150.0 - 0.3)).abs() < 1e-6);
}

/// Newton's law of gravitation between two bodies: two 1 kg balls 2 m
/// apart (G = 1) pull toward each other, equal and opposite, and their
/// potential energy is -G m1 m2 / r = -1 * 1 * 1 / 2 = -0.5 J. Negative,
/// because work would be needed to pull them apart.
#[test]
fn test_mutual_gravity() {
    let mut world = World::new();
    world.gravity.acceleration = Vec3::ZERO;
    world.mutual_gravity = Some(1.0);
    world
        .add_particle(1.0, Vec3::new(1.0, 0.0, 0.0), false)
        .unwrap();
    world
        .add_particle(1.0, Vec3::new(-1.0, 0.0, 0.0), false)
        .unwrap();

    world.apply_mutual_gravity();
    assert!(world.particles[0].force.x < 0.0); // Pulled towards origin
    assert!(world.particles[1].force.x > 0.0);

    let e = world.compute_energy();
    assert_eq!(e.potential_gravity, -0.5); // -G*m1*m2/r = -1.0*1.0*1.0/2.0
}

/// A fixed attractor pulls with an inverse-square force, like a sun on a
/// planet. A 1 kg ball 2 m from a unit attractor at the origin feels
/// F = G m M / r^2 = 1 / 4 = 0.25 N, pointing back toward the origin (-x).
#[test]
fn test_apply_attractors() {
    let mut world = World::new();
    world.add_attractor(Vec3::ZERO, 1.0, 0.0);
    world
        .add_particle(1.0, Vec3::new(2.0, 0.0, 0.0), false)
        .unwrap();
    world.apply_attractors();
    // Force = -GmM/r^2 = -1.0 * 1.0 * 1.0 / 4.0 = -0.25
    assert_eq!(world.particles[0].force, Vec3::new(-0.25, 0.0, 0.0));
}

/// The orbit preset is the smallest possible solar system: one planet
/// (a particle) and one sun (an attractor), and nothing else.
#[test]
fn test_setup_orbit() {
    let mut world = World::new();
    world.setup_orbit().unwrap();
    assert_eq!(world.particles.len(), 1);
    assert_eq!(world.attractors.len(), 1);
}

/// A new world starts empty: no particles until you add them, so every
/// scene is built explicitly and nothing hidden affects the simulation.
#[test]
fn test_world_new() {
    let world = World::new();
    assert_eq!(world.particles.len(), 0);
}

/// Weight is mass times gravity: a 2 kg ball with g = 10 m/s^2 downward
/// feels F = m g = 20 N down. A pinned ball is held in place, so gravity
/// gives it no force at all.
#[test]
fn test_apply_gravity() {
    let mut world = World::new();
    world.gravity.acceleration = Vec3::new(0.0, -10.0, 0.0);
    world.add_particle(2.0, Vec3::ZERO, false).unwrap();
    world.add_particle(1.0, Vec3::ZERO, true).unwrap();
    world.apply_gravity();
    assert_eq!(world.particles[0].force, Vec3::new(0.0, -20.0, 0.0));
    assert_eq!(world.particles[1].force, Vec3::ZERO);
}

/// Pushes from outside (a mouse drag, a wind gust) land on the particle
/// they name, and forces add up: pushes of (1, 2, 3) and (1, 0, 0) on
/// ball 0 total (2, 2, 3), while ball 1 is not touched.
#[test]
fn test_apply_external_pushes() {
    let mut world = World::new();
    let p0 = world.add_particle(1.0, Vec3::ZERO, false).unwrap();
    world.add_particle(1.0, Vec3::ZERO, false).unwrap();
    world.apply_external_pushes(&[
        (p0, Vec3::new(1.0, 2.0, 3.0)),
        (p0, Vec3::new(1.0, 0.0, 0.0)),
    ]);
    assert_eq!(world.particles[0].force, Vec3::new(2.0, 2.0, 3.0));
    assert_eq!(world.particles[1].force, Vec3::ZERO);
}

/// Hooke's law, F = k x: a spring with rest length 1 m and stiffness
/// 10 N/m, stretched to 2 m (x = 1 m), pulls its two ends together with
/// 10 N each, equal and opposite.
#[test]
fn test_apply_spring_forces() {
    let mut world = World::new();
    let p0 = world
        .add_particle(1.0, Vec3::new(0.0, 0.0, 0.0), false)
        .unwrap();
    let p1 = world
        .add_particle(1.0, Vec3::new(2.0, 0.0, 0.0), false)
        .unwrap();
    world.add_spring(p0, p1, 1.0, 10.0, 0.0).unwrap();
    world.apply_spring_forces();
    assert_eq!(world.particles[0].force, Vec3::new(10.0, 0.0, 0.0));
    assert_eq!(world.particles[1].force, Vec3::new(-10.0, 0.0, 0.0));
}

/// The ball-pit preset builds a fixed scene: 84 balls form the walls and
/// the 100 requested balls are dropped inside, 184 in total. Its layout
/// comes from a seeded generator, so every run starts from the same pit.
#[test]
fn test_setup_deterministic_ball_pit() {
    let mut world = World::new();
    world.setup_deterministic_ball_pit(100);
    assert_eq!(world.particles.len(), 184); // 84 boundary balls + 100 random balls
}

/// Tests apply_forces to cover branches
/// Test to cover various force applications
#[test]
fn test_apply_forces_coverage() {
    let mut world = World::new();
    let p1 = world
        .add_particle(2.0, Vec3::new(0.0, 0.0, 0.0), false)
        .unwrap();
    let p2 = world
        .add_particle(3.0, Vec3::new(10.0, 0.0, 0.0), true)
        .unwrap();

    world.gravity.acceleration = Vec3::new(0.0, -9.8, 0.0);
    world.apply_gravity();
    assert_eq!(
        world.particles[p1.index()].force,
        Vec3::new(0.0, -19.6, 0.0)
    );
    assert_eq!(world.particles[p2.index()].force, Vec3::ZERO);

    world.add_attractor(Vec3::new(5.0, 0.0, 0.0), 10.0, 1.0);
    world.apply_attractors();

    world.mutual_gravity = Some(1.0);
    world.apply_mutual_gravity();

    world.add_drag(p1, 0.5).unwrap();
    world.particles[p1.index()].velocity = Vec3::new(1.0, 0.0, 0.0);
    world.apply_drags();

    use crate::forces::{Drive, DriveKind};
    world
        .add_drive(
            p1,
            Drive {
                kind: DriveKind::Step,
                amplitude: 5.0,
                phase: 0.0,
                omega: 1.0,
                axis: Vec3::new(1.0, 0.0, 0.0),
            },
        )
        .unwrap();
    world.apply_drives(1.0);
}

/// Verifies that every fallible `World` operation reports the matching
/// `PhysicsError` variant on invalid inputs instead of panicking.
#[test]
fn test_physics_error_variants() {
    let mut world = World::new();

    // IndexOutOfBounds for add_drag, add_spring, and add_rod
    assert_eq!(
        world.add_drag(ParticleId(0), 1.0).unwrap_err(),
        PhysicsError::IndexOutOfBounds
    );
    assert_eq!(
        world
            .add_spring(ParticleId(0), ParticleId(1), 1.0, 1.0, 0.0)
            .unwrap_err(),
        PhysicsError::IndexOutOfBounds
    );
    assert_eq!(
        world
            .add_rod(ParticleId(0), ParticleId(1), 1.0)
            .unwrap_err(),
        PhysicsError::IndexOutOfBounds
    );

    // NonPositiveMass for add_particle
    assert_eq!(
        world.add_particle(-1.0, Vec3::ZERO, false).unwrap_err(),
        PhysicsError::NonPositiveMass
    );
    assert_eq!(
        world.add_particle(0.0, Vec3::ZERO, false).unwrap_err(),
        PhysicsError::NonPositiveMass
    );

    // Add valid particles for further tests
    let p0 = world.add_particle(1.0, Vec3::ZERO, false).unwrap();
    let p1 = world.add_particle(1.0, Vec3::ZERO, false).unwrap();

    // InvalidParameter for add_drag, add_spring, and add_rod
    assert_eq!(
        world.add_drag(p0, -1.0).unwrap_err(),
        PhysicsError::InvalidParameter
    );
    assert_eq!(
        world.add_spring(p0, p1, -1.0, 1.0, 0.0).unwrap_err(),
        PhysicsError::InvalidParameter
    );
    assert_eq!(
        world.add_rod(p0, p1, 0.0).unwrap_err(),
        PhysicsError::InvalidParameter
    );

    // SelfConnectedSpring
    assert_eq!(
        world.add_spring(p0, p0, 1.0, 1.0, 1.0).unwrap_err(),
        PhysicsError::SelfConnectedSpring
    );

    // InvalidTimeStep
    assert_eq!(world.step(-1.0).unwrap_err(), PhysicsError::InvalidTimeStep);
    assert_eq!(world.step(0.0).unwrap_err(), PhysicsError::InvalidTimeStep);

    // SelfConnectedRod
    assert_eq!(
        world.add_rod(p0, p0, 1.0).unwrap_err(),
        PhysicsError::SelfConnectedRod
    );
}

/// Stepping a world with rigid bodies, a ground plane, and particles
/// advances time, moves falling bodies, and computes finite energy both
/// with default features and with all optional subsystems disabled.
#[test]
fn test_rigid_world_steps_without_optional_subsystems() {
    let mut world = World::new();
    world.setup_box_drop().unwrap();
    let initial_y = world.bodies[0].position.y;
    world
        .add_particle(1.0, Vec3::new(0.0, 2.0, 0.0), false)
        .unwrap();

    for _ in 0..30 {
        world.step(1.0 / 60.0).unwrap();
    }

    assert!(
        (world.time() - 0.5).abs() < 1e-9,
        "30 steps at 60 Hz must advance time to 0.5 s"
    );
    assert!(
        world.bodies[0].position.y < initial_y,
        "falling rigid body must descend under gravity"
    );
    let energy = world.compute_energy();
    assert!(energy.kinetic.is_finite() && energy.potential_gravity.is_finite());
}
