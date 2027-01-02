//! Analytical surface-wind vorticity acceptance tests for [`HollandVortex`].
//!
//! `HollandVortex::surface_wind_at` constructs the 10 m wind from three parts:
//! - gradient wind `V(r)` scaled by surface reduction `s = 0.85`;
//! - inward cross-isobaric rotation by `α = 20°`, yielding tangential component
//!   `s·cos α·V(r)` and radial component `−s·sin α·V(r)`;
//! - a translation term `w(r)·T` with `w(r) = 0.55·min(r / R_m, 1)`.
//!
//! Because a purely radial axisymmetric field has zero curl, the closed-form
//! vertical relative vorticity is:
//!
//! ```text
//! ζ = s·cos α·(dV/dr + V/r) + (∇w × T)·ẑ
//! ```
//!
//! with `(∇w × T)·ẑ = (0.55 / R_m)·(r̂ × T)·ẑ` inside the eye (`r < R_m`) and
//! `0` outside (`r > R_m`).

use simbiguity_hurricanes::{
    coriolis_parameter, HollandVortex, DEFAULT_AIR_DENSITY, DEFAULT_INFLOW_ANGLE_DEG,
    DEFAULT_SURFACE_REDUCTION, DEFAULT_TRANSLATION_FACTOR,
};
use simbiguity_math::Vec2;

const P_CENTRAL_HPA: f64 = 950.0;
const P_AMBIENT_HPA: f64 = 1000.0;
const RMAX_M: f64 = 40_000.0;
const HOLLAND_B: f64 = 1.5;
const LAT_DEG: f64 = 20.0;
const VORTICITY_STEP_M: f64 = 100.0;

fn test_vortex() -> HollandVortex {
    HollandVortex::new(P_CENTRAL_HPA, P_AMBIENT_HPA, RMAX_M, HOLLAND_B, LAT_DEG)
        .expect("valid test vortex")
}

/// Closed-form Holland (1980) gradient wind `V(r)` (m/s) for the test storm.
fn holland_v(r_m: f64) -> f64 {
    let dp_pa = (P_AMBIENT_HPA - P_CENTRAL_HPA) * 100.0;
    let f = coriolis_parameter(LAT_DEG).abs();
    let x = (RMAX_M / r_m).powf(HOLLAND_B);
    let p_term = (HOLLAND_B / DEFAULT_AIR_DENSITY) * dp_pa * x * (-x).exp();
    let half_rf = 0.5 * r_m * f;
    (p_term + half_rf * half_rf).sqrt() - half_rf
}

/// Exact radial derivative `dV/dr` (s⁻¹) of the Holland (1980) gradient wind
/// for the test storm.
fn holland_dv_dr(r_m: f64) -> f64 {
    let dp_pa = (P_AMBIENT_HPA - P_CENTRAL_HPA) * 100.0;
    let f = coriolis_parameter(LAT_DEG).abs();
    let x = (RMAX_M / r_m).powf(HOLLAND_B);
    let exp_neg_x = (-x).exp();
    let p_term = (HOLLAND_B / DEFAULT_AIR_DENSITY) * dp_pa * x * exp_neg_x;
    let dp_dr =
        (HOLLAND_B / DEFAULT_AIR_DENSITY) * dp_pa * exp_neg_x * (1.0 - x) * (-HOLLAND_B * x / r_m);
    let rad = (p_term + 0.25 * r_m * r_m * f * f).sqrt();
    (dp_dr + 0.5 * r_m * f * f) / (2.0 * rad) - 0.5 * f
}

/// Closed-form axisymmetric 10 m surface vorticity `s·cos α·(dV/dr + V/r)` (s⁻¹).
fn analytic_surface_zeta(r_m: f64) -> f64 {
    let cos_inflow = DEFAULT_INFLOW_ANGLE_DEG.to_radians().cos();
    DEFAULT_SURFACE_REDUCTION * cos_inflow * (holland_dv_dr(r_m) + holland_v(r_m) / r_m)
}

