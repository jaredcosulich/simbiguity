//! Exact image-solution acceptance tests for a grounded hemispherical boss on a
//! grounded plane in a uniform vertical storm field `E₀`.
//!
//! By the method of images (Jackson, *Classical Electrodynamics*, 3rd ed., §2.5),
//! a grounded hemispherical boss of radius `a` centred on the floor `y = 0` under
//! a uniform vertical field `E₀ = 1` per cell has the exact electrostatic
//! potential `φ(x, y, z) = E₀ · y · (1 − a³ / r³)`.

use std::sync::OnceLock;

use simbiguity_lightning::LaplaceGrid3d;

/// Exact image-solution potential `φ = y · (1 − a³ / r³)` for a grounded
/// hemispherical boss of radius `radius` in a unit vertical field `E₀ = 1`.
fn exact_boss_potential(dx: f64, dy: f64, dz: f64, radius: f64) -> f64 {
    let r = (dx * dx + dy * dy + dz * dz).sqrt();
    if r <= radius {
        0.0
    } else {
        let ratio = radius / r;
        dy * (1.0 - ratio * ratio * ratio)
    }
}

/// Builds the `(8a + 1) × (4a + 1) × (8a + 1)` Laplace grid for a grounded
/// hemispherical boss of radius `radius` centred on the floor (`y = 0`),
/// fixing the floor and boss cells (`r ≤ radius`) to `0` and all six outer
/// faces to the exact image potential with `E₀ = 1` per cell.
fn build_grounded_boss_grid(radius: usize) -> LaplaceGrid3d {
    let w = 8 * radius + 1;
    let h = 4 * radius + 1;
    let d = 8 * radius + 1;
    let cx = 4 * radius;
    let cz = 4 * radius;
    let a = radius as f64;
    let r2_max = (radius as isize) * (radius as isize);

    let mut grid = LaplaceGrid3d::new(w, h, d).expect("valid 3D boss grid");

    for iz in 0..d {
        let dz_i = iz as isize - cz as isize;
        let on_z_face = iz == 0 || iz == d - 1;
        for iy in 0..h {
            let dy_i = iy as isize;
            let on_floor = iy == 0;
            let on_top = iy == h - 1;
            for ix in 0..w {
                let dx_i = ix as isize - cx as isize;
                let in_boss = dx_i * dx_i + dy_i * dy_i + dz_i * dz_i <= r2_max;
                if on_floor || in_boss {
                    grid.set_fixed(ix, iy, iz, 0.0)
                        .expect("grounded conductor cell");
                } else if ix == 0 || ix == w - 1 || on_top || on_z_face {
                    let phi = exact_boss_potential(dx_i as f64, dy_i as f64, dz_i as f64, a);
                    grid.set_fixed(ix, iy, iz, phi)
                        .expect("outer Dirichlet face cell");
                }
            }
        }
    }

    grid
}

/// Solves the grounded hemispherical boss grid of radius `radius` to `1e-10`
/// tolerance using 3D MGPCG and asserts convergence.
fn solve_grounded_boss(radius: usize) -> LaplaceGrid3d {
    let mut grid = build_grounded_boss_grid(radius);
    let res = grid
        .solve(1e-10, 200)
        .expect("grounded boss 3D MGPCG solve succeeds");
    assert!(
        res.converged,
        "grounded boss a={radius} solve did not converge to 1e-10: {res:?}"
    );
    grid
}

/// Shared solved `a = 16` (`129 × 65 × 129`) boss grid reused across tests.
fn boss_grid_a16() -> &'static LaplaceGrid3d {
    static GRID_A16: OnceLock<LaplaceGrid3d> = OnceLock::new();
    GRID_A16.get_or_init(|| solve_grounded_boss(16))
}

/// Samples the dimensionless axis potential `φ(0, 2a, 0) / (E₀ · 2a)` at two
/// boss radii above the floor (`E₀ = 1` per cell).
fn axis_potential_ratio_at_two_radii(grid: &LaplaceGrid3d, radius: usize) -> f64 {
    let center = 4 * radius;
    let y = 2 * radius;
    grid.get(center, y, center) / y as f64
}

/// Verifies `φ / (E₀ y) = 1 − a³ / r³ = 0.875` within ±1.5% on the vertical
/// axis at `r = 2a` (`a = 16` cells).
#[test]
fn boss_potential_at_two_radii_on_axis_is_seven_eighths() {
    let a = 16usize;
    let grid = boss_grid_a16();

    let measured = axis_potential_ratio_at_two_radii(grid, a);
    let expected = 1.0 - (a as f64 / (2 * a) as f64).powi(3);
    assert!((expected - 0.875).abs() < 1e-12);
    let rel_err = (measured - 0.875).abs() / 0.875;

    assert!(
        rel_err <= 0.015,
        "axis potential ratio at r=2a: measured={measured:.6}, expected=0.875000, rel_err={:.4}% (> 1.5%)",
        rel_err * 100.0
    );
}

