//! Simulation/Snapshot replay, geometric staircase, and error-branch coverage tests.

use simbiguity_core::{Rng, Seconds, Simulation, Snapshot};
use simbiguity_perception::{
    correct_extreme_rate, cortical_to_visual, d_prime, d_prime_2afc, donders_subtraction,
    fechner_sensation, hick_hyman_rt, hick_rt, inverse_normal_cdf, jnd, lesions_from_scotoma,
    magnification_mm_per_deg, normal_cdf, normal_pdf, rates_from_d_prime, roc_curve, scotoma_iou,
    stevens_magnitude, visual_to_cortical, CorticalLesion, CorticalPoint, DetectionInput,
    DetectionSim, ExGaussian, Hemisphere, Observer, PerceptionError, PsychometricFunction,
    ReactionInput, ReactionSim, RetinotopyParams, Staircase, StaircaseInput, StaircaseRule,
    StaircaseStepMode, VisualPoint,
};

/// `Snapshot::snapshot` and `Snapshot::restore` reproduce identical future
/// trajectories and input transitions across `Staircase`, `DetectionSim`, and
/// `ReactionSim`.
#[test]
fn snapshot_restore_reproduces_identical_future_across_all_sims() {
    // 1. Staircase snapshot & restore + apply inputs + geometric step mode
    let obs = PsychometricFunction::try_cumulative_normal(0.10, 0.03, 0.5, 0.0).unwrap();
    let mut sc = Staircase::try_new(
        StaircaseRule::two_down_one_up(),
        0.30,
        StaircaseStepMode::Geometric(1.25),
        0.005,
        0.50,
        55,
    )
    .unwrap()
    .with_model_observer(obs);
    for _ in 0..20 {
        sc.step(Seconds(1.0));
    }
    let snap = sc.snapshot();
    for _ in 0..25 {
        sc.step(Seconds(1.0));
    }
    let after_a = sc.state().clone();
    sc.restore(&snap);
    for _ in 0..25 {
        sc.step(Seconds(1.0));
    }
    assert_eq!(sc.state(), &after_a);

    // Apply external response, change step mode, detach observer
    sc.apply(StaircaseInput::SetStepMode(StaircaseStepMode::Linear(0.01)));
    sc.apply(StaircaseInput::SetModelObserver(None));
    let before_n = sc.state().trials_completed;
    sc.step(Seconds(1.0)); // no pending response and no observer -> no-op
    assert_eq!(sc.state().trials_completed, before_n);
    sc.apply(StaircaseInput::Respond(false));
    sc.step(Seconds(1.0));
    assert_eq!(sc.state().trials_completed, before_n + 1);
    assert_eq!(sc.state().last_response, Some(false));

    // 2. DetectionSim snapshot & restore + apply inputs
    let mut det = DetectionSim::try_new(Observer::try_new(1.5, 0.0).unwrap(), 0.5, 101).unwrap();
    assert!(det.state().estimated_sdt().is_none());
    det.apply(DetectionInput::ForceNextSignal(Some(true)));
    det.step(Seconds(1.0));
    det.apply(DetectionInput::ForceNextSignal(Some(false)));
    det.step(Seconds(1.0));
    assert!(det.state().estimated_sdt().is_some());
    det.apply(DetectionInput::SetObserver(
        Observer::try_new(2.2, 0.5).unwrap(),
    ));
    let det_snap = det.snapshot();
    for _ in 0..30 {
        det.step(Seconds(1.0));
    }
    let det_after = det.state().clone();
    det.restore(&det_snap);
    for _ in 0..30 {
        det.step(Seconds(1.0));
    }
    assert_eq!(det.state(), &det_after);

    // 3. ReactionSim snapshot & restore + apply inputs
    let mut rsim = ReactionSim::new(ExGaussian::try_new(0.20, 0.02, 0.03).unwrap(), 202);
    assert!(rsim.state().sample_mean_s().is_none());
    for _ in 0..10 {
        rsim.step(Seconds(1.0));
    }
    assert!(rsim.state().sample_mean_s().is_some());
    let r_snap = rsim.snapshot();
    for _ in 0..15 {
        rsim.step(Seconds(1.0));
    }
    let r_after = rsim.state().clone();
    rsim.restore(&r_snap);
    for _ in 0..15 {
        rsim.step(Seconds(1.0));
    }
    assert_eq!(rsim.state(), &r_after);
    rsim.apply(ReactionInput::SetDistribution(
        ExGaussian::try_new(0.25, 0.02, 0.04).unwrap(),
    ));
    rsim.apply(ReactionInput::ClearSamples);
    assert!(rsim.state().samples_s.is_empty());
    assert!(rsim.state().last_rt_s.is_none());
}

