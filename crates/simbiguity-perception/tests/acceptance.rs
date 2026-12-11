//! Acceptance and textbook verification tests for `simbiguity-perception`.

use simbiguity_core::{Seconds, Simulation};
use simbiguity_perception::{
    beta, correct_extreme_rate, cortical_distance_mm, cortical_to_visual, criterion, d_prime,
    d_prime_2afc, donders_subtraction as compute_donders_subtraction, fechner_sensation,
    find_equivalent_lesions, hick_hyman_rt, hick_rt, inverse_normal_cdf, jnd, lesions_from_scotoma,
    magnification_mm_per_deg, normal_cdf, normal_pdf, rates_from_d_prime, roc_auc, roc_curve,
    scotoma_iou, scotoma_mask, stevens_magnitude, stevens_ratio, two_afc_proportion_correct,
    visual_to_cortical, weber_fraction, BlindSpot, CorticalLesion, CorticalPoint, DetectionSim,
    ExGaussian, Eye, Hemisphere, Modality, Observer, PsychometricFunction, ReactionSim,
    RetinotopyParams, Staircase, StaircaseRule, StaircaseStepMode, VisualPoint,
};

/// Verifies inverse_normal_cdf matches tabulated quantiles within 1e-9 and round-trips with normal_cdf.
#[test]
fn inverse_normal_accuracy() {
    // High-precision tabulated standard normal quantiles Φ⁻¹(p) across central and tail regions.
    let table: [(f64, f64); 15] = [
        (1e-6, -4.753_424_308_822_899),
        (1e-4, -3.719_016_485_455_68),
        (1e-3, -3.090_232_306_167_813),
        (0.01, -2.326_347_874_040_840_8),
        (0.025, -1.959_963_984_540_054),
        (0.05, -1.644_853_626_951_472_2),
        (0.10, -1.281_551_565_544_600_4),
        (0.25, -0.674_489_750_196_081_7),
        (0.50, 0.0),
        (0.75, 0.674_489_750_196_081_7),
        (0.90, 1.281_551_565_544_600_4),
        (0.95, 1.644_853_626_951_472_2),
        (0.975, 1.959_963_984_540_054),
        (0.99, 2.326_347_874_040_840_8),
        (0.999, 3.090_232_306_167_813),
    ];
    let mut max_err = 0.0_f64;
    for (p, expected) in table {
        let got = inverse_normal_cdf(p).expect("valid open probability");
        let err = (got - expected).abs();
        if err > max_err {
            max_err = err;
        }
        assert!(
            err <= 1e-9,
            "inverse_normal_cdf({p}) = {got}, expected {expected}, err = {err}"
        );
        // Round-trip through normal_cdf
        let round = normal_cdf(got);
        assert!(
            (round - p).abs() <= 1e-12,
            "normal_cdf(inverse_normal_cdf({p})) = {round}"
        );
    }
    assert!(max_err <= 1e-9, "max error {max_err} exceeded 1e-9");
    // Exact antisymmetry: Φ⁻¹(1 - p) == -Φ⁻¹(p)
    let lo = inverse_normal_cdf(0.025).unwrap();
    let hi = inverse_normal_cdf(0.975).unwrap();
    assert!((lo + hi).abs() <= 1e-14);
}

/// Verifies equal-variance d' equals 2.000 ± 0.002 at (H=0.8413, FA=0.1587) and round-trips with rates_from_d_prime.
#[test]
fn d_prime_from_rates() {
    let dp = d_prime(0.8413, 0.1587).expect("valid rates");
    assert!(
        (dp - 2.0).abs() <= 0.002,
        "expected d' = 2.000 ± 0.002, got {dp}"
    );
    // Round-trip via rates_from_d_prime
    let (h, fa) = rates_from_d_prime(2.0, 0.7).unwrap();
    assert!((d_prime(h, fa).unwrap() - 2.0).abs() <= 1e-12);
    assert!((criterion(h, fa).unwrap() - 0.7).abs() <= 1e-12);
    // Cautious vs bold observers share one d' and ROC curve
    let (h_bold, fa_bold) = rates_from_d_prime(2.0, -0.7).unwrap();
    assert!(h_bold > h && fa_bold > fa);
    assert!((d_prime(h_bold, fa_bold).unwrap() - 2.0).abs() <= 1e-12);
    assert!(beta(h, fa).unwrap() > 1.0);
    assert!(beta(h_bold, fa_bold).unwrap() < 1.0);
}

