//! Forced damped-oscillator resonance acceptance tests for
//! `simbiguity_plants::ModalOscillator`.
//!
//! Pins the steady-state forced response of
//! `ẍ + 2ζω₀ ẋ + ω₀² x = a₀ · sin(Ω t)` against the exact closed-form
//! magnification and phase lag (`r = Ω / ω₀`, `x_s = a₀ / ω₀²`):
//!
//! - `X / x_s = 1 / sqrt((1 − r²)² + (2ζr)²)`
//! - `φ = atan2(2ζr, 1 − r²)`
//!
//! The external load is sampled at each step's midpoint `t + dt/2` because
//! `ModalOscillator::step` integrates a piecewise-constant load exactly;
//! midpoint sampling is second-order accurate whereas step-start sampling
//! introduces a `dt/2` phase delay.

use simbiguity_plants::ModalOscillator;

const NATURAL_FREQ_HZ: f64 = 1.0;
const SETTLE_DURATION_S: f64 = 100.0;
const FINE_DT: f64 = 1.0 / 600.0;
const FRAME_DT: f64 = 1.0 / 60.0;

/// Exact steady-state amplitude ratio `X / x_s` for frequency ratio `r = Ω / ω₀`
/// and damping ratio `ζ`.
fn exact_amplification(r: f64, zeta: f64) -> f64 {
    let one_minus_r2 = 1.0 - r * r;
    let damping = 2.0 * zeta * r;
    1.0 / (one_minus_r2 * one_minus_r2 + damping * damping).sqrt()
}

/// Exact steady-state phase lag `φ` (radians) of displacement behind the
/// sinusoidal forcing `a₀ · sin(Ω t)`.
fn exact_phase_lag_rad(r: f64, zeta: f64) -> f64 {
    (2.0 * zeta * r).atan2(1.0 - r * r)
}

/// Drives a 1 Hz `ModalOscillator` with unit sinusoidal acceleration
/// `sin(Ω · (t + dt/2))` (midpoint-sampled) for 100 s until the free transient
/// decays below `1e-11`, then extracts `(X / x_s, lag_rad)` from the phase-space
/// state `(x, v / Ω)` at the final time.
fn steady_amplitude(r: f64, zeta: f64, dt: f64) -> (f64, f64) {
    let mut osc = ModalOscillator::new(NATURAL_FREQ_HZ, zeta);
    let drive_omega = r * osc.omega;
    let static_deflection = 1.0 / (osc.omega * osc.omega);
    let steps = (SETTLE_DURATION_S / dt).round() as usize;

    for k in 0..steps {
        let t_mid = (k as f64 + 0.5) * dt;
        let accel = (drive_omega * t_mid).sin();
        osc.step(dt, accel);
    }

    let t_final = (steps as f64) * dt;
    let v_scaled = osc.v / drive_omega;
    let amplitude = osc.x.hypot(v_scaled);
    let x_over_xs = amplitude / static_deflection;

    // In steady state x = X sin(Ωt − φ) and v/Ω = X cos(Ωt − φ), so rotating
    // (v/Ω, x) against the load phase Ωt yields (cos φ, sin φ) directly.
    let (sin_load, cos_load) = (drive_omega * t_final).sin_cos();
    let cos_lag = cos_load * v_scaled + sin_load * osc.x;
    let sin_lag = sin_load * v_scaled - cos_load * osc.x;
    let lag_rad = sin_lag.atan2(cos_lag);

    (x_over_xs, lag_rad)
}

fn assert_amplification_near(
    r: f64,
    zeta: f64,
    dt: f64,
    reference: f64,
    rel_tol: f64,
    label: &str,
) -> f64 {
    let expected = exact_amplification(r, zeta);
    assert!(
        (expected - reference).abs() / reference < 1e-5,
        "{label} closed form {expected:.6} diverged from reference {reference:.6}"
    );
    let (actual, lag_rad) = steady_amplitude(r, zeta, dt);
    let rel_err = (actual - expected).abs() / expected;
    assert!(
        rel_err <= rel_tol,
        "expected {label} = {expected:.6} ± {:.2}%, got {actual:.6} (rel err {:.4}%)",
        rel_tol * 100.0,
        rel_err * 100.0,
    );
    lag_rad
}

