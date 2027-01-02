//! Exact correlated random walk acceptance tests for a lone [`VicsekSim`] particle.
//!
//! A single Vicsek particle with no neighbours other than itself turns by
//! `Δθ ~ U(−η/2, +η/2)` and steps `ℓ = v₀` along the new heading each update:
//!
//! - Heading memory: `E[cos(θ_n − θ_0)] = cⁿ` with `c = sin(η/2) / (η/2)`.
//! - Mean-square displacement after `n` steps:
//!   `⟨R²⟩ = ℓ² · [n (1 + c) / (1 − c) − 2 c (1 − cⁿ) / (1 − c)²]`
//!   (Kareiva & Shigesada 1983, *Oecologia* 56:234; Codling, Plank & Benhamou
//!   2008, *J. R. Soc. Interface* 5:813).

use core::f64::consts::TAU;

use simbiguity_flocks::VicsekSim;

const DENSITY: f64 = 1e-4;
const RADIUS: f64 = 1.0;
const SPEED: f64 = 0.3;
const WALKERS: u64 = 20_000;
const HEADING_MEMORY_STEP: usize = 20;
const MSD_STEPS: usize = 100;

/// Single-step heading persistence factor `c = sin(η/2) / (η/2)` for uniform
/// angular noise `Δθ ~ U(−η/2, +η/2)`.
fn heading_memory_factor(eta: f64) -> f64 {
    if eta == 0.0 {
        1.0
    } else {
        let half = 0.5 * eta;
        half.sin() / half
    }
}

/// Closed-form Kareiva–Shigesada mean-square displacement `⟨R²⟩` after `steps`
/// steps of length `speed` with angular noise amplitude `eta`.
fn correlated_random_walk_msd(speed: f64, eta: f64, steps: usize) -> f64 {
    let n = steps as f64;
    let c = heading_memory_factor(eta);
    if (1.0 - c).abs() < 1e-15 {
        let dist = n * speed;
        dist * dist
    } else {
        let one_minus_c = 1.0 - c;
        let term1 = n * (1.0 + c) / one_minus_c;
        let term2 = 2.0 * c * (1.0 - c.powi(steps as i32)) / (one_minus_c * one_minus_c);
        speed * speed * (term1 - term2)
    }
}

/// Unwraps a single-step periodic coordinate difference `delta` on `[0, l)`
/// into the minimum-image displacement in `[-l/2, l/2]`.
fn unwrap_periodic_delta(delta: f64, l: f64) -> f64 {
    let half_l = 0.5 * l;
    if delta > half_l {
        delta - l
    } else if delta < -half_l {
        delta + l
    } else {
        delta
    }
}

/// Runs one lone [`VicsekSim`] particle for `steps` updates at noise `eta` and
/// `seed`, returning `(cos(θ_20 − θ_0), unwrapped R² after steps)`.
fn run_lone_walker(eta: f64, seed: u64, steps: usize) -> (f64, f64) {
    let mut sim =
        VicsekSim::new(1, DENSITY, RADIUS, SPEED, eta, seed).expect("valid lone VicsekSim");
    let l = sim.box_size();
    let start = sim.agents()[0];
    let theta0 = start.theta;
    let mut prev_x = start.x;
    let mut prev_y = start.y;
    let mut ux = 0.0;
    let mut uy = 0.0;
    let mut cos_at_memory_step = 0.0;

    for step_idx in 1..=steps {
        sim.step_once();
        let agent = sim.agents()[0];
        ux += unwrap_periodic_delta(agent.x - prev_x, l);
        uy += unwrap_periodic_delta(agent.y - prev_y, l);
        prev_x = agent.x;
        prev_y = agent.y;

        if step_idx == HEADING_MEMORY_STEP {
            cos_at_memory_step = (agent.theta - theta0).cos();
        }
    }

    (cos_at_memory_step, ux * ux + uy * uy)
}

/// Simulates `walkers` independent single-agent [`VicsekSim`] runs for `steps`
/// updates at angular noise `eta` (`L = 100`, `r = 1.0`, `v₀ = 0.3`), returning
/// `(mean cos(θ_20 − θ_0), mean unwrapped R² after steps)`.
fn lone_walkers(eta: f64, walkers: u64, steps: usize) -> (f64, f64) {
    assert!(
        steps >= HEADING_MEMORY_STEP,
        "steps ({steps}) must be at least {HEADING_MEMORY_STEP}"
    );
    let mut cos_sum = 0.0;
    let mut msd_sum = 0.0;

    for seed in 1..=walkers {
        let (cos_dtheta, r2) = run_lone_walker(eta, seed, steps);
        cos_sum += cos_dtheta;
        msd_sum += r2;
    }

    let count = walkers as f64;
    (cos_sum / count, msd_sum / count)
}

/// Asserts that `measured` agrees with `expected` within `max_rel_err` relative error.
fn assert_rel_close(label: &str, measured: f64, expected: f64, max_rel_err: f64) {
    let rel_err = (measured - expected).abs() / expected.abs();
    assert!(
        rel_err <= max_rel_err,
        "{label}: measured={measured:.6}, expected={expected:.6}, rel_err={:.4}% (> {:.4}%)",
        rel_err * 100.0,
        max_rel_err * 100.0
    );
}

/// Verifies heading memory `E[cos(θ_20 − θ_0)] = (sin(η/2)/(η/2))²⁰ = 0.431542 ± 0.025`
/// at `η = 1.0` rad across 20,000 lone walkers.
#[test]
fn lone_vicsek_heading_memory_decays_as_sinc_power() {
    let eta = 1.0;
    let expected = heading_memory_factor(eta).powi(HEADING_MEMORY_STEP as i32);
    assert!(
        (expected - 0.431542).abs() < 1e-6,
        "closed-form c^20 sanity check failed: {expected:.6}"
    );

    let (measured, _) = lone_walkers(eta, WALKERS, HEADING_MEMORY_STEP);
    let abs_err = (measured - expected).abs();
    assert!(
        abs_err <= 0.025,
        "heading memory at eta={eta}: measured={measured:.6}, expected={expected:.6}, abs_err={abs_err:.6} (> 0.025)"
    );
}

