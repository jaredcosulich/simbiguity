//! Exact closed-form diploid selection laws pinned against `selection_step`,
//! `deterministic_step`, `Fitness::multiplicative`, `Fitness::overdominant`,
//! `overdominant_equilibrium`, and `overdominant_contraction`.

use simbiguity_evolution::{
    deterministic_step, overdominant_contraction, overdominant_equilibrium, selection_step,
    EvolutionError, Fitness, Mutation,
};

/// Multiplicative fitness `w = ((1+s)², 1+s, 1)` turns diploid selection into
/// the exact geometric odds law `p_t / q_t = (1 + s)^t · (p_0 / q_0)`:
/// for `s = 0.05` and `p_0 = 0.01`, `p_100 = 0.5705013` within `±1e-12` of the
/// exact closed form.
#[test]
fn multiplicative_selection_odds_grow_geometrically() {
    let s = 0.05_f64;
    let fitness = Fitness::multiplicative(s).expect("valid multiplicative fitness");
    assert!((fitness.w_dom - 1.05 * 1.05).abs() <= 1e-15);
    assert!((fitness.w_het - 1.05).abs() <= 1e-15);
    assert!((fitness.w_rec - 1.0).abs() <= 1e-15);

    let p0 = 0.01_f64;
    let odds0 = p0 / (1.0 - p0);
    let mut p = p0;
    for t in 1..=100i32 {
        p = selection_step(p, fitness);
        let expected_odds = (1.0 + s).powi(t) * odds0;
        let expected_p = expected_odds / (1.0 + expected_odds);
        assert!(
            (p - expected_p).abs() <= 1e-12,
            "generation {t}: expected p={expected_p:.15}, got {p:.15}"
        );
    }

    let exact_odds_100 = 1.05_f64.powi(100) * (0.01 / 0.99);
    let exact_p_100 = exact_odds_100 / (1.0 + exact_odds_100);
    assert!(
        (p - exact_p_100).abs() <= 1e-12,
        "expected p_100={exact_p_100:.15} ± 1e-12, got {p:.15}"
    );
    assert!(
        (p - 0.5705013).abs() <= 1e-7,
        "expected p_100 ≈ 0.5705013, got {p:.9}"
    );

    // Negative s > -1 decays odds geometrically by the same exact law.
    let neg_fit = Fitness::multiplicative(-0.05).expect("valid negative multiplicative s");
    let mut p_neg = 0.5_f64;
    for _ in 0..20 {
        p_neg = selection_step(p_neg, neg_fit);
    }
    let neg_odds = 0.95_f64.powi(20);
    let neg_expected = neg_odds / (1.0 + neg_odds);
    assert!((p_neg - neg_expected).abs() <= 1e-12);
}

/// A completely recessive lethal (`w = (1, 1, 0)`) obeys the exact harmonic
/// decay `q_t = q_0 / (1 + t · q_0)`: starting from `q_0 = 0.5`,
/// `q_100 = 1 / 102 = 0.00980392...` within `±1e-12`.
#[test]
fn recessive_lethal_frequency_falls_as_q0_over_one_plus_t_q0() {
    let fitness = Fitness::deleterious_recessive(1.0, 0.0).expect("recessive lethal fitness");
    let q0 = 0.5_f64;
    let mut p = 1.0 - q0;

    for t in 1..=100u32 {
        p = selection_step(p, fitness);
        let q = 1.0 - p;
        let expected_q = q0 / (1.0 + f64::from(t) * q0);
        assert!(
            (q - expected_q).abs() <= 1e-12,
            "generation {t}: expected q={expected_q:.15}, got {q:.15}"
        );
    }

    let q_100 = 1.0 - p;
    let exact_q_100 = 1.0 / 102.0;
    assert!(
        (q_100 - exact_q_100).abs() <= 1e-12,
        "expected q_100 = 1/102 ({exact_q_100:.15}) ± 1e-12, got {q_100:.15}"
    );
    assert!(
        (q_100 - 0.00980392).abs() <= 1e-8,
        "expected q_100 ≈ 0.00980392, got {q_100:.10}"
    );
}

