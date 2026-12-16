//! Circular restricted three-body problem (CR3BP): the five Lagrange points
//! (`L1`–`L5`), Routh linear stability criterion for `L4`/`L5`, and the Jacobi
//! integral `C_J`.
//!
//! Coordinates are in the standard dimensionless synodic (co-rotating) frame
//! where the primary mass `1 − μ` sits at `(−μ, 0, 0)`, the secondary mass `μ`
//! sits at `(1 − μ, 0, 0)`, the orbital separation is `1`, and the frame angular
//! speed is `1`.

use simbiguity_math::{
    float::{abs, powf, sqrt},
    Vec3,
};

use crate::error::OrbitsError;

/// Routh's critical mass ratio `μ_R = (1 − √(23/27)) / 2 ≈ 0.0385208965`.
///
/// The triangular Lagrange points `L4` and `L5` are linearly stable when
/// `μ < ROUTH_CRITICAL_MU`.
pub const ROUTH_CRITICAL_MU: f64 = 0.038_520_896_504_551_37;

/// The five Lagrange equilibrium points in the dimensionless CR3BP rotating frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LagrangePoints {
    /// Collinear point between primary and secondary (`−μ < x < 1 − μ`).
    pub l1: Vec3,
    /// Collinear point beyond the secondary (`x > 1 − μ`).
    pub l2: Vec3,
    /// Collinear point beyond the primary (`x < −μ`).
    pub l3: Vec3,
    /// Leading equilateral triangular point (`60°` ahead of the secondary).
    pub l4: Vec3,
    /// Trailing equilateral triangular point (`60°` behind the secondary).
    pub l5: Vec3,
}

/// Returns `true` when the triangular Lagrange points `L4` and `L5` satisfy
/// Routh's linear stability criterion `μ < (1 − √(23/27)) / 2 ≈ 0.03852`.
pub fn routh_stable(mu: f64) -> Result<bool, OrbitsError> {
    validate_mu(mu)?;
    Ok(mu < ROUTH_CRITICAL_MU)
}

/// Solves for all five Lagrange equilibrium points `L1`–`L5` for mass ratio
/// `mu = m₂ / (m₁ + m₂)` in `(0, 0.5]`.
///
/// `L1`–`L3` are solved by Newton's method on the exact Euler collinear quintic
/// polynomials in the local distance `γ` to prevent cancellation at small `μ`;
/// `L4` and `L5` are analytic.
pub fn lagrange_points(mu: f64) -> Result<LagrangePoints, OrbitsError> {
    validate_mu(mu)?;

    let gamma_l1 = solve_l1_gamma(mu)?;
    let gamma_l2 = solve_l2_gamma(mu)?;
    let gamma_l3 = solve_l3_gamma(mu)?;

    let y_tri = 0.5 * sqrt(3.0);
    Ok(LagrangePoints {
        l1: Vec3::new((1.0 - mu) - gamma_l1, 0.0, 0.0),
        l2: Vec3::new((1.0 - mu) + gamma_l2, 0.0, 0.0),
        l3: Vec3::new(-mu - gamma_l3, 0.0, 0.0),
        l4: Vec3::new(0.5 - mu, y_tri, 0.0),
        l5: Vec3::new(0.5 - mu, -y_tri, 0.0),
    })
}

/// Returns the physical distance from the secondary body to `L1` in metres,
/// given mass ratio `mu` and primary–secondary separation `separation_m`.
pub fn l1_distance_from_secondary(mu: f64, separation_m: f64) -> Result<f64, OrbitsError> {
    validate_mu(mu)?;
    if !separation_m.is_finite() || separation_m <= 0.0 {
        return Err(OrbitsError::InvalidParameter {
            name: "separation_m",
            value: separation_m,
        });
    }
    Ok(solve_l1_gamma(mu)? * separation_m)
}

