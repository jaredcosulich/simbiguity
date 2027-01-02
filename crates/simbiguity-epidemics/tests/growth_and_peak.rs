//! Closed-form early exponential growth rate (Euler–Lotka) and exact SIR peak
//! prevalence acceptance tests for the deterministic `Sir` and `Seir` models.
//!
//! References:
//! - Wallinga & Lipsitch (2007), *Proc. R. Soc. B* 274:599; Anderson & May
//!   (1991): linearising SEIR about `S = N` gives `(1 + r / σ)(1 + r / γ) = R₀`,
//!   while SIR grows at `r = γ (R₀ − 1)`.
//! - Hethcote (2000), *SIAM Review* 42:599, §2; Keeling & Rohani (2008), §2.1:
//!   integrating `dI/dS = −1 + N / (R₀ S)` yields `I_max / N = 1 − (1 + ln R₀) / R₀`.

use simbiguity_core::{Seconds, Simulation};
use simbiguity_epidemics::{Seir, SeirParams, Sir, SirParams};

const R0_GROWTH: f64 = 2.5;
const SIGMA: f64 = 0.2;
const GAMMA: f64 = 0.1;
const GROWTH_POPULATION: f64 = 1e9;
const PEAK_POPULATION: f64 = 1e6;
const DT: f64 = 0.1;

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

/// Positive root of the SEIR Euler–Lotka equation `(1 + r / σ)(1 + r / γ) = R₀`,
/// equivalently `r² + (σ + γ) r + σ γ (1 − R₀) = 0`.
fn euler_lotka_seir_rate(r0: f64, sigma: f64, gamma: f64) -> f64 {
    let b = sigma + gamma;
    let disc = b * b + 4.0 * sigma * gamma * (r0 - 1.0);
    0.5 * (-b + disc.sqrt())
}

/// Closed-form vanishing-seed SIR peak prevalence `I_max / N = 1 − (1 + ln R₀) / R₀`.
fn sir_peak_prevalence_closed_form(r0: f64) -> f64 {
    1.0 - (1.0 + r0.ln()) / r0
}

/// Integrates `Seir` with `R0 = 2.5`, `sigma = 0.2`, `gamma = 0.1`, `N = 1e9`,
/// `I0 = 1`, `dt = 0.1` over `t in [0, 120]` and returns `(slope_ln_i, slope_ln_e)`
/// measured over `t in [60, 120]`.
fn measure_seir_growth_rates() -> (f64, f64) {
    let params =
        SeirParams::from_r0(R0_GROWTH, SIGMA, GAMMA, GROWTH_POPULATION).expect("valid SeirParams");
    let mut seir = Seir::new(params, 1.0).expect("valid Seir");

    let mut infected_samples = Vec::new();
    let mut exposed_samples = Vec::new();

    for step_idx in 1..=1_200 {
        seir.step(Seconds(DT));
        if (600..=1_200).contains(&step_idx) {
            let s = seir.state();
            infected_samples.push((s.time, s.infected));
            exposed_samples.push((s.time, s.exposed));
        }
    }

    (log_slope(&infected_samples), log_slope(&exposed_samples))
}

/// Integrates `Sir` with `R0 = 2.5`, `gamma = 0.1`, `N = 1e9`, `I0 = 1`,
/// `dt = 0.1` and returns the early exponential growth rate `d(ln I)/dt` over
/// `t in [10, 60]` where `S / N > 1 − 1e-4`.
fn measure_sir_growth_rate() -> f64 {
    let params = SirParams::from_r0(R0_GROWTH, GAMMA, GROWTH_POPULATION).expect("valid SirParams");
    let mut sir = Sir::new(params, 1.0).expect("valid Sir");

    let mut infected_samples = Vec::new();
    for step_idx in 1..=600 {
        sir.step(Seconds(DT));
        if (100..=600).contains(&step_idx) {
            let s = sir.state();
            infected_samples.push((s.time, s.infected));
        }
    }

    log_slope(&infected_samples)
}

