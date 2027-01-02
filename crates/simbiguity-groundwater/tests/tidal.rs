//! Transient Ferris (1951) / Jacob (1950) tidal propagation benchmarks for
//! `simbiguity-groundwater`, validating `Aquifer::step_transient` and
//! time-varying Dirichlet boundary heads (`Aquifer::set_left_head`) against the
//! analytical sinusoidal damping and phase-lag laws in a confined aquifer.

use std::f64::consts::{PI, TAU};

use simbiguity_groundwater::{Aquifer, AquiferConfig, AquiferMode};

const NX: usize = 400;
const DX_M: f64 = 10.0;
const THICKNESS_M: f64 = 10.0;
const CONDUCTIVITY_M_S: f64 = 1.0e-4;
const TRANSMISSIVITY_M2_S: f64 = CONDUCTIVITY_M_S * THICKNESS_M; // 1e-3 m^2/s
const STORATIVITY: f64 = 1.0e-4;
const INITIAL_HEAD_M: f64 = 50.0;
const TIDE_PERIOD_S: f64 = 12.42 * 3600.0; // 44,712 s (M2 semidiurnal tide)
const TIDE_AMPLITUDE_M: f64 = 1.0;
const STEPS_PER_TIDE: usize = 720;
const SETTLE_TIDES: usize = 6;
const MEASURE_TIDES: usize = 2;

/// Harmonic amplitude (m) and phase lag (s) measured at a distance inland from
/// the tidally driven left boundary.
#[derive(Debug, Clone, Copy)]
struct HarmonicResponse {
    amplitude_m: f64,
    lag_s: f64,
}

/// Ferris (1951) tidal damping length `L_d = sqrt(t_0 * T / (pi * S))` (m).
fn damping_length_m() -> f64 {
    (TIDE_PERIOD_S * TRANSMISSIVITY_M2_S / (PI * STORATIVITY)).sqrt()
}

/// Linearly interpolates hydraulic head at distance `x_m` inland from the
/// fixed-head left cell (`col = 0` sits at `x = 0`, cell `c` at `x = c * dx`).
fn head_at_x(aq: &Aquifer, x_m: f64) -> f64 {
    let pos = x_m / DX_M;
    let c0 = pos.floor() as usize;
    let frac = pos - c0 as f64;
    let h0 = aq.head_at(c0, 0).expect("left interpolation cell");
    let h1 = aq.head_at(c0 + 1, 0).expect("right interpolation cell");
    h0 + frac * (h1 - h0)
}

/// Builds the `400 × 1`, `dx = 10 m` confined tidal strip initialised at
/// `INITIAL_HEAD_M` with the left boundary fixed at `INITIAL_HEAD_M`.
fn confined_tidal_strip() -> Aquifer {
    let mut cfg = AquiferConfig::new(
        NX,
        1,
        DX_M,
        AquiferMode::Confined {
            thickness_m: THICKNESS_M,
        },
        CONDUCTIVITY_M_S,
    );
    cfg.storativity = STORATIVITY;
    cfg.initial_head_m = INITIAL_HEAD_M;

    let mut aq = Aquifer::new(cfg).expect("confined tidal strip constructs");
    aq.set_left_head(INITIAL_HEAD_M)
        .expect("initial left tidal head");
    aq
}

/// Converts discrete Fourier sine/cosine projection sums over `sample_count`
/// uniformly spaced samples at angular frequency `omega` (rad/s) into the
/// harmonic amplitude (m) and phase lag (s) in `[0, 2*pi / omega)`.
fn harmonic_from_projections(
    sum_sin: f64,
    sum_cos: f64,
    sample_count: f64,
    omega: f64,
) -> HarmonicResponse {
    let a_sin = 2.0 * sum_sin / sample_count;
    let a_cos = 2.0 * sum_cos / sample_count;
    let amplitude_m = a_sin.hypot(a_cos);
    let lag_rad = (-a_cos).atan2(a_sin).rem_euclid(TAU);
    let lag_s = lag_rad / omega;
    HarmonicResponse { amplitude_m, lag_s }
}