/// Verifies that the potential on the 45° ray at `(m, m, 0)` with
/// `m = round(2a / √2)` matches `y · (1 − a³ / r³)` within ±1.5%.
#[test]
fn boss_potential_at_two_radii_on_a_45_degree_ray_matches() {
    let a = 16usize;
    let cx = 4 * a;
    let cz = 4 * a;
    let m = ((2 * a) as f64 / core::f64::consts::SQRT_2).round() as usize;
    let grid = boss_grid_a16();

    let exact = exact_boss_potential(m as f64, m as f64, 0.0, a as f64);
    let measured = grid.get(cx + m, m, cz) / exact;
    let rel_err = (measured - 1.0).abs();

    assert!(
        rel_err <= 0.015,
        "45-degree ray potential ratio at m={m}: measured={measured:.6}, expected=1.000000, rel_err={:.4}% (> 1.5%)",
        rel_err * 100.0
    );
}

/// Verifies that the vertical field magnitude on the axis at `r = 2a` matches
/// `E₀ (1 + 2 a³ / r³) = 1.25 E₀` within ±2.5%.
#[test]
fn boss_axis_field_at_two_radii_is_one_and_a_quarter() {
    let a = 16usize;
    let cx = 4 * a;
    let cz = 4 * a;
    let grid = boss_grid_a16();

    let field = grid.field_at_cell(cx, 2 * a, cz, 1.0);
    let measured = field.y.abs();
    let expected = 1.0 + 2.0 * (a as f64 / (2 * a) as f64).powi(3);
    assert!((expected - 1.25).abs() < 1e-12);
    let rel_err = (measured - 1.25).abs() / 1.25;

    assert!(
        rel_err <= 0.025,
        "axis vertical field at r=2a: measured={measured:.6}, expected=1.250000, rel_err={:.4}% (> 2.5%)",
        rel_err * 100.0
    );
}

/// Verifies ground shielding beside the boss: one cell above the floor at
/// `ρ = 2a`, `φ(2a, 1, 0)` matches the exact image potential (≈ 0.875 E₀)
/// within ±1.5%.
#[test]
fn boss_shields_the_ground_to_seven_eighths_at_two_radii() {
    let a = 16usize;
    let cx = 4 * a;
    let cz = 4 * a;
    let grid = boss_grid_a16();

    let exact = exact_boss_potential((2 * a) as f64, 1.0, 0.0, a as f64);
    let measured = grid.get(cx + 2 * a, 1, cz) / exact;
    let rel_err = (measured - 1.0).abs();

    assert!(
        rel_err <= 0.015,
        "ground-shielding potential ratio at (2a, 1, 0): measured={measured:.6}, expected=1.000000, exact_phi={exact:.6}, rel_err={:.4}% (> 1.5%)",
        rel_err * 100.0
    );
}

/// Verifies first-order `1 / a` staircase convergence: the axis-potential error
/// ratio `err(a = 16) / err(a = 12)` matches `12 / 16 = 0.75 ± 0.10`.
#[test]
fn boss_error_shrinks_at_first_order() {
    let expected_phi_ratio = 1.0 - 0.5_f64.powi(3);

    let a12 = 12usize;
    let grid_12 = solve_grounded_boss(a12);
    let err_12 = (axis_potential_ratio_at_two_radii(&grid_12, a12) - expected_phi_ratio).abs();

    let a16 = 16usize;
    let grid_16 = boss_grid_a16();
    let err_16 = (axis_potential_ratio_at_two_radii(grid_16, a16) - expected_phi_ratio).abs();

    let ratio = err_16 / err_12;
    let expected = 12.0_f64 / 16.0;
    assert!((expected - 0.75).abs() < 1e-12);

    assert!(
        (ratio - 0.75).abs() <= 0.10,
        "first-order convergence ratio err(16)/err(12)={ratio:.4} outside 0.75 ± 0.10 (err_12={err_12:.6}, err_16={err_16:.6})"
    );
}

/// Verifies that the finite-difference field just above the tip approximates
/// the exact `3 E₀` tip enhancement within ±35% (staircase voxelisation
/// over-reads the tip field).
#[test]
fn boss_tip_field_is_three_times_the_storm_field() {
    let a = 16usize;
    let cx = 4 * a;
    let cz = 4 * a;
    let dx = 1.0;
    let grid = boss_grid_a16();

    let measured = grid.get(cx, a + 1, cz) / dx;
    let expected = 3.0;
    let rel_err = (measured - expected).abs() / expected;

    assert!(
        rel_err <= 0.35,
        "tip field at (0, a+1, 0): measured={measured:.6}, expected={expected:.6}, rel_err={:.4}% (> 35%)",
        rel_err * 100.0
    );
}
