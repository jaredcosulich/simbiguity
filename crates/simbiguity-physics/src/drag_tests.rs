extern crate std;

use crate::id::ParticleId;
use crate::integrate::Integrator;
use crate::world::World;
use crate::world_tests::observed_order_from_halvings;
use simbiguity_math::vec::Vec3;

const REF_MASS: f64 = 1.0;
const REF_DRAG_C: f64 = 0.1;
const REF_G: f64 = 9.81;
const REF_VX0: f64 = 10.0;
const REF_VY0: f64 = 10.0;

/// Closed-form linear-drag position `(x, y)` and velocity `(vx, vy)` at time `t`
/// for `m = 1 kg`, drag `F = -c * v` (`k = c / m`), initial velocity `(vx0, vy0)`,
/// and downward gravity `g`.
fn linear_drag_closed_form(t: f64, k: f64, vx0: f64, vy0: f64, g: f64) -> (f64, f64, f64, f64) {
    let decay = (-k * t).exp();
    let one_minus_decay = -(-k * t).exp_m1();
    let v_term = g / k;

    let x = (vx0 / k) * one_minus_decay;
    let y = ((vy0 + v_term) / k) * one_minus_decay - v_term * t;
    let vx = vx0 * decay;
    let vy = (vy0 + v_term) * decay - v_term;
    (x, y, vx, vy)
}

/// Builds a reference linear-drag projectile world (`m = 1 kg`, `c = 0.1 kg/s`,
/// `g = 9.81 m/s²`) with initial velocity `(vx0, vy0, 0)`.
fn make_drag_world(integrator: Integrator, vx0: f64, vy0: f64) -> (World, ParticleId) {
    let mut world = World::new();
    world.integrator = integrator;
    world.gravity.acceleration = Vec3::new(0.0, -REF_G, 0.0);
    let p = world.add_particle(REF_MASS, Vec3::ZERO, false).unwrap();
    world.particles[p.index()].velocity = Vec3::new(vx0, vy0, 0.0);
    world.add_drag(p, REF_DRAG_C).unwrap();
    (world, p)
}

/// Fits a quadratic through three evenly-spaced `(x, y)` trajectory samples
/// where `samples[1].1 >= 0.0` and `samples[2].1 < 0.0`, and returns the
/// interpolated `x` at the `y = 0` crossing in `u ∈ [0, 1]`.
pub(crate) fn quadratic_zero_crossing_x(samples: [(f64, f64); 3]) -> f64 {
    let [(x0, y0), (x1, y1), (x2, y2)] = samples;
    let a_y = 0.5 * (y0 - 2.0 * y1 + y2);
    let b_y = 0.5 * (y2 - y0);
    let c_y = y1;

    let u = if a_y.abs() < 1e-15 {
        -c_y / b_y
    } else {
        let disc = (b_y * b_y - 4.0 * a_y * c_y).max(0.0).sqrt();
        let r1 = (-b_y - disc) / (2.0 * a_y);
        let r2 = (-b_y + disc) / (2.0 * a_y);
        if (0.0..=1.0).contains(&r1) {
            r1
        } else {
            r2
        }
    };

    let a_x = 0.5 * (x0 - 2.0 * x1 + x2);
    let b_x = 0.5 * (x2 - x0);
    let c_x = x1;
    a_x * u * u + b_x * u + c_x
}

/// Steps `world` with time step `dt` until particle `p` crosses below `y = 0`,
/// tracking the last three `(x, y)` samples, and returns the quadratically
/// interpolated landing `x` coordinate.
pub(crate) fn step_until_landing(
    world: &mut World,
    p: ParticleId,
    dt: f64,
    mut last_three: [(f64, f64); 3],
) -> f64 {
    let mut steps = 0usize;
    loop {
        world.step(dt).unwrap();
        steps += 1;
        let pos = world.particles[p.index()].position;
        last_three = [last_three[1], last_three[2], (pos.x, pos.y)];
        if pos.y < 0.0 {
            break;
        }
        assert!(steps < 10_000, "projectile never landed");
    }
    quadratic_zero_crossing_x(last_three)
}

