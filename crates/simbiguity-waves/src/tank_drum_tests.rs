//! Bessel-zero normal-mode frequencies and inharmonic overtone ratios for a
//! 0.45 m circular drum carved out of [`crate::Tank`] walls.
//!
//! For a circular membrane of radius `a` with fixed boundary `u(a, θ) = 0`,
//! the eigenmodes are `J_m(j_{m,n} r / a) cos(m θ)` and
//! `J_m(j_{m,n} r / a) sin(m θ)` with continuum frequencies
//! `f_{m,n} = j_{m,n} · c / (2π a)` (Rayleigh, *The Theory of Sound*, vol. 1
//! §200; Morse & Ingard, *Theoretical Acoustics* §5.2).

use alloc::vec::Vec;
use core::f64::consts::PI;
use std::sync::OnceLock;

use crate::tank::{Tank, TankParams};
use crate::tank_modes_helpers::spectral_peak_hz;

const DRUM_RADIUS: f64 = 0.45;
const DRUM_CENTER: (f64, f64) = (0.5, 0.5);
const DRUM_SPACING: f64 = 0.005;
const DRUM_WAVE_SPEED: f64 = 1.0;
const DRUM_COURANT: f64 = 0.5;
const DRUM_DT: f64 = DRUM_COURANT * DRUM_SPACING / DRUM_WAVE_SPEED;

/// Subsample stride (`4 × 0.0025 s = 0.01 s`, 50 Hz Nyquist).
const SAMPLE_STRIDE: usize = 4;
const SAMPLE_DT: f64 = DRUM_DT * SAMPLE_STRIDE as f64;

/// 20,000 steps = 50.0 s (> 42 periods of f01 = 0.85053 Hz).
const TOTAL_STEPS: usize = 20_000;

/// Bessel zeros `j_{m,n}` (Abramowitz & Stegun, Table 9.5).
const J01: f64 = 2.404_825_557_695_773;
const J11: f64 = 3.831_705_970_207_512_5;
const J21: f64 = 5.135_622_301_840_683;
const J02: f64 = 5.520_078_110_286_311;

fn bessel_mode_hz(j_mn: f64) -> f64 {
    j_mn * DRUM_WAVE_SPEED / (2.0 * PI * DRUM_RADIUS)
}

fn build_drum_tank() -> Tank {
    let mut tank = Tank::new(TankParams {
        width: 1.0,
        height: 1.0,
        spacing: DRUM_SPACING,
        wave_speed: DRUM_WAVE_SPEED,
        dt: DRUM_DT,
        absorbing_width: 0.0,
    })
    .unwrap_or_else(|e| panic!("{e}"));
    tank.add_circular_rim(DRUM_CENTER.0, DRUM_CENTER.1, DRUM_RADIUS)
        .unwrap_or_else(|e| panic!("{e}"));
    tank
}

/// Runs a circular drum struck at `(sx, sy)` with drop radius `drop_r` and
/// returns the subsampled displacement history at probe `(px, py)`.
fn record_drum_probe(sx: f64, sy: f64, drop_r: f64, px: f64, py: f64) -> Vec<f64> {
    let mut tank = build_drum_tank();
    tank.drop_impulse(sx, sy, drop_r, 1.0)
        .unwrap_or_else(|e| panic!("{e}"));
    let (pi, pj) = tank.cell_at(px, py).unwrap_or_else(|e| panic!("{e}"));
    let probe_idx = pj * tank.nx() + pi;
    let mut samples = Vec::with_capacity(TOTAL_STEPS / SAMPLE_STRIDE + 1);
    samples.push(tank.field()[probe_idx]);
    for step in 1..=TOTAL_STEPS {
        tank.advance();
        if step % SAMPLE_STRIDE == 0 {
            samples.push(tank.field()[probe_idx]);
        }
    }
    samples
}

/// Cached probe frequencies measured from the three drum excitations so the
/// seven acceptance assertions share the underlying 50-second runs.
struct DrumSpectrum {
    f01: f64,
    f02: f64,
    f11_axis: f64,
    f11_diag: f64,
    f21: f64,
}

fn measured_drum_spectrum() -> &'static DrumSpectrum {
    static CACHE: OnceLock<DrumSpectrum> = OnceLock::new();
    CACHE.get_or_init(|| {
        let (cx, cy) = DRUM_CENTER;
        let offset = 0.48 * DRUM_RADIUS;

        // 1. Centred impulse excites only axisymmetric (0, n) modes.
        //    Probe slightly off-centre at r = 0.20a where both J0(j01 r/a)
        //    and J0(j02 r/a) have strong amplitude.
        let axisym = record_drum_probe(cx, cy, 0.08 * DRUM_RADIUS, cx + 0.12 * DRUM_RADIUS, cy);
        let f01 = spectral_peak_hz(&axisym, SAMPLE_DT, 0.70, 1.05);
        let f02 = spectral_peak_hz(&axisym, SAMPLE_DT, 1.75, 2.15);

        // 2. Off-centre impulse along +x at r = 0.48a excites (0,1), (1,1) cos,
        //    and (2,1) cos modes cleanly.
        let off_axis = record_drum_probe(cx + offset, cy, 0.12 * DRUM_RADIUS, cx + offset, cy);
        let f11_axis = spectral_peak_hz(&off_axis, SAMPLE_DT, 1.15, 1.55);
        let f21 = spectral_peak_hz(&off_axis, SAMPLE_DT, 1.65, 1.92);

        // 3. Off-centre impulse along the 45° diagonal probes the rotated (1,1)
        //    mode orientation against the axis-aligned one to bound any
        //    square-grid rotational split.
        let diag = offset / core::f64::consts::SQRT_2;
        let off_diag = record_drum_probe(
            cx + diag,
            cy + diag,
            0.12 * DRUM_RADIUS,
            cx + diag,
            cy + diag,
        );
        let f11_diag = spectral_peak_hz(&off_diag, SAMPLE_DT, 1.15, 1.55);

        DrumSpectrum {
            f01,
            f02,
            f11_axis,
            f11_diag,
            f21,
        }
    })
}

