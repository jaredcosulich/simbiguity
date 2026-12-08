//! Implicit nonlinear capillary diffusion solver via the Kirchhoff transform.
//!
//! Moisture transport in an unsaturated porous medium obeys Richards'
//! horizontal diffusion equation:
//!
//! ```text
//! ∂θ / ∂t = ∇ · ( D(θ) ∇θ )
//! ```
//!
//! with exponential diffusivity `D(θ) = D₀ · exp(B · θ / θ_sat)` (Hall & Hoff,
//! *Water Transport in Brick, Stone and Concrete*, Ch. 3). Introducing the
//! Kirchhoff potential
//!
//! ```text
//! u = Φ(θ) = ∫₀^θ D(s) ds = (D₀ · θ_sat / B) · (exp(B · θ / θ_sat) − 1)
//! ```
//!
//! turns the flux into `−∇u` directly. A backward-Euler step in `u` has
//! residual `R(u) = θ(u) − θⁿ + Δt · L u = 0`, whose Newton Jacobian
//! `J_u = diag(1 / D(θ)) + Δt · L` is **symmetric positive definite (SPD)**
//! for every `Δt > 0`.
//!
//! - On a 1D column (`height == 1`), `J_u` is tridiagonal and solved exactly
//!   by the Thomas algorithm.
//! - On a 2D sheet, `J_u` is solved deterministically by Jacobi-preconditioned
//!   conjugate gradients (PCG).
//! - Face fluxes `F_ij = Δt · α_ij · (u_i − u_j) / Δx²` are exact and
//!   antisymmetric, conserving total water mass to floating-point precision.

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_math::float::{abs, exp, ln};

/// Steepness parameter `B` in the exponential diffusivity
/// `D(θ) = D₀ · exp(B · θ / θ_sat)` (Hall & Hoff typically use `B ≈ 6–8` for
/// sharp capillary wetting fronts in brick, plaster, paper and cloth).
pub const DIFFUSIVITY_STEEPNESS: f64 = 6.0;

/// Exact dimensionless Boltzmann constant `K(B)²` for `B = 6.0` relating
/// sorptivity `S` to base diffusivity `D₀`:
/// `S² = θ_sat² · D₀ · K(B)²`.
///
/// Computed by solving Philip's Boltzmann ODE for `D(Θ) = exp(6 Θ)` to
/// 8 significant digits (`K(6) = 11.07169667`, `K(6)² = 122.58246715`).
pub const BOLTZMANN_K_SQUARED: f64 = 122.582_467_15;

/// Left-edge boundary condition for a sheet.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Boundary {
    /// Zero-flux sealed edges on all four sides (default for drops and spills).
    #[default]
    Sealed,
    /// Left boundary (`x = 0`) held in free contact with liquid water at
    /// `θ = θ_sat` (Hall & Hoff 1D capillary sorptivity imbibition).
    SaturatedLeft,
}

/// Calibrated Kirchhoff–Richards diffusion parameters for a porous material.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct DiffusivityModel {
    /// Saturated volumetric moisture content `θ_sat` (`m³/m³`).
    pub theta_sat: f64,
    /// Base diffusivity `D₀` (`m²/s`) at `θ = 0`.
    pub d0: f64,
    /// Exponential steepness `B`.
    pub b: f64,
}

impl DiffusivityModel {
    /// Calibrates `D₀` so 1D horizontal uptake from a saturated face follows
    /// `i(t) = S · √t` with sorptivity `S` (`m / √s`) and saturated moisture
    /// content `theta_sat`.
    pub fn from_sorptivity(sorptivity: f64, theta_sat: f64) -> Self {
        let d0 = if sorptivity > 0.0 && theta_sat > 0.0 {
            (sorptivity * sorptivity) / (theta_sat * theta_sat * BOLTZMANN_K_SQUARED)
        } else {
            0.0
        };
        Self {
            theta_sat,
            d0,
            b: DIFFUSIVITY_STEEPNESS,
        }
    }

    /// True if capillary diffusion is active (`D₀ > 0` and `θ_sat > 0`).
    #[inline]
    pub fn is_active(&self) -> bool {
        self.d0 > 0.0 && self.theta_sat > 0.0
    }

    /// Moisture diffusivity `D(θ) = D₀ · exp(B · θ / θ_sat)` (`m²/s`).
    #[inline]
    pub fn diffusivity(&self, theta: f64) -> f64 {
        if !self.is_active() {
            return 0.0;
        }
        let s = (theta / self.theta_sat).clamp(0.0, 1.5);
        self.d0 * exp(self.b * s)
    }