/// Verifies symmetric hit and false-alarm rates yield an unbiased zero criterion and unit likelihood ratio.
#[test]
fn unbiased_criterion_is_zero() {
    let c = criterion(0.8413, 0.1587).expect("valid rates");
    assert!((c - 0.0).abs() <= 1e-6, "expected c = 0 ± 1e-6, got {c}");
    assert!((beta(0.8413, 0.1587).unwrap() - 1.0).abs() <= 1e-6);
}

/// Verifies Green's area theorem (ROC AUC == 2AFC proportion correct), ROC monotonicity, and Hautus extreme-rate correction.
#[test]
fn sdt_roc_and_two_afc_identities() {
    let dp = 2.0;
    let auc = roc_auc(dp).unwrap();
    let pc = two_afc_proportion_correct(dp).unwrap();
    assert!((auc - pc).abs() <= 1e-15);
    assert!((d_prime_2afc(pc).unwrap() - dp).abs() <= 1e-12);
    assert!((roc_auc(0.0).unwrap() - 0.5).abs() <= 1e-15);

    let curve = roc_curve(dp, 81).unwrap();
    assert_eq!(curve.len(), 81);
    assert_eq!(curve[0], (0.0, 0.0));
    assert_eq!(curve[80], (1.0, 1.0));
    // Monotone non-decreasing in both FA and Hit rate, trapezoidal integral ≈ AUC
    let mut trap = 0.0;
    for w in curve.windows(2) {
        assert!(w[1].0 >= w[0].0 && w[1].1 >= w[0].1);
        trap += 0.5 * (w[0].1 + w[1].1) * (w[1].0 - w[0].0);
    }
    assert!((trap - auc).abs() <= 0.005);

    assert!(correct_extreme_rate(0, 100).unwrap() > 0.0);
    assert!(correct_extreme_rate(100, 100).unwrap() < 1.0);
    assert!(normal_pdf(0.0) > 0.398 && normal_pdf(0.0) < 0.399);
}

/// Verifies Weber JND equals 2 g at 100 g (k = 0.02), Fechner logarithmic scaling, and Stevens power-law exponents across all modalities.
#[test]
fn weber_jnd() {
    let delta = jnd(100.0, 0.02).expect("valid Weber inputs");
    assert!(
        (delta - 2.0).abs() <= 1e-12,
        "expected JND = 2.0 g ± 1e-12, got {delta}"
    );
    assert!((weber_fraction(delta, 100.0).unwrap() - 0.02).abs() <= 1e-15);
    assert!((fechner_sensation(10.0, 10.0, 1.0).unwrap()).abs() <= 1e-15);
    assert!(fechner_sensation(100.0, 10.0, 1.0).unwrap() > 2.3);
    // Stevens compressive brightness vs expansive electric shock
    let bright = stevens_ratio(1.0, 2.0, Modality::Brightness.stevens_exponent()).unwrap();
    let shock = stevens_ratio(1.0, 2.0, Modality::ElectricShock.stevens_exponent()).unwrap();
    assert!(bright < 1.3 && shock > 10.0);
    assert!((stevens_magnitude(2.0, 3.0, 5.0).unwrap() - 40.0).abs() <= 1e-12);
    // Every modality has positive Weber fraction, Stevens exponent and non-empty label
    let all = [
        Modality::Brightness,
        Modality::Loudness,
        Modality::LineLength,
        Modality::Heaviness,
        Modality::Warmth,
        Modality::Cold,
        Modality::TasteSalt,
        Modality::Smell,
        Modality::ElectricShock,
    ];
    for m in all {
        assert!(m.weber_fraction() > 0.0);
        assert!(m.stevens_exponent() > 0.0);
        assert!(!m.label().is_empty());
    }
}

