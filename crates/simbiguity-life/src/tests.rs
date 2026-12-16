use alloc::format;
use alloc::vec;

use simbiguity_core::{Rng, Seconds, Simulation, Snapshot};

use crate::{
    bare_planet_temperature_k, chi_squared, chi_squared_ratios, cross, expected_genotype_ratios,
    expected_ratios, growth_rate, offspring, offspring_with_rng, Allele, DaisySpecies, Daisyworld,
    DaisyworldInput, DaisyworldParams, Dominance, Garden, GardenInput, GardenParams, Gene,
    Genotype, LifeError, LotkaVolterra, LotkaVolterraInput, LotkaVolterraParams, Phenotype,
    Rational, TraitExpression, CLASSIC_GROUND_ALBEDO, CLASSIC_OPTIMUM_TEMP_C, CLASSIC_SOLAR_FLUX,
    CLASSIC_TOLERANCE_HALF_WIDTH_C, DEFAULT_SEASON_DAYS, EXTINCTION_THRESHOLD, MENDEL_GREEN_PEAS,
    MENDEL_ROUND_PEAS, MENDEL_WRINKLED_PEAS, MENDEL_YELLOW_PEAS, ZERO_CELSIUS,
};

/// Starting the classic Lotka-Volterra model at its interior coexistence
/// equilibrium (`prey = 4`, `predators = 2.75`) drifts by at most `1e-9` over
/// 100 time units.
#[test]
fn equilibrium_stays_put() {
    let mut sim = LotkaVolterra::classic(4.0, 2.75).unwrap();
    assert_eq!(sim.equilibrium(), (4.0, 2.75));
    for _ in 0..1000 {
        sim.try_step(Seconds(0.1)).unwrap();
    }
    assert!((sim.prey() - 4.0).abs() <= 1e-9);
    assert!((sim.predators() - 2.75).abs() <= 1e-9);
    assert!((sim.time() - 100.0).abs() <= 1e-9);
}

/// A small perturbation around the Lotka-Volterra equilibrium oscillates with
/// the linearized textbook period `2*pi / sqrt(alpha * gamma) ≈ 9.472` within
/// 1%.
#[test]
fn small_cycles_have_the_textbook_period() {
    let mut sim = LotkaVolterra::classic(4.02, 2.75).unwrap();
    let analytic = sim.small_cycle_period();
    assert!((analytic - 9.472).abs() / 9.472 < 0.001);

    let dt = 0.01;
    let mut prev_y = sim.predators();
    let mut crossings = vec![];
    for _ in 0..4000 {
        let prev_t = sim.time();
        sim.try_step(Seconds(dt)).unwrap();
        let y = sim.predators();
        if prev_y < 2.75 && y >= 2.75 && sim.prey() > 4.0 {
            let frac = (2.75 - prev_y) / (y - prev_y);
            crossings.push(prev_t + frac * dt);
        }
        prev_y = y;
    }
    assert!(crossings.len() >= 3);
    let measured = crossings[2] - crossings[1];
    assert!(
        (measured - 9.472).abs() / 9.472 <= 0.01,
        "measured period {measured} drifted from 9.472"
    );
}

/// Fourth-order Runge-Kutta integration preserves the Lotka-Volterra
/// Hamiltonian invariant to within `1e-6` relative drift across 10 full cycles.
#[test]
fn invariant_is_conserved() {
    let mut sim = LotkaVolterra::classic(6.0, 1.8).unwrap();
    let v0 = sim.invariant();
    let ten_cycles = sim.small_cycle_period() * 10.0;
    let steps = 2000;
    let dt = ten_cycles / (steps as f64);
    for _ in 0..steps {
        sim.try_step(Seconds(dt)).unwrap();
    }
    let rel_drift = ((sim.invariant() - v0) / v0).abs();
    assert!(
        rel_drift <= 1e-6,
        "relative drift {rel_drift} exceeded 1e-6"
    );
}

