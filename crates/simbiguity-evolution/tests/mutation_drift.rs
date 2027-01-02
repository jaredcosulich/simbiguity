//! Acceptance tests for exact finite-N mutation–drift balance in the
//! Wright-Fisher simulator (`Population`).
//!
//! For two alleles with symmetric per-generation mutation rate `u` applied
//! before binomial sampling of `2N` copies, mean heterozygosity
//! `h_t = E[2 p (1 - p)]` satisfies the exact discrete recursion
//!
//!   `h_{t+1} = c * (1/2 - a * (1/2 - h_t))`
//!
//! where `c = 1 - 1 / (2N)` and `a = (1 - 2u)^2`, with exact fixed point
//!
//!   `h* = c * (1 - a) / (2 * (1 - c * a))`
//!
//! At `N = 50`, `u = 0.0025` (`4Nu = 0.5`), `h* = 0.248431...` whereas
//! Wright's (1931) diffusion limit `4Nu / (1 + 8Nu)` is `0.25` (0.6% higher).

use simbiguity_evolution::{Fitness, Mutation, Population};

/// Iterates the exact discrete finite-N mutation–drift recursion for mean
/// heterozygosity `h_t = E[2 p (1 - p)]` starting from `h0` over `generations`
/// steps, with symmetric mutation rate `u` applied before binomial sampling of
/// `2N` copies.
fn exact_mutation_drift_heterozygosity(n: u32, u: f64, h0: f64, generations: u64) -> f64 {
    let c = 1.0 - 1.0 / (2.0 * f64::from(n));
    let a = (1.0 - 2.0 * u).powi(2);
    let mut h = h0;
    for _ in 0..generations {
        h = c * (0.5 - a * (0.5 - h));
    }
    h
}

/// Closed-form fixed point `h* = c(1 - a) / (2(1 - c * a))` of the exact
/// finite-N mutation–drift heterozygosity recursion.
fn exact_mutation_drift_fixed_point(n: u32, u: f64) -> f64 {
    let c = 1.0 - 1.0 / (2.0 * f64::from(n));
    let a = (1.0 - 2.0 * u).powi(2);
    c * (1.0 - a) / (2.0 * (1.0 - c * a))
}

/// Builds a neutral Wright-Fisher ensemble of `lines` diploids of size `n`
/// starting at `p = 0.5` (`n` copies out of `2n`) with two-way mutation rates
/// `(mu, nu)` and deterministic RNG `seed`.
fn make_mutation_drift_population(n: u32, lines: usize, mu: f64, nu: f64, seed: u64) -> Population {
    let mutation = Mutation::new(mu, nu).expect("valid mutation rates");
    Population::new(n, lines, n, Fitness::neutral(), mutation, seed)
        .expect("mutation-drift ensemble")
}

/// Advances `pop` through `burn_in` transient generations and returns the mean
/// of `measure(pop)` averaged across the subsequent `window` generations.
fn time_average_after_burn_in(
    pop: &mut Population,
    burn_in: u64,
    window: u64,
    measure: impl Fn(&Population) -> f64,
) -> f64 {
    pop.step_generations(burn_in);
    let mut sum = 0.0_f64;
    for _ in 0..window {
        pop.step_generation();
        sum += measure(pop);
    }
    sum / window as f64
}

/// Guards the recursion helper's own arithmetic: iterating for 5,000
/// generations at `N = 50`, `u = 0.0025` converges to the closed-form fixed
/// point `c(1 - a) / (2(1 - c * a)) = 0.248431...` within `1e-12`.
#[test]
fn mutation_drift_recursion_helper_matches_closed_form_fixed_point() {
    let iterated = exact_mutation_drift_heterozygosity(50, 0.0025, 0.5, 5_000);
    let closed = exact_mutation_drift_fixed_point(50, 0.0025);
    assert!(
        (iterated - closed).abs() <= 1e-12,
        "iterated recursion {iterated:.15} must match closed form {closed:.15} within 1e-12"
    );
    assert!(
        (iterated - 0.248431).abs() <= 1e-6 && (closed - 0.248431).abs() <= 1e-6,
        "expected fixed point 0.248431, got iterated={iterated:.9}, closed={closed:.9}"
    );
}

