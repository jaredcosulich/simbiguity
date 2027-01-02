//! Exact Kermack–McKendrick (1927) first-integral conservation, exponential
//! tail decay rate, and pre-existing immunity final-susceptible acceptance
//! tests for the deterministic `Sir` model.
//!
//! References:
//! - Kermack & McKendrick (1927), *Proc. R. Soc. A* 115:700
//! - Hethcote (2000), *SIAM Review* 42:599, §2
//! - Keeling & Rohani (2008), *Modeling Infectious Diseases*, §2.1

use simbiguity_core::{Seconds, Simulation};
use simbiguity_epidemics::{final_size, final_susceptible_fraction_with_immunity, Sir, SirParams};

const R0: f64 = 2.5;
const GAMMA: f64 = 0.1;
const POPULATION: f64 = 1e6;
const INITIAL_INFECTED: f64 = 10.0;
const PREIMMUNE_RECOVERED: f64 = 400_000.0;

/// Ordinary least-squares slope of `ln(y)` against `t` for `(t, y)` samples.
fn log_slope(samples: &[(f64, f64)]) -> f64 {
    assert!(
        samples.len() >= 2,
        "log_slope requires at least two samples"
    );
    let n = samples.len() as f64;
    let mean_t = samples.iter().map(|&(t, _)| t).sum::<f64>() / n;
    let mean_ln_y = samples.iter().map(|&(_, y)| y.ln()).sum::<f64>() / n;
    let mut num = 0.0;
    let mut den = 0.0;
    for &(t, y) in samples {
        let dt = t - mean_t;
        num += dt * (y.ln() - mean_ln_y);
        den += dt * dt;
    }
    num / den
}