/// `LotkaVolterra` rejects invalid rates, negative or NaN populations, and
/// non-positive time steps, and obeys `Simulation::apply` and `Snapshot`
/// restore identically.
#[test]
fn lotka_volterra_validation_and_simulation_traits() {
    assert_eq!(
        LotkaVolterra::new(
            LotkaVolterraParams {
                alpha: 0.0,
                ..LotkaVolterraParams::classic()
            },
            4.0,
            2.0,
        ),
        Err(LifeError::InvalidParameter("alpha"))
    );
    assert_eq!(
        LotkaVolterra::new(
            LotkaVolterraParams {
                beta: -1.0,
                ..LotkaVolterraParams::classic()
            },
            4.0,
            2.0,
        ),
        Err(LifeError::InvalidParameter("beta"))
    );
    assert_eq!(
        LotkaVolterra::new(
            LotkaVolterraParams {
                delta: f64::NAN,
                ..LotkaVolterraParams::classic()
            },
            4.0,
            2.0,
        ),
        Err(LifeError::InvalidParameter("delta"))
    );
    assert_eq!(
        LotkaVolterra::new(
            LotkaVolterraParams {
                gamma: f64::INFINITY,
                ..LotkaVolterraParams::classic()
            },
            4.0,
            2.0,
        ),
        Err(LifeError::InvalidParameter("gamma"))
    );
    assert_eq!(
        LotkaVolterra::classic(-0.1, 2.0),
        Err(LifeError::InvalidParameter("prey"))
    );
    assert_eq!(
        LotkaVolterra::classic(2.0, f64::NAN),
        Err(LifeError::InvalidParameter("predators"))
    );

    let zero = LotkaVolterra::classic(0.0, 2.0).unwrap();
    assert!(zero.invariant().is_nan());

    let mut sim = LotkaVolterra::classic(5.0, 2.0).unwrap();
    assert_eq!(sim.try_step(Seconds(-0.1)), Err(LifeError::InvalidTimeStep));
    assert_eq!(
        sim.try_step(Seconds(f64::NAN)),
        Err(LifeError::InvalidTimeStep)
    );
    sim.try_step(Seconds(0.0)).unwrap();
    assert_eq!(sim.state().steps, 0);

    let snap = sim.snapshot();
    sim.step(Seconds(0.5));
    assert_eq!(sim.state().steps, 1);
    sim.apply(LotkaVolterraInput::SetPopulations {
        prey: 7.0,
        predators: 3.0,
    });
    assert_eq!((sim.prey(), sim.predators()), (7.0, 3.0));
    let alt = LotkaVolterraParams {
        alpha: 1.2,
        beta: 0.3,
        delta: 0.2,
        gamma: 0.5,
    };
    sim.apply(LotkaVolterraInput::SetParams(alt));
    assert_eq!(sim.state().params, alt);

    sim.restore(&snap);
    assert_eq!(sim, snap);
}

/// Any Conservatory garden species driven below 1 individual is clamped to
/// exact zero and never spontaneously resurrects on later steps.
#[test]
fn extinct_stays_extinct() {
    let mut g = Garden::conservatory(500.0, 0.5, 4.0).unwrap();
    assert_eq!(g.ladybirds(), 0.0);
    assert!(g.state().any_extinct());
    for _ in 0..90 {
        g.try_step(Seconds(1.0)).unwrap();
    }
    assert_eq!(g.ladybirds(), 0.0);

    let mut collapsed = Garden::collapsed().unwrap();
    for _ in 0..180 {
        collapsed.try_step(Seconds(0.5)).unwrap();
    }
    assert_eq!(collapsed.ladybirds(), 0.0);
    assert!(collapsed.aphids() > 1500.0);
    // Stepping further must never resurrect an extinct population.
    for _ in 0..60 {
        collapsed.try_step(Seconds(0.5)).unwrap();
    }
    assert_eq!(collapsed.ladybirds(), 0.0);
}

