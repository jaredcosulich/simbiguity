//! Semi-infinite solid under a periodic daily surface temperature swing
//! (Carslaw & Jaeger §2.6; Incropera §5.9).
//!
//! For a uniform wall driven at `T(0, t) = T_m + A·sin(ωt)`, the periodic
//! steady state is:
//!
//! - `T(x, t) = T_m + A·e^{−x/δ}·sin(ωt − x/δ)` with penetration depth
//!   `δ = √(2α/ω)`.
//! - Amplitude ratio `e^{−x/δ}` and time lag `(x/δ)/ω`.
//! - Surface heat flux `q″(t) = k·A·√(ω/α)·sin(ωt + π/4)`, leading the
//!   surface temperature by an eighth of a period (`3.000 h` for a day).

use alloc::vec;
use alloc::vec::Vec;
use core::f64::consts::{PI, TAU};
use std::sync::OnceLock;

use simbiguity_core::Seconds;

use crate::network::{LinkId, NodeId};

use super::{build_brick_wall_chain, interpolate_cell_profile, BrickWallChain, WALL_AREA};

const N_CELLS: usize = 400;
const DAY_SECONDS: f64 = 86_400.0;
const COARSE_DT_SECONDS: f64 = 300.0;
const COARSE_STEPS_PER_DAY: usize = 288;
const COARSE_SPINUP_DAYS: usize = 28;
const FINE_SPINUP_DAYS: usize = 1;
const DT_SECONDS: f64 = 60.0;
const STEPS_PER_DAY: usize = 1_440;
const T_MEAN: f64 = 283.15;
const SURFACE_AMPLITUDE: f64 = 10.0;

/// Fundamental harmonic extracted by projecting one whole period onto
/// `sin(ωt)` and `cos(ωt)`.
#[derive(Debug, Clone, Copy)]
struct HarmonicFit {
    amplitude: f64,
    lag_hours: f64,
    lead_hours: f64,
}

/// Converts whole-period Fourier sums `(Σ y·sin(ωt), Σ y·cos(ωt))` over
/// `sample_count` uniformly spaced samples at angular frequency `omega` (rad/s)
/// into amplitude, phase lag (hours), and phase lead (hours).
fn harmonic_from_projections(
    sum_sin: f64,
    sum_cos: f64,
    sample_count: f64,
    omega: f64,
) -> HarmonicFit {
    let a_sin = 2.0 * sum_sin / sample_count;
    let a_cos = 2.0 * sum_cos / sample_count;
    let amplitude = a_sin.hypot(a_cos);
    let lag_rad = (-a_cos).atan2(a_sin).rem_euclid(TAU);
    let lead_rad = a_cos.atan2(a_sin).rem_euclid(TAU);
    HarmonicFit {
        amplitude,
        lag_hours: (lag_rad / omega) / 3600.0,
        lead_hours: (lead_rad / omega) / 3600.0,
    }
}

/// Accumulates whole-day mean temperature and `sin`/`cos` Fourier projections
/// for every cell and the surface heat flux.
struct CycleAccumulator {
    cell_sum: Vec<f64>,
    cell_sum_sin: Vec<f64>,
    cell_sum_cos: Vec<f64>,
    flux_sum_sin: f64,
    flux_sum_cos: f64,
}

impl CycleAccumulator {
    /// Allocates zeroed accumulators for `n_cells` wall cells.
    fn new(n_cells: usize) -> Self {
        Self {
            cell_sum: vec![0.0; n_cells],
            cell_sum_sin: vec![0.0; n_cells],
            cell_sum_cos: vec![0.0; n_cells],
            flux_sum_sin: 0.0,
            flux_sum_cos: 0.0,
        }
    }

