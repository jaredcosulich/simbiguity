//! Exact dynamical verification of the Tero–Kobayashi–Nakagaki (2007)
//! *Physarum* tube-adaptation flow model in [`TubeNetwork`].
//!
//! For linear feedback `μ = 1` and default source flux `I_0 = 1`, `γ = 1`,
//! three small topologies have closed-form solutions (Tero et al. 2007,
//! *J. Theor. Biol.* 244:553; Bonifaci, Mehlhorn & Varma 2012,
//! *J. Theor. Biol.* 309:121):
//!
//! 1. **Single tube relaxation**: `dD/dt = I_0 − γ D` yields
//!    `D(t) = I_0 / γ + (D_0 − I_0 / γ) e^{−γ t}` (`0.891732` at `t = 2` for
//!    `D_0 = 0.2`), with first-order time-discretisation error in `dt`.
//! 2. **Equal-length parallel routes (tie degeneracy)**: `Q_i ∝ D_i` scales
//!    both conductivities identically at every step, preserving `D_1 / D_2`
//!    exactly (`3 : 1` settles to `D_1 = 0.75`, `D_2 = 0.25`).
//! 3. **Unequal-length parallel routes**: near `D_1 → I_0 / γ`, the longer
//!    route decays exponentially at rate `γ (1 − L_1 / L_2)` (`0.5 s⁻¹` for
//!    `L_1 = 1, L_2 = 2`) while the short route carries the entire flux `I_0`.

use simbiguity_stigmergy::{TubeEdge, TubeNetwork, TubeNodeId};

/// Builds a single source-to-sink tube of unit length with initial conductivity
/// `d0` and default parameters `I_0 = 1`, `μ = 1`, `γ = 1`.
fn single_tube(d0: f64) -> TubeNetwork {
    let mut net = TubeNetwork::new();
    let src = net.add_node(0.0, 0.0).expect("add source node");
    let dst = net.add_node(1.0, 0.0).expect("add sink node");
    net.add_edge(src, dst, 1.0, d0).expect("add single tube");
    net.set_source_sink(TubeNodeId(0), TubeNodeId(1))
        .expect("set source/sink");
    net
}

/// Builds two parallel routes from node 0 (source) to node 1 (sink) through
/// intermediate midpoint nodes 2 (route 0) and 3 (route 1). Each route consists
/// of two equal half-length edges with identical initial conductivity so both
/// halves carry the same flux and evolve identically to one tube of length
/// `l1` or `l2`.
fn two_routes(l1: f64, l2: f64, d1: f64, d2: f64) -> TubeNetwork {
    let mut net = TubeNetwork::new();
    let src = net.add_node(0.0, 0.0).expect("add source node");
    let dst = net.add_node(1.0, 0.0).expect("add sink node");
    let mid1 = net.add_node(0.5, 0.5).expect("add route-1 midpoint");
    let mid2 = net.add_node(0.5, -0.5).expect("add route-2 midpoint");

    // Route 0 (edges 0 and 1): total length l1, initial conductivity d1.
    net.add_edge(src, mid1, 0.5 * l1, d1)
        .expect("add route-1 first half");
    net.add_edge(mid1, dst, 0.5 * l1, d1)
        .expect("add route-1 second half");

    // Route 1 (edges 2 and 3): total length l2, initial conductivity d2.
    net.add_edge(src, mid2, 0.5 * l2, d2)
        .expect("add route-2 first half");
    net.add_edge(mid2, dst, 0.5 * l2, d2)
        .expect("add route-2 second half");

    net.set_source_sink(TubeNodeId(0), TubeNodeId(1))
        .expect("set source/sink");
    net
}

/// Returns the two half-edges belonging to `route` (`0` or `1`) in a network
/// created by [`two_routes`].
fn route_edges(net: &TubeNetwork, route: usize) -> (&TubeEdge, &TubeEdge) {
    let edges = net.edges();
    let base = route * 2;
    (&edges[base], &edges[base + 1])
}

/// Returns the conductivity of `route` (`0` or `1`), asserting that both
/// half-edges in series remain identical to machine precision.
fn route_conductivity(net: &TubeNetwork, route: usize) -> f64 {
    let (e0, e1) = route_edges(net, route);
    assert!(
        (e0.conductivity - e1.conductivity).abs() <= 1e-12,
        "route {route} halves diverged: {} vs {}",
        e0.conductivity,
        e1.conductivity
    );
    0.5 * (e0.conductivity + e1.conductivity)
}

/// Closed-form continuum conductivity `D(t) = I_0/γ + (D_0 − I_0/γ) e^{−γ t}`
/// for a single source-to-sink tube carrying unit flux `I_0 = 1`.
fn single_tube_continuum(d0: f64, gamma: f64, t: f64) -> f64 {
    let equilibrium = 1.0 / gamma;
    equilibrium + (d0 - equilibrium) * (-gamma * t).exp()
}