/// Verifies Hick's law gives 0.5 s at n = 3 (a = 0.2 s, b = 0.15 s/bit) and matches Hick-Hyman entropy scaling.
#[test]
fn hick_three_choices() {
    let rt = hick_rt(0.2, 0.15, 3).expect("valid Hick inputs");
    assert!(
        (rt - 0.5).abs() <= 1e-12,
        "expected Hick RT = 0.5 s ± 1e-12, got {rt}"
    );
    // Hick-Hyman for 4 equiprobable choices matches 2 bits: 0.2 + 0.15 * 2 = 0.5 s
    let hh = hick_hyman_rt(0.2, 0.15, &[0.25, 0.25, 0.25, 0.25]).unwrap();
    assert!((hh - 0.5).abs() <= 1e-12);
    // Skewed probabilities have lower entropy -> faster RT
    let hh_skew = hick_hyman_rt(0.2, 0.15, &[0.7, 0.1, 0.1, 0.1]).unwrap();
    assert!(hh_skew < hh);
}

/// Verifies Donders subtraction recovers the 80 ± 5 ms decision stage over 200 seeded ex-Gaussian trials and checks PDF normalization.
#[test]
fn donders_subtraction() {
    // Simple model mean = 0.175 + 0.025 = 0.200 s; Choice model mean = 0.240 + 0.040 = 0.280 s.
    let simple_dist = ExGaussian::try_new(0.175, 0.014, 0.025).unwrap();
    let choice_dist = ExGaussian::try_new(0.240, 0.018, 0.040).unwrap();
    assert!((simple_dist.mean() - 0.200).abs() <= 1e-12);
    assert!((choice_dist.mean() - 0.280).abs() <= 1e-12);
    assert!(choice_dist.skewness() > 0.0);
    assert!(choice_dist.variance() > 0.0);

    let mut s_sim = ReactionSim::new(simple_dist, 7);
    let mut c_sim = ReactionSim::new(choice_dist, 10_014);
    for _ in 0..200 {
        s_sim.step(Seconds(1.0));
        c_sim.step(Seconds(1.0));
    }
    let est =
        compute_donders_subtraction(&s_sim.state().samples_s, &c_sim.state().samples_s).unwrap();
    let delta_ms = est.decision_time_s * 1000.0;
    assert!(
        (delta_ms - 80.0).abs() <= 5.0,
        "expected Donders decision time = 80 ± 5 ms, got {delta_ms:.2} ms"
    );
    assert!(est.std_error_s > 0.0 && est.std_error_s < 0.01);

    // Ex-Gaussian PDF integrates numerically to ~1.0 and stays finite in far tails
    let dt = 0.002;
    let mut area = 0.0;
    for i in 0..600 {
        let t = -0.05 + i as f64 * dt;
        let p = choice_dist.pdf(t);
        assert!(p.is_finite() && p >= 0.0);
        area += p * dt;
    }
    assert!(
        (area - 1.0).abs() <= 0.01,
        "ExGaussian PDF integral = {area}"
    );
    assert!(choice_dist.pdf(-10.0).is_finite());
    assert!(choice_dist.pdf(10.0).is_finite());
}