/// The balanced three-species Conservatory garden survives a full 90-day
/// season above the extinction threshold and supports input updates and
/// `Snapshot` restore.
#[test]
fn garden_balanced_survives_season_and_validates_inputs() {
    let mut g = Garden::balanced().unwrap();
    let (ea, el, eb) = g.equilibrium();
    assert!((ea - 600.0).abs() < 1e-6);
    assert!((el - 35.0).abs() < 1e-6);
    assert!((eb - 4.0).abs() < 1e-6);

    let snap = g.snapshot();
    for _ in 0..180 {
        g.step(Seconds(DEFAULT_SEASON_DAYS / 180.0));
    }
    assert!(g.state().all_alive());
    assert!(g.aphids() >= EXTINCTION_THRESHOLD);
    assert!(g.ladybirds() >= EXTINCTION_THRESHOLD);
    assert!(g.birds() >= EXTINCTION_THRESHOLD);
    assert!((g.time() - DEFAULT_SEASON_DAYS).abs() < 1e-9);

    assert_eq!(g.try_step(Seconds(-1.0)), Err(LifeError::InvalidTimeStep));
    g.try_step(Seconds(0.0)).unwrap();

    g.apply(GardenInput::SetPopulations {
        aphids: 0.2,
        ladybirds: 10.0,
        birds: 2.0,
    });
    assert_eq!(g.aphids(), 0.0);
    assert_eq!(g.time(), 0.0);
    g.step(Seconds(2.0));
    assert_eq!(g.aphids(), 0.0);

    let mut p = GardenParams::conservatory();
    p.aphid_capacity = 2500.0;
    g.apply(GardenInput::SetParams(p));
    assert_eq!(g.state().params.aphid_capacity, 2500.0);

    g.restore(&snap);
    assert_eq!(g, snap);
}

/// `Garden::new` and `Garden::conservatory` reject zero, negative, or
/// non-finite ecological rates, carrying capacities, and initial population
/// counts with the offending parameter name.
#[test]
fn garden_rejects_invalid_parameters() {
    let base = GardenParams::conservatory();
    let bad_cases: [(&str, GardenParams); 8] = [
        (
            "aphid_growth_rate",
            GardenParams {
                aphid_growth_rate: 0.0,
                ..base
            },
        ),
        (
            "aphid_capacity",
            GardenParams {
                aphid_capacity: -10.0,
                ..base
            },
        ),
        (
            "ladybird_predation",
            GardenParams {
                ladybird_predation: 0.0,
                ..base
            },
        ),
        (
            "ladybird_conversion",
            GardenParams {
                ladybird_conversion: f64::NAN,
                ..base
            },
        ),
        (
            "ladybird_mortality",
            GardenParams {
                ladybird_mortality: -0.1,
                ..base
            },
        ),
        (
            "bird_predation",
            GardenParams {
                bird_predation: 0.0,
                ..base
            },
        ),
        (
            "bird_conversion",
            GardenParams {
                bird_conversion: f64::INFINITY,
                ..base
            },
        ),
        (
            "bird_mortality",
            GardenParams {
                bird_mortality: -1.0,
                ..base
            },
        ),
    ];
    for (field, params) in bad_cases {
        assert_eq!(
            Garden::new(params, 100.0, 10.0, 2.0),
            Err(LifeError::InvalidParameter(field))
        );
    }
    assert_eq!(
        Garden::conservatory(-1.0, 10.0, 2.0),
        Err(LifeError::InvalidParameter("aphids"))
    );
    assert_eq!(
        Garden::conservatory(100.0, -1.0, 2.0),
        Err(LifeError::InvalidParameter("ladybirds"))
    );
    assert_eq!(
        Garden::conservatory(100.0, 10.0, -1.0),
        Err(LifeError::InvalidParameter("birds"))
    );
}

/// A monohybrid `Aa x Aa` cross under complete dominance yields an exact 3/4
/// dominant to 1/4 recessive phenotype ratio.
#[test]
fn monohybrid_cross_expects_three_to_one() {
    let gene = Gene::mendel_seed_shape();
    let parent = Genotype::from_symbols("Aa").unwrap();
    let ratios = expected_ratios(&parent, &parent, &[gene]).unwrap();
    assert_eq!(ratios.len(), 2);
    assert_eq!(ratios[0].0.traits, vec![TraitExpression::Dominant]);
    assert_eq!(ratios[0].1, Rational::raw(3, 4));
    assert_eq!(ratios[0].1.as_f64(), 0.75);
    assert_eq!(ratios[1].0.traits, vec![TraitExpression::Recessive]);
    assert_eq!(ratios[1].1, Rational::raw(1, 4));
    assert_eq!(ratios[1].1.as_f64(), 0.25);
}

