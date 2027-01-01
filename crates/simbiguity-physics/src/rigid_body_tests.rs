//! Unit tests for [`RigidBody`] constructors, frames, shapes, materials,
//! impulses, ray casting and kinetic energy.

use crate::rigid::RigidBody;
use core::f64::consts::PI;
use simbiguity_math::Vec3;

/// Verifies new_sphere can be called
#[test]
fn test_new_sphere() {
    let b = RigidBody::new_sphere(1.0, 1.0, Vec3::ZERO).unwrap();
    assert_eq!(b.mass, 1.0);
}

/// Applying the world-space inverse inertia to a torque about x on an
/// unrotated cube gives angular acceleration about +x: a cube spins about
/// the axis you twist it around.
#[test]
fn test_apply_inv_inertia_world() {
    let b = RigidBody::new_box(1.0, Vec3::new(1.0, 1.0, 1.0), Vec3::ZERO).unwrap();
    let v = b.apply_inv_inertia_world(Vec3::new(1.0, 0.0, 0.0));
    assert!(v.x > 0.0);
}

/// A capsule's volume is a cylinder plus a whole ball (its two end caps):
/// radius 0.1 m and a 0.4 m straight part give π·0.01·0.4 + 4/3·π·0.001 =
/// 0.016755 m³. Its moment of inertia about its long axis is smaller than
/// about a crosswise one, as for a pencil.
#[test]
fn capsule_volume_and_inertia() {
    use crate::rigid::Shape;
    let shape = Shape::Capsule {
        half_height: 0.2,
        r: 0.1,
    };
    let expected = PI * 0.01 * 0.4 + 4.0 / 3.0 * PI * 0.001;
    assert!((shape.volume() - expected).abs() < 1e-12);
    let b = RigidBody::new(1.0, shape, Vec3::ZERO).unwrap();
    // Larger inverse inertia = smaller moment: the long (y) axis spins easiest.
    assert!(b.inv_inertia_body.y > b.inv_inertia_body.x);
    assert_eq!(b.inv_inertia_body.x, b.inv_inertia_body.z);
}

/// A hull's points are re-centred on their average, which becomes the
/// body's position: a tetrahedron given around (1, 1, 1) ends up with its
/// corners around the origin of its own frame.
#[test]
fn hull_points_are_recentred() {
    let pts = [
        Vec3::new(1.0, 1.0, 1.0),
        Vec3::new(2.0, 1.0, 1.0),
        Vec3::new(1.0, 2.0, 1.0),
        Vec3::new(1.0, 1.0, 2.0),
    ];
    let b = RigidBody::new_hull(1.0, &pts, Vec3::ZERO).unwrap();
    let (core, radius) = b.shape.local_core();
    let mut sum = Vec3::ZERO;
    for p in &core {
        sum += *p;
    }
    assert!(sum.length() < 1e-12);
    assert_eq!(radius, 0.0);
}

/// Shapes that cannot exist are refused: a ball of radius 0, a box with a
/// negative side, a hull of three points (flat, so it has no volume) and a
/// weightless body.
#[test]
fn impossible_bodies_are_refused() {
    use crate::rigid::Shape;
    assert!(RigidBody::new_sphere(1.0, 0.0, Vec3::ZERO).is_err());
    assert!(RigidBody::new_box(1.0, Vec3::new(1.0, -1.0, 1.0), Vec3::ZERO).is_err());
    let flat = [Vec3::ZERO, Vec3::X, Vec3::Z];
    assert!(RigidBody::new_hull(1.0, &flat, Vec3::ZERO).is_err());
    let ball = Shape::Sphere { r: 1.0 };
    assert!(RigidBody::new(0.0, ball, Vec3::ZERO).is_err());
}

/// Made of a catalog material, a body weighs density × volume: a 0.2 m pine
/// cube (500 kg/m³ × 0.008 m³) is 4 kg, and takes pine's friction 0.40.
/// Its inertia scales with the mass, so it tips the same way it would at
/// any mass.
#[test]
fn made_of_sets_mass_from_density() {
    use simbiguity_materials::Finish;
    let b = RigidBody::new_box(1.0, Vec3::new(0.1, 0.1, 0.1), Vec3::ZERO)
        .unwrap()
        .made_of("pine", Finish::Raw, 0.0)
        .unwrap();
    assert!((b.mass - 4.0).abs() < 1e-12);
    assert!((b.friction - 0.40).abs() < 1e-12);
    // Solid cube: I = m·s²/6 with side s = 0.2 m.
    assert!((1.0 / b.inv_inertia_body.x - 4.0 * 0.04 / 6.0).abs() < 1e-12);
    assert!(RigidBody::new_sphere(1.0, 1.0, Vec3::ZERO)
        .unwrap()
        .made_of("unobtainium", Finish::Raw, 0.0)
        .is_err());
}

