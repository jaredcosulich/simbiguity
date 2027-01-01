//! Acceptance and unit tests for `simbiguity-evolution`, pinning every
//! population-genetics law in the plan's Acceptance Values table.

use std::time::Instant;

use simbiguity_core::{Rng, Seconds, Simulation, Snapshot};
use simbiguity_evolution::{
    bark_lightness_from_soot, camouflage_fitness, chi_squared_hw, delta_p, deterministic_step,
    expected_genotypes, heterozygote_deficit, manchester_soot_for_year, predation_survival,
    sample_binomial, selection_step, step_cline_frequency, step_cline_width, Cline, ClineInput,
    EvolutionError, Fitness, GenotypeFreqs, MothMorph, Mutation, PepperedMoth, PepperedMothInput,
    Population, PopulationInput, PredatorModel,
};

/// One round of random mating from 50% AA and 50% aa (`p = 0.5`) establishes
/// exact Hardy-Weinberg genotype proportions `0.25 : 0.50 : 0.25` with
/// heterozygote frequency `0.5` within `±1e-15`.
#[test]
fn hardy_weinberg_after_one_generation() {
    let start = simbiguity_evolution::hardy_weinberg::GenotypeFreqs::new(0.5, 0.0, 0.5)
        .expect("valid starting genotypes");
    assert!((simbiguity_evolution::hardy_weinberg::allele_frequency(start) - 0.5).abs() <= 1e-15);
    assert!(
        (simbiguity_evolution::hardy_weinberg::heterozygote_deficit(start) - 1.0).abs() <= 1e-15
    );

    let next = simbiguity_evolution::hardy_weinberg::random_mating(start).expect("random mating");
    assert!(
        (next.het - 0.5).abs() <= 1e-15,
        "expected H = 0.5, got {}",
        next.het
    );
    assert!((next.hom_dom - 0.25).abs() <= 1e-15);
    assert!((next.hom_rec - 0.25).abs() <= 1e-15);
    assert!(heterozygote_deficit(next).abs() <= 1e-15);

    let expected = expected_genotypes(0.5).expect("expected HW");
    assert!((next.hom_dom - expected.hom_dom).abs() <= 1e-15);
    assert!((next.het - expected.het).abs() <= 1e-15);
    assert!((next.hom_rec - expected.hom_rec).abs() <= 1e-15);

    // Exact HW counts yield chi-squared = 0 and p-value = 1; skewed counts reject HW.
    let exact = chi_squared_hw(250, 500, 250).expect("exact HW counts");
    assert!(exact.chi_squared.abs() <= 1e-12);
    assert!((exact.p_value - 1.0).abs() <= 1e-12);

    let skewed = chi_squared_hw(400, 200, 400).expect("skewed counts");
    assert!(skewed.chi_squared > 100.0);
    assert!(skewed.p_value < 1e-6);
}

/// Seeded `Binomial(200, 0.3)` sampler over 100,000 draws matches the exact
/// mean `60 ± 0.5` and variance `42 ± 1.5`, and handles both BINV (small `np`)
/// and BTPE (`np >= 10`) regimes cleanly.
#[test]
fn binomial_sampler_mean_and_variance() {
    let mut rng = Rng::new(2026_0301);
    let trials = 200u32;
    let p = 0.3_f64;
    let samples = 100_000usize;

    let mut sum = 0.0_f64;
    let mut sum_sq = 0.0_f64;
    for _ in 0..samples {
        let k = f64::from(sample_binomial(&mut rng, trials, p));
        sum += k;
        sum_sq += k * k;
    }
    let mean = sum / samples as f64;
    let var = sum_sq / samples as f64 - mean * mean;
    assert!(
        (mean - 60.0).abs() <= 0.5,
        "expected mean 60 ± 0.5, got {mean:.4}"
    );
    assert!(
        (var - 42.0).abs() <= 1.5,
        "expected variance 42 ± 1.5, got {var:.4}"
    );

    // Also verify small-np BINV regime: Binomial(50, 0.05) -> mean 2.5, var 2.375.
    let mut small_sum = 0.0_f64;
    for _ in 0..40_000 {
        small_sum += f64::from(sample_binomial(&mut rng, 50, 0.05));
    }
    let small_mean = small_sum / 40_000.0;
    assert!(
        (small_mean - 2.5).abs() <= 0.05,
        "BINV small-np mean expected 2.5 ± 0.05, got {small_mean:.4}"
    );
    assert_eq!(sample_binomial(&mut rng, 100, 0.0), 0);
    assert_eq!(sample_binomial(&mut rng, 100, 1.0), 100);
}