/// An unlinked dihybrid `AaBb x AaBb` cross enumerates Mendel's exact
/// `9/16 : 3/16 : 3/16 : 1/16` phenotype ratios summing to 1.
#[test]
fn dihybrid_cross_expects_nine_three_three_one() {
    let genes = [Gene::mendel_seed_shape(), Gene::mendel_seed_colour()];
    let parent = Genotype::from_symbols("AaBb").unwrap();
    let ratios = expected_ratios(&parent, &parent, &genes).unwrap();
    let fracs: alloc::vec::Vec<Rational> = ratios.iter().map(|(_, r)| *r).collect();
    assert_eq!(
        fracs,
        vec![
            Rational::raw(9, 16),
            Rational::raw(3, 16),
            Rational::raw(3, 16),
            Rational::raw(1, 16),
        ]
    );
    let sum: f64 = fracs.iter().map(|r| r.as_f64()).sum();
    assert_eq!(sum, 1.0);
}

/// Incomplete dominance in a snapdragon `Rr x Rr` cross yields exact 1/4 red,
/// 1/2 intermediate pink, and 1/4 white phenotype ratios.
#[test]
fn incomplete_dominance_gives_pink() {
    let snap = Gene::snapdragon_flower();
    assert_eq!(snap.dominance, Dominance::Incomplete);
    let parent = Genotype::from_symbols("Rr").unwrap();
    let ratios = expected_ratios(&parent, &parent, &[snap]).unwrap();
    assert_eq!(ratios.len(), 3);
    assert_eq!(ratios[0].1, Rational::raw(1, 4));
    assert_eq!(ratios[1].0.traits, vec![TraitExpression::Intermediate]);
    assert_eq!(ratios[1].0.label(&[snap]), "pink");
    assert_eq!(ratios[1].1, Rational::raw(2, 4));
    assert_eq!(ratios[1].1.as_f64(), 0.5);
    assert_eq!(ratios[2].1, Rational::raw(1, 4));
}

/// Sampling 10,000 seeded `Aa x Aa` offspring produces a dominant phenotype
/// fraction within `±0.02` of the exact `0.75` Mendelian expectation.
#[test]
fn seeded_offspring_scatter_near_the_expectation() {
    let gene = Gene::mendel_seed_shape();
    let parent = Genotype::from_symbols("Aa").unwrap();
    let kids = offspring(&parent, &parent, 12345, 10_000).unwrap();
    assert_eq!(kids.len(), 10_000);
    let dom = kids
        .iter()
        .filter(|g| g.phenotype(&[gene]).unwrap().traits == [TraitExpression::Dominant])
        .count();
    let frac = (dom as f64) / 10_000.0;
    assert!(
        (frac - 0.75).abs() <= 0.02,
        "dominant fraction {frac} outside 0.75 ± 0.02"
    );
}

/// Repeating an offspring draw with the same seed yields the exact same
/// genotype sequence across both `offspring` and `offspring_with_rng`.
#[test]
fn same_seed_same_offspring() {
    let pa = Genotype::from_symbols("Bb").unwrap();
    let pb = Genotype::from_symbols("Bb").unwrap();
    let first = offspring(&pa, &pb, 777, 128).unwrap();
    let second = offspring(&pa, &pb, 777, 128).unwrap();
    assert_eq!(first, second);
    let exact_match = usize::from(first == second);
    assert_eq!(exact_match, 1);

    let mut rng = Rng::new(777);
    let third = offspring_with_rng(&pa, &pb, &mut rng, 128).unwrap();
    assert_eq!(first, third);
}

