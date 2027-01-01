//! Bounce-diagram validation for a 200-section, 50-ohm lumped LC transmission
//! line (`L = 250 nH`, `C = 100 pF` per section; `Z0 = 50 Ω`, `T = 1 µs`).

use simbiguity_circuits::{Circuit, CircuitSim, Integrator, NodeId, SolverKind};
use simbiguity_core::{Seconds, Simulation};

const N_SECTIONS: usize = 200;
const L_PER_SECTION: f64 = 250e-9;
const C_PER_SECTION: f64 = 100e-12;
const Z0: f64 = 50.0;
const ONE_WAY_DELAY: f64 = 1e-6;
const DT: f64 = 0.5e-9;

/// Reflection coefficient `(r - z0) / (r + z0)`, with `r = ∞` returning `+1.0`.
fn reflection_coeff(r: f64, z0: f64) -> f64 {
    if r.is_infinite() {
        1.0
    } else {
        (r - z0) / (r + z0)
    }
}

/// Computes the first `n` exact bounce-diagram plateau voltages `(source, load)`
/// for a lossless transmission line of characteristic impedance `z0` driven by a
/// step `v_s` through source resistance `r_s` into load resistance `r_l`.
///
/// - `source[k]` is the source-end plateau over `2k·T < t < (2k + 2)·T`.
/// - `load[k]` is the load-end plateau over `(2k + 1)·T < t < (2k + 3)·T`.
fn bounce_plateaus(v_s: f64, r_s: f64, r_l: f64, z0: f64, n: usize) -> (Vec<f64>, Vec<f64>) {
    let gamma_s = reflection_coeff(r_s, z0);
    let gamma_l = reflection_coeff(r_l, z0);
    let v1 = v_s * z0 / (r_s + z0);

    let mut source = Vec::with_capacity(n);
    let mut load = Vec::with_capacity(n);
    let mut v_src = 0.0;
    let mut v_ld = 0.0;
    let mut forward = v1;

    for _ in 0..n {
        v_src += forward;
        source.push(v_src);

        let reflected = forward * gamma_l;
        v_ld += forward + reflected;
        load.push(v_ld);

        v_src += reflected;
        forward = reflected * gamma_s;
    }

    (source, load)
}

/// Builds an `n`-section LC ladder driven by a 1 V step source through `r_s`
/// and terminated by `r_l` (`f64::INFINITY` for open, `0.0` for short).
///
/// Returns `(circuit, source_end, load_end)`.
fn ladder_line(n: usize, l: f64, c_farads: f64, r_s: f64, r_l: f64) -> (Circuit, NodeId, NodeId) {
    let mut circuit = Circuit::new();
    circuit.set_solver(SolverKind::Sparse);

    let ground = circuit.node();
    circuit.set_ground(ground);

    let source_battery_pos = circuit.node();
    circuit.add_battery(source_battery_pos, ground, 1.0);

    let mut nodes = Vec::with_capacity(n + 1);
    for _ in 0..=n {
        nodes.push(circuit.node());
    }

    if r_s == 0.0 {
        circuit.connect(source_battery_pos, nodes[0]);
    } else {
        circuit.add_resistor(source_battery_pos, nodes[0], r_s);
    }

    for i in 0..n {
        circuit.add_inductor(nodes[i], nodes[i + 1], l);
        circuit.add_capacitor(nodes[i + 1], ground, c_farads);
    }

    let load_end = nodes[n];
    if r_l == 0.0 {
        circuit.connect(load_end, ground);
    } else if r_l.is_finite() {
        circuit.add_resistor(load_end, ground, r_l);
    }

    (circuit, nodes[0], load_end)
}

