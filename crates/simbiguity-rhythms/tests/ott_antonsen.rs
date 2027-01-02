//! Ott–Antonsen (2008) synchrony-rise acceptance tests for
//! `simbiguity_rhythms::PhaseNetwork`.
//!
//! For a large Kuramoto population with Lorentzian natural frequencies
//! (half-width `γ`, critical coupling `K_c = 2γ`) whose initial phases are
//! wrapped-Cauchy distributed with concentration `r₀` independently of
//! frequency, the Ott–Antonsen reduction gives the exact order-parameter ODE
//!
//! `dr/dt = (K/2 − γ) r − (K/2) r³`,
//!
//! with closed-form solution
//!
//! `r(t)² = r∞² / (1 + (r∞² / r₀² − 1) · exp(−(K − 2γ) t))`,
//! `r∞² = 1 − 2γ / K`.
//!
//! Deterministic midpoint-quantile frequencies and wrapped-Cauchy phases
//! decorrelated by a coprime golden-ratio stride pin the entire rise curve
//! without random-seed variance.

use core::f64::consts::{FRAC_1_SQRT_2, PI};

use simbiguity_core::{Seconds, Simulation};
use simbiguity_rhythms::{Coupling, FrequencyDistribution, PhaseNetwork};

const N: usize = 4000;
const CENTER: f64 = 2.0;
const GAMMA: f64 = 0.5;
const R0: f64 = 0.2;
const K_TWICE_CRITICAL: f64 = 2.0;
const K_WEAKER: f64 = 1.5;
const DT: f64 = 0.02;

fn gcd(mut a: usize, mut b: usize) -> usize {
    while b != 0 {
        let rem = a % b;
        a = b;
        b = rem;
    }
    a
}

fn coprime_golden_stride(n: usize) -> usize {
    let mut stride = ((0.618 * n as f64).round() as usize).max(1) % n;
    if stride == 0 {
        stride = 1;
    }
    while gcd(stride, n) != 1 {
        stride = (stride + 1) % n;
        if stride == 0 {
            stride = 1;
        }
    }
    stride
}

/// Closed-form Ott–Antonsen order parameter `r(t)` for Lorentzian half-width
/// `gamma`, all-to-all coupling `k > 2*gamma`, and wrapped-Cauchy start `r0`.
fn ott_antonsen_order(t: f64, k: f64, gamma: f64, r0: f64) -> f64 {
    let r_inf_sq = 1.0 - (2.0 * gamma) / k;
    let ratio_minus_one = r_inf_sq / (r0 * r0) - 1.0;
    let r_sq = r_inf_sq / (1.0 + ratio_minus_one * (-(k - 2.0 * gamma) * t).exp());
    r_sq.sqrt()
}

/// Closed-form time `t½` at which `r(t)²` reaches half of `r∞²` (`r = r∞ / √2`).
fn ott_antonsen_half_r_sq_time(k: f64, gamma: f64, r0: f64) -> f64 {
    let r_inf_sq = 1.0 - (2.0 * gamma) / k;
    (r_inf_sq / (r0 * r0) - 1.0).ln() / (k - 2.0 * gamma)
}

/// Generates `n` midpoint-quantile wrapped-Cauchy phases with concentration
/// `r0`, permuted by a coprime golden-ratio stride so initial phases are
/// decorrelated from sorted natural frequencies.
fn wrapped_cauchy_phases(n: usize, r0: f64) -> Vec<f64> {
    let scale = (1.0 - r0) / (1.0 + r0);
    let nf = n as f64;
    let quantiles: Vec<f64> = (0..n)
        .map(|j| {
            let u = (j as f64 + 0.5) / nf;
            2.0 * (scale * (PI * (u - 0.5)).tan()).atan()
        })
        .collect();
    let stride = coprime_golden_stride(n);
    (0..n).map(|i| quantiles[(i * stride) % n]).collect()
}

/// Builds a deterministic `n`-oscillator Lorentzian Kuramoto network started on
/// the Ott–Antonsen wrapped-Cauchy manifold (`r₀ = 0.2`) with all-to-all
/// coupling `k`.
fn oa_network_with_coupling(n: usize, k: f64) -> PhaseNetwork {
    let dist = FrequencyDistribution::Lorentzian {
        center: CENTER,
        gamma: GAMMA,
    };
    let frequencies = dist
        .quantile_frequencies(n)
        .expect("valid Lorentzian quantile frequencies");
    let phases = wrapped_cauchy_phases(n, R0);

    PhaseNetwork::new(phases, frequencies, Coupling::AllToAll(k), 0)
        .expect("valid Ott–Antonsen Kuramoto network")
}

/// Builds the default `K = 2 K_c = 2.0` Ott–Antonsen Kuramoto network.
fn oa_network(n: usize) -> PhaseNetwork {
    oa_network_with_coupling(n, K_TWICE_CRITICAL)
}

fn step_to(net: &mut PhaseNetwork, duration_s: f64) {
    let steps = (duration_s / DT).round() as usize;
    let dt = Seconds(DT);
    for _ in 0..steps {
        net.step(dt);
    }
}