/// Genotype canonicalization (`bB` equals `Bb`), Punnett-square cell counts,
/// `Rational` reduction, phenotype labels, and malformed-input guards all
/// behave as specified.
#[test]
fn genetics_canonicalization_punnett_and_errors() {
    let vine = Gene::conservatory_bloom();
    assert_eq!(Allele::Dominant.symbol(&vine), 'B');
    assert_eq!(Allele::Recessive.symbol(&vine), 'b');
    let expr = vine.express(Allele::Dominant, Allele::Recessive);
    assert_eq!(expr, TraitExpression::Intermediate);
    assert_eq!(vine.label_for(expr), "violet-pink");
    let a = Genotype::monohybrid(Allele::Recessive, Allele::Dominant);
    let b = Genotype::from_symbols("bB").unwrap();
    assert_eq!(a, b);
    assert_eq!(a.loci_count(), 1);
    assert_eq!(a.gametes().len(), 2);
    assert_eq!(a.format_symbols(&[vine]), "Bb");
    assert_eq!(a.format_symbols(&[]), "Aa");
    assert_eq!(a.phenotype(&[vine]).unwrap().label(&[vine]), "violet-pink");

    let sq = cross(&a, &b).unwrap();
    assert_eq!(sq.cell_count(), 4);
    let g_ratios = expected_genotype_ratios(&a, &b).unwrap();
    assert_eq!(g_ratios.len(), 3);
    assert_eq!(g_ratios[1].1.reduced(), Rational::new(1, 2).unwrap());

    assert_eq!(
        Rational::new(1, 0),
        Err(LifeError::InvalidParameter("rational denominator"))
    );
    assert_eq!(Rational::new(6, 8).unwrap(), Rational::raw(3, 4));
    assert!(Genotype::new(vec![]).is_err());
    assert!(Genotype::from_symbols("A").is_err());
    assert!(Genotype::from_symbols("A1").is_err());
    assert!(a.phenotype(&[]).is_err());

    let di = Genotype::from_symbols("AaBb").unwrap();
    assert!(cross(&a, &di).is_err());
    assert!(expected_ratios(&a, &a, &[vine, vine]).is_err());
    assert!(offspring(&a, &di, 1, 5).is_err());

    let ph = Phenotype {
        traits: vec![TraitExpression::Dominant, TraitExpression::Recessive],
    };
    let genes = [Gene::mendel_seed_shape(), Gene::mendel_seed_colour()];
    assert_eq!(ph.label(&genes), "round · green");
}

/// Mendel's 1866 pea counts (5474 round vs 1850 wrinkled, and yellow vs green)
/// fit the 3:1 Mendelian ratio with chi-squared values near 0.263 and 0.015.
#[test]
fn mendels_peas_fit_three_to_one() {
    let chi2 = chi_squared(&[MENDEL_ROUND_PEAS, MENDEL_WRINKLED_PEAS], &[3.0, 1.0]).unwrap();
    assert!((chi2 - 0.263).abs() <= 0.01, "got chi2 = {chi2}");

    let chi2_rat = chi_squared_ratios(
        &[MENDEL_ROUND_PEAS, MENDEL_WRINKLED_PEAS],
        &[Rational::raw(3, 4), Rational::raw(1, 4)],
    )
    .unwrap();
    assert!((chi2_rat - chi2).abs() < 1e-12);

    let colour_chi2 = chi_squared(&[MENDEL_YELLOW_PEAS, MENDEL_GREEN_PEAS], &[3.0, 1.0]).unwrap();
    assert!((colour_chi2 - 0.015).abs() <= 0.005);
}

/// `chi_squared` and `chi_squared_ratios` reject empty samples, mismatched
/// lengths, and non-positive expected weights, and `LifeError` formats clear
/// diagnostic messages.
#[test]
fn chi_squared_and_error_display_edges() {
    assert_eq!(chi_squared(&[], &[]), Err(LifeError::EmptySample));
    assert_eq!(chi_squared(&[10], &[1.0, 1.0]), Err(LifeError::EmptySample));
    assert_eq!(
        chi_squared(&[0, 0], &[3.0, 1.0]),
        Err(LifeError::EmptySample)
    );
    assert_eq!(
        chi_squared(&[5, 5], &[0.0, 1.0]),
        Err(LifeError::InvalidParameter("expected_weights"))
    );
    assert_eq!(
        chi_squared(&[5, 5], &[f64::INFINITY, 1.0]),
        Err(LifeError::InvalidParameter("expected_weights"))
    );
    assert_eq!(chi_squared_ratios(&[], &[]), Err(LifeError::EmptySample));
    assert_eq!(
        chi_squared_ratios(&[5, 5], &[Rational::raw(0, 4), Rational::raw(4, 4)]),
        Err(LifeError::InvalidParameter("expected_ratios"))
    );

    assert_eq!(
        format!("{}", LifeError::InvalidParameter("alpha")),
        "invalid parameter: alpha"
    );
    assert!(format!("{}", LifeError::InvalidTimeStep).contains("dt"));
    assert!(format!("{}", LifeError::EmptySample).contains("non-empty"));
}

