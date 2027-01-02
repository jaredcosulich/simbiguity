//! Analytical Voellmy-Salm transient acceptance tests pinning spin-up speed
//! `u(t) = v_∞ tanh(t/τ)` and travel `x(t) = v_∞ τ ln cosh(t/τ)` on a 30°
//! uniform chute, and tangent-law deceleration, stopping time
//! `(w/D) atan(u₀/w)`, and stopping distance `(w²/2D) ln(1 + u₀²/w²)` on a 10°
//! runout slope.
//!
//! At `dt = 0.02 s`, first-order operator splitting between gravity, Coulomb
//! stick-stop, and implicit quadratic drag introduces at most ~0.1% speed error
//! and ~0.02 s stopping-time error relative to the continuous ODE closed forms.

mod common;

use common::uniform_chute_bed;
use simbiguity_avalanche::{
    voellmy_terminal_velocity, AvalancheField, Boundary, VoellmyParams, DEG_TO_RAD, GRAVITY,
};
use simbiguity_core::{Seconds, Simulation};

const WIDTH: usize = 16;
const HEIGHT: usize = 4;
const DX: f64 = 5.0;
const DEPTH_M: f64 = 2.0;
const XI: f64 = 1000.0;
const DT: f64 = 0.02;

const ACCEL_SLOPE_DEG: f64 = 30.0;
const ACCEL_MU: f64 = 0.20;

const DECEL_SLOPE_DEG: f64 = 10.0;
const DECEL_MU: f64 = 0.30;
const RUNOUT_U0: f64 = 20.0;

fn uniform_slab_field(slope_deg: f64, mu: f64, initial_speed: f64, seed: u64) -> AvalancheField {
    let params = VoellmyParams {
        mu,
        xi: XI,
        entrainment_rate: 0.0,
        powder_entrainment: 0.0,
        ..VoellmyParams::dry_snow()
    };
    let bed = uniform_chute_bed(WIDTH, HEIGHT, DX, slope_deg);
    let mut field =
        AvalancheField::new(WIDTH, HEIGHT, &bed, DX, params, seed).expect("valid field");
    field.set_boundary(Boundary::PeriodicX);
    field
        .set_depth(&vec![DEPTH_M; WIDTH * HEIGHT])
        .expect("valid depth");
    if initial_speed != 0.0 {
        field
            .set_uniform_velocity(initial_speed, 0.0)
            .expect("valid initial velocity");
    }
    field
}

/// Closed-form acceleration `(u(t), x(t))` for a uniform Voellmy slab released
/// from rest on a slope with `tan θ > μ`.
fn accel_closed_form(t: f64, slope_rad: f64, mu: f64, xi: f64, h: f64) -> (f64, f64) {
    let a = GRAVITY * (slope_rad.sin() - mu * slope_rad.cos());
    let v_inf = voellmy_terminal_velocity(mu, xi, h, slope_rad);
    let tau = v_inf / a;
    let s = t / tau;
    (v_inf * s.tanh(), v_inf * tau * s.cosh().ln())
}

/// Deceleration parameters `(D, w)` on a gentle runout slope with `tan θ < μ`.
fn decel_scales(slope_rad: f64, mu: f64, xi: f64, h: f64) -> (f64, f64) {
    let net = mu * slope_rad.cos() - slope_rad.sin();
    (GRAVITY * net, (xi * h * net).sqrt())
}

/// Closed-form deceleration speed `u(t) = w tan(atan(u₀/w) - D t / w)` on a
/// runout slope with `tan θ < μ`.
fn decel_speed_closed_form(t: f64, u0: f64, slope_rad: f64, mu: f64, xi: f64, h: f64) -> f64 {
    let (d, w) = decel_scales(slope_rad, mu, xi, h);
    let t_stop = (w / d) * (u0 / w).atan();
    if t >= t_stop {
        0.0
    } else {
        w * ((u0 / w).atan() - d * t / w).tan()
    }
}