/// Starting 20,000 replicate lines at `p = 0.5` (`h_0 = 0.5`) with `N = 50` and
/// symmetric mutation `u = 0.0025`, mean heterozygosity after 50 generations
/// matches the exact discrete recursion `h_50 = 0.340630 ± 0.004`.
#[test]
fn mutation_drift_heterozygosity_after_50_generations_matches_exact_recursion() {
    let mut pop = make_mutation_drift_population(50, 20_000, 0.0025, 0.0025, 1931_0050);
    pop.step_generations(50);

    let measured = pop.mean_heterozygosity();
    let expected = exact_mutation_drift_heterozygosity(50, 0.0025, 0.5, 50);
    assert!(
        (measured - 0.340630).abs() <= 0.004 && (measured - expected).abs() <= 0.004,
        "expected h_50 = 0.340630 ({expected:.6}) ± 0.004, got {measured:.6}"
    );
}

/// Starting 20,000 replicate lines at `p = 0.5` (`h_0 = 0.5`) with `N = 50` and
/// symmetric mutation `u = 0.0025`, mean heterozygosity after 100 generations
/// matches the exact discrete recursion `h_100 = 0.282221 ± 0.004`.
#[test]
fn mutation_drift_heterozygosity_after_100_generations_matches_exact_recursion() {
    let mut pop = make_mutation_drift_population(50, 20_000, 0.0025, 0.0025, 1931_0050);
    pop.step_generations(100);

    let measured = pop.mean_heterozygosity();
    let expected = exact_mutation_drift_heterozygosity(50, 0.0025, 0.5, 100);
    assert!(
        (measured - 0.282221).abs() <= 0.004 && (measured - expected).abs() <= 0.004,
        "expected h_100 = 0.282221 ({expected:.6}) ± 0.004, got {measured:.6}"
    );
}

/// Averaging mean heterozygosity over generations 1001–3000 for 20,000 lines at
/// `N = 50`, `u = 0.0025` matches the exact finite-N stationary balance
/// `c(1 - a) / (2(1 - c * a)) = 0.248431 ± 0.002` (for reference, Wright's
/// 1931 diffusion limit `4Nu / (1 + 8Nu)` is `0.25`, 0.6% higher).
#[test]
fn mutation_drift_stationary_heterozygosity_matches_closed_form() {
    let mut pop = make_mutation_drift_population(50, 20_000, 0.0025, 0.0025, 1931_0050);
    let measured =
        time_average_after_burn_in(&mut pop, 1_000, 2_000, Population::mean_heterozygosity);
    let expected = exact_mutation_drift_fixed_point(50, 0.0025);
    assert!(
        (measured - 0.248431).abs() <= 0.002 && (measured - expected).abs() <= 0.002,
        "expected stationary h* = 0.248431 ({expected:.6}) ± 0.002 (diffusion limit 0.25), got {measured:.6}"
    );
}

/// With asymmetric mutation (`μ = 0.002` forward `A -> a`, `ν = 0.006` backward
/// `a -> A`) across 20,000 lines at `N = 50` starting at `p = 0.5`, the mean
/// allele frequency averaged over generations 1001–2000 settles at
/// `ν / (μ + ν) = 0.75000 ± 0.005`.
#[test]
fn mutation_drift_mean_frequency_settles_at_nu_over_mu_plus_nu() {
    let mu = 0.002_f64;
    let nu = 0.006_f64;
    let mut pop = make_mutation_drift_population(50, 20_000, mu, nu, 1931_0750);
    let measured = time_average_after_burn_in(&mut pop, 1_000, 1_000, Population::mean_frequency);
    let expected = nu / (mu + nu);
    assert!(
        (measured - 0.75000).abs() <= 0.005 && (measured - expected).abs() <= 0.005,
        "expected stationary mean frequency 0.75000 ({expected:.5}) ± 0.005, got {measured:.5}"
    );
}