/// Sweeps four halving time steps on the reference linear-drag throw and returns
/// the Euclidean position error against `linear_drag_closed_form` at `t_end`.
fn measure_drag_position_errors(integrator: Integrator, dts: &[f64; 4], t_end: f64) -> [f64; 4] {
    let k = REF_DRAG_C / REF_MASS;
    let (ex, ey, _, _) = linear_drag_closed_form(t_end, k, REF_VX0, REF_VY0, REF_G);
    let mut errors = [0.0_f64; 4];
    for (i, &dt) in dts.iter().enumerate() {
        let (mut world, p) = make_drag_world(integrator, REF_VX0, REF_VY0);
        let steps = (t_end / dt).round() as usize;
        for _ in 0..steps {
            world.step(dt).unwrap();
        }
        let pos = world.particles[p.index()].position;
        errors[i] = (pos.x - ex).hypot(pos.y - ey);
    }
    errors
}

/// Verifies `quadratic_zero_crossing_x` recovers exact roots for a parabola,
/// a curved `x(u)` trajectory, a linear fallback (`a_y == 0`), and `y1 == 0`.
#[test]
fn quadratic_zero_crossing_x_interpolates_parabola_and_line() {
    // Exact parabola y = x - 0.1 x^2 with root at x = 10.0.
    let parabola = [(8.5, 1.275), (9.5, 0.475), (10.5, -0.525)];
    assert!((quadratic_zero_crossing_x(parabola) - 10.0).abs() < 1e-12);

    // Quadratic x(u) = 5 + 2u - 0.2u^2, y(u) = 0.75 - u - u^2 -> root u = 0.5, x = 5.95.
    let curved = [(2.8, 0.75), (5.0, 0.75), (6.8, -1.25)];
    assert!((quadratic_zero_crossing_x(curved) - 5.95).abs() < 1e-12);

    // Linear fallback (a_y == 0): y = 0.5 - u -> root u = 0.5, x = 1.5.
    let linear = [(0.0, 1.5), (1.0, 0.5), (2.0, -0.5)];
    assert!((quadratic_zero_crossing_x(linear) - 1.5).abs() < 1e-12);

    // Exact boundary crossing at y1 == 0 -> u = 0, x = x1 = 1.0.
    let boundary = [(0.0, 1.0), (1.0, 0.0), (2.0, -1.5)];
    assert!((quadratic_zero_crossing_x(boundary) - 1.0).abs() < 1e-12);
}

/// Verifies `linear_drag_closed_form` satisfies initial conditions at `t = 0`,
/// asymptotic terminal velocity and horizontal range at large `t`, and the
/// small-drag limit matching drag-free kinematics.
#[test]
fn linear_drag_closed_form_satisfies_initial_and_terminal_limits() {
    let k = REF_DRAG_C / REF_MASS;
    let (x0, y0, vx0, vy0) = linear_drag_closed_form(0.0, k, REF_VX0, REF_VY0, REF_G);
    assert_eq!((x0, y0, vx0, vy0), (0.0, 0.0, REF_VX0, REF_VY0));

    let (x_inf, _, vx_inf, vy_inf) = linear_drag_closed_form(400.0, k, REF_VX0, REF_VY0, REF_G);
    assert!((x_inf - REF_VX0 / k).abs() < 1e-12);
    assert!(vx_inf.abs() < 1e-12);
    assert!((vy_inf - (-REF_G / k)).abs() < 1e-12);

    let (x_free, y_free, vx_free, vy_free) =
        linear_drag_closed_form(1.0, 1e-5, REF_VX0, REF_VY0, REF_G);
    assert!((x_free - 10.0).abs() < 2e-4, "x_free={x_free}");
    assert!(
        (y_free - (10.0 - 0.5 * REF_G)).abs() < 2e-4,
        "y_free={y_free}"
    );
    assert!((vx_free - 10.0).abs() < 2e-4, "vx_free={vx_free}");
    assert!((vy_free - (10.0 - REF_G)).abs() < 2e-4, "vy_free={vy_free}");
}

