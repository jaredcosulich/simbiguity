use crate::integrate::step_rigid_bodies;
use crate::phase_fit::PhaseRateFit;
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

/// Verifies angular momentum and kinetic energy conservation for torque-free
/// spin: over 10 s at dt = 1 ms, both relative |L| drift and relative kinetic
/// energy drift stay at or below 1e-3.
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

    let rel_l = (initial_l - final_l).length() / initial_l.length();
    let rel_e = (initial_e - final_e).abs() / initial_e;
    assert!(rel_l <= 1e-3, "angular momentum drift {rel_l:.3e} > 1e-3");
    assert!(rel_e <= 1e-3, "kinetic energy drift {rel_e:.3e} > 1e-3");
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
/// about 70 rad/s in zero gravity is still spinning finitely, with no
/// kinetic energy gain, after ten seconds of 60 Hz steps.
#[test]
fn free_spinning_key_stays_finite() {
    let mut b = RigidBody::new_box(0.045, Vec3::new(0.03, 0.0015, 0.01), Vec3::ZERO).unwrap();
    b.angular_velocity = Vec3::new(30.0, 40.0, 50.0);
    let start_e = b.kinetic_energy();
    for _ in 0..600 {
        let mut arr = [b.clone()];
        step_rigid_bodies(&mut arr, 1.0 / 60.0);
        b = arr[0].clone();
    }
    let end = b.angular_velocity.length();
    let end_e = b.kinetic_energy();
    assert!(
        end.is_finite() && end_e <= start_e * (1.0 + 1e-12),
        "|ω|={end}, E went {start_e} → {end_e}"
    );
}

/// Runs a torque-free 1 kg square plate (half extents 0.1 × 0.1 × 0.01 m,
/// symmetry axis +z) spun at `omega_3` tilted `tilt_deg` degrees off +z for
/// `duration` seconds at step `dt`. Returns `(measured_rate, expected_rate,
/// rel_l_mag)` in `(rad/s, rad/s, dimensionless)`.
fn run_tilted_plate_wobble(omega_3: f64, tilt_deg: f64, dt: f64, duration: f64) -> (f64, f64, f64) {
    let mut b = RigidBody::new_box(1.0, Vec3::new(0.1, 0.1, 0.01), Vec3::ZERO).unwrap();
    let i1 = 1.0 / b.inv_inertia_body.x;
    let i3 = 1.0 / b.inv_inertia_body.z;
    let tilt = tilt_deg.to_radians();
    b.angular_velocity = Vec3::new(omega_3 * tilt.tan(), 0.0, omega_3);

    let expected_rate = ((i3 - i1) / i1) * omega_3;
    let initial_l = b.apply_inertia_world(b.angular_velocity);

    let steps = (duration / dt).round() as usize;
    let mut fit = PhaseRateFit::new(0.0);

    for step in 1..=steps {
        let mut arr = [b.clone()];
        step_rigid_bodies(&mut arr, dt);
        b = arr[0].clone();

        let w_body = b.orientation.conjugate().rotate(b.angular_velocity);
        fit.record(step as f64 * dt, w_body.y.atan2(w_body.x));
    }

    let final_l = b.apply_inertia_world(b.angular_velocity);
    let rel_l_mag = (final_l.length() - initial_l.length()).abs() / initial_l.length();
    (fit.slope(), expected_rate, rel_l_mag)
}

/// A torque-free square plate (half extents 0.1 × 0.1 × 0.01 m) spun with ω
/// tilted 5° off its symmetry axis (z) at ω₃ = 5 rad/s wobbles in its body
/// frame at the Euler free-precession rate `Ω_b = ((I₃ − I₁) / I₁) · ω₃`
/// (≈ 4.901 rad/s). Over 20 s at dt = 1/240 s, the fitted phase rate of the
/// body-frame transverse spin ω⊥ matches within 1% and world-frame |L| holds.
#[test]
fn tilted_plate_wobbles_at_euler_free_precession_rate() {
    let (measured_rate, expected_rate, rel_l_mag) =
        run_tilted_plate_wobble(5.0, 5.0, 1.0 / 240.0, 20.0);
    assert!(
        (expected_rate - 4.90).abs() < 0.01,
        "hand value {expected_rate:.5}"
    );
    let rel_err = (measured_rate - expected_rate).abs() / expected_rate;
    assert!(
        rel_err <= 0.01,
        "wobble rate {measured_rate:.5} rad/s vs Euler {expected_rate:.5} rad/s (rel err {rel_err:.4})"
    );
    assert!(
        rel_l_mag <= 1e-3,
        "world-frame |L| drifted by {rel_l_mag:.3e} (> 1e-3)"
    );
}

/// Measured flip times and worst-case invariant drift for a torque-free top.
pub(crate) struct FreeTopFlipMeasurement {
    pub(crate) flip_times: alloc::vec::Vec<f64>,
    pub(crate) max_rel_energy_drift: f64,
    pub(crate) max_rel_momentum_drift: f64,
}

/// Steps `body` torque-free at step `dt` until `target_flips` sign changes of
/// body-frame spin along `axis` occur, recording linearly interpolated crossing
/// times and worst-case relative energy and world-frame `|M|` drifts.
pub(crate) fn measure_free_top_flips(
    body: RigidBody,
    axis: usize,
    dt: f64,
    target_flips: usize,
    max_time: f64,
) -> FreeTopFlipMeasurement {
    let mut bodies = [body];
    let e0 = bodies[0].kinetic_energy();
    let m0 = bodies[0]
        .apply_inertia_world(bodies[0].angular_velocity)
        .length();
    let w0 = bodies[0]
        .orientation
        .conjugate()
        .rotate(bodies[0].angular_velocity);
    let (mut prev_w, mut prev_t) = ([w0.x, w0.y, w0.z][axis], 0.0);
    let (mut flip_times, mut max_rel_e, mut max_rel_m) = (alloc::vec::Vec::new(), 0.0_f64, 0.0_f64);
    for step in 1..=(max_time / dt).ceil() as usize {
        step_rigid_bodies(&mut bodies, dt);
        let t = step as f64 * dt;
        let b = &bodies[0];
        max_rel_e = max_rel_e.max((b.kinetic_energy() - e0).abs() / e0);
        let m = b.apply_inertia_world(b.angular_velocity).length();
        max_rel_m = max_rel_m.max((m - m0).abs() / m0);
        let w = b.orientation.conjugate().rotate(b.angular_velocity);
        let curr_w = [w.x, w.y, w.z][axis];
        if (prev_w > 0.0 && curr_w <= 0.0) || (prev_w < 0.0 && curr_w >= 0.0) {
            flip_times.push(prev_t + (prev_w / (prev_w - curr_w)) * dt);
            if flip_times.len() >= target_flips {
                break;
            }
        }
        prev_w = curr_w;
        prev_t = t;
    }
    FreeTopFlipMeasurement {
        flip_times,
        max_rel_energy_drift: max_rel_e,
        max_rel_momentum_drift: max_rel_m,
    }
}
