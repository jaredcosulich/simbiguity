//! Stochastic leaky integrate-and-fire (LIF) firing-rate benchmarks against
//! the exact Siegert (1951) / Brunel (2000) mean first-passage formula and
//! Ornstein–Uhlenbeck stationary membrane statistics.
//!
//! For a white-noise-driven LIF neuron obeying
//! `tau * dV/dt = (mu - V) + sigma_V * sqrt(tau) * eta(t)`, the exact mean
//! firing rate is
//!
//! ```text
//!   1 / nu = t_ref + tau * sqrt(pi) * integral_{(V_reset - mu)/sigma_V}^{(V_th - mu)/sigma_V}
//!              exp(u^2) * (1 + erf(u)) du
//! ```
//!
//! where `mu = V_rest + R * I`, `sigma_V = R * sigma_I / sqrt(tau)`, and the
//! integrand equals the scaled complementary error function `erfcx(-u)`.
//!
//! References:
//! - Siegert, *Phys. Rev.* 81 (1951) 617, doi:10.1103/PhysRev.81.617
//! - Brunel, *J. Comput. Neurosci.* 8 (2000) 183–208, doi:10.1023/A:1008925309027
//! - Hansel, Mato, Meunier & Neltner, *Neural Comput.* 10 (1998) 467–483

use core::f64::consts::PI;

use simbiguity_core::Simulation;
use simbiguity_neurons::{Lif, LifInput, LifParams};

/// Target membrane voltage noise scale `sigma_V = R * sigma_I / sqrt(tau)` (mV).
const SIGMA_V_MV: f64 = 5.0;

/// Fine integration step (ms) used for the required Siegert rate benchmarks
/// (`dt / tau = 5e-4`).
const FINE_DT_MS: f64 = 0.005;

/// Minimum spike count per benchmark run so renewal-process sampling error is
/// small relative to the ±3% tolerance.
const TARGET_SPIKES: u64 = 20_000;

/// Scaled complementary error function `erfcx(x) = exp(x^2) * erfc(x)`.
///
/// Uses the positive-term series `erf(x) = (2/sqrt(pi)) * exp(-x^2) * sum_n 2^n x^(2n+1) / (2n+1)!!`
/// on `[0, 2]`, Laplace's positive continued fraction (A&S 7.1.14, modified
/// Lentz) for `x > 2`, and the reflection identity `erfcx(-y) = 2*exp(y^2) - erfcx(y)`
/// for `x < 0`.
fn erfcx(x: f64) -> f64 {
    if x < 0.0 {
        let y = -x;
        return 2.0 * (y * y).exp() - erfcx(y);
    }
    if x == 0.0 {
        return 1.0;
    }
    if x <= 2.0 {
        let two_x2 = 2.0 * x * x;
        let mut term = x;
        let mut sum = x;
        for n in 1..=80 {
            term *= two_x2 / ((2 * n + 1) as f64);
            sum += term;
            if term <= 1.0e-16 * sum {
                break;
            }
        }
        return (x * x).exp() - (2.0 / PI.sqrt()) * sum;
    }

    const TINY: f64 = 1.0e-30;
    let mut c = 1.0 / TINY;
    let mut d = 1.0 / x;
    let mut h = d;
    for k in 1..=200 {
        let a = 0.5 * (k as f64);
        let denom_d = x + a * d;
        d = 1.0 / if denom_d.abs() < TINY { TINY } else { denom_d };
        let num_c = x + a / c;
        c = if num_c.abs() < TINY { TINY } else { num_c };
        let del = c * d;
        h *= del;
        if (del - 1.0).abs() <= 1.0e-15 {
            break;
        }
    }
    h / PI.sqrt()
}

/// Interval state for recursive adaptive Simpson quadrature.
#[derive(Clone, Copy)]
struct SimpsonInterval {
    a: f64,
    b: f64,
    fa: f64,
    fm: f64,
    fb: f64,
    whole: f64,
}

