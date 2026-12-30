//! Exact-solution and second-order convergence tests for the 2D and 3D Laplace solvers.
//!
//! Compares [`LaplaceGrid2d`] and [`LaplaceGrid3d`] against the separable harmonic
//! potentials `φ(x, y) = sin(πx)·sinh(πy)/sinh(π)` (2D) and
//! `φ(x, y, z) = sin(πx)·sin(πy)·sinh(√2·πz)/sinh(√2·π)` (3D), checking both
//! discrete-exact fidelity (solver correctness) and continuous-solution
//! convergence order (second-order discretization accuracy).

use core::f64::consts::{PI, SQRT_2};

use simbiguity_math::Vec2;

use super::{LaplaceGrid2d, LaplaceGrid3d};

/// Builds a solved `n × n` 2D Laplace grid on `[0, 1]²` with `φ = sin(πx)` on
/// the top edge (`y = 1`) and `φ = 0` on the other three edges.
fn solve_2d_sin_sinh(n: usize) -> LaplaceGrid2d {
    let mut grid = LaplaceGrid2d::new(n, n).expect("valid 2D grid");
    let h = 1.0 / (n - 1) as f64;

    for ix in 0..n {
        let top = if ix == 0 || ix == n - 1 {
            0.0
        } else {
            (PI * ix as f64 * h).sin()
        };
        grid.set_fixed(ix, 0, 0.0).expect("bottom edge");
        grid.set_fixed(ix, n - 1, top).expect("top edge");
    }
    for iy in 0..n {
        grid.set_fixed(0, iy, 0.0).expect("left edge");
        grid.set_fixed(n - 1, iy, 0.0).expect("right edge");
    }

    let res = grid.solve(1e-12, 200).expect("2D solve succeeds");
    assert!(
        res.converged,
        "2D {n}x{n} solve did not converge to 1e-12: {res:?}"
    );
    grid
}

/// Evaluates the exact discrete 5-point harmonic solution at `(x, y)` for spacing `h`.
fn discrete_2d_sin_sinh(x: f64, y: f64, h: f64) -> f64 {
    let mu = (2.0 - (PI * h).cos()).acosh() / h;
    (PI * x).sin() * (mu * y).sinh() / mu.sinh()
}

/// Evaluates the exact continuous harmonic solution `sin(πx)·sinh(πy)/sinh(π)`.
fn continuous_2d_sin_sinh(x: f64, y: f64) -> f64 {
    (PI * x).sin() * (PI * y).sinh() / PI.sinh()
}

/// Maximum absolute error of a solved `n × n` 2D grid against a reference `f(x, y)`.
fn max_error_2d(grid: &LaplaceGrid2d, reference: impl Fn(f64, f64) -> f64) -> f64 {
    let n = grid.width();
    let h = 1.0 / (n - 1) as f64;
    let mut max_err = 0.0_f64;
    for iy in 0..n {
        let y = iy as f64 * h;
        for ix in 0..n {
            let x = ix as f64 * h;
            let err = (grid.get(ix, iy) - reference(x, y)).abs();
            if err > max_err {
                max_err = err;
            }
        }
    }
    max_err
}

/// Builds a solved `n × n × n` 3D Laplace grid on `[0, 1]³` with
/// `φ = sin(πx)·sin(πy)` on the `z = 1` face and `φ = 0` on the other five faces.
fn solve_3d_sin_sin_sinh(n: usize) -> LaplaceGrid3d {
    let mut grid = LaplaceGrid3d::new(n, n, n).expect("valid 3D grid");
    let h = 1.0 / (n - 1) as f64;

    for iz in 0..n {
        for iy in 0..n {
            for ix in 0..n {
                let on_x_face = ix == 0 || ix == n - 1;
                let on_y_face = iy == 0 || iy == n - 1;
                let on_z_min = iz == 0;
                let on_z_max = iz == n - 1;
                if on_x_face || on_y_face || on_z_min {
                    grid.set_fixed(ix, iy, iz, 0.0).expect("zero face");
                } else if on_z_max {
                    let x = ix as f64 * h;
                    let y = iy as f64 * h;
                    let val = (PI * x).sin() * (PI * y).sin();
                    grid.set_fixed(ix, iy, iz, val).expect("z=1 face");
                }
            }
        }
    }

    let res = grid.solve(1e-12, 200).expect("3D solve succeeds");
    assert!(
        res.converged,
        "3D {n}^3 solve did not converge to 1e-12: {res:?}"
    );
    grid
}

