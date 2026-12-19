//! Hillslope processes: linear soil-creep diffusion (`∂h/∂t = D·∇²h`) and
//! mass-conserving talus slumping toward each rock layer's angle of repose.

use alloc::vec;
use alloc::vec::Vec;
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
/// Uses a single explicit 5-point pass when `D·dt/dx² <= 0.20`, O(N)
/// Crank–Nicolson 2D ADI tridiagonal sweeps for moderate-to-stiff Fourier
/// numbers (`0.20 < Fo <= 25.0`, avoiding multi-substep explicit CFL chains),
/// and backward-Euler relaxation for extreme geological steps (`Fo > 25.0`).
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

    // Explicit CFL limit for 2D 5-point stencil is 0.25; use single-pass explicit <= 0.20.
    if fourier <= 0.20 {
        explicit_diffusion_substep(width, height, fourier, boundary, heights, scratch);
    } else if fourier <= 25.0 {
        adi_diffusion_steps(width, height, fourier, boundary, heights, scratch);
    } else {
        // Unconditionally stable backward-Euler solve: (I - fourier * L) h_new = h_old.
        implicit_diffusion_step(width, height, fourier, boundary, heights, scratch, 20);
    }
}

fn factor_1d_tridiag(m: usize, half: f64, zero_flux: bool) -> (Vec<f64>, Vec<f64>) {
    let mut c_prime = vec![0.0; m];
    let mut inv_denom = vec![0.0; m];
    for i in 0..m {
        let sub_mag = if i > 0 { half } else { 0.0 };
        let sup_mag = if i + 1 < m { half } else { 0.0 };
        let diag = if zero_flux {
            1.0 + sub_mag + sup_mag
        } else {
            1.0 + 2.0 * half
        };
        let denom = if i == 0 {
            diag
        } else {
            diag + sub_mag * c_prime[i - 1]
        };
        let inv = 1.0 / denom;
        inv_denom[i] = inv;
        c_prime[i] = -sup_mag * inv;
    }
    (c_prime, inv_denom)
}

fn solve_tridiag_factored(rhs: &mut [f64], half: f64, c_prime: &[f64], inv_denom: &[f64]) {
    let m = rhs.len();
    rhs[0] *= inv_denom[0];
    for i in 1..m {
        rhs[i] = (rhs[i] + half * rhs[i - 1]) * inv_denom[i];
    }
    for i in (0..(m - 1)).rev() {
        rhs[i] -= c_prime[i] * rhs[i + 1];
    }
}