/// Recursive adaptive Simpson quadrature of `f` on `iv` to absolute tolerance `tol`.
fn adaptive_simpson<F: Fn(f64) -> f64>(f: &F, iv: SimpsonInterval, tol: f64, depth: u32) -> f64 {
    let m = 0.5 * (iv.a + iv.b);
    let lm = 0.5 * (iv.a + m);
    let rm = 0.5 * (m + iv.b);
    let flm = f(lm);
    let frm = f(rm);
    let left = (m - iv.a) / 6.0 * (iv.fa + 4.0 * flm + iv.fm);
    let right = (iv.b - m) / 6.0 * (iv.fm + 4.0 * frm + iv.fb);
    let delta = left + right - iv.whole;
    if depth == 0 || delta.abs() <= 15.0 * tol {
        left + right + delta / 15.0
    } else {
        let left_iv = SimpsonInterval {
            a: iv.a,
            b: m,
            fa: iv.fa,
            fm: flm,
            fb: iv.fm,
            whole: left,
        };
        let right_iv = SimpsonInterval {
            a: m,
            b: iv.b,
            fa: iv.fm,
            fm: frm,
            fb: iv.fb,
            whole: right,
        };
        adaptive_simpson(f, left_iv, 0.5 * tol, depth - 1)
            + adaptive_simpson(f, right_iv, 0.5 * tol, depth - 1)
    }
}

/// Integrates `f` over `[a, b]` via adaptive Simpson quadrature.
fn integrate_simpson<F: Fn(f64) -> f64>(f: F, a: f64, b: f64, tol: f64) -> f64 {
    if a == b {
        return 0.0;
    }
    let m = 0.5 * (a + b);
    let fa = f(a);
    let fm = f(m);
    let fb = f(b);
    let whole = (b - a) / 6.0 * (fa + 4.0 * fm + fb);
    adaptive_simpson(
        &f,
        SimpsonInterval {
            a,
            b,
            fa,
            fm,
            fb,
            whole,
        },
        tol,
        20,
    )
}

/// Exact Siegert (1951) / Brunel (2000) mean first-passage firing rate (Hz)
/// for a white-noise-driven LIF neuron with mean equilibrium voltage `mu_mv`
/// (`V_rest + R * I`) and voltage noise scale `sigma_v_mv` (`R * sigma_I / sqrt(tau)`).
fn siegert_rate_hz(params: LifParams, mu_mv: f64, sigma_v_mv: f64) -> f64 {
    assert!(sigma_v_mv > 0.0, "sigma_v_mv must be positive");
    let lower = (params.v_reset_mv - mu_mv) / sigma_v_mv;
    let upper = (params.v_threshold_mv - mu_mv) / sigma_v_mv;
    let integral = integrate_simpson(|u| erfcx(-u), lower, upper, 1.0e-12);
    let mean_isi_ms = params.refractory_ms + params.tau_ms * PI.sqrt() * integral;
    1000.0 / mean_isi_ms
}

/// Converts a desired membrane voltage noise scale `sigma_v_mv` (mV) into the
/// current-noise parameter `sigma_I = sigma_V * sqrt(tau) / R` (nA·sqrt(ms)).
fn current_noise_std_na(params: LifParams, sigma_v_mv: f64) -> f64 {
    sigma_v_mv * params.tau_ms.sqrt() / params.resistance_mohm
}

/// Measured stochastic firing-rate summary from a single seeded LIF run.
struct RateMeasurement {
    rate_hz: f64,
    rel_se: f64,
    spikes: u64,
}

