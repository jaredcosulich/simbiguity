//! Exact finite Markov-chain verification tests for Levitt adaptive staircases.
//!
//! Checks 1-up 1-down against its closed-form birth–death detailed-balance
//! stationary distribution and exact counting identity, and checks 3-down 1-up
//! against its exact 123-state `(level, streak)` Markov-chain stationary law
//! rather than Levitt's small-step approximation.

use simbiguity_core::{Seconds, Simulation};
use simbiguity_perception::{
    PerceptionError, PsychometricFunction, Staircase, StaircaseRule, StaircaseStepMode,
    StaircaseTrial,
};

const LATTICE_MIN: f64 = 0.10;
const LATTICE_MAX: f64 = 0.50;
const STEP: f64 = 0.01;
const START: f64 = 0.30;
const BURN_IN: usize = 200;
const MEASURE_TRIALS: usize = 20_000;
const SEEDS: [u64; 5] = [101, 202, 303, 404, 505];

fn yes_no_observer() -> PsychometricFunction {
    PsychometricFunction::try_cumulative_normal(0.30, 0.05, 0.0, 0.0)
        .expect("valid yes/no cumulative normal observer")
}

/// Runs a staircase for `BURN_IN + MEASURE_TRIALS` trials, returning the
/// post-burn-in slice of trials and verifying the lattice walls were never hit.
fn run_staircase(
    rule: StaircaseRule,
    observer: PsychometricFunction,
    seed: u64,
) -> Vec<StaircaseTrial> {
    let mut sc = Staircase::try_new(
        rule,
        START,
        StaircaseStepMode::Linear(STEP),
        LATTICE_MIN,
        LATTICE_MAX,
        seed,
    )
    .expect("valid staircase")
    .with_model_observer(observer);

    for _ in 0..(BURN_IN + MEASURE_TRIALS) {
        sc.step(Seconds(1.0));
    }

    let history = &sc.state().history;
    assert_eq!(history.len(), BURN_IN + MEASURE_TRIALS);
    for t in history {
        assert!(
            t.stimulus > LATTICE_MIN + 1e-6 && t.stimulus < LATTICE_MAX - 1e-6,
            "seed {seed} hit a lattice wall at trial {} (stimulus = {})",
            t.trial_index,
            t.stimulus
        );
    }
    history[BURN_IN..].to_vec()
}

/// Computes the exact 1-down 1-up birth–death stationary distribution via
/// detailed balance `pi(k+1) / pi(k) = (1 - psi(x_k)) / psi(x_{k+1})`.
fn detailed_balance_one_down(
    observer: PsychometricFunction,
    lo: f64,
    hi: f64,
    step: f64,
) -> Vec<(f64, f64)> {
    let n_steps = ((hi - lo) / step + 1e-9).floor() as usize;
    let levels: Vec<f64> = (0..=n_steps)
        .map(|k| (lo + k as f64 * step).min(hi))
        .collect();
    let mut log_weights = vec![0.0_f64; levels.len()];
    for k in 0..(levels.len() - 1) {
        let q_k = 1.0 - observer.eval(levels[k]);
        let p_next = observer.eval(levels[k + 1]);
        log_weights[k + 1] = log_weights[k] + (q_k / p_next).ln();
    }
    let max_log = log_weights
        .iter()
        .copied()
        .fold(f64::NEG_INFINITY, f64::max);
    let weights: Vec<f64> = log_weights.iter().map(|&lw| (lw - max_log).exp()).collect();
    let total: f64 = weights.iter().sum();
    levels
        .into_iter()
        .zip(weights.into_iter().map(|w| w / total))
        .collect()
}

fn distribution_mean_and_sd(dist: &[(f64, f64)]) -> (f64, f64) {
    let mean: f64 = dist.iter().map(|&(x, p)| x * p).sum();
    let var: f64 = dist.iter().map(|&(x, p)| (x - mean).powi(2) * p).sum();
    (mean, var.sqrt())
}

/// Verifies a 1-up 1-down staircase settles on the symmetric birth–death stationary mean 0.300000 within ±0.002 over 5 seeds × 20,000 trials.
#[test]
fn one_up_one_down_long_run_mean_is_the_threshold() {
    let observer = yes_no_observer();
    let exact = StaircaseRule::one_down_one_up()
        .stationary_levels(observer, LATTICE_MIN, LATTICE_MAX, STEP)
        .expect("exact 1-down 1-up chain");
    let (exact_mean, _) = distribution_mean_and_sd(&exact);
    assert!(
        (exact_mean - 0.300_000).abs() <= 1e-12,
        "exact 1-down 1-up mean = {exact_mean:.12}, expected 0.300000"
    );

    let mut seed_means = Vec::with_capacity(SEEDS.len());
    for seed in SEEDS {
        let trials = run_staircase(StaircaseRule::one_down_one_up(), observer, seed);
        let mean = trials.iter().map(|t| t.stimulus).sum::<f64>() / trials.len() as f64;
        seed_means.push(mean);
    }
    let avg_mean = seed_means.iter().sum::<f64>() / seed_means.len() as f64;
    assert!(
        (avg_mean - 0.300_000).abs() <= 0.002,
        "5-seed mean level = {avg_mean:.6} (seeds: {seed_means:?}), expected 0.300000 ± 0.002"
    );
}