/// Integrates `Sir` with `N = 1e6`, `I0 = 1`, `gamma = 0.1`, `dt = 0.1` to
/// `t = 400` and returns `peak_infected / N`.
fn measure_sir_peak_prevalence(r0: f64) -> f64 {
    let params = SirParams::from_r0(r0, GAMMA, PEAK_POPULATION).expect("valid SirParams");
    let mut sir = Sir::new(params, 1.0).expect("valid Sir");
    for _ in 0..4_000 {
        sir.step(Seconds(DT));
    }
    sir.state().peak_infected / PEAK_POPULATION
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

/// Verifies `Sir` peak prevalence `peak_infected / N` at `r0` matches the
/// closed-form vanishing-seed formula `1 − (1 + ln R₀) / R₀` (and `expected_ref`)
/// within `max_abs_err`.
fn assert_sir_peak_prevalence(r0: f64, expected_ref: f64, max_abs_err: f64) {
    let expected = sir_peak_prevalence_closed_form(r0);
    assert!(
        (expected - expected_ref).abs() < 1e-6,
        "closed-form SIR peak sanity check at R0={r0} failed: {expected:.6} vs {expected_ref:.6}"
    );

    let measured = measure_sir_peak_prevalence(r0);
    let abs_err = (measured - expected).abs();
    assert!(
        abs_err <= max_abs_err,
        "SIR peak prevalence at R0={r0}: measured={measured:.6}, expected={expected:.6}, abs_err={abs_err:e} (> {max_abs_err:e})"
    );
}

/// Verifies that early exponential growth of `I(t)` in `Seir` matches the
/// Euler–Lotka positive root `r = 0.079129` within ±0.1%.
#[test]
fn seir_early_growth_rate_matches_euler_lotka() {
    let expected = euler_lotka_seir_rate(R0_GROWTH, SIGMA, GAMMA);
    assert!(
        (expected - 0.079129).abs() < 1e-6,
        "Euler-Lotka formula sanity check failed: {expected:.6}"
    );

    let (measured, _) = measure_seir_growth_rates();
    assert_rel_close("SEIR early growth rate of I", measured, expected, 1e-3);
}

/// Verifies that `E(t)` and `I(t)` share the same leading Euler–Lotka growth
/// rate over `t in [60, 120]` (`slope(ln E) / slope(ln I) = 1.0000 ± 0.1%`).
#[test]
fn seir_exposed_grows_at_the_same_rate() {
    let (r_i, r_e) = measure_seir_growth_rates();
    let ratio = r_e / r_i;
    assert_rel_close("SEIR slope(ln E) / slope(ln I)", ratio, 1.0, 1e-3);
}

/// Verifies that early exponential growth of `I(t)` in `Sir` matches
/// `γ (R₀ − 1) = 0.15000` within ±0.1%.
#[test]
fn sir_early_growth_rate_is_gamma_times_r0_minus_one() {
    let expected = GAMMA * (R0_GROWTH - 1.0);
    assert!((expected - 0.15).abs() < 1e-12);

    let measured = measure_sir_growth_rate();
    assert_rel_close("SIR early growth rate of I", measured, expected, 1e-3);
}

/// Verifies that adding the latent period (`σ = 0.2`) slows early growth to
/// `r_SEIR / r_SIR = 0.52753 ± 0.2%` at the same `R₀ = 2.5` and `γ = 0.1`.
#[test]
fn seir_rises_at_about_half_the_sir_rate() {
    let expected = euler_lotka_seir_rate(R0_GROWTH, SIGMA, GAMMA) / (GAMMA * (R0_GROWTH - 1.0));
    assert!(
        (expected - 0.52753).abs() < 1e-5,
        "expected SEIR/SIR ratio sanity check failed: {expected:.6}"
    );

    let (r_seir, _) = measure_seir_growth_rates();
    let r_sir = measure_sir_growth_rate();
    assert_rel_close("SEIR/SIR growth ratio", r_seir / r_sir, expected, 2e-3);
}

/// Verifies `Sir` peak prevalence `peak_infected / N` at `R₀ = 2.5` matches
/// `1 − (1 + ln 2.5) / 2.5 = 0.233484` within ±2e-4.
#[test]
fn sir_peak_prevalence_at_r0_2_5_matches_closed_form() {
    assert_sir_peak_prevalence(2.5, 0.233484, 2e-4);
}

/// Verifies `Sir` peak prevalence `peak_infected / N` at `R₀ = 4.0` matches
/// `1 − (1 + ln 4) / 4 = 0.403426` within ±2e-4.
#[test]
fn sir_peak_prevalence_at_r0_4_matches_closed_form() {
    assert_sir_peak_prevalence(4.0, 0.403426, 2e-4);
}