/// Drives a 4 km (`400 × 1`, `dx = 10 m`) confined aquifer with a 1 m
/// semidiurnal sinusoidal tide on the left edge for 6 settling tides followed
/// by 2 measurement tides, extracting amplitude and phase lag at each inland
/// distance in `xs_m` via Fourier projection at `omega = 2*pi / t_0`.
fn run_tidal_harmonics<const K: usize>(xs_m: [f64; K]) -> [HarmonicResponse; K] {
    let mut aq = confined_tidal_strip();
    let dt = TIDE_PERIOD_S / STEPS_PER_TIDE as f64;
    let omega = TAU / TIDE_PERIOD_S;
    let settle_steps = SETTLE_TIDES * STEPS_PER_TIDE;
    let total_steps = (SETTLE_TIDES + MEASURE_TIDES) * STEPS_PER_TIDE;

    let mut sum_sin = [0.0; K];
    let mut sum_cos = [0.0; K];

    for step in 1..=total_steps {
        let t_next = step as f64 * dt;
        let phase = omega * t_next;
        let h_tide = INITIAL_HEAD_M + TIDE_AMPLITUDE_M * phase.sin();
        aq.set_left_head(h_tide)
            .expect("update left boundary to tide at t_{n+1}");
        aq.step_transient(dt)
            .expect("backward-Euler tidal step succeeds");

        if step > settle_steps {
            let s = phase.sin();
            let c = phase.cos();
            for (idx, &x_m) in xs_m.iter().enumerate() {
                let dh = head_at_x(&aq, x_m) - INITIAL_HEAD_M;
                sum_sin[idx] += dh * s;
                sum_cos[idx] += dh * c;
            }
        }
    }

    let sample_count = (MEASURE_TIDES * STEPS_PER_TIDE) as f64;
    std::array::from_fn(|idx| {
        harmonic_from_projections(sum_sin[idx], sum_cos[idx], sample_count, omega)
    })
}

/// Verifies `harmonic_from_projections` recovers exact amplitude and phase lag
/// across zero lag, one-radian lag, two-radian lag (`t_0 / pi`), and scaled
/// amplitudes on synthetic sinusoidal signals.
#[test]
fn harmonic_from_projections_recovers_known_amplitude_and_lag() {
    let dt = TIDE_PERIOD_S / STEPS_PER_TIDE as f64;
    let omega = TAU / TIDE_PERIOD_S;
    let samples = MEASURE_TIDES * STEPS_PER_TIDE;
    let cases = [
        (1.0, 0.0),
        ((-1.0_f64).exp(), TIDE_PERIOD_S / TAU),
        ((-2.0_f64).exp(), TIDE_PERIOD_S / PI),
        (0.25, 0.75 * TIDE_PERIOD_S),
    ];

    for (amp, lag_s) in cases {
        let mut sum_sin = 0.0;
        let mut sum_cos = 0.0;
        for step in 1..=samples {
            let t = step as f64 * dt;
            let phase = omega * t;
            let signal = amp * (omega * (t - lag_s)).sin();
            sum_sin += signal * phase.sin();
            sum_cos += signal * phase.cos();
        }
        let resp = harmonic_from_projections(sum_sin, sum_cos, samples as f64, omega);
        assert!(
            (resp.amplitude_m - amp).abs() <= 1.0e-12,
            "amplitude mismatch: got {:.15} vs {amp:.15}",
            resp.amplitude_m
        );
        let lag_err = (resp.lag_s - lag_s)
            .abs()
            .min((resp.lag_s - lag_s - TIDE_PERIOD_S).abs())
            .min((resp.lag_s - lag_s + TIDE_PERIOD_S).abs());
        assert!(
            lag_err <= 1.0e-9,
            "lag mismatch for lag_s={lag_s}: got {:.9} s (err {lag_err:.3e} s)",
            resp.lag_s
        );
    }
}

