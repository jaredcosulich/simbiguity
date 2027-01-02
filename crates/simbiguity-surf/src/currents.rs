//! Radiation stress (Longuet-Higgins & Stewart 1964), offshore wave set-down,
//! and static radiation-stress forcing gradients over 2D beach bathymetry.

use simbiguity_math::float::{cos, exp, sin};
use simbiguity_math::simd::F64x2;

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
#[cfg_attr(not(target_arch = "wasm32"), inline)]
#[cfg_attr(target_arch = "wasm32", inline(never))]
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
#[cfg_attr(not(target_arch = "wasm32"), inline)]
#[cfg_attr(target_arch = "wasm32", inline(never))]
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

/// Evaluates radiation-stress forcing acceleration `(fx, fz)` for a single
/// boundary or non-SIMD cell `ix` in row `iz`.
#[cfg_attr(not(target_arch = "wasm32"), inline(always))]
#[cfg_attr(target_arch = "wasm32", inline(never))]
#[allow(clippy::too_many_arguments)]
fn eval_radiation_forcing_cell(
    ix: usize,
    width: usize,
    inv_dx: f64,
    inv_2dx: f64,
    bed_r: &[f64],
    set_r: &[f64],
    sxx_r: &[f64],
    sxy_r: &[f64],
    sxy_m: &[f64],
    sxy_p: &[f64],
    syy_m: &[f64],
    syy_p: &[f64],
) -> (f64, f64) {
    let still_h = -bed_r[ix];
    if still_h <= MIN_CIRC_DEPTH {
        return (0.0, 0.0);
    }
    let d_eff = (still_h + set_r[ix]).max(0.35);
    let dsxx_dx = if ix == 0 {
        (sxx_r[1] - sxx_r[0]) * inv_dx
    } else if ix + 1 == width || -bed_r[ix + 1] <= MIN_CIRC_DEPTH {
        (sxx_r[ix] - sxx_r[ix - 1]) * inv_dx
    } else {
        (sxx_r[ix + 1] - sxx_r[ix - 1]) * inv_2dx
    };
    let dsxy_dx = if ix == 0 {
        (sxy_r[1] - sxy_r[0]) * inv_dx
    } else if ix + 1 == width || -bed_r[ix + 1] <= MIN_CIRC_DEPTH {
        (sxy_r[ix] - sxy_r[ix - 1]) * inv_dx
    } else {
        (sxy_r[ix + 1] - sxy_r[ix - 1]) * inv_2dx
    };
    let dsxy_dz = (sxy_p[ix] - sxy_m[ix]) * inv_2dx;
    let dsyy_dz = (syy_p[ix] - syy_m[ix]) * inv_2dx;
    let scale = -1.0 / (SEAWATER_DENSITY * d_eff);
    (
        ((dsxx_dx + dsxy_dz) * scale).clamp(-6.0, 6.0),
        ((dsxy_dx + dsyy_dz) * scale).clamp(-6.0, 6.0),
    )
}

/// Evaluates the wet-neighbor 5-point smoothing average for a single boundary
/// or non-SIMD cell `ix`.
#[cfg_attr(not(target_arch = "wasm32"), inline(always))]
#[cfg_attr(target_arch = "wasm32", inline(never))]
#[allow(clippy::too_many_arguments)]
fn eval_smooth_wet_cell(
    ix: usize,
    width: usize,
    bed_r: &[f64],
    bed_m: &[f64],
    bed_p: &[f64],
    sc_r: &[f64],
    sc_m: &[f64],
    sc_p: &[f64],
) -> f64 {
    if -bed_r[ix] <= MIN_CIRC_DEPTH {
        return 0.0;
    }
    let xl = ix.saturating_sub(1);
    let xr = (ix + 1).min(width - 1);
    let mut sum = 4.0 * sc_r[ix];
    let mut w = 4.0;
    if -bed_r[xl] > MIN_CIRC_DEPTH {
        sum += sc_r[xl];
        w += 1.0;
    }
    if -bed_r[xr] > MIN_CIRC_DEPTH {
        sum += sc_r[xr];
        w += 1.0;
    }
    if -bed_m[ix] > MIN_CIRC_DEPTH {
        sum += sc_m[ix];
        w += 1.0;
    }
    if -bed_p[ix] > MIN_CIRC_DEPTH {
        sum += sc_p[ix];
        w += 1.0;
    }
    sum / w
}