fn assert_within_rel_tol(measured: f64, expected: f64, rel_tol: f64, label: &str) {
    let rel_err = (measured - expected).abs() / expected.abs();
    assert!(
        rel_err <= rel_tol,
        "{label}: measured {measured:.8e}, expected {expected:.8e} (rel err {rel_err:.3e} > {rel_tol:.1e})"
    );
}

/// Checks that the closed-form axisymmetric surface vorticity matches the
/// plan's pinned reference value and that `HollandVortex::relative_vorticity_at`
/// matches the analytic curl within `rel_tol`, returning the measured value.
fn assert_axisymmetric_zeta(r_m: f64, expected_plan: f64, rel_tol: f64, label: &str) -> f64 {
    let vortex = test_vortex();
    let analytic = analytic_surface_zeta(r_m);
    assert_within_rel_tol(analytic, expected_plan, 1e-5, &format!("analytic {label}"));

    let measured = vortex.relative_vorticity_at(r_m, 0.0, Vec2::ZERO, VORTICITY_STEP_M);
    assert_within_rel_tol(measured, analytic, rel_tol, &format!("measured {label}"));
    measured
}

/// Plan acceptance value (required): at r = R_m/2 = 20 km, surface vorticity
/// matches 0.85·cos 20°·(dV/dr + V/r) = 3.08745e-3 s⁻¹ within ±0.1%.
#[test]
fn surface_vorticity_at_half_rmax_matches_analytic_curl() {
    assert_axisymmetric_zeta(0.5 * RMAX_M, 3.08745e-3, 1e-3, "ζ(R_m/2)");
}

/// Plan acceptance value (required): at r = R_m = 40 km, surface vorticity
/// matches 0.85·cos 20°·(dV/dr + V/r) = 9.38858e-4 s⁻¹ within ±0.1%.
#[test]
fn surface_vorticity_at_rmax_matches_analytic_curl() {
    assert_axisymmetric_zeta(RMAX_M, 9.38858e-4, 1e-3, "ζ(R_m)");
}

/// Plan acceptance value (required): at r = 2 R_m = 80 km, surface vorticity
/// matches 0.85·cos 20°·(dV/dr + V/r) = 1.68842e-4 s⁻¹ within ±0.1%.
#[test]
fn surface_vorticity_at_two_rmax_matches_analytic_curl() {
    assert_axisymmetric_zeta(2.0 * RMAX_M, 1.68842e-4, 1e-3, "ζ(2 R_m)");
}

/// Plan acceptance value (required): at r = 4 R_m = 160 km, surface vorticity
/// matches 0.85·cos 20°·(dV/dr + V/r) = 1.15478e-5 s⁻¹ within ±0.1% and lies
/// below the planetary Coriolis parameter f = 4.98810e-5 s⁻¹.
#[test]
fn surface_vorticity_at_four_rmax_matches_analytic_curl() {
    let measured = assert_axisymmetric_zeta(4.0 * RMAX_M, 1.15478e-5, 1e-3, "ζ(4 R_m)");
    let f = test_vortex().coriolis_parameter();
    assert!(
        measured < f,
        "expected ζ(4 R_m) = {measured:.6e} < f = {f:.6e}"
    );
}

/// Plan acceptance value (required): radial inflow is curl-free, so removing
/// the 20° inflow angle scales ζ at r = 2 R_m by exactly 1 / cos 20° = 1.064178 ± 1e-6.
#[test]
fn inflow_angle_scales_vorticity_by_cos_alpha_only() {
    let vortex_20 = test_vortex();
    let mut vortex_0 = vortex_20;
    vortex_0.inflow_angle_deg = 0.0;

    let r = 2.0 * RMAX_M;
    let zeta_20 = vortex_20.relative_vorticity_at(r, 0.0, Vec2::ZERO, VORTICITY_STEP_M);
    let zeta_0 = vortex_0.relative_vorticity_at(r, 0.0, Vec2::ZERO, VORTICITY_STEP_M);
    let ratio = zeta_0 / zeta_20;
    let expected = 1.0 / DEFAULT_INFLOW_ANGLE_DEG.to_radians().cos();

    assert!(
        (expected - 1.064178).abs() <= 1e-6,
        "expected 1/cos(20°) ≈ 1.064178, got {expected:.9}"
    );
    assert!(
        (ratio - expected).abs() <= 1e-6,
        "expected ζ(0°)/ζ(20°) = {expected:.9} ± 1e-6, got {ratio:.9}"
    );
}

