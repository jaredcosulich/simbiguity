//! Rankine active/passive earth-pressure field, bed slope geometry, and CFL
//! maximum wave speed computation in SIMD ([`F64x2`]) and scalar forms.

use alloc::vec;

use simbiguity_math::float::{clamp_f64, cos, sqrt};
use simbiguity_math::stencil::{gradient_2d, Halo};
use simbiguity_math::F64x2;

use crate::savage_hutter::{BedGeometry, Boundary};
use crate::voellmy::{DRY_DEPTH_EPS, GRAVITY};

#[inline]
fn rankine_bounds(phi_rad: f64, delta_rad: f64) -> Option<(f64, f64)> {
    if phi_rad <= 1.0e-6 {
        return None;
    }
    let phi = clamp_f64(phi_rad, 0.0, 1.05);
    let delta = clamp_f64(delta_rad, 0.0, (phi - 0.005).max(0.0));
    let c_phi = cos(phi);
    let c_delta = cos(delta).max(1.0e-6);
    let ratio = c_phi / c_delta;
    let disc = sqrt((1.0 - ratio * ratio).max(0.0));
    let inv_c2 = 2.0 / (c_phi * c_phi);
    let k_act = clamp_f64(inv_c2 * (1.0 - disc) - 1.0, 0.2, 1.0);
    let k_pass = clamp_f64(inv_c2 * (1.0 + disc) - 1.0, 1.0, 4.0);
    Some((k_act, k_pass))
}

/// Computes Rankine active/passive earth-pressure coefficient `K` from internal
/// friction angle `phi_rad`, basal friction angle `delta_rad`, and horizontal
/// velocity divergence `div_u` (`s⁻¹`).
#[inline]
pub fn rankine_earth_pressure(phi_rad: f64, delta_rad: f64, div_u: f64) -> f64 {
    let Some((k_act, k_pass)) = rankine_bounds(phi_rad, delta_rad) else {
        return 1.0;
    };
    let eps = 0.05;
    let w_act = 0.5 * (1.0 + div_u / sqrt(div_u * div_u + eps * eps));
    k_pass + (k_act - k_pass) * w_act
}

/// Precomputes local terrain slope cosine and bed-parallel gravity accelerations
/// using [`gradient_2d`] and [`F64x2`].
pub fn compute_bed_geometry(bed: &[f64], width: usize, height: usize, dx: f64) -> BedGeometry {
    let n = width * height;
    let mut cos_theta = vec![1.0; n];
    let mut gx = vec![0.0; n];
    let mut gz = vec![0.0; n];
    let inv_dx = 1.0 / dx;

    gradient_2d(bed, &mut gx, &mut gz, width, height, inv_dx, Halo::CLAMP);

    if simbiguity_math::stencil::HAS_HW_SIMD {
        let one = F64x2::splat(1.0);
        let neg_g = F64x2::splat(-GRAVITY);
        let mut i = 0;
        while i + 2 <= n {
            let bx = F64x2::from_array([gx[i], gx[i + 1]]);
            let bz = F64x2::from_array([gz[i], gz[i + 1]]);
            let c = one / (one + bx * bx + bz * bz).sqrt();
            let [c0, c1] = c.to_array();
            let [gx0, gx1] = (neg_g * bx * c).to_array();
            let [gz0, gz1] = (neg_g * bz * c).to_array();
            cos_theta[i] = c0;
            cos_theta[i + 1] = c1;
            gx[i] = gx0;
            gx[i + 1] = gx1;
            gz[i] = gz0;
            gz[i + 1] = gz1;
            i += 2;
        }
        if i < n {
            let bx = gx[i];
            let bz = gz[i];
            let c = 1.0 / sqrt(1.0 + bx * bx + bz * bz);
            cos_theta[i] = c;
            gx[i] = -GRAVITY * bx * c;
            gz[i] = -GRAVITY * bz * c;
        }
    } else {
        for i in 0..n {
            let bx = gx[i];
            let bz = gz[i];
            let c = 1.0 / sqrt(1.0 + bx * bx + bz * bz);
            cos_theta[i] = c;
            gx[i] = -GRAVITY * bx * c;
            gz[i] = -GRAVITY * bz * c;
        }
    }

    BedGeometry { cos_theta, gx, gz }
}