/// Runs a noisy LIF neuron at constant `current_na` and `sigma_v_mv` with step
/// `dt_ms` until `target_spikes` renewal intervals have been observed after the
/// first burn-in spike, returning the measured firing rate (Hz) and its
/// renewal-process relative standard error.
fn measure_noisy_rate(
    params: LifParams,
    current_na: f64,
    sigma_v_mv: f64,
    dt_ms: f64,
    target_spikes: u64,
    seed: u64,
) -> RateMeasurement {
    let sigma_i = current_noise_std_na(params, sigma_v_mv);
    let mut lif = Lif::try_new(params)
        .expect("valid LIF params")
        .with_noise(seed, sigma_i)
        .expect("valid noise std");
    lif.apply(LifInput::SetCurrentNa(current_na));

    // Burn in to the first spike so measurement starts on the stationary
    // reset state (LIF with white noise is an exact renewal process).
    while lif.state().spike_count == 0 {
        lif.try_step_ms(dt_ms).expect("positive dt_ms");
    }

    let t_start = lif.state().last_spike_ms.expect("burn-in spike recorded");
    let start_count = lif.state().spike_count;
    let mut prev_count = start_count;
    let mut prev_spike_ms = t_start;
    let mut isi_n: u64 = 0;
    let mut isi_mean = 0.0;
    let mut isi_m2 = 0.0;

    while lif.state().spike_count - start_count < target_spikes {
        lif.try_step_ms(dt_ms).expect("positive dt_ms");
        let count = lif.state().spike_count;
        if count > prev_count {
            let t_now = lif.state().last_spike_ms.expect("spike timestamp recorded");
            let delta = count - prev_count;
            let isi = (t_now - prev_spike_ms) / (delta as f64);
            for _ in 0..delta {
                isi_n += 1;
                let diff = isi - isi_mean;
                isi_mean += diff / (isi_n as f64);
                isi_m2 += diff * (isi - isi_mean);
            }
            prev_spike_ms = t_now;
            prev_count = count;
        }
    }

    let spikes = prev_count - start_count;
    let elapsed_ms = prev_spike_ms - t_start;
    let rate_hz = 1000.0 * (spikes as f64) / elapsed_ms;
    let isi_var = if isi_n > 1 {
        isi_m2 / ((isi_n - 1) as f64)
    } else {
        0.0
    };
    let rel_se = isi_var.sqrt() / (isi_mean * (isi_n as f64).sqrt());

    RateMeasurement {
        rate_hz,
        rel_se,
        spikes,
    }
}

/// Ordinary least-squares slope of `ys` against `xs`.
fn linear_slope(xs: &[f64], ys: &[f64]) -> f64 {
    assert_eq!(xs.len(), ys.len());
    assert!(xs.len() >= 2);
    let n = xs.len() as f64;
    let mean_x = xs.iter().sum::<f64>() / n;
    let mean_y = ys.iter().sum::<f64>() / n;
    let num: f64 = xs
        .iter()
        .zip(ys)
        .map(|(&x, &y)| (x - mean_x) * (y - mean_y))
        .sum();
    let den: f64 = xs.iter().map(|&x| (x - mean_x) * (x - mean_x)).sum();
    num / den
}

/// The adaptive-Simpson Siegert quadrature helper reproduces the full Brunel
/// (2000) / Siegert (1951) reference table at `sigma_V = 5 mV` (for both
/// `t_ref = 0` and `t_ref = 2 ms`, including `47.480 Hz` at rheobase `1.5 nA`)
/// to within ±1e-4 relative error.
#[test]
fn siegert_reference_rate_at_1_5_na() {
    // Sanity-check erfcx continuity across the x = 2.0 split and reflection.
    assert!((erfcx(0.0) - 1.0).abs() <= 1.0e-15);
    assert!((erfcx(1.0) - 0.427_583_576_155_807).abs() <= 1.0e-12);
    let lo = erfcx(2.0);
    let hi = erfcx(2.0 + 1.0e-12);
    assert!(
        (lo - hi).abs() <= 1.0e-10,
        "erfcx jump at x=2: {lo} vs {hi}"
    );

    let textbook = LifParams::textbook();
    let with_ref = LifParams {
        refractory_ms: 2.0,
        ..textbook
    };

    let cases = [
        (textbook, 1.0, 17.342),
        (textbook, 1.3, 34.620),
        (textbook, 1.5, 47.480),
        (textbook, 2.0, 80.921),
        (with_ref, 1.0, 16.760),
        (with_ref, 1.5, 43.362),
        (with_ref, 2.0, 69.649),
    ];

    for (params, current_na, expected_hz) in cases {
        let mu_mv = params.v_rest_mv + params.resistance_mohm * current_na;
        let got_hz = siegert_rate_hz(params, mu_mv, SIGMA_V_MV);
        let rel = (got_hz - expected_hz).abs() / expected_hz;
        assert!(
            rel <= 1.0e-4,
            "I={current_na} nA, t_ref={} ms: Siegert {got_hz:.6} Hz vs {expected_hz:.3} Hz (rel {rel:.3e})",
            params.refractory_ms
        );
    }
}

