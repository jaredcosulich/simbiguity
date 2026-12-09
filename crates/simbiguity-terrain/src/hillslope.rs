//! Hillslope processes: linear soil-creep diffusion (`∂h/∂t = D·∇²h`) and
//! mass-conserving talus slumping toward each rock layer's angle of repose.

use simbiguity_math::float;

use crate::layers::Layers;

/// Boundary condition for hillslope diffusion.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiffusionBoundary {
    /// Perimeter elevations remain pinned (base level).
    FixedBaseLevel,
    /// Zero-flux Neumann edges (`∂h/∂n = 0`), useful for 1D analytic diffusion checks.
    ZeroFlux,
}

/// Advances `heights` by `dt_years` under linear hillslope diffusion
/// `∂h/∂t = D · ∇²h` using `scratch` (same length as `heights`).
///
/// Automatically sub-steps explicit 5-point Laplacian updates when `D·dt/dx²`
/// fits within a reasonable explicit step budget (preserving `< 0.1%` accuracy
/// against analytic Gaussian diffusion), and switches to unconditionally stable
/// Red–Black Gauss–Seidel backward Euler for very stiff geological time steps.
#[allow(clippy::too_many_arguments)]
pub fn step_hillslope_diffusion(
    width: usize,
    height: usize,
    cell_size: f64,
    diffusivity: f64,
    dt_years: f64,
    boundary: DiffusionBoundary,
    heights: &mut [f64],
    scratch: &mut [f64],
) {
    if diffusivity <= 0.0 || dt_years <= 0.0 || width < 3 || height < 3 {
        return;
    }

    let dx2 = cell_size * cell_size;
    let fourier = diffusivity * dt_years / dx2;
    if fourier <= 0.0 {
        return;
    }

    // Explicit CFL limit for 2D 5-point stencil is 0.25; use 0.20 for accuracy.
    if fourier <= 25.0 {
        let substeps = (float::floor(fourier / 0.20) as usize + 1).max(1);
        let alpha = fourier / substeps as f64;
        for _ in 0..substeps {
            explicit_diffusion_substep(width, height, alpha, boundary, heights, scratch);
        }
    } else {
        // Unconditionally stable backward-Euler solve: (I - fourier * L) h_new = h_old.
        implicit_diffusion_step(width, height, fourier, boundary, heights, scratch, 20);
    }
}

fn explicit_diffusion_substep(
    w: usize,
    h: usize,
    alpha: f64,
    boundary: DiffusionBoundary,
    heights: &mut [f64],
    scratch: &mut [f64],
) {
    scratch.copy_from_slice(heights);
    for y in 1..(h - 1) {
        let row = y * w;
        for x in 1..(w - 1) {
            let i = row + x;
            let lap = scratch[i - 1] + scratch[i + 1] + scratch[i - w] + scratch[i + w]
                - 4.0 * scratch[i];
            heights[i] = scratch[i] + alpha * lap;
        }
    }
    if boundary == DiffusionBoundary::ZeroFlux {
        apply_zero_flux_edges(w, h, heights);
    }
}

fn implicit_diffusion_step(
    w: usize,
    h: usize,
    fourier: f64,
    boundary: DiffusionBoundary,
    heights: &mut [f64],
    rhs: &mut [f64],
    iterations: usize,
) {
    rhs.copy_from_slice(heights);
    let inv_diag = 1.0 / (1.0 + 4.0 * fourier);
    for _ in 0..iterations {
        for parity in 0..2usize {
            for y in 1..(h - 1) {
                let row = y * w;
                let x_start = 1 + ((y + parity) & 1);
                let mut x = x_start;
                while x < w - 1 {
                    let i = row + x;
                    let sum_nbr = heights[i - 1] + heights[i + 1] + heights[i - w] + heights[i + w];
                    heights[i] = (rhs[i] + fourier * sum_nbr) * inv_diag;
                    x += 2;
                }
            }
        }
        if boundary == DiffusionBoundary::ZeroFlux {
            apply_zero_flux_edges(w, h, heights);
        }
    }
}

fn apply_zero_flux_edges(w: usize, h: usize, heights: &mut [f64]) {
    for x in 1..(w - 1) {
        heights[x] = heights[w + x];
        heights[(h - 1) * w + x] = heights[(h - 2) * w + x];
    }
    for y in 0..h {
        heights[y * w] = heights[y * w + 1];
        heights[y * w + (w - 1)] = heights[y * w + (w - 2)];
    }
}