/// Verifies 1-up 1-down level spread matches the exact detailed-balance standard deviation 0.0182574 within ±5% across 5 seeds × 20,000 trials.
#[test]
fn one_up_one_down_level_spread_matches_detailed_balance() {
    let observer = yes_no_observer();
    let exact = StaircaseRule::one_down_one_up()
        .stationary_levels(observer, LATTICE_MIN, LATTICE_MAX, STEP)
        .expect("exact 1-down 1-up chain");
    let (_, exact_sd) = distribution_mean_and_sd(&exact);
    assert!(
        (exact_sd - 0.018_257_4).abs() <= 1e-6,
        "exact 1-down 1-up SD = {exact_sd:.9}, expected 0.0182574"
    );

    let n_levels = exact.len();
    let mut seed_sds = Vec::with_capacity(SEEDS.len());
    for seed in SEEDS {
        let trials = run_staircase(StaircaseRule::one_down_one_up(), observer, seed);
        // Snap each recorded stimulus to the nearest lattice index to check binned spread
        let mut counts = vec![0usize; n_levels];
        for t in &trials {
            let idx = ((t.stimulus - LATTICE_MIN) / STEP).round() as usize;
            assert!(idx < n_levels, "snapped lattice index out of range: {idx}");
            counts[idx] += 1;
        }
        let n = trials.len() as f64;
        let binned: Vec<(f64, f64)> = exact
            .iter()
            .zip(counts.iter())
            .map(|(&(x, _), &c)| (x, c as f64 / n))
            .collect();
        let (_, sd) = distribution_mean_and_sd(&binned);
        seed_sds.push(sd);
    }
    let avg_sd = seed_sds.iter().sum::<f64>() / seed_sds.len() as f64;
    let rel_err = (avg_sd - 0.018_257_4).abs() / 0.018_257_4;
    assert!(
        rel_err <= 0.05,
        "5-seed level SD = {avg_sd:.7} (seeds: {seed_sds:?}), expected 0.0182574 ± 5% (rel err {:.2}%)",
        rel_err * 100.0
    );
}

/// Verifies the 1-up 1-down counting identity: without wall hits, each 20,000-trial run has fraction correct within 20/N = 0.001 of 0.5.
#[test]
fn one_up_one_down_fraction_correct_is_exactly_one_half() {
    let observer = yes_no_observer();
    let bound = 20.0 / MEASURE_TRIALS as f64;
    assert!((bound - 0.001).abs() <= 1e-12);

    for seed in SEEDS {
        let trials = run_staircase(StaircaseRule::one_down_one_up(), observer, seed);
        let correct = trials.iter().filter(|t| t.correct).count();
        let frac = correct as f64 / trials.len() as f64;
        assert!(
            (frac - 0.5).abs() <= bound,
            "seed {seed}: fraction correct = {frac:.6}, deviates from 0.5 by {:.6} > 20/N = {bound}",
            (frac - 0.5).abs()
        );
    }
}

/// Verifies a 3-down 1-up staircase settles on the exact 123-state Markov-chain mean 0.342669 (±0.002) rather than Levitt's 0.340966 approximation.
#[test]
fn three_down_one_up_long_run_mean_matches_exact_chain() {
    let observer = yes_no_observer();
    let rule = StaircaseRule::three_down_one_up();
    let exact = rule
        .stationary_levels(observer, LATTICE_MIN, LATTICE_MAX, STEP)
        .expect("exact 3-down 1-up chain");
    let (exact_mean, _) = distribution_mean_and_sd(&exact);
    assert!(
        (exact_mean - 0.342_669).abs() <= 1e-6,
        "exact 3-down 1-up mean = {exact_mean:.9}, expected 0.342669"
    );

    // Confirm Levitt's small-step approximation differs from the exact chain mean
    let levitt_level = observer
        .inverse(rule.target_proportion())
        .expect("invertible target proportion");
    assert!(
        (levitt_level - 0.340_966).abs() <= 1e-5,
        "Levitt 79.37% level = {levitt_level:.6}, expected ~0.340966"
    );
    assert!((exact_mean - levitt_level).abs() > 0.0015);

    let mut seed_means = Vec::with_capacity(SEEDS.len());
    for seed in SEEDS {
        let trials = run_staircase(rule, observer, seed);
        let mean = trials.iter().map(|t| t.stimulus).sum::<f64>() / trials.len() as f64;
        seed_means.push(mean);
    }
    let avg_mean = seed_means.iter().sum::<f64>() / seed_means.len() as f64;
    assert!(
        (avg_mean - 0.342_669).abs() <= 0.002,
        "5-seed 3-down 1-up mean = {avg_mean:.6} (seeds: {seed_means:?}), expected 0.342669 ± 0.002"
    );
    assert!(
        (avg_mean - exact_mean).abs() < (avg_mean - levitt_level).abs(),
        "simulated mean {avg_mean:.6} should sit closer to exact chain {exact_mean:.6} than Levitt {levitt_level:.6}"
    );
}