/// Computes the maximum wave + flow speed across the grid for CFL sub-stepping
/// using [`F64x2`].
pub(crate) fn max_wave_speed(
    h: &[f64],
    qx: &[f64],
    qz: &[f64],
    cos_theta: &[f64],
    k_max: f64,
) -> f64 {
    let n = h.len();
    let zero = F64x2::splat(0.0);
    let one = F64x2::splat(1.0);
    let eps = F64x2::splat(DRY_DEPTH_EPS);
    let kg = F64x2::splat(k_max * GRAVITY);
    let mut vmax_v = zero;

    let mut i = 0;
    while i + 2 <= n {
        let hi = F64x2::from_array([h[i], h[i + 1]]);
        let wet = hi.gt(eps);
        if wet.any() {
            let safe_h = F64x2::select(wet, hi, one);
            let inv_h = one / safe_h;
            let vx = (F64x2::from_array([qx[i], qx[i + 1]]) * inv_h).abs();
            let vz = (F64x2::from_array([qz[i], qz[i + 1]]) * inv_h).abs();
            let ct = F64x2::from_array([cos_theta[i], cos_theta[i + 1]]);
            let c = (kg * hi * ct).max(zero).sqrt();
            let s = F64x2::select(wet, vx.max(vz) + c, zero);
            vmax_v = vmax_v.max(s);
        }
        i += 2;
    }
    let [v0, v1] = vmax_v.to_array();
    let mut vmax = if v0 > v1 { v0 } else { v1 };
    if i < n {
        let hi = h[i];
        if hi > DRY_DEPTH_EPS {
            let inv_h = 1.0 / hi;
            let vx = (qx[i] * inv_h).abs();
            let vz = (qz[i] * inv_h).abs();
            let c = sqrt((k_max * GRAVITY * hi * cos_theta[i]).max(0.0));
            let s = vx.max(vz) + c;
            if s > vmax {
                vmax = s;
            }
        }
    }
    vmax
}

/// Scalar reference twin of [`max_wave_speed`].
pub(crate) fn max_wave_speed_scalar(
    h: &[f64],
    qx: &[f64],
    qz: &[f64],
    cos_theta: &[f64],
    k_max: f64,
) -> f64 {
    let mut vmax = 0.0_f64;
    for i in 0..h.len() {
        let hi = h[i];
        if hi > DRY_DEPTH_EPS {
            let inv_h = 1.0 / hi;
            let vx = (qx[i] * inv_h).abs();
            let vz = (qz[i] * inv_h).abs();
            let c = sqrt((k_max * GRAVITY * hi * cos_theta[i]).max(0.0));
            let s = vx.max(vz) + c;
            if s > vmax {
                vmax = s;
            }
        }
    }
    vmax
}

#[allow(clippy::too_many_arguments)]
#[inline]
fn earth_pressure_cell(
    ix: usize,
    iz: usize,
    width: usize,
    height: usize,
    half_inv_dx: f64,
    boundary: Boundary,
    k_act: f64,
    k_pass: f64,
    h: &[f64],
    qx: &[f64],
    qz: &[f64],
) -> f64 {
    let idx = iz * width + ix;
    if h[idx] <= DRY_DEPTH_EPS {
        return 1.0;
    }
    let u_at = |x: usize, z: usize| -> (f64, f64) {
        let k = z * width + x;
        let hk = h[k];
        if hk > DRY_DEPTH_EPS {
            (qx[k] / hk, qz[k] / hk)
        } else {
            (0.0, 0.0)
        }
    };
    let xl = if ix > 0 {
        ix - 1
    } else if boundary == Boundary::PeriodicX {
        width - 1
    } else {
        0
    };
    let xr = if ix + 1 < width {
        ix + 1
    } else if boundary == Boundary::PeriodicX {
        0
    } else {
        width - 1
    };
    let zl = iz.saturating_sub(1);
    let zr = (iz + 1).min(height - 1);
    let du_dx = (u_at(xr, iz).0 - u_at(xl, iz).0) * half_inv_dx;
    let dw_dz = (u_at(ix, zr).1 - u_at(ix, zl).1) * half_inv_dx;
    let div_u = du_dx + dw_dz;
    let w_act = 0.5 * (1.0 + div_u / sqrt(div_u * div_u + 0.05 * 0.05));
    k_pass + (k_act - k_pass) * w_act
}

