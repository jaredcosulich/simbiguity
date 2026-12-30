//! Analytic heat-kernel verification for the shared 5-point and 9-point
//! diffusion stencils.
//!
//! Pins the exact discrete variance identity (`σ² = 2·k·N` per axis),
//! continuous 2D Gaussian heat-kernel agreement, equal-radius isotropy of the
//! 9-point Mehrstellen stencil over the 5-point stencil, and zero-flux mass
//! conservation under clamped boundaries.

use alloc::vec;
use alloc::vec::Vec;
use core::f64::consts::PI;

use crate::float::exp;

use super::{laplacian_9pt, step_diffusion_5pt, Halo};

const GRID_SIDE: usize = 129;
const CENTER: usize = GRID_SIDE / 2;
const DIFFUSION_K: f64 = 0.2;
const STEPS: usize = 200;

/// Allocates a `side × side` grid initialized to zero with a unit point source
/// at `(sx, sy)`.
fn point_source_grid(side: usize, sx: usize, sy: usize) -> Vec<f64> {
    let mut grid = vec![0.0; side * side];
    grid[sy * side + sx] = 1.0;
    grid
}

/// Runs `steps` explicit steps of `step_diffusion_5pt` with coefficient `k`.
fn evolve_diffusion_5pt(
    side: usize,
    sx: usize,
    sy: usize,
    k: f64,
    steps: usize,
    halo: Halo,
) -> Vec<f64> {
    let mut cur = point_source_grid(side, sx, sy);
    let mut next = vec![0.0; side * side];
    for _ in 0..steps {
        step_diffusion_5pt(&cur, &mut next, side, side, k, halo);
        core::mem::swap(&mut cur, &mut next);
    }
    cur
}

/// Runs `steps` forward-Euler steps of `laplacian_9pt` with `D·dt/h² = k`.
fn evolve_laplacian_9pt_euler(
    side: usize,
    sx: usize,
    sy: usize,
    k: f64,
    steps: usize,
    halo: Halo,
) -> Vec<f64> {
    let mut cur = point_source_grid(side, sx, sy);
    let mut lap = vec![0.0; side * side];
    for _ in 0..steps {
        laplacian_9pt(&cur, &mut lap, side, side, 1.0, halo);
        for (u, &l) in cur.iter_mut().zip(&lap) {
            *u += k * l;
        }
    }
    cur
}

/// Evaluates the continuous 2D unit-mass Gaussian heat kernel at squared
/// distance `r2` (cells²) for `dt_eff = D·t` (cells²).
fn gaussian_heat_kernel(r2: f64, dt_eff: f64) -> f64 {
    let denom = 4.0 * dt_eff;
    exp(-r2 / denom) / (PI * denom)
}

/// Computes `(mass, var_x, var_y, cov_xy)` relative to `(CENTER, CENTER)` on a
/// `GRID_SIDE × GRID_SIDE` grid.
fn centered_moments(field: &[f64]) -> (f64, f64, f64, f64) {
    let mut mass = 0.0;
    let mut var_x = 0.0;
    let mut var_y = 0.0;
    let mut cov_xy = 0.0;
    let c = CENTER as f64;
    for y in 0..GRID_SIDE {
        let dy = y as f64 - c;
        let row = y * GRID_SIDE;
        for x in 0..GRID_SIDE {
            let dx = x as f64 - c;
            let v = field[row + x];
            mass += v;
            var_x += v * dx * dx;
            var_y += v * dy * dy;
            cov_xy += v * dx * dy;
        }
    }
    (mass, var_x, var_y, cov_xy)
}

/// Computes `max |u(x, y) - G(r, dt_eff)| / G(0, dt_eff)` over the whole grid.
fn max_relative_peak_error(field: &[f64], dt_eff: f64) -> f64 {
    let peak = gaussian_heat_kernel(0.0, dt_eff);
    let c = CENTER as f64;
    let mut max_abs = 0.0_f64;
    for y in 0..GRID_SIDE {
        let dy = y as f64 - c;
        let row = y * GRID_SIDE;
        for x in 0..GRID_SIDE {
            let dx = x as f64 - c;
            let expected = gaussian_heat_kernel(dx * dx + dy * dy, dt_eff);
            let err = (field[row + x] - expected).abs();
            if err > max_abs {
                max_abs = err;
            }
        }
    }
    max_abs / peak
}

/// Relative gap `|u(p1) - u(p2)| / ((u(p1) + u(p2)) / 2)` between two offsets
/// from the grid center.
fn equal_radius_relative_gap(field: &[f64], p1: (isize, isize), p2: (isize, isize)) -> f64 {
    let at = |(dx, dy): (isize, isize)| -> f64 {
        let x = (CENTER as isize + dx) as usize;
        let y = (CENTER as isize + dy) as usize;
        field[y * GRID_SIDE + x]
    };
    let a = at(p1);
    let b = at(p2);
    let avg = 0.5 * (a + b);
    assert!(avg > 0.0, "expected positive heat density at {p1:?}/{p2:?}");
    (a - b).abs() / avg
}

/// Asserts total mass (`expected_mass ± mass_tol`), per-axis variance ratio
/// (`var / expected_var = 1.0 ± var_rel_tol`), and vanishing cross moment
/// (`|cov_xy| <= mass_tol`).
fn assert_heat_moments(
    label: &str,
    field: &[f64],
    expected_mass: f64,
    mass_tol: f64,
    expected_var: f64,
    var_rel_tol: f64,
) {
    let (mass, var_x, var_y, cov_xy) = centered_moments(field);
    assert!(
        (mass - expected_mass).abs() <= mass_tol,
        "expected {label} mass {expected_mass} ± {mass_tol}, got {mass}"
    );
    assert!(
        (var_x / expected_var - 1.0).abs() <= var_rel_tol,
        "expected {label} var_x / {expected_var} = 1.0 ± {var_rel_tol}, got {}",
        var_x / expected_var
    );
    assert!(
        (var_y / expected_var - 1.0).abs() <= var_rel_tol,
        "expected {label} var_y / {expected_var} = 1.0 ± {var_rel_tol}, got {}",
        var_y / expected_var
    );
    assert!(
        cov_xy.abs() <= mass_tol,
        "expected {label} zero cross moment ⟨xy⟩, got {cov_xy}"
    );
}