/// For `N = 50` diploids and a single new neutral mutant (`p0 = 1 / 2N = 0.01`),
/// 20,000 seeded Wright-Fisher replicate lines fix with empirical probability
/// `0.01 ± 0.002`.
#[test]
fn neutral_fixation_probability_is_one_over_2n() {
    let mut pop = simbiguity_evolution::wright_fisher::Population::new(
        50,
        20_000,
        1,
        simbiguity_evolution::selection::Fitness::neutral(),
        simbiguity_evolution::selection::Mutation::none(),
        4242,
    )
    .expect("neutral drift ensemble");
    pop.run_until_absorbed(2_500);
    assert_eq!(
        pop.polymorphic_count(),
        0,
        "all N=50 lines should absorb within 2,500 generations"
    );

    let frac = pop.fixation_fraction();
    assert!(
        (frac - 0.01).abs() <= 0.002,
        "expected fixation fraction 0.01 ± 0.002, got {frac:.5}"
    );
}

/// Conditional mean generations to fixation for a single neutral mutant in
/// `N = 50` diploids agrees with Kimura & Ohta's (1969) `4N = 200` within `±10%`.
#[test]
fn neutral_fixation_time_near_4n() {
    use simbiguity_evolution::{selection, wright_fisher};
    let theory = selection::mean_fixation_time_neutral(50, 1.0 / 100.0);
    assert!(
        (theory - 200.0).abs() <= 6.0,
        "theory near 4N, got {theory}"
    );

    let mut pop =
        wright_fisher::Population::new(50, 20_000, 1, Fitness::neutral(), Mutation::none(), 7777)
            .expect("neutral drift ensemble");
    pop.run_until_absorbed(2_500);
    let mean_t = pop
        .mean_fixation_time()
        .expect("at least some lines should fix");
    let rel_err = (mean_t - 200.0).abs() / 200.0;
    assert!(
        rel_err <= 0.10,
        "expected mean neutral fixation time 200 ± 10%, got {mean_t:.2}"
    );
}

/// Ordinary least-squares exponential decay rate `-slope` from a time series of
/// positive heterozygosity values `H_0, H_1, ..., H_{T-1}`.
fn ols_log_decay_rate(values: &[f64]) -> f64 {
    let n = values.len() as f64;
    let t_mean = 0.5 * (n - 1.0);
    let mut y_sum = 0.0;
    for &h in values {
        y_sum += h.ln();
    }
    let y_mean = y_sum / n;
    let mut cov = 0.0;
    let mut var = 0.0;
    for (idx, &h) in values.iter().enumerate() {
        let dt = idx as f64 - t_mean;
        cov += dt * (h.ln() - y_mean);
        var += dt * dt;
    }
    -(cov / var)
}

/// `Population::mean_heterozygosity` computes exact `2p(1 - p)` averaged over
/// all replicate lines, including absorbed (fixed or lost) lines as `0.0` in
/// the denominator, and returns `0.0` for empty or zero-size degenerate state.
#[test]
fn mean_heterozygosity_includes_absorbed_lines_and_edges() {
    let fixed =
        Population::new(10, 8, 20, Fitness::neutral(), Mutation::none(), 1).expect("all fixed pop");
    assert_eq!(fixed.mean_heterozygosity(), 0.0);

    let lost =
        Population::new(10, 8, 0, Fitness::neutral(), Mutation::none(), 2).expect("all lost pop");
    assert_eq!(lost.mean_heterozygosity(), 0.0);

    let mut mixed =
        Population::new(10, 4, 10, Fitness::neutral(), Mutation::none(), 3).expect("mixed pop");
    assert!((mixed.mean_heterozygosity() - 0.5).abs() <= 1e-15);

    // Two absorbed lines (0 and 2N) contribute 0.0 while remaining in the mean.
    mixed.lines = vec![0, 20, 10, 10];
    assert!(
        (mixed.mean_heterozygosity() - 0.25).abs() <= 1e-15,
        "expected 0.25 with absorbed lines included, got {}",
        mixed.mean_heterozygosity()
    );

    // Single polymorphic line at p = 5 / 20 = 0.25 => 2p(1 - p) = 0.375.
    mixed.lines = vec![5];
    assert!((mixed.mean_heterozygosity() - 0.375).abs() <= 1e-15);

    // Degenerate empty lines and zero population size guard against division by zero.
    mixed.lines.clear();
    assert_eq!(mixed.mean_heterozygosity(), 0.0);
    mixed.lines = vec![10];
    mixed.n = 0;
    assert_eq!(mixed.mean_heterozygosity(), 0.0);
}

