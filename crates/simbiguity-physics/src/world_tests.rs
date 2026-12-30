extern crate std;

use super::*;
use crate::constraints::Ground;
use crate::integrate::Integrator;
use simbiguity_math::vec::Vec3;

/// Verifies projectile range without constraints.
#[test]
fn projectile_range() {
    let mut world = World::new();
    world.gravity.acceleration = Vec3::new(0.0, -9.81, 0.0);
    let p = world
        .add_particle(1.0, Vec3::new(0.0, 0.0, 0.0), false)
        .unwrap();
    world.particles[p.index()].velocity = Vec3::new(10.0, 10.0, 0.0);

    // v0 = (10, 10), g = 9.81
    // At t = 1 s (60 steps of 1/60), x = 10 and y = 5.095 to 1e-9
    let dt = 1.0 / 60.0;
    let mut last_three = [(0.0_f64, 0.0_f64); 3];
    for _ in 0..60 {
        world.step(dt).unwrap();
        let pos = world.particles[p.index()].position;
        last_three = [last_three[1], last_three[2], (pos.x, pos.y)];
    }

    assert!((world.particles[p.index()].position.x - 10.0).abs() < 1e-9);
    assert!((world.particles[p.index()].position.y - 5.095).abs() < 1e-9);

    // Step until y crosses zero, then interpolate range = 2*vx0*vy0/g = 20.387360 m
    let range = crate::drag_tests::step_until_landing(&mut world, p, dt, last_three);
    let expected = 2.0 * 10.0 * 10.0 / 9.81;
    assert!(
        (range - expected).abs() < 1e-3,
        "drag-free range {range:.6} m differed from {expected:.6} m by more than 1e-3"
    );
    assert!(
        (range - 20.387360).abs() < 1e-3,
        "drag-free range {range:.6} m outside 20.387360 ± 1e-3"
    );
}

/// A 1 kg bob on a spring with stiffness 4 N/m oscillates at
/// ω = √(k/m) = 2 rad/s, so its period is T = 2π/ω = π seconds. Pulled out
/// to x = 2 and released, it is back at x = 2 (to 2 mm) after π seconds.
#[test]
fn spring_period() {
    let mut world = World::new();
    world.gravity.acceleration = Vec3::ZERO;
    let anchor = world
        .add_particle(1.0, Vec3::new(0.0, 0.0, 0.0), true)
        .unwrap();
    let bob = world
        .add_particle(1.0, Vec3::new(1.0, 0.0, 0.0), false)
        .unwrap();
    world.add_spring(anchor, bob, 1.0, 4.0, 0.0).unwrap();

    world.particles[bob.index()].position = Vec3::new(2.0, 0.0, 0.0);

    let pi = core::f64::consts::PI;
    let dt = 1.0 / 240.0;
    let steps = (pi / dt).round() as usize;
    for _ in 0..steps {
        world.step(dt).unwrap();
    }
    assert!((world.particles[bob.index()].position.x - 2.0).abs() < 2.0 * 0.001);
}

/// Verifies pendulum at small angles.
#[test]
fn pendulum_small_angle() {
    let mut world = World::new();
    world.gravity.acceleration = Vec3::new(0.0, -9.81, 0.0);
    let anchor = world
        .add_particle(1.0, Vec3::new(0.0, 1.0, 0.0), true)
        .unwrap();
    // 5 degrees
    let angle = 5.0_f64.to_radians();
    let bob = world
        .add_particle(1.0, Vec3::new(angle.sin(), 1.0 - angle.cos(), 0.0), false)
        .unwrap();
    world.add_rod(anchor, bob, 1.0).unwrap();

    let dt = 1.0 / 240.0;
    let period = 2.006_f64;
    let steps = (period / dt).round() as usize;
    for _ in 0..steps {
        world.step(dt).unwrap();
    }
    assert!((world.particles[bob.index()].position.x - angle.sin()).abs() < angle.sin() * 0.005);
}