/// A bare planet of albedo 0.50 at S = 917 W/m^2 and L = 1.0 settles at
/// 299.9 K (+/- 0.1 K) by the Stefan-Boltzmann radiation balance.
#[test]
fn bare_planet_temperature() {
    let t_k = bare_planet_temperature_k(CLASSIC_SOLAR_FLUX, 1.0, CLASSIC_GROUND_ALBEDO);
    assert!(
        (t_k - 299.9).abs() <= 0.1,
        "expected bare temperature 299.9 +/- 0.1 K, got {t_k:.4} K"
    );

    let bare_world = Daisyworld::new(DaisyworldParams::classic(), 1.0, vec![]).unwrap();
    assert!((bare_world.bare_temperature_k() - t_k).abs() < 1e-12);
    assert!((bare_world.planet_temperature_k() - t_k).abs() < 1e-12);
    assert!((bare_world.bare_temperature_c() - (t_k - ZERO_CELSIUS)).abs() < 1e-12);
    assert!((bare_world.planet_temperature_c() - (t_k - ZERO_CELSIUS)).abs() < 1e-12);
    assert!((bare_world.planetary_albedo() - CLASSIC_GROUND_ALBEDO).abs() < 1e-12);

    assert_eq!(bare_planet_temperature_k(CLASSIC_SOLAR_FLUX, 0.0, 0.5), 0.0);
    assert_eq!(bare_planet_temperature_k(CLASSIC_SOLAR_FLUX, 1.0, 1.0), 0.0);
    assert_eq!(bare_planet_temperature_k(f64::NAN, 1.0, 0.5), 0.0);
}

/// Parabolic daisy growth rate peaks at 1.0 (+/- 1e-12) at 22.5 C and vanishes
/// at and outside the 5.0 C and 40.0 C tolerance boundaries.
#[test]
fn growth_peaks_at_optimum() {
    let peak = growth_rate(
        CLASSIC_OPTIMUM_TEMP_C,
        CLASSIC_OPTIMUM_TEMP_C,
        CLASSIC_TOLERANCE_HALF_WIDTH_C,
    );
    assert!((peak - 1.0).abs() <= 1e-12, "got peak = {peak}");

    let cold_edge = growth_rate(5.0, CLASSIC_OPTIMUM_TEMP_C, CLASSIC_TOLERANCE_HALF_WIDTH_C);
    let hot_edge = growth_rate(40.0, CLASSIC_OPTIMUM_TEMP_C, CLASSIC_TOLERANCE_HALF_WIDTH_C);
    assert_eq!(cold_edge, 0.0);
    assert_eq!(hot_edge, 0.0);
    assert_eq!(growth_rate(-5.0, 22.5, 17.5), 0.0);
    assert_eq!(growth_rate(55.0, 22.5, 17.5), 0.0);
    assert_eq!(growth_rate(f64::NAN, 22.5, 17.5), 0.0);
    assert_eq!(growth_rate(22.5, 22.5, 0.0), 0.0);

    let sym_lo = growth_rate(15.0, 22.5, 17.5);
    let sym_hi = growth_rate(30.0, 22.5, 17.5);
    assert!((sym_lo - sym_hi).abs() <= 1e-12);
    assert!(sym_lo > 0.7 && sym_lo < 1.0);
}