/// Neutral Wright-Fisher drift at `N = 50` (`2N = 100`) starting from `p0 = 0.5`
/// (`H_0 = 0.5`) across 10,000 replicate lines decays to expected heterozygosity
/// `H_50 = 0.5 * (1 - 1/100)^50 ≈ 0.30250 ± 0.006` after 50 generations.
#[test]
fn neutral_heterozygosity_after_50_generations() {
    let mut pop = Population::new(
        50,
        10_000,
        50,
        Fitness::neutral(),
        Mutation::none(),
        1931_0050,
    )
    .expect("neutral drift ensemble");
    assert!((pop.mean_heterozygosity() - 0.5).abs() <= 1e-15);

    pop.step_generations(50);
    let h50 = pop.mean_heterozygosity();
    let expected = 0.5 * (1.0 - 1.0 / 100.0_f64).powi(50);
    assert!(
        (h50 - 0.30250).abs() <= 0.006 && (h50 - expected).abs() <= 0.006,
        "expected H_50 = 0.30250 ({expected:.5}) ± 0.006, got {h50:.5}"
    );
}

/// Neutral Wright-Fisher drift at `N = 50` (`2N = 100`) starting from `p0 = 0.5`
/// across 10,000 replicate lines decays to expected heterozygosity
/// `H_100 = 0.5 * (1 - 1/100)^100 ≈ 0.18301 ± 0.006` after 100 generations.
#[test]
fn neutral_heterozygosity_after_100_generations() {
    let mut pop = Population::new(
        50,
        10_000,
        50,
        Fitness::neutral(),
        Mutation::none(),
        1931_0100,
    )
    .expect("neutral drift ensemble");
    pop.step_generations(100);
    let h100 = pop.mean_heterozygosity();
    let expected = 0.5 * (1.0 - 1.0 / 100.0_f64).powi(100);
    assert!(
        (h100 - 0.18301).abs() <= 0.006 && (h100 - expected).abs() <= 0.006,
        "expected H_100 = 0.18301 ({expected:.5}) ± 0.006, got {h100:.5}"
    );
}

/// Least-squares fit of `ln(H_t)` over generations `t = 0..=100` for neutral
/// Wright-Fisher drift (`N = 50`, `10,000` lines, absorbed lines included)
/// recovers the exact geometric erosion rate `-ln(1 - 1/2N) = 0.010050 ± 3%`.
#[test]
fn heterozygosity_decay_rate_is_one_over_2n() {
    let mut pop = Population::new(
        50,
        10_000,
        50,
        Fitness::neutral(),
        Mutation::none(),
        1931_0200,
    )
    .expect("neutral drift ensemble");
    let mut series = Vec::with_capacity(101);
    series.push(pop.mean_heterozygosity());
    for _ in 0..100 {
        pop.step_generation();
        series.push(pop.mean_heterozygosity());
    }

    let rate = ols_log_decay_rate(&series);
    let expected = -(1.0 - 1.0 / 100.0_f64).ln();
    let rel_err = (rate - expected).abs() / expected;
    let rel_err_table = (rate - 0.010050).abs() / 0.010050;
    assert!(
        rel_err <= 0.03 && rel_err_table <= 0.03,
        "expected decay rate 0.010050 ({expected:.6}) ± 3%, got {rate:.6} (rel_err={rel_err:.4})"
    );
}

/// Kimura's diffusion fixation probability `(1 − exp(−4Nsp)) / (1 − exp(−4Ns))`
/// equals `0.0951626 ± 1e-6` for `N = 100`, `s = 0.05`, `p = 1/200`.
#[test]
fn kimura_fixation_probability_formula() {
    let u = simbiguity_evolution::selection::fixation_probability(100, 0.05, 1.0 / 200.0);
    assert!(
        (u - 0.0951626).abs() <= 1e-6,
        "expected 0.0951626 ± 1e-6, got {u:.8}"
    );

    // Neutral limit s -> 0 smoothly equals p.
    let neutral = simbiguity_evolution::selection::fixation_probability(100, 0.0, 0.37);
    assert!((neutral - 0.37).abs() <= 1e-12);
}