/// A known mass overrides the solid estimate (a hollow crate weighs much
/// less than a solid block of wood), and inertia follows in proportion.
#[test]
fn with_mass_rescales_inertia() {
    let b = RigidBody::new_box(4.0, Vec3::new(0.1, 0.1, 0.1), Vec3::ZERO).unwrap();
    let i = 1.0 / b.inv_inertia_body.x;
    let light = b.with_mass(1.0).unwrap();
    assert_eq!(light.mass, 1.0);
    assert!((1.0 / light.inv_inertia_body.x - i / 4.0).abs() < 1e-12);
    assert!(light.with_mass(-1.0).is_err());
}

/// An impulse through the centre only moves a body; the same impulse off
/// to one side also spins it. 2 N·s on a 1 kg ball gives 2 m/s; applied
/// 0.5 m above the centre it also gives angular momentum r × J.
#[test]
fn impulse_off_centre_spins_the_body() {
    let mut b = RigidBody::new_sphere(1.0, 0.5, Vec3::ZERO).unwrap();
    b.apply_impulse(Vec3::new(2.0, 0.0, 0.0), Vec3::ZERO);
    assert_eq!(b.linear_velocity, Vec3::new(2.0, 0.0, 0.0));
    assert_eq!(b.angular_velocity, Vec3::ZERO);
    let mut c = RigidBody::new_sphere(1.0, 0.5, Vec3::ZERO).unwrap();
    c.apply_impulse(Vec3::new(2.0, 0.0, 0.0), Vec3::new(0.0, 0.5, 0.0));
    // r × J = (0, 0.5, 0) × (2, 0, 0) = (0, 0, −1); I = 0.4·m·r² = 0.1.
    assert!((c.angular_velocity - Vec3::new(0.0, 0.0, -10.0)).length() < 1e-9);
}

/// A ray from 5 m away straight at a ball of radius 1 hits its surface
/// 4 m along; one aimed past it misses; and one that would only hit
/// beyond `max_distance` counts as a miss. The walk demo's crosshair uses
/// this to know which object it is pointing at.
#[test]
fn ray_cast_hits_the_near_surface() {
    use simbiguity_geometry::Ray;
    let b = RigidBody::new_sphere(1.0, 1.0, Vec3::ZERO).unwrap();
    let hit = Ray::new(Vec3::new(-5.0, 0.0, 0.0), Vec3::X);
    let t = b.ray_cast(&hit, 10.0).unwrap();
    assert!((t - 4.0).abs() < 1e-4, "t = {t}");
    let miss = Ray::new(Vec3::new(-5.0, 2.0, 0.0), Vec3::X);
    assert!(b.ray_cast(&miss, 10.0).is_none());
    assert!(b.ray_cast(&hit, 3.0).is_none());
}

/// A capsule built with `new_capsule` is the same body as one built from
/// `Shape::Capsule`, and its drawing box (`half_extents`) reaches the
/// radius sideways and half the straight part plus the radius lengthways:
/// a 0.4 m straight part with radius 0.1 fits a 0.2 × 0.6 × 0.2 m box.
#[test]
fn new_capsule_and_its_bounding_half_extents() {
    use crate::rigid::Shape;
    let c = RigidBody::new_capsule(2.0, 0.2, 0.1, Vec3::ZERO).unwrap();
    assert_eq!(
        c.shape,
        Shape::Capsule {
            half_height: 0.2,
            r: 0.1
        }
    );
    assert!((c.shape.half_extents() - Vec3::new(0.1, 0.3, 0.1)).length() < 1e-12);
    let b = Shape::Box {
        half_extents: Vec3::new(1.0, 2.0, 3.0),
    };
    assert_eq!(b.half_extents(), Vec3::new(1.0, 2.0, 3.0));
}

/// A body's own frame and the world frame are related by its position and
/// turn: a point 1 m along the body's x axis, on a body at (5, 0, 0) turned
/// 90° about y, is at (5, 0, −1) in the world, and `to_local` takes it back.
#[test]
fn to_world_and_to_local_are_inverses() {
    let mut b = RigidBody::new_sphere(1.0, 0.5, Vec3::new(5.0, 0.0, 0.0)).unwrap();
    b.orientation = simbiguity_math::Quat::from_axis_angle(Vec3::Y, PI / 2.0);
    let w = b.to_world(Vec3::X);
    assert!((w - Vec3::new(5.0, 0.0, -1.0)).length() < 1e-12, "{w:?}");
    assert!((b.to_local(w) - Vec3::X).length() < 1e-12);
}