/// At sub-rheobase `I = 1.3 nA` with `sigma_V = 5 mV` (`sigma_I = 1.58114 nA·sqrt(ms)`)
/// and `dt = 0.005 ms`, the simulated noisy LIF firing rate matches Siegert's
/// `34.620 Hz` within ±3% (plus 3-SE allowance, over >= 20,000 spikes).
#[test]
fn noisy_lif_rate_at_1_3_na_matches_siegert() {
    let params = LifParams::textbook();
    let mu_mv = params.v_rest_mv + params.resistance_mohm * 1.3;
    let expected = siegert_rate_hz(params, mu_mv, SIGMA_V_MV);
    assert!((expected - 34.620).abs() / 34.620 <= 1.0e-4);

    let m = measure_noisy_rate(params, 1.3, SIGMA_V_MV, FINE_DT_MS, TARGET_SPIKES, 101);
    assert!(m.spikes >= TARGET_SPIKES);
    let rel_err = (m.rate_hz - expected).abs() / expected;
    let limit = 0.03 + 3.0 * m.rel_se;
    assert!(
        rel_err <= limit,
        "I=1.3 nA: simulated {:.3} Hz vs Siegert {:.3} Hz (rel {:.2}% > {:.2}%, 3-SE {:.2}%)",
        m.rate_hz,
        expected,
        rel_err * 100.0,
        limit * 100.0,
        3.0 * m.rel_se * 100.0
    );
}

/// Above rheobase at `I = 2.0 nA` with `sigma_V = 5 mV` and `dt = 0.005 ms`,
/// noise boosts the LIF firing rate from the deterministic `72.135 Hz` to
/// Siegert's `80.921 Hz` within ±3% (plus 3-SE allowance).
#[test]
fn noisy_lif_rate_at_2_0_na_matches_siegert() {
    let params = LifParams::textbook();
    let det_hz = params.analytic_firing_rate_hz(2.0);
    assert!((det_hz - 72.135).abs() / 72.135 <= 1.0e-4);

    let mu_mv = params.v_rest_mv + params.resistance_mohm * 2.0;
    let expected = siegert_rate_hz(params, mu_mv, SIGMA_V_MV);
    assert!((expected - 80.921).abs() / 80.921 <= 1.0e-4);

    let m = measure_noisy_rate(params, 2.0, SIGMA_V_MV, FINE_DT_MS, TARGET_SPIKES, 202);
    assert!(m.spikes >= TARGET_SPIKES);
    assert!(
        m.rate_hz > det_hz,
        "noisy rate {:.3} Hz should exceed deterministic {:.3} Hz",
        m.rate_hz,
        det_hz
    );
    let rel_err = (m.rate_hz - expected).abs() / expected;
    let limit = 0.03 + 3.0 * m.rel_se;
    assert!(
        rel_err <= limit,
        "I=2.0 nA: simulated {:.3} Hz vs Siegert {:.3} Hz (rel {:.2}% > {:.2}%)",
        m.rate_hz,
        expected,
        rel_err * 100.0,
        limit * 100.0
    );
}