/// Verifies that a thrown ball with linear air drag matches the exact closed-form
/// position and velocity at `t = 0.5`, `1.0`, and `1.5 s` (`dt = 1/240 s`).
#[test]
fn linear_drag_projectile_matches_closed_form() {
    let (mut world, p) = make_drag_world(Integrator::VelocityVerlet, REF_VX0, REF_VY0);
    let k = REF_DRAG_C / REF_MASS;
    let dt = 1.0 / 240.0;

    let checkpoints = [0.5_f64, 1.0_f64, 1.5_f64];
    let mut current_step = 0usize;

    for &t in &checkpoints {
        let target_step = (t / dt).round() as usize;
        while current_step < target_step {
            world.step(dt).unwrap();
            current_step += 1;
        }

        let pos = world.particles[p.index()].position;
        let vel = world.particles[p.index()].velocity;
        let (ex, ey, evx, evy) = linear_drag_closed_form(t, k, REF_VX0, REF_VY0, REF_G);

        assert!(
            (pos.x - ex).abs() < 1e-3,
            "at t={t} s: x={} vs exact {ex}",
            pos.x
        );
        assert!(
            (pos.y - ey).abs() < 1e-3,
            "at t={t} s: y={} vs exact {ey}",
            pos.y
        );
        assert!(
            (vel.x - evx).abs() < 1e-3,
            "at t={t} s: vx={} vs exact {evx}",
            vel.x
        );
        assert!(
            (vel.y - evy).abs() < 1e-3,
            "at t={t} s: vy={} vs exact {evy}",
            vel.y
        );

        if (t - 1.0).abs() < 1e-12 {
            assert!(
                (pos.x - 9.516258).abs() < 1e-3,
                "at t=1 s: x={} outside 9.516258 ± 1e-3",
                pos.x
            );
            assert!(
                (pos.y - 4.770751).abs() < 1e-3,
                "at t=1 s: y={} outside 4.770751 ± 1e-3",
                pos.y
            );
        }
    }
}

/// Verifies that the reference thrown ball with linear drag lands at the exact
/// range `17.912495 m` (`±5e-3`) using quadratic zero-crossing interpolation.
#[test]
fn linear_drag_projectile_range() {
    let (mut world, p) = make_drag_world(Integrator::VelocityVerlet, REF_VX0, REF_VY0);
    let range = step_until_landing(&mut world, p, 1.0 / 240.0, [(0.0, 0.0); 3]);
    let expected = 17.912495;
    assert!(
        (range - expected).abs() < 5e-3,
        "linear-drag projectile range {range:.6} m outside {expected:.6} ± 5e-3"
    );
}

/// Verifies that a ball dropped from rest under linear drag approaches its
/// terminal velocity `g/k = 98.1 m/s`, reaching `-93.2159 m/s` (`±0.01`) after 30 s.
#[test]
fn linear_drag_fall_approaches_terminal_velocity() {
    let (mut world, p) = make_drag_world(Integrator::VelocityVerlet, 0.0, 0.0);
    let k = REF_DRAG_C / REF_MASS;
    let dt = 1.0 / 240.0;
    let t_end = 30.0_f64;
    let steps = (t_end / dt).round() as usize;

    for _ in 0..steps {
        world.step(dt).unwrap();
    }

    let vy = world.particles[p.index()].velocity.y;
    let exact_vy = -(REF_G / k) * (1.0 - (-k * t_end).exp());
    assert!(
        (vy - exact_vy).abs() < 0.01,
        "vy after 30 s was {vy:.6} m/s vs closed form {exact_vy:.6} m/s"
    );
    assert!(
        (vy - (-93.2159)).abs() < 0.01,
        "vy after 30 s was {vy:.6} m/s outside -93.2159 ± 0.01"
    );
}

/// Measures the observed convergence order of velocity Verlet on the linear-drag
/// projectile across four dt halvings (`1/60`, `1/120`, `1/240`, `1/480`) at `t = 1.5 s`.
#[test]
fn linear_drag_trajectory_order() {
    let k = REF_DRAG_C / REF_MASS;
    let t_end = 1.5_f64;
    let dts = [1.0 / 60.0, 1.0 / 120.0, 1.0 / 240.0, 1.0 / 480.0];
    let errors = measure_drag_position_errors(Integrator::VelocityVerlet, &dts, t_end);
    let (ratios, median) = observed_order_from_halvings(&errors);
    std::println!(
        "Linear-drag VelocityVerlet convergence (k={k}/s, T={t_end} s): errs=[{:.3e}, {:.3e}, {:.3e}, {:.3e}] orders=[{:.3}, {:.3}, {:.3}] median={:.3}",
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
        "linear-drag VelocityVerlet observed order {median:.4} outside 2.0 ± 0.15 (ratios={ratios:?}, errors={errors:?})"
    );
}