/// A wheel spinning at 2 rad/s about z with its centre still moves at
/// ω × r: the point 0.5 m above the centre moves at 1 m/s backwards along x,
/// and the centre itself does not move. Friction and bounce use this
/// velocity at each contact point.
#[test]
fn velocity_at_adds_spin() {
    let mut b = RigidBody::new_sphere(1.0, 0.5, Vec3::ZERO).unwrap();
    b.angular_velocity = Vec3::new(0.0, 0.0, 2.0);
    assert_eq!(b.velocity_at(Vec3::ZERO), Vec3::ZERO);
    assert!((b.velocity_at(Vec3::new(0.0, 0.5, 0.0)) - Vec3::new(-1.0, 0.0, 0.0)).length() < 1e-12);
}

/// Waking a sleeping body makes it simulated again and restarts its
/// still-time count, so it cannot drop straight back to sleep.
#[test]
fn wake_clears_sleep_and_still_time() {
    let mut b = RigidBody::new_sphere(1.0, 0.5, Vec3::ZERO).unwrap();
    b.sleeping = true;
    b.still_time = 3.0;
    b.wake();
    assert!(!b.sleeping);
    assert_eq!(b.still_time, 0.0);
}

/// Kinetic energy counts both moving and spinning: a 2 kg ball of radius
/// 0.5 m at 3 m/s has ½·2·9 = 9 J, and spinning at 2 rad/s adds
/// ½·(0.4·2·0.25)·4 = 0.4 J. A kinematic body reports none: it has no
/// physical mass.
#[test]
fn kinetic_energy_counts_motion_and_spin() {
    let mut b = RigidBody::new_sphere(2.0, 0.5, Vec3::ZERO).unwrap();
    b.linear_velocity = Vec3::new(3.0, 0.0, 0.0);
    assert!((b.kinetic_energy() - 9.0).abs() < 1e-12);
    b.angular_velocity = Vec3::new(0.0, 2.0, 0.0);
    assert!((b.kinetic_energy() - 9.4).abs() < 1e-12);
    let mut k =
        RigidBody::new_kinematic(crate::rigid::Shape::Sphere { r: 0.5 }, Vec3::ZERO).unwrap();
    k.linear_velocity = Vec3::X;
    assert_eq!(k.kinetic_energy(), 0.0);
}

/// A 1×2×3 m, 1 kg box spun near its intermediate axis at ω = (0.2, 2.0, 0) rad/s
/// flips every 6.89187 s according to Landau & Lifshitz §37; over four full
/// intervals at dt = 1e-3 s, implicit midpoint matches both the ±0.5% required
/// band and the ±0.05% target band.
#[test]
fn tennis_racket_flip_interval_matches_landau() {
    use crate::rigid::free_top_flip_interval;

    let mut b = RigidBody::new_box(1.0, Vec3::new(0.5, 1.0, 1.5), Vec3::ZERO).unwrap();
    b.angular_velocity = Vec3::new(0.2, 2.0, 0.0);
    let inertia = [
        1.0 / b.inv_inertia_body.x,
        1.0 / b.inv_inertia_body.y,
        1.0 / b.inv_inertia_body.z,
    ];
    let expected = free_top_flip_interval(inertia, [0.2, 2.0, 0.0]);
    assert!((expected - 6.89187).abs() < 1e-4, "closed form {expected}");

    let m = crate::rigid_tests::measure_free_top_flips(b, 1, 1e-3, 5, 45.0);
    assert_eq!(m.flip_times.len(), 5, "expected 5 flips");
    let mean_interval = (m.flip_times[4] - m.flip_times[0]) / 4.0;
    let rel_err = (mean_interval - expected).abs() / expected;
    assert!(
        rel_err <= 0.005,
        "mean flip interval {mean_interval:.6} s vs Landau {expected:.6} s (rel err {rel_err:.4e} > 0.5%)"
    );
    assert!(
        rel_err <= 0.0005,
        "mean flip interval {mean_interval:.6} s vs Landau {expected:.6} s (rel err {rel_err:.4e} > 0.05% target)"
    );
}