/// Computes the Jacobi integral `C_J = (x² + y²) + 2(1−μ)/r₁ + 2μ/r₂ − |v|²`
/// in the dimensionless CR3BP rotating frame.
pub fn jacobi_constant(mu: f64, pos_rot: Vec3, vel_rot: Vec3) -> Result<f64, OrbitsError> {
    validate_mu(mu)?;
    if !pos_rot.is_finite() || !vel_rot.is_finite() {
        return Err(OrbitsError::InvalidParameter {
            name: "state",
            value: f64::NAN,
        });
    }
    let r1 = (pos_rot - Vec3::new(-mu, 0.0, 0.0)).length();
    let r2 = (pos_rot - Vec3::new(1.0 - mu, 0.0, 0.0)).length();
    if r1 <= 0.0 || r2 <= 0.0 {
        return Err(OrbitsError::DegenerateOrbit);
    }
    let centrifugal = pos_rot.x * pos_rot.x + pos_rot.y * pos_rot.y;
    let potential = 2.0 * (1.0 - mu) / r1 + 2.0 * mu / r2;
    Ok(centrifugal + potential - vel_rot.length_squared())
}

fn validate_mu(mu: f64) -> Result<(), OrbitsError> {
    if !mu.is_finite() || mu <= 0.0 || mu > 0.5 {
        return Err(OrbitsError::InvalidMassRatio(mu));
    }
    Ok(())
}

/// Solves Euler's L1 quintic for `γ = (1 − μ) − x_L1 ∈ (0, 1)`:
/// `γ⁵ − (3 − μ)γ⁴ + (3 − 2μ)γ³ − μ γ² + 2μ γ − μ = 0`.
fn solve_l1_gamma(mu: f64) -> Result<f64, OrbitsError> {
    let mut g = powf(mu / 3.0, 1.0 / 3.0);
    // Refine starter with first Hill-series correction.
    g *= 1.0 - g / 3.0;
    solve_quintic(
        [1.0, -(3.0 - mu), 3.0 - 2.0 * mu, -mu, 2.0 * mu, -mu],
        g,
        "lagrange_points(L1)",
    )
}

/// Solves Euler's L2 quintic for `γ = x_L2 − (1 − μ) > 0`:
/// `γ⁵ + (3 − μ)γ⁴ + (3 − 2μ)γ³ − μ γ² − 2μ γ − μ = 0`.
fn solve_l2_gamma(mu: f64) -> Result<f64, OrbitsError> {
    let mut g = powf(mu / 3.0, 1.0 / 3.0);
    g *= 1.0 + g / 3.0;
    solve_quintic(
        [1.0, 3.0 - mu, 3.0 - 2.0 * mu, -mu, -2.0 * mu, -mu],
        g,
        "lagrange_points(L2)",
    )
}

/// Solves Euler's L3 quintic for `γ = −μ − x_L3 > 0`:
/// `γ⁵ + (2 + μ)γ⁴ + (1 + 2μ)γ³ − (1 − μ)γ² − 2(1 − μ)γ − (1 − μ) = 0`.
fn solve_l3_gamma(mu: f64) -> Result<f64, OrbitsError> {
    let g = 1.0 - (7.0 / 12.0) * mu;
    let om = 1.0 - mu;
    solve_quintic(
        [1.0, 2.0 + mu, 1.0 + 2.0 * mu, -om, -2.0 * om, -om],
        g,
        "lagrange_points(L3)",
    )
}

fn solve_quintic(c: [f64; 6], initial: f64, solver: &'static str) -> Result<f64, OrbitsError> {
    const MAX_ITERS: u32 = 64;
    let mut x = initial;
    let mut residual = f64::INFINITY;
    for _ in 0..MAX_ITERS {
        // Horner evaluation of p(x) and p'(x).
        let f = ((((c[0] * x + c[1]) * x + c[2]) * x + c[3]) * x + c[4]) * x + c[5];
        let fp = (((5.0 * c[0] * x + 4.0 * c[1]) * x + 3.0 * c[2]) * x + 2.0 * c[3]) * x + c[4];
        residual = abs(f);
        if residual <= 1e-15 {
            return Ok(x);
        }
        if abs(fp) < 1e-30 {
            return Err(OrbitsError::NoConvergence {
                solver,
                iterations: MAX_ITERS,
                residual,
            });
        }
        let dx = -f / fp;
        x += dx;
        if abs(dx) <= 1e-15 * (1.0 + abs(x)) {
            return Ok(x);
        }
    }
    Err(OrbitsError::NoConvergence {
        solver,
        iterations: MAX_ITERS,
        residual,
    })
}
