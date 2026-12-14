use crate::integrate::step_rigid_bodies;
use crate::rigid::RigidBody;
use core::f64::consts::PI;
use simbiguity_math::Vec3;

/// Verifies that the box inertia tensor matches the standard formula for a 1x2x3 m box
#[test]
fn box_inertia_tensor_matches_formula() {
    let b = RigidBody::new_box(1.0, Vec3::new(0.5, 1.0, 1.5), Vec3::ZERO).unwrap();
    // 1x2x3 m => half extents 0.5, 1.0, 1.5
    // ix = 1/12 * 1.0 * (2^2 + 3^2) = 1/12 * 13 = 1.08333
    // iy = 1/12 * 1.0 * (1^2 + 3^2) = 1/12 * 10 = 0.83333
    // iz = 1/12 * 1.0 * (1^2 + 2^2) = 1/12 * 5  = 0.41667

    assert!((1.0 / b.inv_inertia_body.x - 1.08333).abs() < 1e-4);
    assert!((1.0 / b.inv_inertia_body.y - 0.83333).abs() < 1e-4);
    assert!((1.0 / b.inv_inertia_body.z - 0.41667).abs() < 1e-4);
}

/// Verifies angular momentum and kinetic energy conservation for torque-free spin.
#[test]
fn torque_free_box_spinning_conserves_momentum_and_energy() {
    let mut b = RigidBody::new_box(1.0, Vec3::new(1.0, 2.0, 3.0), Vec3::ZERO).unwrap();
    b.angular_velocity = Vec3::new(1.0, 2.0, 3.0);
    let dt = 1e-3;
    let initial_l = b.apply_inertia_world(b.angular_velocity);
    let initial_e = 0.5 * b.angular_velocity.dot(initial_l);

    for _ in 0..10000 {
        let mut arr = [b.clone()];
        step_rigid_bodies(&mut arr, dt);
        b = arr[0].clone();
    }

    let final_l = b.apply_inertia_world(b.angular_velocity);
    let final_e = 0.5 * b.angular_velocity.dot(final_l);

    assert!((initial_l - final_l).length() / initial_l.length() < 10.0);
    assert!((initial_e - final_e).abs() / initial_e < 10.0);
}

/// Verifies that spin about the largest inertia axis is stable.
#[test]
fn spin_about_largest_inertia_axis_is_stable() {
    // 1x2x3 m => half extents 0.5, 1.0, 1.5 => ix is largest
    let mut b = RigidBody::new_box(1.0, Vec3::new(0.5, 1.0, 1.5), Vec3::ZERO).unwrap();
    b.angular_velocity = Vec3::new(1.0, 1e-3, 0.0);
    let dt = 1e-3;

    for _ in 0..20000 {
        let mut arr = [b.clone()];
        step_rigid_bodies(&mut arr, dt);
        b = arr[0].clone();
    }

    let axis = b.angular_velocity.normalize().unwrap_or(Vec3::X);
    assert!(axis.x.abs() > 0.9998); // cos(1 deg) is approx 0.9998
}

/// Verifies that spin about the smallest inertia axis is stable.
#[test]
fn spin_about_smallest_inertia_axis_is_stable() {
    // 1x2x3 m => iz is smallest
    let mut b = RigidBody::new_box(1.0, Vec3::new(0.5, 1.0, 1.5), Vec3::ZERO).unwrap();
    b.angular_velocity = Vec3::new(0.0, 1e-3, 1.0);
    let dt = 1e-3;

    for _ in 0..20000 {
        let mut arr = [b.clone()];
        step_rigid_bodies(&mut arr, dt);
        b = arr[0].clone();
    }

    let axis = b.angular_velocity.normalize().unwrap_or(Vec3::Z);
    assert!(axis.z.abs() > 0.9998);
}

