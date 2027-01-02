//! Goutal & Maurel (1997) / SWASHES §4.1.1 steady subcritical flow over a 20 cm
//! parabolic bump: verifies Bernoulli free-surface drawdown, uniform discharge,
//! far-field depth recovery, and convergence to steady state.

use std::sync::OnceLock;

use simbiguity_core::Simulation;
use simbiguity_rivers::{Boundary, RiverField, GRAVITY};

const CHANNEL_NX: usize = 250;
const CHANNEL_DX: f64 = 0.1;
const INFLOW_DEPTH: f64 = 2.0;
const INFLOW_VELOCITY: f64 = 2.21;
const TARGET_DISCHARGE: f64 = INFLOW_DEPTH * INFLOW_VELOCITY; // 4.42 m^2/s
const STEADY_WINDOW_START_S: f64 = 290.0;
const STEADY_WINDOW_DT_S: f64 = 10.0;

struct GoutalBumpRun {
    depth_at_290s: Vec<f64>,
    field_at_300s: RiverField,
}

fn bump_elevation(x: f64) -> f64 {
    if x > 8.0 && x < 12.0 {
        let d = x - 10.0;
        0.2 - 0.05 * d * d
    } else {
        0.0
    }
}

fn bernoulli_total_head(q: f64, h_far: f64) -> f64 {
    h_far + (q * q) / (2.0 * GRAVITY * h_far * h_far)
}

/// Solves `h + q^2 / (2 * g * h^2) + z_b = e_total` for the subcritical root
/// (`h > (q^2 / g)^(1/3)`) via Newton iteration.
fn bernoulli_subcritical_depth(q: f64, e_total: f64, z_b: f64) -> f64 {
    let q2_over_2g = (q * q) / (2.0 * GRAVITY);
    let mut h = e_total - z_b;
    for _ in 0..32 {
        let f = h + q2_over_2g / (h * h) + z_b - e_total;
        let df = 1.0 - (q * q) / (GRAVITY * h * h * h);
        h -= f / df;
    }
    h
}

fn build_goutal_channel() -> RiverField {
    let bed: Vec<f64> = (0..CHANNEL_NX)
        .map(|i| bump_elevation((i as f64 + 0.5) * CHANNEL_DX))
        .collect();
    let mut field =
        RiverField::new(CHANNEL_NX, 1, &bed, CHANNEL_DX, 0.0).expect("valid Goutal channel");
    field.fill_to_surface(INFLOW_DEPTH);
    field.set_boundaries(
        Boundary::FixedInflow {
            depth: INFLOW_DEPTH,
            velocity: INFLOW_VELOCITY,
        },
        Boundary::FixedDepth {
            depth: INFLOW_DEPTH,
        },
        Boundary::Closed,
        Boundary::Closed,
    );
    field
}

fn max_discharge_error(hu: &[f64], target: f64) -> (usize, f64, f64) {
    let mut max_abs_err = 0.0_f64;
    let mut worst_cell = 0usize;
    let mut worst_hu = hu.first().copied().unwrap_or(0.0);
    for (i, &val) in hu.iter().enumerate() {
        let err = (val - target).abs();
        if err > max_abs_err {
            max_abs_err = err;
            worst_cell = i;
            worst_hu = val;
        }
    }
    (worst_cell, worst_hu, max_abs_err)
}

fn max_depth_change(prev: &[f64], now: &[f64]) -> (usize, f64) {
    assert_eq!(prev.len(), now.len());
    let mut max_delta = 0.0_f64;
    let mut worst_cell = 0usize;
    for (i, (&h_prev, &h_now)) in prev.iter().zip(now.iter()).enumerate() {
        let delta = (h_now - h_prev).abs();
        if delta > max_delta {
            max_delta = delta;
            worst_cell = i;
        }
    }
    (worst_cell, max_delta)
}

fn goutal_bump_run() -> &'static GoutalBumpRun {
    static RUN: OnceLock<GoutalBumpRun> = OnceLock::new();
    RUN.get_or_init(|| {
        let mut field = build_goutal_channel();
        field
            .step_dt(STEADY_WINDOW_START_S)
            .expect("step Goutal bump to 290 s");
        let depth_at_290s = field.state().depth().to_vec();
        field
            .step_dt(STEADY_WINDOW_DT_S)
            .expect("step Goutal bump to 300 s");
        GoutalBumpRun {
            depth_at_290s,
            field_at_300s: field,
        }
    })
}

