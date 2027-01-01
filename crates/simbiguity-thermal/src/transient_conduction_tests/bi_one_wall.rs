//! Plane wall with surface convection at Biot number `Bi = 1` (Incropera §5.5).

use alloc::vec::Vec;
use core::f64::consts::PI;

use crate::network::LinkKind;

use super::{build_brick_wall_chain, WALL_AREA, WALL_LENGTH};

const BI_ONE_T_INIT: f64 = 373.15;
const BI_ONE_T_INF: f64 = 293.15;

/// One eigenmode `(ζ_n, C_n)` of the convective plane-wall series at `Bi = 1`.
struct BiOneEigen {
    zeta: f64,
    coeff: f64,
}

/// Solves the first 200 positive roots of `ζ·tan(ζ) = 1` by bisection on each
/// branch `ζ_n = (n−1)π + u`, `u ∈ (0, π/2)`, and computes `C_n`.
fn bi_one_eigenmodes() -> Vec<BiOneEigen> {
    let mut modes = Vec::with_capacity(200);
    for n in 1..=200 {
        let base = (n - 1) as f64 * PI;
        let mut lo = 0.0;
        let mut hi = 0.5 * PI;
        for _ in 0..80 {
            let mid = 0.5 * (lo + hi);
            if (base + mid) * mid.sin() - mid.cos() < 0.0 {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        let zeta = base + 0.5 * (lo + hi);
        let coeff = 4.0 * zeta.sin() / (2.0 * zeta + (2.0 * zeta).sin());
        modes.push(BiOneEigen { zeta, coeff });
    }
    modes
}

/// Sums the 200-term `Bi = 1` plane-wall eigenfunction series at Fourier number
/// `fo`, returning `(θ₀, θ_s, Q/Q₀)`.
fn bi_one_series(fo: f64) -> (f64, f64, f64) {
    let modes = bi_one_eigenmodes();
    let mut theta_centre = 0.0;
    let mut theta_surface = 0.0;
    let mut remaining_energy = 0.0;
    for m in &modes {
        let term = m.coeff * (-m.zeta * m.zeta * fo).exp();
        theta_centre += term;
        theta_surface += term * m.zeta.cos();
        remaining_energy += term * m.zeta.sin() / m.zeta;
    }
    (theta_centre, theta_surface, 1.0 - remaining_energy)
}

/// Outcome of stepping a `Bi = 1` convective brick half-wall to Fourier number `fo`.
struct BiOneResult {
    theta_centre: f64,
    theta_surface: f64,
    energy_fraction: f64,
}

/// Builds an `n_cells`-cell brick half-wall (adiabatic centre plane at cell 0,
/// series half-cell conduction + convection film at cell `n_cells - 1` with
/// `Bi = h·L/k = 1`) and steps at `Fo_cell = 0.25` to `fo`.
fn run_bi_one_wall(n_cells: usize, fo: f64) -> BiOneResult {
    let mut chain = build_brick_wall_chain(n_cells, BI_ONE_T_INIT);
    let ambient = chain.net.add_boundary(BI_ONE_T_INF).unwrap();
    let h = chain.conductivity / WALL_LENGTH;
    let r_cond = chain.dx / (2.0 * chain.conductivity * WALL_AREA);
    let r_conv = 1.0 / (h * WALL_AREA);
    chain
        .net
        .link(
            chain.cells[n_cells - 1],
            ambient,
            LinkKind::Conductance(1.0 / (r_cond + r_conv)),
        )
        .unwrap();

    let initial_energy = chain.net.stored_energy();
    let ambient_energy = n_cells as f64 * chain.cell_cap * BI_ONE_T_INF;

    chain.step_to_fourier(fo);

    let t_centre = chain.net.temperature(chain.cells[0]).unwrap();
    let t_last = chain.net.temperature(chain.cells[n_cells - 1]).unwrap();
    let t_surface = (r_conv * t_last + r_cond * BI_ONE_T_INF) / (r_cond + r_conv);
    let delta_t = BI_ONE_T_INIT - BI_ONE_T_INF;
    let theta_centre = (t_centre - BI_ONE_T_INF) / delta_t;
    let theta_surface = (t_surface - BI_ONE_T_INF) / delta_t;
    let energy_fraction =
        (initial_energy - chain.net.stored_energy()) / (initial_energy - ambient_energy);
    BiOneResult {
        theta_centre,
        theta_surface,
        energy_fraction,
    }
}

/// A 100-cell `Bi = 1` brick half-wall matches the eigenfunction series centre
/// temperature `θ₀ = 0.950642` at `Fo = 0.2` within `1e-4`, and the first mode
/// matches `ζ₁ = 0.860334`, `C₁ = 1.119132` to `1e-6`.
#[test]
fn bi_one_wall_centre_at_fo_0_2() {
    let modes = bi_one_eigenmodes();
    assert!((modes[0].zeta - 0.860_334).abs() < 1e-6);
    assert!((modes[0].coeff - 1.119_132).abs() < 1e-6);
    let (exact, _, _) = bi_one_series(0.2);
    assert!((exact - 0.950_642).abs() < 1e-6, "exact = {exact}");
    let sim = run_bi_one_wall(100, 0.2);
    assert!(
        (sim.theta_centre - exact).abs() < 1e-4,
        "theta_centre = {:.6}, exact = {exact:.6}",
        sim.theta_centre
    );
}

/// A 100-cell `Bi = 1` brick half-wall matches the eigenfunction series centre
/// temperature `θ₀ = 0.772526` at `Fo = 0.5` within `1e-4`.
#[test]
fn bi_one_wall_centre_at_fo_0_5() {
    let (exact, _, _) = bi_one_series(0.5);
    assert!((exact - 0.772_526).abs() < 1e-6, "exact = {exact}");
    let sim = run_bi_one_wall(100, 0.5);
    assert!(
        (sim.theta_centre - exact).abs() < 1e-4,
        "theta_centre = {:.6}, exact = {exact:.6}",
        sim.theta_centre
    );
}

/// A 100-cell `Bi = 1` brick half-wall matches the eigenfunction series centre
/// temperature `θ₀ = 0.533859` at `Fo = 1.0` within `1e-4` (with the one-term
/// approximation `C₁·exp(−ζ₁²)` agreeing within `1e-5`).
#[test]
fn bi_one_wall_centre_at_fo_1_0() {
    let modes = bi_one_eigenmodes();
    let one_term = modes[0].coeff * (-modes[0].zeta * modes[0].zeta).exp();
    let (exact, _, _) = bi_one_series(1.0);
    assert!((exact - 0.533_859).abs() < 1e-6, "exact = {exact}");
    assert!((one_term - exact).abs() < 1e-5, "one_term = {one_term}");
    let sim = run_bi_one_wall(100, 1.0);
    assert!(
        (sim.theta_centre - exact).abs() < 1e-4,
        "theta_centre = {:.6}, exact = {exact:.6}",
        sim.theta_centre
    );
}

/// A 100-cell `Bi = 1` brick half-wall matches the eigenfunction series surface
/// temperature `θ_s = 0.643391` at `Fo = 0.2` within `1e-4`.
#[test]
fn bi_one_wall_surface_at_fo_0_2() {
    let (_, exact, _) = bi_one_series(0.2);
    assert!((exact - 0.643_391).abs() < 1e-6, "exact = {exact}");
    let sim = run_bi_one_wall(100, 0.2);
    assert!(
        (sim.theta_surface - exact).abs() < 1e-4,
        "theta_surface = {:.6}, exact = {exact:.6}",
        sim.theta_surface
    );
}

/// A 100-cell `Bi = 1` brick half-wall matches the eigenfunction series surface
/// temperature `θ_s = 0.504522` at `Fo = 0.5` within `1e-4`.
#[test]
fn bi_one_wall_surface_at_fo_0_5() {
    let (_, exact, _) = bi_one_series(0.5);
    assert!((exact - 0.504_522).abs() < 1e-6, "exact = {exact}");
    let sim = run_bi_one_wall(100, 0.5);
    assert!(
        (sim.theta_surface - exact).abs() < 1e-4,
        "theta_surface = {:.6}, exact = {exact:.6}",
        sim.theta_surface
    );
}

/// A 100-cell `Bi = 1` brick half-wall matches the eigenfunction series surface
/// temperature `θ_s = 0.348177` at `Fo = 1.0` within `1e-4`.
#[test]
fn bi_one_wall_surface_at_fo_1_0() {
    let (_, exact, _) = bi_one_series(1.0);
    assert!((exact - 0.348_177).abs() < 1e-6, "exact = {exact}");
    let sim = run_bi_one_wall(100, 1.0);
    assert!(
        (sim.theta_surface - exact).abs() < 1e-4,
        "theta_surface = {:.6}, exact = {exact:.6}",
        sim.theta_surface
    );
}

/// A 100-cell `Bi = 1` brick half-wall matches the eigenfunction series energy
/// fraction `Q/Q₀ = 0.318895` at `Fo = 0.5` within `1e-4` using `stored_energy`.
#[test]
fn bi_one_wall_energy_fraction_at_fo_0_5() {
    let (_, _, exact) = bi_one_series(0.5);
    assert!((exact - 0.318_895).abs() < 1e-6, "exact = {exact}");
    let sim = run_bi_one_wall(100, 0.5);
    assert!(
        (sim.energy_fraction - exact).abs() < 1e-4,
        "energy_fraction = {:.6}, exact = {exact:.6}",
        sim.energy_fraction
    );
}

/// A 100-cell `Bi = 1` brick half-wall matches the eigenfunction series energy
/// fraction `Q/Q₀ = 0.529603` at `Fo = 1.0` within `1e-4` using `stored_energy`.
#[test]
fn bi_one_wall_energy_fraction_at_fo_1_0() {
    let (_, _, exact) = bi_one_series(1.0);
    assert!((exact - 0.529_603).abs() < 1e-6, "exact = {exact}");
    let sim = run_bi_one_wall(100, 1.0);
    assert!(
        (sim.energy_fraction - exact).abs() < 1e-4,
        "energy_fraction = {:.6}, exact = {exact:.6}",
        sim.energy_fraction
    );
}