    /// Projects the current cell temperatures and surface heat flux onto
    /// `sin(phase)` and `cos(phase)`.
    fn record_sample(&mut self, chain: &BrickWallChain, surface_link: LinkId, phase: f64) {
        let s = phase.sin();
        let c = phase.cos();
        for (idx, &cell) in chain.cells.iter().enumerate() {
            let temp = chain.net.temperature(cell).unwrap();
            self.cell_sum[idx] += temp;
            let dt_cell = temp - T_MEAN;
            self.cell_sum_sin[idx] += dt_cell * s;
            self.cell_sum_cos[idx] += dt_cell * c;
        }
        let flux = chain.net.flow(surface_link).unwrap() / WALL_AREA;
        self.flux_sum_sin += flux * s;
        self.flux_sum_cos += flux * c;
    }

    /// Finalises the accumulated sums over `sample_count` steps into a
    /// [`PeriodicResult`].
    fn into_result(self, chain: &BrickWallChain, omega: f64, sample_count: f64) -> PeriodicResult {
        let delta = (2.0 * chain.alpha / omega).sqrt();
        let cell_mean = self
            .cell_sum
            .into_iter()
            .map(|sum| sum / sample_count)
            .collect();
        let surface_flux =
            harmonic_from_projections(self.flux_sum_sin, self.flux_sum_cos, sample_count, omega);
        PeriodicResult {
            dx: chain.dx,
            omega,
            alpha: chain.alpha,
            conductivity: chain.conductivity,
            delta,
            cell_mean,
            cell_sum_sin: self.cell_sum_sin,
            cell_sum_cos: self.cell_sum_cos,
            surface_flux,
        }
    }
}

/// Outcome of driving a 400-cell brick wall with a daily 10 K sinusoidal
/// surface temperature swing to periodic steady state and projecting the final
/// day's fundamental harmonic and mean.
struct PeriodicResult {
    dx: f64,
    omega: f64,
    alpha: f64,
    conductivity: f64,
    delta: f64,
    cell_mean: Vec<f64>,
    cell_sum_sin: Vec<f64>,
    cell_sum_cos: Vec<f64>,
    surface_flux: HarmonicFit,
}

impl PeriodicResult {
    /// Linearly interpolates the cycle-averaged temperature (K) at depth `x` (m).
    fn mean_at(&self, x: f64) -> f64 {
        interpolate_cell_profile(&self.cell_mean, self.dx, x)
    }

    /// Extracts the measured day's fundamental temperature harmonic at depth
    /// `x` (m) by linearly interpolating the adjacent cell Fourier projections.
    fn harmonic_at(&self, x: f64) -> HarmonicFit {
        let sum_sin = interpolate_cell_profile(&self.cell_sum_sin, self.dx, x);
        let sum_cos = interpolate_cell_profile(&self.cell_sum_cos, self.dx, x);
        harmonic_from_projections(sum_sin, sum_cos, STEPS_PER_DAY as f64, self.omega)
    }
}

/// Advances the brick wall by one backward-Euler step `dt_seconds` with the
/// surface driven to `T_MEAN + SURFACE_AMPLITUDE·sin(ωt)` at step end,
/// returning the step-end phase `ωt`.
fn advance_one_periodic_step(
    chain: &mut BrickWallChain,
    surface: NodeId,
    omega: f64,
    dt_seconds: f64,
    elapsed_seconds: &mut f64,
) -> f64 {
    *elapsed_seconds += dt_seconds;
    let phase = omega * *elapsed_seconds;
    let t_surf = T_MEAN + SURFACE_AMPLITUDE * phase.sin();
    chain.net.set_temperature(surface, t_surf).unwrap();
    chain.net.try_step(Seconds(dt_seconds)).unwrap();
    phase
}