/// Closed-form stopping time `(w/D) atan(u₀/w)` and stopping distance
/// `(w²/2D) ln(1 + u₀²/w²)` for a uniform Voellmy slab on a runout slope.
fn decel_stopping_closed_form(u0: f64, slope_rad: f64, mu: f64, xi: f64, h: f64) -> (f64, f64) {
    let (d, w) = decel_scales(slope_rad, mu, xi, h);
    let ratio = u0 / w;
    (
        (w / d) * ratio.atan(),
        (w * w / (2.0 * d)) * (1.0 + ratio * ratio).ln(),
    )
}

fn step_slab_for(field: &mut AvalancheField, duration_s: f64) -> (f64, f64) {
    let steps = (duration_s / DT).round() as usize;
    let mut distance = 0.0;
    for _ in 0..steps {
        field.step(Seconds(DT));
        distance += field.mean_active_speed() * DT;
    }
    (field.mean_active_speed(), distance)
}

fn step_slab_to_rest(field: &mut AvalancheField, max_s: f64) -> (f64, f64) {
    let max_steps = (max_s / DT).round() as usize;
    let mut distance = 0.0;
    for step in 1..=max_steps {
        field.step(Seconds(DT));
        let speed = field.mean_active_speed();
        distance += speed * DT;
        if speed == 0.0 {
            return (step as f64 * DT, distance);
        }
    }
    panic!(
        "runout slab did not stop within {max_s} s (final speed {:.6} m/s)",
        field.mean_active_speed()
    );
}

fn measure_released_slab(t_s: f64, seed: u64) -> ((f64, f64), (f64, f64)) {
    let mut field = uniform_slab_field(ACCEL_SLOPE_DEG, ACCEL_MU, 0.0, seed);
    let actual = step_slab_for(&mut field, t_s);
    let analytic = accel_closed_form(t_s, ACCEL_SLOPE_DEG * DEG_TO_RAD, ACCEL_MU, XI, DEPTH_M);
    (actual, analytic)
}

fn verify_pinned_formula(analytic: f64, expected: f64) {
    let rel_diff = (analytic - expected).abs() / expected;
    assert!(
        rel_diff < 1.0e-4,
        "analytic formula {analytic:.6} drifted from plan target {expected:.6}"
    );
}

/// Uniform 2 m slab released from rest on a 30° chute (`μ = 0.20`, `ξ = 1000`)
/// reaches `v_∞ tanh(2/τ) = 6.27853 m/s` at `t = 2 s` within `±0.5%`.
#[test]
fn released_slab_speed_at_2_s_follows_tanh() {
    let ((actual, _), (analytic, _)) = measure_released_slab(2.0, 101);
    let expected = 6.27853;
    verify_pinned_formula(analytic, expected);
    let rel_err = (actual - expected).abs() / expected;
    assert!(
        rel_err <= 0.005,
        "u(2 s) = {actual:.5} m/s differed from {expected:.5} m/s by {:.3}% (> 0.5%)",
        rel_err * 100.0
    );
}

/// Uniform 2 m slab released from rest on a 30° chute (`μ = 0.20`, `ξ = 1000`)
/// reaches `v_∞ tanh(8/τ) = 19.5009 m/s` at `t = 8 s` within `±0.5%`.
#[test]
fn released_slab_speed_at_8_s_follows_tanh() {
    let ((actual, _), (analytic, _)) = measure_released_slab(8.0, 102);
    let expected = 19.5009;
    verify_pinned_formula(analytic, expected);
    let rel_err = (actual - expected).abs() / expected;
    assert!(
        rel_err <= 0.005,
        "u(8 s) = {actual:.5} m/s differed from {expected:.5} m/s by {:.3}% (> 0.5%)",
        rel_err * 100.0
    );
}

/// Uniform 2 m slab released from rest on a 30° chute (`μ = 0.20`, `ξ = 1000`)
/// reaches `v_∞ tanh(16/τ) = 24.6560 m/s` at `t = 16 s` within `±0.5%`.
#[test]
fn released_slab_speed_at_16_s_follows_tanh() {
    let ((actual, _), (analytic, _)) = measure_released_slab(16.0, 103);
    let expected = 24.6560;
    verify_pinned_formula(analytic, expected);
    let rel_err = (actual - expected).abs() / expected;
    assert!(
        rel_err <= 0.005,
        "u(16 s) = {actual:.5} m/s differed from {expected:.5} m/s by {:.3}% (> 0.5%)",
        rel_err * 100.0
    );
}

