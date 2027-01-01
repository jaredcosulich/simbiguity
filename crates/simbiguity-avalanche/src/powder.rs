//! Coupled suspended powder-snow cloud advection, entrainment from the dense
//! avalanche front, buoyant expansion, turbulent spreading, and particle settling.

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_math::float::{clamp_f64, exp, sqrt};
use simbiguity_math::stencil::upwind_grad_2d_x2;
use simbiguity_math::F64x2;

use crate::voellmy::{VoellmyParams, DRY_DEPTH_EPS, GRAVITY};

/// Parameters controlling the coupled suspended powder-snow cloud layer.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PowderParams {
    /// Minimum dense-core speed required to lift fine snow into suspension, `m/s`.
    pub suspension_threshold_mps: f64,
    /// Gravitational settling rate of suspended snow particles, `s⁻¹`.
    pub settling_rate: f64,
    /// Lateral turbulent diffusion coefficient of the powder cloud, `m²/s`.
    pub diffusivity_m2_s: f64,
    /// Extinction coefficient mapping column powder density to optical depth.
    pub optical_kappa: f64,
    /// Maximum vertical billowing height of the powder plume, metres.
    pub max_height_m: f64,
}

impl Default for PowderParams {
    fn default() -> Self {
        Self {
            suspension_threshold_mps: 4.5,
            settling_rate: 0.14,
            diffusivity_m2_s: 16.0,
            optical_kappa: 0.72,
            max_height_m: 65.0,
        }
    }
}

/// Reusable scratch buffers for zero-allocation powder-cloud stepping.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct PowderScratch {
    pub(crate) next_rho: Vec<f64>,
    pub(crate) next_height: Vec<f64>,
    pub(crate) next_vx: Vec<f64>,
    pub(crate) next_vz: Vec<f64>,
}

impl PowderScratch {
    pub(crate) fn new(n: usize) -> Self {
        Self {
            next_rho: vec![0.0; n],
            next_height: vec![0.0; n],
            next_vx: vec![0.0; n],
            next_vz: vec![0.0; n],
        }
    }
}

/// Precomputed per-step scalar decay and blending coefficients.
#[derive(Clone, Copy)]
struct PowderCoeffs {
    dt: f64,
    inv_dx: f64,
    diff: f64,
    settle_decay: f64,
    drag_decay: f64,
    ch_decay_low: f64,
    ch_decay_high: f64,
    grow: f64,
    vel_blend: f64,
}

impl PowderCoeffs {
    fn new(dx: f64, dt: f64, params: &PowderParams) -> Self {
        let inv_dx = 1.0 / dx;
        Self {
            dt,
            inv_dx,
            diff: (params.diffusivity_m2_s * dt * inv_dx * inv_dx).min(0.22),
            settle_decay: exp(-params.settling_rate * dt),
            drag_decay: exp(-0.45 * dt),
            ch_decay_low: exp(-0.9 * dt),
            ch_decay_high: exp(-0.08 * dt),
            grow: 1.0 - exp(-1.6 * dt),
            vel_blend: 1.0 - exp(-2.4 * dt),
        }
    }
}

/// Beer-Lambert optical opacity `1 - exp(-κ ρ_p)` in `[0, 1]` for rendering
/// the backlit volumetric powder cloud.
#[inline]
pub fn optical_density(column_density: f64, kappa: f64) -> f64 {
    if column_density <= 0.0 || kappa <= 0.0 {
        return 0.0;
    }
    1.0 - exp(-kappa * column_density)
}

#[allow(clippy::too_many_arguments)]
#[cfg_attr(not(target_arch = "wasm32"), inline(always))]
fn apply_powder_entrainment_cell(
    hi: f64,
    qxi: f64,
    qzi: f64,
    cos_t: f64,
    coeffs: PowderCoeffs,
    voellmy: &VoellmyParams,
    powder_params: &PowderParams,
    new_rho: &mut f64,
    new_ch: &mut f64,
    new_vx: &mut f64,
    new_vz: &mut f64,
) {
    if hi <= DRY_DEPTH_EPS {
        return;
    }
    let vx = qxi / hi;
    let vz = qzi / hi;
    let speed = sqrt(vx * vx + vz * vz);
    let excess = speed - powder_params.suspension_threshold_mps;
    if excess <= 0.0 {
        return;
    }
    let wave = sqrt((GRAVITY * hi * cos_t).max(1.0e-4));
    let froude = clamp_f64(speed / wave, 0.0, 5.0);
    let depth_factor = clamp_f64(hi / 1.5, 0.15, 1.8);
    let source =
        voellmy.powder_entrainment * (excess / 12.0) * (0.35 + 0.35 * froude) * depth_factor;
    *new_rho += source * coeffs.dt;

    let target_h = clamp_f64(
        4.0 + excess * (1.25 + 0.32 * froude),
        0.0,
        powder_params.max_height_m,
    );
    if target_h > *new_ch {
        *new_ch += (target_h - *new_ch) * coeffs.grow;
    }
    *new_vx += (vx * 1.12 - *new_vx) * coeffs.vel_blend;
    *new_vz += (vz * 1.12 - *new_vz) * coeffs.vel_blend;
}