/// The first body-frame ω_y sign change of the 1×2×3 m box at ω = (0.2, 2.0, 0)
/// occurs at T/4 = 3.44593 s within ±0.5%.
#[test]
fn tennis_racket_first_flip_time_matches_landau() {
    use crate::rigid::free_top_first_flip_time;

    let mut b = RigidBody::new_box(1.0, Vec3::new(0.5, 1.0, 1.5), Vec3::ZERO).unwrap();
    b.angular_velocity = Vec3::new(0.2, 2.0, 0.0);
    let inertia = [
        1.0 / b.inv_inertia_body.x,
        1.0 / b.inv_inertia_body.y,
        1.0 / b.inv_inertia_body.z,
    ];
    let expected = free_top_first_flip_time(inertia, [0.2, 2.0, 0.0]);
    assert!((expected - 3.44593).abs() < 1e-4, "closed form {expected}");

    let m = crate::rigid_tests::measure_free_top_flips(b, 1, 1e-3, 1, 10.0);
    assert_eq!(m.flip_times.len(), 1);
    let rel_err = (m.flip_times[0] - expected).abs() / expected;
    assert!(
        rel_err <= 0.005,
        "first flip at {:.6} s vs Landau {expected:.6} s (rel err {rel_err:.4e})",
        m.flip_times[0]
    );
}

/// Shrinking the initial nudge tenfold to ω = (0.02, 2.0, 0) pushes the box
/// close to the separatrix (k² = 0.999792) and increases the flip interval
/// logarithmically to 11.70945 s; implicit midpoint matches within ±0.5%.
#[test]
fn tennis_racket_small_nudge_flip_interval_matches_landau() {
    use crate::rigid::free_top_flip_interval;

    let mut b = RigidBody::new_box(1.0, Vec3::new(0.5, 1.0, 1.5), Vec3::ZERO).unwrap();
    b.angular_velocity = Vec3::new(0.02, 2.0, 0.0);
    let inertia = [
        1.0 / b.inv_inertia_body.x,
        1.0 / b.inv_inertia_body.y,
        1.0 / b.inv_inertia_body.z,
    ];
    let expected = free_top_flip_interval(inertia, [0.02, 2.0, 0.0]);
    assert!((expected - 11.70945).abs() < 1e-4, "closed form {expected}");

    let m = crate::rigid_tests::measure_free_top_flips(b, 1, 1e-3, 5, 70.0);
    assert_eq!(m.flip_times.len(), 5, "expected 5 flips");
    let mean_interval = (m.flip_times[4] - m.flip_times[0]) / 4.0;
    let rel_err = (mean_interval - expected).abs() / expected;
    assert!(
        rel_err <= 0.005,
        "small-nudge mean flip interval {mean_interval:.6} s vs Landau {expected:.6} s (rel err {rel_err:.4e})"
    );
}

/// The physics demo's `World::setup_tennis_racket` box (2×6×0.4 m, ω = (10, 0.1, 0.1))
/// flips about its intermediate x axis every 1.603897 s; implicit midpoint matches
/// within ±0.5% over four intervals.
#[test]
fn demo_tennis_racket_flip_interval_matches_landau() {
    use crate::rigid::free_top_flip_interval;
    use crate::world::World;

    let mut world = World::new();
    world.setup_tennis_racket().unwrap();
    let b = world.bodies[0].clone();
    let inertia = [
        1.0 / b.inv_inertia_body.x,
        1.0 / b.inv_inertia_body.y,
        1.0 / b.inv_inertia_body.z,
    ];
    let w = b.angular_velocity;
    let expected = free_top_flip_interval(inertia, [w.x, w.y, w.z]);
    assert!((expected - 1.603897).abs() < 1e-5, "closed form {expected}");

    let m = crate::rigid_tests::measure_free_top_flips(b, 0, 1e-3, 5, 12.0);
    assert_eq!(m.flip_times.len(), 5, "expected 5 flips");
    let mean_interval = (m.flip_times[4] - m.flip_times[0]) / 4.0;
    let rel_err = (mean_interval - expected).abs() / expected;
    assert!(
        rel_err <= 0.005,
        "demo mean flip interval {mean_interval:.6} s vs Landau {expected:.6} s (rel err {rel_err:.4e})"
    );
}

/// Implicit midpoint preserves both quadratic invariants of Euler's free top:
/// rotational kinetic energy E and world-frame angular momentum magnitude |M|
/// stay within 1e-9 relative over five complete intermediate-axis flips.
#[test]
fn free_spin_conserves_energy_and_angular_momentum() {
    let mut b = RigidBody::new_box(1.0, Vec3::new(0.5, 1.0, 1.5), Vec3::ZERO).unwrap();
    b.angular_velocity = Vec3::new(0.2, 2.0, 0.0);

    let m = crate::rigid_tests::measure_free_top_flips(b, 1, 1e-3, 5, 45.0);
    assert_eq!(m.flip_times.len(), 5);
    assert!(
        m.max_rel_energy_drift <= 1e-9,
        "energy drift {:.3e} > 1e-9",
        m.max_rel_energy_drift
    );
    assert!(
        m.max_rel_momentum_drift <= 1e-9,
        "world |M| drift {:.3e} > 1e-9",
        m.max_rel_momentum_drift
    );
}