/// Evaluates the exact discrete 7-point harmonic solution at `(x, y, z)` for spacing `h`.
fn discrete_3d_sin_sin_sinh(x: f64, y: f64, z: f64, h: f64) -> f64 {
    let mu = (3.0 - 2.0 * (PI * h).cos()).acosh() / h;
    (PI * x).sin() * (PI * y).sin() * (mu * z).sinh() / mu.sinh()
}

/// Evaluates the exact continuous 3D harmonic solution
/// `sin(πx)·sin(πy)·sinh(√2·πz)/sinh(√2·π)`.
fn continuous_3d_sin_sin_sinh(x: f64, y: f64, z: f64) -> f64 {
    let k = SQRT_2 * PI;
    (PI * x).sin() * (PI * y).sin() * (k * z).sinh() / k.sinh()
}

/// Maximum absolute error of a solved `n × n × n` 3D grid against a reference `f(x, y, z)`.
fn max_error_3d(grid: &LaplaceGrid3d, reference: impl Fn(f64, f64, f64) -> f64) -> f64 {
    let n = grid.width();
    let h = 1.0 / (n - 1) as f64;
    let mut max_err = 0.0_f64;
    for iz in 0..n {
        let z = iz as f64 * h;
        for iy in 0..n {
            let y = iy as f64 * h;
            for ix in 0..n {
                let x = ix as f64 * h;
                let err = (grid.get(ix, iy, iz) - reference(x, y, z)).abs();
                if err > max_err {
                    max_err = err;
                }
            }
        }
    }
    max_err
}

/// Observed spatial convergence order `log2(coarse_err / fine_err)` for a 2× grid refinement.
fn observed_order(coarse_err: f64, fine_err: f64) -> f64 {
    (coarse_err / fine_err).log2()
}

/// Evaluates the exact continuous electric field `−∇φ` for `sin(πx)·sinh(πy)/sinh(π)`.
fn exact_field_2d_sin_sinh(x: f64, y: f64) -> Vec2 {
    let sinh_pi = PI.sinh();
    let ex = -PI * (PI * x).cos() * (PI * y).sinh() / sinh_pi;
    let ey = -PI * (PI * x).sin() * (PI * y).cosh() / sinh_pi;
    Vec2::new(ex, ey)
}

/// Maximum pointwise relative field error over all interior cells of a solved
/// `n × n` 2D grid against a reference electric field `E(x, y)`.
fn max_relative_field_error_2d(
    grid: &LaplaceGrid2d,
    reference: impl Fn(f64, f64) -> Vec2,
) -> (f64, (usize, usize)) {
    let n = grid.width();
    let h = 1.0 / (n - 1) as f64;
    let mut max_rel_err = 0.0_f64;
    let mut worst_cell = (0usize, 0usize);
    for iy in 1..(n - 1) {
        let y = iy as f64 * h;
        for ix in 1..(n - 1) {
            let x = ix as f64 * h;
            let exact = reference(x, y);
            let got = grid.field_at_cell(ix, iy, h);
            let err_mag = (got.x - exact.x).hypot(got.y - exact.y);
            let exact_mag = exact.x.hypot(exact.y);
            let rel_err = err_mag / exact_mag;
            if rel_err > max_rel_err {
                max_rel_err = rel_err;
                worst_cell = (ix, iy);
            }
        }
    }
    (max_rel_err, worst_cell)
}

/// Verifies that the 2D solver matches the exact discrete 5-point `sin·sinh`
/// solution within `1e-9` on both 33×33 and 65×65 grids.
#[test]
fn laplace_2d_matches_discrete_sin_sinh() {
    for n in [33usize, 65] {
        let h = 1.0 / (n - 1) as f64;
        let grid = solve_2d_sin_sinh(n);
        let err = max_error_2d(&grid, |x, y| discrete_2d_sin_sinh(x, y, h));
        assert!(
            err <= 1e-9,
            "2D {n}x{n} discrete-exact max error {err:.3e} exceeded 1e-9"
        );
    }
}

