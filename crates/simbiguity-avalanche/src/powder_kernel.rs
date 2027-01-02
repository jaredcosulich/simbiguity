//! Per-cell scalar and 2-lane SIMD advection-diffusion-entrainment kernels for
//! the suspended powder-snow cloud stepped by [`crate::powder::step_powder_cloud`].

use simbiguity_math::float::{clamp_f64, exp, sqrt};
use simbiguity_math::stencil::upwind_grad_2d_x2;
use simbiguity_math::F64x2;

use crate::powder::{PowderParams, PowderScratch};
use crate::voellmy::{VoellmyParams, DRY_DEPTH_EPS, GRAVITY};

/// Precomputed per-step scalar decay and blending coefficients.
#[derive(Clone, Copy)]
pub(crate) struct PowderCoeffs {
    pub(crate) dt: f64,
    pub(crate) inv_dx: f64,
    pub(crate) diff: f64,
    pub(crate) settle_decay: f64,
    pub(crate) drag_decay: f64,
    pub(crate) ch_decay_low: f64,
    pub(crate) ch_decay_high: f64,
    pub(crate) grow: f64,
    pub(crate) vel_blend: f64,
}

impl PowderCoeffs {
    pub(crate) fn new(dx: f64, dt: f64, params: &PowderParams) -> Self {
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

#[allow(clippy::too_many_arguments)]
#[cfg_attr(not(target_arch = "wasm32"), inline(always))]
pub(crate) fn apply_powder_entrainment_cell(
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
pub(crate) fn step_powder_cell_scalar(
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
pub(crate) fn step_powder_interior_row_simd(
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

#[cfg(test)]
mod tests {
    use super::*;

    /// Verifies `PowderCoeffs::new` clamps the explicit diffusion number at 0.22
    /// while preserving exact settling and drag decay factors.
    #[test]
    fn powder_coeffs_clamps_diffusion_and_computes_decay_factors() {
        let default = PowderParams::default();
        let c = PowderCoeffs::new(5.0, 0.05, &default);
        assert!((c.diff - 0.032).abs() < 1e-15);
        assert!((c.settle_decay - (-0.14_f64 * 0.05).exp()).abs() < 1e-15);
        assert!((c.drag_decay - (-0.45_f64 * 0.05).exp()).abs() < 1e-15);

        let extreme = PowderParams {
            diffusivity_m2_s: 1000.0,
            settling_rate: 0.0,
            ..default
        };
        let clamped = PowderCoeffs::new(5.0, 0.05, &extreme);
        assert_eq!(clamped.diff, 0.22);
        assert_eq!(clamped.settle_decay, 1.0);
    }

    /// Verifies `step_powder_cell_scalar` applies settling decay, drag decay,
    /// and the 1e-4 low-density floor on a quiescent single-cell stencil.
    #[test]
    fn step_powder_cell_scalar_applies_settling_drag_and_floor() {
        let params = PowderParams::default();
        let voellmy = VoellmyParams::dry_snow();
        let coeffs = PowderCoeffs::new(5.0, 0.05, &params);
        let zeros = [0.0; 9];
        let ones = [1.0; 9];
        let rho = [2.0; 9];
        let pvx = [10.0; 9];

        let (nr, nc, nvx, nvz) = step_powder_cell_scalar(
            4, 3, 5, 1, 7, coeffs, &voellmy, &params, &zeros, &zeros, &zeros, &ones, &rho, &zeros,
            &pvx, &zeros,
        );
        assert!((nr - 2.0 * coeffs.settle_decay).abs() < 1e-15);
        assert_eq!(nc, 0.0);
        assert!((nvx - 10.0 * coeffs.drag_decay).abs() < 1e-15);
        assert_eq!(nvz, 0.0);

        let tiny = [5.0e-5; 9];
        let (nr_tiny, _, _, _) = step_powder_cell_scalar(
            4, 3, 5, 1, 7, coeffs, &voellmy, &params, &zeros, &zeros, &zeros, &ones, &tiny, &zeros,
            &zeros, &zeros,
        );
        assert_eq!(nr_tiny, 0.0);
    }
}