/// Simulates the 200-section, 50-ohm ladder under trapezoidal integration for
/// `total_time` seconds with step `dt`, returning `(t, v_source, v_load)` tuples.
fn simulate_line(r_s: f64, r_l: f64, total_time: f64, dt: f64) -> Vec<(f64, f64, f64)> {
    let (circuit, source_end, load_end) =
        ladder_line(N_SECTIONS, L_PER_SECTION, C_PER_SECTION, r_s, r_l);
    let mut sim = CircuitSim::new(circuit).with_integrator(Integrator::Trapezoidal);

    let steps = (total_time / dt).round() as usize;
    let mut trace = Vec::with_capacity(steps);
    for _ in 0..steps {
        sim.step(Seconds(dt));
        let sol = sim.state().solution().expect("ladder step must solve");
        let v_src = sol.node_voltage(source_end).unwrap_or(0.0);
        let v_ld = sol.node_voltage(load_end).unwrap_or(0.0);
        trace.push((sim.time().0, v_src, v_ld));
    }
    trace
}

/// Arithmetic mean of `select(sample)` over samples with `t_start <= t <= t_end`.
fn window_mean(
    trace: &[(f64, f64, f64)],
    t_start: f64,
    t_end: f64,
    select: impl Fn(&(f64, f64, f64)) -> f64,
) -> f64 {
    let mut sum = 0.0;
    let mut count = 0usize;
    for sample in trace {
        if sample.0 >= t_start && sample.0 <= t_end {
            sum += select(sample);
            count += 1;
        }
    }
    assert!(count > 0, "no samples in [{t_start}, {t_end}]");
    sum / count as f64
}

/// Linearly interpolated time of the first rising crossing of `threshold`.
fn first_rising_crossing(
    trace: &[(f64, f64, f64)],
    threshold: f64,
    select: impl Fn(&(f64, f64, f64)) -> f64,
) -> Option<f64> {
    trace.windows(2).find_map(|w| {
        let v0 = select(&w[0]);
        let v1 = select(&w[1]);
        if v0 < threshold && v1 >= threshold {
            let frac = (threshold - v0) / (v1 - v0);
            Some(w[0].0 + frac * (w[1].0 - w[0].0))
        } else {
            None
        }
    })
}

fn assert_within_rel(label: &str, measured: f64, expected: f64, rel_tol: f64) {
    let rel_err = (measured - expected).abs() / expected.abs();
    assert!(
        rel_err <= rel_tol,
        "{label}: measured {measured:.6} V, expected {expected:.6} V (rel err {:.4}% > {:.4}%)",
        rel_err * 100.0,
        rel_tol * 100.0
    );
}

/// Unit tests for the pure bounce-diagram reference: matched load produces one
/// step, open load doubles the incident step, shorted load holds zero at the
/// load, and the mismatched 25 Ω / 150 Ω case reproduces the textbook staircase.
#[test]
fn bounce_plateaus_reference_cases() {
    let (m_src, m_ld) = bounce_plateaus(1.0, 50.0, 50.0, 50.0, 4);
    for k in 0..4 {
        assert!((m_src[k] - 0.5).abs() < 1e-12);
        assert!((m_ld[k] - 0.5).abs() < 1e-12);
    }

    let (o_src, o_ld) = bounce_plateaus(1.0, 50.0, f64::INFINITY, 50.0, 4);
    assert!((o_src[0] - 0.5).abs() < 1e-12);
    assert!((o_src[1] - 1.0).abs() < 1e-12);
    for &v in &o_ld {
        assert!((v - 1.0).abs() < 1e-12);
    }

    let (s_src, s_ld) = bounce_plateaus(1.0, 50.0, 0.0, 50.0, 4);
    assert!((s_src[0] - 0.5).abs() < 1e-12);
    assert!(s_src[1].abs() < 1e-12);
    for &v in &s_ld {
        assert!(v.abs() < 1e-12);
    }

    let (src, ld) = bounce_plateaus(1.0, 25.0, 150.0, 50.0, 4);
    assert!((src[0] - 2.0 / 3.0).abs() < 1e-12);
    assert!((src[1] - 8.0 / 9.0).abs() < 1e-12);
    assert!((src[2] - 23.0 / 27.0).abs() < 1e-12);
    assert!((ld[0] - 1.0).abs() < 1e-12);
    assert!((ld[1] - 5.0 / 6.0).abs() < 1e-12);
    assert!((ld[2] - 31.0 / 36.0).abs() < 1e-12);
}

