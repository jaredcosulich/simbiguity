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

use simbiguity_math::float::{abs, exp, ln};

use crate::linear::{solve_pcg_into, solve_tridiagonal_into, GridParams, SolverScratch};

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
    pub fn is_active(&self) -> bool {
        self.d0 > 0.0 && self.theta_sat > 0.0
    }

    /// Moisture diffusivity `D(θ) = D₀ · exp(B · θ / θ_sat)` (`m²/s`).
    pub fn diffusivity(&self, theta: f64) -> f64 {
        if !self.is_active() {
            return 0.0;
        }
        if theta <= 0.0 {
            return self.d0;
        }
        let s = (theta / self.theta_sat).clamp(0.0, 1.5);
        self.d0 * exp(self.b * s)
    }

    /// Kirchhoff potential `u = Φ(θ) = (D₀ · θ_sat / B) · (exp(B · θ / θ_sat) − 1)`.
    pub fn phi(&self, theta: f64) -> f64 {
        if !self.is_active() || theta <= 0.0 {
            return 0.0;
        }
        let scale = self.d0 * self.theta_sat / self.b;
        let s = (theta / self.theta_sat).clamp(0.0, 1.5);
        scale * (exp(self.b * s) - 1.0)
    }

    /// Inverse Kirchhoff transform `θ(u) = (θ_sat / B) · ln(1 + B · u / (D₀ · θ_sat))`.
    pub fn theta_of_phi(&self, u: f64) -> f64 {
        if !self.is_active() || u <= 0.0 {
            return 0.0;
        }
        let scale = self.d0 * self.theta_sat / self.b;
        (self.theta_sat / self.b) * ln(1.0 + u / scale)
    }
}

/// Iteration counts recorded by the most recent implicit diffusion solve.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DiffusionStats {
    /// Newton iterations executed during the step.
    pub newton_iters: usize,
    /// Total Jacobi-PCG iterations summed across all Newton solves (`0` for 1D Thomas).
    pub pcg_iters: usize,
}

/// Advances `theta` by one backward-Euler capillary diffusion step of length
/// `dt` seconds on a `width × height` grid of spacing `dx` metres with grain
/// anisotropy `[ax, ay]`, updating `theta` conservatively and writing the
/// interior face fluxes into `scratch` for upwind solute advection.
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
    scratch: &mut SolverScratch,
) {
    let n = width * height;
    scratch.last_stats = DiffusionStats::default();
    if theta.len() < n {
        return;
    }
    let theta = &mut theta[..n];
    let s = scratch.slices_mut(n);
    s.flux_x.fill(0.0);
    s.flux_y.fill(0.0);
    if !model.is_active() || dt <= 0.0 || dx <= 0.0 || n == 0 {
        return;
    }

    let inv_dx2 = 1.0 / (dx * dx);
    let grid = GridParams {
        width,
        height,
        cx: anisotropy[0] * dt * inv_dx2,
        cy: anisotropy[1] * dt * inv_dx2,
        u_left: if boundary == Boundary::SaturatedLeft {
            Some(model.phi(model.theta_sat))
        } else {
            None
        },
    };

    for (ui, &t) in s.u.iter_mut().zip(theta.iter()) {
        *ui = model.phi(t);
    }

    let inv_d0 = 1.0 / model.d0;
    let mut stats = DiffusionStats::default();

    // Fixed small number of Newton iterations (converges rapidly with Kirchhoff SPD).
    const MAX_NEWTON: usize = 6;
    for _ in 0..MAX_NEWTON {
        let max_res = assemble_newton_residual(s.u, theta, &grid, model, inv_d0, s.inv_d, s.rhs);
        if max_res < 1e-10 {
            break;
        }

        stats.newton_iters += 1;
        if height == 1 {
            solve_tridiagonal_into(s.inv_d, s.rhs, &grid, s.work);
        } else {
            stats.pcg_iters += solve_pcg_into(s.inv_d, s.rhs, &grid, s.work);
        }

        for (ui, &dui) in s.u.iter_mut().zip(s.work.iter()) {
            let next = *ui + dui;
            *ui = if next > 0.0 { next } else { 0.0 };
        }
    }

    apply_conservative_fluxes(s.u, theta, s.flux_x, s.flux_y, &grid);
    scratch.last_stats = stats;
}

/// Computes exact antisymmetric interior face fluxes from the converged
/// Kirchhoff potential `u` and applies the conservative update to `theta`
/// (including reservoir inflow on the `x = 0` face under `SaturatedLeft`).
fn apply_conservative_fluxes(
    u: &[f64],
    theta: &mut [f64],
    flux_x: &mut [f64],
    flux_y: &mut [f64],
    grid: &GridParams,
) {
    let (w, h, cx, cy) = (grid.width, grid.height, grid.cx, grid.cy);
    for y in 0..h {
        let row = y * w;
        if let Some(u_bc) = grid.u_left {
            theta[row] += 2.0 * cx * (u_bc - u[row]);
        }
        for x in 0..w {
            let i = row + x;
            if x + 1 < w {
                let f = cx * (u[i] - u[i + 1]);
                flux_x[i] = f;
                theta[i] -= f;
                theta[i + 1] += f;
            }
            if y + 1 < h {
                let f = cy * (u[i] - u[i + w]);
                flux_y[i] = f;
                theta[i] -= f;
                theta[i + w] += f;
            }
        }
    }
}