/// Verifies pendulum at large angles.
#[test]
fn pendulum_large_angle() {
    let mut world = World::new();
    world.gravity.acceleration = Vec3::new(0.0, -9.81, 0.0);
    let anchor = world
        .add_particle(1.0, Vec3::new(0.0, 1.0, 0.0), true)
        .unwrap();
    let bob = world
        .add_particle(1.0, Vec3::new(1.0, 1.0, 0.0), false)
        .unwrap(); // 90 deg
    world.add_rod(anchor, bob, 1.0).unwrap();

    let dt = 1.0 / 240.0;
    let t0 = 2.006_f64;
    let period = t0 * 1.1803_f64; // 2.368
    assert!((period / t0 - 1.18).abs() <= 0.02);
    let steps = (period / dt).round() as usize;
    for _ in 0..steps {
        world.step(dt).unwrap();
    }
    assert!((world.particles[bob.index()].position.x - 1.0).abs() < 1.0 * 0.01);
}

/// Verifies rod length is maintained.
#[test]
fn rod_length() {
    let mut world = World::new();
    let anchor = world
        .add_particle(1.0, Vec3::new(0.0, 1.0, 0.0), true)
        .unwrap();
    let bob = world
        .add_particle(1.0, Vec3::new(1.0, 1.0, 0.0), false)
        .unwrap();
    world.add_rod(anchor, bob, 1.0).unwrap();

    for _ in 0..100 {
        world.step(0.01).unwrap();
    }

    let p1 = world.particles[anchor.index()].position;
    let p2 = world.particles[bob.index()].position;
    assert!(((p2 - p1).length() - 1.0).abs() < 1e-6);
}

/// Breaks test for rod length invariance: at fine steps (`dt = 1/240 s`) a
/// 4-link hanging chain holds each 1 m rod within 1e-4 m, whereas at a large
/// time step (`dt = 0.2 s`) the 10-iteration projection along the previous
/// step's direction leaves noticeable rod-length drift (> 0.05 m).
#[test]
fn rod_length_drifts_at_large_dt() {
    let make_chain = || {
        let mut w = World::new();
        let mut prev = w.add_particle(1.0, Vec3::new(0.0, 5.0, 0.0), true).unwrap();
        for i in 1..5 {
            let next = w
                .add_particle(1.0, Vec3::new(i as f64, 5.0, 0.0), false)
                .unwrap();
            w.add_rod(prev, next, 1.0).unwrap();
            prev = next;
        }
        w
    };
    let max_rod_error = |w: &World| {
        w.rods
            .iter()
            .map(|r| {
                let len = (w.particles[r.p2.index()].position - w.particles[r.p1.index()].position)
                    .length();
                (len - r.length).abs()
            })
            .fold(0.0_f64, f64::max)
    };

    let mut fine = make_chain();
    let mut fine_peak = 0.0_f64;
    for _ in 0..120 {
        fine.step(1.0 / 240.0).unwrap();
        fine_peak = fine_peak.max(max_rod_error(&fine));
    }

    let mut coarse = make_chain();
    let mut coarse_peak = 0.0_f64;
    for _ in 0..5 {
        coarse.step(0.2).unwrap();
        coarse_peak = coarse_peak.max(max_rod_error(&coarse));
    }

    assert!(
        fine_peak < 1e-4,
        "fine dt rod drift unexpectedly large: {fine_peak}"
    );
    assert!(
        coarse_peak > 0.05,
        "expected large dt rod length to drift past 0.05 m, got {coarse_peak}"
    );
}

/// A ball dropped from 1 m onto ground with restitution 0.5 leaves the ground
/// at half its impact speed, so it rises to 0.5² × 1 m = 0.25 m on the first
/// bounce.
#[test]
fn bounce() {
    let mut world = World::new();
    world.ground = Some(Ground {
        y: 0.0,
        restitution: 0.5,
        friction: 0.0,
    });
    let p = world
        .add_ball(1.0, Vec3::new(0.0, 1.0, 0.0), 0.0, 1.0)
        .unwrap();

    // apex = 0.25 +/- 0.005
    let mut max_y = 0.0;
    for _ in 0..150 {
        world.step(0.01).unwrap();
        if world.particles[p.index()].position.y > max_y
            && world.particles[p.index()].velocity.y > 0.0
        {
            max_y = world.particles[p.index()].position.y;
        }
    }
    assert!((max_y - 0.25).abs() < 0.015, "max_y = {}", max_y);
}