/// For small beneficial selection (`N = 500`, `s = 0.01`, `p = 1/1000`),
/// Kimura's formula gives `0.0198013 ± 1e-6`, within `1%` of Haldane's `2s = 0.02`.
#[test]
fn kimura_small_s_approaches_2s() {
    let u = simbiguity_evolution::selection::fixation_probability(500, 0.01, 1.0 / 1000.0);
    assert!(
        (u - 0.0198013).abs() <= 1e-6,
        "expected 0.0198013 ± 1e-6, got {u:.8}"
    );
    let rel_to_2s = (u - 0.02).abs() / 0.02;
    assert!(
        rel_to_2s <= 0.01 + 1e-6,
        "expected within 1% of 2s = 0.02, got {rel_to_2s:.6}"
    );
}

/// Wright-Fisher simulation under genic selection (`N = 100`, `s = 0.05`,
/// `20,000` seeded lines starting at `1` copy) matches Kimura's `0.0951626`
/// within `±0.008`.
#[test]
fn simulated_fixation_matches_kimura() {
    use simbiguity_evolution::{selection, wright_fisher};
    let fit = selection::Fitness::genic(0.05).expect("genic fitness");
    let mut pop = wright_fisher::Population::new(100, 20_000, 1, fit, Mutation::none(), 13579)
        .expect("selected drift ensemble");
    pop.run_until_absorbed(2_500);
    let empirical = pop.fixation_fraction();
    let expected = selection::fixation_probability(100, 0.05, 1.0 / 200.0);
    assert!(
        (empirical - 0.0951626).abs() <= 0.008 && (empirical - expected).abs() <= 0.008,
        "expected empirical fixation 0.0951626 ({expected:.6}) ± 0.008, got {empirical:.6}"
    );
}

/// Deterministic mutation-selection recursion for a deleterious recessive
/// allele (`μ = 1e-5`, `s = 0.1`) converges to `q̂ = √(μ/s) = 0.01` within `±2%`,
/// and partially dominant balance matches `μ / (h s)`.
#[test]
fn mutation_selection_balance_recessive() {
    let q_theory =
        simbiguity_evolution::balance::recessive_equilibrium(1e-5, 0.1).expect("recessive balance");
    assert!((q_theory - 0.01).abs() <= 1e-12);

    let q_sim = simbiguity_evolution::balance::iterate_balance(0.05, 1e-5, 0.0, 0.1, 8_000)
        .expect("iterate balance");
    let rel_err = (q_sim - 0.01).abs() / 0.01;
    assert!(
        rel_err <= 0.02,
        "expected q̂ = 0.01 ± 2%, got {q_sim:.6} (rel_err={rel_err:.4})"
    );

    let q_dom = simbiguity_evolution::balance::partially_dominant_equilibrium(1e-5, 0.2, 0.1)
        .expect("partial dominance");
    assert!((q_dom - 5e-4).abs() <= 1e-12);
}

/// Haldane's (1924) peppered moth benchmark: dominant *carbonaria* with
/// *typica* fitness `2/3` (`s = 1/3`) sweeps from `1%` to `99%` melanic
/// phenotype in **45** exact discrete generations.
#[test]
fn haldane_peppered_moth_sweep_generations() {
    let gens = simbiguity_evolution::camouflage::haldane_sweep_generations(0.01, 0.99, 1.0 / 3.0)
        .expect("haldane sweep");
    assert_eq!(gens, 45, "Haldane (1924) sweep must take exactly 45 gens");
}