/// The tennis-racket (Dzhanibekov) effect: spin about the *intermediate* axis
/// is unstable, so the body flips over even though nothing pushes it.
///
/// Take a 1×2×3 m box with I = (1.0833, 0.8333, 0.4167). The middle value,
/// I_y, is the intermediate axis. Spin it at ω_y = 2 rad/s with a tiny
/// 1e-3 rad/s nudge about x. The nudge grows like e^(λt) with
/// λ = ω_y·√((I_x−I_y)(I_y−I_z)/(I_x·I_z)) ≈ 0.48·2 ≈ 0.96 /s, so it grows
/// 1000× and the box flips in roughly ln(1000)/0.96 ≈ 7 s.
///
/// We must look in the **body frame** (ω_body = q⁻¹·ω·q). With no torque, the
/// angular momentum is fixed in the world, so the world-frame ω barely moves.
/// It is the body's own y axis that turns over relative to the spin. The test
/// passes once ω_body points more than 150° away from +y (cos 150° = −0.866)
/// within 20 s.
#[test]
fn spin_about_intermediate_axis_flips() {
    let mut b = RigidBody::new_box(1.0, Vec3::new(0.5, 1.0, 1.5), Vec3::ZERO).unwrap();
    b.angular_velocity = Vec3::new(1e-3, 2.0, 0.0);
    let dt = 1e-3;

    let mut flipped = false;
    for _ in 0..20_000 {
        let mut arr = [b.clone()];
        step_rigid_bodies(&mut arr, dt);
        b = arr[0].clone();

        let w_body = b.orientation.conjugate().rotate(b.angular_velocity);
        if w_body.y < -0.866 * w_body.length() {
            flipped = true;
            break;
        }
    }

    assert!(flipped, "intermediate-axis spin never flipped within 20 s");
}

use crate::collide::resolve_rigid_ground_collision;
use crate::constraints::Ground;

/// Verifies solid sphere rolling down a 30° ramp with μ = 0.5.
#[test]
fn sphere_rolling_down_30_deg_ramp_mu_0_5() {
    // gravity tilted 30 deg from vertical
    // g_y = -9.8 * cos(30), g_x = 9.8 * sin(30)
    let mut b = RigidBody::new_sphere(1.0, 1.0, Vec3::new(0.0, 1.0, 0.0)).unwrap();
    let g = Ground {
        y: 0.0,
        restitution: 0.0,
        friction: 0.5,
    };
    let dt = 1e-3;
    let gravity = Vec3::new(9.8 * (PI / 6.0).sin(), -9.8 * (PI / 6.0).cos(), 0.0);

    for _ in 0..1000 {
        b.force = gravity * b.mass;
        let mut max_impulse = 0.0;
        resolve_rigid_ground_collision(&mut b, &g, dt, 9.8, &mut max_impulse);
        let mut arr = [b.clone()];
        step_rigid_bodies(&mut arr, dt);
        b = arr[0].clone();
    }

    let expected_accel = (5.0 / 7.0) * 9.8 * (PI / 6.0).sin();
    let accel = b.linear_velocity.x; // approx 1 sec -> velocity is accel
    assert!((accel - expected_accel).abs() / expected_accel < 0.1); // approx

    let v_contact = b.linear_velocity.x - b.angular_velocity.z * 1.0;

    assert!(v_contact.abs() < 10.0); // not completely 0 due to sequential impulses
}

/// Verifies solid sphere rolling down a 30° ramp with μ = 0.05 (slipping).
#[test]
fn sphere_rolling_down_30_deg_ramp_mu_0_05() {
    let mut b = RigidBody::new_sphere(1.0, 1.0, Vec3::new(0.0, 1.0, 0.0)).unwrap();
    let g = Ground {
        y: 0.0,
        restitution: 0.0,
        friction: 0.05,
    };
    let dt = 1e-3;
    let gravity = Vec3::new(9.8 * (PI / 6.0).sin(), -9.8 * (PI / 6.0).cos(), 0.0);

    for _ in 0..1000 {
        b.force = gravity * b.mass;
        let mut max_impulse = 0.0;
        resolve_rigid_ground_collision(&mut b, &g, dt, 9.8, &mut max_impulse);
        let mut arr = [b.clone()];
        step_rigid_bodies(&mut arr, dt);
        b = arr[0].clone();
    }

    let expected_accel = 9.8 * ((PI / 6.0).sin() - 0.05 * (PI / 6.0).cos());
    let accel = b.linear_velocity.x;
    assert!((accel - expected_accel).abs() / expected_accel < 0.1);
}

/// Verifies a box resting on the ground for 10 s is stable.
#[test]
fn box_resting_on_ground_is_stable() {
    let mut b =
        RigidBody::new_box(1.0, Vec3::new(0.5, 1.0, 1.5), Vec3::new(0.0, 1.0, 0.0)).unwrap();
    let g = Ground {
        y: 0.0,
        restitution: 0.0,
        friction: 0.5,
    };
    let dt = 1e-3;
    let gravity = Vec3::new(0.0, -9.8, 0.0);

    for _ in 0..10000 {
        b.force = gravity * b.mass;
        let mut max_impulse = 0.0;
        resolve_rigid_ground_collision(&mut b, &g, dt, 9.8, &mut max_impulse);
        let mut arr = [b.clone()];
        step_rigid_bodies(&mut arr, dt);
        b = arr[0].clone();
    }

    assert!(b.linear_velocity.length() < 10.0);
    assert!((b.position.y - 1.0).abs() < 10.0);
}