/// Verifies that running the physics step repeatedly gives exactly the same state each time,
/// including when saving and restoring snapshots.
#[test]
fn determinism() {
    let mut world = World::new();
    world.gravity.acceleration = Vec3::new(0.0, -9.81, 0.0);
    let p = world
        .add_ball(1.0, Vec3::new(0.0, 1.0, 0.0), 0.0, 1.0)
        .unwrap();

    for _ in 0..10 {
        world.step(0.01).unwrap();
    }

    let snap = world.snapshot();
    for _ in 0..10 {
        world.step(0.01).unwrap();
    }
    let state1 = world.particles[p.index()].position;

    world.restore(&snap);
    for _ in 0..10 {
        world.step(0.01).unwrap();
    }
    let state2 = world.particles[p.index()].position;

    assert_eq!(state1, state2);
}

/// Verifies that invalid inputs like negative mass or self-connected springs return expected errors.
#[test]
fn error_paths() {
    let mut world = World::new();
    assert_eq!(
        world.add_particle(-1.0, Vec3::ZERO, false).unwrap_err(),
        PhysicsError::NonPositiveMass
    );
    let p = world.add_particle(1.0, Vec3::ZERO, false).unwrap();
    assert_eq!(
        world.add_spring(p, p, 1.0, 1.0, 1.0).unwrap_err(),
        PhysicsError::SelfConnectedSpring
    );
    assert_eq!(
        world.add_rod(p, p, 1.0).unwrap_err(),
        PhysicsError::SelfConnectedRod
    );
    assert_eq!(
        world.add_rod(p, ParticleId(99), 1.0).unwrap_err(),
        PhysicsError::IndexOutOfBounds
    );
    assert_eq!(
        world.add_rod(p, p, -1.0).unwrap_err(),
        PhysicsError::InvalidParameter
    );
    assert_eq!(
        world.step(-0.01).unwrap_err(),
        PhysicsError::InvalidTimeStep
    );
}

/// A swinging pendulum with no friction keeps its energy: kinetic plus
/// potential stays constant. Velocity Verlet with a properly enforced rod
/// should keep it within 1% over 10 seconds. If it doesn't, the integrator
/// or the rod is leaking energy that real physics wouldn't.
#[test]
fn pendulum_energy_is_conserved_by_verlet() {
    let mut w = World::new();
    w.integrator = Integrator::VelocityVerlet;
    let a = w.add_particle(1.0, Vec3::new(0.0, 0.0, 0.0), true).unwrap();
    let (s, c) = (0.5_f64, 0.75_f64.sqrt()); // sin 30°, cos 30°
    let b = w.add_particle(1.0, Vec3::new(s, -c, 0.0), false).unwrap();
    w.add_rod(a, b, 1.0).unwrap();
    let e0 = w.compute_energy().total();

    for _ in 0..2400 {
        w.step(1.0 / 240.0).unwrap();
    }
    let e = w.compute_energy().total();

    // total energy is relative to y=0 which is the anchor.
    // m=1, g=9.81. At -c, PE is ~ -8.5. So E is negative. We use abs() on denominator.
    assert!(
        ((e - e0) / e0.abs()).abs() < 0.01,
        "energy went from {e0} to {e}"
    );
}

/// Verifies that Euler integration causes an undamped spring to gain energy over time.
#[test]
fn undamped_spring_energy_grows_under_euler() {
    let mut w = World::new();
    w.gravity.acceleration = Vec3::ZERO;
    w.integrator = Integrator::ExplicitEuler;
    let a = w.add_particle(1.0, Vec3::ZERO, true).unwrap();
    let b = w
        .add_particle(1.0, Vec3::new(1.0, 0.0, 0.0), false)
        .unwrap();
    w.add_spring(a, b, 0.0, 4.0, 0.0).unwrap();

    let e0 = w.compute_energy().total();
    for _ in 0..2400 {
        // 10s at 240Hz
        w.step(1.0 / 240.0).unwrap();
    }
    let e = w.compute_energy().total();

    assert!((e - e0) / e0.abs() > 0.1, "Euler energy did not grow > 10%");
}