/// When bark lightness sits exactly halfway between *typica* (`0.50`) and
/// *carbonaria* (`0.06`) wing reflectance (`L_bark = 0.28`), both morphs have
/// identical camouflage contrast so selection `s == 0` within `±1e-12`.
#[test]
fn equal_contrast_gives_neutral_selection() {
    let mid_l = 0.5
        * (simbiguity_evolution::camouflage::MothMorph::Typica.wing_reflectance()
            + simbiguity_evolution::camouflage::MothMorph::Carbonaria.wing_reflectance());
    let pred = simbiguity_evolution::camouflage::PredatorModel::default();
    let s_typ = simbiguity_evolution::camouflage::selection_against_typica(mid_l, pred);
    let s_carb = simbiguity_evolution::camouflage::selection_against_carbonaria(mid_l, pred);
    assert!(
        (s_typ - 0.0).abs() <= 1e-12,
        "expected s_typica == 0 at midpoint bark, got {s_typ:.3e}"
    );
    assert!(
        (s_carb - 0.0).abs() <= 1e-12,
        "expected s_carbonaria == 0 at midpoint bark, got {s_carb:.3e}"
    );
}

/// Darkening bark with coal soot reverses the sign of natural selection:
/// selection against *typica* is strictly positive on sooty bark (`L = 0.08`)
/// and selection against *carbonaria* is strictly positive on pale lichen bark
/// (`L = 0.45`).
#[test]
fn soot_reverses_sign_of_selection() {
    use simbiguity_evolution::camouflage;
    let pred = camouflage::PredatorModel::default();
    let s_typ = camouflage::selection_against_typica(0.08, pred);
    let s_carb = camouflage::selection_against_carbonaria(0.45, pred);
    assert!(
        s_typ > 0.0,
        "expected positive s against typica on soot, got {s_typ}"
    );
    assert!(
        s_carb > 0.0,
        "expected positive s against carbonaria on lichen, got {s_carb}"
    );
    assert!(camouflage::selection_against_typica(0.45, pred) < 0.0);

    // Check bark lightness curve and survival bounds.
    assert!(bark_lightness_from_soot(0.0) > bark_lightness_from_soot(1.0));
    assert!(manchester_soot_for_year(1895.0) > manchester_soot_for_year(1840.0));
    assert!(manchester_soot_for_year(1950.0) > manchester_soot_for_year(2005.0));
    let fit = camouflage_fitness(0.08, pred, 1.0);
    assert!(fit.w_dom > fit.w_rec);
    assert!((fit.w_het - fit.w_dom).abs() <= 1e-12);
    assert!(
        predation_survival(0.08, MothMorph::Carbonaria, pred)
            > predation_survival(0.08, MothMorph::Typica, pred)
    );
}

/// Stepping-stone spatial cline width scales as `w ∝ σ / √s` (`σ = √m`):
/// doubling `σ` (4× `m`) at fixed `s` doubles cline width (`2.0 ± 5%`), and
/// quartering `s` at fixed `σ` also doubles cline width (`2.0 ± 5%`).
#[test]
fn cline_width_scales_with_sigma_over_root_s() {
    use simbiguity_evolution::cline;
    // Use a long 160-deme chain so boundary reflections do not clip the cline.
    let mut base = cline::Cline::step_environment(160, 0.08, 0.02, None, 1).expect("base cline");
    base.step_generations(1_200);
    let w_base = base.cline_width();

    // Double sigma => 4x migration (0.08 -> 0.32).
    let mut wide_m = cline::Cline::step_environment(160, 0.32, 0.02, None, 1).expect("4x m cline");
    wide_m.step_generations(1_200);
    let ratio_sigma = wide_m.cline_width() / w_base;
    assert!(
        (ratio_sigma - 2.0).abs() <= 0.10,
        "doubling sigma should double cline width (2.0 ± 5%), got {ratio_sigma:.4}"
    );

    // Quarter s (0.02 -> 0.005) at fixed m = 0.08.
    let mut weak_s =
        cline::Cline::step_environment(160, 0.08, 0.005, None, 1).expect("quarter s cline");
    weak_s.step_generations(3_000);
    let ratio_s = weak_s.cline_width() / w_base;
    assert!(
        (ratio_s - 2.0).abs() <= 0.10,
        "quartering s should double cline width (2.0 ± 5%), got {ratio_s:.4}"
    );
}

/// At `m = 0.32, s = 0.005` on a 160-deme stepping-stone chain run 6,000
/// generations to steady state, the measured cline width matches Nagylaki's
/// `sqrt(3m/s) = 13.856406` within both the `±1%` required band and the
/// `±0.2%` target band.
#[test]
fn step_cline_width_matches_nagylaki() {
    let mut cline = Cline::step_environment(160, 0.32, 0.005, None, 1).expect("step cline");
    cline.step_generations(6_000);
    let width = cline.cline_width();
    let expected = 13.856406_f64;
    let theory = step_cline_width(0.32, 0.005).expect("reference width");
    assert!(
        (width - expected).abs() / expected <= 0.01 && (width - theory).abs() / theory <= 0.01,
        "required ±1% width match failed: width={width:.6}, expected={expected:.6}, theory={theory:.6}"
    );
    assert!(
        (width - expected).abs() / expected <= 0.002 && (width - theory).abs() / theory <= 0.002,
        "target ±0.2% width match failed: width={width:.6}, expected={expected:.6}, theory={theory:.6}"
    );
}