/// Integrated downslope travel of the released 30° chute slab at `t = 8 s`
/// matches `v_∞ τ ln cosh(8/τ) = 88.909 m` within `±0.5%`.
#[test]
fn released_slab_travel_at_8_s_follows_log_cosh() {
    let ((_, actual), (_, analytic)) = measure_released_slab(8.0, 104);
    let expected = 88.909;
    verify_pinned_formula(analytic, expected);
    let rel_err = (actual - expected).abs() / expected;
    assert!(
        rel_err <= 0.005,
        "x(8 s) = {actual:.4} m differed from {expected:.4} m by {:.3}% (> 0.5%)",
        rel_err * 100.0
    );
}

/// Uniform 2 m slab launched at `20 m/s` onto a 10° runout (`μ = 0.30`,
/// `ξ = 1000`) slows to `w tan(atan(u₀/w) - 5 D/w) = 9.05058 m/s` at `t = 5 s`
/// within `±0.5%`.
#[test]
fn runout_slab_speed_at_5_s_follows_tangent_law() {
    let mut field = uniform_slab_field(DECEL_SLOPE_DEG, DECEL_MU, RUNOUT_U0, 201);
    let (actual, _) = step_slab_for(&mut field, 5.0);
    let analytic = decel_speed_closed_form(
        5.0,
        RUNOUT_U0,
        DECEL_SLOPE_DEG * DEG_TO_RAD,
        DECEL_MU,
        XI,
        DEPTH_M,
    );
    let expected = 9.05058;
    verify_pinned_formula(analytic, expected);
    let rel_err = (actual - expected).abs() / expected;
    assert!(
        rel_err <= 0.005,
        "u(5 s) = {actual:.5} m/s differed from {expected:.5} m/s by {:.3}% (> 0.5%)",
        rel_err * 100.0
    );
}

/// Uniform 2 m slab launched at `20 m/s` onto a 10° runout (`μ = 0.30`,
/// `ξ = 1000`) arrests to exact zero speed at `(w/D) atan(u₀/w) = 11.8668 s`
/// within `±0.06 s` (versus 16.7 s for pure Coulomb friction).
#[test]
fn runout_slab_stops_at_voellmy_stopping_time() {
    let mut field = uniform_slab_field(DECEL_SLOPE_DEG, DECEL_MU, RUNOUT_U0, 202);
    let (actual, _) = step_slab_to_rest(&mut field, 20.0);
    let (analytic, _) = decel_stopping_closed_form(
        RUNOUT_U0,
        DECEL_SLOPE_DEG * DEG_TO_RAD,
        DECEL_MU,
        XI,
        DEPTH_M,
    );
    let expected = 11.8668;
    verify_pinned_formula(analytic, expected);
    let abs_err = (actual - expected).abs();
    assert!(
        abs_err <= 0.06,
        "t_stop = {actual:.4} s differed from {expected:.4} s by {abs_err:.4} s (> 0.06 s)"
    );
}

/// Uniform 2 m slab launched at `20 m/s` onto a 10° runout (`μ = 0.30`,
/// `ξ = 1000`) travels `(w²/2D) ln(1 + u₀²/w²) = 99.074 m` to rest within
/// `±0.5 m` (versus 167 m for pure Coulomb friction).
#[test]
fn runout_slab_stops_after_voellmy_stopping_distance() {
    let mut field = uniform_slab_field(DECEL_SLOPE_DEG, DECEL_MU, RUNOUT_U0, 203);
    let (_, actual) = step_slab_to_rest(&mut field, 20.0);
    let (_, analytic) = decel_stopping_closed_form(
        RUNOUT_U0,
        DECEL_SLOPE_DEG * DEG_TO_RAD,
        DECEL_MU,
        XI,
        DEPTH_M,
    );
    let expected = 99.074;
    verify_pinned_formula(analytic, expected);
    let abs_err = (actual - expected).abs();
    assert!(
        abs_err <= 0.5,
        "x_stop = {actual:.4} m differed from {expected:.4} m by {abs_err:.4} m (> 0.5 m)"
    );
}

