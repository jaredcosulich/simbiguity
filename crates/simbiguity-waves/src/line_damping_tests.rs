//! Damped ringing-frequency and logarithmic-decrement acceptance tests for
//! [`Line`]'s centred explicit leapfrog solver.
//!
//! For the damped 1D wave equation `y_tt + 2σ·y_t = c²·y_xx` on a fixed–fixed
//! string of length `L`, each normal mode `n` with undamped angular frequency
//! `ω_n = n·π·c/L` behaves as an exact underdamped harmonic oscillator
//! (Morse & Ingard §4.3; Kinsler et al. §2.9):
//!
//! - damped angular frequency `ω_d,n = √(ω_n² − σ²)`
//! - envelope decay `e^(−σ·t)` with the same `σ` for every mode
//! - ratio of successive same-sign peaks `e^(−2π·σ / ω_d,n)`
//!
//! With `L = 1 m`, `c = 100 m/s` (`f₁ = 50 Hz`) and heavy damping
//! `σ = 0.6·ω₁`, the fundamental forms a 3-4-5 triangle and rings at
//! `0.8 × 50 = 40.000 Hz` with peak ratio `e^(−3π/2) ≈ 0.00898329`, while the
//! second mode rings at `√(4 − 0.36) × 50 ≈ 95.3939 Hz` with peak ratio
//! `≈ 0.138627`, widening `f₂/f₁` from 2 to `2.38485`.

use alloc::vec::Vec;
use core::f64::consts::PI;

use super::line_mode_test_helpers::{
    measure_mode_omega, seed_pure_mode_with_stiffness, LENGTH, WAVE_SPEED,
};
use super::Line;

const SEGMENTS: usize = 64;
const COURANT: f64 = 0.5;
const DAMPING_RATIO: f64 = 0.6;
const DAMPED_MIN_PERIODS: usize = 6;
const MAX_PEAK_STEPS: usize = 10_000;

/// Fundamental undamped frequency `f₁ = c / (2L)` in Hz.
fn fundamental_hz() -> f64 {
    WAVE_SPEED / (2.0 * LENGTH)
}

/// Heavy damping rate `σ = 0.6·ω₁` in s⁻¹.
fn heavy_sigma() -> f64 {
    DAMPING_RATIO * PI * WAVE_SPEED / LENGTH
}

/// Exact continuum damped frequency `√(ω_n² − σ²) / (2π)` in Hz.
fn exact_damped_hz(mode: u32) -> f64 {
    let n = f64::from(mode);
    (n * n - DAMPING_RATIO * DAMPING_RATIO).sqrt() * fundamental_hz()
}

/// Exact ratio of successive same-sign peaks `e^(−2π·σ / ω_d,n)`.
fn exact_peak_ratio(mode: u32) -> f64 {
    let omega_d = 2.0 * PI * exact_damped_hz(mode);
    (-2.0 * PI * heavy_sigma() / omega_d).exp()
}

/// Builds a fixed–fixed [`Line`] (`N = 64`, `C = 0.5`, `σ = 0.6·π·c/L`) seeded
/// with pure standing mode `mode` at zero initial velocity.
fn seed_damped_mode(mode: u32) -> Line {
    let dx = LENGTH / SEGMENTS as f64;
    let dt = COURANT * dx / WAVE_SPEED;
    let mut line = seed_pure_mode_with_stiffness(LENGTH, WAVE_SPEED, 0.0, SEGMENTS, dt, mode);
    line.params.damping = heavy_sigma();
    line
}

/// Measures the damped ringing frequency of `mode` in Hz from zero crossings at
/// the first antinode.
fn measure_damped_hz(mode: u32) -> f64 {
    let mut line = seed_damped_mode(mode);
    let (omega_d, periods) = measure_mode_omega(&mut line, mode, DAMPED_MIN_PERIODS);
    assert!(
        periods >= DAMPED_MIN_PERIODS,
        "mode {mode}: only {periods} periods timed"
    );
    omega_d / (2.0 * PI)
}

/// Estimates the true peak height of a 3-point local maximum `(y0, y1, y2)`
/// sampled at equal steps via quadratic vertex interpolation, falling back to
/// `y1` when curvature is non-negative.
fn parabolic_peak(y0: f64, y1: f64, y2: f64) -> f64 {
    let denom = y0 - 2.0 * y1 + y2;
    if denom < 0.0 {
        let delta = 0.5 * (y0 - y2) / denom;
        y1 - 0.25 * (y0 - y2) * delta
    } else {
        y1
    }
}

