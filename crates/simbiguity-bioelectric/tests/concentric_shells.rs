//! Acceptance tests pinning `ConcentricSpheres` shell transfer factors for a
//! central current dipole against exact analytical and independent
//! boundary-value solutions.
//!
//! For a central dipole (`r_0 = 0`), only the `n = 1` harmonic is non-zero, so
//! in each shell `m` the potential has the form
//! `(p cos θ / (4π σ₁)) · (B_m r + C_m / r²)`. Matching potential and radial
//! current `σ ∂V/∂r` across every interface, with `C_1 = 1` and zero normal
//! current at the outer scalp `r = R`, determines `C_M = V_shells / V_sphere`
//! directly without stepping the engine's rescaled `(α, β)` recurrence.

use simbiguity_bioelectric::{
    ConcentricSpheres, CurrentDipole, HomogeneousSphere, Shell, BRAIN_CONDUCTIVITY,
    CSF_CONDUCTIVITY, DEFAULT_HEAD_RADIUS, SKULL_CONDUCTIVITY,
};
use simbiguity_math::Vec3;

/// Closed-form ratio `V_shells / V_sphere = 3 / (1 + 2q + 2k(1 − q))` for a
/// central dipole in a two-shell sphere of inner radius `a`, outer radius
/// `r_outer`, inner conductivity `sigma1`, and outer conductivity `sigma2`.
fn two_shell_closed_form(a: f64, r_outer: f64, sigma1: f64, sigma2: f64) -> f64 {
    let q = (a / r_outer).powi(3);
    let k = sigma2 / sigma1;
    3.0 / (1.0 + 2.0 * q + 2.0 * k * (1.0 - q))
}

/// Assembles the `2(M − 1) + 1` interface-continuity and outer-insulation
/// linear system for `M >= 2` concentric shells `(outer_radius, conductivity)`
/// normalized by `r_outer` and `sigma1`.
fn assemble_central_dipole_bvp_system(shells: &[(f64, f64)]) -> (Vec<Vec<f64>>, Vec<f64>) {
    let m = shells.len();
    assert!(m >= 2, "interface assembly requires at least two shells");
    let r_outer = shells[m - 1].0;
    let sigma1 = shells[0].1;
    let n = 2 * m - 1;

    let b_col = |idx: usize| -> usize {
        if idx == 0 {
            0
        } else {
            2 * idx - 1
        }
    };
    let c_col = |idx: usize| -> usize { 2 * idx };

    let mut a = vec![vec![0.0; n]; n];
    let mut rhs = vec![0.0; n];

    for i in 0..(m - 1) {
        let u = shells[i].0 / r_outer;
        let u3 = u * u * u;
        let s_in = shells[i].1 / sigma1;
        let s_out = shells[i + 1].1 / sigma1;

        // Potential continuity at r = r_i:
        // u³ b_i + c_i − u³ b_{i+1} − c_{i+1} = 0  (with c_0 = 1).
        let row_v = 2 * i;
        a[row_v][b_col(i)] = u3;
        a[row_v][b_col(i + 1)] = -u3;
        a[row_v][c_col(i + 1)] = -1.0;
        if i == 0 {
            rhs[row_v] = -1.0;
        } else {
            a[row_v][c_col(i)] = 1.0;
        }

        // Radial current continuity at r = r_i:
        // σ_i (u³ b_i − 2 c_i) − σ_{i+1} (u³ b_{i+1} − 2 c_{i+1}) = 0.
        let row_j = 2 * i + 1;
        a[row_j][b_col(i)] = s_in * u3;
        a[row_j][b_col(i + 1)] = -s_out * u3;
        a[row_j][c_col(i + 1)] = 2.0 * s_out;
        if i == 0 {
            rhs[row_j] = 2.0 * s_in;
        } else {
            a[row_j][c_col(i)] = -2.0 * s_in;
        }
    }

    // Zero normal current at outer insulating scalp u = 1: b_{M-1} − 2 c_{M-1} = 0.
    a[n - 1][b_col(m - 1)] = 1.0;
    a[n - 1][c_col(m - 1)] = -2.0;

    (a, rhs)
}