/// Independent bisection of the zero-seed final-susceptible equation
/// `s = exp(-R0 * (1 - s))` on `(0, 1 / R0)` for `R0 > 1`.
fn bisect_zero_seed_s_inf(r0: f64) -> f64 {
    let mut lo = 0.0_f64;
    let mut hi = 1.0 / r0;
    for _ in 0..100 {
        let mid = 0.5 * (lo + hi);
        if mid == lo || mid == hi {
            break;
        }
        if mid - (-r0 * (1.0 - mid)).exp() < 0.0 {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    0.5 * (lo + hi)
}

/// Independent bisection of the exact first-integral relation
/// `s = s0 * exp(R0 * (s - s0 - i0))` on `(0, min(s0, 1 / R0))`.
fn bisect_exact_s_inf(r0: f64, s0: f64, i0: f64) -> f64 {
    let mut lo = 0.0_f64;
    let mut hi = s0.min(1.0 / r0);
    for _ in 0..100 {
        let mid = 0.5 * (lo + hi);
        if mid == lo || mid == hi {
            break;
        }
        if mid - s0 * (r0 * (mid - s0 - i0)).exp() < 0.0 {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    0.5 * (lo + hi)
}

/// Steps a newly constructed `Sir` model in 1-day increments for `days`,
/// returning the final model, the maximum normalized invariant drift
/// `max |H_t - H_0| / N`, and `(t, I)` samples collected over `sample_days`.
fn run_sir_daily(
    initial_recovered: f64,
    days: usize,
    sample_days: Option<std::ops::RangeInclusive<usize>>,
) -> (Sir, f64, Vec<(f64, f64)>) {
    let params = SirParams::from_r0(R0, GAMMA, POPULATION).expect("valid SirParams");
    let mut sir = Sir::with_initial_recovered(params, INITIAL_INFECTED, initial_recovered)
        .expect("valid Sir");
    let h0 = sir.kermack_mckendrick_invariant();
    let mut max_rel_drift = 0.0_f64;
    let mut tail_samples = Vec::new();

    for day in 1..=days {
        sir.step(Seconds(1.0));
        let h = sir.kermack_mckendrick_invariant();
        assert!(h.is_finite(), "invariant became non-finite on day {day}");
        let drift = (h - h0).abs() / POPULATION;
        if drift > max_rel_drift {
            max_rel_drift = drift;
        }
        if sample_days.as_ref().is_some_and(|r| r.contains(&day)) {
            let s = sir.state();
            tail_samples.push((s.time, s.infected));
        }
    }

    (sir, max_rel_drift, tail_samples)
}

/// Verifies that `Sir` conserves the Kermack–McKendrick first integral
/// `H = S + I - (N / R0) * ln(S)` to within `1e-9` normalized by `N` across
/// every daily step over 400 days (which also confirms no compartment clamp
/// fires on a normal outbreak).
#[test]
fn sir_first_integral_is_conserved_through_the_epidemic() {
    let (_sir, max_rel_drift, _samples) = run_sir_daily(0.0, 400, None);
    assert!(
        max_rel_drift <= 1e-9,
        "Kermack-McKendrick invariant drift max |Delta H|/N = {max_rel_drift:e} (> 1e-9)"
    );
}

/// Verifies that once `S` settles near `S_inf`, `I(t)` decays exponentially at
/// rate `gamma * (1 - R0 * s_inf) = 0.0731612 / day` within ±0.5% over days
/// 200..=300.
#[test]
fn sir_tail_decays_at_gamma_one_minus_r0_s_infinity() {
    let s_inf = bisect_zero_seed_s_inf(R0);
    let expected_rate = GAMMA * (1.0 - R0 * s_inf);
    assert!(
        (expected_rate - 0.0731612).abs() < 1e-6,
        "tail rate reference sanity check failed: {expected_rate:.7}"
    );

    let (_sir, _drift, tail_samples) = run_sir_daily(0.0, 400, Some(200..=300));
    assert_eq!(tail_samples.len(), 101);

    let measured_rate = -log_slope(&tail_samples);
    let rel_err = (measured_rate - expected_rate).abs() / expected_rate;
    assert!(
        rel_err <= 5e-3,
        "SIR tail decay rate: measured={measured_rate:.7}, expected={expected_rate:.7}, rel_err={:.4}% (> 0.5%)",
        rel_err * 100.0
    );
}

/// Verifies that `S(400) / N` at `R0 = 2.5` lands on `s_inf = 0.1073552`
/// (equivalently `1 - final_size(2.5)`) within ±1e-5.
#[test]
fn sir_final_susceptible_matches_the_final_size_relation() {
    let expected = 1.0 - final_size(R0).expect("valid R0");
    assert!(
        (expected - 0.1073552).abs() < 1e-6,
        "final_size complement sanity check failed: {expected:.7}"
    );

    let (sir, _drift, _samples) = run_sir_daily(0.0, 400, None);
    let measured = sir.state().susceptible / POPULATION;
    let abs_err = (measured - expected).abs();
    assert!(
        abs_err <= 1e-5,
        "SIR final susceptible fraction at R0=2.5: measured={measured:.7}, expected={expected:.7}, abs_err={abs_err:e} (> 1e-5)"
    );
}

/// Verifies that with 40% pre-existing immunity (`R(0) = 400_000`, `I(0) = 10`),
/// the 600-day `Sir` trajectory ends at `S(600) / N = 0.250302` within ±1e-5
/// while conserving the first integral to within `1e-9`.
#[test]
fn preimmune_population_final_susceptible_matches_invariant() {
    let i0_frac = INITIAL_INFECTED / POPULATION;
    let s0_frac = 0.6 - i0_frac;
    let expected = final_susceptible_fraction_with_immunity(R0, s0_frac, i0_frac)
        .expect("valid pre-immunity fractions");
    assert!(
        (expected - 0.250302).abs() < 1e-6,
        "pre-immune invariant sanity check failed: {expected:.7}"
    );

    let (sir, max_rel_drift, _samples) = run_sir_daily(PREIMMUNE_RECOVERED, 600, None);
    assert!(
        max_rel_drift <= 1e-9,
        "pre-immune first integral drift max |Delta H|/N = {max_rel_drift:e} (> 1e-9)"
    );

    let measured = sir.state().susceptible / POPULATION;
    let abs_err = (measured - expected).abs();
    assert!(
        abs_err <= 1e-5,
        "pre-immune SIR final susceptible fraction: measured={measured:.7}, expected={expected:.7}, abs_err={abs_err:e} (> 1e-5)"
    );
}

/// Verifies that `final_susceptible_fraction_with_immunity` solves the exact
/// first-integral equation to within `1e-9` at `(2.5, 0.6 - 1e-5, 1e-5)`
/// (`~0.250302`) and reduces to `1 - final_size(2.5)` when there is no prior
/// immunity.
#[test]
fn final_susceptible_with_immunity_helper_matches_closed_form() {
    let i0 = 1e-5;
    let s0_preimmune = 0.6 - i0;
    let helper_preimmune = final_susceptible_fraction_with_immunity(R0, s0_preimmune, i0)
        .expect("valid preimmune args");
    let exact_preimmune = bisect_exact_s_inf(R0, s0_preimmune, i0);
    assert!(
        (helper_preimmune - exact_preimmune).abs() <= 1e-9,
        "helper vs exact bisection: helper={helper_preimmune:.12}, exact={exact_preimmune:.12}"
    );
    assert!(
        (helper_preimmune - 0.250302).abs() < 1e-6,
        "helper vs 6-digit literal 0.250302: helper={helper_preimmune:.7}"
    );
    let residual = helper_preimmune - s0_preimmune * (R0 * (helper_preimmune - 0.6)).exp();
    assert!(
        residual.abs() <= 1e-12,
        "first-integral residual too large: {residual:e}"
    );

    // Vanishing-seed fully susceptible population matches `1 - final_size(R0)` to f64 precision.
    let complement = 1.0 - final_size(R0).expect("valid R0");
    let helper_zero_seed =
        final_susceptible_fraction_with_immunity(R0, 1.0, 0.0).expect("valid zero-seed args");
    assert!(
        (helper_zero_seed - complement).abs() <= 1e-12,
        "zero-seed helper vs 1 - final_size(2.5): helper={helper_zero_seed:.12}, complement={complement:.12}"
    );

    // Finite-seed `(2.5, 1 - 1e-5, 1e-5)` agrees with `1 - final_size(2.5)` to O(i0)
    // and satisfies the exact invariant relation to 1e-12.
    let s0_naive = 1.0 - i0;
    let helper_seeded =
        final_susceptible_fraction_with_immunity(R0, s0_naive, i0).expect("valid seeded args");
    assert!(
        (helper_seeded - complement).abs() <= 5e-6,
        "seeded helper vs 1 - final_size(2.5): helper={helper_seeded:.12}, complement={complement:.12}"
    );
    let seeded_residual = helper_seeded - s0_naive * (R0 * (helper_seeded - 1.0)).exp();
    assert!(
        seeded_residual.abs() <= 1e-12,
        "seeded invariant residual too large: {seeded_residual:e}"
    );
}