/// Verifies a 2-down 1-up Levitt staircase converges to 70.7% ± 2% over 2000 seeded trials and checks Weibull psychometric inversion.
#[test]
fn two_down_one_up_converges() {
    let rule = StaircaseRule::two_down_one_up();
    assert!((rule.target_proportion() - 0.5_f64.sqrt()).abs() <= 1e-12);
    assert!((StaircaseRule::one_down_one_up().target_proportion() - 0.5).abs() <= 1e-12);
    assert!(
        (StaircaseRule::three_down_one_up().target_proportion() - 0.5_f64.cbrt()).abs() <= 1e-12
    );
    // General D-down U-up bisection path
    let r22 = StaircaseRule::try_new(2, 2).unwrap();
    assert!((r22.target_proportion() - 0.5).abs() <= 1e-9);

    let observer = PsychometricFunction::try_cumulative_normal(0.08, 0.04, 0.5, 0.0).unwrap();
    let mut sc = Staircase::try_new(rule, 0.34, StaircaseStepMode::Linear(0.01), 0.01, 0.45, 42)
        .unwrap()
        .with_model_observer(observer);

    for _ in 0..2000 {
        sc.step(Seconds(1.0));
    }
    let est = sc
        .state()
        .estimated_threshold()
        .expect("reversals recorded");
    let p_at_est = observer.eval(est);
    assert!(
        (p_at_est - 0.707).abs() <= 0.02,
        "expected 2-down 1-up convergence to 0.707 ± 0.02, got {p_at_est:.4}"
    );
    assert!((p_at_est - core::f64::consts::FRAC_1_SQRT_2).abs() <= 0.02);

    // Weibull psychometric function eval & inverse round-trip
    let weib = PsychometricFunction::try_weibull(0.12, 2.5, 0.5, 0.02).unwrap();
    assert!((weib.eval(0.0) - 0.5).abs() <= 1e-12);
    let x75 = weib.inverse(0.75).unwrap();
    assert!((weib.eval(x75) - 0.75).abs() <= 1e-12);
}

/// Verifies Horton & Hoyt cortical distance reaches 46.06 ± 0.05 mm at 10 deg and checks contralateral vertically inverted V1 round-trips.
#[test]
fn cortical_distance_central_ten_degrees() {
    let dist = cortical_distance_mm(10.0).expect("valid eccentricity");
    assert!(
        (dist - 46.06).abs() <= 0.05,
        "expected u(10°) = 46.06 ± 0.05 mm, got {dist:.4} mm"
    );
    // Magnification M(0°) = 17.3 / 0.75 ≈ 23.07 mm/deg; M(10°) = 17.3 / 10.75 ≈ 1.61 mm/deg
    let m0 = magnification_mm_per_deg(0.0).unwrap();
    let m10 = magnification_mm_per_deg(10.0).unwrap();
    assert!((m0 - 17.3 / 0.75).abs() <= 1e-12);
    assert!((m10 - 17.3 / 10.75).abs() <= 1e-12);
    assert!(m0 > 10.0 * m10);

    // Contralateral + vertical inversion + exact inverse round-trip
    let vp = VisualPoint::new(5.0, 3.0); // right upper field
    let (hemi, cp) = visual_to_cortical(vp).unwrap();
    assert_eq!(hemi, Hemisphere::Left);
    assert!(
        cp.v_mm < 0.0,
        "upper visual field maps to ventral bank v < 0"
    );
    let back = cortical_to_visual(hemi, cp).unwrap();
    assert!((back.x_deg - vp.x_deg).abs() <= 1e-10);
    assert!((back.y_deg - vp.y_deg).abs() <= 1e-10);

    // Left lower field -> Right V1 dorsal bank (v > 0)
    let vp_l = VisualPoint::from_polar(8.0, -0.75 * core::f64::consts::FRAC_PI_2);
    let (hemi_l, cp_l) = visual_to_cortical(VisualPoint::new(-4.0, -2.0)).unwrap();
    assert_eq!(hemi_l, Hemisphere::Right);
    assert!(cp_l.v_mm > 0.0);
    assert!((vp_l.eccentricity_deg() - 8.0).abs() <= 1e-12);
}