/// With an absolute refractory period `t_ref = 2 ms` at `I = 2.0 nA` and
/// `sigma_V = 5 mV` (`dt = 0.005 ms`), the noisy LIF firing rate matches
/// Siegert's `69.649 Hz` within ±3% (plus 3-SE allowance).
#[test]
fn noisy_lif_rate_with_refractory_matches_siegert() {
    let params = LifParams {
        refractory_ms: 2.0,
        ..LifParams::textbook()
    };
    let mu_mv = params.v_rest_mv + params.resistance_mohm * 2.0;
    let expected = siegert_rate_hz(params, mu_mv, SIGMA_V_MV);
    assert!((expected - 69.649).abs() / 69.649 <= 1.0e-4);

    let m = measure_noisy_rate(params, 2.0, SIGMA_V_MV, FINE_DT_MS, TARGET_SPIKES, 303);
    assert!(m.spikes >= TARGET_SPIKES);
    let rel_err = (m.rate_hz - expected).abs() / expected;
    let limit = 0.03 + 3.0 * m.rel_se;
    assert!(
        rel_err <= limit,
        "I=2.0 nA, t_ref=2 ms: simulated {:.3} Hz vs Siegert {:.3} Hz (rel {:.2}% > {:.2}%)",
        m.rate_hz,
        expected,
        rel_err * 100.0,
        limit * 100.0
    );
}

/// Below rheobase (`I = 1.0 nA < 1.5 nA`), a noiseless LIF neuron produces
/// zero spikes, whereas adding `sigma_V = 5 mV` white current noise drives
/// fluctuation-induced firing at Siegert's `17.342 Hz` within ±3% (plus 3-SE).
#[test]
fn noise_drives_firing_below_rheobase() {
    let params = LifParams::textbook();
    assert!(1.0 < params.rheobase_na());
    assert_eq!(params.analytic_firing_rate_hz(1.0), 0.0);

    // Confirm zero spikes without noise over 1,000 ms.
    let mut quiet = Lif::try_new(params).expect("valid textbook params");
    quiet.apply(LifInput::SetCurrentNa(1.0));
    for _ in 0..10_000 {
        quiet.try_step_ms(0.1).expect("positive dt_ms");
    }
    assert_eq!(
        quiet.state().spike_count,
        0,
        "noiseless neuron below rheobase must never fire"
    );

    let mu_mv = params.v_rest_mv + params.resistance_mohm * 1.0;
    let expected = siegert_rate_hz(params, mu_mv, SIGMA_V_MV);
    assert!((expected - 17.342).abs() / 17.342 <= 1.0e-4);

    let m = measure_noisy_rate(params, 1.0, SIGMA_V_MV, FINE_DT_MS, TARGET_SPIKES, 404);
    assert!(m.spikes >= TARGET_SPIKES);
    let rel_err = (m.rate_hz - expected).abs() / expected;
    let limit = 0.03 + 3.0 * m.rel_se;
    assert!(
        rel_err <= limit,
        "I=1.0 nA below rheobase: simulated {:.3} Hz vs Siegert {:.3} Hz (rel {:.2}% > {:.2}%)",
        m.rate_hz,
        expected,
        rel_err * 100.0,
        limit * 100.0
    );
}