/// Advances `net` in steps of `DT` up to `max_steps` and returns the linearly
/// interpolated time when `order.r` first reaches `target_r` from below.
fn find_order_crossing_time(
    net: &mut PhaseNetwork,
    target_r: f64,
    max_steps: usize,
) -> Option<f64> {
    let mut prev_r = net.state().order.r;
    for step in 1..=max_steps {
        net.step(Seconds(DT));
        let cur_r = net.state().order.r;
        if prev_r < target_r && cur_r >= target_r {
            let frac = (target_r - prev_r) / (cur_r - prev_r);
            return Some(((step - 1) as f64 + frac) * DT);
        }
        prev_r = cur_r;
    }
    None
}

/// Verifies the wrapped-Cauchy midpoint-quantile initial phases start at
/// `r(0) = 0.2000 ± 0.005`.
#[test]
fn ott_antonsen_start_has_the_requested_order() {
    let expected = 0.2000;
    let net = oa_network(N);
    let r0 = net.state().order.r;
    assert!(
        (r0 - expected).abs() <= 0.005,
        "expected initial order r(0) = {expected:.4} ± 0.005, got {r0:.6}"
    );
}

/// Verifies synchrony at `t = 1 s` matches the Ott–Antonsen closed form
/// `0.309178 ± 0.01`.
#[test]
fn synchrony_rises_as_ott_antonsen_predicts_at_one_second() {
    let expected = ott_antonsen_order(1.0, K_TWICE_CRITICAL, GAMMA, R0);
    assert!(
        (expected - 0.309_178).abs() < 1e-6,
        "closed form r(1 s) = {expected:.6} diverged from 0.309178"
    );

    let mut net = oa_network(N);
    step_to(&mut net, 1.0);
    let r = net.state().order.r;
    assert!(
        (r - expected).abs() <= 0.01,
        "expected r(1 s) = {expected:.6} ± 0.01, got {r:.6}"
    );
}

/// Verifies `r(t)` first crosses `0.5` (half-way in `r²`) at
/// `t½ = ln(11.5) = 2.44235 s ± 3%`.
#[test]
fn synchrony_is_half_built_at_ln_eleven_point_five() {
    let expected = ott_antonsen_half_r_sq_time(K_TWICE_CRITICAL, GAMMA, R0);
    assert!(
        (expected - 11.5_f64.ln()).abs() < 1e-12 && (expected - 2.442_35).abs() < 1e-5,
        "closed form t½ = {expected:.6} diverged from ln(11.5) = 2.44235"
    );

    let mut net = oa_network(N);
    let measured = find_order_crossing_time(&mut net, 0.5, 300)
        .expect("order parameter must cross r = 0.5 within 6 s");
    let rel_err = (measured - expected).abs() / expected;
    assert!(
        rel_err <= 0.03,
        "expected r = 0.5 crossing at t½ = {expected:.5} s ± 3%, measured {measured:.5} s (rel err {:.2}%)",
        rel_err * 100.0
    );
}

/// Verifies synchrony at `t = 5 s` matches the Ott–Antonsen closed form
/// `0.681207 ± 0.01`.
#[test]
fn synchrony_rises_as_ott_antonsen_predicts_at_five_seconds() {
    let expected = ott_antonsen_order(5.0, K_TWICE_CRITICAL, GAMMA, R0);
    assert!(
        (expected - 0.681_207).abs() < 1e-6,
        "closed form r(5 s) = {expected:.6} diverged from 0.681207"
    );

    let mut net = oa_network(N);
    step_to(&mut net, 5.0);
    let r = net.state().order.r;
    assert!(
        (r - expected).abs() <= 0.01,
        "expected r(5 s) = {expected:.6} ± 0.01, got {r:.6}"
    );
}

/// Verifies synchrony at `t = 10 s` settles onto the Ott–Antonsen curve
/// `0.706922 ± 0.01` just below `r∞ = √(1 − K_c / K) = 0.707107`.
#[test]
fn synchrony_settles_on_root_one_minus_kc_over_k() {
    let dist = FrequencyDistribution::Lorentzian {
        center: CENTER,
        gamma: GAMMA,
    };
    let r_inf = dist
        .theoretical_order(K_TWICE_CRITICAL)
        .expect("Lorentzian has closed-form r∞");
    let expected = ott_antonsen_order(10.0, K_TWICE_CRITICAL, GAMMA, R0);
    assert!(
        (r_inf - FRAC_1_SQRT_2).abs() < 1e-12 && (expected - 0.706_922).abs() < 1e-6,
        "closed form r(10 s) = {expected:.6}, r∞ = {r_inf:.6} diverged from reference"
    );

    let mut net = oa_network(N);
    step_to(&mut net, 10.0);
    let r = net.state().order.r;
    assert!(
        (r - expected).abs() <= 0.01,
        "expected r(10 s) = {expected:.6} ± 0.01 (r∞ = {r_inf:.6}), got {r:.6}"
    );
}

/// Verifies weaker coupling (`K = 1.5`, `r∞ = 0.57735`) rises more slowly and
/// reaches `0.456157 ± 0.01` at `t = 5 s`.
#[test]
fn weaker_coupling_rises_more_slowly() {
    let expected = ott_antonsen_order(5.0, K_WEAKER, GAMMA, R0);
    assert!(
        (expected - 0.456_157).abs() < 1e-6,
        "closed form r(5 s; K=1.5) = {expected:.6} diverged from 0.456157"
    );

    let mut net = oa_network_with_coupling(N, K_WEAKER);
    step_to(&mut net, 5.0);
    let r = net.state().order.r;
    assert!(
        (r - expected).abs() <= 0.01,
        "expected r(5 s; K=1.5) = {expected:.6} ± 0.01, got {r:.6}"
    );
}
