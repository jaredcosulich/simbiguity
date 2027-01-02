//! Numerical dispersion verification for [`Line`]'s explicit leapfrog solver.
//!
//! For an ideal fixed-fixed 1D medium of length `L`, wave speed `c`, spacing
//! `dx`, and Courant number `C = c·dt/dx`, a standing mode with wavenumber
//! `k = n·π/L` oscillates under the centred second-order leapfrog update at
//!
//! ```text
//! ω_num = (2/dt) · asin(C · sin(k·dx/2))
//! ```
//!
//! Its relative error against the exact continuum frequency `ω = c·k` is
//! `−(1 − C²)(k·dx)²/24 + O(dx⁴)`: second-order convergent in `dx` for fixed
//! `C < 1`, and exact at the magic time step `C = 1`.

use core::f64::consts::PI;

use super::line_mode_test_helpers::{
    discrete_omega, measure_mode_omega, seed_pure_mode_with_stiffness, LENGTH, WAVE_SPEED,
};
use super::Line;
use crate::audio::SAMPLE_RATE;
use crate::{StringParams, WaveString};

const MIN_PERIODS: usize = 24;

/// Plain-steel middle-C piano wire reference parameters (Fletcher, 1964).
const PIANO_C4_LENGTH: f64 = 0.62;
const PIANO_C4_SPEED: f64 = 324.4212;
const PIANO_C4_STIFFNESS: f64 = 1.261886;
const PIANO_FINE_SEGMENTS: usize = 400;
const PIANO_FINE_DT: f64 = 1.0 / (44_100.0 * 25.0);

/// Builds an ideal fixed-fixed [`Line`] seeded with pure standing mode `mode`
/// (`sin(n·π·x/L)`).
fn seed_pure_mode(segments: usize, courant: f64, mode: u32) -> Line {
    let dx = LENGTH / segments as f64;
    let dt = courant * dx / WAVE_SPEED;
    seed_pure_mode_with_stiffness(LENGTH, WAVE_SPEED, 0.0, segments, dt, mode)
}

/// Exact continuum angular frequency `ω = n·π·c/L` for standing mode `mode`.
fn exact_omega(mode: u32) -> f64 {
    f64::from(mode) * PI * WAVE_SPEED / LENGTH
}

/// At `N = 32`, `C = 0.5`, both mode 1 and mode 4 oscillate at the closed-form
/// leapfrog frequency `(2/dt) · asin(C · sin(k·dx/2))` to within 1e-3 relative
/// error, measured over at least 20 periods.
#[test]
fn leapfrog_mode_frequency_matches_discrete_dispersion() {
    for mode in [1, 4] {
        let mut line = seed_pure_mode(32, 0.5, mode);
        let expected = discrete_omega(&line, mode);
        let (measured, periods) = measure_mode_omega(&mut line, mode, MIN_PERIODS);
        assert!(periods >= 20, "mode {mode}: only {periods} periods timed");
        let rel_gap = (measured - expected) / expected;
        assert!(
            (rel_gap - 0.0).abs() < 1e-3,
            "mode {mode}: measured ω={measured:.8} vs discrete ω={expected:.8} (rel gap {rel_gap:.3e})"
        );
    }
}

/// At fixed `C = 0.5`, refining the grid through `N = 16, 32, 64` reduces the
/// relative frequency error against `n·π·c/L` at second order in `dx`: both
/// `log2(e₁₆ / e₃₂)` and `log2(e₃₂ / e₆₄)` land within `2.0 ± 0.1`.
#[test]
fn leapfrog_converges_at_second_order_in_dx() {
    let exact = exact_omega(1);
    let mut errors = [0.0; 3];
    for (idx, segments) in [16, 32, 64].into_iter().enumerate() {
        let mut line = seed_pure_mode(segments, 0.5, 1);
        let (measured, periods) = measure_mode_omega(&mut line, 1, MIN_PERIODS);
        assert!(periods >= 20, "N={segments}: only {periods} periods timed");
        assert!(
            measured < exact,
            "N={segments}: expected flat numerical dispersion ({measured} < {exact})"
        );
        errors[idx] = (measured - exact).abs() / exact;
    }

    let order_16_32 = (errors[0] / errors[1]).log2();
    let order_32_64 = (errors[1] / errors[2]).log2();
    assert!(
        (order_16_32 - 2.0).abs() <= 0.1,
        "observed order 16→32 = {order_16_32:.4} (errors: {errors:?})"
    );
    assert!(
        (order_32_64 - 2.0).abs() <= 0.1,
        "observed order 32→64 = {order_32_64:.4} (errors: {errors:?})"
    );
}

/// At the magic time step `C = 1` (`N = 32`), the leapfrog scheme has zero
/// numerical dispersion: the measured frequency matches `n·π·c/L` to round-off
/// (relative error `< 1e-9`).
#[test]
fn leapfrog_is_exact_at_courant_one() {
    for mode in [1, 4] {
        let mut line = seed_pure_mode(32, 1.0, mode);
        let exact = exact_omega(mode);
        let (measured, periods) = measure_mode_omega(&mut line, mode, MIN_PERIODS);
        assert!(periods >= 20, "mode {mode}: only {periods} periods timed");
        let rel_err = (measured - exact) / exact;
        assert!(
            (rel_err - 0.0).abs() < 1e-9,
            "mode {mode}: measured ω={measured:.12} vs exact ω={exact:.12} (rel err {rel_err:.3e})"
        );
    }
}