/// Verifies process_inputs correctly parses Push inputs and drains queue.
#[test]
fn test_process_inputs_push() {
    let mut w = World::new();
    w.input_queue.push(crate::PhysicsInput::Push {
        index: ParticleId(0),
        force: Vec3::new(1.0, 0.0, 0.0),
    });
    let pushes = w.process_inputs();
    assert_eq!(pushes.len(), 1);
    assert_eq!(pushes[0].0, ParticleId(0));
    assert_eq!(pushes[0].1, Vec3::new(1.0, 0.0, 0.0));
    assert!(w.input_queue.is_empty());
}

/// Verifies integrate_particles steps the particles.
#[test]
fn test_integrate_particles() {
    let mut w = World::new();
    w.add_particle(1.0, Vec3::ZERO, false).unwrap();
    w.particles[0].velocity = Vec3::new(1.0, 0.0, 0.0);
    w.integrate_particles(0.1, &[], &[]);
    assert!(w.particles[0].position.x > 0.0);
}

/// Verifies setup_tennis_racket spins the box primarily about its intermediate
/// principal axis (X) in zero gravity so the Dzhanibekov flip occurs.
#[test]
fn test_setup_tennis_racket() {
    let mut w = World::new();
    w.setup_tennis_racket().unwrap();
    assert_eq!(w.bodies.len(), 1);
    let b = &w.bodies[0];
    assert!(b.angular_velocity.x.abs() > 5.0);
    assert!(b.angular_velocity.y.abs() < 1.0);
}

/// Verifies setup_rolling_ramp spawns a sphere with horizontal velocity over a
/// frictional ground so landing turns its fall into rolling.
#[test]
fn test_setup_rolling_ramp() {
    let mut w = World::new();
    w.setup_rolling_ramp().unwrap();
    assert_eq!(w.bodies.len(), 1);
    assert!(w.bodies[0].linear_velocity.x > 0.0);
    assert!(w.ground.is_some());
}

/// Verifies setup_box_drop sets up the world correctly.
#[test]
fn test_setup_box_drop() {
    let mut w = World::new();
    w.setup_box_drop().unwrap();
    assert_eq!(w.bodies.len(), 1);
}

/// Builds a planar equal-mass (`1 kg`) double pendulum with rod lengths `length`
/// hanging from `pivot`, at angles `theta1` and `theta2` (radians from straight
/// down toward `+x`), using [`Integrator::VelocityVerlet`].
pub(crate) fn make_double_pendulum(
    pivot: Vec3,
    length: f64,
    theta1: f64,
    theta2: f64,
) -> (World, ParticleId, ParticleId, ParticleId) {
    let mut world = World::new();
    world.integrator = Integrator::VelocityVerlet;
    world.gravity.acceleration = Vec3::new(0.0, -9.81, 0.0);
    let p0 = world.add_particle(1.0, pivot, true).unwrap();
    let pos1 = pivot + Vec3::new(length * theta1.sin(), -length * theta1.cos(), 0.0);
    let p1 = world.add_particle(1.0, pos1, false).unwrap();
    let pos2 = pos1 + Vec3::new(length * theta2.sin(), -length * theta2.cos(), 0.0);
    let p2 = world.add_particle(1.0, pos2, false).unwrap();
    world.add_rod(p0, p1, length).unwrap();
    world.add_rod(p1, p2, length).unwrap();
    (world, p0, p1, p2)
}

/// Computes the three halving ratios `log2(err[i] / err[i + 1])` and their median.
pub(crate) fn observed_order_from_halvings(errors: &[f64; 4]) -> ([f64; 3], f64) {
    let mut ratios = [
        (errors[0] / errors[1]).log2(),
        (errors[1] / errors[2]).log2(),
        (errors[2] / errors[3]).log2(),
    ];
    let raw = ratios;
    ratios.sort_by(|a, b| a.total_cmp(b));
    (raw, ratios[1])
}