    /// Kirchhoff potential `u = Φ(θ) = (D₀ · θ_sat / B) · (exp(B · θ / θ_sat) − 1)`.
    #[inline]
    pub fn phi(&self, theta: f64) -> f64 {
        if !self.is_active() || theta <= 0.0 {
            return 0.0;
        }
        let scale = self.d0 * self.theta_sat / self.b;
        let s = (theta / self.theta_sat).clamp(0.0, 1.5);
        scale * (exp(self.b * s) - 1.0)
    }

    /// Inverse Kirchhoff transform `θ(u) = (θ_sat / B) · ln(1 + B · u / (D₀ · θ_sat))`.
    #[inline]
    pub fn theta_of_phi(&self, u: f64) -> f64 {
        if !self.is_active() || u <= 0.0 {
            return 0.0;
        }
        let scale = self.d0 * self.theta_sat / self.b;
        (self.theta_sat / self.b) * ln(1.0 + u / scale)
    }
}

/// Output of one implicit capillary diffusion step: conservative face fluxes in
/// `θ`-units transferred across interior faces during `dt`.
pub(crate) struct DiffusionFluxes {
    /// Flux from `(x, y)` to `(x + 1, y)` (`width * height`, last column `0`).
    pub flux_x: Vec<f64>,
    /// Flux from `(x, y)` to `(x, y + 1)` (`width * height`, last row `0`).
    pub flux_y: Vec<f64>,
}

/// Advances `theta` by one backward-Euler capillary diffusion step of length
/// `dt` seconds on a `width × height` grid of spacing `dx` metres with grain
/// anisotropy `[ax, ay]`, updating `theta` conservatively and returning the
/// interior face fluxes for upwind solute advection.
#[allow(clippy::too_many_arguments)]
pub(crate) fn step_diffusion(
    theta: &mut [f64],
    width: usize,
    height: usize,
    dx: f64,
    anisotropy: [f64; 2],
    model: DiffusivityModel,
    boundary: Boundary,
    dt: f64,
) -> DiffusionFluxes {
    let n = width * height;
    let mut flux_x = vec![0.0; n];
    let mut flux_y = vec![0.0; n];
    if !model.is_active() || dt <= 0.0 || dx <= 0.0 || n == 0 {
        return DiffusionFluxes { flux_x, flux_y };
    }

    let inv_dx2 = 1.0 / (dx * dx);
    let cx = anisotropy[0] * dt * inv_dx2;
    let cy = anisotropy[1] * dt * inv_dx2;
    let u_left = if boundary == Boundary::SaturatedLeft {
        Some(model.phi(model.theta_sat))
    } else {
        None
    };

    let mut u: Vec<f64> = theta.iter().map(|&t| model.phi(t)).collect();
    let mut inv_d = vec![0.0; n];
    let mut rhs = vec![0.0; n];

    // Fixed small number of Newton iterations (converges rapidly with Kirchhoff SPD).
    const MAX_NEWTON: usize = 6;
    for _ in 0..MAX_NEWTON {
        let mut max_res = 0.0;
        for y in 0..height {
            let row = y * width;
            for x in 0..width {
                let i = row + x;
                let ti = model.theta_of_phi(u[i]);
                let d_val = model.diffusivity(ti);
                inv_d[i] = 1.0 / d_val;

                let mut flux_in = 0.0;
                if x > 0 {
                    flux_in += cx * (u[i - 1] - u[i]);
                } else if let Some(u_bc) = u_left {
                    // Half-cell distance dx/2 from cell centre to the x = 0 face.
                    flux_in += 2.0 * cx * (u_bc - u[i]);
                }
                if x + 1 < width {
                    flux_in += cx * (u[i + 1] - u[i]);
                }
                if y > 0 {
                    flux_in += cy * (u[i - width] - u[i]);
                }
                if y + 1 < height {
                    flux_in += cy * (u[i + width] - u[i]);
                }

                let res = ti - theta[i] - flux_in;
                rhs[i] = -res;
                let a = abs(res);
                if a > max_res {
                    max_res = a;
                }
            }
        }
        if max_res < 1e-10 {
            break;
        }

        let du = if height == 1 {
            solve_tridiagonal(&inv_d, &rhs, cx, u_left.is_some())
        } else {
            solve_pcg(&inv_d, &rhs, width, height, cx, cy, u_left.is_some())
        };

        for i in 0..n {
            let next = u[i] + du[i];
            u[i] = if next > 0.0 { next } else { 0.0 };
        }
    }

    // Compute exact antisymmetric interior fluxes from the converged Kirchhoff potential.
    for y in 0..height {
        let row = y * width;
        for x in 0..width {
            let i = row + x;
            if x + 1 < width {
                flux_x[i] = cx * (u[i] - u[i + 1]);
            }
            if y + 1 < height {
                flux_y[i] = cy * (u[i] - u[i + width]);
            }
        }
    }

    // Conservative update: exact mass conservation under Sealed boundaries,
    // plus exact reservoir inflow on the x = 0 face under SaturatedLeft.
    for y in 0..height {
        let row = y * width;
        if let Some(u_bc) = u_left {
            theta[row] += 2.0 * cx * (u_bc - u[row]);
        }
        for x in 0..width {
            let i = row + x;
            if x + 1 < width {
                let f = flux_x[i];
                theta[i] -= f;
                theta[i + 1] += f;
            }
            if y + 1 < height {
                let f = flux_y[i];
                theta[i] -= f;
                theta[i + width] += f;
            }
        }
    }

    DiffusionFluxes { flux_x, flux_y }
}