/// Every `PerceptionError` variant formats a non-empty message, and invalid
/// parameters, out-of-range V1 coordinates, and special floats fail cleanly.
#[test]
fn error_variants_and_display_formatting() {
    let cases: [PerceptionError; 10] = [
        inverse_normal_cdf(0.0).unwrap_err(),
        jnd(-5.0, 0.02).unwrap_err(),
        hick_rt(-0.1, 0.15, 2).unwrap_err(),
        rates_from_d_prime(f64::NAN, 0.0).unwrap_err(),
        magnification_mm_per_deg(120.0).unwrap_err(),
        cortical_to_visual(Hemisphere::Left, CorticalPoint::new(-5.0, 0.0)).unwrap_err(),
        hick_rt(0.2, 0.15, 0).unwrap_err(),
        StaircaseRule::try_new(0, 1).unwrap_err(),
        Staircase::try_new(
            StaircaseRule::one_down_one_up(),
            0.5,
            StaircaseStepMode::Linear(0.1),
            1.0,
            0.5,
            1,
        )
        .unwrap_err(),
        donders_subtraction(&[], &[0.2]).unwrap_err(),
    ];
    for err in cases {
        let msg = format!("{err}");
        assert!(!msg.is_empty(), "empty Display for {err:?}");
    }

    // Additional edge-case validations
    assert!(d_prime(1.0, 0.2).is_err());
    assert!(d_prime_2afc(0.0).is_err());
    assert!(roc_curve(1.0, 1).is_err());
    assert!(correct_extreme_rate(5, 4).is_err());
    assert!(fechner_sensation(1.0, 0.0, 1.0).is_err());
    assert!(stevens_magnitude(1.0, -1.0, 1.0).is_err());
    assert!(ExGaussian::try_new(0.2, 0.0, 0.05).is_err());
    assert!(hick_hyman_rt(0.2, 0.15, &[]).is_err());
    assert!(hick_hyman_rt(0.2, 0.15, &[0.5, 0.6]).is_err());
    assert!(hick_hyman_rt(0.2, 0.15, &[1.2]).is_err());
    assert!(PsychometricFunction::try_cumulative_normal(0.1, 0.05, 0.6, 0.5).is_err());
    let pf = PsychometricFunction::try_cumulative_normal(0.1, 0.05, 0.5, 0.02).unwrap();
    assert!(pf.inverse(0.4).is_err());
    assert!(pf.inverse(0.99).is_err());
    assert!(StaircaseStepMode::Geometric(1.0).validate().is_err());
    assert!(Staircase::try_new(
        StaircaseRule::one_down_one_up(),
        0.5,
        StaircaseStepMode::Geometric(1.5),
        0.0,
        1.0,
        1,
    )
    .is_err());
    assert!(RetinotopyParams::try_new(0.0, 0.75, 90.0).is_err());
    assert!(CorticalLesion::try_new(Hemisphere::Left, CorticalPoint::new(10.0, 0.0), 0.0).is_err());
    assert!(lesions_from_scotoma(&[], RetinotopyParams::default()).is_err());
    assert!(visual_to_cortical(VisualPoint::new(f64::NAN, 0.0)).is_err());
    // Cortical point beyond V1 vertical-meridian border
    assert!(cortical_to_visual(Hemisphere::Left, CorticalPoint::new(10.0, 30.0)).is_err());
    // Special float handling for normal_cdf / normal_pdf / scotoma_iou
    assert!(normal_cdf(f64::NAN).is_nan());
    assert_eq!(normal_cdf(f64::INFINITY), 1.0);
    assert_eq!(normal_cdf(f64::NEG_INFINITY), 0.0);
    assert!(normal_pdf(f64::NAN).is_nan());
    assert_eq!(normal_pdf(f64::INFINITY), 0.0);
    assert_eq!(scotoma_iou(&[false, false], &[false, false]), 1.0);
    // Single-element Donders sample variance = 0
    let d1 = donders_subtraction(&[0.2], &[0.3]).unwrap();
    assert!((d1.decision_time_s - 0.1).abs() <= 1e-12);
    assert_eq!(d1.std_error_s, 0.0);
}