/// Steps `net` forward `steps` times with fixed time step `dt`.
fn advance_network(net: &mut TubeNetwork, dt: f64, steps: usize) {
    for _ in 0..steps {
        net.step_flow(dt).expect("advance tube network");
    }
}

/// Computes the median empirical convergence order `log2(e_k / e_{k+1})` across
/// consecutive refinement levels whose time step halves at each entry.
fn median_convergence_order(errors: &[f64]) -> f64 {
    let mut orders: Vec<f64> = errors
        .windows(2)
        .map(|pair| (pair[0] / pair[1]).log2())
        .collect();
    orders.sort_by(f64::total_cmp);
    orders[orders.len() / 2]
}

/// Fits an ordinary least-squares line to `(t, ln D)` samples and returns the
/// exponential decay rate `-d(ln D)/dt`.
fn ols_decay_rate(samples: &[(f64, f64)]) -> f64 {
    let n = samples.len() as f64;
    let mean_t = samples.iter().map(|&(t, _)| t).sum::<f64>() / n;
    let mean_y = samples.iter().map(|&(_, y)| y).sum::<f64>() / n;
    let cov: f64 = samples
        .iter()
        .map(|&(t, y)| (t - mean_t) * (y - mean_y))
        .sum();
    let var: f64 = samples.iter().map(|&(t, _)| (t - mean_t).powi(2)).sum();
    -(cov / var)
}

/// Runs the two-route unequal-length case (`L_1 = 1, L_2 = 2`, `dt = 0.005`)
/// to `t = 30`, collecting `(t, ln D_2)` samples across `t ∈ [20, 30]`.
fn run_unequal_routes_to_convergence() -> (TubeNetwork, Vec<(f64, f64)>) {
    let dt = 0.005;
    let total_steps = 6_000usize; // t = 30.0
    let sample_start = 4_000usize; // t = 20.0
    let mut net = two_routes(1.0, 2.0, 0.5, 0.5);
    let mut samples = Vec::with_capacity(total_steps - sample_start + 1);

    for step in 1..=total_steps {
        net.step_flow(dt).expect("step unequal routes");
        if step >= sample_start {
            let d2 = route_conductivity(&net, 1);
            assert!(
                d2 > 1e-10,
                "long-route conductivity {d2:e} approached CONDUCTIVITY_FLOOR at step {step}"
            );
            samples.push((step as f64 * dt, d2.ln()));
        }
    }

    (net, samples)
}

/// A single source-to-sink tube carries constant flux `Q = I_0`, so
/// `D(t) = I_0/γ + (D_0 − I_0/γ) e^{−γ t}`. Starting from `D_0 = 0.2` with
/// `I_0 = γ = μ = 1`, 200 steps at `dt = 0.01` (`t = 2`) match the continuum
/// value `0.891732 ± 1.2e-3` and the exact semi-implicit recurrence
/// `1 − 0.8 · 1.01^{−200} = 0.890651 ± 1e-12`.
#[test]
fn single_tube_relaxes_to_i0_over_gamma_exponentially() {
    let d0 = 0.2;
    let dt = 0.01;
    let steps = 200usize;
    let t = dt * steps as f64;

    let mut net = single_tube(d0);
    assert!((net.mu() - 1.0).abs() <= 1e-12);
    assert!((net.gamma() - 1.0).abs() <= 1e-12);

    advance_network(&mut net, dt, steps);

    let d = net.edges()[0].conductivity;
    let d_continuum = single_tube_continuum(d0, net.gamma(), t);
    let d_discrete = 1.0 + (d0 - 1.0) * (1.0 + dt * net.gamma()).powi(-(steps as i32));

    assert!(
        (d_continuum - 0.891_732).abs() <= 1e-6,
        "sanity check continuum value: {d_continuum:.9}"
    );
    assert!(
        (d - d_continuum).abs() <= 1.2e-3,
        "expected continuum 0.891732 +- 1.2e-3 at t=2, got {d:.9} (err={:+.6e})",
        d - d_continuum
    );
    assert!(
        (d - d_discrete).abs() <= 1e-12,
        "expected exact discrete {d_discrete:.12} +- 1e-12, got {d:.12} (err={:+.3e})",
        d - d_discrete
    );
}

/// Halving `dt` across `0.02, 0.01, 0.005, 0.0025` halves the single-tube
/// error against the continuum closed form at `t = 2`, confirming first-order
/// (`1.0 ± 0.05`) time-discretisation of the semi-implicit adaptation step.
#[test]
fn single_tube_relaxation_is_first_order_in_dt() {
    let d0 = 0.2_f64;
    let t_end = 2.0_f64;
    let d_exact = single_tube_continuum(d0, 1.0, t_end);
    let dts = [0.02_f64, 0.01, 0.005, 0.0025];

    let errors: Vec<f64> = dts
        .iter()
        .map(|&dt| {
            let steps = (t_end / dt).round() as usize;
            let mut net = single_tube(d0);
            advance_network(&mut net, dt, steps);
            (net.edges()[0].conductivity - d_exact).abs()
        })
        .collect();

    let median_order = median_convergence_order(&errors);

    assert!(
        (median_order - 1.0).abs() <= 0.05,
        "expected first-order convergence 1.0 +- 0.05, got median {median_order:.6} (errors={errors:?})"
    );
}

