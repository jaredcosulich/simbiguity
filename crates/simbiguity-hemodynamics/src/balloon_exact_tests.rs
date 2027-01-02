use alloc::vec::Vec;
use core::f64::consts::PI;

use simbiguity_core::{Seconds, Simulation};
use simbiguity_math::float;

use crate::{Balloon, BalloonInput, BalloonParams, BalloonState};

const DT_S: f64 = 0.05;
const FLOW_STEP_X: f64 = 0.5;

/// Runs `Balloon::new()` under constant neural activity `u` from `t = 0` to
/// `t_end` at `dt = 0.05 s`, returning the initial state followed by each
/// stepped state.
fn step_response(u: f64, t_end: f64) -> Vec<BalloonState> {
    let mut sim = Balloon::new();
    sim.apply(BalloonInput::SetNeuralActivity(u));
    let steps = float::floor(t_end / DT_S + 0.5) as usize;
    let mut states = Vec::with_capacity(steps + 1);
    states.push(*sim.state());
    for _ in 0..steps {
        sim.try_step(Seconds(DT_S)).unwrap();
        states.push(*sim.state());
    }
    states
}

/// Neural activity `u = X * gamma / epsilon` driving steady flow `f_ss = 1 + X`.
fn steady_flow_activity(params: &BalloonParams, x: f64) -> f64 {
    x * params.gamma / params.neural_efficacy
}

/// Damped natural frequency `omega_d = sqrt(gamma - kappa^2 / 4)` of the linear
/// `(s, f)` flow subsystem.
fn damped_frequency(params: &BalloonParams) -> f64 {
    float::sqrt(params.gamma - 0.25 * params.kappa * params.kappa)
}

/// Locates the first local maximum of `flow` in `states` using three-point
/// parabolic interpolation around the discrete peak sample, returning
/// `(t_peak_s, f_peak)`.
fn first_flow_peak_parabolic(states: &[BalloonState]) -> (f64, f64) {
    let peak_idx = (1..states.len() - 1)
        .find(|&i| states[i].flow >= states[i - 1].flow && states[i].flow > states[i + 1].flow)
        .expect("step response should exhibit a first flow maximum");

    let y_m = states[peak_idx - 1].flow;
    let y_0 = states[peak_idx].flow;
    let y_p = states[peak_idx + 1].flow;
    let denom = y_m - 2.0 * y_0 + y_p;
    assert!(denom < 0.0, "parabolic vertex must be a concave maximum");

    let offset_steps = (y_m - y_p) / (2.0 * denom);
    let t_peak = states[peak_idx].time_s + offset_steps * DT_S;
    let f_peak = y_0 - (y_m - y_p) * (y_m - y_p) / (8.0 * denom);
    (t_peak, f_peak)
}

/// Closed-form damped-oscillator blood flow `f(t)` for a constant step
/// `epsilon * u = gamma * x` starting from rest `(s = 0, f = 1)`.
fn closed_form_flow_step(params: &BalloonParams, x: f64, t: f64) -> f64 {
    let omega_d = damped_frequency(params);
    let (sin_wt, cos_wt) = float::sin_cos(omega_d * t);
    let decay = float::exp(-0.5 * params.kappa * t);
    1.0 + x * (1.0 - decay * (cos_wt + (params.kappa / (2.0 * omega_d)) * sin_wt))
}

/// Closed-form `(t_peak_s, f_peak)` of the first blood-flow maximum under a
/// constant step `epsilon * u = gamma * x`.
fn closed_form_first_flow_peak(params: &BalloonParams, x: f64) -> (f64, f64) {
    let omega_d = damped_frequency(params);
    let t_peak = PI / omega_d;
    let overshoot = float::exp(-params.kappa * PI / (2.0 * omega_d));
    let f_peak = 1.0 + x * (1.0 + overshoot);
    (t_peak, f_peak)
}

/// Closed-form steady `(v_ss, q_ss)` for sustained normalised flow `f_ss`.
fn closed_form_steady_vq(params: &BalloonParams, f_ss: f64) -> (f64, f64) {
    let v_ss = float::powf(f_ss, params.alpha);
    let extraction = 1.0 - float::powf(1.0 - params.e0, 1.0 / f_ss);
    let q_ss = v_ss * extraction / params.e0;
    (v_ss, q_ss)
}

