//! Brunt–Väisälä internal gravity wave acceptance tests for the Boussinesq
//! stable-fluids solver (`Fluid`).
//!
//! A stably stratified 2 m × 1 m box of air (`Γ = dT/dy = 30 K/m`, periodic in
//! x, solid walls at floor and ceiling) has Brunt–Väisälä buoyancy frequency
//! `N = √(g·β·Γ) = 1.002216 rad/s`. A standing internal gravity wave with
//! wavenumbers `(k_x, k_y)` oscillates at
//!
//! ```text
//! ω = N · k_x / √(k_x² + k_y²)
//! ```
//!
//! (Tritton, *Physical Fluid Dynamics*, 2nd ed., ch. 14; Gill,
//! *Atmosphere–Ocean Dynamics*, 1982, §6.5).

use std::f64::consts::PI;
use std::sync::OnceLock;

use simbiguity_fluids::wake::upward_zero_crossings;
use simbiguity_fluids::{Boundary, Fluid, FluidParams};

const NX: usize = 64;
const NY: usize = 32;
const CELL_SIZE: f64 = 1.0 / 32.0;
const DT: f64 = 0.01;
const BOX_WIDTH: f64 = (NX as f64) * CELL_SIZE;
const BOX_HEIGHT: f64 = (NY as f64) * CELL_SIZE;
const GAMMA: f64 = 30.0;
const V_PEAK: f64 = 1e-3;

/// Summary of one internal gravity wave simulation run.
struct WaveRun {
    omega_measured: f64,
    omega_expected: f64,
    periods_measured: usize,
    third_peak_ratio: f64,
    max_divergence: f64,
}

/// Builds the 64 × 32 × 1 stably stratified box parameters (`x` periodic,
/// `y` walls, inviscid, adiabatic, tight pressure tolerance so the hydrostatic
/// balance cancels to well below `1e-9 m/s`).
fn stratified_params() -> FluidParams {
    let mut p = FluidParams::air(NX, NY, 1, CELL_SIZE, DT);
    p.boundaries.x = [Boundary::Periodic; 2];
    p.boundaries.y = [Boundary::Wall; 2];
    p.viscosity = 0.0;
    p.vorticity = 0.0;
    p.cooling_rate = 0.0;
    p.smoke_weight = 0.0;
    p.pressure_tolerance = 1e-12;
    p
}

/// Brunt–Väisälä buoyancy frequency `N = √(g · β · Γ)` (rad/s) computed from
/// the solver's own physical constants.
fn brunt_vaisala_frequency(params: &FluidParams, gamma: f64) -> f64 {
    (params.gravity * params.thermal_expansion * gamma).sqrt()
}

/// Closed-form internal gravity wave dispersion `ω = N · k_x / √(k_x² + k_y²)`
/// (rad/s) for horizontal wavenumber `kx` and vertical wavenumber `ky`.
fn theoretical_omega(params: &FluidParams, gamma: f64, kx: f64, ky: f64) -> f64 {
    let n = brunt_vaisala_frequency(params, gamma);
    n * kx / kx.hypot(ky)
}

/// Initializes the stably stratified box `T(y) = T_amb + Γ·(y − H/2)` and,
/// when `mode_x` is `Some(m)`, seeds the divergence-free standing velocity mode
/// from streamfunction `ψ = (V_PEAK / k_x) sin(k_x x) sin(π y / H)`.
fn init_stratified_box(mode_x: Option<usize>) -> Fluid {
    let params = stratified_params();
    let ambient = params.ambient_temperature;
    let mut fluid = Fluid::new(params).expect("valid stratified params");
    fluid.set_temperature_field(|[_, y, _]| ambient + GAMMA * (y - 0.5 * BOX_HEIGHT));

    if let Some(m) = mode_x {
        let kx = 2.0 * PI * (m as f64) / BOX_WIDTH;
        let ky = PI / BOX_HEIGHT;
        let u_amp = V_PEAK * (ky / kx);
        fluid.set_velocity_field(|[x, y, _]| {
            [
                u_amp * (kx * x).sin() * (ky * y).cos(),
                -V_PEAK * (kx * x).cos() * (ky * y).sin(),
                0.0,
            ]
        });
    }
    fluid
}