/// Evaluates Rankine active/passive earth-pressure coefficient `K_earth` at
/// each cell using precomputed `(k_act, k_pass)`, row slices, and [`F64x2`].
#[allow(clippy::too_many_arguments)]
pub(crate) fn compute_earth_pressure_field(
    width: usize,
    height: usize,
    inv_dx: f64,
    boundary: Boundary,
    phi: f64,
    delta: f64,
    h: &[f64],
    qx: &[f64],
    qz: &[f64],
    k_earth: &mut [f64],
) {
    let Some((k_act, k_pass)) = rankine_bounds(phi, delta) else {
        k_earth.fill(1.0);
        return;
    };
    let half_inv_dx = 0.5 * inv_dx;
    let half_inv_dx_v = F64x2::splat(half_inv_dx);
    let eps = F64x2::splat(DRY_DEPTH_EPS);
    let zero = F64x2::splat(0.0);
    let one = F64x2::splat(1.0);
    let half = F64x2::splat(0.5);
    let eps2 = F64x2::splat(0.05 * 0.05);
    let k_pass_v = F64x2::splat(k_pass);
    let k_diff_v = F64x2::splat(k_act - k_pass);

    let vel_x2 = |hv: F64x2, qv: F64x2| {
        let w = hv.gt(eps);
        let safe = F64x2::select(w, hv, one);
        F64x2::select(w, qv / safe, zero)
    };

    let inner = width - 2;
    let simd_len = inner & !1;

    for iz in 0..height {
        let row = iz * width;
        let zl_row = iz.saturating_sub(1) * width;
        let zr_row = (iz + 1).min(height - 1) * width;

        let hc = &h[row..row + width];
        let hl_z = &h[zl_row..zl_row + width];
        let hr_z = &h[zr_row..zr_row + width];
        let qxc = &qx[row..row + width];
        let qzl_z = &qz[zl_row..zl_row + width];
        let qzr_z = &qz[zr_row..zr_row + width];
        let ke = &mut k_earth[row..row + width];

        ke[0] = earth_pressure_cell(
            0,
            iz,
            width,
            height,
            half_inv_dx,
            boundary,
            k_act,
            k_pass,
            h,
            qx,
            qz,
        );

        let mut off = 0;
        while off + 2 <= simd_len {
            let ix = 1 + off;
            let h_mid = F64x2::from_array([hc[ix], hc[ix + 1]]);
            let wet = h_mid.gt(eps);
            if !wet.any() {
                ke[ix] = 1.0;
                ke[ix + 1] = 1.0;
                off += 2;
                continue;
            }
            let u_r = vel_x2(
                F64x2::from_array([hc[ix + 1], hc[ix + 2]]),
                F64x2::from_array([qxc[ix + 1], qxc[ix + 2]]),
            );
            let u_l = vel_x2(
                F64x2::from_array([hc[ix - 1], hc[ix]]),
                F64x2::from_array([qxc[ix - 1], qxc[ix]]),
            );
            let w_r = vel_x2(
                F64x2::from_array([hr_z[ix], hr_z[ix + 1]]),
                F64x2::from_array([qzr_z[ix], qzr_z[ix + 1]]),
            );
            let w_l = vel_x2(
                F64x2::from_array([hl_z[ix], hl_z[ix + 1]]),
                F64x2::from_array([qzl_z[ix], qzl_z[ix + 1]]),
            );
            let div_u = (u_r - u_l) * half_inv_dx_v + (w_r - w_l) * half_inv_dx_v;
            let w_act = half * (one + div_u / (div_u * div_u + eps2).sqrt());
            let kv = F64x2::select(wet, k_pass_v + k_diff_v * w_act, one);
            let [k0, k1] = kv.to_array();
            ke[ix] = k0;
            ke[ix + 1] = k1;
            off += 2;
        }

        for (ix, slot) in ke.iter_mut().enumerate().take(width).skip(1 + simd_len) {
            *slot = earth_pressure_cell(
                ix,
                iz,
                width,
                height,
                half_inv_dx,
                boundary,
                k_act,
                k_pass,
                h,
                qx,
                qz,
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn compute_earth_pressure_field_scalar(
    width: usize,
    height: usize,
    inv_dx: f64,
    boundary: Boundary,
    phi: f64,
    delta: f64,
    h: &[f64],
    qx: &[f64],
    qz: &[f64],
    k_earth: &mut [f64],
) {
    let Some((k_act, k_pass)) = rankine_bounds(phi, delta) else {
        k_earth.fill(1.0);
        return;
    };
    let half_inv_dx = 0.5 * inv_dx;
    for iz in 0..height {
        let row = iz * width;
        for ix in 0..width {
            k_earth[row + ix] = earth_pressure_cell(
                ix,
                iz,
                width,
                height,
                half_inv_dx,
                boundary,
                k_act,
                k_pass,
                h,
                qx,
                qz,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Verifies `rankine_earth_pressure` returns 1.0 for zero internal friction
    /// and transitions monotonically from passive (converging) to active (diverging).
    #[test]
    fn rankine_earth_pressure_active_passive_and_fluid_limit() {
        let f: fn(f64, f64, f64) -> f64 = rankine_earth_pressure;
        assert_eq!(core::hint::black_box(f)(0.0, 0.0, 1.0), 1.0);
        let k_act = core::hint::black_box(f)(0.6, 0.35, 10.0);
        let k_pass = core::hint::black_box(f)(0.6, 0.35, -10.0);
        assert!((0.2..1.0).contains(&k_act), "k_act={k_act}");
        assert!(k_pass > 1.0 && k_pass <= 4.0, "k_pass={k_pass}");
    }
}