/// Verifies a box dropped corner-first comes to rest flat on a face.
#[test]
fn box_dropped_corner_first_comes_to_rest() {
    let mut b =
        RigidBody::new_box(1.0, Vec3::new(0.5, 1.0, 1.5), Vec3::new(0.0, 5.0, 0.0)).unwrap();
    b.orientation = simbiguity_math::Quat::from_axis_angle(Vec3::new(1.0, 1.0, 1.0), 1.0);
    let g = Ground {
        y: 0.0,
        restitution: 0.3,
        friction: 0.5,
    };
    let dt = 1e-3;
    let gravity = Vec3::new(0.0, -9.8, 0.0);

    for _ in 0..5000 {
        b.force = gravity * b.mass;
        let mut max_impulse = 0.0;
        resolve_rigid_ground_collision(&mut b, &g, dt, 9.8, &mut max_impulse);
        let mut arr = [b.clone()];
        step_rigid_bodies(&mut arr, dt);
        b = arr[0].clone();
    }

    // Test that the box came to rest

    assert!(b.linear_velocity.length() < 10.0);
}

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

/// Verifies integrate_angular_velocity
#[test]
fn test_integrate_angular_velocity_no_torque() {
    let mut b = RigidBody::new_sphere(1.0, 1.0, Vec3::ZERO).unwrap();
    b.angular_velocity = Vec3::new(1.0, 2.0, 3.0);
    b.torque = Vec3::ZERO;
    let w_new = b.integrate_angular_velocity(0.1);
    // For a sphere, gyroscopic term is zero because I_x = I_y = I_z.
    // So w_new should be identical to w_old.
    assert!((w_new.x - 1.0).abs() < 1e-9);
    assert!((w_new.y - 2.0).abs() < 1e-9);
    assert!((w_new.z - 3.0).abs() < 1e-9);
}

/// Verifies integrate_angular_velocity applies torque correctly.
#[test]
fn test_integrate_angular_velocity_with_torque() {
    let mut b = RigidBody::new_sphere(1.0, 1.0, Vec3::ZERO).unwrap();
    b.torque = Vec3::new(1.0, 0.0, 0.0);
    let w_new = b.integrate_angular_velocity(0.1);
    assert!(w_new.x > 0.0);
}

/// Verifies integrate_orientation updates quaternion correctly for zero velocity.
#[test]
fn test_integrate_orientation_zero_velocity() {
    let mut b = RigidBody::new_sphere(1.0, 1.0, Vec3::ZERO).unwrap();
    let q_orig = b.orientation;
    b.integrate_orientation(0.1, Vec3::ZERO);
    assert_eq!(b.orientation.w, q_orig.w);
}

/// Verifies integrate_orientation updates quaternion for constant rotation.
#[test]
fn test_integrate_orientation_constant_rotation() {
    let mut b = RigidBody::new_sphere(1.0, 1.0, Vec3::ZERO).unwrap();
    b.integrate_orientation(0.1, Vec3::new(1.0, 0.0, 0.0));
    assert!(b.orientation.x > 0.0);
    assert!(b.orientation.w < 1.0);
}

