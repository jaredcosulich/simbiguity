extern crate std;

use core::f64::consts::{FRAC_PI_4, SQRT_2, TAU};

use crate::id::ParticleId;
use crate::world::World;
use crate::world_tests::make_double_pendulum;
use simbiguity_math::vec::Vec3;

const G: f64 = 9.81;
const DT: f64 = 1.0 / 240.0;

/// Returns the two rod angles `(theta1, theta2)` in radians measured from
/// straight down (`-y`) toward `+x`.
fn rod_angles(world: &World, p0: ParticleId, p1: ParticleId, p2: ParticleId) -> (f64, f64) {
    let d1 = world.particles[p1.index()].position - world.particles[p0.index()].position;
    let d2 = world.particles[p2.index()].position - world.particles[p1.index()].position;
    (d1.x.atan2(-d1.y), d2.x.atan2(-d2.y))
}

/// Projects `(theta1, theta2)` onto the equal-mass, equal-length normal-mode
/// eigenvectors `(1, +√2)` (slow, in-phase) and `(1, −√2)` (fast, out-of-phase),
/// returning `(q_slow, q_fast)` such that `theta1 = q_slow + q_fast` and
/// `theta2 = √2 · (q_slow − q_fast)`.
fn project_normal_modes(theta1: f64, theta2: f64) -> (f64, f64) {
    let scaled = theta2 / SQRT_2;
    (0.5 * (theta1 + scaled), 0.5 * (theta1 - scaled))
}

/// Projects `(theta1, theta2)` into normal-mode coordinates and returns
/// `(|q_started|, |q_other|)` ordered according to `slow_started`.
fn started_and_other_mode_amps(theta1: f64, theta2: f64, slow_started: bool) -> (f64, f64) {
    let (q_slow, q_fast) = project_normal_modes(theta1, theta2);
    if slow_started {
        (q_slow.abs(), q_fast.abs())
    } else {
        (q_fast.abs(), q_slow.abs())
    }
}

/// Returns the linearly interpolated timestamp in `[t_prev, t_prev + dt]`
/// where a signal crosses downward through zero (`prev > 0.0 && curr <= 0.0`),
/// or `None` if no downward zero crossing occurred in this step.
fn downward_crossing_time(t_prev: f64, prev: f64, curr: f64, dt: f64) -> Option<f64> {
    if prev > 0.0 && curr <= 0.0 {
        let frac = prev / (prev - curr);
        Some(t_prev + frac * dt)
    } else {
        None
    }
}

/// Returns the largest absolute rod-length deviation `|‖p2 − p1‖ − L|` across
/// all rods in `world` (`0.0` when there are no rods).
fn max_rod_length_error(world: &World) -> f64 {
    world
        .rods
        .iter()
        .map(|r| {
            let len = (world.particles[r.p2.index()].position
                - world.particles[r.p1.index()].position)
                .length();
            (len - r.length).abs()
        })
        .fold(0.0_f64, f64::max)
}

/// Measures the average period of `theta1` from linearly interpolated downward
/// zero crossings over 10 full cycles, and returns `(period_s, purity_ratio)`
/// where `purity_ratio = max |q_other| / max |q_started|`.
fn measure_normal_mode(
    mut world: World,
    p0: ParticleId,
    p1: ParticleId,
    p2: ParticleId,
    slow_started: bool,
    expected_period: f64,
) -> (f64, f64) {
    let (mut prev_theta1, prev_theta2) = rod_angles(&world, p0, p1, p2);
    let (mut max_started, mut max_other) =
        started_and_other_mode_amps(prev_theta1, prev_theta2, slow_started);

    let mut crossings = std::vec::Vec::with_capacity(11);
    let max_steps = ((12.0 * expected_period) / DT).ceil() as usize;

    for step in 0..max_steps {
        let t_prev = step as f64 * DT;
        world.step(DT).unwrap();
        let (theta1, theta2) = rod_angles(&world, p0, p1, p2);

        let (started, other) = started_and_other_mode_amps(theta1, theta2, slow_started);
        max_started = max_started.max(started);
        max_other = max_other.max(other);

        if let Some(t_cross) = downward_crossing_time(t_prev, prev_theta1, theta1, DT) {
            crossings.push(t_cross);
            if crossings.len() == 11 {
                break;
            }
        }
        prev_theta1 = theta1;
    }

    assert_eq!(
        crossings.len(),
        11,
        "expected 11 downward zero crossings over 10 periods, found {}",
        crossings.len()
    );
    let period = (crossings[10] - crossings[0]) / 10.0;
    let purity_ratio = max_other / max_started;
    (period, purity_ratio)
}