/// Exact Thomas algorithm for the 1D SPD tridiagonal Jacobian
/// `J_u = diag(inv_d) + cx · L_1d`.
fn solve_tridiagonal(inv_d: &[f64], rhs: &[f64], cx: f64, saturated_left: bool) -> Vec<f64> {
    let n = inv_d.len();
    if n == 0 {
        return Vec::new();
    }
    let mut cp = vec![0.0; n];
    let mut dp = vec![0.0; n];

    let b0 = inv_d[0] + if saturated_left { 2.0 * cx } else { 0.0 } + if n > 1 { cx } else { 0.0 };
    let d0 = if n > 1 { -cx } else { 0.0 };
    cp[0] = d0 / b0;
    dp[0] = rhs[0] / b0;

    for i in 1..n {
        let a_i = -cx;
        let d_i = if i + 1 < n { -cx } else { 0.0 };
        let b_i = inv_d[i] + cx + if i + 1 < n { cx } else { 0.0 };
        let denom = b_i - a_i * cp[i - 1];
        cp[i] = d_i / denom;
        dp[i] = (rhs[i] - a_i * dp[i - 1]) / denom;
    }

    let mut x = vec![0.0; n];
    x[n - 1] = dp[n - 1];
    for i in (0..n - 1).rev() {
        x[i] = dp[i] - cp[i] * x[i + 1];
    }
    x
}

/// Deterministic Jacobi-preconditioned Conjugate Gradient solver for the 2D
/// SPD Newton Jacobian `J_u = diag(inv_d) + L`.
fn solve_pcg(
    inv_d: &[f64],
    rhs: &[f64],
    width: usize,
    height: usize,
    cx: f64,
    cy: f64,
    saturated_left: bool,
) -> Vec<f64> {
    let n = width * height;
    let mut x = vec![0.0; n];
    let mut r = rhs.to_vec();
    let mut diag = vec![0.0; n];

    for y in 0..height {
        let row = y * width;
        for xi in 0..width {
            let i = row + xi;
            let mut d = inv_d[i];
            if xi > 0 {
                d += cx;
            } else if saturated_left {
                d += 2.0 * cx;
            }
            if xi + 1 < width {
                d += cx;
            }
            if y > 0 {
                d += cy;
            }
            if y + 1 < height {
                d += cy;
            }
            diag[i] = d;
        }
    }

    let mut z = vec![0.0; n];
    let mut rz = 0.0;
    for i in 0..n {
        z[i] = r[i] / diag[i];
        rz += r[i] * z[i];
    }
    if rz < 1e-28 {
        return x;
    }
    let rz_tol = (rz * 1e-12).max(1e-26);

    let mut p = z.clone();
    let mut ap = vec![0.0; n];
    let max_iters = (width + height).clamp(24, 48);

    for _ in 0..max_iters {
        let mut p_ap = 0.0;
        for y in 0..height {
            let row = y * width;
            for xi in 0..width {
                let i = row + xi;
                let mut v = diag[i] * p[i];
                if xi > 0 {
                    v -= cx * p[i - 1];
                }
                if xi + 1 < width {
                    v -= cx * p[i + 1];
                }
                if y > 0 {
                    v -= cy * p[i - width];
                }
                if y + 1 < height {
                    v -= cy * p[i + width];
                }
                ap[i] = v;
                p_ap += p[i] * v;
            }
        }
        if p_ap <= 1e-32 {
            break;
        }
        let alpha = rz / p_ap;
        let mut rz_new = 0.0;
        for i in 0..n {
            x[i] += alpha * p[i];
            r[i] -= alpha * ap[i];
            z[i] = r[i] / diag[i];
            rz_new += r[i] * z[i];
        }
        if rz_new < rz_tol {
            break;
        }
        let beta = rz_new / rz;
        for i in 0..n {
            p[i] = z[i] + beta * p[i];
        }
        rz = rz_new;
    }

    x
}