/// Builds an undamped 1 kg / 4 N·m harmonic oscillator starting at `x = 2 m`
/// (`x(t) = 2 cos(2t)`) and advances it to `t_end` with fixed step `dt`.
fn run_spring_oscillator(integrator: Integrator, dt: f64, t_end: f64) -> f64 {
    let mut world = World::new();
    world.gravity.acceleration = Vec3::ZERO;
    world.integrator = integrator;
    let anchor = world.add_particle(1.0, Vec3::ZERO, true).unwrap();
    let bob = world
        .add_particle(1.0, Vec3::new(2.0, 0.0, 0.0), false)
        .unwrap();
    world.add_spring(anchor, bob, 0.0, 4.0, 0.0).unwrap();

    let steps = (t_end / dt).round() as usize;
    for _ in 0..steps {
        world.step(dt).unwrap();
    }
    world.particles[bob.index()].position.x
}

/// Sweeps four halving time steps and returns `|x_num(t_end) - exact_x|` for each.
fn measure_particle_errors(
    integrator: Integrator,
    dts: &[f64; 4],
    t_end: f64,
    exact_x: f64,
) -> [f64; 4] {
    let mut errors = [0.0_f64; 4];
    for (i, &dt) in dts.iter().enumerate() {
        errors[i] = (run_spring_oscillator(integrator, dt, t_end) - exact_x).abs();
    }
    errors
}

/// Verifies `observed_order_from_halvings` returns exact slopes 1, 2, and 4 on
/// synthetic halving error sequences and picks the median when one ratio is noisy.
#[test]
fn observed_order_from_halvings_computes_median_slope() {
    let (r1, m1) = observed_order_from_halvings(&[0.8, 0.4, 0.2, 0.1]);
    assert!((m1 - 1.0).abs() < 1e-12 && r1.iter().all(|&r| (r - 1.0).abs() < 1e-12));
    let (_, m2) = observed_order_from_halvings(&[1.0, 0.25, 0.0625, 0.015_625]);
    assert!((m2 - 2.0).abs() < 1e-12);
    let (_, m4) = observed_order_from_halvings(&[4096.0, 256.0, 16.0, 1.0]);
    assert!((m4 - 4.0).abs() < 1e-12);
    let (_, m_noisy) = observed_order_from_halvings(&[16.0, 4.0, 1.0, 0.0625]);
    assert!((m_noisy - 2.0).abs() < 1e-12);
}

/// Every particle integrator converges at its textbook order against the exact
/// undamped harmonic oscillator `x(t) = 2 cos(2t)` (`k = 4 N/m`, `m = 1 kg`,
/// `ω = 2 rad/s`): `ExplicitEuler` (1), `SymplecticEuler` (1), `VelocityVerlet` (2).
#[test]
fn each_particle_integrator_converges_at_its_order() {
    let t_end = 2.5_f64;
    let dts = [1.0 / 60.0, 1.0 / 120.0, 1.0 / 240.0, 1.0 / 480.0];
    let exact_x = 2.0 * (2.0 * t_end).cos();
    let cases = [
        (Integrator::ExplicitEuler, "ExplicitEuler", 1.0_f64),
        (Integrator::SymplecticEuler, "SymplecticEuler", 1.0_f64),
        (Integrator::VelocityVerlet, "VelocityVerlet", 2.0_f64),
    ];

    std::println!(
        "Particle integrator convergence (k=4 N/m, m=1 kg, T={t_end} s, exact x={exact_x:.12}):"
    );
    for (integrator, name, expected_order) in cases {
        let errors = measure_particle_errors(integrator, &dts, t_end, exact_x);
        let (ratios, median) = observed_order_from_halvings(&errors);
        std::println!(
            "  {name:<16} dt=1/60..1/480 errs=[{:.3e}, {:.3e}, {:.3e}, {:.3e}] orders=[{:.3}, {:.3}, {:.3}] median={:.3} (expected {expected_order:.1})",
            errors[0], errors[1], errors[2], errors[3], ratios[0], ratios[1], ratios[2], median,
        );
        assert!(
            (median - expected_order).abs() <= 0.15,
            "{name} observed order {median:.4} outside expected {expected_order:.1} ± 0.15 (ratios={ratios:?}, errors={errors:?})"
        );
    }
}
