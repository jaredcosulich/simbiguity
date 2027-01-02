//! Free voltage decay ("peeling") tests for a finite sealed passive cable
//! against Rall (1969) and Jack, Noble & Tsien (1975, §4.6).
//!
//! After a steady current into one end of a sealed uniform cable of
//! electrotonic length `L = ℓ / λ` is switched off (`ClearCurrents`), the
//! free membrane depolarisation evolves as an exact cosine-mode expansion:
//!
//! ```text
//!   ΔV(X, t) = Σ Bₙ cos(nπX / L) · exp(−t / τₙ),   τₙ = τ_m / (1 + (nπ / L)²)
//! ```
//!
//! - The `n = 0` uniform mode decays at the membrane time constant `τ_m`, so
//!   the spatial mean of `ΔV` decays as exactly `exp(−t / τ_m)` regardless of
//!   the initial voltage profile (sealed ends pass no axial current).
//! - The end-to-end voltage difference `ΔV(0, t) − ΔV(L, t)` retains only odd
//!   modes (`n = 1, 3, …`). Once `n = 3` (`τ₃ = 0.22265 ms` for `L = λ`) has
//!   vanished by `4 ms`, the end difference decays purely at Rall's first
//!   equalising time constant `τ₁ = τ_m / (1 + π²) = 1.83999 ms`.

use crate::cable::{length_constant_mm, CompartmentalInput};
use crate::cable_theory_tests::{run_passive_cable, D_UM, E_REST_MV, INJECT_NA, R_I, R_M, TAU_MS};
use core::f64::consts::PI;
use simbiguity_core::Simulation;
use simbiguity_math::float;

/// Compartment count spanning one length constant `L = λ`.
const COMPARTMENTS: usize = 100;
/// Charging step size (ms) and count (`200 ms = 10 τ_m`) before release.
const CHARGE_DT_MS: f64 = 0.5;
const CHARGE_STEPS: usize = 400;
/// Free-relaxation duration after `ClearCurrents` (ms).
const RELEASE_MS: usize = 12;

/// Depolarisation observables recorded at a single post-release instant.
#[derive(Clone, Copy)]
struct ReleaseSample {
    dv_start_mv: f64,
    dv_end_mv: f64,
    mean_dv_mv: f64,
}

/// Voltage snapshots at `0, 4, 8, 10 ms` after switching off the steady
/// current on a one-`λ` sealed dendrite.
struct Release {
    at_0: ReleaseSample,
    at_4: ReleaseSample,
    at_8: ReleaseSample,
    at_10: ReleaseSample,
}

fn sample_cable(voltages_mv: &[f64]) -> ReleaseSample {
    let n = voltages_mv.len();
    let dv_start_mv = voltages_mv[0] - E_REST_MV;
    let dv_end_mv = voltages_mv[n - 1] - E_REST_MV;
    let mean_dv_mv = voltages_mv.iter().map(|v| v - E_REST_MV).sum::<f64>() / (n as f64);
    ReleaseSample {
        dv_start_mv,
        dv_end_mv,
        mean_dv_mv,
    }
}

/// Charges the textbook one-`λ` passive cable (`100` compartments, `0.05 nA`
/// into compartment 0 for `200 ms`), clears all currents, and steps `12 ms`
/// at `dt_ms` while recording `ΔV₀`, `ΔV_end`, and the spatial mean `ΔV` at
/// `0, 4, 8, 10 ms`.
fn run_release(dt_ms: f64) -> Release {
    let lambda_mm = length_constant_mm(D_UM, R_M, R_I).expect("valid textbook cable");
    let dx_um = (lambda_mm * 1000.0) / (COMPARTMENTS as f64);
    let mut cable = run_passive_cable(COMPARTMENTS, dx_um, INJECT_NA, CHARGE_DT_MS, CHARGE_STEPS);
    cable.apply(CompartmentalInput::ClearCurrents);

    let steps_per_ms = float::round(1.0 / dt_ms) as usize;
    assert!(
        float::abs((steps_per_ms as f64) * dt_ms - 1.0) < 1e-12,
        "dt_ms={dt_ms} must divide 1 ms evenly"
    );

    let at_0 = sample_cable(&cable.state().voltages_mv);
    let mut at_4 = None;
    let mut at_8 = None;
    let mut at_10 = None;

    for step in 1..=(RELEASE_MS * steps_per_ms) {
        cable
            .try_step_ms(dt_ms)
            .expect("stable passive release step");
        if step == 4 * steps_per_ms {
            at_4 = Some(sample_cable(&cable.state().voltages_mv));
        } else if step == 8 * steps_per_ms {
            at_8 = Some(sample_cable(&cable.state().voltages_mv));
        } else if step == 10 * steps_per_ms {
            at_10 = Some(sample_cable(&cable.state().voltages_mv));
        }
    }

    Release {
        at_0,
        at_4: at_4.expect("4 ms sample recorded"),
        at_8: at_8.expect("8 ms sample recorded"),
        at_10: at_10.expect("10 ms sample recorded"),
    }
}

