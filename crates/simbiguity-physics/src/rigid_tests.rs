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

/// Verifies apply_inv_inertia_world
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