/// Projects the vertical velocity `u[1]` onto `cos(k_x x) · sin(π y / H)` over
/// all interior y faces, returning the normalized mode amplitude `a(t)` (m/s).
fn project_vertical_mode(fluid: &Fluid, kx: f64) -> f64 {
    let grid = fluid.grid();
    let h = grid.spacing();
    let ky = PI / BOX_HEIGHT;
    let v = &fluid.fields().u[1];
    let mut dot = 0.0;
    let mut norm2 = 0.0;
    for j in 1..NY {
        let y = (j as f64) * h;
        let sy = (ky * y).sin();
        for i in 0..NX {
            let x = (i as f64 + 0.5) * h;
            let basis = (kx * x).cos() * sy;
            dot += v[grid.face(1, i, j, 0)] * basis;
            norm2 += basis * basis;
        }
    }
    dot / norm2
}

/// Runs horizontal mode `mode_x` (`k_x = 2π·mode_x / L_x`, `k_y = π / H`) for
/// at least 3.6 theoretical periods, measures `ω` from linearly interpolated
/// upward zero crossings of `a(t)` via [`upward_zero_crossings`], and measures
/// `|a|` at the third full-period peak relative to `|a(0)|`.
fn run_internal_wave(mode_x: usize) -> WaveRun {
    let kx = 2.0 * PI * (mode_x as f64) / BOX_WIDTH;
    let ky = PI / BOX_HEIGHT;
    let mut fluid = init_stratified_box(Some(mode_x));
    let omega_expected = theoretical_omega(fluid.params(), GAMMA, kx, ky);
    let period_expected = 2.0 * PI / omega_expected;
    let total_steps = ((3.6 * period_expected) / DT).ceil() as usize;

    let mut times = Vec::with_capacity(total_steps + 1);
    let mut amps = Vec::with_capacity(total_steps + 1);
    times.push(0.0);
    amps.push(project_vertical_mode(&fluid, kx));

    let mut max_divergence = 0.0_f64;
    for step in 0..total_steps {
        let stats = fluid.advance();
        assert!(
            stats.converged,
            "mode {mode_x} pressure solve failed at step {step} (residual={:.3e})",
            stats.residual
        );
        max_divergence = max_divergence.max(fluid.max_divergence());
        times.push(fluid.fields().time);
        amps.push(project_vertical_mode(&fluid, kx));
    }

    let crossings = upward_zero_crossings(&times, &amps);
    assert!(
        crossings.len() >= 4,
        "mode {mode_x}: expected >= 4 upward zero crossings (>= 3 periods), got {}",
        crossings.len()
    );
    let periods_measured = crossings.len() - 1;
    let mean_period = (crossings[periods_measured] - crossings[0]) / (periods_measured as f64);
    let omega_measured = 2.0 * PI / mean_period;

    // Peak |a(t)| around t = 3 * mean_period (after three full oscillation periods).
    let win_lo = 2.75 * mean_period;
    let win_hi = 3.25 * mean_period;
    let third_peak = times
        .iter()
        .zip(&amps)
        .filter(|(&t, _)| t >= win_lo && t <= win_hi)
        .map(|(_, &a)| a.abs())
        .fold(0.0_f64, f64::max);
    let a0 = amps[0].abs();
    assert!(
        a0 > 0.0,
        "mode {mode_x}: initial mode amplitude must be > 0"
    );

    WaveRun {
        omega_measured,
        omega_expected,
        periods_measured,
        third_peak_ratio: third_peak / a0,
        max_divergence,
    }
}

/// Shared deterministic mode-1 run cached across the three mode-1 assertions
/// and the mode-2/mode-1 dispersion ratio check.
fn cached_mode_1() -> &'static WaveRun {
    static RUN: OnceLock<WaveRun> = OnceLock::new();
    RUN.get_or_init(|| run_internal_wave(1))
}

/// A linearly stratified box of air at rest (`T = T_amb + Γ·(y − H/2)`, zero
/// initial velocity) has purely hydrostatic buoyancy that the pressure
/// projection cancels completely, keeping max `|u|` over all faces `<= 1e-9 m/s`
/// after 10 s (1000 steps).
#[test]
fn stratified_box_at_rest_stays_at_rest() {
    let mut fluid = init_stratified_box(None);
    let steps = (10.0 / DT).round() as usize;
    for step in 0..steps {
        let stats = fluid.advance();
        assert!(
            stats.converged,
            "rest-state pressure solve failed at step {step} (residual={:.3e})",
            stats.residual
        );
    }
    let max_speed = fluid
        .fields()
        .u
        .iter()
        .flatten()
        .map(|v| v.abs())
        .fold(0.0_f64, f64::max);
    assert!(
        max_speed <= 1e-9,
        "stratified box at rest drifted: max |u| = {max_speed:.3e} m/s (> 1e-9 m/s)"
    );
}