/// Public helper methods across `Observer`, `Staircase`, `ExGaussian`,
/// `VisualPoint`, `CorticalPoint`, `RetinotopyParams`, and `CorticalLesion`
/// compute consistent rates, reversals, geometry, and scotoma coverage.
#[test]
fn public_helper_methods_are_exercised() {
    // Observer::expected_rates and Observer::sample_trial
    let obs = Observer::try_new(2.0, 0.5).unwrap();
    let (h, fa) = obs.expected_rates();
    assert!(h > fa && h > 0.5 && fa < 0.2);
    let mut rng = Rng::new(7);
    let tr = obs.sample_trial(true, &mut rng);
    assert!(tr.signal_present && tr.evidence.is_finite());

    // Staircase::record_response
    let mut sc = Staircase::try_new(
        StaircaseRule::two_down_one_up(),
        0.30,
        StaircaseStepMode::Linear(0.02),
        0.02,
        0.40,
        1,
    )
    .unwrap();
    let t0 = sc.record_response(true);
    let t1 = sc.record_response(true);
    assert!(!t0.reversal && !t1.reversal);
    assert!((sc.state().current_stimulus - 0.28).abs() <= 1e-12);
    let t2 = sc.record_response(false);
    assert!(t2.reversal);

    // ExGaussian::std_dev
    let eg = ExGaussian::try_new(0.2, 0.03, 0.04).unwrap();
    assert!((eg.std_dev() - 0.05).abs() <= 1e-12);

    // VisualPoint::polar_angle_rad, CorticalPoint::distance_mm, RetinotopyParams helpers
    let vp = VisualPoint::new(3.0, 4.0);
    assert!((vp.polar_angle_rad() - 4.0_f64.atan2(3.0)).abs() <= 1e-12);
    let cp_a = CorticalPoint::new(10.0, 0.0);
    let cp_b = CorticalPoint::new(13.0, 4.0);
    assert!((cp_a.distance_mm(cp_b) - 5.0).abs() <= 1e-12);

    let params = RetinotopyParams::horton_hoyt();
    assert!(params.max_u_mm() > 80.0);
    assert!(params.v1_v_bound_mm(0.0) == 0.0 && params.v1_v_bound_mm(30.0) > 20.0);
    assert!(params.is_inside_v1(CorticalPoint::new(20.0, 0.0)));
    assert!(!params.is_inside_v1(CorticalPoint::new(10.0, 35.0)));

    // CorticalLesion::covers_cortical and CorticalLesion::blinds_visual_point
    let lesion =
        CorticalLesion::try_new(Hemisphere::Left, CorticalPoint::new(18.0, -3.0), 10.0).unwrap();
    assert!(lesion.covers_cortical(Hemisphere::Left, CorticalPoint::new(18.0, -3.0)));
    assert!(!lesion.covers_cortical(Hemisphere::Right, CorticalPoint::new(18.0, -3.0)));
    let center_vp = cortical_to_visual(Hemisphere::Left, CorticalPoint::new(18.0, -3.0)).unwrap();
    assert!(lesion.blinds_visual_point(center_vp, params));
    assert!(!lesion.blinds_visual_point(VisualPoint::new(-5.0, 0.0), params));
}