#[allow(clippy::too_many_arguments)]
#[cfg_attr(not(target_arch = "wasm32"), inline(always))]
fn step_powder_cell_scalar(
    idx: usize,
    l_idx: usize,
    r_idx: usize,
    u_idx: usize,
    d_idx: usize,
    coeffs: PowderCoeffs,
    voellmy: &VoellmyParams,
    powder_params: &PowderParams,
    h: &[f64],
    qx: &[f64],
    qz: &[f64],
    cos_theta: &[f64],
    rho: &[f64],
    cloud_h: &[f64],
    pvx: &[f64],
    pvz: &[f64],
) -> (f64, f64, f64, f64) {
    let ux = pvx[idx];
    let uz = pvz[idx];
    let rho_c = rho[idx];
    let ch_c = cloud_h[idx];

    let drho_x = if ux >= 0.0 {
        (rho_c - rho[l_idx]) * coeffs.inv_dx
    } else {
        (rho[r_idx] - rho_c) * coeffs.inv_dx
    };
    let drho_z = if uz >= 0.0 {
        (rho_c - rho[u_idx]) * coeffs.inv_dx
    } else {
        (rho[d_idx] - rho_c) * coeffs.inv_dx
    };
    let dch_x = if ux >= 0.0 {
        (ch_c - cloud_h[l_idx]) * coeffs.inv_dx
    } else {
        (cloud_h[r_idx] - ch_c) * coeffs.inv_dx
    };
    let dch_z = if uz >= 0.0 {
        (ch_c - cloud_h[u_idx]) * coeffs.inv_dx
    } else {
        (cloud_h[d_idx] - ch_c) * coeffs.inv_dx
    };

    let lap_rho = rho[l_idx] + rho[r_idx] + rho[u_idx] + rho[d_idx] - 4.0 * rho_c;
    let lap_ch = cloud_h[l_idx] + cloud_h[r_idx] + cloud_h[u_idx] + cloud_h[d_idx] - 4.0 * ch_c;

    let mut new_rho =
        (rho_c - coeffs.dt * (ux * drho_x + uz * drho_z) + coeffs.diff * lap_rho).max(0.0);
    let mut new_ch = (ch_c - coeffs.dt * (ux * dch_x + uz * dch_z) + coeffs.diff * lap_ch).max(0.0);
    let mut new_vx = ux * coeffs.drag_decay;
    let mut new_vz = uz * coeffs.drag_decay;

    if voellmy.powder_entrainment > 0.0 {
        apply_powder_entrainment_cell(
            h[idx],
            qx[idx],
            qz[idx],
            cos_theta[idx],
            coeffs,
            voellmy,
            powder_params,
            &mut new_rho,
            &mut new_ch,
            &mut new_vx,
            &mut new_vz,
        );
    }

    new_rho *= coeffs.settle_decay;
    if new_rho < 1.0e-4 {
        new_rho = 0.0;
        new_ch *= coeffs.ch_decay_low;
    } else {
        new_ch *= coeffs.ch_decay_high;
    }
    if new_ch < 0.05 {
        new_ch = 0.0;
    }

    (
        new_rho.min(8.0),
        new_ch.min(powder_params.max_height_m),
        clamp_f64(new_vx, -80.0, 80.0),
        clamp_f64(new_vz, -80.0, 80.0),
    )
}