fn run_goutal_bump() -> RiverField {
    goutal_bump_run().field_at_300s.clone()
}

/// Steady subcritical flow over the 20 cm parabolic bump dips to Bernoulli's
/// exact crest depth 1.707347 m within ±0.5%.
#[test]
fn subcritical_flow_over_a_bump_dips_to_the_bernoulli_crest_depth() {
    let field = run_goutal_bump();
    let e_total = bernoulli_total_head(TARGET_DISCHARGE, INFLOW_DEPTH);
    let exact_crest = bernoulli_subcritical_depth(TARGET_DISCHARGE, e_total, 0.2);
    let plan_crest = 1.707347;
    assert!(
        (exact_crest - plan_crest).abs() < 1e-5,
        "analytic crest depth {exact_crest:.6} m disagrees with plan {plan_crest:.6} m"
    );

    let measured = field.depth_at(10.0, 0.05);
    let rel_err = (measured - exact_crest).abs() / exact_crest;
    assert!(
        rel_err <= 0.005,
        "crest depth {measured:.6} m vs Bernoulli {exact_crest:.6} m (rel_err={rel_err:.5} > 0.005)"
    );
    assert!(
        field.state().water_surface_at(10.0, 0.05) < INFLOW_DEPTH,
        "free surface must dip below 2.0 m over the shoal"
    );
}

/// Steady subcritical depths on both bump flanks (x = 9 m and x = 11 m, z_b = 0.15 m)
/// match Bernoulli's 1.787185 m within ±0.5%.
#[test]
fn flank_depth_at_nine_metres_matches_bernoulli() {
    let field = run_goutal_bump();
    let e_total = bernoulli_total_head(TARGET_DISCHARGE, INFLOW_DEPTH);
    let exact_flank = bernoulli_subcritical_depth(TARGET_DISCHARGE, e_total, 0.15);
    let plan_flank = 1.787185;
    assert!(
        (exact_flank - plan_flank).abs() < 1e-5,
        "analytic flank depth {exact_flank:.6} m disagrees with plan {plan_flank:.6} m"
    );

    for x in [9.0, 11.0] {
        let measured = field.depth_at(x, 0.05);
        let rel_err = (measured - exact_flank).abs() / exact_flank;
        assert!(
            rel_err <= 0.005,
            "flank depth at x={x} m: {measured:.6} m vs Bernoulli {exact_flank:.6} m (rel_err={rel_err:.5} > 0.005)"
        );
    }
}

/// Steady discharge `hu` remains uniform at 4.42 m^2/s within ±1% across every
/// cell of the 25 m channel, including over the bump.
#[test]
fn steady_discharge_is_uniform_over_the_bump() {
    let field = run_goutal_bump();
    let expected_discharge = 4.42;
    let (worst_cell, worst_hu, max_abs_err) =
        max_discharge_error(field.state().hu(), expected_discharge);
    let max_rel_err = max_abs_err / expected_discharge;
    assert!(
        max_rel_err <= 0.01,
        "worst discharge at cell {worst_cell}: hu={worst_hu:.5} m^2/s vs {expected_discharge:.2} m^2/s (rel_err={max_rel_err:.5} > 0.01)"
    );
}

/// Far upstream (x = 4 m) and downstream (x = 20 m) of the bump, the water depth
/// returns to 2.000 m within ±0.2%.
#[test]
fn depth_returns_to_two_metres_either_side_of_the_bump() {
    let field = run_goutal_bump();
    let expected_depth = 2.0;
    for x in [4.0, 20.0] {
        let measured = field.depth_at(x, 0.05);
        let rel_err = (measured - expected_depth).abs() / expected_depth;
        assert!(
            rel_err <= 0.002,
            "far-field depth at x={x} m: {measured:.6} m vs {expected_depth:.3} m (rel_err={rel_err:.5} > 0.002)"
        );
    }
}

/// Between t = 290 s and t = 300 s, the flow has converged to steady state with
/// max |Delta h| <= 1e-4 m across all cells.
#[test]
fn steady_flow_over_the_bump_has_stopped_changing() {
    let run = goutal_bump_run();
    let depth_300 = run.field_at_300s.state().depth();
    let expected_change = 0.0;
    let (worst_cell, max_delta) = max_depth_change(&run.depth_at_290s, depth_300);
    assert!(
        (max_delta - expected_change).abs() <= 1e-4,
        "max |Delta h| over last 10 s is {max_delta:.6e} m at cell {worst_cell} (> 1e-4 m)"
    );
}