/// As solar luminosity sweeps upward, black daisies emerge first to warm a dim
/// star, white daisies replace them to cool a bright star, and planetary
/// temperature stays within 5 K across the active black-and-white coexistence
/// plateau while compressing the full viable-band swing dramatically versus a
/// bare planet.
#[test]
fn daisies_hold_temperature_steady() {
    let base = Daisyworld::classic();
    let sweep = base.sweep_luminosity_detailed(0.5..=2.0, 151);
    assert_eq!(sweep.len(), 151);

    let pairs = base.sweep_luminosity(0.5..=2.0, 151);
    assert_eq!(pairs.len(), 151);
    assert!((pairs[50].0 - sweep[50].luminosity).abs() < 1e-12);
    assert!((pairs[50].1 - sweep[50].planet_temp_c).abs() < 1e-12);

    // Active coexistence plateau where both black and white daisies hold >= 10%
    // surface cover (L ~ 0.80..1.20): bare temperature climbs > 28 K while
    // Daisyworld holds planetary temperature within 5 K (~4.5 K spread).
    let coex: alloc::vec::Vec<_> = sweep
        .iter()
        .filter(|pt| pt.black_coverage > 0.10 && pt.white_coverage > 0.10)
        .collect();
    assert!(
        coex.len() >= 35,
        "expected wide black+white coexistence band, got {} points",
        coex.len()
    );
    let coex_min = coex
        .iter()
        .map(|p| p.planet_temp_c)
        .fold(f64::INFINITY, f64::min);
    let coex_max = coex
        .iter()
        .map(|p| p.planet_temp_c)
        .fold(f64::NEG_INFINITY, f64::max);
    let coex_spread = coex_max - coex_min;
    assert!(
        coex_spread <= 5.0,
        "coexistence temperature spread {coex_spread:.2} K exceeded 5 K"
    );

    // Full viable band (total coverage > 0.05): verify black dominates early,
    // white dominates late, and total spread is far narrower than bare-planet climb.
    let viable: alloc::vec::Vec<_> = sweep.iter().filter(|pt| pt.total_coverage > 0.05).collect();
    assert!(viable.len() >= 70);
    let first_viable = viable.first().unwrap();
    let last_viable = viable.last().unwrap();
    assert!(first_viable.black_coverage > first_viable.white_coverage);
    assert!(last_viable.white_coverage > last_viable.black_coverage);

    let bare_span = last_viable.bare_temp_c - first_viable.bare_temp_c;
    let life_min = viable
        .iter()
        .map(|p| p.planet_temp_c)
        .fold(f64::INFINITY, f64::min);
    let life_max = viable
        .iter()
        .map(|p| p.planet_temp_c)
        .fold(f64::NEG_INFINITY, f64::max);
    let life_span = life_max - life_min;
    assert!(
        bare_span > 55.0 && life_span < bare_span * 0.25,
        "expected life span ({life_span:.2} K) << bare span ({bare_span:.2} K)"
    );
}

/// Outside the viable luminosity band (both too cold and too hot where growth
/// beta <= death rate gamma everywhere), daisy coverage decays below 1e-9.
#[test]
fn no_daisies_outside_tolerance() {
    let expected = 0.0_f64;
    for lum in [0.45, 1.75] {
        let mut world = Daisyworld::classic();
        world.set_luminosity(lum).unwrap();
        world.relax_to_equilibrium(0.01, 120.0).unwrap();
        let (black, white) = world.coverage();
        assert!(
            (black - expected).abs() <= 1e-9
                && (white - expected).abs() <= 1e-9
                && (world.total_coverage() - expected).abs() <= 1e-9,
            "expected extinction (0 +/- 1e-9) at L = {lum}, got black={black:e}, white={white:e}"
        );
        assert!(
            (world.planet_temperature_c() - world.bare_temperature_c()).abs() <= 1e-6,
            "lifeless planet at L = {lum} should match bare temperature"
        );
    }
}

