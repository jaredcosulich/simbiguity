//! Acceptance and helper tests verifying an equal-mass binary of two Suns on a
//! 1 AU, `e = 0.6` eccentric orbit integrated with the N-body [`System`]
//! against exact two-body reduced-mass mechanics (Goldstein, *Classical
//! Mechanics*, §3.2; Murray & Dermott, *Solar System Dynamics*, §2.2).
//!
//! Setup: two equal masses (`GM_SUN` each) start at apoapsis in the
//! barycentre rest frame (`∓0.8 AU` along `x`, moving along `∓y` at half the
//! relative apoapsis speed `sqrt((2 GM_SUN / a) * (1 - e) / (1 + e))`),
//! integrated for 10 orbits with `Integrator::Yoshida4` at `dt = T / 1000`.

#[path = "common/binary.rs"]
mod binary;

use std::f64::consts::{PI, TAU};
use std::sync::OnceLock;

use binary::{
    build_equal_mass_binary, fit_min_radius, run_twin_suns, sample_binary_radii, signed_angle_diff,
    BinaryPeriapsisTracker, BinaryTrace, RadialSample, DEFAULT_ORBITS, DEFAULT_STEPS_PER_ORBIT,
    ECCENTRICITY, RELATIVE_SEMI_MAJOR_AXIS_M,
};
use simbiguity_orbits::{period, BodyId, Integrator, AU, DAY, GM_SUN};

/// Shared 10-orbit `Yoshida4` trace at 1000 steps per orbit.
fn shared_twin_suns_trace() -> &'static BinaryTrace {
    static TRACE: OnceLock<BinaryTrace> = OnceLock::new();
    TRACE.get_or_init(|| run_twin_suns(DEFAULT_STEPS_PER_ORBIT, DEFAULT_ORBITS))
}

/// Mean periapsis-to-periapsis period of two `GM_SUN` stars at `a = 1 AU`
/// matches `2π √(AU³ / (2 GM_SUN)) = 258.27563 d` (`1 / √2` of a year) within
/// `±1e-6` relative.
#[test]
fn twin_suns_one_au_apart_orbit_in_one_over_root_two_years() {
    let t_exact_s = period(RELATIVE_SEMI_MAJOR_AXIS_M, 2.0 * GM_SUN).expect("binary period");
    let t_single_sun_s = period(RELATIVE_SEMI_MAJOR_AXIS_M, GM_SUN).expect("single sun period");
    assert!(
        ((t_exact_s / t_single_sun_s) - std::f64::consts::FRAC_1_SQRT_2).abs() < 1e-15,
        "binary period must be 1/sqrt(2) of a single-Sun year"
    );
    assert!(
        (t_exact_s / DAY - 258.27563).abs() < 1e-4,
        "analytic period = {:.6} d, expected 258.27563 d",
        t_exact_s / DAY
    );

    let trace = shared_twin_suns_trace();
    assert_eq!(
        trace.periapsis_times_s.len(),
        DEFAULT_ORBITS,
        "expected {DEFAULT_ORBITS} periapsis passages"
    );
    let mean_period_s = (trace.periapsis_times_s[DEFAULT_ORBITS - 1] - trace.periapsis_times_s[0])
        / ((DEFAULT_ORBITS - 1) as f64);
    let rel_err = (mean_period_s - t_exact_s).abs() / t_exact_s;
    assert!(
        rel_err <= 1e-6,
        "mean period = {:.8} d vs exact {:.8} d (rel_err = {rel_err:.3e}, tol = 1e-6)",
        mean_period_s / DAY,
        t_exact_s / DAY
    );
}

/// Fitted minimum separation at every periapsis passage matches
/// `a (1 - e) = 0.400000 AU` within `±1e-5` relative.
#[test]
fn twin_suns_close_to_a_times_one_minus_e_at_periapsis() {
    let expected_au = 0.400000_f64;
    let formula_au = (RELATIVE_SEMI_MAJOR_AXIS_M * (1.0 - ECCENTRICITY)) / AU;
    assert!((formula_au - expected_au).abs() < 1e-12);
    let trace = shared_twin_suns_trace();
    assert_eq!(
        trace.periapsis_separations_m.len(),
        DEFAULT_ORBITS,
        "expected {DEFAULT_ORBITS} fitted periapsis separations"
    );
    for (idx, &sep_m) in trace.periapsis_separations_m.iter().enumerate() {
        let sep_au = sep_m / AU;
        let rel_err = (sep_au - expected_au).abs() / expected_au;
        assert!(
            rel_err <= 1e-5,
            "periapsis #{idx}: separation = {sep_au:.8} AU vs exact {expected_au:.6} AU (rel_err = {rel_err:.3e}, tol = 1e-5)"
        );
    }
}

