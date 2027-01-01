//! Semi-infinite solid with sudden surface temperature change (Incropera §5.7).

use alloc::vec::Vec;
use core::f64::consts::PI;

use crate::materials::wall;

use super::{build_brick_wall_chain, BRICK, WALL_AREA};

const SEMI_INF_FO_L: f64 = 0.01;
const SEMI_INF_T_INIT: f64 = 293.15;
const SEMI_INF_T_SURF: f64 = 373.15;

/// Error function `erf(η)` summed from its 30-term Maclaurin series.
/// Converges well past `1e-12` for all `|η| ≤ 1.0`.
fn erf_maclaurin(eta: f64) -> f64 {
    let mut sum = 0.0;
    let mut term = eta;
    for n in 0..30 {
        sum += term / (2 * n + 1) as f64;
        term *= -eta * eta / (n + 1) as f64;
    }
    2.0 / PI.sqrt() * sum
}

/// Outcome of stepping a semi-infinite brick wall to `Fo_L = 0.01`.
struct SemiInfiniteResult {
    dx: f64,
    time: f64,
    alpha: f64,
    conductivity: f64,
    surface_flux: f64,
    cell_temps: Vec<f64>,
}

impl SemiInfiniteResult {
    /// Dimensionless temperature `θ = (T − T_s)/(T_i − T_s)` at similarity
    /// coordinate `η = x / (2√(αt))`, linearly interpolated between cell centres.
    fn theta_at_eta(&self, eta: f64) -> f64 {
        let x = 2.0 * eta * (self.alpha * self.time).sqrt();
        let pos = x / self.dx - 0.5;
        let idx = pos.floor() as usize;
        let frac = pos - idx as f64;
        let temp = self.cell_temps[idx] * (1.0 - frac) + self.cell_temps[idx + 1] * frac;
        (temp - SEMI_INF_T_SURF) / (SEMI_INF_T_INIT - SEMI_INF_T_SURF)
    }
}

/// Builds an `n_cells`-cell brick chain with a fixed-temperature surface linked
/// through a half-cell slab and an adiabatic far face, then steps at
/// `Fo_cell = 0.25` to `Fo_L = 0.01`.
fn run_semi_infinite_wall(n_cells: usize) -> SemiInfiniteResult {
    let mut chain = build_brick_wall_chain(n_cells, SEMI_INF_T_INIT);
    let surface = chain.net.add_boundary(SEMI_INF_T_SURF).unwrap();
    let surface_link = chain
        .net
        .link(
            surface,
            chain.cells[0],
            wall(BRICK, WALL_AREA, 0.5 * chain.dx).unwrap(),
        )
        .unwrap();

    chain.step_to_fourier(SEMI_INF_FO_L);

    let cell_temps = chain
        .cells
        .iter()
        .map(|&id| chain.net.temperature(id).unwrap())
        .collect();
    let surface_flux = chain.net.flow(surface_link).unwrap() / WALL_AREA;
    SemiInfiniteResult {
        dx: chain.dx,
        time: chain.net.time(),
        alpha: chain.alpha,
        conductivity: chain.conductivity,
        surface_flux,
        cell_temps,
    }
}

/// A 400-cell brick wall with a suddenly raised surface matches `erf(0.25) = 0.276326`
/// within `1e-4` at `Fo_L = 0.01`, and the Maclaurin series matches the table to `1e-6`.
#[test]
fn erf_profile_matches_at_eta_0_25() {
    let exact = erf_maclaurin(0.25);
    assert!((exact - 0.276_326).abs() < 1e-6, "erf(0.25) = {exact}");
    let sim = run_semi_infinite_wall(400);
    let theta = sim.theta_at_eta(0.25);
    assert!(
        (theta - exact).abs() < 1e-4,
        "theta(0.25) = {theta:.6}, exact = {exact:.6}"
    );
}

/// A 400-cell brick wall with a suddenly raised surface matches `erf(0.5) = 0.520500`
/// within `1e-4` at `Fo_L = 0.01`, and the Maclaurin series matches the table to `1e-6`.
#[test]
fn erf_profile_matches_at_eta_0_5() {
    let exact = erf_maclaurin(0.5);
    assert!((exact - 0.520_500).abs() < 1e-6, "erf(0.5) = {exact}");
    let sim = run_semi_infinite_wall(400);
    let theta = sim.theta_at_eta(0.5);
    assert!(
        (theta - exact).abs() < 1e-4,
        "theta(0.5) = {theta:.6}, exact = {exact:.6}"
    );
}

/// A 400-cell brick wall with a suddenly raised surface matches `erf(1.0) = 0.842701`
/// within `1e-4` at `Fo_L = 0.01`, and the Maclaurin series matches the table to `1e-6`.
#[test]
fn erf_profile_matches_at_eta_1_0() {
    let exact = erf_maclaurin(1.0);
    assert!((exact - 0.842_701).abs() < 1e-6, "erf(1.0) = {exact}");
    let sim = run_semi_infinite_wall(400);
    let theta = sim.theta_at_eta(1.0);
    assert!(
        (theta - exact).abs() < 1e-4,
        "theta(1.0) = {theta:.6}, exact = {exact:.6}"
    );
}

/// The boundary link's heat flux into the 400-cell brick wall matches the exact
/// semi-infinite surface flux `q″ = k·(T_s − T_i) / √(π·α·t)` within `1e-3` relative.
#[test]
fn sudden_surface_heat_flux_matches_k_delta_t_over_root_pi_alpha_t() {
    let sim = run_semi_infinite_wall(400);
    let exact_flux =
        sim.conductivity * (SEMI_INF_T_SURF - SEMI_INF_T_INIT) / (PI * sim.alpha * sim.time).sqrt();
    let ratio = sim.surface_flux / exact_flux;
    assert!(
        (ratio - 1.0).abs() < 1e-3,
        "flux ratio = {ratio:.6} (sim = {:.4}, exact = {exact_flux:.4})",
        sim.surface_flux
    );
}

/// Halving `Δx` at fixed `Fo_cell = 0.25` (so `Δt ∝ Δx²`) cuts the semi-infinite
/// profile max error by at least `3.5×` at each refinement (`N = 200 → 400 → 800`),
/// proving second-order spatial convergence.
#[test]
fn erf_profile_error_shrinks_at_second_order() {
    let etas = [0.25, 0.5, 1.0];
    let exact: [f64; 3] = [erf_maclaurin(0.25), erf_maclaurin(0.5), erf_maclaurin(1.0)];
    let max_err = |n: usize| -> f64 {
        let sim = run_semi_infinite_wall(n);
        etas.iter()
            .zip(exact)
            .map(|(&eta, ex)| (sim.theta_at_eta(eta) - ex).abs())
            .fold(0.0_f64, f64::max)
    };
    let e200 = max_err(200);
    let e400 = max_err(400);
    let e800 = max_err(800);
    assert!(
        e200 / e400 >= 3.5,
        "200->400 ratio {:.3} (e200={e200:.3e}, e400={e400:.3e})",
        e200 / e400
    );
    assert!(
        e400 / e800 >= 3.5,
        "400->800 ratio {:.3} (e400={e400:.3e}, e800={e800:.3e})",
        e400 / e800
    );
}