/// `Daisyworld` supports multi-colour albedos, symmetric nearest-neighbour
/// mutation, `Simulation` inputs, `Snapshot` restore, local temperature queries,
/// and strict parameter validation.
#[test]
fn daisyworld_multicolour_mutation_simulation_snapshot_and_validation() {
    let mut multi = Daisyworld::with_albedos(&[0.2, 0.35, 0.5, 0.65, 0.8], 0.02).unwrap();
    assert_eq!(multi.species().len(), 5);
    assert!((multi.total_coverage() - 0.10).abs() < 1e-12);
    assert!((multi.bare_ground() - 0.90).abs() < 1e-12);

    let mut params = DaisyworldParams::classic();
    params.mutation_rate = 0.01;
    multi.apply(DaisyworldInput::SetParams(params));
    multi.apply(DaisyworldInput::SetLuminosity(1.1));
    multi.apply(DaisyworldInput::SeedSpecies {
        index: 2,
        coverage: 0.05,
    });
    assert!((multi.species()[2].coverage - 0.05).abs() < 1e-12);

    let snap = multi.snapshot();
    multi.step(Seconds(25.0));
    assert!(multi.time() > 24.0);
    assert_eq!(multi.state().steps, 1);
    assert!(multi.local_temperature_k(0).unwrap() > multi.local_temperature_k(4).unwrap());
    assert!(multi.local_temperature_c(0).unwrap() > multi.local_temperature_c(4).unwrap());
    assert!(multi.local_temperature_k(99).is_none());

    multi.restore(&snap);
    assert_eq!(multi, snap);

    multi.apply(DaisyworldInput::SetCoverages(vec![0.3, 0.3, 0.3, 0.3, 0.3]));
    assert!((multi.total_coverage() - 1.0).abs() <= 1e-12);

    // High-species-count (> 8) heap fallback path in RK4 integrator.
    let ten_albedos = [0.2, 0.25, 0.3, 0.35, 0.4, 0.5, 0.6, 0.65, 0.7, 0.75];
    let mut wide = Daisyworld::with_albedos(&ten_albedos, 0.01).unwrap();
    wide.try_step(Seconds(5.0)).unwrap();
    assert!(wide.total_coverage() > 0.0 && wide.total_coverage() <= 1.0);

    // Validation & edge errors
    assert!(Daisyworld::new(DaisyworldParams::classic(), -0.1, vec![]).is_err());
    assert!(Daisyworld::new(
        DaisyworldParams::classic(),
        1.0,
        vec![DaisySpecies::new(1.5, 0.1)]
    )
    .is_err());
    assert!(Daisyworld::new(
        DaisyworldParams::classic(),
        1.0,
        vec![DaisySpecies::new(0.5, -0.1)]
    )
    .is_err());
    assert!(Daisyworld::new(
        DaisyworldParams::classic(),
        1.0,
        vec![DaisySpecies::new(0.25, 0.7), DaisySpecies::new(0.75, 0.5)]
    )
    .is_err());
    assert!(wide.try_step(Seconds(-1.0)).is_err());
    assert!(wide.relax_to_equilibrium(-0.01, 10.0).is_err());
    assert!(wide.relax_to_equilibrium(0.01, -1.0).is_err());
    assert!(wide.set_luminosity(f64::NAN).is_err());
    assert!(wide.sweep_luminosity_detailed(0.5..=1.5, 0).is_empty());

    let mut bad = DaisyworldParams::classic();
    bad.solar_flux = 0.0;
    assert!(bad.validate().is_err());
    bad = DaisyworldParams::classic();
    bad.ground_albedo = 1.2;
    assert!(bad.validate().is_err());
    bad = DaisyworldParams::classic();
    bad.optimum_temp_c = -300.0;
    assert!(bad.validate().is_err());
    bad = DaisyworldParams::classic();
    bad.tolerance_half_width_c = 0.0;
    assert!(bad.validate().is_err());
    bad = DaisyworldParams::classic();
    bad.death_rate = 0.0;
    assert!(bad.validate().is_err());
    bad = DaisyworldParams::classic();
    bad.insulation = -1.0;
    assert!(bad.validate().is_err());
    bad = DaisyworldParams::classic();
    bad.fertile_fraction = 0.0;
    assert!(bad.validate().is_err());
    bad = DaisyworldParams::classic();
    bad.mutation_rate = -0.5;
    assert!(bad.validate().is_err());
}