/// Each equal-mass star traces an ellipse half the size of the relative orbit,
/// passing `a (1 - e) / 2 = 0.200000 AU` from the barycentre within `±1e-5`
/// relative at every periapsis.
#[test]
fn each_twin_sun_swings_half_as_far_from_the_barycentre() {
    let expected_au = 0.200000_f64;
    let formula_au = (0.5 * RELATIVE_SEMI_MAJOR_AXIS_M * (1.0 - ECCENTRICITY)) / AU;
    assert!((formula_au - expected_au).abs() < 1e-12);
    let trace = shared_twin_suns_trace();
    assert_eq!(
        trace.star_min_distances_m.len(),
        DEFAULT_ORBITS,
        "expected {DEFAULT_ORBITS} fitted barycentre distances"
    );
    for (idx, &(r0_m, r1_m)) in trace.star_min_distances_m.iter().enumerate() {
        let r0_au = r0_m / AU;
        let r1_au = r1_m / AU;
        let rel_err_0 = (r0_au - expected_au).abs() / expected_au;
        let rel_err_1 = (r1_au - expected_au).abs() / expected_au;
        assert!(
            rel_err_0 <= 1e-5,
            "periapsis #{idx}: star 0 min distance = {r0_au:.8} AU vs exact {expected_au:.6} AU (rel_err = {rel_err_0:.3e}, tol = 1e-5)"
        );
        assert!(
            rel_err_1 <= 1e-5,
            "periapsis #{idx}: star 1 min distance = {r1_au:.8} AU vs exact {expected_au:.6} AU (rel_err = {rel_err_1:.3e}, tol = 1e-5)"
        );
    }
}

/// In pure Newtonian two-body gravity the Runge–Lenz eccentricity vector is
/// conserved, so `longitude_of_periapsis()` drifts by `≤ 1e-5 rad` over ten
/// eccentric orbits.
#[test]
fn twin_suns_apsidal_line_does_not_turn() {
    let expected_drift_rad = 0.0_f64;
    let trace = shared_twin_suns_trace();
    let delta_rad = signed_angle_diff(
        trace.final_elements.longitude_of_periapsis(),
        trace.initial_elements.longitude_of_periapsis(),
    );
    assert!(
        (delta_rad - expected_drift_rad).abs() <= 1e-5,
        "apsidal drift after {DEFAULT_ORBITS} orbits = {:.3e} rad (tol = 1e-5 rad)",
        delta_rad.abs()
    );
}

/// Final osculating eccentricity after ten orbits stays at `0.600000 ± 1e-6`.
#[test]
fn twin_suns_eccentricity_stays_at_point_six() {
    let expected_e = 0.600000_f64;
    assert!((ECCENTRICITY - expected_e).abs() < 1e-15);
    let trace = shared_twin_suns_trace();
    let err = (trace.final_elements.e - expected_e).abs();
    assert!(
        err <= 1e-6,
        "final osculating e = {:.9} vs expected {expected_e:.6} (err = {err:.3e}, tol = 1e-6)",
        trace.final_elements.e
    );
}

/// Equal and opposite pairwise forces conserve linear momentum, so the
/// barycentre stays within `1 m` of the origin after ten orbits.
#[test]
fn twin_suns_barycentre_stays_put() {
    let expected_drift_m = 0.0_f64;
    let trace = shared_twin_suns_trace();
    let drift_m = trace.final_barycentre_pos_m.length();
    assert!(
        (drift_m - expected_drift_m).abs() <= 1.0,
        "barycentre drift after {DEFAULT_ORBITS} orbits = {drift_m:.3e} m (tol = 1.0 m)"
    );
}

/// Signed angular difference wraps small, cross-zero, antipodal, and
/// multi-turn inputs consistently into `[-π, π]`.
#[test]
fn signed_angle_diff_wraps_across_zero_and_multi_turn_boundaries() {
    assert!(signed_angle_diff(1.2, 1.2).abs() < 1e-15);
    assert!((signed_angle_diff(0.3, 0.1) - 0.2).abs() < 1e-15);
    assert!((signed_angle_diff(0.1, 0.3) - (-0.2)).abs() < 1e-15);
    assert!((signed_angle_diff(0.1, TAU - 0.1) - 0.2).abs() < 1e-14);
    assert!((signed_angle_diff(TAU - 0.1, 0.1) - (-0.2)).abs() < 1e-14);
    assert!((signed_angle_diff(0.1 + 3.0 * TAU, TAU - 0.1) - 0.2).abs() < 1e-13);
    assert!((signed_angle_diff(PI, 0.0).abs() - PI).abs() < 1e-15);
}