/// Verifies forward lesion-to-scotoma mapping, inverse scotoma recovery, equivalent border-straddling lesions, and monocular blind spots.
#[test]
fn retinotopy_lesions_blind_spot_and_equivalent_solutions() {
    let params = RetinotopyParams::horton_hoyt();
    let mut grid = Vec::new();
    for iy in -16..=16 {
        for ix in -16..=16 {
            let x = ix as f64;
            let y = iy as f64;
            if x * x + y * y <= 256.0 {
                grid.push(VisualPoint::new(x, y));
            }
        }
    }

    // Left occipital pole lesion -> right-side scotoma near fixation
    let pole_lesion =
        CorticalLesion::try_new(Hemisphere::Left, CorticalPoint::new(18.0, -3.0), 10.0).unwrap();
    let boundary = pole_lesion.scotoma_boundary(params, 32);
    assert!(!boundary.is_empty());
    let mask = scotoma_mask(&[pole_lesion], &grid, None, params);
    let blinded: Vec<VisualPoint> = grid
        .iter()
        .zip(mask.iter())
        .filter(|(_, &b)| b)
        .map(|(&p, _)| p)
        .collect();
    assert!(!blinded.is_empty());
    assert!(blinded.iter().all(|p| p.x_deg >= 0.0));

    // Inverse recovery recovers a Left V1 lesion
    let recovered = lesions_from_scotoma(&blinded, params).unwrap();
    assert_eq!(recovered.len(), 1);
    assert_eq!(recovered[0].hemisphere, Hemisphere::Left);

    // Border-straddling lesions: two distinct cortical wounds with high scotoma IoU
    let la =
        CorticalLesion::try_new(Hemisphere::Left, CorticalPoint::new(36.0, -27.5), 6.0).unwrap();
    let lb =
        CorticalLesion::try_new(Hemisphere::Left, CorticalPoint::new(35.8, -29.2), 7.6).unwrap();
    let ma = scotoma_mask(&[la], &grid, None, params);
    let mb = scotoma_mask(&[lb], &grid, None, params);
    assert!(scotoma_iou(&ma, &mb) >= 0.90);

    let eq = find_equivalent_lesions(la, &grid, None, params);
    assert!(
        eq.len() >= 2,
        "expected distinct equivalent lesion candidate"
    );
    assert!(eq[1].match_iou >= 0.90);

    // Monocular physiological blind spot at ~15° temporal, -1.5° inferior
    let bs_right = BlindSpot::standard(Eye::Right);
    assert!(bs_right.contains(VisualPoint::new(15.0, -1.5)));
    assert!(!bs_right.contains(VisualPoint::new(-15.0, -1.5)));
    let bs_left = BlindSpot::standard(Eye::Left);
    assert!(bs_left.contains(VisualPoint::new(-15.0, -1.5)));
}

/// Verifies deterministic bit-identical reruns from the same seed across Staircase, ReactionSim, and DetectionSim.
#[test]
fn same_seed_same_trials() {
    let obs = PsychometricFunction::try_cumulative_normal(0.08, 0.04, 0.5, 0.0).unwrap();
    let mut sc1 = Staircase::try_new(
        StaircaseRule::two_down_one_up(),
        0.34,
        StaircaseStepMode::Linear(0.02),
        0.01,
        0.45,
        12345,
    )
    .unwrap()
    .with_model_observer(obs);
    let mut sc2 = sc1.clone();
    for _ in 0..80 {
        sc1.step(Seconds(1.0));
        sc2.step(Seconds(1.0));
    }
    assert_eq!(sc1.state(), sc2.state());

    let dist = ExGaussian::try_new(0.24, 0.018, 0.04).unwrap();
    let mut r1 = ReactionSim::new(dist, 999);
    let mut r2 = ReactionSim::new(dist, 999);
    for _ in 0..100 {
        r1.step(Seconds(1.0));
        r2.step(Seconds(1.0));
    }
    assert_eq!(r1.state().samples_s, r2.state().samples_s);

    let det_obs = Observer::try_new(2.0, 0.3).unwrap();
    let mut d1 = DetectionSim::try_new(det_obs, 0.5, 777).unwrap();
    let mut d2 = DetectionSim::try_new(det_obs, 0.5, 777).unwrap();
    for _ in 0..100 {
        d1.step(Seconds(1.0));
        d2.step(Seconds(1.0));
    }
    assert_eq!(d1.state(), d2.state());
}