/// Verifies `project_normal_modes` and `started_and_other_mode_amps` isolate
/// pure slow/fast eigenvectors and recover arbitrary linear combinations.
#[test]
fn normal_mode_projection_recovers_pure_modes() {
    let a = 0.02_f64;
    let (qs, qf) = project_normal_modes(a, SQRT_2 * a);
    assert!((qs - a).abs() < 1e-15 && qf.abs() < 1e-15);

    let (qs, qf) = project_normal_modes(a, -SQRT_2 * a);
    assert!(qs.abs() < 1e-15 && (qf - a).abs() < 1e-15);

    let mix_s = 0.015;
    let mix_f = -0.007;
    let (qs, qf) = project_normal_modes(mix_s + mix_f, SQRT_2 * (mix_s - mix_f));
    assert!((qs - mix_s).abs() < 1e-15 && (qf - mix_f).abs() < 1e-15);

    let (s_amp, o_amp) = started_and_other_mode_amps(mix_s + mix_f, SQRT_2 * (mix_s - mix_f), true);
    assert!((s_amp - 0.015).abs() < 1e-15 && (o_amp - 0.007).abs() < 1e-15);

    let (s_amp, o_amp) =
        started_and_other_mode_amps(mix_s + mix_f, SQRT_2 * (mix_s - mix_f), false);
    assert!((s_amp - 0.007).abs() < 1e-15 && (o_amp - 0.015).abs() < 1e-15);
}

/// Verifies `downward_crossing_time` interpolates downward crossings (including
/// exact landings on zero) and returns `None` for upward or same-sign steps.
#[test]
fn downward_crossing_time_interpolates_and_filters() {
    let mid = downward_crossing_time(1.0, 1.0, -1.0, 0.2).unwrap();
    assert!((mid - 1.1).abs() < 1e-15);

    let asym = downward_crossing_time(2.0, 3.0, -1.0, 0.4).unwrap();
    assert!((asym - 2.3).abs() < 1e-15);

    let exact_zero = downward_crossing_time(0.5, 0.25, 0.0, 0.1).unwrap();
    assert!((exact_zero - 0.6).abs() < 1e-15);

    assert_eq!(downward_crossing_time(0.0, -0.5, 0.5, 0.1), None);
    assert_eq!(downward_crossing_time(0.0, 0.5, 0.1, 0.1), None);
    assert_eq!(downward_crossing_time(0.0, 0.0, -0.5, 0.1), None);
    assert_eq!(downward_crossing_time(0.0, -0.2, -0.5, 0.1), None);
}

/// Verifies `max_rod_length_error` returns zero on empty or exact worlds and
/// picks the worst stretch/compression across multiple rods.
#[test]
fn max_rod_length_error_tracks_worst_rod() {
    let empty = World::new();
    assert_eq!(max_rod_length_error(&empty), 0.0);

    let (mut world, _, p1, p2) = make_double_pendulum(Vec3::ZERO, 2.0, 0.0, 0.0);
    assert!(max_rod_length_error(&world) < 1e-15);

    // Stretch rod 1 by 0.05 m while rod 2 shrinks by 0.05 m.
    world.particles[p1.index()].position.y -= 0.05;
    assert!((max_rod_length_error(&world) - 0.05).abs() < 1e-12);

    // Compress rod 2 further by 0.12 m (total 0.17 m error on rod 2).
    world.particles[p2.index()].position.y += 0.12;
    assert!((max_rod_length_error(&world) - 0.17).abs() < 1e-12);
}