/// Parabolic minimum-radius fit recovers an off-grid quadratic vertex exactly
/// and falls back to the middle sample for flat or concave triplets.
#[test]
fn fit_min_radius_recovers_vertex_and_handles_nonconvex_triplets() {
    let quad = |t: f64| 0.4 + 0.8 * (t - 0.3) * (t - 0.3);
    assert!((fit_min_radius(quad(-1.0), quad(0.0), quad(1.0)) - 0.4).abs() < 1e-14);
    assert!((fit_min_radius(2.0, 1.0, 2.0) - 1.0).abs() < 1e-14);
    assert_eq!(fit_min_radius(5.0, 5.0, 5.0), 5.0);
    assert_eq!(fit_min_radius(1.0, 3.0, 1.0), 3.0);
}

/// Equal-mass binary builder places both stars at apoapsis in the barycentre
/// rest frame with matching exact period and osculating elements.
#[test]
fn build_equal_mass_binary_sets_barycentric_apoapsis_state() {
    let (sys, t_exact_s) = build_equal_mass_binary(
        GM_SUN,
        RELATIVE_SEMI_MAJOR_AXIS_M,
        ECCENTRICITY,
        Integrator::Yoshida4,
    );
    let (bary_pos, bary_vel) = sys.barycentre();
    assert_eq!(bary_pos.length(), 0.0);
    assert_eq!(bary_vel.length(), 0.0);

    let (sample, rv) = sample_binary_radii(&sys);
    let expected_apo = RELATIVE_SEMI_MAJOR_AXIS_M * (1.0 + ECCENTRICITY);
    assert!((sample.sep - expected_apo).abs() / expected_apo < 1e-15);
    assert!((sample.r0 - 0.5 * expected_apo).abs() / expected_apo < 1e-15);
    assert!((sample.r1 - 0.5 * expected_apo).abs() / expected_apo < 1e-15);
    assert!(rv.abs() < 1e-9);

    let el = sys.osculating_elements(BodyId(1)).expect("elements");
    assert!((el.a - RELATIVE_SEMI_MAJOR_AXIS_M).abs() / RELATIVE_SEMI_MAJOR_AXIS_M < 1e-14);
    assert!((el.e - ECCENTRICITY).abs() < 1e-14);
    assert!((t_exact_s - period(RELATIVE_SEMI_MAJOR_AXIS_M, 2.0 * GM_SUN).unwrap()).abs() < 1e-12);
}

/// Streaming periapsis tracker recovers sub-step crossing times and parabolic
/// minima for both immediate (`prev.sep <= curr.sep`) and deferred
/// (`curr.sep < prev.sep`) three-point brackets.
#[test]
fn binary_periapsis_tracker_recovers_immediate_and_deferred_brackets() {
    for &(t_star, sep_min, r0_min, r1_min) in
        &[(2.25_f64, 0.4, 0.2, 0.21), (2.75, 0.45, 0.22, 0.23)]
    {
        let eval_sample = |t: f64| {
            let dt = t - t_star;
            let sample = RadialSample {
                sep: sep_min + 0.5 * dt * dt,
                r0: r0_min + 0.25 * dt * dt,
                r1: r1_min + 0.25 * dt * dt,
            };
            // r * r_dot has a linear zero-crossing at t = t_star.
            (sample, dt)
        };

        let (s0, rv0) = eval_sample(0.0);
        let mut tracker = BinaryPeriapsisTracker::new(s0, rv0, 1);
        for step in 1..=5 {
            let t_prev = (step - 1) as f64;
            let (s, rv) = eval_sample(step as f64);
            tracker.record(step, t_prev, 1.0, s, rv);
        }

        let (times, seps, stars) = tracker.into_measurements();
        assert_eq!(times.len(), 1);
        assert_eq!(seps.len(), 1);
        assert_eq!(stars.len(), 1);
        assert!(
            (times[0] - t_star).abs() < 1e-12,
            "t_star = {t_star}, got {}",
            times[0]
        );
        assert!((seps[0] - sep_min).abs() < 1e-12, "sep = {}", seps[0]);
        assert!((stars[0].0 - r0_min).abs() < 1e-12, "r0 = {}", stars[0].0);
        assert!((stars[0].1 - r1_min).abs() < 1e-12, "r1 = {}", stars[0].1);
    }
}