/// Closed-form Stephan et al. (2007) steady BOLD signal at sustained flow `f_ss`.
fn closed_form_steady_bold(params: &BalloonParams, f_ss: f64) -> f64 {
    let (v_ss, q_ss) = closed_form_steady_vq(params, f_ss);
    let (k1, k2, k3) = params.bold_coefficients();
    params.resting_volume_fraction
        * (k1 * (1.0 - q_ss) + k2 * (1.0 - q_ss / v_ss) + k3 * (1.0 - v_ss))
}

/// Verifies closed-form flow, peak, steady-state BOLD, and parabolic peak helpers on boundary and analytic cases.
#[test]
fn balloon_closed_form_helpers_boundary_cases() {
    let params = BalloonParams::friston_3t();

    // At t = 0 or zero step x = 0, flow stays at resting baseline 1.0.
    assert!((closed_form_flow_step(&params, FLOW_STEP_X, 0.0) - 1.0).abs() <= 1e-12);
    assert!((closed_form_flow_step(&params, 0.0, 2.0) - 1.0).abs() <= 1e-12);

    // Zero step peak equals resting baseline 1.0 at t = pi / omega_d.
    let (t_peak_0, f_peak_0) = closed_form_first_flow_peak(&params, 0.0);
    assert!((t_peak_0 - PI / damped_frequency(&params)).abs() <= 1e-12);
    assert!((f_peak_0 - 1.0).abs() <= 1e-12);

    // Flow at t_peak equals f_peak identically.
    let (t_peak, f_peak) = closed_form_first_flow_peak(&params, FLOW_STEP_X);
    assert!((closed_form_flow_step(&params, FLOW_STEP_X, t_peak) - f_peak).abs() <= 1e-12);

    // Resting flow f_ss = 1.0 gives v = q = 1.0 and BOLD = 0.0.
    let (v_rest, q_rest) = closed_form_steady_vq(&params, 1.0);
    assert!((v_rest - 1.0).abs() <= 1e-12);
    assert!((q_rest - 1.0).abs() <= 1e-12);
    assert!(closed_form_steady_bold(&params, 1.0).abs() <= 1e-12);

    // Parabolic vertex recovers an exact quadratic peak off the sample grid.
    let true_t = 0.115;
    let true_f = 1.75;
    let synthetic: Vec<BalloonState> = (0..=5)
        .map(|i| {
            let t = i as f64 * DT_S;
            BalloonState {
                time_s: t,
                flow: true_f - 4.0 * (t - true_t) * (t - true_t),
                ..BalloonState::resting()
            }
        })
        .collect();
    let (rec_t, rec_f) = first_flow_peak_parabolic(&synthetic);
    assert!((rec_t - true_t).abs() <= 1e-12);
    assert!((rec_f - true_f).abs() <= 1e-12);
}

/// Verifies blood flow at t = 2.0 s under sustained 1.5x flow drive matches the exact damped-oscillator closed form (1.245120 ± 1e-5).
#[test]
fn balloon_flow_at_two_seconds_matches_damped_oscillator() {
    let params = BalloonParams::friston_3t();
    let u = steady_flow_activity(&params, FLOW_STEP_X);
    let states = step_response(u, 2.0);
    let st = states.last().unwrap();
    assert!(
        (st.time_s - 2.0).abs() <= 1e-12,
        "expected sample at t = 2.0 s, got {:.6} s",
        st.time_s
    );

    let exact_f = closed_form_flow_step(&params, FLOW_STEP_X, 2.0);
    let expected = 1.245120;
    assert!(
        (exact_f - expected).abs() <= 1e-6,
        "closed-form f(2 s) expected {expected:.6}, got {exact_f:.7}"
    );
    assert!(
        (st.flow - exact_f).abs() <= 1e-5,
        "simulated f(2 s) expected {exact_f:.7} ± 1e-5, got {:.7}",
        st.flow
    );
    assert!(
        (st.flow - expected).abs() <= 1e-5,
        "simulated f(2 s) expected {expected:.6} ± 1e-5, got {:.7}",
        st.flow
    );
}