/// Matched 50 Ω source and 50 Ω load: load reaches 0.5000 V (±0.5%) with no reflection.
#[test]
fn matched_line_has_no_reflection() {
    let (_, expected_load) = bounce_plateaus(1.0, 50.0, 50.0, Z0, 2);
    let expected = 0.5000;
    assert!((expected_load[0] - expected).abs() < 1e-12);
    let trace = simulate_line(50.0, 50.0, 4.0 * ONE_WAY_DELAY, DT);
    let measured = window_mean(&trace, 1.5 * ONE_WAY_DELAY, 4.0 * ONE_WAY_DELAY, |s| s.2);
    assert_within_rel("matched load plateau", measured, expected, 0.005);
}

/// Open-circuited 50 Ω line driven through 50 Ω: far end doubles the 0.5 V
/// incident wave to 1.0000 V (±1%) after one-way delay `T`.
#[test]
fn open_line_doubles_the_incident_step() {
    let (_, expected_load) = bounce_plateaus(1.0, 50.0, f64::INFINITY, Z0, 2);
    let trace = simulate_line(50.0, f64::INFINITY, 2.5 * ONE_WAY_DELAY, DT);
    let measured = window_mean(&trace, 1.5 * ONE_WAY_DELAY, 2.5 * ONE_WAY_DELAY, |s| s.2);
    assert_within_rel("open load plateau", measured, expected_load[0], 0.01);
}

/// Mismatched line (`R_S = 25 Ω`, `R_L = 150 Ω`): first load plateau is
/// `V_1 (1 + Γ_L) = 1.0000 V` (±1%) over `1.5T .. 2.5T`.
#[test]
fn mismatched_line_load_first_plateau() {
    let (_, expected_load) = bounce_plateaus(1.0, 25.0, 150.0, Z0, 3);
    let trace = simulate_line(25.0, 150.0, 2.5 * ONE_WAY_DELAY, DT);
    let measured = window_mean(&trace, 1.5 * ONE_WAY_DELAY, 2.5 * ONE_WAY_DELAY, |s| s.2);
    assert_within_rel(
        "mismatched load plateau 1",
        measured,
        expected_load[0],
        0.01,
    );
}

/// Mismatched line (`R_S = 25 Ω`, `R_L = 150 Ω`): second load plateau drops to
/// `0.8333 V` (±1%) over `3.5T .. 4.5T`.
#[test]
fn mismatched_line_load_second_plateau() {
    let (_, expected_load) = bounce_plateaus(1.0, 25.0, 150.0, Z0, 3);
    let expected = 0.8333;
    assert!((expected_load[1] - expected).abs() < 1e-4);
    let trace = simulate_line(25.0, 150.0, 4.5 * ONE_WAY_DELAY, DT);
    let measured = window_mean(&trace, 3.5 * ONE_WAY_DELAY, 4.5 * ONE_WAY_DELAY, |s| s.2);
    assert_within_rel("mismatched load plateau 2", measured, expected, 0.01);
}

/// Mismatched line (`R_S = 25 Ω`, `R_L = 150 Ω`): third load plateau rebounds
/// to `0.8611 V` (±1%) over `5.5T .. 6.5T`.
#[test]
fn mismatched_line_load_third_plateau() {
    let (_, expected_load) = bounce_plateaus(1.0, 25.0, 150.0, Z0, 3);
    let expected = 0.8611;
    assert!((expected_load[2] - expected).abs() < 1e-4);
    let trace = simulate_line(25.0, 150.0, 6.5 * ONE_WAY_DELAY, DT);
    let measured = window_mean(&trace, 5.5 * ONE_WAY_DELAY, 6.5 * ONE_WAY_DELAY, |s| s.2);
    assert_within_rel("mismatched load plateau 3", measured, expected, 0.01);
}

