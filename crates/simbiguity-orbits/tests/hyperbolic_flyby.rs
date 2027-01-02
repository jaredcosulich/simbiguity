//! Acceptance tests verifying a hyperbolic gravity-assist flyby in the
//! N-body [`System`] integrator against exact conic astrodynamics (Bate,
//! Mueller & White, *Fundamentals of Astrodynamics*, §1.8 and §8.3; Curtis,
//! *Orbital Mechanics for Engineering Students*, §2.9).
//!
//! Setup: a single massive Jupiter (`GM_JUPITER`) sits at rest at the origin
//! while a massless test particle enters on the exact hyperbolic orbit with
//! asymptotic speed `v_inf = 10 km/s` and periapsis `r_p = 5 R_J`, launched
//! inbound at `r_0 = 100 r_p` and integrated until it crosses `r_0` outbound.

#[path = "common/flyby.rs"]
mod flyby;

use std::sync::OnceLock;

use flyby::{
    parabolic_periapsis, run_jupiter_flyby, FlybyConic, FlybyTrace, PeriapsisTracker, DEFAULT_DT_S,
};
use simbiguity_math::Vec3;
use simbiguity_orbits::{Integrator, GM_JUPITER, RADIUS_JUPITER};

/// Shared `Yoshida4` flyby trace at `dt = 20 s`.
fn shared_yoshida4_20s_trace() -> &'static FlybyTrace {
    static TRACE: OnceLock<FlybyTrace> = OnceLock::new();
    TRACE.get_or_init(|| run_jupiter_flyby(Integrator::Yoshida4, DEFAULT_DT_S))
}

/// Fitted closest approach matches `r_p = 5 R_J = 3.49555e8 m` to `1.00000 ± 1e-5`.
#[test]
fn flyby_periapsis_is_five_jupiter_radii() {
    let conic = FlybyConic::jupiter_5rj_10kms();
    let trace = shared_yoshida4_20s_trace();
    let ratio = trace.min_distance_m / conic.r_p;
    assert!(
        (ratio - 1.0).abs() <= 1e-5,
        "fitted r_min / r_p = {ratio:.8} (r_min = {:.2} m, r_p = {:.2} m), expected 1.00000 ± 1e-5",
        trace.min_distance_m,
        conic.r_p
    );
}

/// Speed at periapsis matches the hyperbolic vis-viva formula
/// `v_p = sqrt(v_inf^2 + 2 mu / r_p) = 28 722.72 m/s` within `± 1e-5` relative.
#[test]
fn flyby_periapsis_speed_matches_vis_viva() {
    let conic = FlybyConic::jupiter_5rj_10kms();
    assert!(
        (conic.v_p - 28_722.72).abs() < 0.05,
        "analytic v_p = {:.4} m/s",
        conic.v_p
    );
    let trace = shared_yoshida4_20s_trace();
    let rel_err = (trace.speed_at_min_m_s - conic.v_p).abs() / conic.v_p;
    assert!(
        rel_err <= 1e-5,
        "periapsis speed = {:.4} m/s vs vis-viva {:.4} m/s (rel_err = {rel_err:.3e}, tol = 1e-5)",
        trace.speed_at_min_m_s,
        conic.v_p
    );
}

/// Velocity deflection from `r_0 = 100 r_p` inbound to `r_0` outbound matches
/// the exact finite-radius conic angle `2 (nu_0 - gamma_0) = 103.1608° ± 0.001°`
/// (with asymptotic deflection `2 asin(1/e) = 103.2164°`).
#[test]
fn flyby_turns_the_velocity_by_the_conic_angle() {
    let conic = FlybyConic::jupiter_5rj_10kms();
    assert!(
        (conic.asymptotic_deflection_deg - 103.2164).abs() < 1e-3,
        "analytic asymptotic deflection = {:.6}°",
        conic.asymptotic_deflection_deg
    );
    assert!(
        (conic.finite_radius_turn_deg - 103.1608).abs() < 1e-3,
        "analytic finite-radius turn = {:.6}°",
        conic.finite_radius_turn_deg
    );

    let trace = shared_yoshida4_20s_trace();
    let measured_deg = trace.turn_angle_deg();
    let err_deg = (measured_deg - conic.finite_radius_turn_deg).abs();
    assert!(
        err_deg <= 1e-3,
        "measured turn = {measured_deg:.6}° vs exact finite-radius {:.6}° (err = {err_deg:.3e}°, tol = 0.001°)",
        conic.finite_radius_turn_deg
    );
}

/// Outbound speed at `r_0` equals inbound speed at `r_0` to `1.0 ± 1e-8`,
/// confirming energy conservation through the deep periapsis passage.
#[test]
fn flyby_returns_at_its_inbound_speed() {
    let trace = shared_yoshida4_20s_trace();
    let ratio = trace.v_out.length() / trace.v_in.length();
    assert!(
        (ratio - 1.0).abs() <= 1e-8,
        "v_out / v_in = {ratio:.12} (diff = {:.3e}, tol = 1e-8)",
        (ratio - 1.0).abs()
    );
}