/// Solves a dense linear system `a * x = rhs` via Gaussian elimination with
/// partial pivoting and back-substitution.
fn solve_linear_system(a: &mut [Vec<f64>], rhs: &mut [f64]) -> Vec<f64> {
    let n = rhs.len();
    assert_eq!(a.len(), n, "matrix row count must match rhs length");

    for col in 0..n {
        let mut pivot_row = col;
        let mut pivot_abs = a[col][col].abs();
        for (row, a_row) in a.iter().enumerate().skip(col + 1) {
            let cand = a_row[col].abs();
            if cand > pivot_abs {
                pivot_abs = cand;
                pivot_row = row;
            }
        }
        assert!(pivot_abs > 1e-15, "singular linear system");
        a.swap(col, pivot_row);
        rhs.swap(col, pivot_row);

        let pivot = a[col][col];
        let (head, tail) = a.split_at_mut(col + 1);
        let pivot_vals = &head[col];
        let rhs_col = rhs[col];
        for (offset, row_vals) in tail.iter_mut().enumerate() {
            let factor = row_vals[col] / pivot;
            for (cell, &piv_val) in row_vals[col..].iter_mut().zip(&pivot_vals[col..]) {
                *cell -= factor * piv_val;
            }
            rhs[col + 1 + offset] -= factor * rhs_col;
        }
    }

    let mut x = vec![0.0; n];
    for row in (0..n).rev() {
        let mut sum = rhs[row];
        for j in (row + 1)..n {
            sum -= a[row][j] * x[j];
        }
        x[row] = sum / a[row][row];
    }
    x
}

/// Independent `n = 1` boundary-value solver for `M` concentric shells
/// `(outer_radius, conductivity)` ordered innermost to outermost, returning
/// the outermost `1/r²` coefficient `C_M = V_shells / V_sphere`.
fn central_dipole_shell_ratio(shells: &[(f64, f64)]) -> f64 {
    assert!(!shells.is_empty(), "at least one shell is required");
    if shells.len() == 1 {
        return 1.0;
    }
    let (mut a, mut rhs) = assemble_central_dipole_bvp_system(shells);
    let x = solve_linear_system(&mut a, &mut rhs);
    *x.last().unwrap()
}

fn central_dipole_and_sensor() -> (CurrentDipole, Vec3) {
    let dipole = CurrentDipole::new(Vec3::ZERO, Vec3::new(10e-9, 0.0, 0.0));
    let sensor = Vec3::new(DEFAULT_HEAD_RADIUS, 0.0, 0.0);
    (dipole, sensor)
}

/// Evaluates `V_shells / V_sphere` at the pole directly above a central 10 nA·m
/// dipole, relative to a homogeneous brain-conductivity head sphere.
fn central_dipole_surface_ratio(shells: &ConcentricSpheres) -> f64 {
    let (dipole, sensor) = central_dipole_and_sensor();
    let sphere = HomogeneousSphere::new(DEFAULT_HEAD_RADIUS, BRAIN_CONDUCTIVITY).unwrap();
    shells.surface_potential(&dipole, sensor).unwrap()
        / sphere.surface_potential(&dipole, sensor).unwrap()
}

/// Verifies a central dipole under a resistive outer shell (σ₂ = 0.0042 S/m)
/// yields the exact two-shell ratio 3/(1 + 2q + 2k(1 − q)) = 1.291017 (±1e-6).
#[test]
fn two_shell_resistive_outer_layer_ratio_matches_closed_form() {
    let shells = ConcentricSpheres::new(vec![
        Shell::new(0.080, BRAIN_CONDUCTIVITY),
        Shell::new(DEFAULT_HEAD_RADIUS, SKULL_CONDUCTIVITY),
    ])
    .unwrap();
    let ratio = central_dipole_surface_ratio(&shells);

    let closed_form = two_shell_closed_form(
        0.080,
        DEFAULT_HEAD_RADIUS,
        BRAIN_CONDUCTIVITY,
        SKULL_CONDUCTIVITY,
    );
    assert!(
        (ratio - closed_form).abs() < 1e-12,
        "resistive two-shell ratio {ratio:.12} disagreed with closed form {closed_form:.12}"
    );
    assert!(
        (ratio - 1.291017).abs() < 1e-6,
        "expected resistive two-shell ratio 1.291017 (±1e-6), got {ratio:.9}"
    );
}

/// Verifies a central dipole under a conductive outer shell (σ₂ = 1.79 S/m)
/// yields the exact two-shell ratio 3/(1 + 2q + 2k(1 − q)) = 0.497474 (±1e-6).
#[test]
fn two_shell_conductive_outer_layer_ratio_matches_closed_form() {
    let shells = ConcentricSpheres::new(vec![
        Shell::new(0.080, BRAIN_CONDUCTIVITY),
        Shell::new(DEFAULT_HEAD_RADIUS, CSF_CONDUCTIVITY),
    ])
    .unwrap();
    let ratio = central_dipole_surface_ratio(&shells);

    let closed_form = two_shell_closed_form(
        0.080,
        DEFAULT_HEAD_RADIUS,
        BRAIN_CONDUCTIVITY,
        CSF_CONDUCTIVITY,
    );
    assert!(
        (ratio - closed_form).abs() < 1e-12,
        "conductive two-shell ratio {ratio:.12} disagreed with closed form {closed_form:.12}"
    );
    assert!(
        (ratio - 0.497474).abs() < 1e-6,
        "expected conductive two-shell ratio 0.497474 (±1e-6), got {ratio:.9}"
    );
}

