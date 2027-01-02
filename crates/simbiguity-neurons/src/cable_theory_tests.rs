//! Linear passive cable theory tests against Rall (1959, 1969) and
//! Jack, Noble & Tsien (1975).
//!
//! Verifies the compartmental backward-Euler cable solver against three exact
//! closed-form results of linear cable theory:
//!
//! 1. Semi-infinite sealed-end input resistance `R_∞ = (2/π)√(R_m R_i) d^(−3/2)`
//!    (`900.32 MΩ`, `45.016 mV` for a `0.05 nA` step).
//! 2. Semi-infinite cable step charging `V(0, t)/V(0, ∞) = erf(√(t/τ_m))`
//!    (`0.84270` at `t = τ_m`, `0.68269` at `t = τ_m/2`, beating the
//!    isopotential RC fraction `1 − e⁻¹ ≈ 0.63212` by more than `0.2`).
//! 3. Finite `L = λ` sealed cable attenuation `V(L)/V(0) = 1/cosh(1) = 0.64805`
//!    and input resistance `R_in = R_∞ coth(1) = 1182.15 MΩ`.

use crate::cable::{
    finite_sealed_input_resistance_mohm, length_constant_mm, semi_infinite_charging_fraction,
    semi_infinite_input_resistance_mohm, Compartmental, CompartmentalInput,
};
use crate::error::NeuronError;
use core::f64::consts::PI;
use simbiguity_core::Simulation;
use simbiguity_math::float;

/// Textbook passive dendrite geometry and membrane parameters shared across
/// cable-theory tests: `d = 1 µm`, `R_m = 20 000 Ω·cm²`, `R_i = 100 Ω·cm`,
/// `C_m = 1 µF/cm²` (`λ = 0.7071 mm`, `τ_m = 20 ms`, `R_∞ = 900.32 MΩ`).
pub(crate) const D_UM: f64 = 1.0;
pub(crate) const R_M: f64 = 20_000.0;
pub(crate) const R_I: f64 = 100.0;
const C_M: f64 = 1.0;
pub(crate) const E_REST_MV: f64 = -65.0;
pub(crate) const TAU_MS: f64 = 20.0;
pub(crate) const INJECT_NA: f64 = 0.05;

/// Builds a uniform passive cable, injects `current_na` into compartment 0,
/// and steps forward by `steps` fixed steps of `dt_ms`.
pub(crate) fn run_passive_cable(
    count: usize,
    dx_um: f64,
    current_na: f64,
    dt_ms: f64,
    steps: usize,
) -> Compartmental {
    let mut cable =
        Compartmental::try_passive_uniform(count, dx_um, D_UM, R_M, R_I, C_M, E_REST_MV)
            .expect("valid textbook passive cable");
    cable.apply(CompartmentalInput::SetCurrentNa {
        compartment: 0,
        current_na,
    });
    for _ in 0..steps {
        cable.try_step_ms(dt_ms).expect("stable passive step");
    }
    cable
}

/// Returns the compartment-0 steady depolarization `ΔV(x₀)` and the value
/// extrapolated to the sealed end `x = 0` using the semi-infinite profile
/// `exp(−x₀/λ)`.
fn semi_infinite_end_depolarization_mv(cable: &Compartmental, lambda_mm: f64) -> (f64, f64) {
    let x0_mm = cable.state().positions_mm[0];
    let dv_x0 = cable.state().voltages_mv[0] - E_REST_MV;
    let dv_at_zero = dv_x0 * float::exp(x0_mm / lambda_mm);
    (dv_x0, dv_at_zero)
}