/// For two parallel routes of equal length (`L_1 = L_2 = 1`), `Q_i ∝ D_i`
/// multiplies both conductivities by the exact same factor each step, so an
/// initial `0.3 : 0.1` split preserves `D_1 / D_2 = 3.0 ± 1e-9` across all
/// 2,500 steps (`dt = 0.01`).
#[test]
fn equal_routes_preserve_their_conductivity_ratio() {
    let mut net = two_routes(1.0, 1.0, 0.3, 0.1);
    for step in 1..=2_500 {
        net.step_flow(0.01).expect("step equal routes");
        let d1 = route_conductivity(&net, 0);
        let d2 = route_conductivity(&net, 1);
        let ratio = d1 / d2;
        assert!(
            (ratio - 3.0).abs() <= 1e-9,
            "ratio drifted at step {step}: expected 3.0 +- 1e-9, got {ratio:.12}"
        );
    }
}

/// Starting from `D_1 = 0.3, D_2 = 0.1` on equal-length routes, total
/// conductivity relaxes to `I_0 / γ = 1.0` while preserving the `3 : 1` tie
/// split, settling to `D_1 = 0.75 ± 1e-6` and `D_2 = 0.25 ± 1e-6`.
#[test]
fn equal_routes_settle_to_the_initial_split() {
    let mut net = two_routes(1.0, 1.0, 0.3, 0.1);
    advance_network(&mut net, 0.01, 2_500);

    let d1 = route_conductivity(&net, 0);
    let d2 = route_conductivity(&net, 1);

    assert!(
        (d1 - 0.75).abs() <= 1e-6,
        "expected D1 = 0.75 +- 1e-6, got {d1:.10}"
    );
    assert!(
        (d2 - 0.25).abs() <= 1e-6,
        "expected D2 = 0.25 +- 1e-6, got {d2:.10}"
    );
}

/// With `L_1 = 1` and `L_2 = 2`, near the short-route fixed point `D_1 → 1`,
/// the longer route decays as `D_2 ∝ exp(−γ (1 − L_1 / L_2) t) = exp(−0.5 t)`.
/// The least-squares slope of `ln D_2` over `t ∈ [20, 30]` at `dt = 0.005`
/// matches `0.5 s⁻¹ ± 1%`.
#[test]
fn longer_route_decays_at_gamma_one_minus_length_ratio() {
    let (net, samples) = run_unequal_routes_to_convergence();
    let measured_rate = ols_decay_rate(&samples);

    let expected_rate = 0.5_f64;
    let formula_rate = net.gamma() * (1.0 - 1.0 / 2.0);
    assert!(
        (formula_rate - expected_rate).abs() <= 1e-12,
        "expected gamma * (1 - L1/L2) = {expected_rate}, got {formula_rate}"
    );

    let rel_err = ((measured_rate - expected_rate) / expected_rate).abs();
    assert!(
        (measured_rate - 0.5).abs() <= 0.5 * 0.01 && rel_err <= 0.01,
        "expected decay rate {expected_rate:.6} s^-1 +- 1%, got {measured_rate:.6} s^-1 (rel_err={:.4}%)",
        rel_err * 100.0
    );
}

/// At convergence of the `L_1 = 1, L_2 = 2` network (`t = 30`), the short
/// route carries the entire source flux `|Q_1| = I_0 = 1.0 ± 1e-6` while the
/// long route carries negligible flux.
#[test]
fn short_route_carries_the_whole_flux_at_convergence() {
    let (net, _samples) = run_unequal_routes_to_convergence();
    let (short_a, short_b) = route_edges(&net, 0);
    let (long_a, long_b) = route_edges(&net, 1);

    let q_short_a = short_a.flux.abs();
    let q_short_b = short_b.flux.abs();
    let q_long = 0.5 * (long_a.flux.abs() + long_b.flux.abs());

    assert!(
        (q_short_a - 1.0).abs() <= 1e-6,
        "expected short route half 1 |Q1| = 1.0 +- 1e-6, got {q_short_a:.10}"
    );
    assert!(
        (q_short_b - 1.0).abs() <= 1e-6,
        "expected short route half 2 |Q1| = 1.0 +- 1e-6, got {q_short_b:.10}"
    );
    assert!(
        q_long <= 1e-6,
        "expected long route flux <= 1e-6 at convergence, got {q_long:.3e}"
    );
}