/// Peaceman–Rachford Crank–Nicolson 2D ADI diffusion (`O(N)` per step).
fn adi_diffusion_steps(
    w: usize,
    h: usize,
    fourier: f64,
    boundary: DiffusionBoundary,
    heights: &mut [f64],
    scratch: &mut [f64],
) {
    let steps = (float::floor(fourier / 2.5) as usize + 1).max(1);
    let half = 0.5 * fourier / (steps as f64);
    let zero_flux = boundary == DiffusionBoundary::ZeroFlux;
    let m_x = w - 2;
    let m_y = h - 2;
    let (c_x, inv_x) = factor_1d_tridiag(m_x, half, zero_flux);
    let (c_y, inv_y) = factor_1d_tridiag(m_y, half, zero_flux);
    let mut col = vec![0.0; m_y];

    for _ in 0..steps {
        scratch.copy_from_slice(heights);
        // Stage 1: (I - half * L_x) u* = (I + half * L_y) u^n
        for y in 1..(h - 1) {
            let row = y * w;
            let dst = &mut scratch[(row + 1)..(row + w - 1)];
            for x in 1..(w - 1) {
                let i = row + x;
                dst[x - 1] =
                    heights[i] + half * (heights[i - w] + heights[i + w] - 2.0 * heights[i]);
            }
            if !zero_flux {
                dst[0] += half * heights[row];
                dst[m_x - 1] += half * heights[row + w - 1];
            }
            solve_tridiag_factored(dst, half, &c_x, &inv_x);
        }
        if zero_flux {
            apply_zero_flux_edges(w, h, scratch);
        }

        // Stage 2: (I - half * L_y) u^{n+1} = (I + half * L_x) u*
        for x in 1..(w - 1) {
            for y in 1..(h - 1) {
                let i = y * w + x;
                col[y - 1] =
                    scratch[i] + half * (scratch[i - 1] + scratch[i + 1] - 2.0 * scratch[i]);
            }
            if !zero_flux {
                col[0] += half * scratch[x];
                col[m_y - 1] += half * scratch[(h - 1) * w + x];
            }
            solve_tridiag_factored(&mut col, half, &c_y, &inv_y);
            for y in 1..(h - 1) {
                heights[y * w + x] = col[y - 1];
            }
        }
        if zero_flux {
            apply_zero_flux_edges(w, h, heights);
        }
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

#[cfg(test)]
mod tests {
    use alloc::vec;

    use super::*;

    /// Implicit Red–Black Gauss–Seidel diffusion stays unconditionally stable
    /// at stiff Fourier numbers (`Fo > 25`), lowers peaks while raising
    /// neighbours, and honours both fixed-base-level and zero-flux boundaries.
    #[test]
    fn implicit_diffusion_step_solves_stiff_fixed_and_zero_flux_grids() {
        let (w, h) = (7, 7);
        let center = 3 * w + 3;
        let fourier = 40.0;

        // Fixed base level: perimeter stays pinned at 0 while the central spike diffuses.
        let mut heights = vec![0.0; w * h];
        let mut rhs = vec![0.0; w * h];
        heights[center] = 10.0;
        let orig = heights.clone();

        implicit_diffusion_step(
            w,
            h,
            fourier,
            DiffusionBoundary::FixedBaseLevel,
            &mut heights,
            &mut rhs,
            40,
        );

        assert!(heights
            .iter()
            .all(|v| v.is_finite() && *v >= 0.0 && *v <= 10.0));
        assert!(heights[center] < 10.0 && heights[center] > 0.0);
        assert!(heights[center - 1] > 0.0 && heights[center + 1] > 0.0);
        for x in 0..w {
            assert_eq!(heights[x], 0.0);
            assert_eq!(heights[(h - 1) * w + x], 0.0);
        }
        for y in 0..h {
            assert_eq!(heights[y * w], 0.0);
            assert_eq!(heights[y * w + (w - 1)], 0.0);
        }
        let lap =
            heights[center - 1] + heights[center + 1] + heights[center - w] + heights[center + w]
                - 4.0 * heights[center];
        let residual = (heights[center] - fourier * lap) - orig[center];
        assert!(residual.abs() < 1e-3, "unexpected residual {residual}");

        // Zero-flux boundary: perimeter mirrors adjacent interior cells.
        let mut zf_heights = vec![0.0; w * h];
        let mut zf_rhs = vec![0.0; w * h];
        zf_heights[center] = 10.0;
        implicit_diffusion_step(
            w,
            h,
            30.0,
            DiffusionBoundary::ZeroFlux,
            &mut zf_heights,
            &mut zf_rhs,
            30,
        );
        assert!(zf_heights[center] < 10.0 && zf_heights[center] > 0.0);
        for x in 1..(w - 1) {
            assert_eq!(zf_heights[x], zf_heights[w + x]);
            assert_eq!(zf_heights[(h - 1) * w + x], zf_heights[(h - 2) * w + x]);
        }
        for y in 0..h {
            assert_eq!(zf_heights[y * w], zf_heights[y * w + 1]);
            assert_eq!(zf_heights[y * w + (w - 1)], zf_heights[y * w + (w - 2)]);
        }
    }

    /// Crank–Nicolson 2D ADI hillslope diffusion (`0.20 < Fo <= 25.0`) agrees
    /// closely with fine explicit substeps on both fixed-base-level and zero-flux
    /// grids without explicit CFL substepping.
    #[test]
    fn adi_hillslope_step_matches_explicit_reference_and_respects_boundaries() {
        let (w, h) = (17, 15);
        for boundary in [
            DiffusionBoundary::FixedBaseLevel,
            DiffusionBoundary::ZeroFlux,
        ] {
            let mut init = vec![0.0; w * h];
            for y in 1..(h - 1) {
                for x in 1..(w - 1) {
                    let dx = x as f64 - 8.0;
                    let dy = y as f64 - 7.0;
                    init[y * w + x] = 10.0 * float::exp(-(dx * dx + dy * dy) / 12.0);
                }
            }
            if boundary == DiffusionBoundary::ZeroFlux {
                apply_zero_flux_edges(w, h, &mut init);
            }

            let mut adi = init.clone();
            let mut scratch = vec![0.0; w * h];
            step_hillslope_diffusion(w, h, 1.0, 1.0, 4.0, boundary, &mut adi, &mut scratch);

            let mut explicit = init.clone();
            for _ in 0..40 {
                explicit_diffusion_substep(w, h, 0.1, boundary, &mut explicit, &mut scratch);
            }

            let max_err = adi
                .iter()
                .zip(&explicit)
                .map(|(a, b)| (a - b).abs())
                .fold(0.0_f64, f64::max);
            assert!(
                max_err < 0.05,
                "boundary {boundary:?}: ADI differed from fine explicit by {max_err:.4}"
            );
            if boundary == DiffusionBoundary::FixedBaseLevel {
                for x in 0..w {
                    assert_eq!(adi[x], 0.0);
                    assert_eq!(adi[(h - 1) * w + x], 0.0);
                }
            }
        }
    }
}