/// Heterozygote advantage `w = (1 − s, 1, 1 − t)` with `s = 0.2, t = 0.3`
/// settles to the interior equilibrium `p̂ = t / (s + t) = 0.6` within `±1e-9`
/// after 300 generations from both below (`p_0 = 0.1`) and above (`p_0 = 0.9`).
#[test]
fn overdominance_settles_at_t_over_s_plus_t() {
    let s = 0.2_f64;
    let t = 0.3_f64;
    let fitness = Fitness::overdominant(s, t).expect("overdominant fitness");
    let p_hat = overdominant_equilibrium(s, t).expect("overdominant equilibrium");
    assert!(
        (p_hat - 0.6).abs() <= 1e-15,
        "expected p_hat = 0.6, got {p_hat:.15}"
    );
    assert!(
        (selection_step(p_hat, fitness) - p_hat).abs() <= 1e-15,
        "p_hat must be a fixed point of selection_step"
    );

    let mut p_low = 0.1_f64;
    for _ in 0..300 {
        p_low = selection_step(p_low, fitness);
    }
    assert!(
        (p_low - 0.6).abs() <= 1e-9,
        "expected p_300 from 0.1 = 0.6 ± 1e-9, got {p_low:.15}"
    );

    let mut p_high = 0.9_f64;
    for _ in 0..300 {
        p_high = selection_step(p_high, fitness);
    }
    assert!(
        (p_high - 0.6).abs() <= 1e-9,
        "expected p_300 from 0.9 = 0.6 ± 1e-9, got {p_high:.15}"
    );
}

/// Near the interior overdominant equilibrium `p̂ = 0.6` (`s = 0.2, t = 0.3`),
/// deviations contract each generation by `λ = 1 − (st/(s+t)) / w̄(p̂) = 19/22`
/// (`0.8636364`): mean `e_{n+1}/e_n` over generations 10..30 from `p_0 = 0.6 + 1e-4`
/// matches `19/22` within `±1e-4`.
#[test]
fn overdominance_contracts_by_nineteen_twenty_seconds() {
    let s = 0.2_f64;
    let t = 0.3_f64;
    let fitness = Fitness::overdominant(s, t).expect("overdominant fitness");
    let p_hat = overdominant_equilibrium(s, t).expect("overdominant equilibrium");
    let lambda_theory = overdominant_contraction(s, t).expect("overdominant contraction");
    let exact_lambda = 19.0 / 22.0;

    assert!(
        (lambda_theory - exact_lambda).abs() <= 1e-15,
        "expected λ = 19/22 ({exact_lambda:.15}), got {lambda_theory:.15}"
    );
    assert!(
        (lambda_theory - 0.8636364).abs() <= 1e-7,
        "expected λ ≈ 0.8636364, got {lambda_theory:.9}"
    );

    let mut p = p_hat + 1e-4;
    let mut ratio_sum = 0.0_f64;
    let mut ratio_count = 0usize;
    for gen in 0..30usize {
        let e_n = p - p_hat;
        let p_next = selection_step(p, fitness);
        let e_next = p_next - p_hat;
        if gen >= 10 {
            ratio_sum += e_next / e_n;
            ratio_count += 1;
        }
        p = p_next;
    }

    assert_eq!(ratio_count, 20);
    let mean_lambda = ratio_sum / ratio_count as f64;
    assert!(
        (mean_lambda - exact_lambda).abs() <= 1e-4,
        "expected measured λ = 19/22 ({exact_lambda:.7}) ± 1e-4, got {mean_lambda:.7}"
    );
    assert!(
        (mean_lambda - 0.8636364).abs() <= 1e-4,
        "expected measured λ = 0.8636364 ± 1e-4, got {mean_lambda:.7}"
    );
}