/// Verifies two concentric shells with equal conductivity yield ratio 1.000000 (±1e-9).
#[test]
fn two_shell_equal_conductivity_ratio_is_one() {
    let shells = ConcentricSpheres::new(vec![
        Shell::new(0.080, BRAIN_CONDUCTIVITY),
        Shell::new(DEFAULT_HEAD_RADIUS, BRAIN_CONDUCTIVITY),
    ])
    .unwrap();
    let ratio = central_dipole_surface_ratio(&shells);
    assert!(
        (ratio - 1.0).abs() < 1e-9,
        "expected equal-conductivity ratio 1.0 (±1e-9), got {ratio:.12}"
    );
}

/// Verifies the four-shell head preset central-dipole ratio matches the
/// independent 7-unknown boundary-value solve at 0.587993 (±1e-6).
#[test]
fn four_shell_head_central_dipole_ratio_matches_boundary_value_solve() {
    let shells = ConcentricSpheres::four_shell_head();
    let ratio = central_dipole_surface_ratio(&shells);

    let shell_pairs: Vec<(f64, f64)> = shells
        .shells()
        .iter()
        .map(|s| (s.outer_radius, s.conductivity))
        .collect();
    let bvp_ratio = central_dipole_shell_ratio(&shell_pairs);
    assert!(
        (ratio - bvp_ratio).abs() < 1e-12,
        "four-shell ratio {ratio:.12} disagreed with boundary-value solve {bvp_ratio:.12}"
    );
    assert!(
        (ratio - 0.587993).abs() < 1e-6,
        "expected four-shell central-dipole ratio 0.587993 (±1e-6), got {ratio:.9}"
    );
}

/// Verifies the absolute scalp potential directly above a 10 nA·m central
/// dipole in the four-shell head is 0.502567 µV (±1e-5 µV).
#[test]
fn four_shell_head_central_dipole_scalp_potential_microvolts() {
    let (dipole, sensor) = central_dipole_and_sensor();
    let shells = ConcentricSpheres::four_shell_head();
    let sphere = HomogeneousSphere::new(DEFAULT_HEAD_RADIUS, BRAIN_CONDUCTIVITY).unwrap();

    let v_four_uv = shells.surface_potential(&dipole, sensor).unwrap() * 1e6;
    let v_hom_uv = sphere.surface_potential(&dipole, sensor).unwrap() * 1e6;

    assert!(
        (v_hom_uv - 0.854716).abs() < 1e-5,
        "expected homogeneous head potential 0.854716 µV (±1e-5), got {v_hom_uv:.6} µV"
    );
    assert!(
        (v_four_uv - 0.502567).abs() < 1e-5,
        "expected four-shell scalp potential 0.502567 µV (±1e-5), got {v_four_uv:.6} µV"
    );
}

/// Verifies the independent boundary-value solver helper matches the two-shell
/// closed form 3/(1 + 2q + 2k(1 − q)) to 1e-12 across resistive, conductive,
/// equal-conductivity, and single-shell cases.
#[test]
fn central_dipole_shell_ratio_helper_matches_two_shell_closed_form() {
    let cases = [
        (SKULL_CONDUCTIVITY, 1.291017),
        (CSF_CONDUCTIVITY, 0.497474),
        (BRAIN_CONDUCTIVITY, 1.0),
    ];
    for (sigma2, expected) in cases {
        let solved = central_dipole_shell_ratio(&[
            (0.080, BRAIN_CONDUCTIVITY),
            (DEFAULT_HEAD_RADIUS, sigma2),
        ]);
        let closed = two_shell_closed_form(0.080, DEFAULT_HEAD_RADIUS, BRAIN_CONDUCTIVITY, sigma2);
        assert!(
            (solved - closed).abs() < 1e-12,
            "helper {solved:.15} disagreed with closed form {closed:.15} for σ₂={sigma2}"
        );
        assert!(
            (solved - expected).abs() < 1e-6,
            "expected ratio {expected}, got {solved:.9} for σ₂={sigma2}"
        );
    }

    let single = central_dipole_shell_ratio(&[(DEFAULT_HEAD_RADIUS, BRAIN_CONDUCTIVITY)]);
    assert!((single - 1.0).abs() < 1e-15);
}

/// Verifies Gaussian elimination with partial pivoting handles zero-diagonal
/// row swaps and solves coupled linear systems to machine precision.
#[test]
fn solve_linear_system_pivots_and_solves_known_systems() {
    let mut a = vec![
        vec![0.0, 2.0, 1.0],
        vec![1.0, -2.0, -3.0],
        vec![-1.0, 1.0, 2.0],
    ];
    let mut rhs = vec![4.0, -6.0, 3.0];
    let x = solve_linear_system(&mut a, &mut rhs);
    let expected = [2.0, 1.0, 2.0];
    for (got, want) in x.iter().zip(expected) {
        assert!((got - want).abs() < 1e-12, "expected {want}, got {got}");
    }
}