/// Verifies mean-square displacement `⟨R²⟩ = 328.030 ± 3%` after 100 steps at `η = 1.0` rad.
#[test]
fn lone_vicsek_msd_at_eta_1_matches_correlated_random_walk() {
    let eta = 1.0;
    let expected = correlated_random_walk_msd(SPEED, eta, MSD_STEPS);
    assert!(
        (expected - 328.030).abs() < 1e-3,
        "closed-form MSD sanity check at eta=1.0 failed: {expected:.6}"
    );

    let (_, measured) = lone_walkers(eta, WALKERS, MSD_STEPS);
    assert_rel_close("lone Vicsek MSD at eta=1.0", measured, expected, 0.03);
}

/// Verifies mean-square displacement `⟨R²⟩ = 654.109 ± 3%` after 100 steps at `η = 0.5` rad.
#[test]
fn lone_vicsek_msd_at_eta_half_matches_correlated_random_walk() {
    let eta = 0.5;
    let expected = correlated_random_walk_msd(SPEED, eta, MSD_STEPS);
    assert!(
        (expected - 654.109).abs() < 1e-3,
        "closed-form MSD sanity check at eta=0.5 failed: {expected:.6}"
    );

    let (_, measured) = lone_walkers(eta, WALKERS, MSD_STEPS);
    assert_rel_close("lone Vicsek MSD at eta=0.5", measured, expected, 0.03);
}

/// Verifies mean-square displacement `⟨R²⟩ = n ℓ² = 9.000 ± 4%` after 100 steps at full noise `η = 2π`.
#[test]
fn lone_vicsek_msd_at_full_noise_is_n_l_squared() {
    let eta = TAU;
    let expected = correlated_random_walk_msd(SPEED, eta, MSD_STEPS);
    assert!(
        (expected - 9.0).abs() < 1e-9,
        "closed-form MSD sanity check at eta=2pi failed: {expected:.9}"
    );

    let (_, measured) = lone_walkers(eta, WALKERS, MSD_STEPS);
    assert_rel_close("lone Vicsek MSD at eta=2pi", measured, expected, 0.04);
}

/// Verifies that at zero noise (`η = 0`), a lone particle walks a straight line of
/// unwrapped length `100 · 0.3 = 30.000 ± 1e-9` with its heading bit-identical to its start.
#[test]
fn lone_vicsek_heading_never_changes_at_zero_noise() {
    let expected_dist = MSD_STEPS as f64 * SPEED;
    assert!((expected_dist - 30.0).abs() < 1e-12);

    for seed in 1..=16_u64 {
        let mut sim =
            VicsekSim::new(1, DENSITY, RADIUS, SPEED, 0.0, seed).expect("valid lone VicsekSim");
        let l = sim.box_size();
        let start = sim.agents()[0];
        let theta0 = start.theta;
        let mut prev_x = start.x;
        let mut prev_y = start.y;
        let mut ux = 0.0;
        let mut uy = 0.0;

        for _ in 0..MSD_STEPS {
            sim.step_once();
            let agent = sim.agents()[0];
            assert_eq!(
                agent.theta.to_bits(),
                theta0.to_bits(),
                "zero-noise lone Vicsek heading drifted for seed {seed}: got {} ({:#018x}), expected {} ({:#018x})",
                agent.theta,
                agent.theta.to_bits(),
                theta0,
                theta0.to_bits()
            );
            ux += unwrap_periodic_delta(agent.x - prev_x, l);
            uy += unwrap_periodic_delta(agent.y - prev_y, l);
            prev_x = agent.x;
            prev_y = agent.y;
        }

        let dist = (ux * ux + uy * uy).sqrt();
        assert!(
            (dist - expected_dist).abs() <= 1e-9,
            "zero-noise lone Vicsek distance for seed {seed}: measured={dist:.12}, expected={expected_dist:.12}"
        );
    }
}

/// Verifies the closed-form heading memory and Kareiva–Shigesada MSD helpers
/// at the ballistic (`η = 0`), correlated (`η = 1.0`, `0.5`), and isotropic (`η = 2π`) limits.
#[test]
fn closed_form_helpers_match_limiting_values() {
    assert_eq!(heading_memory_factor(0.0), 1.0);
    assert!(heading_memory_factor(TAU).abs() < 1e-15);
    assert!((correlated_random_walk_msd(SPEED, 0.0, MSD_STEPS) - 900.0).abs() < 1e-12);
    assert!((correlated_random_walk_msd(SPEED, TAU, MSD_STEPS) - 9.0).abs() < 1e-12);
    assert!((correlated_random_walk_msd(SPEED, 1.0, 0)).abs() < 1e-15);
}

/// Verifies `unwrap_periodic_delta` preserves small displacements and unwraps
/// single-step crossings across both periodic box boundaries.
#[test]
fn unwrap_periodic_delta_handles_seams_and_interior() {
    assert_eq!(unwrap_periodic_delta(0.0, 100.0), 0.0);
    assert_eq!(unwrap_periodic_delta(0.3, 100.0), 0.3);
    assert_eq!(unwrap_periodic_delta(-0.3, 100.0), -0.3);
    assert!((unwrap_periodic_delta(-99.7, 100.0) - 0.3).abs() < 1e-12);
    assert!((unwrap_periodic_delta(99.7, 100.0) - (-0.3)).abs() < 1e-12);
}
