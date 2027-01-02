//! Underdamped series-RLC step-response acceptance tests.
//!
//! A 10 V battery driving 20 Ω, 10 mH and 10 µF in series has:
//! - damping rate α = R / (2L) = 1000 s⁻¹
//! - natural frequency ω₀ = 1 / √(LC) = 1000√10 rad/s
//! - damped frequency ω_d = √(ω₀² − α²) = 3000 rad/s
//!
//! Every expected value below is computed directly from α and ω_d.

use core::f64::consts::PI;

use simbiguity_circuits::{Circuit, CircuitInput, CircuitSim, ComponentId, Integrator};
use simbiguity_core::{Seconds, Simulation};

const V_SOURCE: f64 = 10.0;
const R_OHMS: f64 = 20.0;
const L_HENRIES: f64 = 10e-3;
const C_FARADS: f64 = 10e-6;

fn alpha() -> f64 {
    R_OHMS / (2.0 * L_HENRIES)
}

fn omega_d() -> f64 {
    let a = alpha();
    let omega_0_sq = 1.0 / (L_HENRIES * C_FARADS);
    (omega_0_sq - a * a).sqrt()
}

/// Closed-form capacitor voltage v_C(t) for the zero-initial-state series RLC step.
fn exact_vc(t: f64) -> f64 {
    let a = alpha();
    let wd = omega_d();
    V_SOURCE * (1.0 - (-a * t).exp() * ((wd * t).cos() + (a / wd) * (wd * t).sin()))
}

/// Closed-form loop current i(t) for the zero-initial-state series RLC step.
fn exact_current(t: f64) -> f64 {
    let a = alpha();
    let wd = omega_d();
    (V_SOURCE / (wd * L_HENRIES)) * (-a * t).exp() * (wd * t).sin()
}

/// Builds the 10 V -> 20 Ω -> 10 mH -> 10 µF series loop with the chosen integrator.
fn series_rlc(integrator: Integrator) -> (CircuitSim, ComponentId, ComponentId) {
    let mut c = Circuit::new();
    let (v_pos, after_r, after_l, gnd) = (c.node(), c.node(), c.node(), c.node());
    c.set_ground(gnd);
    c.add_battery(v_pos, gnd, V_SOURCE);
    c.add_resistor(v_pos, after_r, R_OHMS);
    let ind = c.add_inductor(after_r, after_l, L_HENRIES);
    let cap = c.add_capacitor(after_l, gnd, C_FARADS);
    let sim = CircuitSim::new(c).with_integrator(integrator);
    (sim, cap, ind)
}

/// Steps `sim` for `steps` steps of `dt` seconds, returning `(t, v_c, i_l)` per step.
fn run_trace(
    sim: &mut CircuitSim,
    cap: ComponentId,
    ind: ComponentId,
    dt: f64,
    steps: usize,
) -> Vec<(f64, f64, f64)> {
    let mut trace = Vec::with_capacity(steps);
    for _ in 0..steps {
        sim.step(Seconds(dt));
        let sol = sim.state().solution().expect("series RLC should solve");
        let vc = sol.voltage_across(cap).expect("capacitor voltage");
        let il = sol.current(ind);
        trace.push((sim.time().0, vc, il));
    }
    trace
}

/// The capacitor overshoots the 10 V battery to the exact first-peak value
/// V·(1 + e^(−απ/ω_d)) = 10·(1 + e^(−π/3)) ≈ 13.5092 V.
#[test]
fn series_rlc_capacitor_overshoots_to_the_exact_peak() {
    let (mut sim, cap, ind) = series_rlc(Integrator::Trapezoidal);
    let trace = run_trace(&mut sim, cap, ind, 1e-6, 3_000);
    let max_vc = trace
        .iter()
        .map(|&(_, vc, _)| vc)
        .fold(f64::NEG_INFINITY, f64::max);
    let expected = V_SOURCE * (1.0 + (-alpha() * PI / omega_d()).exp());
    assert!((expected - 13.5092).abs() < 1e-4);
    assert!(
        (max_vc - expected).abs() <= 1e-3,
        "peak v_C = {max_vc:.6} V, expected {expected:.6} V (±1e-3 V)"
    );
}

/// The first capacitor voltage peak arrives at t_p = π / ω_d = π/3 ms ≈ 1.04720 ms.
#[test]
#[allow(clippy::approx_constant)]
fn series_rlc_peak_arrives_at_pi_over_omega_d() {
    let (mut sim, cap, ind) = series_rlc(Integrator::Trapezoidal);
    let trace = run_trace(&mut sim, cap, ind, 1e-6, 3_000);
    let &(t_peak, _, _) = trace
        .iter()
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .expect("non-empty trace");
    let expected_t = PI / omega_d();
    assert!((expected_t * 1e3 - 1.04720).abs() < 1e-4);
    assert!(
        (t_peak - expected_t).abs() <= 2e-6,
        "peak time = {t_peak:.6} s, expected {expected_t:.6} s (±2 µs)"
    );
}

/// After the first peak at t_p, the capacitor rings back down to the exact
/// first undershoot V·(1 − e^(−2απ/ω_d)) = 10·(1 − e^(−2π/3)) ≈ 8.76855 V.
#[test]
fn series_rlc_first_undershoot_matches_the_exact_minimum() {
    let (mut sim, cap, ind) = series_rlc(Integrator::Trapezoidal);
    let trace = run_trace(&mut sim, cap, ind, 1e-6, 3_000);
    let t_peak = PI / omega_d();
    let min_vc = trace
        .iter()
        .filter(|&&(t, _, _)| t > t_peak)
        .map(|&(_, vc, _)| vc)
        .fold(f64::INFINITY, f64::min);
    let expected = V_SOURCE * (1.0 - (-2.0 * alpha() * PI / omega_d()).exp());
    assert!((expected - 8.76855).abs() < 1e-4);
    assert!(
        (min_vc - expected).abs() <= 1e-3,
        "undershoot v_C = {min_vc:.6} V, expected {expected:.6} V (±1e-3 V)"
    );
}