/// In the wider continuum regime `m = 0.5, s = 0.002` (240 demes, 15,000
/// generations), measured cline width matches `sqrt(3m/s) = 27.386128` within
/// `±0.1%`.
#[test]
fn wide_step_cline_width_matches_nagylaki() {
    let mut cline = Cline::step_environment(240, 0.5, 0.002, None, 1).expect("wide step cline");
    cline.step_generations(15_000);
    let width = cline.cline_width();
    let expected = 27.386128_f64;
    let theory = step_cline_width(0.5, 0.002).expect("wide reference width");
    assert!(
        (width - expected).abs() / expected <= 0.001 && (width - theory).abs() / theory <= 0.001,
        "wide cline width expected {expected:.6} ({theory:.6}) ± 0.1%, got {width:.6}"
    );
}

/// At `m = 0.32, s = 0.005` (160 demes, 6,000 generations), the first deme
/// right of the step (deme 80, `x = 0.5`) matches Haldane-Nagylaki's closed
/// form `0.464891` within `±0.5%`.
#[test]
fn step_cline_centre_frequency_matches_closed_form() {
    let mut cline = Cline::step_environment(160, 0.32, 0.005, None, 1).expect("step cline");
    cline.step_generations(6_000);
    let p_sim = cline.cline_frequency(80);
    let expected = 0.464891_f64;
    let p_theory = step_cline_frequency(0.32, 0.005, 0.5).expect("centre theory");
    assert!(
        (p_sim - expected).abs() / expected <= 0.005
            && (p_sim - p_theory).abs() / p_theory <= 0.005,
        "deme 80 expected {expected:.6} ({p_theory:.6}) ± 0.5%, got {p_sim:.6}"
    );
}

/// At `m = 0.32, s = 0.005` (160 demes, 6,000 generations), deme 90 in the
/// exponential tail (`x = 10.5`) matches the closed-form frequency `0.091799`
/// within `±0.5%`.
#[test]
fn step_cline_tail_frequency_matches_closed_form() {
    let mut cline = Cline::step_environment(160, 0.32, 0.005, None, 1).expect("step cline");
    cline.step_generations(6_000);
    let p_sim = cline.cline_frequency(90);
    let expected = 0.091799_f64;
    let p_theory = step_cline_frequency(0.32, 0.005, 10.5).expect("tail theory");
    assert!(
        (p_sim - expected).abs() / expected <= 0.005
            && (p_sim - p_theory).abs() / p_theory <= 0.005,
        "deme 90 expected {expected:.6} ({p_theory:.6}) ± 0.5%, got {p_sim:.6}"
    );
}

/// Across all 80 symmetric deme pairs around the environmental step of a
/// 160-deme cline (`m = 0.32, s = 0.005`, 6,000 generations), the steady-state
/// profile is odd about `1/2` (`max |p(79 - k) + p(80 + k) - 1| <= 1e-12`).
#[test]
fn step_cline_is_symmetric_about_one_half() {
    let mut cline = Cline::step_environment(160, 0.32, 0.005, None, 1).expect("step cline");
    cline.step_generations(6_000);
    let mut max_asym = 0.0_f64;
    for k in 0..80usize {
        let asym = (cline.cline_frequency(79 - k) + cline.cline_frequency(80 + k) - 1.0).abs();
        if asym > max_asym {
            max_asym = asym;
        }
    }
    assert!(
        max_asym <= 1e-12,
        "expected symmetry about 0.5 within 1e-12, got max_asym={max_asym:.3e}"
    );
}

/// Reference width formula `step_cline_width(0.32, 0.005)` returns exact
/// `sqrt(192) = 13.856406460551018` within `±1e-9`.
#[test]
fn step_cline_width_reference_formula() {
    let w = step_cline_width(0.32, 0.005).expect("step_cline_width");
    let exact = 192.0_f64.sqrt();
    assert!(
        (w - exact).abs() <= 1e-9,
        "expected {exact:.12} ± 1e-9, got {w:.12}"
    );
    assert!((w - 13.856406).abs() <= 1e-6);
}