/// Acceptance test (required): circular drum overtone ratio `f11 / f01`
/// matches `j11 / j01 = 1.59334` within ±0.3%.
#[test]
fn circular_drum_overtone_ratio_11_over_01() {
    let s = measured_drum_spectrum();
    let expected = J11 / J01;
    assert!((expected - 1.59334).abs() < 1e-5);
    let measured = s.f11_axis / s.f01;
    let rel_err = (measured - expected).abs() / expected;
    assert!(
        rel_err <= 0.003,
        "f11/f01 = {measured:.5} vs {expected:.5} (rel err {:.4}%, f01={:.5}, f11={:.5})",
        rel_err * 100.0,
        s.f01,
        s.f11_axis
    );
}

/// Acceptance test (required): circular drum axisymmetric overtone ratio
/// `f02 / f01` matches `j02 / j01 = 2.29542` within ±0.3%.
#[test]
fn circular_drum_overtone_ratio_02_over_01() {
    let s = measured_drum_spectrum();
    let expected = J02 / J01;
    assert!((expected - 2.29542).abs() < 1e-5);
    let measured = s.f02 / s.f01;
    let rel_err = (measured - expected).abs() / expected;
    assert!(
        rel_err <= 0.003,
        "f02/f01 = {measured:.5} vs {expected:.5} (rel err {:.4}%, f01={:.5}, f02={:.5})",
        rel_err * 100.0,
        s.f01,
        s.f02
    );
}

/// Acceptance test (target): fundamental mode `(0,1)` rings within ±0.5% of
/// `j01 · c / (2π · 0.45) = 0.85053 Hz`.
#[test]
fn circular_drum_mode_01_frequency() {
    let s = measured_drum_spectrum();
    let expected = bessel_mode_hz(J01);
    assert!((expected - 0.85053).abs() < 1e-5);
    let rel_err = (s.f01 - expected).abs() / expected;
    assert!(
        rel_err <= 0.005,
        "f01 = {:.5} Hz vs {expected:.5} Hz (rel err {:.4}%)",
        s.f01,
        rel_err * 100.0
    );
}

/// Acceptance test (target): dipole mode `(1,1)` rings within ±0.5% of
/// `j11 · c / (2π · 0.45) = 1.35519 Hz`.
#[test]
fn circular_drum_mode_11_frequency() {
    let s = measured_drum_spectrum();
    let expected = bessel_mode_hz(J11);
    assert!((expected - 1.35519).abs() < 1e-5);
    let rel_err = (s.f11_axis - expected).abs() / expected;
    assert!(
        rel_err <= 0.005,
        "f11 = {:.5} Hz vs {expected:.5} Hz (rel err {:.4}%)",
        s.f11_axis,
        rel_err * 100.0
    );
}

/// Acceptance test (target): quadrupole mode `(2,1)` rings within ±0.5% of
/// `j21 · c / (2π · 0.45) = 1.81635 Hz`.
#[test]
fn circular_drum_mode_21_frequency() {
    let s = measured_drum_spectrum();
    let expected = bessel_mode_hz(J21);
    assert!((expected - 1.81635).abs() < 1e-5);
    let rel_err = (s.f21 - expected).abs() / expected;
    assert!(
        rel_err <= 0.005,
        "f21 = {:.5} Hz vs {expected:.5} Hz (rel err {:.4}%)",
        s.f21,
        rel_err * 100.0
    );
}

/// Acceptance test (target): second axisymmetric mode `(0,2)` rings within
/// ±0.5% of `j02 · c / (2π · 0.45) = 1.95233 Hz`.
#[test]
fn circular_drum_mode_02_frequency() {
    let s = measured_drum_spectrum();
    let expected = bessel_mode_hz(J02);
    assert!((expected - 1.95233).abs() < 1e-5);
    let rel_err = (s.f02 - expected).abs() / expected;
    assert!(
        rel_err <= 0.005,
        "f02 = {:.5} Hz vs {expected:.5} Hz (rel err {:.4}%)",
        s.f02,
        rel_err * 100.0
    );
}

/// Acceptance test (target): relative split of the degenerate `(1,1)` pair
/// (axis-aligned vs 45°-rotated orientation on the square grid) is ≤ 0.002.
#[test]
fn circular_drum_mode_11_degenerate_split() {
    let s = measured_drum_spectrum();
    let mean = 0.5 * (s.f11_axis + s.f11_diag);
    let split = (s.f11_axis - s.f11_diag).abs() / mean;
    assert!(
        split <= 0.002,
        "(1,1) split = {:.5} exceeds 0.002 (axis={:.5} Hz, diag={:.5} Hz)",
        split,
        s.f11_axis,
        s.f11_diag
    );
}
