extern crate std;

use crate::error::PhysicsError;
use crate::id::ParticleId;
use crate::integrate::Integrator;
use crate::world::World;
use crate::world_tests::observed_order_from_halvings;
use simbiguity_math::vec::Vec3;

const REF_MASS: f64 = 1.0;
const REF_QUAD_DRAG_C: f64 = 0.01;
const REF_G: f64 = 9.81;

/// Closed-form quadratic-drag fall `(drop, speed)` at time `t` from rest
/// for mass `m`, drag `F = -c * |v| * v`, and downward gravity `g`:
/// `v_t = sqrt(m*g/c)`, `v(t) = v_t * tanh(g*t/v_t)`,
/// `y_drop(t) = (v_t^2 / g) * ln(cosh(g*t/v_t))`.
fn quadratic_drag_fall_closed_form(t: f64, m: f64, c: f64, g: f64) -> (f64, f64) {
    let v_t = (m * g / c).sqrt();
    let u = g * t / v_t;
    let speed = v_t * u.tanh();
    let ln_cosh = u.abs() + (-2.0 * u.abs()).exp().ln_1p() - 2.0_f64.ln();
    let drop = (v_t * v_t / g) * ln_cosh;
    (drop, speed)
}

/// Builds a reference quadratic-drag world (`m = 1 kg`, `c = 0.01 kg/m`,
/// `g = 9.81 m/s²`) with initial vertical velocity `(0, vy0, 0)`.
fn make_quadratic_drag_world(integrator: Integrator, vy0: f64) -> (World, ParticleId) {
    let mut world = World::new();
    world.integrator = integrator;
    world.gravity.acceleration = Vec3::new(0.0, -REF_G, 0.0);
    let p = world.add_particle(REF_MASS, Vec3::ZERO, false).unwrap();
    world.particles[p.index()].velocity = Vec3::new(0.0, vy0, 0.0);
    world.add_quadratic_drag(p, REF_QUAD_DRAG_C).unwrap();
    (world, p)
}

/// Sweeps four halving time steps on a quadratic-drag fall from rest and
/// returns the absolute drop error against `quadratic_drag_fall_closed_form`
/// at `t_end`.
fn measure_quadratic_drag_drop_errors(
    integrator: Integrator,
    dts: &[f64; 4],
    t_end: f64,
) -> [f64; 4] {
    let (exact_drop, _) = quadratic_drag_fall_closed_form(t_end, REF_MASS, REF_QUAD_DRAG_C, REF_G);
    let mut errors = [0.0_f64; 4];
    for (i, &dt) in dts.iter().enumerate() {
        let (mut world, p) = make_quadratic_drag_world(integrator, 0.0);
        let steps = (t_end / dt).round() as usize;
        for _ in 0..steps {
            world.step(dt).unwrap();
        }
        let drop = -world.particles[p.index()].position.y;
        errors[i] = (drop - exact_drop).abs();
    }
    errors
}

/// Verifies that a ball dropped from rest under quadratic air drag follows
/// `v(t) = v_t * tanh(g * t / v_t)` and reaches `23.02248 m/s` (`±1e-3`) at
/// `t = 3 s` (`dt = 1/240 s`).
#[test]
fn quadratic_drag_fall_speed_follows_tanh() {
    let (mut world, p) = make_quadratic_drag_world(Integrator::VelocityVerlet, 0.0);
    let dt = 1.0 / 240.0;
    for _ in 0..720 {
        world.step(dt).unwrap();
    }

    let vy = world.particles[p.index()].velocity.y;
    assert!(vy < 0.0, "falling particle must move downward, got vy={vy}");
    let speed = vy.abs();
    let (_, exact_speed) = quadratic_drag_fall_closed_form(3.0, REF_MASS, REF_QUAD_DRAG_C, REF_G);
    assert!(
        (speed - exact_speed).abs() < 1e-3,
        "at t=3 s: |vy|={speed:.6} m/s vs closed form {exact_speed:.6} m/s"
    );
    assert!(
        (speed - 23.02248).abs() < 1e-3,
        "at t=3 s: |vy|={speed:.6} m/s outside 23.02248 ± 1e-3"
    );
}

/// Verifies that a ball dropped from rest under quadratic air drag follows
/// `y(t) = (v_t^2 / g) * ln(cosh(g * t / v_t))` and drops `38.85907 m`
/// (`±1e-4`) in `3 s` (`dt = 1/240 s`).
#[test]
fn quadratic_drag_fall_distance_follows_ln_cosh() {
    let (mut world, p) = make_quadratic_drag_world(Integrator::VelocityVerlet, 0.0);
    let dt = 1.0 / 240.0;
    for _ in 0..720 {
        world.step(dt).unwrap();
    }

    let drop = -world.particles[p.index()].position.y;
    let (exact_drop, _) = quadratic_drag_fall_closed_form(3.0, REF_MASS, REF_QUAD_DRAG_C, REF_G);
    assert!(
        (drop - exact_drop).abs() < 1e-4,
        "at t=3 s: drop={drop:.6} m vs closed form {exact_drop:.6} m"
    );
    assert!(
        (drop - 38.85907).abs() < 1e-4,
        "at t=3 s: drop={drop:.6} m outside 38.85907 ± 1e-4"
    );
}