/// Computes radiation-stress forcing accelerations `(fx, fz)` (`m/s²`)
/// from smoothed `(sxx, sxy, syy)` fields over a `width × height` grid with
/// periodic alongshore (`z`) boundaries, dividing by total water depth
/// `h + η̄` (`-bed + setup`).
#[inline(never)]
#[allow(clippy::too_many_arguments)]
pub(crate) fn compute_radiation_forcing<const USE_SIMD: bool>(
    width: usize,
    height: usize,
    cell_size: f64,
    bed: &[f64],
    setup: &[f64],
    sxx: &[f64],
    sxy: &[f64],
    syy: &[f64],
    force_x: &mut [f64],
    force_z: &mut [f64],
) {
    let inv_2dx = 0.5 / cell_size;
    let inv_dx = 1.0 / cell_size;
    let inv_2dx_v = F64x2::splat(inv_2dx);
    let min_eff = F64x2::splat(0.35);
    let neg_one = F64x2::splat(-1.0);
    let rho_v = F64x2::splat(SEAWATER_DENSITY);
    let lo_f = F64x2::splat(-6.0);
    let hi_f = F64x2::splat(6.0);
    let inner = width.saturating_sub(2);
    let simd_len = if USE_SIMD && simbiguity_math::stencil::HAS_HW_SIMD {
        inner & !1
    } else {
        0
    };

    for iz in 0..height {
        let iz_m = if iz == 0 { height - 1 } else { iz - 1 };
        let iz_p = if iz + 1 == height { 0 } else { iz + 1 };
        let row = iz * width;
        let row_m = iz_m * width;
        let row_p = iz_p * width;

        let bed_r = &bed[row..row + width];
        let set_r = &setup[row..row + width];
        let sxx_r = &sxx[row..row + width];
        let sxy_r = &sxy[row..row + width];
        let sxy_m = &sxy[row_m..row_m + width];
        let sxy_p = &sxy[row_p..row_p + width];
        let syy_m = &syy[row_m..row_m + width];
        let syy_p = &syy[row_p..row_p + width];
        let fx_r = &mut force_x[row..row + width];
        let fz_r = &mut force_z[row..row + width];

        if width == 0 {
            continue;
        }
        if simd_len == 0 {
            for ix in 0..width {
                let (fx, fz) = eval_radiation_forcing_cell(
                    ix, width, inv_dx, inv_2dx, bed_r, set_r, sxx_r, sxy_r, sxy_m, sxy_p, syy_m,
                    syy_p,
                );
                fx_r[ix] = fx;
                fz_r[ix] = fz;
            }
            continue;
        }
        let (fx0, fz0) = eval_radiation_forcing_cell(
            0, width, inv_dx, inv_2dx, bed_r, set_r, sxx_r, sxy_r, sxy_m, sxy_p, syy_m, syy_p,
        );
        fx_r[0] = fx0;
        fz_r[0] = fz0;

        let mut off = 0;
        while off < simd_len {
            let ix = 1 + off;
            let h0 = -bed_r[ix];
            let h1 = -bed_r[ix + 1];
            if h0 <= MIN_CIRC_DEPTH && h1 <= MIN_CIRC_DEPTH {
                fx_r[ix] = 0.0;
                fx_r[ix + 1] = 0.0;
                fz_r[ix] = 0.0;
                fz_r[ix + 1] = 0.0;
            } else if h0 > MIN_CIRC_DEPTH && h1 > MIN_CIRC_DEPTH && -bed_r[ix + 2] > MIN_CIRC_DEPTH
            {
                let d_eff = F64x2::new(h0 + set_r[ix], h1 + set_r[ix + 1]).max(min_eff);
                let dsxx_dx = (F64x2::from_array([sxx_r[ix + 1], sxx_r[ix + 2]])
                    - F64x2::from_array([sxx_r[ix - 1], sxx_r[ix]]))
                    * inv_2dx_v;
                let dsxy_dx = (F64x2::from_array([sxy_r[ix + 1], sxy_r[ix + 2]])
                    - F64x2::from_array([sxy_r[ix - 1], sxy_r[ix]]))
                    * inv_2dx_v;
                let dsxy_dz = (F64x2::from_array([sxy_p[ix], sxy_p[ix + 1]])
                    - F64x2::from_array([sxy_m[ix], sxy_m[ix + 1]]))
                    * inv_2dx_v;
                let dsyy_dz = (F64x2::from_array([syy_p[ix], syy_p[ix + 1]])
                    - F64x2::from_array([syy_m[ix], syy_m[ix + 1]]))
                    * inv_2dx_v;
                let scale = neg_one / (rho_v * d_eff);
                let [fxa, fxb] = ((dsxx_dx + dsxy_dz) * scale).clamp(lo_f, hi_f).to_array();
                let [fza, fzb] = ((dsxy_dx + dsyy_dz) * scale).clamp(lo_f, hi_f).to_array();
                fx_r[ix] = fxa;
                fx_r[ix + 1] = fxb;
                fz_r[ix] = fza;
                fz_r[ix + 1] = fzb;
            } else {
                let (fxa, fza) = eval_radiation_forcing_cell(
                    ix, width, inv_dx, inv_2dx, bed_r, set_r, sxx_r, sxy_r, sxy_m, sxy_p, syy_m,
                    syy_p,
                );
                let (fxb, fzb) = eval_radiation_forcing_cell(
                    ix + 1,
                    width,
                    inv_dx,
                    inv_2dx,
                    bed_r,
                    set_r,
                    sxx_r,
                    sxy_r,
                    sxy_m,
                    sxy_p,
                    syy_m,
                    syy_p,
                );
                fx_r[ix] = fxa;
                fz_r[ix] = fza;
                fx_r[ix + 1] = fxb;
                fz_r[ix + 1] = fzb;
            }
            off += 2;
        }

        for ix in (1 + simd_len)..width {
            let (fx, fz) = eval_radiation_forcing_cell(
                ix, width, inv_dx, inv_2dx, bed_r, set_r, sxx_r, sxy_r, sxy_m, sxy_p, syy_m, syy_p,
            );
            fx_r[ix] = fx;
            fz_r[ix] = fz;
        }
    }
}