fn assert_phase_lag_near(r: f64, zeta: f64, lag_rad: f64, tol_deg: f64, label: &str) {
    let expected_deg = exact_phase_lag_rad(r, zeta).to_degrees();
    let actual_deg = lag_rad.to_degrees();
    assert!(
        (actual_deg - expected_deg).abs() <= tol_deg,
        "expected {label} phase lag = {expected_deg:.2}° ± {tol_deg:.1}°, got {actual_deg:.4}°"
    );
}

/// Resonant gusts (`r = 1`, `ζ = 0.05`, `dt = 1/600 s`) amplify a branch by
/// `1 / (2ζ) = 10.0000 ± 0.1%`.
#[test]
fn resonant_gusts_amplify_a_branch_by_one_over_two_zeta() {
    assert_amplification_near(1.0, 0.05, FINE_DT, 10.0, 0.001, "resonant X/x_s (ζ=0.05)");
}

/// At resonance (`r = 1`, `ζ = 0.05`, `dt = 1/600 s`), steady-state displacement
/// lags the sinusoidal gust load by `90.00° ± 0.2°`.
#[test]
fn resonant_response_lags_the_load_by_a_quarter_cycle() {
    let (_, lag_rad) = steady_amplitude(1.0, 0.05, FINE_DT);
    let expected_deg = exact_phase_lag_rad(1.0, 0.05).to_degrees();
    assert!(
        (expected_deg - 90.0).abs() < 1e-9,
        "expected resonant phase lag closed form 90°, got {expected_deg:.6}°"
    );
    assert_phase_lag_near(1.0, 0.05, lag_rad, 0.2, "resonant");
}

/// Gusts at half the branch frequency (`r = 0.5`, `ζ = 0.05`, `dt = 1/600 s`)
/// amplify static lean by `1.33038 ± 0.1%` with `3.81°` phase lag.
#[test]
fn slow_gusts_amplify_by_the_exact_factor_below_resonance() {
    let lag_rad = assert_amplification_near(
        0.5,
        0.05,
        FINE_DT,
        1.330_38,
        0.001,
        "sub-resonant X/x_s (r=0.5, ζ=0.05)",
    );
    assert_phase_lag_near(0.5, 0.05, lag_rad, 0.2, "sub-resonant");
}

/// Gusts at twice the branch frequency (`r = 2`, `ζ = 0.05`, `dt = 1/600 s`)
/// are attenuated to `0.332595 ± 0.1%` of static lean with `176.19°` phase lag.
#[test]
fn fast_gusts_are_filtered_above_resonance() {
    let lag_rad = assert_amplification_near(
        2.0,
        0.05,
        FINE_DT,
        0.332_595,
        0.001,
        "super-resonant X/x_s (r=2, ζ=0.05)",
    );
    assert_phase_lag_near(2.0, 0.05, lag_rad, 0.2, "super-resonant");
}

/// Increasing modal damping to `ζ = 0.2` lowers the resonant amplification
/// `1 / (2ζ)` from 10.0 to `2.50000 ± 0.1%`.
#[test]
fn heavier_damping_lowers_the_resonant_peak() {
    assert_amplification_near(1.0, 0.2, FINE_DT, 2.5, 0.001, "resonant X/x_s (ζ=0.2)");
}

/// At a 60 Hz frame rate (`dt = 1/60 s`), midpoint-sampled resonant gusts
/// (`r = 1`, `ζ = 0.05`) still reproduce `10.0000 ± 0.5%`.
#[test]
fn resonance_holds_at_a_sixty_hertz_frame_rate() {
    assert_amplification_near(
        1.0,
        0.05,
        FRAME_DT,
        10.0,
        0.005,
        "60 Hz resonant X/x_s (ζ=0.05)",
    );
}