/// Plan acceptance value (required): inside the eye at (R_m/2, 0), a northward
/// translation T = (0, 5) m/s adds exactly (0.55 · 5) / R_m = 6.875e-5 s⁻¹ ± 0.1%.
#[test]
fn northward_translation_adds_taper_curl_inside_the_eye() {
    let vortex = test_vortex();
    let r = 0.5 * RMAX_M;
    let translation = Vec2::new(0.0, 5.0);

    let zeta_static = vortex.relative_vorticity_at(r, 0.0, Vec2::ZERO, VORTICITY_STEP_M);
    let zeta_moving = vortex.relative_vorticity_at(r, 0.0, translation, VORTICITY_STEP_M);
    let delta_zeta = zeta_moving - zeta_static;

    let expected = DEFAULT_TRANSLATION_FACTOR * translation.y / RMAX_M;
    assert!(
        (expected - 6.875e-5).abs() <= 1e-12,
        "expected exact 6.875e-5, got {expected:.8e}"
    );
    assert_within_rel_tol(delta_zeta, expected, 1e-3, "translation Δζ inside eye");
}

/// Plan acceptance value (required): outside the eye at (2 R_m, 0), the
/// translation taper weight w(r) = 0.55 is flat so translation adds ≤ 1e-10 s⁻¹.
#[test]
fn translation_adds_no_curl_outside_the_eye() {
    let vortex = test_vortex();
    let r = 2.0 * RMAX_M;
    let translation = Vec2::new(0.0, 5.0);

    let zeta_static = vortex.relative_vorticity_at(r, 0.0, Vec2::ZERO, VORTICITY_STEP_M);
    let zeta_moving = vortex.relative_vorticity_at(r, 0.0, translation, VORTICITY_STEP_M);
    let delta_zeta = (zeta_moving - zeta_static).abs();

    assert!(
        delta_zeta <= 1e-10,
        "expected |Δζ| <= 1e-10 s^-1 outside the eye, got {delta_zeta:.6e}"
    );
}

/// Plan acceptance value (required): the analytic dV/dr helper agrees with a
/// 1 mm central finite difference of `HollandVortex::gradient_wind_at` to ≤ 1e-6
/// relative error at R_m/2, R_m, 2 R_m, and 4 R_m.
#[test]
fn holland_dv_dr_helper_matches_fine_difference() {
    let vortex = test_vortex();
    let h = 1e-3;
    for r in [0.5 * RMAX_M, RMAX_M, 2.0 * RMAX_M, 4.0 * RMAX_M] {
        let v_helper = holland_v(r);
        let v_engine = vortex.gradient_wind_at(r);
        let v_rel_err = (v_helper - v_engine).abs() / v_engine.abs();
        assert!(
            v_rel_err <= 1e-12,
            "holland_v({r}) = {v_helper:.12} != engine {v_engine:.12} (rel err {v_rel_err:.3e})"
        );

        let dv_analytic = holland_dv_dr(r);
        let dv_fd = (vortex.gradient_wind_at(r + h) - vortex.gradient_wind_at(r - h)) / (2.0 * h);
        let rel_diff = (dv_analytic - dv_fd) / dv_fd;
        let expected_rel_err = 0.0_f64;
        assert!(
            (rel_diff - expected_rel_err).abs() <= 1e-6,
            "dV/dr at r = {r} m: analytic {dv_analytic:.10e}, FD {dv_fd:.10e} (rel diff {rel_diff:.3e}, expected {expected_rel_err} ± 1e-6)"
        );
    }
}