/// Verifies that a ball thrown straight up at `30 m/s` under quadratic drag
/// peaks at `h_max = (v_t^2 / (2g)) * ln(1 + v0^2 / v_t^2) = 32.5493 m`
/// (`±1e-3`), well below the vacuum peak of `45.87 m`.
#[test]
fn quadratic_drag_throw_peaks_at_log_height() {
    let v0 = 30.0_f64;
    let (mut world, p) = make_quadratic_drag_world(Integrator::VelocityVerlet, v0);
    let dt = 1.0 / 240.0;
    let mut max_y = 0.0_f64;

    for _ in 0..2000 {
        world.step(dt).unwrap();
        let y = world.particles[p.index()].position.y;
        if y > max_y {
            max_y = y;
        }
        if world.particles[p.index()].velocity.y <= 0.0 {
            break;
        }
    }

    let v_t_sq = REF_MASS * REF_G / REF_QUAD_DRAG_C;
    let exact_h_max = (v_t_sq / (2.0 * REF_G)) * (1.0 + (v0 * v0) / v_t_sq).ln();
    assert!(
        (max_y - exact_h_max).abs() < 1e-3,
        "peak height {max_y:.6} m vs closed form {exact_h_max:.6} m"
    );
    assert!(
        (max_y - 32.5493).abs() < 1e-3,
        "peak height {max_y:.6} m outside 32.5493 ± 1e-3"
    );
}

/// Verifies that a ball thrown straight up at `30 m/s` under quadratic drag
/// reaches its apex (`v_y <= 0`) at `t_apex = (v_t / g) * atan(v0 / v_t) = 2.43882 s`
/// (`±0.005 s`).
#[test]
fn quadratic_drag_throw_apex_time_is_atan() {
    let v0 = 30.0_f64;
    let (mut world, p) = make_quadratic_drag_world(Integrator::VelocityVerlet, v0);
    let dt = 1.0 / 240.0;
    let mut apex_time = None;

    for _ in 0..2000 {
        world.step(dt).unwrap();
        if world.particles[p.index()].velocity.y <= 0.0 {
            apex_time = Some(world.time());
            break;
        }
    }

    let t_apex = apex_time.expect("thrown ball never reached apex");
    let v_t = (REF_MASS * REF_G / REF_QUAD_DRAG_C).sqrt();
    let exact_t_apex = (v_t / REF_G) * (v0 / v_t).atan();
    assert!(
        (t_apex - exact_t_apex).abs() < 0.005,
        "apex time {t_apex:.6} s vs closed form {exact_t_apex:.6} s"
    );
    assert!(
        (t_apex - 2.43882).abs() < 0.005,
        "apex time {t_apex:.6} s outside 2.43882 ± 0.005"
    );
}

/// Verifies that Velocity Verlet preserves second-order convergence (`2.0 ± 0.15`)
/// on quadratic-drag fall distance across four `dt` halvings (`1/60`..`1/480 s`)
/// to `t = 3 s`.
#[test]
fn quadratic_drag_trajectory_order() {
    let t_end = 3.0_f64;
    let dts = [1.0 / 60.0, 1.0 / 120.0, 1.0 / 240.0, 1.0 / 480.0];
    let errors = measure_quadratic_drag_drop_errors(Integrator::VelocityVerlet, &dts, t_end);
    let (ratios, median) = observed_order_from_halvings(&errors);
    std::println!(
        "Quadratic-drag VelocityVerlet convergence (c={REF_QUAD_DRAG_C} kg/m, T={t_end} s): errs=[{:.3e}, {:.3e}, {:.3e}, {:.3e}] orders=[{:.3}, {:.3}, {:.3}] median={:.3}",
        errors[0],
        errors[1],
        errors[2],
        errors[3],
        ratios[0],
        ratios[1],
        ratios[2],
        median,
    );

    assert!(
        (median - 2.0).abs() <= 0.15,
        "quadratic-drag VelocityVerlet observed order {median:.4} outside 2.0 ± 0.15 (ratios={ratios:?}, errors={errors:?})"
    );
}

/// Verifies that a ball falling under quadratic drag approaches terminal speed
/// `v_t = sqrt(m * g / c) = 31.3209 m/s` (`±1e-3`) after `20 s`.
#[test]
fn quadratic_drag_terminal_speed_is_root_mg_over_c() {
    let (mut world, p) = make_quadratic_drag_world(Integrator::VelocityVerlet, 0.0);
    let dt = 1.0_f64 / 240.0;
    let steps = (20.0_f64 / dt).round() as usize;
    for _ in 0..steps {
        world.step(dt).unwrap();
    }

    let speed = world.particles[p.index()].velocity.y.abs();
    let v_t = (REF_MASS * REF_G / REF_QUAD_DRAG_C).sqrt();
    assert!(
        (speed - v_t).abs() < 1e-3,
        "after 20 s: |vy|={speed:.6} m/s vs v_t={v_t:.6} m/s"
    );
    assert!(
        (speed - 31.3209).abs() < 1e-3,
        "after 20 s: |vy|={speed:.6} m/s outside 31.3209 ± 1e-3"
    );
}