/// Returns `(dv_first, dv_last, dv_at_zero, v_l_over_v_0)` for a finite
/// sealed cable of length `length_mm`, comparing compartment centres `x₀` and
/// `L − x₀` and extrapolating endpoints via `cosh((L − x)/λ)`.
fn finite_sealed_end_metrics(
    cable: &Compartmental,
    length_mm: f64,
    lambda_mm: f64,
) -> (f64, f64, f64, f64) {
    let n = cable.len();
    let x0_mm = cable.state().positions_mm[0];
    let dv_first = cable.state().voltages_mv[0] - E_REST_MV;
    let dv_last = cable.state().voltages_mv[n - 1] - E_REST_MV;
    let cosh_l = float::cosh(length_mm / lambda_mm);
    let cosh_l_minus_x0 = float::cosh((length_mm - x0_mm) / lambda_mm);
    let cosh_x0 = float::cosh(x0_mm / lambda_mm);
    let dv_at_zero = dv_first * (cosh_l / cosh_l_minus_x0);
    let dv_at_l = dv_last / cosh_x0;
    (dv_first, dv_last, dv_at_zero, dv_at_l / dv_at_zero)
}

/// Semi-infinite passive cable (8.5 λ) matches Rall's sealed-end input
/// resistance `R_∞ = 900.32 MΩ` (±0.5%) both at compartment 0's centre and
/// extrapolated to `x = 0`.
#[test]
fn semi_infinite_cable_input_resistance_matches_rall() {
    let lambda_mm = length_constant_mm(D_UM, R_M, R_I).expect("valid");
    let r_inf_ref = semi_infinite_input_resistance_mohm(D_UM, R_M, R_I).expect("valid");
    assert!(
        float::abs(r_inf_ref - 900.32) / 900.32 < 1e-4,
        "analytic R_inf should be 900.32 MOhm, got {r_inf_ref:.4}"
    );

    // 602 * 10 µm = 6.02 mm ≈ 8.51 λ; run 12 * τ_m = 240 ms to steady state.
    let cable = run_passive_cable(602, 10.0, INJECT_NA, 0.5, 480);
    let x0_mm = cable.state().positions_mm[0];
    let (dv_x0, dv_zero) = semi_infinite_end_depolarization_mv(&cable, lambda_mm);

    let r_centre_measured = dv_x0 / INJECT_NA;
    let r_centre_continuum = r_inf_ref * float::exp(-x0_mm / lambda_mm);
    let centre_rel_err = float::abs(r_centre_measured - r_centre_continuum) / r_centre_continuum;
    assert!(
        centre_rel_err <= 0.005,
        "centre input resistance {r_centre_measured:.4} MOhm vs continuum {r_centre_continuum:.4} MOhm (err {:.3}%)",
        centre_rel_err * 100.0
    );

    let r_zero_implied = dv_zero / INJECT_NA;
    let rel_err = float::abs(r_zero_implied - 900.32) / 900.32;
    assert!(
        rel_err <= 0.005,
        "implied x=0 input resistance {r_zero_implied:.4} MOhm vs Rall 900.32 MOhm (err {:.3}%)",
        rel_err * 100.0
    );
}

/// Injecting a 0.05 nA (50 pA) current step into the sealed end of an 8.5 λ
/// passive cable settles to 45.016 mV (±0.5%) extrapolated to `x = 0`.
#[test]
fn semi_infinite_cable_end_settles_to_45_mv_for_50_pa() {
    let lambda_mm = length_constant_mm(D_UM, R_M, R_I).expect("valid");
    let cable = run_passive_cable(602, 10.0, INJECT_NA, 0.5, 480);
    let x0_mm = cable.state().positions_mm[0];
    let (dv_x0, dv_zero) = semi_infinite_end_depolarization_mv(&cable, lambda_mm);

    let expected_at_x0 = 45.016 * float::exp(-x0_mm / lambda_mm);
    assert!(
        float::abs(dv_x0 - expected_at_x0) / expected_at_x0 <= 0.005,
        "centre dV(x0) = {dv_x0:.4} mV vs continuum {expected_at_x0:.4} mV"
    );

    let rel_err = float::abs(dv_zero - 45.016) / 45.016;
    assert!(
        rel_err <= 0.005,
        "implied x=0 steady dV = {dv_zero:.4} mV vs 45.016 mV (err {:.3}%)",
        rel_err * 100.0
    );
}