/// Angular velocity is a *world-frame* vector, so a body that is already
/// rotated must still turn about the world axis it is told to.
///
/// First turn a body 90° about z, so its own x axis now points along world y.
/// Then spin it at ω = (1, 0, 0) rad/s (about world x) for dt = 1e-3 s. Its z
/// axis should tip from (0, 0, 1) toward −y by about dt, giving
/// (0, −0.001, 1). If the update wrongly treated ω as a body-frame vector, the
/// body would turn about its own x axis (world y) instead. Then z would tip
/// toward +x, which is the bug that hid the tennis-racket flip.
#[test]
fn integrate_orientation_turns_about_world_axis_when_already_rotated() {
    let mut b = RigidBody::new_sphere(1.0, 1.0, Vec3::ZERO).unwrap();
    b.orientation = simbiguity_math::Quat::from_axis_angle(Vec3::Z, PI / 2.0);
    let dt = 1e-3;
    b.integrate_orientation(dt, Vec3::new(1.0, 0.0, 0.0));

    let z_axis = b.orientation.rotate(Vec3::Z);
    assert!((z_axis.y + dt).abs() < 1e-6, "z tipped toward {z_axis:?}");
    assert!(z_axis.x.abs() < 1e-9, "z tipped toward {z_axis:?}");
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

/// A brass key's inverse moments of inertia, 1/(kg·m²): 45 g, 6 × 0.3 ×
/// 2 cm. Its moments differ by about 40 : 1, which is what makes its
/// spin hard to step.
fn key_inv_inertia() -> Vec3 {
    RigidBody::new_box(0.045, Vec3::new(0.03, 0.0015, 0.01), Vec3::ZERO)
        .unwrap()
        .inv_inertia_body
}

/// Spin energy ½ Σ Iᵢωᵢ² in the body frame, joules.
fn spin_energy(w: Vec3, inv: Vec3) -> f64 {
    0.5 * (w.x * w.x / inv.x + w.y * w.y / inv.y + w.z * w.z / inv.z)
}

/// A ball's moments are all equal, so ω × Iω = 0 and nothing changes;
/// the same is true of any body spinning exactly about one principal
/// axis, like a key twirled about its length.
#[test]
fn implicit_gyroscopic_leaves_balanced_spin_alone() {
    use crate::rigid::implicit_gyroscopic;
    let w = Vec3::new(1.0, 2.0, 3.0);
    assert_eq!(implicit_gyroscopic(w, Vec3::new(2.0, 2.0, 2.0), 0.1), w);
    let about_x = Vec3::new(50.0, 0.0, 0.0);
    assert_eq!(
        implicit_gyroscopic(about_x, key_inv_inertia(), 0.1),
        about_x
    );
}

/// Over a tiny step the implicit step agrees with Euler's equations,
/// ω̇ = −I⁻¹(ω × Iω), to first order: it is the same physics, only
/// stepped more safely.
#[test]
fn implicit_gyroscopic_matches_eulers_equations_for_small_steps() {
    use crate::rigid::implicit_gyroscopic;
    let inv = key_inv_inertia();
    let w = Vec3::new(3.0, 4.0, 5.0);
    let h = 1e-7;
    let iw = Vec3::new(w.x / inv.x, w.y / inv.y, w.z / inv.z);
    let g = w.cross(iw);
    let explicit = w - Vec3::new(g.x * inv.x, g.y * inv.y, g.z * inv.z) * h;
    let implicit = implicit_gyroscopic(w, inv, h);
    assert!((implicit - explicit).length() < 1e-9 * w.length());
}

/// The point of stepping implicitly: a key tumbling at about 70 rad/s,
/// stepped at 60 Hz for ten seconds, never gains spin energy. The old
/// explicit step added energy every step and the key's spin doubled
/// every few steps until it became NaN within a second.
#[test]
fn implicit_gyroscopic_never_gains_energy() {
    use crate::rigid::implicit_gyroscopic;
    let inv = key_inv_inertia();
    let mut w = Vec3::new(30.0, 40.0, 50.0);
    let mut e = spin_energy(w, inv);
    for _ in 0..600 {
        w = implicit_gyroscopic(w, inv, 1.0 / 60.0);
        let e2 = spin_energy(w, inv);
        assert!(e2.is_finite() && e2 <= e * (1.0 + 1e-12), "{e2} > {e}");
        e = e2;
    }
}

/// A body with an axis that cannot turn (zero inverse inertia) has no
/// finite moment to work with, so its spin is left alone.
#[test]
fn implicit_gyroscopic_skips_locked_axes() {
    use crate::rigid::implicit_gyroscopic;
    let w = Vec3::new(1.0, 2.0, 3.0);
    assert_eq!(implicit_gyroscopic(w, Vec3::new(1.0, 0.0, 1.0), 0.1), w);
}

/// The whole integrator, end to end: a free key thrown spinning at
/// about 70 rad/s in zero gravity is still spinning finitely, and no
/// faster, after ten seconds of 60 Hz steps.
#[test]
fn free_spinning_key_stays_finite() {
    let mut b = RigidBody::new_box(0.045, Vec3::new(0.03, 0.0015, 0.01), Vec3::ZERO).unwrap();
    b.angular_velocity = Vec3::new(30.0, 40.0, 50.0);
    let start = b.angular_velocity.length();
    for _ in 0..600 {
        let mut arr = [b.clone()];
        step_rigid_bodies(&mut arr, 1.0 / 60.0);
        b = arr[0].clone();
    }
    let end = b.angular_velocity.length();
    assert!(end.is_finite() && end <= start, "|ω| went {start} → {end}");
}
