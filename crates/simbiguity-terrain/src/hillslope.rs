//! Hillslope processes: linear soil-creep diffusion (`∂h/∂t = D·∇²h`) and
//! mass-conserving talus slumping toward each rock layer's angle of repose.

use alloc::vec;
use alloc::vec::Vec;
use simbiguity_math::float;

use crate::layers::Layers;
pub use crate::talus::max_slope_angle;
pub(crate) use crate::talus::relax_talus_sweeps;

/// Runs up to `iterations` passes of mass-conserving 8-neighbour talus slumping
/// (thermal erosion): whenever a slope between cell `i` and neighbour `j`
/// exceeds `tan(talus_angle)` for the exposed rock stratum, material slides
/// downhill until slopes relax to the angle of repose.
///
/// Exits early as soon as a sweep moves no mass, and returns the maximum
/// remaining slope angle (radians) among interior cells.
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
    let _ = relax_talus_sweeps(
        width,
        height,
        cell_size,
        layers,
        rate,
        iterations,
        pin_boundary,
        heights,
        delta,
    );
    max_slope_angle(width, height, cell_size, heights)
}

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
#[cfg_attr(target_arch = "wasm32", inline(never))]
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

/// ADI Stage 1: solves `(I - half * L_x) u* = (I + half * L_y) u^n` into
/// `scratch`, copying only perimeter boundary cells first.
#[allow(clippy::too_many_arguments)]
fn adi_stage1_x_sweep(
    w: usize,
    h: usize,
    half: f64,
    zero_flux: bool,
    c_x: &[f64],
    inv_x: &[f64],
    heights: &[f64],
    scratch: &mut [f64],
) {
    let m_x = w - 2;
    let last_row = (h - 1) * w;
    scratch[..w].copy_from_slice(&heights[..w]);
    scratch[last_row..(last_row + w)].copy_from_slice(&heights[last_row..(last_row + w)]);
    for y in 1..(h - 1) {
        let row = y * w;
        scratch[row] = heights[row];
        scratch[row + w - 1] = heights[row + w - 1];
    }

    for y in 1..(h - 1) {
        let row = y * w;
        let above = &heights[(row - w + 1)..(row - 1)];
        let curr = &heights[(row + 1)..(row + w - 1)];
        let below = &heights[(row + w + 1)..(row + 2 * w - 1)];
        let dst = &mut scratch[(row + 1)..(row + w - 1)];
        for idx in 0..m_x {
            let c = curr[idx];
            dst[idx] = c + half * (above[idx] + below[idx] - 2.0 * c);
        }
        if !zero_flux {
            dst[0] += half * heights[row];
            dst[m_x - 1] += half * heights[row + w - 1];
        }
        solve_tridiag_factored(dst, half, c_x, inv_x);
    }
    if zero_flux {
        apply_zero_flux_edges(w, h, scratch);
    }
}

/// ADI Stage 2: solves `(I - half * L_y) u^{n+1} = (I + half * L_x) u*`
/// row-by-row across all `w - 2` independent columns simultaneously so
/// power-of-two grid widths avoid 4 KB L1D cache set aliasing.
#[allow(clippy::too_many_arguments)]
fn adi_stage2_y_sweep(
    w: usize,
    h: usize,
    half: f64,
    zero_flux: bool,
    c_y: &[f64],
    inv_y: &[f64],
    scratch: &[f64],
    heights: &mut [f64],
) {
    let m_x = w - 2;
    let last_row = (h - 1) * w;
    {
        let inv0 = inv_y[0];
        let top = &scratch[..w];
        let srow = &scratch[w..(2 * w)];
        let bot = &scratch[last_row..(last_row + w)];
        let hrow = &mut heights[(w + 1)..(2 * w - 1)];
        let is_single_row = h == 3;
        for x in 1..(w - 1) {
            let s = srow[x];
            let mut rhs = s + half * (srow[x - 1] + srow[x + 1] - 2.0 * s);
            if !zero_flux {
                rhs += half * top[x];
                if is_single_row {
                    rhs += half * bot[x];
                }
            }
            hrow[x - 1] = rhs * inv0;
        }
    }
    for y in 2..(h - 1) {
        let inv = inv_y[y - 1];
        let row = y * w;
        let srow = &scratch[row..(row + w)];
        let is_last = y + 1 == h - 1;
        let bot = &scratch[last_row..(last_row + w)];
        let (prev_part, curr_part) = heights.split_at_mut(row);
        let prev_row = &prev_part[(row - w + 1)..(row - 1)];
        let dst_row = &mut curr_part[1..(w - 1)];
        if !zero_flux && is_last {
            for x in 1..(w - 1) {
                let s = srow[x];
                let rhs = s + half * (srow[x - 1] + srow[x + 1] - 2.0 * s) + half * bot[x];
                dst_row[x - 1] = (rhs + half * prev_row[x - 1]) * inv;
            }
        } else {
            for x in 1..(w - 1) {
                let s = srow[x];
                let rhs = s + half * (srow[x - 1] + srow[x + 1] - 2.0 * s);
                dst_row[x - 1] = (rhs + half * prev_row[x - 1]) * inv;
            }
        }
    }
    for y in (1..(h - 2)).rev() {
        let c = c_y[y - 1];
        let row = y * w;
        let (curr_part, next_part) = heights.split_at_mut(row + w);
        let dst_row = &mut curr_part[(row + 1)..(row + w - 1)];
        let next_row = &next_part[1..(w - 1)];
        for idx in 0..m_x {
            dst_row[idx] -= c * next_row[idx];
        }
    }
    if zero_flux {
        apply_zero_flux_edges(w, h, heights);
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
    let (c_x, inv_x) = factor_1d_tridiag(w - 2, half, zero_flux);
    let (c_y, inv_y) = factor_1d_tridiag(h - 2, half, zero_flux);

    for _ in 0..steps {
        adi_stage1_x_sweep(w, h, half, zero_flux, &c_x, &inv_x, heights, scratch);
        adi_stage2_y_sweep(w, h, half, zero_flux, &c_y, &inv_y, scratch, heights);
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
    /// grids, including single-interior-row (`h == 3`) domains.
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

        // Single-interior-row (h == 3) grid exercises the `is_single_row` branch in Stage 2.
        let mut thin = vec![0.0; 5 * 3];
        thin[7] = 10.0;
        let mut thin_scratch = vec![0.0; 5 * 3];
        step_hillslope_diffusion(
            5,
            3,
            1.0,
            1.0,
            0.5,
            DiffusionBoundary::FixedBaseLevel,
            &mut thin,
            &mut thin_scratch,
        );
        assert!(thin[7] < 10.0 && thin[7] > 0.0);
        assert!(thin[6] > 0.0 && thin[8] > 0.0);
    }
}