/// At one membrane time constant `t = τ_m = 20 ms`, the sealed end of a
/// semi-infinite passive cable reaches `erf(1) = 0.84270` (±0.5%) of its
/// steady-state voltage (`dx = 10 µm`, `dt = 0.01 ms`).
#[test]
fn cable_end_charges_as_erf_root_t_at_one_tau() {
    let mut cable = run_passive_cable(602, 10.0, INJECT_NA, 0.01, 2000);
    let dv_at_tau = cable.state().voltages_mv[0] - E_REST_MV;

    // Advance the same cable another 220 ms (to 12 τ_m) to measure its steady state.
    for _ in 0..440 {
        cable.try_step_ms(0.5).expect("stable passive step");
    }
    let dv_steady = cable.state().voltages_mv[0] - E_REST_MV;
    let fraction = dv_at_tau / dv_steady;

    let expected = semi_infinite_charging_fraction(1.0);
    assert!(
        float::abs(expected - 0.84270) < 1e-5,
        "erf(1) reference should be 0.84270, got {expected:.6}"
    );
    let rel_err = float::abs(fraction - 0.84270) / 0.84270;
    assert!(
        rel_err <= 0.005,
        "V(0, tau)/V(0, inf) = {fraction:.5} vs erf(1) = 0.84270 (err {:.3}%)",
        rel_err * 100.0
    );
}

/// At half a membrane time constant `t = τ_m / 2 = 10 ms`, the sealed end of a
/// semi-infinite passive cable reaches `erf(√(1/2)) = 0.68269` (±0.5%) of its
/// steady-state voltage (`dx = 10 µm`, `dt = 0.01 ms`).
#[test]
fn cable_end_charges_as_erf_root_t_at_half_tau() {
    let mut cable = run_passive_cable(602, 10.0, INJECT_NA, 0.01, 1000);
    let dv_at_half_tau = cable.state().voltages_mv[0] - E_REST_MV;

    for _ in 0..460 {
        cable.try_step_ms(0.5).expect("stable passive step");
    }
    let dv_steady = cable.state().voltages_mv[0] - E_REST_MV;
    let fraction = dv_at_half_tau / dv_steady;

    let expected = semi_infinite_charging_fraction(0.5);
    assert!(
        float::abs(expected - 0.68269) < 1e-5,
        "erf(sqrt(1/2)) reference should be 0.68269, got {expected:.6}"
    );
    let rel_err = float::abs(fraction - 0.68269) / 0.68269;
    assert!(
        rel_err <= 0.005,
        "V(0, tau/2)/V(0, inf) = {fraction:.5} vs erf(sqrt(1/2)) = 0.68269 (err {:.3}%)",
        rel_err * 100.0
    );
}

/// Because axial current escapes down the cylinder, a semi-infinite cable's
/// injection site charges much faster than an isopotential RC cell: at
/// `t = τ_m`, its charging fraction exceeds `1 − e⁻¹ = 0.63212` by more than `0.2`.
#[test]
fn cable_charges_faster_than_an_isopotential_cell() {
    let mut cable = run_passive_cable(602, 10.0, INJECT_NA, 0.01, 2000);
    let dv_at_tau = cable.state().voltages_mv[0] - E_REST_MV;
    for _ in 0..440 {
        cable.try_step_ms(0.5).expect("stable passive step");
    }
    let dv_steady = cable.state().voltages_mv[0] - E_REST_MV;
    let cable_fraction = dv_at_tau / dv_steady;
    let isopotential_fraction = 1.0 - float::exp(-1.0);
    assert!(
        float::abs(isopotential_fraction - 0.63212) < 1e-5,
        "isopotential 1 - e^-1 should be 0.63212, got {isopotential_fraction:.6}"
    );
    let margin = cable_fraction - 0.63212;

    assert!(
        margin > 0.2,
        "cable fraction {cable_fraction:.5} must beat isopotential 0.63212 by > 0.2 (got +{margin:.5})"
    );
}