#[allow(clippy::too_many_arguments)]
fn step_powder_interior_row_simd(
    row: usize,
    z_prev: usize,
    z_next: usize,
    width: usize,
    simd_len: usize,
    coeffs: PowderCoeffs,
    voellmy: &VoellmyParams,
    powder_params: &PowderParams,
    h: &[f64],
    qx: &[f64],
    qz: &[f64],
    cos_theta: &[f64],
    rho: &[f64],
    cloud_h: &[f64],
    pvx: &[f64],
    pvz: &[f64],
    scratch: &mut PowderScratch,
) {
    let dt_v = F64x2::splat(coeffs.dt);
    let inv_dx_v = F64x2::splat(coeffs.inv_dx);
    let diff_v = F64x2::splat(coeffs.diff);
    let four = F64x2::splat(4.0);
    let zero = F64x2::splat(0.0);
    let settle_v = F64x2::splat(coeffs.settle_decay);
    let drag_v = F64x2::splat(coeffs.drag_decay);
    let ch_low_v = F64x2::splat(coeffs.ch_decay_low);
    let ch_high_v = F64x2::splat(coeffs.ch_decay_high);
    let rho_eps_v = F64x2::splat(1.0e-4);
    let ch_eps_v = F64x2::splat(0.05);
    let max_rho_v = F64x2::splat(8.0);
    let max_h_v = F64x2::splat(powder_params.max_height_m);
    let neg_80 = F64x2::splat(-80.0);
    let pos_80 = F64x2::splat(80.0);
    let dry_eps_v = F64x2::splat(DRY_DEPTH_EPS);
    let has_ent = voellmy.powder_entrainment > 0.0;

    let r_cur = &rho[row..row + width];
    let r_up = &rho[z_prev..z_prev + width];
    let r_dn = &rho[z_next..z_next + width];
    let ch_cur = &cloud_h[row..row + width];
    let ch_up = &cloud_h[z_prev..z_prev + width];
    let ch_dn = &cloud_h[z_next..z_next + width];
    let ux_r = &pvx[row..row + width];
    let uz_r = &pvz[row..row + width];
    let h_r = &h[row..row + width];
    let qx_r = &qx[row..row + width];
    let qz_r = &qz[row..row + width];
    let ct_r = &cos_theta[row..row + width];
    let nr_r = &mut scratch.next_rho[row..row + width];
    let nc_r = &mut scratch.next_height[row..row + width];
    let nvx_r = &mut scratch.next_vx[row..row + width];
    let nvz_r = &mut scratch.next_vz[row..row + width];

    let mut off = 0;
    while off + 2 <= simd_len {
        let ix = 1 + off;
        let ux = F64x2::from_array([ux_r[ix], ux_r[ix + 1]]);
        let uz = F64x2::from_array([uz_r[ix], uz_r[ix + 1]]);

        let rc = F64x2::from_array([r_cur[ix], r_cur[ix + 1]]);
        let rl = F64x2::from_array([r_cur[ix - 1], r_cur[ix]]);
        let rr = F64x2::from_array([r_cur[ix + 1], r_cur[ix + 2]]);
        let ru = F64x2::from_array([r_up[ix], r_up[ix + 1]]);
        let rd = F64x2::from_array([r_dn[ix], r_dn[ix + 1]]);
        let (drho_x, drho_z) = upwind_grad_2d_x2(rc, rl, rr, ru, rd, ux, uz, inv_dx_v);
        let lap_rho = rl + rr + ru + rd - four * rc;

        let cc = F64x2::from_array([ch_cur[ix], ch_cur[ix + 1]]);
        let cl = F64x2::from_array([ch_cur[ix - 1], ch_cur[ix]]);
        let cr = F64x2::from_array([ch_cur[ix + 1], ch_cur[ix + 2]]);
        let cu = F64x2::from_array([ch_up[ix], ch_up[ix + 1]]);
        let cd = F64x2::from_array([ch_dn[ix], ch_dn[ix + 1]]);
        let (dch_x, dch_z) = upwind_grad_2d_x2(cc, cl, cr, cu, cd, ux, uz, inv_dx_v);
        let lap_ch = cl + cr + cu + cd - four * cc;

        let mut new_rho = (rc - dt_v * (ux * drho_x + uz * drho_z) + diff_v * lap_rho).max(zero);
        let mut new_ch = (cc - dt_v * (ux * dch_x + uz * dch_z) + diff_v * lap_ch).max(zero);
        let mut new_vx = ux * drag_v;
        let mut new_vz = uz * drag_v;

        if has_ent
            && F64x2::from_array([h_r[ix], h_r[ix + 1]])
                .gt(dry_eps_v)
                .any()
        {
            let mut ra = new_rho.to_array();
            let mut ca = new_ch.to_array();
            let mut vxa = new_vx.to_array();
            let mut vza = new_vz.to_array();
            for lane in 0..2 {
                let k = ix + lane;
                apply_powder_entrainment_cell(
                    h_r[k],
                    qx_r[k],
                    qz_r[k],
                    ct_r[k],
                    coeffs,
                    voellmy,
                    powder_params,
                    &mut ra[lane],
                    &mut ca[lane],
                    &mut vxa[lane],
                    &mut vza[lane],
                );
            }
            new_rho = F64x2::from_array(ra);
            new_ch = F64x2::from_array(ca);
            new_vx = F64x2::from_array(vxa);
            new_vz = F64x2::from_array(vza);
        }

        new_rho *= settle_v;
        let tiny_rho = new_rho.lt(rho_eps_v);
        new_rho = F64x2::select(tiny_rho, zero, new_rho);
        new_ch *= F64x2::select(tiny_rho, ch_low_v, ch_high_v);
        new_ch = F64x2::select(new_ch.lt(ch_eps_v), zero, new_ch);

        let [r0, r1] = new_rho.min(max_rho_v).to_array();
        let [c0, c1] = new_ch.min(max_h_v).to_array();
        let [x0, x1] = new_vx.clamp(neg_80, pos_80).to_array();
        let [z0, z1] = new_vz.clamp(neg_80, pos_80).to_array();
        nr_r[ix] = r0;
        nr_r[ix + 1] = r1;
        nc_r[ix] = c0;
        nc_r[ix + 1] = c1;
        nvx_r[ix] = x0;
        nvx_r[ix + 1] = x1;
        nvz_r[ix] = z0;
        nvz_r[ix + 1] = z1;
        off += 2;
    }
}