/// Across the step-size ladder `dt = 0.04, 0.02, 0.01, 0.005 ms`, the
/// piecewise-constant white-noise crossing bias shrinks monotonically toward
/// Siegert (positive slope of `|error|` vs `sqrt(dt)`, Hansel et al. 1998),
/// reaching `<= 3%` relative error at `dt = 0.005 ms`.
#[test]
fn noisy_lif_rate_converges_to_siegert_as_dt_shrinks() {
    let params = LifParams::textbook();
    let current_na = 1.3;
    let mu_mv = params.v_rest_mv + params.resistance_mohm * current_na;
    let expected = siegert_rate_hz(params, mu_mv, SIGMA_V_MV);

    let dts = [0.04, 0.02, 0.01, 0.005];
    let seeds = [501u64, 502, 503, 504];
    let mut sqrt_dts = Vec::with_capacity(dts.len());
    let mut abs_rel_errs = Vec::with_capacity(dts.len());

    for (&dt, &seed) in dts.iter().zip(&seeds) {
        let m = measure_noisy_rate(params, current_na, SIGMA_V_MV, dt, TARGET_SPIKES, seed);
        let rel_err = (m.rate_hz - expected).abs() / expected;
        sqrt_dts.push(dt.sqrt());
        abs_rel_errs.push(rel_err);
    }

    for i in 1..abs_rel_errs.len() {
        assert!(
            abs_rel_errs[i] < abs_rel_errs[i - 1],
            "expected monotonic error drop from dt={} ({:.2}%) to dt={} ({:.2}%): all={abs_rel_errs:?}",
            dts[i - 1],
            abs_rel_errs[i - 1] * 100.0,
            dts[i],
            abs_rel_errs[i] * 100.0
        );
    }

    let slope = linear_slope(&sqrt_dts, &abs_rel_errs);
    assert!(
        slope > 0.0,
        "expected positive slope of |error| vs sqrt(dt), got {slope:.4} (errs={abs_rel_errs:?})"
    );

    let final_err_pct = abs_rel_errs[abs_rel_errs.len() - 1] * 100.0;
    assert!(
        final_err_pct <= 3.0,
        "final relative error at dt=0.005 ms was {final_err_pct:.2}% > 3%"
    );
}

/// With the firing threshold raised out of reach, the noisy LIF membrane is an
/// Ornstein–Uhlenbeck process whose stationary voltage standard deviation
/// matches `sigma_V / sqrt(2) = 3.5355 mV` within ±2%, directly pinning the
/// `1 / sqrt(dt)` white-noise scaling.
#[test]
fn subthreshold_voltage_std_matches_ornstein_uhlenbeck() {
    let params = LifParams {
        v_threshold_mv: 1000.0,
        ..LifParams::textbook()
    };
    let current_na = 1.0;
    let mu_mv = params.v_rest_mv + params.resistance_mohm * current_na;
    let sigma_i = current_noise_std_na(params, SIGMA_V_MV);
    let dt_ms = 0.05;

    let mut lif = Lif::try_new(params)
        .expect("valid params")
        .with_noise(606, sigma_i)
        .expect("valid noise");
    lif.apply(LifInput::SetCurrentNa(current_na));

    // Burn in for 10 * tau = 100 ms so the membrane reaches stationarity.
    for _ in 0..2_000 {
        lif.try_step_ms(dt_ms).expect("positive dt_ms");
    }

    // Sample for 500,000 ms (50,000 * tau) using Welford's online variance.
    let samples = 10_000_000u64;
    let mut mean = 0.0;
    let mut m2 = 0.0;
    for k in 1..=samples {
        lif.try_step_ms(dt_ms).expect("positive dt_ms");
        let v = lif.state().voltage_mv;
        let diff = v - mean;
        mean += diff / (k as f64);
        m2 += diff * (v - mean);
    }

    assert_eq!(
        lif.state().spike_count,
        0,
        "threshold should stay out of reach"
    );
    assert!(
        (mean - mu_mv).abs() <= 0.1,
        "stationary mean {mean:.4} mV drifted from {mu_mv:.4} mV"
    );

    let std_mv = (m2 / ((samples - 1) as f64)).sqrt();
    let expected_std = SIGMA_V_MV / 2.0_f64.sqrt(); // 3.5355339... mV
    assert!((expected_std - 3.5355).abs() < 1.0e-4);
    let rel_err = (std_mv - expected_std).abs() / expected_std;
    assert!(
        rel_err <= 0.02,
        "stationary OU std {std_mv:.5} mV vs {expected_std:.5} mV (rel {:.2}% > 2%)",
        rel_err * 100.0
    );
}