/// Mismatched line (`R_S = 25 Ω`, `R_L = 150 Ω`): source-end plateaus step
/// `0.6667 V → 0.8889 V → 0.8519 V` (±1%) over `0.5T..1.5T`, `2.5T..3.5T`, and
/// `4.5T..5.5T`.
#[test]
fn mismatched_line_source_end_plateaus() {
    let (expected_src, _) = bounce_plateaus(1.0, 25.0, 150.0, Z0, 3);
    let expected = [0.6667, 0.8889, 0.8519];
    for (calc, lit) in expected_src.iter().zip(expected.iter()) {
        assert!((calc - lit).abs() < 1e-4);
    }
    let trace = simulate_line(25.0, 150.0, 5.5 * ONE_WAY_DELAY, DT);

    let p0 = window_mean(&trace, 0.5 * ONE_WAY_DELAY, 1.5 * ONE_WAY_DELAY, |s| s.1);
    let p1 = window_mean(&trace, 2.5 * ONE_WAY_DELAY, 3.5 * ONE_WAY_DELAY, |s| s.1);
    let p2 = window_mean(&trace, 4.5 * ONE_WAY_DELAY, 5.5 * ONE_WAY_DELAY, |s| s.1);

    assert_within_rel("source plateau 1", p0, expected[0], 0.01);
    assert_within_rel("source plateau 2", p1, expected[1], 0.01);
    assert_within_rel("source plateau 3", p2, expected[2], 0.01);
}

/// Mismatched line (`R_S = 25 Ω`, `R_L = 150 Ω`): after `40T` the reflections
/// have died out and the load settles to the DC divider `150 / 175 = 0.85714 V`
/// (±0.2%).
#[test]
fn mismatched_line_settles_to_divider() {
    let expected_dc: f64 = 0.85714;
    assert!(((150.0 / (25.0 + 150.0)) - expected_dc).abs() < 1e-5);
    let trace = simulate_line(25.0, 150.0, 41.0 * ONE_WAY_DELAY, DT);
    let measured = window_mean(&trace, 40.0 * ONE_WAY_DELAY, 41.0 * ONE_WAY_DELAY, |s| s.2);
    assert_within_rel("settled DC divider", measured, expected_dc, 0.002);
}

/// Matched 50 Ω line: the 50% crossing of the 0.5 V step (`0.25 V`) arrives at
/// the load at the one-way delay `T = 1.000 µs` (±2%).
#[test]
fn terminated_line_edge_arrives_at_one_way_delay() {
    let trace = simulate_line(50.0, 50.0, 2.0 * ONE_WAY_DELAY, DT);
    let arrival_s = first_rising_crossing(&trace, 0.25, |s| s.2)
        .expect("matched load never crossed 50% of final step");

    let arrival_us = arrival_s * 1e6;
    assert_within_rel("one-way arrival time (µs)", arrival_us, 1.0, 0.02);
}

/// Halving the time step from `0.5 ns` to `0.25 ns` leaves the first mismatched
/// load plateau unchanged within 0.2%, confirming time-step convergence.
#[test]
fn mismatched_line_dt_sensitivity() {
    let coarse = simulate_line(25.0, 150.0, 2.5 * ONE_WAY_DELAY, DT);
    let fine = simulate_line(25.0, 150.0, 2.5 * ONE_WAY_DELAY, 0.25e-9);
    let v_coarse = window_mean(&coarse, 1.5 * ONE_WAY_DELAY, 2.5 * ONE_WAY_DELAY, |s| s.2);
    let v_fine = window_mean(&fine, 1.5 * ONE_WAY_DELAY, 2.5 * ONE_WAY_DELAY, |s| s.2);
    assert_within_rel("dt=0.5ns vs 0.25ns", v_coarse, v_fine, 0.002);
}
