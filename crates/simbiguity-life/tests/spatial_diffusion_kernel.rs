//! Exact analytical 2D heat-kernel acceptance tests for pure spatial diffusion
//! in [`SpatialPopulations`].
//!
//! A point release of `N` individuals with diffusion coefficient `D` on an open
//! uniform 2D domain spreads as the Gaussian heat kernel:
//!
//! - per-axis variance `σ² = 2·D·t` (exact lattice identity on both explicit
//!   5-point and conservative implicit ADI paths while boundary reflection is
//!   negligible)
//! - mean-square displacement `⟨r²⟩ = 4·D·t`
//! - centre density `u(0, 0, t) = N / (4π·D·t)`
//! - fraction within radius `R` is `1 − exp(−R² / (4Dt))`, placing half the
//!   population inside `R½ = √(4Dt·ln 2)`.

use core::f64::consts::PI;

use simbiguity_core::Seconds;
use simbiguity_life::{HabitatCell, HabitatGrid, LocalDynamics, SpatialPopulations, SpeciesConfig};

const GRID_SIZE: usize = 257;
const CENTER_IDX: usize = GRID_SIZE / 2;
const CELL_SIZE: f64 = 0.25;
const DIFFUSION: f64 = 0.5;
const RELEASE_MASS: f64 = 1.0;
const TARGET_TIME: f64 = 10.0;
const EXPLICIT_DT: f64 = 0.02;
const ADI_DT: f64 = 0.5;

/// Advances `sim` through `duration` simulated seconds in fixed increments of `dt`.
fn step_for(sim: &mut SpatialPopulations, duration: f64, dt: f64) {
    let steps = (duration / dt).round() as usize;
    for _ in 0..steps {
        sim.try_step(Seconds(dt)).expect("valid diffusion step");
    }
}

/// Creates a 257×257 open uniform habitat (`dx = 0.25`), releases one
/// individual at the centre cell with `D = 0.5` under `DiffusionOnly`, and
/// steps to `t = 10.0` using fixed step size `dt`.
fn point_release(dt: f64) -> SpatialPopulations {
    let grid = HabitatGrid::new(GRID_SIZE, GRID_SIZE, CELL_SIZE).expect("valid grid");
    let open = HabitatCell::new(1.0, 1.0).expect("valid open habitat cell");
    let habitat = vec![open; grid.len()];
    let species = vec![SpeciesConfig::prey(DIFFUSION, 0.0, 0.0)];
    let mut sim =
        SpatialPopulations::with_dynamics(grid, habitat, species, LocalDynamics::DiffusionOnly)
            .expect("valid spatial populations");

    let (cx, cz) = grid.cell_center(CENTER_IDX, CENTER_IDX);
    sim.release(cx, cz, 0, RELEASE_MASS)
        .expect("valid centre release");

    step_for(&mut sim, TARGET_TIME, dt);
    sim
}

/// Computes `(mean_x, mean_z, var_x, var_z, r2)` from cell centres weighted by
/// per-cell population mass.
fn moments(sim: &SpatialPopulations) -> (f64, f64, f64, f64, f64) {
    let grid = sim.grid();
    let field = sim.species_slice(0).expect("species 0 exists");
    let area = grid.cell_area();

    let mut total_mass = 0.0;
    let mut sum_x = 0.0;
    let mut sum_z = 0.0;
    for iz in 0..grid.nz {
        let row = iz * grid.nx;
        for ix in 0..grid.nx {
            let w = field[row + ix] * area;
            let (wx, wz) = grid.cell_center(ix, iz);
            total_mass += w;
            sum_x += w * wx;
            sum_z += w * wz;
        }
    }
    let mean_x = sum_x / total_mass;
    let mean_z = sum_z / total_mass;

    let mut sum_dx2 = 0.0;
    let mut sum_dz2 = 0.0;
    for iz in 0..grid.nz {
        let row = iz * grid.nx;
        for ix in 0..grid.nx {
            let w = field[row + ix] * area;
            let (wx, wz) = grid.cell_center(ix, iz);
            let dx = wx - mean_x;
            let dz = wz - mean_z;
            sum_dx2 += w * dx * dx;
            sum_dz2 += w * dz * dz;
        }
    }
    let var_x = sum_dx2 / total_mass;
    let var_z = sum_dz2 / total_mass;
    let r2 = var_x + var_z;

    (mean_x, mean_z, var_x, var_z, r2)
}

/// Asserts that both per-axis variances of `sim` match `expected` within `rel_tol`.
fn assert_per_axis_variance(label: &str, sim: &SpatialPopulations, expected: f64, rel_tol: f64) {
    let (_, _, var_x, var_z, _) = moments(sim);
    let rel_x = (var_x - expected).abs() / expected;
    let rel_z = (var_z - expected).abs() / expected;
    assert!(
        rel_x <= rel_tol && rel_z <= rel_tol,
        "{label} per-axis variance ({var_x:.12}, {var_z:.12}) differed from {expected:.6} (rel err {rel_x:e}, {rel_z:e})"
    );
}

/// Explicit 5-point diffusion (`dt = 0.02`, 500 steps, `4·D·h/dx² = 0.64 <= 0.75`)
/// grows per-axis variance to `2·D·t = 10.000` within `<= 1e-9` relative error.
#[test]
fn released_herd_variance_grows_as_two_d_t_explicit() {
    let sim = point_release(EXPLICIT_DT);
    let expected = 10.0;
    assert!((expected - 2.0 * DIFFUSION * TARGET_TIME).abs() <= 1e-12);
    assert_per_axis_variance("explicit", &sim, expected, 1e-9);
}