/// Runs `iterations` passes of mass-conserving 8-neighbour talus slumping
/// (thermal erosion): whenever a slope between cell `i` and neighbour `j`
/// exceeds `tan(talus_angle)` for the exposed rock stratum, material slides
/// downhill until slopes relax to the angle of repose.
///
/// Returns the maximum remaining slope angle (radians) among interior cells.
#[allow(clippy::too_many_arguments)]
pub fn relax_talus(
    width: usize,
    height: usize,
    cell_size: f64,
    layers: &Layers,
    rate: f64,
    iterations: usize,
    pin_boundary: bool,
    heights: &mut [f64],
    delta: &mut [f64],
) -> f64 {
    if width < 3 || height < 3 || iterations == 0 || rate <= 0.0 {
        return max_slope_angle(width, height, cell_size, heights);
    }

    let rate = rate.clamp(0.0, 0.5);
    let diag_dist = cell_size * core::f64::consts::SQRT_2;

    // Precompute `tan(talus_angle)` once per rock stratum so the inner cell loop
    // performs zero trigonometric calls.
    let strata = layers.strata();
    let uniform_tan = if strata.len() == 1 {
        Some(float::tan(strata[0].talus_angle))
    } else {
        None
    };
    let mut stratum_tan = [0.0f64; 16];
    let mut stratum_top = [f64::INFINITY; 16];
    let n_strata = strata.len().min(16);
    if uniform_tan.is_none() {
        for (idx, layer) in strata.iter().take(n_strata).enumerate() {
            stratum_tan[idx] = float::tan(layer.talus_angle);
            stratum_top[idx] = layer.top_elevation;
        }
    }

    for _ in 0..iterations {
        delta.fill(0.0);
        let mut any_moved = false;

        for y in 1..(height - 1) {
            let row = y * width;
            for x in 1..(width - 1) {
                let i = row + x;
                let hi = heights[i];
                let tan_repose = match uniform_tan {
                    Some(t) => t,
                    None => {
                        let mut found = stratum_tan[n_strata - 1];
                        for idx in 0..n_strata {
                            if hi <= stratum_top[idx] {
                                found = stratum_tan[idx];
                                break;
                            }
                        }
                        found
                    }
                };
                let crit_card = cell_size * tan_repose;
                let crit_diag = diag_dist * tan_repose;

                let nbrs = [
                    (i - width - 1, crit_diag),
                    (i - width, crit_card),
                    (i - width + 1, crit_diag),
                    (i - 1, crit_card),
                    (i + 1, crit_card),
                    (i + width - 1, crit_diag),
                    (i + width, crit_card),
                    (i + width + 1, crit_diag),
                ];

                let mut excess = [0.0f64; 8];
                let mut total_excess = 0.0;
                let mut max_excess = 0.0;
                for (k, &(ni, crit)) in nbrs.iter().enumerate() {
                    let ex = (hi - heights[ni]) - crit;
                    if ex > 0.0 {
                        excess[k] = ex;
                        total_excess += ex;
                        if ex > max_excess {
                            max_excess = ex;
                        }
                    }
                }

                if total_excess > 1e-12 {
                    any_moved = true;
                    // Move at most `rate * max_excess` so a single pass never
                    // inverts the slope between two neighbours.
                    let moved = rate * max_excess;
                    delta[i] -= moved;
                    let scale = moved / total_excess;
                    for (k, &(ni, _)) in nbrs.iter().enumerate() {
                        if excess[k] > 0.0 {
                            delta[ni] += excess[k] * scale;
                        }
                    }
                }
            }
        }

        if !any_moved {
            break;
        }

        for y in 0..height {
            for x in 0..width {
                let on_edge = x == 0 || y == 0 || x + 1 == width || y + 1 == height;
                if pin_boundary && on_edge {
                    continue;
                }
                let i = y * width + x;
                heights[i] += delta[i];
            }
        }
    }

    max_slope_angle(width, height, cell_size, heights)
}

/// Computes the maximum D8 steepest-descent slope angle (in radians) across
/// interior cells of `heights`.
pub fn max_slope_angle(width: usize, height: usize, cell_size: f64, heights: &[f64]) -> f64 {
    if width < 3 || height < 3 || cell_size <= 0.0 {
        return 0.0;
    }
    let inv_card = 1.0 / cell_size;
    let inv_diag = core::f64::consts::FRAC_1_SQRT_2 / cell_size;
    let mut max_s = 0.0f64;

    for y in 1..(height - 1) {
        let row = y * width;
        for x in 1..(width - 1) {
            let i = row + x;
            let hi = heights[i];
            let candidates = [
                (hi - heights[i - width - 1]) * inv_diag,
                (hi - heights[i - width]) * inv_card,
                (hi - heights[i - width + 1]) * inv_diag,
                (hi - heights[i - 1]) * inv_card,
                (hi - heights[i + 1]) * inv_card,
                (hi - heights[i + width - 1]) * inv_diag,
                (hi - heights[i + width]) * inv_card,
                (hi - heights[i + width + 1]) * inv_diag,
            ];
            for s in candidates {
                if s > max_s {
                    max_s = s;
                }
            }
        }
    }

    float::atan(max_s)
}