fn max_accel_ode_residual(eps: f64) -> f64 {
    let accel_rad = ACCEL_SLOPE_DEG * DEG_TO_RAD;
    let a = GRAVITY * (accel_rad.sin() - ACCEL_MU * accel_rad.cos());
    let mut max_err = 0.0_f64;
    for t in [1.0, 2.0, 5.0, 8.0, 12.0, 16.0] {
        let (u, _) = accel_closed_form(t, accel_rad, ACCEL_MU, XI, DEPTH_M);
        let (u_p, x_p) = accel_closed_form(t + eps, accel_rad, ACCEL_MU, XI, DEPTH_M);
        let (u_m, x_m) = accel_closed_form(t - eps, accel_rad, ACCEL_MU, XI, DEPTH_M);
        let du_dt = (u_p - u_m) / (2.0 * eps);
        let dx_dt = (x_p - x_m) / (2.0 * eps);
        let rhs = a - GRAVITY * u * u / (XI * DEPTH_M);
        max_err = max_err.max((du_dt - rhs).abs()).max((dx_dt - u).abs());
    }
    max_err
}

fn max_decel_ode_residual(eps: f64) -> f64 {
    let decel_rad = DECEL_SLOPE_DEG * DEG_TO_RAD;
    let (d, _) = decel_scales(decel_rad, DECEL_MU, XI, DEPTH_M);
    let mut max_err = 0.0_f64;
    for t in [1.0, 3.0, 5.0, 8.0, 10.0, 11.5] {
        let u = decel_speed_closed_form(t, RUNOUT_U0, decel_rad, DECEL_MU, XI, DEPTH_M);
        let u_p = decel_speed_closed_form(t + eps, RUNOUT_U0, decel_rad, DECEL_MU, XI, DEPTH_M);
        let u_m = decel_speed_closed_form(t - eps, RUNOUT_U0, decel_rad, DECEL_MU, XI, DEPTH_M);
        let du_dt = (u_p - u_m) / (2.0 * eps);
        let rhs = -d - GRAVITY * u * u / (XI * DEPTH_M);
        max_err = max_err.max((du_dt - rhs).abs());
    }
    max_err
}

fn stopping_distance_simpson_residual(n: usize) -> f64 {
    let decel_rad = DECEL_SLOPE_DEG * DEG_TO_RAD;
    let (t_stop, x_stop) = decel_stopping_closed_form(RUNOUT_U0, decel_rad, DECEL_MU, XI, DEPTH_M);
    let h_t = t_stop / (n as f64);
    let mut integral = decel_speed_closed_form(0.0, RUNOUT_U0, decel_rad, DECEL_MU, XI, DEPTH_M);
    for k in 1..n {
        let w_k = if k % 2 == 0 { 2.0 } else { 4.0 };
        integral += w_k
            * decel_speed_closed_form(k as f64 * h_t, RUNOUT_U0, decel_rad, DECEL_MU, XI, DEPTH_M);
    }
    integral *= h_t / 3.0;
    (integral - x_stop).abs()
}

/// Central-difference derivatives of both closed-form helpers satisfy the
/// Voellmy ODE `du/dt = g(sin θ - μ cos θ) - g u²/(ξ h)` and `dx/dt = u` to
/// `≤ 1e-8`, guarding the test suite's own analytic formulas.
#[test]
fn voellmy_closed_forms_satisfy_the_ode() {
    let eps = 1.0e-5;
    let expected = 0.0;
    let max_residual = max_accel_ode_residual(eps)
        .max(max_decel_ode_residual(eps))
        .max(stopping_distance_simpson_residual(4000));
    assert!(
        (max_residual - expected).abs() <= 1.0e-8,
        "Voellmy closed-form ODE / integral residual {max_residual:.3e} exceeded 1e-8"
    );
}