/// Implicit conservative ADI diffusion (`dt = 0.5`, 20 steps, `4·D·h/dx² = 16`,
/// 25× above explicit CFL) grows per-axis variance to `2·D·t = 10.000` within
/// `<= 1e-9` relative error.
#[test]
fn released_herd_variance_grows_as_two_d_t_adi() {
    let sim = point_release(ADI_DT);
    let expected = 10.0;
    assert!((expected - 2.0 * DIFFUSION * TARGET_TIME).abs() <= 1e-12);
    assert_per_axis_variance("ADI", &sim, expected, 1e-9);
}

/// Mean-square displacement from the release point matches `4·D·t = 20.000`
/// within `<= 1e-9` relative error on both explicit and ADI paths.
#[test]
fn released_herd_mean_square_distance_is_four_d_t() {
    let expected = 20.0;
    assert!((expected - 4.0 * DIFFUSION * TARGET_TIME).abs() <= 1e-12);
    for (label, dt) in [("explicit", EXPLICIT_DT), ("adi", ADI_DT)] {
        let sim = point_release(dt);
        let (_, _, _, _, r2) = moments(&sim);
        let rel_err = (r2 - expected).abs() / expected;
        assert!(
            rel_err <= 1e-9,
            "{label} mean-square distance {r2:.12} differed from {expected:.6} (rel err {rel_err:e})"
        );
    }
}

/// Symmetry keeps the herd's mean position pinned at the release cell centre
/// within `<= 1e-9` length units on both explicit and ADI paths.
#[test]
fn released_herd_centre_stays_put() {
    let expected_offset = 0.0;
    for (label, dt) in [("explicit", EXPLICIT_DT), ("adi", ADI_DT)] {
        let sim = point_release(dt);
        let (cx, cz) = sim.grid().cell_center(CENTER_IDX, CENTER_IDX);
        let (mean_x, mean_z, _, _, _) = moments(&sim);
        let err_x = ((mean_x - cx) - expected_offset).abs();
        let err_z = ((mean_z - cz) - expected_offset).abs();
        assert!(
            err_x <= 1e-9 && err_z <= 1e-9,
            "{label} centre drifted from ({cx}, {cz}) to ({mean_x}, {mean_z}) (err {err_x:e}, {err_z:e})"
        );
    }
}

/// Explicit 5-point centre density at `t = 10` matches the 2D Gaussian heat
/// kernel peak `N / (4π·D·t) = 0.0159155` within `±0.5%`.
#[test]
fn released_herd_centre_density_matches_heat_kernel() {
    let sim = point_release(EXPLICIT_DT);
    let field = sim.species_slice(0).expect("species 0 exists");
    let actual = field[CENTER_IDX * GRID_SIZE + CENTER_IDX];
    let expected = RELEASE_MASS / (4.0 * PI * DIFFUSION * TARGET_TIME);
    assert!(
        (expected - 0.0159155).abs() < 1e-7,
        "closed-form heat-kernel peak {expected:.8} diverged from 0.0159155"
    );

    let rel_err = (actual - expected).abs() / expected;
    assert!(
        rel_err <= 0.005,
        "explicit centre density {actual:.8} differed from heat kernel {expected:.8} by {:.4}% (> 0.5%)",
        rel_err * 100.0
    );
}

/// Half the released herd lies within radius `R½ = √(4Dt·ln 2) = 3.72330` at
/// `t = 10` (`0.5000 ± 0.005`).
#[test]
fn half_the_herd_lies_within_root_four_d_t_ln_two() {
    let sim = point_release(EXPLICIT_DT);
    let (cx, cz) = sim.grid().cell_center(CENTER_IDX, CENTER_IDX);
    let r_half = (4.0 * DIFFUSION * TARGET_TIME * 2.0_f64.ln()).sqrt();
    assert!(
        (r_half - 3.72330).abs() < 1e-5,
        "closed-form half-mass radius {r_half:.6} diverged from 3.72330"
    );

    let frac = sim.population_in_circle(cx, cz, r_half, 0) / RELEASE_MASS;
    assert!(
        (frac - 0.5).abs() <= 0.005,
        "fraction inside R½ = {r_half:.5} was {frac:.6}, expected 0.5000 ± 0.005"
    );
}

/// Doubling elapsed time from `t = 10` to `t = 20` on the ADI path doubles the
/// per-axis variance (`var(20) / var(10) = 2.0000` within `<= 1e-9` relative).
#[test]
fn variance_doubles_when_time_doubles() {
    let mut sim = point_release(ADI_DT);
    let (_, _, var_x_10, var_z_10, _) = moments(&sim);

    step_for(&mut sim, TARGET_TIME, ADI_DT);
    let (_, _, var_x_20, var_z_20, _) = moments(&sim);

    let ratio_x = var_x_20 / var_x_10;
    let ratio_z = var_z_20 / var_z_10;
    let rel_x = (ratio_x - 2.0).abs() / 2.0;
    let rel_z = (ratio_z - 2.0).abs() / 2.0;
    assert!(
        rel_x <= 1e-9 && rel_z <= 1e-9,
        "ADI variance ratio var(20)/var(10) = ({ratio_x:.12}, {ratio_z:.12}), expected 2.0 (rel err {rel_x:e}, {rel_z:e})"
    );
}