/// Verifies `World::add_quadratic_drag` rejects negative, NaN, infinite
/// coefficients and out-of-bounds particle ids without mutating
/// `World::quadratic_drags`.
#[test]
fn quadratic_drag_rejects_negative_or_nan_coefficient() {
    let mut world = World::new();
    let p = world.add_particle(REF_MASS, Vec3::ZERO, false).unwrap();

    assert_eq!(
        world.add_quadratic_drag(p, -0.01),
        Err(PhysicsError::InvalidParameter)
    );
    assert_eq!(
        world.add_quadratic_drag(p, -f64::EPSILON),
        Err(PhysicsError::InvalidParameter)
    );
    assert_eq!(
        world.add_quadratic_drag(p, f64::NAN),
        Err(PhysicsError::InvalidParameter)
    );
    assert_eq!(
        world.add_quadratic_drag(p, f64::INFINITY),
        Err(PhysicsError::InvalidParameter)
    );
    assert_eq!(
        world.add_quadratic_drag(p, f64::NEG_INFINITY),
        Err(PhysicsError::InvalidParameter)
    );
    assert_eq!(
        world.add_quadratic_drag(ParticleId(99), REF_QUAD_DRAG_C),
        Err(PhysicsError::IndexOutOfBounds)
    );
    assert!(
        world.quadratic_drags.is_empty(),
        "rejected add_quadratic_drag calls must not mutate quadratic_drags"
    );
}

/// Verifies `World::apply_quadratic_drags` adds `-c * |v| * v` in 3D to
/// unpinned particles, leaves zero-velocity particles unchanged, and skips
/// pinned particles.
#[test]
fn apply_quadratic_drags_applies_opposing_force_and_skips_pinned() {
    let mut world = World::new();
    let moving = world.add_particle(1.0, Vec3::ZERO, false).unwrap();
    let stationary = world.add_particle(1.0, Vec3::ZERO, false).unwrap();
    let pinned = world.add_particle(1.0, Vec3::ZERO, true).unwrap();

    // 3-4-5 velocity vector: |v| = 5, c = 0.2 -> c * |v| = 1.0 -> F = -v.
    world.particles[moving.index()].velocity = Vec3::new(3.0, -4.0, 0.0);
    world.particles[stationary.index()].velocity = Vec3::ZERO;
    world.particles[pinned.index()].velocity = Vec3::new(10.0, 0.0, 0.0);

    world.add_quadratic_drag(moving, 0.2).unwrap();
    world.add_quadratic_drag(stationary, 0.5).unwrap();
    world.add_quadratic_drag(pinned, 0.5).unwrap();

    world.apply_quadratic_drags();

    let f_moving = world.particles[moving.index()].force;
    assert!((f_moving.x - (-3.0)).abs() < 1e-12);
    assert!((f_moving.y - 4.0).abs() < 1e-12);
    assert!(f_moving.z.abs() < 1e-12);
    assert_eq!(world.particles[stationary.index()].force, Vec3::ZERO);
    assert_eq!(world.particles[pinned.index()].force, Vec3::ZERO);
}

/// Verifies `c = 0.0` quadratic drag matches vacuum free fall and that
/// `World::snapshot` / `World::restore` preserves `quadratic_drags` cleanly.
#[test]
fn quadratic_drag_zero_coefficient_matches_vacuum_and_snapshots_roundtrip() {
    let mut world = World::new();
    let p = world.add_particle(REF_MASS, Vec3::ZERO, false).unwrap();
    world.add_quadratic_drag(p, 0.0).unwrap();

    let dt = 1.0 / 240.0;
    for _ in 0..240 {
        world.step(dt).unwrap();
    }
    let expected_y = -0.5 * REF_G * 1.0 * 1.0;
    assert!(
        (world.particles[p.index()].position.y - expected_y).abs() < 1e-9,
        "c=0 quadratic drag diverged from vacuum free fall"
    );

    let (mut snap_world, sp) = make_quadratic_drag_world(Integrator::VelocityVerlet, 0.0);
    let snap = snap_world.snapshot();
    for _ in 0..240 {
        snap_world.step(dt).unwrap();
    }
    let first_y = snap_world.particles[sp.index()].position.y;

    snap_world.restore(&snap);
    assert_eq!(snap_world.quadratic_drags.len(), 1);
    for _ in 0..240 {
        snap_world.step(dt).unwrap();
    }
    assert_eq!(snap_world.particles[sp.index()].position.y, first_y);
}