/// Mode 1 (`k_x = π`, `k_y = π`) of a stably stratified 2 m × 1 m air box
/// oscillates at the Brunt–Väisälä internal-wave dispersion frequency
/// `ω₁ = N·π/√(2π²) = 0.708674 rad/s` within ±1% over at least three periods.
#[test]
fn internal_wave_mode_1_oscillates_at_brunt_vaisala_dispersion() {
    let params = stratified_params();
    let n_bv = brunt_vaisala_frequency(&params, GAMMA);
    assert!(
        (n_bv - 1.002216).abs() < 1e-5,
        "Brunt-Vaisala N = {n_bv:.6} differs from 1.002216"
    );

    let run = cached_mode_1();
    assert!(
        (run.omega_expected - 0.708674).abs() < 1e-5,
        "closed-form omega_1 = {:.6} differs from 0.708674",
        run.omega_expected
    );
    assert!(run.periods_measured >= 3);
    assert!(
        run.max_divergence <= 1e-9,
        "mode 1 max_divergence = {:.3e}",
        run.max_divergence
    );

    let rel_err = (run.omega_measured - run.omega_expected).abs() / run.omega_expected;
    assert!(
        rel_err <= 0.01,
        "mode 1 omega = {:.6} rad/s differs from {:.6} rad/s by {:.3}% (> 1%)",
        run.omega_measured,
        run.omega_expected,
        rel_err * 100.0
    );
}

/// The ratio of mode 2 (`k_x = 2π`, `k_y = π`) to mode 1 (`k_x = π`, `k_y = π`)
/// internal-wave frequencies matches `(2/√5)/(1/√2) = 1.264911` within ±1%,
/// proving the anisotropic `k_x / |k|` dispersion rather than a single
/// buoyancy constant.
#[test]
fn internal_wave_mode_2_over_mode_1_frequency_ratio() {
    let run_1 = cached_mode_1();
    let run_2 = run_internal_wave(2);
    assert!(
        (run_2.omega_expected - 0.896409).abs() < 1e-5,
        "closed-form omega_2 = {:.6} differs from 0.896409",
        run_2.omega_expected
    );

    let expected_ratio = run_2.omega_expected / run_1.omega_expected;
    assert!(
        (expected_ratio - 1.264911).abs() < 1e-5,
        "closed-form omega_2/omega_1 = {expected_ratio:.6} differs from 1.264911"
    );

    let measured_ratio = run_2.omega_measured / run_1.omega_measured;
    let rel_err = (measured_ratio - expected_ratio).abs() / expected_ratio;
    assert!(
        rel_err <= 0.01,
        "omega_2/omega_1 = {measured_ratio:.6} differs from {expected_ratio:.6} by {:.3}% (> 1%)",
        rel_err * 100.0
    );
}

/// Tight-band target check on mode 1: measured `ω₁` matches the closed-form
/// Brunt–Väisälä dispersion `0.708674 rad/s` within ±0.2%.
#[test]
fn internal_wave_mode_1_frequency_within_tight_band() {
    let run = cached_mode_1();
    let rel_err = (run.omega_measured - run.omega_expected).abs() / run.omega_expected;
    assert!(
        rel_err <= 0.002,
        "mode 1 omega = {:.6} rad/s differs from {:.6} rad/s by {:.4}% (> 0.2%)",
        run.omega_measured,
        run.omega_expected,
        rel_err * 100.0
    );
}

/// Advisory damping check on mode 1: with small amplitude (`|v| = 1e-3 m/s`,
/// inviscid, adiabatic), the standing internal wave retains at least 90% of
/// its initial mode amplitude after three full oscillation periods.
#[test]
fn internal_wave_keeps_its_amplitude() {
    let run = cached_mode_1();
    assert!(
        run.third_peak_ratio >= 0.9,
        "mode 1 amplitude ratio after 3 periods = {:.4} (< 0.9)",
        run.third_peak_ratio
    );
}