/// Verifies that the 2D solver converges at second order (`2.0 ± 0.1`) to the
/// continuous `sin(πx)·sinh(πy)/sinh(π)` potential across 17², 33², and 65².
#[test]
fn laplace_2d_converges_at_second_order_to_sin_sinh() {
    let g17 = solve_2d_sin_sinh(17);
    let g33 = solve_2d_sin_sinh(33);
    let g65 = solve_2d_sin_sinh(65);

    let e17 = max_error_2d(&g17, continuous_2d_sin_sinh);
    let e33 = max_error_2d(&g33, continuous_2d_sin_sinh);
    let e65 = max_error_2d(&g65, continuous_2d_sin_sinh);

    let order_17_33 = observed_order(e17, e33);
    let order_33_65 = observed_order(e33, e65);

    assert!(
        e33 <= 3.0e-4,
        "2D 33x33 continuous max error {e33:.6e} exceeded 3.0e-4 (e17={e17:.6e}, e65={e65:.6e})"
    );
    assert!(
        (order_17_33 - 2.0).abs() <= 0.1,
        "2D 17->33 observed order {order_17_33:.4} outside 2.0 ± 0.1 (e17={e17:.6e}, e33={e33:.6e})"
    );
    assert!(
        (order_33_65 - 2.0).abs() <= 0.1,
        "2D 33->65 observed order {order_33_65:.4} outside 2.0 ± 0.1 (e33={e33:.6e}, e65={e65:.6e})"
    );
}

/// Verifies that the 3D solver matches the exact discrete 7-point
/// `sin·sin·sinh` solution within `1e-9` on a 17³ grid.
#[test]
fn laplace_3d_matches_discrete_sin_sin_sinh() {
    let n = 17usize;
    let h = 1.0 / (n - 1) as f64;
    let grid = solve_3d_sin_sin_sinh(n);
    let err = max_error_3d(&grid, |x, y, z| discrete_3d_sin_sin_sinh(x, y, z, h));
    assert!(
        err <= 1e-9,
        "3D {n}^3 discrete-exact max error {err:.3e} exceeded 1e-9"
    );
}

/// Verifies that the 3D solver converges at second order (`2.0 ± 0.15`) to the
/// continuous `sin(πx)·sin(πy)·sinh(√2·πz)/sinh(√2·π)` potential across 9³, 17³, and 33³.
#[test]
fn laplace_3d_converges_at_second_order() {
    let g9 = solve_3d_sin_sin_sinh(9);
    let g17 = solve_3d_sin_sin_sinh(17);
    let g33 = solve_3d_sin_sin_sinh(33);

    let e9 = max_error_3d(&g9, continuous_3d_sin_sin_sinh);
    let e17 = max_error_3d(&g17, continuous_3d_sin_sin_sinh);
    let e33 = max_error_3d(&g33, continuous_3d_sin_sin_sinh);

    let order_9_17 = observed_order(e9, e17);
    let order_17_33 = observed_order(e17, e33);

    assert!(
        e33 < e17 && e17 < e9,
        "3D errors should strictly decrease: e9={e9:.6e}, e17={e17:.6e}, e33={e33:.6e}"
    );
    assert!(
        (order_17_33 - 2.0).abs() <= 0.15,
        "3D 17->33 observed order {order_17_33:.4} outside 2.0 ± 0.15 (order_9_17={order_9_17:.4}, e9={e9:.6e}, e17={e17:.6e}, e33={e33:.6e})"
    );
}

/// Verifies that `LaplaceGrid2d::field_at_cell` matches the exact continuous
/// gradient `−∇φ` within `0.005` relative error across all interior cells at 65×65.
#[test]
fn laplace_2d_field_matches_exact_gradient() {
    let grid = solve_2d_sin_sinh(65);
    let (max_rel_err, worst_cell) = max_relative_field_error_2d(&grid, exact_field_2d_sin_sinh);

    assert!(
        max_rel_err <= 0.005,
        "2D 65x65 max relative field error {max_rel_err:.6e} at {:?} exceeded 0.005",
        worst_cell
    );
}