fn assemble_newton_residual(
    u: &[f64],
    theta: &[f64],
    grid: &GridParams,
    model: DiffusivityModel,
    inv_d0: f64,
    inv_d: &mut [f64],
    rhs: &mut [f64],
) -> f64 {
    let (w, h, cx, cy) = (grid.width, grid.height, grid.cx, grid.cy);
    let mut max_res = 0.0;
    for y in 0..h {
        let row = y * w;
        let has_up = y > 0;
        let has_dn = y + 1 < h;
        for x in 0..w {
            let i = row + x;
            let ui = u[i];
            let ti = if ui <= 0.0 {
                inv_d[i] = inv_d0;
                0.0
            } else {
                let t = model.theta_of_phi(ui);
                inv_d[i] = 1.0 / model.diffusivity(t);
                t
            };

            let mut flux_in = 0.0;
            if x > 0 {
                flux_in += cx * (u[i - 1] - ui);
            } else if let Some(u_bc) = grid.u_left {
                // Half-cell distance dx/2 from cell centre to the x = 0 face.
                flux_in += 2.0 * cx * (u_bc - ui);
            }
            if x + 1 < w {
                flux_in += cx * (u[i + 1] - ui);
            }
            if has_up {
                flux_in += cy * (u[i - w] - ui);
            }
            if has_dn {
                flux_in += cy * (u[i + w] - ui);
            }

            let res = ti - theta[i] - flux_in;
            rhs[i] = -res;
            let a = abs(res);
            if a > max_res {
                max_res = a;
            }
        }
    }
    max_res
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    /// Diffusivity dry fast-path returns exact base diffusivity `d0` for `theta <= 0`
    /// and matches `d0 * exp(B * s)` for positive moisture; inactive models return 0.
    #[test]
    fn diffusivity_dry_fast_path_and_inactive_behavior() {
        let inactive = DiffusivityModel::from_sorptivity(0.0, 0.35);
        assert!(!inactive.is_active());
        assert_eq!(inactive.diffusivity(0.0), 0.0);
        assert_eq!(inactive.diffusivity(0.2), 0.0);

        let model = DiffusivityModel::from_sorptivity(0.2e-3, 0.40);
        assert!(model.is_active());
        assert_eq!(model.diffusivity(0.0), model.d0);
        assert_eq!(model.diffusivity(-0.05), model.d0);
        assert!(model.diffusivity(0.2) > model.d0);
    }

    /// `apply_conservative_fluxes` conserves total moisture under sealed
    /// boundaries and adds exact left-edge reservoir inflow under `SaturatedLeft`.
    #[test]
    fn apply_conservative_fluxes_conserves_mass_and_applies_left_bc() {
        let u = [1.0, 0.4, 0.1, 0.2];
        let mut theta = [0.3, 0.1, 0.05, 0.0];
        let before: f64 = theta.iter().sum();
        let (mut fx, mut fy) = ([0.0; 4], [0.0; 4]);
        let g = GridParams {
            width: 2,
            height: 2,
            cx: 0.2,
            cy: 0.1,
            u_left: None,
        };
        apply_conservative_fluxes(&u, &mut theta, &mut fx, &mut fy, &g);
        let after: f64 = theta.iter().sum();
        assert!((after - before).abs() < 1e-15);
        assert!(fx[0] > 0.0 && fy[0] > 0.0);

        let mut theta_bc = [0.0; 4];
        let g_bc = GridParams {
            u_left: Some(2.0),
            ..g
        };
        apply_conservative_fluxes(&u, &mut theta_bc, &mut fx, &mut fy, &g_bc);
        let expected_inflow = 2.0 * 0.2 * ((2.0 - u[0]) + (2.0 - u[2]));
        let total: f64 = theta_bc.iter().sum();
        assert!((total - expected_inflow).abs() < 1e-15);
    }

    /// `step_diffusion` records non-zero Newton and PCG iteration counts on a
    /// 2D wetting gradient and zero iterations on a uniform dry sheet.
    #[test]
    fn step_diffusion_records_stats_and_skips_dry_sheet() {
        let model = DiffusivityModel::from_sorptivity(0.2e-3, 0.40);
        let mut scratch = SolverScratch::new(25);
        let mut dry = vec![0.0; 25];
        step_diffusion(
            &mut dry,
            5,
            5,
            2.0e-3,
            [1.0, 1.0],
            model,
            Boundary::Sealed,
            1.0,
            &mut scratch,
        );
        assert_eq!(scratch.last_stats.newton_iters, 0);
        assert_eq!(scratch.last_stats.pcg_iters, 0);

        let mut wet = vec![0.0; 25];
        wet[12] = 0.35;
        step_diffusion(
            &mut wet,
            5,
            5,
            2.0e-3,
            [1.0, 1.0],
            model,
            Boundary::Sealed,
            1.0,
            &mut scratch,
        );
        assert!(scratch.last_stats.newton_iters >= 1);
        assert!(scratch.last_stats.pcg_iters >= 1);
    }
}