/// Runs a 400-cell brick chain initially at `283.15 K` with its boundary
/// linked through a half-cell slab and driven to `283.15 + 10·sin(ωt)` at the
/// end of each backward-Euler step.
///
/// Starting a 1 m adiabatic-back brick wall uniformly at `T_m` under `sin(ωt)`
/// excites a slow DC start-up transient whose gravest mode decays with
/// `τ₁ = 4L²/(π²α) ≈ 10.45 days` (`+0.030 K` at 20 cm on day 8). Spinning up
/// for 28 coarse days (`dt = 300 s`) plus 1 fine settle day (`dt = 60 s`)
/// damps that mode below `0.004 K` before projecting day 30 at `dt = 60 s`.
fn run_daily_cycle() -> PeriodicResult {
    let mut chain = build_brick_wall_chain(N_CELLS, T_MEAN);
    let (surface, surface_link) = chain.attach_half_cell_surface(T_MEAN);

    let omega = TAU / DAY_SECONDS;
    let mut elapsed_seconds = 0.0;

    for _ in 0..(COARSE_SPINUP_DAYS * COARSE_STEPS_PER_DAY) {
        advance_one_periodic_step(
            &mut chain,
            surface,
            omega,
            COARSE_DT_SECONDS,
            &mut elapsed_seconds,
        );
    }
    for _ in 0..(FINE_SPINUP_DAYS * STEPS_PER_DAY) {
        advance_one_periodic_step(&mut chain, surface, omega, DT_SECONDS, &mut elapsed_seconds);
    }

    let mut accum = CycleAccumulator::new(N_CELLS);
    for _ in 0..STEPS_PER_DAY {
        let phase =
            advance_one_periodic_step(&mut chain, surface, omega, DT_SECONDS, &mut elapsed_seconds);
        accum.record_sample(&chain, surface_link, phase);
    }

    accum.into_result(&chain, omega, STEPS_PER_DAY as f64)
}

/// Memoised measured-day harmonic response shared across the periodic-surface
/// acceptance tests.
fn daily_cycle() -> &'static PeriodicResult {
    static RESULT: OnceLock<PeriodicResult> = OnceLock::new();
    RESULT.get_or_init(run_daily_cycle)
}

/// Asserts that the simulated temperature amplitude ratio at `depth_m` matches
/// the exact `e^{−x/δ}` damping factor (and `table_ratio`) within `max_rel_err`.
fn assert_amplitude_ratio_at_depth(
    sim: &PeriodicResult,
    depth_m: f64,
    table_ratio: f64,
    max_rel_err: f64,
) {
    let exact = (-depth_m / sim.delta).exp();
    assert!(
        (exact - table_ratio).abs() < 1e-6,
        "exact ratio at {depth_m:.2} m = {exact:.6}"
    );
    let ratio = sim.harmonic_at(depth_m).amplitude / SURFACE_AMPLITUDE;
    let rel = (ratio - exact).abs() / exact;
    assert!(
        rel <= max_rel_err,
        "amplitude ratio at {depth_m:.2} m = {ratio:.6}, exact = {exact:.6} (rel {:.3}%)",
        rel * 100.0
    );
}

/// Verifies `harmonic_from_projections` recovers amplitude, lag, and lead on
/// analytic pure-sine, lagged, leading, and zero signals.
#[test]
fn harmonic_from_projections_recovers_amplitude_and_phase() {
    let omega = TAU / DAY_SECONDS;
    let n = 1440;
    let project = |amp: f64, shift_hours: f64| -> HarmonicFit {
        let shift_rad = omega * shift_hours * 3600.0;
        let mut s_sum = 0.0;
        let mut c_sum = 0.0;
        for step in 1..=n {
            let phase = omega * (step as f64 * DT_SECONDS);
            let y = amp * (phase + shift_rad).sin();
            s_sum += y * phase.sin();
            c_sum += y * phase.cos();
        }
        harmonic_from_projections(s_sum, c_sum, n as f64, omega)
    };

    let in_phase = project(10.0, 0.0);
    assert!((in_phase.amplitude - 10.0).abs() < 1e-12);
    assert!(in_phase.lag_hours.min(24.0 - in_phase.lag_hours) < 1e-12);

    let leading = project(91.6, 3.0);
    assert!((leading.amplitude - 91.6).abs() < 1e-11);
    assert!((leading.lead_hours - 3.0).abs() < 1e-12);

    let lagging = project(4.0, -6.5);
    assert!((lagging.amplitude - 4.0).abs() < 1e-12);
    assert!((lagging.lag_hours - 6.5).abs() < 1e-12);

    let zero = harmonic_from_projections(0.0, 0.0, n as f64, omega);
    assert_eq!(zero.amplitude, 0.0);
}