/// A finite sealed cable of length `L = λ = 0.7071 mm` attenuates steady-state
/// voltage from `x = 0` to `x = L` by `1 / cosh(1) = 0.64805` (±0.5%).
#[test]
fn one_lambda_sealed_cable_attenuates_to_one_over_cosh_one() {
    let lambda_mm = length_constant_mm(D_UM, R_M, R_I).expect("valid");
    let n = 100;
    let dx_um = (lambda_mm * 1000.0) / (n as f64);
    let cable = run_passive_cable(n, dx_um, INJECT_NA, 0.5, 480);

    let x0_mm = cable.state().positions_mm[0];
    let (dv_first, dv_last, _, v_l_over_v_0) =
        finite_sealed_end_metrics(&cable, lambda_mm, lambda_mm);

    let centre_ratio = dv_last / dv_first;
    let expected_centre_ratio =
        float::cosh(x0_mm / lambda_mm) / float::cosh((lambda_mm - x0_mm) / lambda_mm);
    assert!(
        float::abs(centre_ratio - expected_centre_ratio) / expected_centre_ratio <= 0.001,
        "centre ratio {centre_ratio:.6} vs continuum {expected_centre_ratio:.6}"
    );

    let exact_one_over_cosh = 1.0 / float::cosh(1.0);
    assert!(float::abs(exact_one_over_cosh - 0.64805) < 1e-5);
    let rel_err = float::abs(v_l_over_v_0 - 0.64805) / 0.64805;
    assert!(
        rel_err <= 0.005,
        "extrapolated V(L)/V(0) = {v_l_over_v_0:.5} vs 1/cosh(1) = 0.64805 (err {:.3}%)",
        rel_err * 100.0
    );
}

/// A finite sealed cable of length `L = λ` has sealed-end input resistance
/// `R_in = R_∞ · coth(1) = 1182.15 MΩ` (±0.5%), elevated above `R_∞` by
/// sealed-end reflection.
#[test]
fn one_lambda_sealed_cable_input_resistance_is_r_inf_coth_one() {
    let lambda_mm = length_constant_mm(D_UM, R_M, R_I).expect("valid");
    let r_inf = semi_infinite_input_resistance_mohm(D_UM, R_M, R_I).expect("valid");
    let r_in_ref = finite_sealed_input_resistance_mohm(D_UM, R_M, R_I, lambda_mm).expect("valid");
    assert!(
        float::abs(r_in_ref - 1182.15) / 1182.15 < 1e-4,
        "analytic R_in should be 1182.15 MOhm, got {r_in_ref:.4}"
    );

    let n = 100;
    let dx_um = (lambda_mm * 1000.0) / (n as f64);
    let cable = run_passive_cable(n, dx_um, INJECT_NA, 0.5, 480);

    let x0_mm = cable.state().positions_mm[0];
    let (dv_first, _, dv_at_zero, _) = finite_sealed_end_metrics(&cable, lambda_mm, lambda_mm);

    let r_centre_measured = dv_first / INJECT_NA;
    let r_centre_continuum =
        r_inf * float::cosh((lambda_mm - x0_mm) / lambda_mm) / float::sinh(1.0);
    assert!(
        float::abs(r_centre_measured - r_centre_continuum) / r_centre_continuum <= 0.001,
        "centre R_in {r_centre_measured:.4} MOhm vs continuum {r_centre_continuum:.4} MOhm"
    );

    let r_in_implied = dv_at_zero / INJECT_NA;
    let rel_err = float::abs(r_in_implied - 1182.15) / 1182.15;
    assert!(
        rel_err <= 0.005,
        "implied x=0 R_in = {r_in_implied:.4} MOhm vs 1182.15 MOhm (err {:.3}%)",
        rel_err * 100.0
    );
}

/// Halving the compartment spacing from `dx = 10 µm` to `dx = 5 µm` cuts the
/// compartment-0 input-resistance error relative to `R_∞` by ~2× (`≥ 1.6`),
/// confirming first-order spatial convergence as `x₀ = dx/2 -> 0`.
#[test]
fn cable_theory_error_shrinks_with_refinement() {
    let r_inf = semi_infinite_input_resistance_mohm(D_UM, R_M, R_I).expect("valid");
    let steps = (12.0 * TAU_MS / 0.5) as usize;

    let coarse = run_passive_cable(602, 10.0, INJECT_NA, 0.5, steps);
    let r_coarse = (coarse.state().voltages_mv[0] - E_REST_MV) / INJECT_NA;
    let err_coarse = float::abs(r_coarse - r_inf);

    let fine = run_passive_cable(1204, 5.0, INJECT_NA, 0.5, steps);
    let r_fine = (fine.state().voltages_mv[0] - E_REST_MV) / INJECT_NA;
    let err_fine = float::abs(r_fine - r_inf);

    let ratio = err_coarse / err_fine;
    let expected_order_ratio = 2.0;
    assert!(
        ratio >= 1.6 && float::abs(ratio - expected_order_ratio) <= 0.4,
        "refinement error ratio (10 um err {err_coarse:.4} / 5 um err {err_fine:.4}) = {ratio:.3}, expected ~{expected_order_ratio} (>= 1.6)"
    );
}