/// Measures the fine-grid steel C4 piano string's pure standing mode `mode`
/// frequency in Hz over at least `MIN_PERIODS` periods.
fn measure_fine_piano_partial_hz(mode: u32) -> f64 {
    let mut line = seed_pure_mode_with_stiffness(
        PIANO_C4_LENGTH,
        PIANO_C4_SPEED,
        PIANO_C4_STIFFNESS,
        PIANO_FINE_SEGMENTS,
        PIANO_FINE_DT,
        mode,
    );
    let (omega, periods) = measure_mode_omega(&mut line, mode, MIN_PERIODS);
    assert!(periods >= 20, "mode {mode}: only {periods} periods timed");
    omega / (2.0 * PI)
}

/// Required acceptance test: a plain-steel middle-C piano wire's 10th partial
/// simulated on the fine grid (N = 400, dt = 1/1,102,500 s) matches Fletcher's
/// continuum prediction 2666.6313 Hz within ±0.05%.
#[test]
fn stiff_string_tenth_partial_matches_fletcher() {
    let expected = 2666.6313;
    let measured = measure_fine_piano_partial_hz(10);
    let rel_err = (measured - expected).abs() / expected;
    assert!(
        rel_err <= 5e-4,
        "measured f10={measured:.4} Hz vs Fletcher {expected:.4} Hz (rel err {rel_err:.5})"
    );
}

/// Target acceptance test: the same fine-grid steel C4 piano wire's
/// fundamental matches Fletcher's 261.6808 Hz within ±0.01%.
#[test]
fn stiff_string_fundamental_matches_fletcher() {
    let expected = 261.6808;
    let measured = measure_fine_piano_partial_hz(1);
    let rel_err = (measured - expected).abs() / expected;
    assert!(
        rel_err <= 1e-4,
        "measured f1={measured:.4} Hz vs Fletcher {expected:.4} Hz (rel err {rel_err:.5})"
    );
}

/// Target acceptance test: the simulated 10th-partial inharmonicity
/// `1200·log2(f10 / 10·f1)` on the fine grid lands within ±1.0 cent of
/// Fletcher's +32.65 cents.
#[test]
fn stiff_string_inharmonicity_in_cents_matches_fletcher() {
    let f1 = measure_fine_piano_partial_hz(1);
    let f10 = measure_fine_piano_partial_hz(10);
    let cents = 1200.0 * (f10 / (10.0 * f1)).log2();
    assert!(
        (cents - 32.65).abs() <= 1.0,
        "measured inharmonicity={cents:.3} cents vs Fletcher 32.65 cents"
    );
}

/// Target acceptance test: the fine-grid stiff string's measured 10th partial
/// matches `WaveString::discrete_harmonic(10)` (the scheme's own closed-form
/// dispersion prediction) to within 1e-4 relative error.
#[test]
fn stiff_string_mode_matches_discrete_dispersion() {
    let string = WaveString::new(StringParams {
        length: PIANO_C4_LENGTH,
        wave_speed: PIANO_C4_SPEED,
        stiffness: PIANO_C4_STIFFNESS,
        segments: PIANO_FINE_SEGMENTS,
        dt: PIANO_FINE_DT,
        ..StringParams::default()
    })
    .unwrap_or_else(|e| panic!("{e}"));
    let expected = string.discrete_harmonic(10);
    let measured = measure_fine_piano_partial_hz(10);
    let rel_err = (measured - expected).abs() / expected;
    assert!(
        rel_err <= 1e-4,
        "measured f10={measured:.6} Hz vs discrete_harmonic={expected:.6} Hz (rel err {rel_err:.3e})"
    );
}

/// Target acceptance test: at audio rate (44.1 kHz), `StringParams::for_audio_stiff`
/// plays all ten partials `n = 1..=10` of the steel C4 piano wire within 1.0
/// cent of Fletcher's continuum formula when timed directly from the solver.
#[test]
fn piano_string_at_audio_rate_partials_match_fletcher() {
    let params = StringParams::for_audio_stiff(
        PIANO_C4_LENGTH,
        PIANO_C4_SPEED,
        PIANO_C4_STIFFNESS,
        SAMPLE_RATE,
    )
    .unwrap_or_else(|e| panic!("{e}"));
    let string = WaveString::new(params).unwrap_or_else(|e| panic!("{e}"));
    let (solver_speed, solver_stiffness) = params
        .solver_warp
        .unwrap_or((params.wave_speed, params.stiffness));

    let mut max_err_cents = 0.0_f64;
    for mode in 1..=10 {
        let mut line = seed_pure_mode_with_stiffness(
            params.length,
            solver_speed,
            solver_stiffness,
            params.segments,
            params.dt,
            mode,
        );
        let (omega, periods) = measure_mode_omega(&mut line, mode, MIN_PERIODS);
        assert!(periods >= 20, "mode {mode}: only {periods} periods timed");
        let measured_hz = omega / (2.0 * PI);
        let fletcher_hz = string.harmonic(mode);
        let cents_err = (1200.0 * (measured_hz / fletcher_hz).log2()).abs();
        if cents_err > max_err_cents {
            max_err_cents = cents_err;
        }
        assert!(
            cents_err <= 1.0,
            "mode {mode}: measured={measured_hz:.4} Hz vs Fletcher={fletcher_hz:.4} Hz ({cents_err:.3} cents)"
        );
    }
    assert!(max_err_cents <= 1.0, "max_err_cents={max_err_cents:.3}");
}
