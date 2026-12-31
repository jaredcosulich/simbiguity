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

/// Computes the two linear-theory libration frequencies `(ω_long / n, ω_short / n)`
/// around the triangular Lagrange points `L4` and `L5` in units of the orbital
/// mean motion `n`.
///
/// The frequencies are the positive roots of the characteristic quartic
/// `ω⁴ − ω² + (27/4)·μ(1 − μ) = 0` (Murray & Dermott, *Solar System Dynamics*,
/// 1999, §3.8, eqs. 3.142–3.146; Szebehely, *Theory of Orbits*, 1967, §5.3):
///
/// - `ω_long / n`: slow (tadpole) libration frequency.
/// - `ω_short / n`: fast (epicyclic) frequency.
///
/// Returns [`OrbitsError::InvalidMassRatio`] when `mu` is outside `(0, 0.5]`
/// or when `mu >= ROUTH_CRITICAL_MU` (where the roots cease to be distinct
/// real frequencies and `L4`/`L5` are linearly unstable).
pub fn l4_libration_frequencies(mu: f64) -> Result<(f64, f64), OrbitsError> {
    validate_mu(mu)?;
    if mu >= ROUTH_CRITICAL_MU {
        return Err(OrbitsError::InvalidMassRatio(mu));
    }
    let q = 27.0 * mu * (1.0 - mu);
    // Clamp against tiny negative rounding residuals within 1–2 ULPs of ROUTH_CRITICAL_MU.
    let disc = (1.0 - q).max(0.0);
    let root_disc = sqrt(disc);
    let omega_short_sq = 0.5 * (1.0 + root_disc);
    // Rationalised form avoids catastrophic cancellation in `1 − √(1 − q)` for small μ.
    let omega_long_sq = q / (4.0 * omega_short_sq);
    Ok((sqrt(omega_long_sq), sqrt(omega_short_sq)))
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

#[cfg(test)]
mod tests {
    use core::f64::consts::FRAC_1_SQRT_2;

    use simbiguity_math::float::abs;

    use super::{l4_libration_frequencies, ROUTH_CRITICAL_MU};
    use crate::{OrbitsError, GM_EARTH_MOON, GM_JUPITER, GM_SUN};

    /// Verifies that both positive roots returned by `l4_libration_frequencies`
    /// satisfy the CR3BP characteristic quartic `ω⁴ − ω² + (27/4)·μ(1−μ) = 0`
    /// (and Vieta's sum/product identities) to `<= 1e-15` across small and
    /// moderate mass ratios, including the Sun–Jupiter Trojan periods.
    #[test]
    fn l4_frequencies_satisfy_their_quartic() {
        let mu_earth = GM_EARTH_MOON / (GM_SUN + GM_EARTH_MOON);
        let mu_jupiter = GM_JUPITER / (GM_SUN + GM_JUPITER);
        let cases = [1e-9, mu_earth, mu_jupiter, 0.01, 0.03, 0.038];

        for mu in cases {
            let (w_long, w_short) = l4_libration_frequencies(mu).expect("stable mass ratio");
            assert!(
                0.0 < w_long && w_long < w_short && w_short < 1.0,
                "unexpected ordering for mu={mu}: w_long={w_long}, w_short={w_short}"
            );

            let c = 6.75 * mu * (1.0 - mu);
            let res_long = abs(w_long.powi(4) - w_long.powi(2) + c);
            let res_short = abs(w_short.powi(4) - w_short.powi(2) + c);
            assert!(
                res_long <= 1e-15,
                "slow root quartic residual {res_long:.3e} > 1e-15 for mu={mu}"
            );
            assert!(
                res_short <= 1e-15,
                "fast root quartic residual {res_short:.3e} > 1e-15 for mu={mu}"
            );
            assert!(abs((w_long * w_long + w_short * w_short) - 1.0) <= 1e-15);
            assert!(abs((w_long * w_long * w_short * w_short) - c) <= 1e-15);
        }

        let (w_l_jup, w_s_jup) = l4_libration_frequencies(mu_jupiter).expect("Sun-Jupiter");
        assert!(abs(1.0 / w_l_jup - 12.4279) < 1e-3);
        assert!(abs(1.0 / w_s_jup - 1.003253) < 1e-5);
    }

    /// Verifies that both L4 libration frequencies converge smoothly to
    /// `1 / √2` without NaN as `μ` approaches `ROUTH_CRITICAL_MU` from below.
    #[test]
    fn l4_frequencies_merge_at_routh_critical_mu() {
        let mu_near = ROUTH_CRITICAL_MU - 1e-12;
        let (w_l, w_s) = l4_libration_frequencies(mu_near).expect("just below Routh");
        assert!(abs(w_l - FRAC_1_SQRT_2) < 1e-5, "w_l={w_l}");
        assert!(abs(w_s - FRAC_1_SQRT_2) < 1e-5, "w_s={w_s}");

        let mu_prev_ulp = f64::from_bits(ROUTH_CRITICAL_MU.to_bits() - 1);
        let (w_l_ulp, w_s_ulp) = l4_libration_frequencies(mu_prev_ulp).expect("1 ULP below Routh");
        assert!(w_l_ulp.is_finite() && w_s_ulp.is_finite());
        assert!(w_l_ulp <= w_s_ulp);
        assert!(abs(w_l_ulp - FRAC_1_SQRT_2) < 1e-7, "w_l_ulp={w_l_ulp}");
        assert!(abs(w_s_ulp - FRAC_1_SQRT_2) < 1e-7, "w_s_ulp={w_s_ulp}");
    }

    /// Verifies that `l4_libration_frequencies` refuses unstable mass ratios
    /// (`μ >= ROUTH_CRITICAL_MU`) and non-physical values (`<= 0`, `> 0.5`, NaN, ∞).
    #[test]
    fn l4_frequencies_refuse_unstable_mass_ratio() {
        let invalid = [
            ROUTH_CRITICAL_MU,
            ROUTH_CRITICAL_MU + 1e-9,
            0.05,
            0.5,
            0.6,
            0.0,
            -1e-4,
            f64::NAN,
            f64::INFINITY,
            f64::NEG_INFINITY,
        ];
        for mu in invalid {
            assert!(
                matches!(
                    l4_libration_frequencies(mu),
                    Err(OrbitsError::InvalidMassRatio(_))
                ),
                "expected InvalidMassRatio for mu={mu:?}"
            );
        }
    }
}