/// Verifies the first blood flow maximum occurs at pi / omega_d = 5.69437 s (± 0.01 s) via three-point parabolic peak interpolation.
#[test]
fn balloon_flow_peaks_at_pi_over_omega_d() {
    let params = BalloonParams::friston_3t();
    let u = steady_flow_activity(&params, FLOW_STEP_X);
    let states = step_response(u, 12.0);
    let (t_peak, _) = first_flow_peak_parabolic(&states);

    let (exact_t_peak, _) = closed_form_first_flow_peak(&params, FLOW_STEP_X);
    let expected_t_peak = 5.69437;
    assert!(
        (exact_t_peak - expected_t_peak).abs() <= 1e-5,
        "closed-form pi/omega_d expected {expected_t_peak:.5} s, got {exact_t_peak:.6} s"
    );
    assert!(
        (t_peak - exact_t_peak).abs() <= 0.01,
        "simulated flow peak time expected {exact_t_peak:.6} s ± 0.01 s, got {t_peak:.6} s"
    );
    assert!(
        (t_peak - expected_t_peak).abs() <= 0.01,
        "simulated flow peak time expected {expected_t_peak:.5} s ± 0.01 s, got {t_peak:.6} s"
    );
}

/// Verifies the first blood flow maximum overshoots to 1 + X * (1 + exp(-kappa * pi / (2 * omega_d))) = 1.578566 (± 1e-4).
#[test]
fn balloon_flow_peak_overshoots_by_exp_minus_kappa_pi_over_two_omega_d() {
    let params = BalloonParams::friston_3t();
    let u = steady_flow_activity(&params, FLOW_STEP_X);
    let states = step_response(u, 12.0);
    let (_, f_peak) = first_flow_peak_parabolic(&states);

    let (_, exact_f_peak) = closed_form_first_flow_peak(&params, FLOW_STEP_X);
    let expected_f_peak = 1.578566;
    assert!(
        (exact_f_peak - expected_f_peak).abs() <= 1e-6,
        "closed-form flow peak expected {expected_f_peak:.6}, got {exact_f_peak:.7}"
    );
    assert!(
        (f_peak - exact_f_peak).abs() <= 1e-4,
        "simulated flow peak expected {exact_f_peak:.7} ± 1e-4, got {f_peak:.7}"
    );
    assert!(
        (f_peak - expected_f_peak).abs() <= 1e-4,
        "simulated flow peak expected {expected_f_peak:.6} ± 1e-4, got {f_peak:.7}"
    );
}

/// Verifies steady deoxyhaemoglobin q after 120 s under sustained 1.5x flow matches the closed form f^alpha * E(f) / E0 = 0.810218 (± 1e-5).
#[test]
fn balloon_steady_deoxyhaemoglobin_matches_closed_form() {
    let params = BalloonParams::friston_3t();
    let u = steady_flow_activity(&params, FLOW_STEP_X);
    let states = step_response(u, 120.0);
    let st = states.last().unwrap();

    let f_ss = 1.0 + FLOW_STEP_X;
    let (_, exact_q) = closed_form_steady_vq(&params, f_ss);
    let expected_q = 0.810218;
    assert!(
        (exact_q - expected_q).abs() <= 1e-6,
        "closed-form q_ss expected {expected_q:.6}, got {exact_q:.7}"
    );
    assert!(
        (st.deoxy_hb - exact_q).abs() <= 1e-5,
        "simulated q(120 s) expected {exact_q:.7} ± 1e-5, got {:.7}",
        st.deoxy_hb
    );
    assert!(
        (st.deoxy_hb - expected_q).abs() <= 1e-5,
        "simulated q(120 s) expected {expected_q:.6} ± 1e-5, got {:.7}",
        st.deoxy_hb
    );
}

/// Verifies steady 3 T BOLD signal after 120 s under sustained 1.5x flow matches Stephan et al. (2007) closed form 0.0255359 (± 1e-6).
#[test]
fn balloon_steady_bold_at_3t_matches_stephan() {
    let params = BalloonParams::friston_3t();
    let u = steady_flow_activity(&params, FLOW_STEP_X);
    let states = step_response(u, 120.0);
    let st = states.last().unwrap();

    let f_ss = 1.0 + FLOW_STEP_X;
    let exact_bold = closed_form_steady_bold(&params, f_ss);
    let expected_bold = 0.0255359;
    assert!(
        (exact_bold - expected_bold).abs() <= 1e-7,
        "closed-form BOLD_ss expected {expected_bold:.7}, got {exact_bold:.8}"
    );
    assert!(
        (st.bold - exact_bold).abs() <= 1e-6,
        "simulated BOLD(120 s) expected {exact_bold:.8} ± 1e-6, got {:.8}",
        st.bold
    );
    assert!(
        (st.bold - expected_bold).abs() <= 1e-6,
        "simulated BOLD(120 s) expected {expected_bold:.7} ± 1e-6, got {:.8}",
        st.bold
    );
}