/// The inductor/loop current peaks at t_i = atan(ω_d / α) / ω_d ≈ 0.416349 ms
/// with value (V / (ω_d L))·e^(−α t_i)·sin(ω_d t_i) ≈ 0.208537 A.
#[test]
fn series_rlc_current_peaks_at_the_exact_value_and_time() {
    let (mut sim, cap, ind) = series_rlc(Integrator::Trapezoidal);
    let trace = run_trace(&mut sim, cap, ind, 1e-6, 3_000);
    let &(t_peak, _, max_i) = trace
        .iter()
        .max_by(|a, b| a.2.total_cmp(&b.2))
        .expect("non-empty trace");
    let expected_t = (omega_d() / alpha()).atan() / omega_d();
    let expected_i = exact_current(expected_t);
    assert!((expected_i - 0.208537).abs() < 1e-5);
    assert!((expected_t * 1e3 - 0.416349).abs() < 1e-5);
    assert!(
        (max_i - expected_i).abs() <= 1e-4,
        "peak current = {max_i:.6} A, expected {expected_i:.6} A (±1e-4 A)"
    );
    assert!(
        (t_peak - expected_t).abs() <= 2e-6,
        "current peak time = {t_peak:.6} s, expected {expected_t:.6} s (±2 µs)"
    );
}

/// Across the entire 0–3 ms window at dt = 1 µs, the simulated capacitor
/// voltage stays within 1 mV of the closed-form solution at every sample.
#[test]
fn series_rlc_tracks_the_closed_form_throughout() {
    let (mut sim, cap, ind) = series_rlc(Integrator::Trapezoidal);
    let trace = run_trace(&mut sim, cap, ind, 1e-6, 3_000);
    let max_err = trace
        .iter()
        .map(|&(t, vc, _)| (vc - exact_vc(t)).abs())
        .fold(0.0_f64, f64::max);
    assert!(
        max_err <= 1e-3,
        "max |v_C(sim) - v_C(exact)| = {max_err:.6e} V, expected <= 1e-3 V"
    );
}

/// After 20 ms (20 damping time constants 1/α), ringing has decayed and the
/// capacitor settles onto the 10 V battery voltage within 0.1 mV.
#[test]
fn series_rlc_settles_on_the_battery_voltage() {
    let (mut sim, cap, ind) = series_rlc(Integrator::Trapezoidal);
    let trace = run_trace(&mut sim, cap, ind, 1e-5, 2_000);
    let &(_, final_vc, _) = trace.last().expect("non-empty trace");
    assert_eq!(V_SOURCE, 10.0);
    assert!(
        (final_vc - 10.0).abs() <= 1e-4,
        "v_C(20 ms) = {final_vc:.6} V, expected 10.0000 V (±1e-4 V)"
    );
}

/// Backward Euler adds numerical damping: at dt = 10 µs its capacitor peak
/// lands near 13.331 V, visibly understating the exact 13.5092 V overshoot.
#[test]
fn backward_euler_understates_the_overshoot() {
    let (mut sim, cap, ind) = series_rlc(Integrator::BackwardEuler);
    let trace = run_trace(&mut sim, cap, ind, 1e-5, 300);
    let max_vc = trace
        .iter()
        .map(|&(_, vc, _)| vc)
        .fold(f64::NEG_INFINITY, f64::max);
    let exact_peak = V_SOURCE * (1.0 + (-alpha() * PI / omega_d()).exp());
    assert!(
        (max_vc - 13.331).abs() <= 0.01,
        "Backward Euler peak = {max_vc:.4} V, expected 13.331 V (±0.01 V)"
    );
    assert!(
        exact_peak - max_vc > 0.15,
        "expected Backward Euler peak {max_vc:.4} V to sit visibly below exact {exact_peak:.4} V"
    );
}

/// Switching the battery into the RLC loop via a switch at t > 0 re-seeds
/// the trapezoidal derivatives at the switching instant and still tracks the
/// exact closed-form overshoot after the switch closes.
#[test]
fn switched_in_series_rlc_matches_closed_form_after_switch_closes() {
    let mut c = Circuit::new();
    let (v_pos, after_sw, after_r, after_l, gnd) =
        (c.node(), c.node(), c.node(), c.node(), c.node());
    c.set_ground(gnd);
    c.add_battery(v_pos, gnd, V_SOURCE);
    let sw = c.add_switch(v_pos, after_sw, false);
    c.add_resistor(after_sw, after_r, R_OHMS);
    let ind = c.add_inductor(after_r, after_l, L_HENRIES);
    let cap = c.add_capacitor(after_l, gnd, C_FARADS);

    let mut sim = CircuitSim::new(c).with_integrator(Integrator::Trapezoidal);
    // Idle with the switch open for 0.1 ms.
    for _ in 0..100 {
        sim.step(Seconds(1e-6));
    }
    let t_close = sim.time().0;
    sim.apply(CircuitInput::SetSwitch(sw, true));

    let trace = run_trace(&mut sim, cap, ind, 1e-6, 3_000);
    let max_err = trace
        .iter()
        .map(|&(t, vc, _)| (vc - exact_vc(t - t_close)).abs())
        .fold(0.0_f64, f64::max);
    assert!(
        max_err <= 1e-3,
        "switched-in max |v_C - exact| = {max_err:.6e} V, expected <= 1e-3 V"
    );
}