/// At 10 cm into the brick wall, the daily temperature swing damps to
/// `e^{−0.10/δ} = 0.406651` (with `δ = 0.111136 m`) within `±1%`.
#[test]
fn daily_swing_at_ten_centimetres_is_e_to_the_minus_x_over_delta() {
    let sim = daily_cycle();
    assert!(
        (sim.delta - 0.111_136).abs() < 1e-6,
        "penetration depth δ = {:.6} m, expected 0.111136 m",
        sim.delta
    );
    assert_amplitude_ratio_at_depth(sim, 0.10, 0.406_651, 0.01);
}

/// At 20 cm into the brick wall, the daily temperature swing damps to
/// `e^{−0.20/δ} = 0.165365` within `±1%`.
#[test]
fn daily_swing_at_twenty_centimetres_is_e_to_the_minus_x_over_delta() {
    let sim = daily_cycle();
    assert_amplitude_ratio_at_depth(sim, 0.20, 0.165_365, 0.01);
}

/// The daily wave arrives `(x/δ)/ω` late: `3.43698 h` at 10 cm and
/// `6.87396 h` at 20 cm, each within `±1%`.
#[test]
fn daily_swing_arrives_x_over_delta_radians_late() {
    let sim = daily_cycle();
    for (depth_m, table_hours) in [(0.10, 3.436_98), (0.20, 6.873_96)] {
        let exact_hours = (depth_m / sim.delta) / sim.omega / 3600.0;
        assert!(
            (exact_hours - table_hours).abs() < 1e-5,
            "exact lag at {depth_m:.2} m = {exact_hours:.5} h"
        );
        let lag_hours = sim.harmonic_at(depth_m).lag_hours;
        let rel = (lag_hours - exact_hours).abs() / exact_hours;
        assert!(
            rel <= 0.01,
            "lag at {depth_m:.2} m = {lag_hours:.5} h, exact = {exact_hours:.5} h (rel {:.3}%)",
            rel * 100.0
        );
    }
}

/// The surface heat flux amplitude matches `k·A·√(ω/α) = 91.6206 W/m²`
/// within `±1%`.
#[test]
fn surface_heat_flux_amplitude_is_k_a_root_omega_over_alpha() {
    let sim = daily_cycle();
    let exact = sim.conductivity * SURFACE_AMPLITUDE * (sim.omega / sim.alpha).sqrt();
    assert!(
        (exact - 91.6206).abs() < 1e-4,
        "exact surface flux amplitude = {exact:.4} W/m²"
    );
    let flux_amp = sim.surface_flux.amplitude;
    let rel = (flux_amp - exact).abs() / exact;
    assert!(
        rel <= 0.01,
        "surface flux amplitude = {flux_amp:.4} W/m², exact = {exact:.4} W/m² (rel {:.3}%)",
        rel * 100.0
    );
}

/// The surface heat flux leads the surface temperature by `π/4` radians,
/// exactly one eighth of a day (`3.000 h`), within `±0.03 h`.
#[test]
fn surface_heat_flux_leads_the_surface_by_an_eighth_of_a_day() {
    let sim = daily_cycle();
    let exact_lead_hours = (0.25 * PI) / sim.omega / 3600.0;
    assert!(
        (exact_lead_hours - 3.0).abs() < 1e-12,
        "exact lead = {exact_lead_hours:.6} h"
    );
    let lead_hours = sim.surface_flux.lead_hours;
    assert!(
        (lead_hours - exact_lead_hours).abs() <= 0.03,
        "surface flux lead = {lead_hours:.5} h, exact = {exact_lead_hours:.5} h"
    );
}

/// Over a full daily cycle at 20 cm depth, the wall mean stays at the surface
/// mean `283.15 K` within `±0.01 K`.
#[test]
fn wall_mean_stays_at_the_surface_mean() {
    let sim = daily_cycle();
    let mean_20 = sim.mean_at(0.20);
    let expected_mean = 283.15;
    assert!(
        (mean_20 - expected_mean).abs() <= 0.01,
        "cycle mean at 0.20 m = {mean_20:.5} K, expected {expected_mean:.2} K"
    );
}