/// Measures the ratio of the first two positive peaks after release at the
/// first antinode `x = L / (2n)` using 3-point parabolic interpolation.
fn measure_peak_ratio(mode: u32) -> f64 {
    let mut line = seed_damped_mode(mode);
    let x_probe = line.params().length / (2.0 * f64::from(mode));
    let mut y0 = line.sample(x_probe).unwrap_or_else(|e| panic!("{e}"));
    line.advance();
    let mut y1 = line.sample(x_probe).unwrap_or_else(|e| panic!("{e}"));
    let mut peaks = Vec::with_capacity(2);

    for _ in 2..=MAX_PEAK_STEPS {
        line.advance();
        let y2 = line.sample(x_probe).unwrap_or_else(|e| panic!("{e}"));
        if y1 > 0.0 && y1 >= y0 && y1 >= y2 && (y1 > y0 || y1 > y2) {
            peaks.push(parabolic_peak(y0, y1, y2));
            if peaks.len() == 2 {
                return peaks[1] / peaks[0];
            }
        }
        y0 = y1;
        y1 = y2;
    }

    panic!(
        "mode {mode}: expected 2 positive peaks within {MAX_PEAK_STEPS} steps, found {}",
        peaks.len()
    );
}

/// `parabolic_peak` recovers the exact quadratic vertex for symmetric and
/// off-centre peaks and falls back to `y1` on a flat plateau.
#[test]
fn parabolic_peak_recovers_quadratic_vertex_and_handles_flat_plateau() {
    assert!((parabolic_peak(3.0, 5.0, 3.0) - 5.0).abs() < 1e-12);
    // f(t) = 10 - 2*(t - 0.25)^2 sampled at t = -1, 0, +1 has exact peak 10.
    assert!((parabolic_peak(6.875, 9.875, 8.875) - 10.0).abs() < 1e-12);
    assert_eq!(parabolic_peak(4.0, 4.0, 4.0), 4.0);
}

/// Required acceptance test: at `σ = 0.6·ω₁`, the 50 Hz fundamental rings at
/// `√(1 − 0.36)·50 = 40.000 Hz` within ±0.1%.
#[test]
fn heavily_damped_fundamental_rings_at_forty_hertz() {
    let expected = 40.000;
    assert!((exact_damped_hz(1) - expected).abs() < 1e-4);
    let measured = measure_damped_hz(1);
    let rel_err = (measured - expected).abs() / expected;
    assert!(
        rel_err <= 1e-3,
        "measured f1={measured:.6} Hz vs exact {expected:.6} Hz (rel err {rel_err:.5})"
    );
}

/// Required acceptance test: at `σ = 0.6·ω₁`, the 100 Hz second mode rings at
/// `√(4 − 0.36)·50 = 95.3939 Hz` within ±0.1%.
#[test]
fn heavily_damped_second_mode_rings_at_root_of_four_minus_point_three_six() {
    let expected = 95.3939;
    assert!((exact_damped_hz(2) - expected).abs() < 1e-4);
    let measured = measure_damped_hz(2);
    let rel_err = (measured - expected).abs() / expected;
    assert!(
        rel_err <= 1e-3,
        "measured f2={measured:.6} Hz vs exact {expected:.6} Hz (rel err {rel_err:.5})"
    );
}

/// Required acceptance test: successive same-sign peaks of the heavily damped
/// fundamental fall by `e^(−3π/2) = 0.00898329` within ±1%.
#[test]
fn damped_fundamental_peaks_fall_by_e_to_the_minus_three_pi_over_two() {
    let expected = 0.00898329;
    assert!((exact_peak_ratio(1) - expected).abs() < 1e-7);
    let measured = measure_peak_ratio(1);
    let rel_err = (measured - expected).abs() / expected;
    assert!(
        rel_err <= 1e-2,
        "measured ratio={measured:.8} vs exact {expected:.8} (rel err {rel_err:.5})"
    );
}

/// Required acceptance test: successive same-sign peaks of the second mode
/// decay with the same `σ`, giving ratio `e^(−2π·σ/ω_d,2) = 0.138627` within
/// ±1%.
#[test]
fn damped_second_mode_peaks_fall_by_the_same_sigma() {
    let expected = 0.138627;
    assert!((exact_peak_ratio(2) - expected).abs() < 1e-6);
    let measured = measure_peak_ratio(2);
    let rel_err = (measured - expected).abs() / expected;
    assert!(
        rel_err <= 1e-2,
        "measured ratio={measured:.8} vs exact {expected:.8} (rel err {rel_err:.5})"
    );
}

/// Required acceptance test: heavy damping flattens the fundamental far more
/// than the second mode, raising `f₂/f₁` from the undamped ratio 2 to
/// `√(4 − 0.36) / 0.8 = 2.38487` within ±0.2%.
#[test]
fn damping_flattens_the_fundamental_more_than_the_overtone() {
    let expected = 2.38487;
    assert!((exact_damped_hz(2) / exact_damped_hz(1) - expected).abs() < 1e-4);
    let f1 = measure_damped_hz(1);
    let f2 = measure_damped_hz(2);
    let ratio = f2 / f1;
    assert!(
        ratio > 2.0,
        "expected damped f2/f1 ({ratio:.6}) to exceed undamped ratio 2.0"
    );
    let rel_err = (ratio - expected).abs() / expected;
    assert!(
        rel_err <= 2e-3,
        "measured f2/f1={ratio:.6} vs exact {expected:.6} (rel err {rel_err:.5})"
    );
}
