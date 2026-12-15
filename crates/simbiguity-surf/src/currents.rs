//! Radiation stress (Longuet-Higgins & Stewart 1964), offshore wave set-down,
//! and static radiation-stress forcing gradients over 2D beach bathymetry.

use simbiguity_math::float::{cos, exp, sin};

use crate::dispersion::SEAWATER_DENSITY;

/// Minimum active water depth (`m`) for depth-averaged circulation momentum.
pub(crate) const MIN_CIRC_DEPTH: f64 = 0.14;

/// Radiation stress tensor components `(S_xx, S_xy, S_yy)` (`N/m`) for linear
/// progressive waves of energy density `E` (`J/m²`), group-to-phase speed ratio
/// `n = c_g / c`, and propagation angle `theta_rad` relative to cross-shore `+x`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RadiationStress {
    /// Cross-shore normal radiation stress `S_xx` (`N/m`).
    pub sxx: f64,
    /// Cross-shore/alongshore shear radiation stress `S_xy` (`N/m`).
    pub sxy: f64,
    /// Alongshore normal radiation stress `S_yy` (`N/m`).
    pub syy: f64,
}

/// Computes Longuet-Higgins & Stewart (1964) radiation stress tensor components:
///
/// ```text
/// S_xx = E · (n · (cos²θ + 1) - ½)
/// S_yy = E · (n · (sin²θ + 1) - ½)
/// S_xy = E · n · sinθ · cosθ
/// ```
#[inline]
pub fn radiation_stress(energy_j_m2: f64, group_ratio_n: f64, theta_rad: f64) -> RadiationStress {
    if !energy_j_m2.is_finite() || energy_j_m2 <= 0.0 {
        return RadiationStress {
            sxx: 0.0,
            sxy: 0.0,
            syy: 0.0,
        };
    }
    let c = cos(theta_rad);
    let s = sin(theta_rad);
    let n = group_ratio_n.clamp(0.5, 1.0);
    RadiationStress {
        sxx: energy_j_m2 * (n * (c * c + 1.0) - 0.5),
        sxy: energy_j_m2 * n * s * c,
        syy: energy_j_m2 * (n * (s * s + 1.0) - 0.5),
    }
}

/// Longuet-Higgins & Stewart (1964) offshore wave set-down `η̄` (`m`, negative)
/// prior to breaking:
///
/// ```text
/// η̄ = -k · H² / (8 · sinh(2 k h))
/// ```
#[inline]
pub fn wave_setdown(wavenumber_k: f64, wave_height: f64, depth_m: f64) -> f64 {
    if !wavenumber_k.is_finite()
        || !wave_height.is_finite()
        || !depth_m.is_finite()
        || wavenumber_k <= 0.0
        || wave_height <= 0.0
        || depth_m <= 0.0
    {
        return 0.0;
    }
    let two_kh = 2.0 * wavenumber_k * depth_m;
    if two_kh >= 30.0 {
        return 0.0;
    }
    let sh = 0.5 * (exp(two_kh) - exp(-two_kh));
    if sh <= 1e-12 {
        return 0.0;
    }
    -(wavenumber_k * wave_height * wave_height) / (8.0 * sh)
}

/// Computes static radiation-stress forcing accelerations `(fx, fz)` (`m/s²`)
/// from smoothed `(sxx, sxy, syy)` fields over a `width × height` grid with
/// periodic alongshore (`z`) boundaries.
#[allow(clippy::too_many_arguments)]
pub(crate) fn compute_radiation_forcing(
    width: usize,
    height: usize,
    cell_size: f64,
    bed: &[f64],
    sxx: &[f64],
    sxy: &[f64],
    syy: &[f64],
    force_x: &mut [f64],
    force_z: &mut [f64],
) {
    let inv_2dx = 0.5 / cell_size;
    let inv_dx = 1.0 / cell_size;
    for iz in 0..height {
        let iz_m = if iz == 0 { height - 1 } else { iz - 1 };
        let iz_p = if iz + 1 == height { 0 } else { iz + 1 };
        let row = iz * width;
        let row_m = iz_m * width;
        let row_p = iz_p * width;

        for ix in 0..width {
            let idx = row + ix;
            let depth = -bed[idx];
            if depth <= MIN_CIRC_DEPTH {
                force_x[idx] = 0.0;
                force_z[idx] = 0.0;
                continue;
            }
            let d_eff = depth.max(0.35);

            // Cross-shore derivative dSxx/dx and dSxy/dx (one-sided at wet boundaries).
            let dsxx_dx = if ix == 0 {
                (sxx[row + 1] - sxx[idx]) * inv_dx
            } else if ix + 1 == width || -bed[idx + 1] <= MIN_CIRC_DEPTH {
                (sxx[idx] - sxx[idx - 1]) * inv_dx
            } else {
                (sxx[idx + 1] - sxx[idx - 1]) * inv_2dx
            };

            let dsxy_dx = if ix == 0 {
                (sxy[row + 1] - sxy[idx]) * inv_dx
            } else if ix + 1 == width || -bed[idx + 1] <= MIN_CIRC_DEPTH {
                (sxy[idx] - sxy[idx - 1]) * inv_dx
            } else {
                (sxy[idx + 1] - sxy[idx - 1]) * inv_2dx
            };

            // Alongshore derivatives dSxy/dz and dSyy/dz (periodic in z).
            let dsxy_dz = (sxy[row_p + ix] - sxy[row_m + ix]) * inv_2dx;
            let dsyy_dz = (syy[row_p + ix] - syy[row_m + ix]) * inv_2dx;

            let scale = -1.0 / (SEAWATER_DENSITY * d_eff);
            force_x[idx] = ((dsxx_dx + dsxy_dz) * scale).clamp(-6.0, 6.0);
            force_z[idx] = ((dsxy_dx + dsyy_dz) * scale).clamp(-6.0, 6.0);
        }
    }
}

/// Applies one light 3×3 smoothing pass over wet cells to suppress grid-scale
/// aliasing at sharp sandbar steps without washing out rip-channel gradients.
pub(crate) fn smooth_wet_field(
    width: usize,
    height: usize,
    bed: &[f64],
    field: &mut [f64],
    scratch: &mut [f64],
) {
    scratch.copy_from_slice(field);
    for iz in 0..height {
        let iz_m = if iz == 0 { height - 1 } else { iz - 1 };
        let iz_p = if iz + 1 == height { 0 } else { iz + 1 };
        let row = iz * width;
        let row_m = iz_m * width;
        let row_p = iz_p * width;
        for ix in 0..width {
            let idx = row + ix;
            if -bed[idx] <= MIN_CIRC_DEPTH {
                field[idx] = 0.0;
                continue;
            }
            let xl = ix.saturating_sub(1);
            let xr = (ix + 1).min(width - 1);
            let mut sum = 4.0 * scratch[idx];
            let mut w = 4.0;
            for &nidx in &[row + xl, row + xr, row_m + ix, row_p + ix] {
                if -bed[nidx] > MIN_CIRC_DEPTH {
                    sum += scratch[nidx];
                    w += 1.0;
                }
            }
            field[idx] = sum / w;
        }
    }
}