/// Bit-exact `Snapshot` save/restore and deterministic replay produce zero
/// fingerprint difference across `Population`, `PepperedMoth`, and `Cline`.
#[test]
fn evolution_deterministic_replay() {
    // 1. Wright-Fisher Population snapshot + replay.
    let mut pop = Population::from_frequency(
        40,
        32,
        0.5,
        Fitness::genic(0.02).expect("genic"),
        Mutation::new(1e-4, 1e-4).expect("mut"),
        999,
    )
    .expect("pop");
    pop.step(Seconds(10.0));
    let snap = pop.snapshot();
    pop.apply(PopulationInput::SetFitness(Fitness::neutral()));
    pop.step(Seconds(15.0));
    let fp1 = pop.fingerprint();

    pop.restore(&snap);
    pop.apply(PopulationInput::SetFitness(Fitness::neutral()));
    pop.step(Seconds(15.0));
    let fp2 = pop.fingerprint();
    assert_eq!(
        fp1 ^ fp2,
        0,
        "Population replay fingerprint must match bit-for-bit"
    );

    // 2. PepperedMoth snapshot + replay.
    let mut moth = PepperedMoth::new(
        Some(200),
        0.05,
        0.10,
        PredatorModel::default(),
        1.0,
        Mutation::new(1e-4, 1e-4).expect("mut"),
        1848,
    )
    .expect("moth");
    moth.step(Seconds(8.0));
    let m_snap = moth.snapshot();
    moth.apply(PepperedMothInput::SetSoot(0.85));
    moth.step(Seconds(12.0));
    let m_fp1 = moth.fingerprint();

    moth.restore(&m_snap);
    moth.apply(PepperedMothInput::SetSoot(0.85));
    moth.step(Seconds(12.0));
    let m_fp2 = moth.fingerprint();
    assert_eq!(
        m_fp1 ^ m_fp2,
        0,
        "PepperedMoth replay fingerprint must match bit-for-bit"
    );

    // 3. Spatial Cline snapshot + replay.
    let mut cline = Cline::step_environment(20, 0.12, 0.05, Some(250), 321).expect("cline");
    cline.step(Seconds(5.0));
    let c_snap = cline.snapshot();
    cline.apply(ClineInput::SetMigration(0.20));
    cline.step(Seconds(10.0));
    let c_fp1 = cline.fingerprint();

    cline.restore(&c_snap);
    cline.apply(ClineInput::SetMigration(0.20));
    cline.step(Seconds(10.0));
    let c_fp2 = cline.fingerprint();
    assert_eq!(
        c_fp1 ^ c_fp2,
        0,
        "Cline replay fingerprint must match bit-for-bit"
    );
}

/// Validation and selection helper edge cases reject non-finite or out-of-range
/// parameters with typed `EvolutionError` variants and maintain monotonic `Δp`.
#[test]
fn selection_and_error_validation_contracts() {
    let over = Fitness::new(0.8, 1.0, 0.7).expect("overdominant");
    assert!(delta_p(0.2, over) > 0.0);
    assert!(delta_p(0.9, over) < 0.0);
    assert!(selection_step(0.5, Fitness::dominant(0.3).expect("dom")) > 0.5);
    assert!(
        deterministic_step(
            0.0,
            Fitness::neutral(),
            Mutation::new(0.0, 0.01).expect("m")
        ) > 0.0
    );

    assert!(matches!(
        Population::new(0, 10, 0, Fitness::neutral(), Mutation::none(), 1),
        Err(EvolutionError::InvalidPopulationSize)
    ));
    assert!(matches!(
        Population::new(10, 0, 1, Fitness::neutral(), Mutation::none(), 1),
        Err(EvolutionError::InvalidLineCount)
    ));
    assert!(matches!(
        Cline::step_environment(1, 0.1, 0.1, None, 1),
        Err(EvolutionError::InvalidDemeCount)
    ));
    assert!(matches!(
        Fitness::new(-1.0, 1.0, 1.0),
        Err(EvolutionError::InvalidFitness { .. })
    ));
    assert!(matches!(
        expected_genotypes(1.5),
        Err(EvolutionError::InvalidFrequency { .. })
    ));
}