#[cfg(not(target_arch = "wasm32"))]
#[allow(clippy::too_many_arguments)]
#[inline(never)]
fn row_is_quiet(
    width: usize,
    row: usize,
    z_prev: usize,
    z_next: usize,
    has_ent: bool,
    h: &[f64],
    rho: &[f64],
    cloud_h: &[f64],
    pvx: &[f64],
    pvz: &[f64],
) -> bool {
    for ix in 0..width {
        let i = row + ix;
        if rho[i] != 0.0
            || cloud_h[i] != 0.0
            || pvx[i] != 0.0
            || pvz[i] != 0.0
            || rho[z_prev + ix] != 0.0
            || cloud_h[z_prev + ix] != 0.0
            || rho[z_next + ix] != 0.0
            || cloud_h[z_next + ix] != 0.0
            || (has_ent && h[i] > DRY_DEPTH_EPS)
        {
            return false;
        }
    }
    true
}

/// Advances the suspended powder-snow cloud by `dt` seconds using row slices,
/// [`upwind_grad_2d_x2`], and [`F64x2`] 5-point diffusion when `USE_SIMD` is
/// `true`, or the bit-identical scalar reference path when `false`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn step_powder_cloud<const USE_SIMD: bool>(
    width: usize,
    height: usize,
    dx: f64,
    dt: f64,
    voellmy: &VoellmyParams,
    powder_params: &PowderParams,
    h: &[f64],
    qx: &[f64],
    qz: &[f64],
    cos_theta: &[f64],
    rho: &mut [f64],
    cloud_h: &mut [f64],
    pvx: &mut [f64],
    pvz: &mut [f64],
    scratch: &mut PowderScratch,
) {
    let coeffs = PowderCoeffs::new(dx, dt, powder_params);
    let simd_len = if USE_SIMD { (width - 2) & !1 } else { 0 };
    #[cfg(not(target_arch = "wasm32"))]
    let has_ent = voellmy.powder_entrainment > 0.0;

    for iz in 0..height {
        let row = iz * width;
        let z_prev = iz.saturating_sub(1) * width;
        let z_next = (iz + 1).min(height - 1) * width;

        #[cfg(not(target_arch = "wasm32"))]
        if row_is_quiet(
            width, row, z_prev, z_next, has_ent, h, rho, cloud_h, pvx, pvz,
        ) {
            scratch.next_rho[row..row + width].fill(0.0);
            scratch.next_height[row..row + width].fill(0.0);
            scratch.next_vx[row..row + width].fill(0.0);
            scratch.next_vz[row..row + width].fill(0.0);
            continue;
        }

        let write_scalar = |ix: usize, scratch: &mut PowderScratch| {
            let idx = row + ix;
            let (nr, nc, nvx, nvz) = step_powder_cell_scalar(
                idx,
                row + ix.saturating_sub(1),
                row + (ix + 1).min(width - 1),
                z_prev + ix,
                z_next + ix,
                coeffs,
                voellmy,
                powder_params,
                h,
                qx,
                qz,
                cos_theta,
                rho,
                cloud_h,
                pvx,
                pvz,
            );
            scratch.next_rho[idx] = nr;
            scratch.next_height[idx] = nc;
            scratch.next_vx[idx] = nvx;
            scratch.next_vz[idx] = nvz;
        };

        if simd_len > 0 {
            write_scalar(0, scratch);
            step_powder_interior_row_simd(
                row,
                z_prev,
                z_next,
                width,
                simd_len,
                coeffs,
                voellmy,
                powder_params,
                h,
                qx,
                qz,
                cos_theta,
                rho,
                cloud_h,
                pvx,
                pvz,
                scratch,
            );
            for ix in (1 + simd_len)..width {
                write_scalar(ix, scratch);
            }
        } else {
            for ix in 0..width {
                write_scalar(ix, scratch);
            }
        }
    }

    rho.copy_from_slice(&scratch.next_rho);
    cloud_h.copy_from_slice(&scratch.next_height);
    pvx.copy_from_slice(&scratch.next_vx);
    pvz.copy_from_slice(&scratch.next_vz);
}