/// Halving the Yoshida-4 timestep from `80 s` to `40 s` reduces the turn-angle
/// error by at least `8x` (fourth-order convergence gives `2^4 = 16x`).
#[test]
fn flyby_turn_error_shrinks_at_fourth_order() {
    let conic = FlybyConic::jupiter_5rj_10kms();
    let trace_80 = run_jupiter_flyby(Integrator::Yoshida4, 80.0);
    let trace_40 = run_jupiter_flyby(Integrator::Yoshida4, 40.0);

    let err_80 = (trace_80.turn_angle_deg() - conic.finite_radius_turn_deg).abs();
    let err_40 = (trace_40.turn_angle_deg() - conic.finite_radius_turn_deg).abs();
    assert!(
        err_40 > 0.0,
        "turn error at dt = 40 s must be non-zero to compute order ratio (err_80 = {err_80:.3e}°)"
    );
    let ratio = err_80 / err_40;
    assert!(
        ratio >= 8.0,
        "Yoshida-4 turn-angle error ratio err(80s)/err(40s) = {ratio:.2} (err_80 = {err_80:.3e}°, err_40 = {err_40:.3e}°), expected >= 8 (target 16)"
    );
}

/// Parabolic periapsis interpolation recovers an off-grid quadratic minimum
/// and speed vertex exactly, and falls back to the middle sample when the
/// curvature is non-positive.
#[test]
fn parabolic_periapsis_recovers_exact_vertex_and_nonconvex_fallback() {
    // r(t) = 10 + 3 (t - 0.25)^2, v(t) = 50 - 2 (t - 0.25)^2 at t = -1, 0, +1.
    let eval_r = |t: f64| 10.0 + 3.0 * (t - 0.25) * (t - 0.25);
    let eval_v = |t: f64| 50.0 - 2.0 * (t - 0.25) * (t - 0.25);
    let (r_min, v_min) = parabolic_periapsis(
        eval_r(-1.0),
        eval_r(0.0),
        eval_r(1.0),
        eval_v(-1.0),
        eval_v(0.0),
        eval_v(1.0),
    );
    assert!((r_min - 10.0).abs() < 1e-12, "r_min = {r_min}");
    assert!((v_min - 50.0).abs() < 1e-12, "v_min = {v_min}");

    // Degenerate flat/concave samples fall back to (r_mid, v_mid).
    let (r_flat, v_flat) = parabolic_periapsis(5.0, 5.0, 5.0, 1.0, 2.0, 3.0);
    assert_eq!((r_flat, v_flat), (5.0, 2.0));
}

/// Periapsis tracker brackets a sampled trajectory's discrete minimum and
/// interpolates the true sub-step vertex.
#[test]
fn periapsis_tracker_brackets_minimum_and_fits_substep_vertex() {
    let eval_r = |k: f64| 4.0 + 0.5 * (k - 2.3) * (k - 2.3);
    let eval_v = |k: f64| 20.0 - 0.4 * (k - 2.3) * (k - 2.3);
    let mut tracker = PeriapsisTracker::new(eval_r(0.0), eval_v(0.0));
    for step in 1..=6 {
        let k = step as f64;
        tracker.record(eval_r(k), eval_v(k));
    }
    let (r_min, v_min) = tracker.fitted();
    assert!((r_min - 4.0).abs() < 1e-12, "r_min = {r_min}");
    assert!((v_min - 20.0).abs() < 1e-12, "v_min = {v_min}");
}

/// Conic helper satisfies the hyperbolic vis-viva energy identity at launch
/// and approaches the asymptotic deflection angle as `r_0 / r_p -> infinity`.
#[test]
fn flyby_conic_launch_state_satisfies_energy_and_asymptotic_limit() {
    let conic = FlybyConic::jupiter_5rj_10kms();
    let launch_r = conic.launch_pos.length();
    assert!((launch_r - conic.r_0).abs() / conic.r_0 < 1e-14);
    assert!(
        conic.launch_pos.dot(conic.launch_vel) < 0.0,
        "launch velocity must be inbound"
    );
    let specific_energy = 0.5 * conic.launch_vel.length_squared() - conic.mu / launch_r;
    let expected_energy = 0.5 * flyby::V_INF_M_S * flyby::V_INF_M_S;
    assert!(
        (specific_energy - expected_energy).abs() / expected_energy < 1e-12,
        "launch specific energy mismatch: {specific_energy} vs {expected_energy}"
    );

    let far = FlybyConic::from_params(GM_JUPITER, 5.0 * RADIUS_JUPITER, 10_000.0, 1e6);
    assert!(
        (far.finite_radius_turn_deg - far.asymptotic_deflection_deg).abs() < 1e-5,
        "finite turn must converge to asymptotic deflection at large r_0"
    );
}

/// Turn-angle calculation handles aligned, right-angle, and reversed velocity
/// vectors without NaN or quadrant sign errors.
#[test]
fn flyby_trace_turn_angle_handles_cardinal_angles() {
    let make = |v_in: Vec3, v_out: Vec3| FlybyTrace {
        min_distance_m: 1.0,
        speed_at_min_m_s: 1.0,
        v_in,
        v_out,
    };
    assert!(
        make(Vec3::new(1.0, 0.0, 0.0), Vec3::new(2.0, 0.0, 0.0))
            .turn_angle_deg()
            .abs()
            < 1e-12
    );
    assert!(
        (make(Vec3::new(1.0, 0.0, 0.0), Vec3::new(0.0, 3.0, 0.0)).turn_angle_deg() - 90.0).abs()
            < 1e-12
    );
    assert!(
        (make(Vec3::new(1.0, 0.0, 0.0), Vec3::new(-1.0, 0.0, 0.0)).turn_angle_deg() - 180.0).abs()
            < 1e-12
    );
}