/// Public accessors and setters across `GenotypeFreqs`, `Fitness`, `Mutation`,
/// `Population`, `PepperedMoth`, and `Cline` report consistent state and
/// enforce parameter invariants.
#[test]
fn public_accessors_and_setters_contract() {
    let g = GenotypeFreqs::new(0.36, 0.48, 0.16).expect("valid genotypes");
    assert!((g.allele_p() - 0.6).abs() <= 1e-12);
    assert!((g.allele_q() - 0.4).abs() <= 1e-12);

    assert!(Fitness::neutral().is_neutral());
    let del_rec = Fitness::deleterious_recessive(0.2, 0.0).expect("deleterious recessive");
    assert!(!del_rec.is_neutral());
    assert!(Mutation::none().is_zero());
    assert!(!Mutation::new(1e-4, 0.0).expect("mut").is_zero());

    let mut pop = Population::new(10, 64, 10, Fitness::neutral(), Mutation::none(), 77)
        .expect("small neutral pop");
    assert_eq!(pop.line_count(), 64);
    assert_eq!(pop.allele_count(0), 10);
    assert!((pop.mean_frequency() - 0.5).abs() <= 1e-12);
    pop.set_fitness(Fitness::genic(0.02).expect("genic"))
        .expect("set fitness");
    pop.set_mutation(Mutation::none()).expect("set mutation");
    pop.run_until_absorbed(400);
    assert_eq!(
        pop.fixed_count() + pop.lost_count() + pop.polymorphic_count(),
        64
    );
    let times = pop.fixation_times();
    assert_eq!(times.len(), pop.fixed_count());
    let first_fixed_line = (0..pop.line_count()).find(|&i| pop.fixation_time(i).is_some());
    assert!(first_fixed_line.is_some());

    let mut moth = PepperedMoth::new(
        None,
        0.1,
        0.45,
        PredatorModel::default(),
        1.0,
        Mutation::none(),
        12,
    )
    .expect("moth");
    assert!((moth.bark_lightness() - 0.45).abs() <= 1e-12);
    assert!((moth.carbonaria_allele() - 0.1).abs() <= 1e-12);
    assert!((moth.melanic_phenotype() - 0.19).abs() <= 1e-12);
    moth.set_bark_lightness(0.08).expect("soot bark");
    moth.set_predator(PredatorModel::new(0.5, 0.24).expect("pred"))
        .expect("set pred");
    moth.set_population_size(Some(500)).expect("set pop size");
    moth.step_generations(5);
    assert!(moth.carbonaria_allele() > 0.1);
    assert!((moth.bark_lightness() - 0.08).abs() <= 1e-12);

    let mut cline = Cline::step_environment(8, 0.16, 0.05, None, 5).expect("cline");
    assert_eq!(cline.deme_count(), 8);
    assert!((cline.dispersal_sigma() - 0.4).abs() <= 1e-12);
    let neutral_vec = vec![Fitness::neutral(); 8];
    cline
        .set_fitness_per_deme(neutral_vec)
        .expect("set fitness per deme");
    cline.step_generations(10);
    assert!(cline.cline_frequency(0) > cline.cline_frequency(7));
}

/// Advisory real-time budget: one Wright-Fisher generation of 10,000 replicate
/// lines at `N = 500` completes within 2 ms when run in release mode.
#[test]
#[ignore = "realtime_budget"]
fn wright_fisher_10000_lines_generation() {
    let mut pop =
        Population::from_frequency(500, 10_000, 0.5, Fitness::neutral(), Mutation::none(), 2026)
            .expect("10k lines");
    // Warm up allocator/caches.
    pop.step_generation();

    let mut samples_ms = Vec::with_capacity(20);
    for _ in 0..20 {
        let t0 = Instant::now();
        pop.step_generation();
        samples_ms.push(t0.elapsed().as_secs_f64() * 1000.0);
    }
    samples_ms.sort_by(|a, b| a.total_cmp(b));
    let p99_idx = ((samples_ms.len() * 99) / 100).min(samples_ms.len() - 1);
    let p99_ms = samples_ms[p99_idx];
    assert!(
        p99_ms <= 2.0,
        "10,000-line Wright-Fisher generation p99 took {p99_ms:.3} ms (budget <= 2.0 ms)"
    );
}
