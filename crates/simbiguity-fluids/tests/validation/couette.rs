//! Pure analytical solutions and profile-reduction helpers for plane Couette
//! flow validation (`tests/couette.rs`).

use std::f64::consts::PI;

use simbiguity_fluids::Grid;

const UNIT_GAP: f64 = 1.0;

/// Continuum Batchelor (§4.3) start-up series for plane Couette flow at height
/// `y`, time `t`, kinematic viscosity `nu`, gap height `h_gap`, and lid speed
/// `u_lid`, summed to `terms` Fourier sine modes.
pub fn couette_series(y: f64, t: f64, nu: f64, h_gap: f64, u_lid: f64, terms: usize) -> f64 {
    let mut u = u_lid * (y / h_gap);
    for n in 1..=terms {
        let nf = n as f64;
        let sign = if n % 2 == 0 { 1.0 } else { -1.0 };
        let k = nf * PI / h_gap;
        let coeff = (2.0 * u_lid / (nf * PI)) * sign;
        u += coeff * (k * y).sin() * (-(k * k) * nu * t).exp();
    }
    u
}

/// Exact semi-discrete solution at time `t` on `n` uniform cells across
/// `H = 1.0 m` (`h = 1/n`) with no-slip ghost `−u` at `y = 0` and sliding-wall
/// ghost `2U − u` at `y = H`.
///
/// The `n × n` symmetric tridiagonal Laplacian operator has exact orthogonal
/// eigenvectors `φ_k[j] = sin(k·π·(j + ½)/n)` and eigenvalues
/// `λ_k = (4/h²)·sin²(k·π / (2n))` for `k = 1..=n`.
pub fn couette_semidiscrete(n: usize, t: f64, nu: f64, u_lid: f64) -> Vec<f64> {
    if n == 0 {
        return Vec::new();
    }
    let h = UNIT_GAP / (n as f64);
    let nf = n as f64;
    let steady: Vec<f64> = (0..n)
        .map(|j| u_lid * (j as f64 + 0.5) * h / UNIT_GAP)
        .collect();
    let mut u = steady.clone();

    for k in 1..=n {
        let kf = k as f64;
        let mut dot = 0.0;
        let mut norm2 = 0.0;
        for (j, &u_s) in steady.iter().enumerate() {
            let phi = (kf * PI * (j as f64 + 0.5) / nf).sin();
            dot += phi * (-u_s);
            norm2 += phi * phi;
        }
        let c_k = dot / norm2;
        let sin_half = (kf * PI / (2.0 * nf)).sin();
        let lambda_k = (4.0 / (h * h)) * sin_half * sin_half;
        let decay = (-nu * lambda_k * t).exp();
        for (j, uj) in u.iter_mut().enumerate() {
            let phi = (kf * PI * (j as f64 + 0.5) / nf).sin();
            *uj += c_k * decay * phi;
        }
    }
    u
}

/// Reduces the `x`-face velocity field on `grid` (2D slab `k = 0`) into the
/// row-averaged velocity profile across `j = 0..ny` and the worst-case
/// peak-to-peak spread across `i = 0..nx` within any single row.
pub fn extract_x_profile(grid: &Grid, u_faces: &[f64]) -> (Vec<f64>, f64) {
    let [nx, ny, _] = grid.dims();
    let mut profile = Vec::with_capacity(ny);
    let mut max_x_spread = 0.0_f64;
    for j in 0..ny {
        let mut sum = 0.0;
        let mut row_min = f64::INFINITY;
        let mut row_max = f64::NEG_INFINITY;
        for i in 0..nx {
            let val = u_faces[grid.face(0, i, j, 0)];
            sum += val;
            row_min = row_min.min(val);
            row_max = row_max.max(val);
        }
        profile.push(sum / (nx as f64));
        max_x_spread = max_x_spread.max(row_max - row_min);
    }
    (profile, max_x_spread)
}

/// L∞ norm `max_j |a[j] − b[j]|` between two equal-length profiles.
pub fn l_inf_diff(a: &[f64], b: &[f64]) -> f64 {
    assert_eq!(a.len(), b.len(), "profile length mismatch");
    a.iter()
        .zip(b)
        .map(|(&lhs, &rhs)| (lhs - rhs).abs())
        .fold(0.0_f64, f64::max)
}

/// Median observed order `log2(e_i / e_{i+1})` across a halving-step error
/// sequence of length `>= 2`.
pub fn median_convergence_order(errors: &[f64]) -> f64 {
    assert!(
        errors.len() >= 2,
        "convergence order requires at least two refinement levels"
    );
    let mut orders: Vec<f64> = errors
        .windows(2)
        .map(|pair| (pair[0] / pair[1]).log2())
        .collect();
    orders.sort_by(f64::total_cmp);
    orders[orders.len() / 2]
}