/// At two damping lengths inland (`x = 2 * L_d ≈ 754.5 m`), the confined
/// aquifer head swing matches Ferris's analytical attenuation
/// `A(2*L_d) / A = exp(-2) ≈ 0.13534` within `±2%`.
#[test]
fn tidal_amplitude_two_damping_lengths_inland_matches_ferris() {
    let l_d = damping_length_m();
    assert!(
        (l_d - 377.26).abs() / 377.26 <= 1.0e-4,
        "L_d = {l_d:.4} m must match table value 377.26 m within 1e-4"
    );

    let expected = (-2.0_f64).exp();
    assert!(
        (expected - 0.13534).abs() / 0.13534 <= 1.0e-4,
        "exp(-2) = {expected:.6} must match table value 0.13534 within 1e-4"
    );

    let [resp] = run_tidal_harmonics([2.0 * l_d]);
    let ratio = resp.amplitude_m / TIDE_AMPLITUDE_M;
    let rel = (ratio - expected).abs() / expected;
    assert!(
        rel <= 0.02,
        "amplitude ratio at 2*L_d was {ratio:.6} vs Ferris exp(-2) = {expected:.6} (rel {:.2}% > 2%)",
        rel * 100.0
    );
}

/// At one damping length inland (`x = L_d ≈ 377.3 m`), the confined aquifer
/// head swing matches Ferris's analytical attenuation
/// `A(L_d) / A = exp(-1) ≈ 0.36788` within `±2%`.
#[test]
fn tidal_amplitude_one_damping_length_inland_matches_ferris() {
    let l_d = damping_length_m();
    let expected = (-1.0_f64).exp();
    assert!(
        (expected - 0.36788).abs() / 0.36788 <= 1.0e-4,
        "exp(-1) = {expected:.6} must match table value 0.36788 within 1e-4"
    );

    let [resp] = run_tidal_harmonics([l_d]);
    let ratio = resp.amplitude_m / TIDE_AMPLITUDE_M;
    let rel = (ratio - expected).abs() / expected;
    assert!(
        rel <= 0.02,
        "amplitude ratio at L_d was {ratio:.6} vs Ferris exp(-1) = {expected:.6} (rel {:.2}% > 2%)",
        rel * 100.0
    );
}

/// At two damping lengths inland (`x = 2 * L_d`), the tidal peak arrives
/// `lag(2*L_d) = t_0 / pi ≈ 14,232 s` (`3.9534 h`) after the boundary tide,
/// matching Ferris (1951) within `±2%`.
#[test]
fn tidal_lag_two_damping_lengths_inland_matches_ferris() {
    let l_d = damping_length_m();
    let expected_lag_s = TIDE_PERIOD_S / PI;
    assert!(
        (expected_lag_s - 14_232.0).abs() / 14_232.0 <= 1.0e-4,
        "t_0/pi = {expected_lag_s:.3} s must match table value 14232 s within 1e-4"
    );

    let [resp] = run_tidal_harmonics([2.0 * l_d]);
    let rel = (resp.lag_s - expected_lag_s).abs() / expected_lag_s;
    assert!(
        rel <= 0.02,
        "phase lag at 2*L_d was {:.2} s vs Ferris t_0/pi = {expected_lag_s:.2} s (rel {:.2}% > 2%)",
        resp.lag_s,
        rel * 100.0
    );
}

/// The tidal wave travels inland at constant phase speed, so the phase lag at
/// `2 * L_d` is twice the phase lag at `L_d` (`lag(2*L_d) / lag(L_d) = 2.0`)
/// within `±2%`.
#[test]
fn tidal_lag_grows_linearly_inland() {
    let l_d = damping_length_m();
    let [at_1ld, at_2ld] = run_tidal_harmonics([l_d, 2.0 * l_d]);
    let ratio = at_2ld.lag_s / at_1ld.lag_s;
    let expected = 2.0;
    let rel = (ratio - expected).abs() / expected;
    assert!(
        rel <= 0.02,
        "lag(2*L_d)/lag(L_d) was {ratio:.5} (lags {:.2} s / {:.2} s) vs {expected:.3} (rel {:.2}% > 2%)",
        at_2ld.lag_s,
        at_1ld.lag_s,
        rel * 100.0
    );
}