/// With `Mutation::none()`, `deterministic_step` must match `selection_step`
/// bit-for-bit (`to_bits()`) at every generation across multiplicative,
/// recessive-lethal, and overdominant selection regimes.
#[test]
fn deterministic_step_without_mutation_matches_selection_step() {
    let cases = [
        (
            "multiplicative",
            Fitness::multiplicative(0.05).expect("multiplicative"),
            0.01_f64,
            100usize,
        ),
        (
            "recessive_lethal",
            Fitness::deleterious_recessive(1.0, 0.0).expect("recessive lethal"),
            0.5_f64,
            100usize,
        ),
        (
            "overdominant",
            Fitness::overdominant(0.2, 0.3).expect("overdominant"),
            0.1_f64,
            300usize,
        ),
    ];

    for (label, fitness, p0, gens) in cases {
        let mut p_sel = p0;
        let mut p_det = p0;
        for step in 1..=gens {
            p_sel = selection_step(p_sel, fitness);
            p_det = deterministic_step(p_det, fitness, Mutation::none());
            assert_eq!(
                p_det.to_bits(),
                p_sel.to_bits(),
                "{label} diverged at generation {step}: sel={p_sel:.17}, det={p_det:.17}"
            );
        }
    }
}

/// `Fitness::multiplicative`, `Fitness::overdominant`, `overdominant_equilibrium`,
/// and `overdominant_contraction` accept valid boundary values and reject
/// out-of-range or non-finite parameters with `EvolutionError::InvalidParameter`.
#[test]
fn multiplicative_and_overdominant_constructors_reject_invalid_s() {
    // Valid boundary inputs.
    let lethal_a = Fitness::multiplicative(-1.0).expect("s = -1 gives (0, 0, 1)");
    assert_eq!(lethal_a, Fitness::new(0.0, 0.0, 1.0).expect("valid"));
    let neutral = Fitness::multiplicative(0.0).expect("s = 0 is neutral");
    assert!(neutral.is_neutral());
    let symmetric_over = Fitness::overdominant(1.0, 1.0).expect("s = t = 1 gives (0, 1, 0)");
    assert_eq!(symmetric_over, Fitness::new(0.0, 1.0, 0.0).expect("valid"));
    let neutral_over = Fitness::overdominant(0.0, 0.0).expect("s = t = 0 is neutral");
    assert!(neutral_over.is_neutral());
    assert!((overdominant_equilibrium(1.0, 1.0).expect("valid") - 0.5).abs() <= 1e-15);
    assert!(overdominant_contraction(1.0, 1.0).expect("valid").abs() <= 1e-15);

    // Invalid multiplicative s values.
    for bad_s in [-1.0001, -2.0, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        assert!(matches!(
            Fitness::multiplicative(bad_s),
            Err(EvolutionError::InvalidParameter { name: "s", .. })
        ));
    }

    // Invalid overdominant fitness parameters (s or t outside [0, 1] or non-finite).
    for bad in [-0.01, 1.01, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        assert!(matches!(
            Fitness::overdominant(bad, 0.3),
            Err(EvolutionError::InvalidParameter { name: "s", .. })
        ));
        assert!(matches!(
            Fitness::overdominant(0.2, bad),
            Err(EvolutionError::InvalidParameter { name: "t", .. })
        ));
    }

    // Invalid overdominant equilibrium & contraction parameters (must be in (0, 1]).
    for bad in [0.0, -0.1, 1.01, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        assert!(matches!(
            overdominant_equilibrium(bad, 0.3),
            Err(EvolutionError::InvalidParameter { name: "s", .. })
        ));
        assert!(matches!(
            overdominant_equilibrium(0.2, bad),
            Err(EvolutionError::InvalidParameter { name: "t", .. })
        ));
        assert!(matches!(
            overdominant_contraction(bad, 0.3),
            Err(EvolutionError::InvalidParameter { name: "s", .. })
        ));
        assert!(matches!(
            overdominant_contraction(0.2, bad),
            Err(EvolutionError::InvalidParameter { name: "t", .. })
        ));
    }
}