/// Rall's exact first equalising time constant `τ₁ = τ_m / (1 + π²)` for a
/// sealed cable of electrotonic length `L = 1`.
fn rall_tau_one_ms() -> f64 {
    TAU_MS / (1.0 + PI * PI)
}

/// Extracts `τ₁` from the end-to-end voltage difference between `4 ms` and
/// `8 ms`, after the `n = 3` mode (`τ₃ ≈ 0.223 ms`) has decayed below `1e-7`.
fn measured_tau_one_ms(release: &Release) -> f64 {
    let diff_4 = release.at_4.dv_start_mv - release.at_4.dv_end_mv;
    let diff_8 = release.at_8.dv_start_mv - release.at_8.dv_end_mv;
    assert!(
        diff_4 > 0.0 && diff_8 > 0.0 && diff_4 > diff_8,
        "end difference must stay positive and decay (4 ms: {diff_4:.6}, 8 ms: {diff_8:.6})"
    );
    (8.0 - 4.0) / float::ln(diff_4 / diff_8)
}

/// After switching off steady current on a sealed one-`λ` dendrite, the
/// end-to-end voltage difference decays with Rall's first equalising time
/// constant `τ₁ = τ_m / (1 + π²) = 1.83999 ms` (±1%) at `dt = 0.01 ms`.
#[test]
fn released_one_lambda_cable_end_difference_decays_with_rall_tau_one() {
    let expected = rall_tau_one_ms();
    assert!(
        float::abs(expected - 1.83999) < 1e-5,
        "analytic tau_1 should be 1.83999 ms, got {expected:.6}"
    );

    let release = run_release(0.01);
    let measured = measured_tau_one_ms(&release);
    let rel_err = float::abs(measured - expected) / expected;
    assert!(
        rel_err <= 0.01,
        "measured tau_1 = {measured:.5} ms vs Rall {expected:.5} ms (err {:.3}%)",
        rel_err * 100.0
    );
}

/// Because sealed ends pass no axial current, the spatial mean depolarisation
/// of the released cable decays at the pure membrane time constant `τ_m`,
/// reaching `exp(−10 / 20) = 0.606531` (±0.1%) after `10 ms`.
#[test]
fn released_cable_mean_decays_with_the_membrane_time_constant() {
    let expected_10 = float::exp(-10.0 / TAU_MS);
    assert!(
        float::abs(expected_10 - 0.606531) < 1e-6,
        "analytic exp(-10/20) should be 0.606531, got {expected_10:.6}"
    );

    let release = run_release(0.01);
    for (t_ms, sample) in [
        (4.0, release.at_4),
        (8.0, release.at_8),
        (10.0, release.at_10),
    ] {
        let ratio = sample.mean_dv_mv / release.at_0.mean_dv_mv;
        let expected = float::exp(-t_ms / TAU_MS);
        let rel_err = float::abs(ratio - expected) / expected;
        assert!(
            rel_err <= 0.001,
            "mean dV ratio at {t_ms} ms = {ratio:.6} vs exp(-{t_ms}/20) = {expected:.6} (err {:.4}%)",
            rel_err * 100.0
        );
    }
}

/// Halving the backward-Euler step from `0.01 ms` to `0.005 ms` halves the
/// `τ₁` discrepancy relative to `τ_m / (1 + π²)`, matching first-order
/// temporal convergence (`ratio = 2.0 ± 0.2`).
#[test]
fn tau_one_error_halves_when_the_step_halves() {
    let exact = rall_tau_one_ms();
    let tau_coarse = measured_tau_one_ms(&run_release(0.01));
    let tau_fine = measured_tau_one_ms(&run_release(0.005));

    let err_coarse = tau_coarse - exact;
    let err_fine = tau_fine - exact;
    assert!(
        err_coarse > 0.0 && err_fine > 0.0,
        "backward Euler should overestimate tau_1 (coarse err {err_coarse:.6}, fine err {err_fine:.6})"
    );

    let ratio = err_coarse / err_fine;
    assert!(
        float::abs(ratio - 2.0) <= 0.2,
        "tau_1 step-halving error ratio = {ratio:.3} (coarse {tau_coarse:.5}, fine {tau_fine:.5}, exact {exact:.5}), expected 2.0 ± 0.2"
    );
}

/// At release the injected end sits more than `1.5×` above the far sealed end
/// (`cosh(1) ≈ 1.543`), and by `10 ms` (~5.4 equalising time constants) the
/// two ends have equalised to within `1%` (`ΔV₀ / ΔV_end = 1.0 ± 0.01`).
#[test]
fn released_cable_ends_draw_together() {
    let release = run_release(0.01);

    let ratio_0 = release.at_0.dv_start_mv / release.at_0.dv_end_mv;
    assert!(
        ratio_0 > 1.5,
        "at release dV_0/dV_end should exceed 1.5 (cosh(1) ≈ 1.543), got {ratio_0:.5}"
    );

    let ratio_10 = release.at_10.dv_start_mv / release.at_10.dv_end_mv;
    assert!(
        float::abs(ratio_10 - 1.0) <= 0.01,
        "at 10 ms dV_0/dV_end should be 1.0 ± 0.01, got {ratio_10:.5}"
    );
}