/// Verifies a 3-down 1-up staircase's trial-averaged proportion correct matches the exact Markov-chain value 0.792202 within ±0.005.
#[test]
fn three_down_one_up_proportion_correct_matches_exact_chain() {
    let observer = yes_no_observer();
    let rule = StaircaseRule::three_down_one_up();
    let exact = rule
        .stationary_levels(observer, LATTICE_MIN, LATTICE_MAX, STEP)
        .expect("exact 3-down 1-up chain");
    let exact_pc: f64 = exact.iter().map(|&(x, prob)| prob * observer.eval(x)).sum();
    assert!(
        (exact_pc - 0.792_202).abs() <= 1e-6,
        "exact 3-down 1-up proportion correct = {exact_pc:.9}, expected 0.792202"
    );

    let mut seed_pcs = Vec::with_capacity(SEEDS.len());
    for seed in SEEDS {
        let trials = run_staircase(rule, observer, seed);
        let correct = trials.iter().filter(|t| t.correct).count();
        seed_pcs.push(correct as f64 / trials.len() as f64);
    }
    let avg_pc = seed_pcs.iter().sum::<f64>() / seed_pcs.len() as f64;
    assert!(
        (avg_pc - 0.792_202).abs() <= 0.005,
        "5-seed 3-down 1-up proportion correct = {avg_pc:.6} (seeds: {seed_pcs:?}), expected 0.792202 ± 0.005"
    );
}

/// Verifies `StaircaseRule::stationary_levels` matches the closed-form detailed-balance product formula to 1e-12 for symmetric and asymmetric observers and rejects invalid inputs.
#[test]
fn stationary_levels_helper_matches_detailed_balance_for_one_down() {
    let cases = [
        (yes_no_observer(), LATTICE_MIN, LATTICE_MAX, STEP),
        (
            PsychometricFunction::try_cumulative_normal(0.22, 0.06, 0.5, 0.02).expect("2AFC"),
            0.05,
            0.55,
            0.02,
        ),
        (
            PsychometricFunction::try_weibull(0.25, 2.5, 0.1, 0.03).expect("Weibull"),
            0.05,
            0.60,
            0.025,
        ),
    ];

    for (observer, lo, hi, step) in cases {
        let solver = StaircaseRule::one_down_one_up()
            .stationary_levels(observer, lo, hi, step)
            .expect("stationary_levels succeeds");
        let closed_form = detailed_balance_one_down(observer, lo, hi, step);
        assert_eq!(solver.len(), closed_form.len());

        let total: f64 = solver.iter().map(|&(_, p)| p).sum();
        assert!((total - 1.0).abs() <= 1e-12, "probabilities sum to {total}");

        let mut max_err = 0.0_f64;
        for ((x_s, p_s), (x_c, p_c)) in solver.iter().zip(closed_form.iter()) {
            assert!((x_s - x_c).abs() <= 1e-12, "level mismatch: {x_s} vs {x_c}");
            let err = (p_s - p_c).abs();
            if err > max_err {
                max_err = err;
            }
        }
        assert!(
            max_err <= 1e-12,
            "stationary_levels max error vs detailed balance = {max_err:e} > 1e-12"
        );
    }

    // Input validation checks through the public API
    let obs = yes_no_observer();
    assert!(matches!(
        StaircaseRule::try_new(2, 2)
            .expect("rule")
            .stationary_levels(obs, LATTICE_MIN, LATTICE_MAX, STEP),
        Err(PerceptionError::InvalidStaircaseRule { down: 2, up: 2 })
    ));
    assert!(matches!(
        StaircaseRule::one_down_one_up().stationary_levels(obs, 0.50, 0.10, STEP),
        Err(PerceptionError::InvalidRange { .. })
    ));
    assert!(matches!(
        StaircaseRule::one_down_one_up().stationary_levels(obs, LATTICE_MIN, LATTICE_MAX, 0.0),
        Err(PerceptionError::NonPositiveValue { .. })
    ));
}