/// Applies one light 3×3 smoothing pass over wet cells to suppress grid-scale
/// aliasing at sharp sandbar steps without washing out rip-channel gradients.
#[inline(never)]
pub(crate) fn smooth_wet_field<const USE_SIMD: bool>(
    width: usize,
    height: usize,
    bed: &[f64],
    field: &mut [f64],
    scratch: &mut [f64],
) {
    scratch.copy_from_slice(field);
    let four = F64x2::splat(4.0);
    let eight = F64x2::splat(8.0);
    let inner = width.saturating_sub(2);
    let simd_len = if USE_SIMD && simbiguity_math::stencil::HAS_HW_SIMD {
        inner & !1
    } else {
        0
    };

    for iz in 0..height {
        let iz_m = if iz == 0 { height - 1 } else { iz - 1 };
        let iz_p = if iz + 1 == height { 0 } else { iz + 1 };
        let row = iz * width;
        let row_m = iz_m * width;
        let row_p = iz_p * width;

        let bed_r = &bed[row..row + width];
        let bed_m = &bed[row_m..row_m + width];
        let bed_p = &bed[row_p..row_p + width];
        let sc_r = &scratch[row..row + width];
        let sc_m = &scratch[row_m..row_m + width];
        let sc_p = &scratch[row_p..row_p + width];
        let dst_r = &mut field[row..row + width];

        if width == 0 {
            continue;
        }
        if simd_len == 0 {
            for (ix, slot) in dst_r.iter_mut().enumerate().take(width) {
                *slot = eval_smooth_wet_cell(ix, width, bed_r, bed_m, bed_p, sc_r, sc_m, sc_p);
            }
            continue;
        }
        dst_r[0] = eval_smooth_wet_cell(0, width, bed_r, bed_m, bed_p, sc_r, sc_m, sc_p);

        let mut off = 0;
        while off < simd_len {
            let ix = 1 + off;
            let w0 = -bed_r[ix] > MIN_CIRC_DEPTH;
            let w1 = -bed_r[ix + 1] > MIN_CIRC_DEPTH;
            if !w0 && !w1 {
                dst_r[ix] = 0.0;
                dst_r[ix + 1] = 0.0;
            } else if w0
                && w1
                && -bed_r[ix - 1] > MIN_CIRC_DEPTH
                && -bed_r[ix + 2] > MIN_CIRC_DEPTH
                && -bed_m[ix] > MIN_CIRC_DEPTH
                && -bed_m[ix + 1] > MIN_CIRC_DEPTH
                && -bed_p[ix] > MIN_CIRC_DEPTH
                && -bed_p[ix + 1] > MIN_CIRC_DEPTH
            {
                let c = F64x2::from_array([sc_r[ix], sc_r[ix + 1]]);
                let l = F64x2::from_array([sc_r[ix - 1], sc_r[ix]]);
                let r = F64x2::from_array([sc_r[ix + 1], sc_r[ix + 2]]);
                let m = F64x2::from_array([sc_m[ix], sc_m[ix + 1]]);
                let p = F64x2::from_array([sc_p[ix], sc_p[ix + 1]]);
                let sum = (((four * c + l) + r) + m) + p;
                let [o0, o1] = (sum / eight).to_array();
                dst_r[ix] = o0;
                dst_r[ix + 1] = o1;
            } else {
                dst_r[ix] = eval_smooth_wet_cell(ix, width, bed_r, bed_m, bed_p, sc_r, sc_m, sc_p);
                dst_r[ix + 1] =
                    eval_smooth_wet_cell(ix + 1, width, bed_r, bed_m, bed_p, sc_r, sc_m, sc_p);
            }
            off += 2;
        }

        for (ix, slot) in dst_r.iter_mut().enumerate().take(width).skip(1 + simd_len) {
            *slot = eval_smooth_wet_cell(ix, width, bed_r, bed_m, bed_p, sc_r, sc_m, sc_p);
        }
    }
}