/// Analytic cable-theory reference helpers reproduce Rall's scaling laws,
/// short-cable isopotential limit, long-cable convergence, and charging
/// boundary values.
#[test]
fn reference_formulas_match_textbook_values_and_limits() {
    let lambda_mm = length_constant_mm(D_UM, R_M, R_I).expect("valid");
    let r_inf = semi_infinite_input_resistance_mohm(D_UM, R_M, R_I).expect("valid");
    let r_inf_2d = semi_infinite_input_resistance_mohm(2.0 * D_UM, R_M, R_I).expect("valid");
    // R_inf scales as d^(-3/2).
    let expected_scale = 2.0 * float::sqrt(2.0);
    assert!(float::abs((r_inf / r_inf_2d) - expected_scale) < 1e-12);

    // Long finite cable converges to R_inf.
    let r_long =
        finite_sealed_input_resistance_mohm(D_UM, R_M, R_I, 25.0 * lambda_mm).expect("valid");
    assert!(float::abs(r_long - r_inf) / r_inf < 1e-12);

    // Short-cable limit (both above and below the L/lambda < 1e-7 branch):
    // R_in -> R_m / (pi * d * L) in MOhm.
    for length_mm in [1e-4 * lambda_mm, 1e-9 * lambda_mm] {
        let r_short =
            finite_sealed_input_resistance_mohm(D_UM, R_M, R_I, length_mm).expect("valid");
        let area_cm2 = PI * (D_UM * 1e-4) * (length_mm * 0.1);
        let r_iso_mohm = (R_M / area_cm2) * 1e-6;
        assert!(
            float::abs(r_short - r_iso_mohm) / r_iso_mohm < 1e-7,
            "short-cable R_in = {r_short:.6} MOhm vs isopotential {r_iso_mohm:.6} MOhm"
        );
    }

    // Charging fraction special inputs and monotonicity.
    assert_eq!(semi_infinite_charging_fraction(0.0), 0.0);
    assert_eq!(semi_infinite_charging_fraction(-2.5), 0.0);
    assert!(semi_infinite_charging_fraction(f64::NAN).is_nan());
    assert!(float::abs(semi_infinite_charging_fraction(0.5) - 0.682_689_492_1) < 1e-9);
    assert!(float::abs(semi_infinite_charging_fraction(1.0) - 0.842_700_792_9) < 1e-9);
    assert_eq!(semi_infinite_charging_fraction(100.0), 1.0);
}

/// Analytic input-resistance formulas reject zero, negative, and non-finite
/// physical parameters with `NeuronError::NonPositiveParameter`.
#[test]
fn reference_formulas_reject_invalid_parameters() {
    for bad in [0.0, -1.0, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        assert!(matches!(
            semi_infinite_input_resistance_mohm(bad, R_M, R_I),
            Err(NeuronError::NonPositiveParameter {
                name: "diameter_um",
                ..
            })
        ));
        assert!(matches!(
            semi_infinite_input_resistance_mohm(D_UM, bad, R_I),
            Err(NeuronError::NonPositiveParameter {
                name: "r_m_ohm_cm2",
                ..
            })
        ));
        assert!(matches!(
            semi_infinite_input_resistance_mohm(D_UM, R_M, bad),
            Err(NeuronError::NonPositiveParameter {
                name: "r_i_ohm_cm",
                ..
            })
        ));
        assert!(matches!(
            finite_sealed_input_resistance_mohm(D_UM, R_M, R_I, bad),
            Err(NeuronError::NonPositiveParameter {
                name: "length_mm",
                ..
            })
        ));
    }
}