/// Verifies the equal-mass, equal-length (`m = 1 kg`, `l = 1 m`) double
/// pendulum's slow normal mode (`θ₂ = +√2·θ₁`, `θ₁ = 0.02 rad`) oscillates at
/// `ω² = (2 − √2)·g/l` (`T = 2.6211 s ± 0.5%`) and stays pure (`≤ 0.02`) over
/// 10 periods.
#[test]
fn double_pendulum_slow_mode_period() {
    let theta1 = 0.02_f64;
    let theta2 = SQRT_2 * theta1;
    let omega_analytic = ((2.0 - SQRT_2) * G).sqrt();
    let expected_period = TAU / omega_analytic;

    let (world, p0, p1, p2) = make_double_pendulum(Vec3::ZERO, 1.0, theta1, theta2);
    let (measured_period, purity_ratio) =
        measure_normal_mode(world, p0, p1, p2, true, expected_period);
    let rel_err = ((measured_period - expected_period) / expected_period).abs();

    std::println!(
        "double_pendulum_slow_mode_period: measured={measured_period:.6} s, analytic={expected_period:.6} s, rel_err={:.4}%, purity_ratio={purity_ratio:.6}",
        rel_err * 100.0
    );

    assert!(
        rel_err <= 0.005,
        "slow mode period {measured_period:.6} s deviated from {expected_period:.6} s by {:.4}% (> 0.5%)",
        rel_err * 100.0
    );
    assert!(
        ((measured_period - 2.6211) / 2.6211).abs() <= 0.005,
        "slow mode period {measured_period:.6} s outside 2.6211 s ± 0.5%"
    );
    assert!(
        purity_ratio <= 0.02,
        "slow mode leaked into fast mode: purity ratio {purity_ratio:.6} > 0.02"
    );
}

/// Verifies the equal-mass, equal-length (`m = 1 kg`, `l = 1 m`) double
/// pendulum's fast normal mode (`θ₂ = −√2·θ₁`, `θ₁ = 0.02 rad`) oscillates at
/// `ω² = (2 + √2)·g/l` (`T = 1.0857 s ± 0.5%`) and stays pure (`≤ 0.02`) over
/// 10 periods.
#[test]
fn double_pendulum_fast_mode_period() {
    let theta1 = 0.02_f64;
    let theta2 = -SQRT_2 * theta1;
    let omega_analytic = ((2.0 + SQRT_2) * G).sqrt();
    let expected_period = TAU / omega_analytic;

    let (world, p0, p1, p2) = make_double_pendulum(Vec3::ZERO, 1.0, theta1, theta2);
    let (measured_period, purity_ratio) =
        measure_normal_mode(world, p0, p1, p2, false, expected_period);
    let rel_err = ((measured_period - expected_period) / expected_period).abs();

    std::println!(
        "double_pendulum_fast_mode_period: measured={measured_period:.6} s, analytic={expected_period:.6} s, rel_err={:.4}%, purity_ratio={purity_ratio:.6}",
        rel_err * 100.0
    );

    assert!(
        rel_err <= 0.005,
        "fast mode period {measured_period:.6} s deviated from {expected_period:.6} s by {:.4}% (> 0.5%)",
        rel_err * 100.0
    );
    assert!(
        ((measured_period - 1.0857) / 1.0857).abs() <= 0.005,
        "fast mode period {measured_period:.6} s outside 1.0857 s ± 0.5%"
    );
    assert!(
        purity_ratio <= 0.02,
        "fast mode leaked into slow mode: purity ratio {purity_ratio:.6} > 0.02"
    );
}

/// Verifies total mechanical energy of the demo double pendulum (`l = 2 m`,
/// `m = 1 kg`, released 135° from straight down) stays within `|ΔE/E₀| ≤ 0.01`
/// over 60 s of chaotic motion at `dt = 1/240 s`.
#[test]
fn double_pendulum_energy_holds_through_chaos() {
    let pivot = Vec3::new(0.0, 5.0, 0.0);
    let release = 3.0 * FRAC_PI_4; // 135° from straight down (45° above horizontal)
    let (mut world, _, _, _) = make_double_pendulum(pivot, 2.0, release, release);

    let e0 = world.compute_energy().total();
    let steps = 60 * 240;
    let mut max_rel_err = 0.0_f64;
    let mut max_abs_err = 0.0_f64;
    let mut max_rod_err = 0.0_f64;

    for _ in 0..steps {
        world.step(DT).unwrap();
        let e = world.compute_energy().total();
        let abs_err = (e - e0).abs();
        let rel_err = abs_err / e0.abs();
        max_abs_err = max_abs_err.max(abs_err);
        max_rel_err = max_rel_err.max(rel_err);
        max_rod_err = max_rod_err.max(max_rod_length_error(&world));
    }

    std::println!(
        "double_pendulum_energy_holds_through_chaos: E0={e0:.6} J, max_|ΔE|={max_abs_err:.6} J, max_|ΔE/E0|={max_rel_err:.6}, max_rod_err={max_rod_err:.3e} m"
    );

    assert!(
        max_rel_err <= 0.01,
        "chaotic double pendulum energy drifted by max |ΔE/E0| = {max_rel_err:.6} (> 0.01), E0 = {e0:.6} J, max |ΔE| = {max_abs_err:.6} J"
    );
}