/// Verifies the exact discrete random-walk moment identities for
/// `step_diffusion_5pt` on a periodic grid: total mass is conserved to 1e-12,
/// per-axis variance grows by exactly `2·k·N` to 1e-9 relative, and the cross
/// moment `⟨xy⟩` vanishes.
#[test]
fn diffusion_5pt_variance_grows_by_two_k_per_step() {
    let field = evolve_diffusion_5pt(
        GRID_SIDE,
        CENTER,
        CENTER,
        DIFFUSION_K,
        STEPS,
        Halo::PERIODIC,
    );
    let expected_var = 2.0 * DIFFUSION_K * STEPS as f64;
    assert_heat_moments("5-pt", &field, 1.0, 1e-12, expected_var, 1e-9);
}

/// Verifies `step_diffusion_5pt` converges to the continuous 2D Gaussian heat
/// kernel within 1% of the kernel peak at `σ² = 80` cells².
#[test]
fn diffusion_5pt_matches_the_gaussian_heat_kernel() {
    let field = evolve_diffusion_5pt(
        GRID_SIDE,
        CENTER,
        CENTER,
        DIFFUSION_K,
        STEPS,
        Halo::PERIODIC,
    );
    let dt_eff = DIFFUSION_K * STEPS as f64;
    let rel_err = max_relative_peak_error(&field, dt_eff);
    assert!(
        rel_err <= 0.01,
        "expected 5-pt max abs error / peak <= 0.01, got {rel_err}"
    );
}

/// Verifies forward-Euler diffusion driven by `laplacian_9pt` conserves mass,
/// matches the exact `2·k·N` variance rate, and matches the continuous 2D
/// Gaussian heat kernel within 1% of the kernel peak at `σ² = 80` cells².
#[test]
fn laplacian_9pt_euler_matches_the_gaussian_heat_kernel() {
    let field = evolve_laplacian_9pt_euler(
        GRID_SIDE,
        CENTER,
        CENTER,
        DIFFUSION_K,
        STEPS,
        Halo::PERIODIC,
    );
    let expected_var = 2.0 * DIFFUSION_K * STEPS as f64;
    assert_heat_moments("9-pt", &field, 1.0, 1e-12, expected_var, 1e-9);

    let dt_eff = DIFFUSION_K * STEPS as f64;
    let rel_err = max_relative_peak_error(&field, dt_eff);
    assert!(
        rel_err <= 0.01,
        "expected 9-pt max abs error / peak <= 0.01, got {rel_err}"
    );
}

/// Verifies the 9-point Mehrstellen stencil is strictly more isotropic than the
/// 5-point stencil at equal-radius lattice pairs `(5, 0)`/`(3, 4)` (`r = 5`)
/// and `(10, 0)`/`(6, 8)` (`r = 10`).
#[test]
fn nine_point_is_more_isotropic_than_five_point() {
    let field_5 = evolve_diffusion_5pt(
        GRID_SIDE,
        CENTER,
        CENTER,
        DIFFUSION_K,
        STEPS,
        Halo::PERIODIC,
    );
    let field_9 = evolve_laplacian_9pt_euler(
        GRID_SIDE,
        CENTER,
        CENTER,
        DIFFUSION_K,
        STEPS,
        Halo::PERIODIC,
    );

    for (r, p1, p2) in [(5, (5, 0), (3, 4)), (10, (10, 0), (6, 8))] {
        let gap_5 = equal_radius_relative_gap(&field_5, p1, p2);
        let gap_9 = equal_radius_relative_gap(&field_9, p1, p2);
        assert!(
            gap_5 > 0.0,
            "expected measurable 5-pt anisotropy at r = {r}"
        );
        let ratio = gap_9 / gap_5;
        assert!(
            ratio <= 0.5,
            "expected 9-pt/5-pt isotropy gap ratio <= 0.5 at r = {r}, got {ratio} (gap_9={gap_9}, gap_5={gap_5})"
        );
    }
}

/// Verifies zero-flux clamped boundaries conserve total mass and stay
/// non-negative when a point source near a corner reflects off the walls under
/// both 5-point and 9-point diffusion.
#[test]
fn clamp_halo_conserves_mass_at_zero_flux_boundaries() {
    let side = 33;
    let field_5 = evolve_diffusion_5pt(side, 2, 2, DIFFUSION_K, STEPS, Halo::CLAMP);
    let field_9 = evolve_laplacian_9pt_euler(side, 2, 2, DIFFUSION_K, STEPS, Halo::CLAMP);

    for (label, field) in [("5-pt", &field_5), ("9-pt", &field_9)] {
        let mass: f64 = field.iter().sum();
        assert!(
            (mass - 1.0).abs() <= 1e-12,
            "expected {label} clamped mass 1.0 ± 1e-12, got {mass}"
        );
        assert!(
            field.iter().all(|&v| v >= 0.0),
            "expected {label} clamped field to stay non-negative"
        );
        assert!(
            field[0] > 1e-4,
            "expected heat to reach clamped corner (0, 0) for {label}, got {}",
            field[0]
        );
    }
}
