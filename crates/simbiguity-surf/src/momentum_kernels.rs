//! Scalar and SIMD momentum stencil kernels for 2D shallow-water circulation.

use simbiguity_math::float::sqrt;
use simbiguity_math::simd::F64x2;

use crate::currents::MIN_CIRC_DEPTH;
use crate::dispersion::GRAVITY;

/// Maximum depth-averaged current speed (`m/s`) for numerical stability.
pub(crate) const MAX_CURRENT_SPEED: f64 = 4.0;

#[derive(Clone, Copy)]
pub(crate) struct MomRow<'a> {
    pub(crate) bed_r: &'a [f64],
    pub(crate) bed_m: &'a [f64],
    pub(crate) bed_p: &'a [f64],
    pub(crate) wh_r: &'a [f64],
    pub(crate) fx_r: &'a [f64],
    pub(crate) fz_r: &'a [f64],
    pub(crate) set_r: &'a [f64],
    pub(crate) set_m: &'a [f64],
    pub(crate) set_p: &'a [f64],
    pub(crate) su_r: &'a [f64],
    pub(crate) su_m: &'a [f64],
    pub(crate) su_p: &'a [f64],
    pub(crate) sv_r: &'a [f64],
    pub(crate) sv_m: &'a [f64],
    pub(crate) sv_p: &'a [f64],
}

#[derive(Clone, Copy)]
pub(crate) struct MomParams {
    pub(crate) width: usize,
    pub(crate) sub_dt: f64,
    pub(crate) inv_dx: f64,
    pub(crate) inv_2dx: f64,
    pub(crate) visc_dt: f64,
    pub(crate) bottom_friction: f64,
    pub(crate) offshore_setdown: f64,
}

#[derive(Clone, Copy)]
pub(crate) struct MomSimdConsts {
    pub(crate) inv_dx_v: F64x2,
    pub(crate) inv_2dx_v: F64x2,
    pub(crate) visc_dt_v: F64x2,
    pub(crate) sub_dt_v: F64x2,
    pub(crate) g_v: F64x2,
    pub(crate) bf_v: F64x2,
    pub(crate) zero: F64x2,
    pub(crate) four: F64x2,
    pub(crate) one: F64x2,
    pub(crate) min_d_v: F64x2,
    pub(crate) k022: F64x2,
    pub(crate) k005: F64x2,
    pub(crate) max_spd2_v: F64x2,
    pub(crate) max_spd2: f64,
}

impl MomSimdConsts {
    #[inline(always)]
    pub(crate) fn from_params(p: &MomParams) -> Self {
        Self {
            inv_dx_v: F64x2::splat(p.inv_dx),
            inv_2dx_v: F64x2::splat(p.inv_2dx),
            visc_dt_v: F64x2::splat(p.visc_dt),
            sub_dt_v: F64x2::splat(p.sub_dt),
            g_v: F64x2::splat(GRAVITY),
            bf_v: F64x2::splat(p.bottom_friction),
            zero: F64x2::splat(0.0),
            four: F64x2::splat(4.0),
            one: F64x2::splat(1.0),
            min_d_v: F64x2::splat(0.25),
            k022: F64x2::splat(0.22),
            k005: F64x2::splat(0.05),
            max_spd2_v: F64x2::splat(MAX_CURRENT_SPEED * MAX_CURRENT_SPEED),
            max_spd2: MAX_CURRENT_SPEED * MAX_CURRENT_SPEED,
        }
    }
}

/// Computes the Flather outgoing long-wave radiation velocity `(u, v)` at the
/// offshore boundary (`ix == 0`) relative to `offshore_setdown`.
#[inline(always)]
fn flather_offshore_velocity(d: f64, s1: f64, v1: f64, offshore_setdown: f64) -> (f64, f64) {
    let u_out = -sqrt(GRAVITY / d.max(0.25)) * (s1 - offshore_setdown);
    (
        u_out.clamp(-MAX_CURRENT_SPEED, MAX_CURRENT_SPEED),
        v1 * 0.96,
    )
}

#[cfg_attr(not(target_arch = "wasm32"), inline(always))]
#[cfg_attr(target_arch = "wasm32", inline(never))]
pub(crate) fn step_momentum_cell(ix: usize, p: &MomParams, r: &MomRow<'_>) -> (f64, f64) {
    let still_h = -r.bed_r[ix];
    let d = still_h + r.set_r[ix];
    if still_h <= MIN_CIRC_DEPTH || d <= MIN_CIRC_DEPTH {
        return (0.0, 0.0);
    }
    if ix == 0 {
        return flather_offshore_velocity(d, r.set_r[1], r.sv_r[1], p.offshore_setdown);
    }

    let wet_r = ix + 1 < p.width && -r.bed_r[ix + 1] > MIN_CIRC_DEPTH;
    let wet_l = -r.bed_r[ix - 1] > MIN_CIRC_DEPTH;
    let wet_m = -r.bed_m[ix] > MIN_CIRC_DEPTH;
    let wet_p = -r.bed_p[ix] > MIN_CIRC_DEPTH;

    let deta_dx = if wet_r && wet_l {
        (r.set_r[ix + 1] - r.set_r[ix - 1]) * p.inv_2dx
    } else if wet_l {
        (r.set_r[ix] - r.set_r[ix - 1]) * p.inv_dx
    } else if wet_r {
        (r.set_r[ix + 1] - r.set_r[ix]) * p.inv_dx
    } else {
        0.0
    };

    let deta_dz = if wet_p && wet_m {
        (r.set_p[ix] - r.set_m[ix]) * p.inv_2dx
    } else if wet_m {
        (r.set_r[ix] - r.set_m[ix]) * p.inv_dx
    } else if wet_p {
        (r.set_p[ix] - r.set_r[ix]) * p.inv_dx
    } else {
        0.0
    };

    let u0 = r.su_r[ix];
    let v0 = r.sv_r[ix];

    let du_dx = if u0 >= 0.0 && wet_l {
        (u0 - r.su_r[ix - 1]) * p.inv_dx
    } else if u0 < 0.0 && wet_r {
        (r.su_r[ix + 1] - u0) * p.inv_dx
    } else {
        0.0
    };
    let dv_dx = if u0 >= 0.0 && wet_l {
        (v0 - r.sv_r[ix - 1]) * p.inv_dx
    } else if u0 < 0.0 && wet_r {
        (r.sv_r[ix + 1] - v0) * p.inv_dx
    } else {
        0.0
    };
    let du_dz = if v0 >= 0.0 && wet_m {
        (u0 - r.su_m[ix]) * p.inv_dx
    } else if v0 < 0.0 && wet_p {
        (r.su_p[ix] - u0) * p.inv_dx
    } else {
        0.0
    };
    let dv_dz = if v0 >= 0.0 && wet_m {
        (v0 - r.sv_m[ix]) * p.inv_dx
    } else if v0 < 0.0 && wet_p {
        (r.sv_p[ix] - v0) * p.inv_dx
    } else {
        0.0
    };

    let lap_u = (if wet_l { r.su_r[ix - 1] } else { 0.0 }
        + if wet_r { r.su_r[ix + 1] } else { 0.0 }
        + if wet_m { r.su_m[ix] } else { u0 }
        + if wet_p { r.su_p[ix] } else { u0 }
        - 4.0 * u0)
        * p.visc_dt;
    let lap_v = (if wet_l { r.sv_r[ix - 1] } else { 0.0 }
        + if wet_r { r.sv_r[ix + 1] } else { 0.0 }
        + if wet_m { r.sv_m[ix] } else { v0 }
        + if wet_p { r.sv_p[ix] } else { v0 }
        - 4.0 * v0)
        * p.visc_dt;

    let ax = r.fx_r[ix] - GRAVITY * deta_dx - u0 * du_dx - v0 * du_dz;
    let az = r.fz_r[ix] - GRAVITY * deta_dz - u0 * dv_dx - v0 * dv_dz;

    let u_orb = 0.22 * r.wh_r[ix] * sqrt(GRAVITY / d.max(0.25));
    let speed_eff = sqrt(u0 * u0 + v0 * v0 + u_orb * u_orb) + 0.05;
    let drag = p.bottom_friction * speed_eff / d.max(0.25);
    let denom = 1.0 + p.sub_dt * drag;

    let mut u_new = (u0 + p.sub_dt * ax + lap_u) / denom;
    let mut v_new = (v0 + p.sub_dt * az + lap_v) / denom;

    if !wet_r && u_new > 0.0 {
        u_new = 0.0;
    }
    let mag2 = u_new * u_new + v_new * v_new;
    if mag2 > MAX_CURRENT_SPEED * MAX_CURRENT_SPEED {
        let s = MAX_CURRENT_SPEED / sqrt(mag2);
        u_new *= s;
        v_new *= s;
    }
    (u_new, v_new)
}

#[cold]
#[inline(never)]
fn clamp_pair_speed(
    u_new: F64x2,
    v_new: F64x2,
    mag2: F64x2,
    max_spd2: f64,
    vx_r: &mut [f64],
    vz_r: &mut [f64],
    ix: usize,
) {
    let [mut u0_out, mut u1_out] = u_new.to_array();
    let [mut v0_out, mut v1_out] = v_new.to_array();
    let [m0, m1] = mag2.to_array();
    if m0 > max_spd2 {
        let s = MAX_CURRENT_SPEED / sqrt(m0);
        u0_out *= s;
        v0_out *= s;
    }
    if m1 > max_spd2 {
        let s = MAX_CURRENT_SPEED / sqrt(m1);
        u1_out *= s;
        v1_out *= s;
    }
    vx_r[ix] = u0_out;
    vx_r[ix + 1] = u1_out;
    vz_r[ix] = v0_out;
    vz_r[ix + 1] = v1_out;
}

#[cfg(not(target_arch = "wasm32"))]
#[cold]
#[inline(never)]
fn step_momentum_pair_fallback(
    ix: usize,
    p: &MomParams,
    r: &MomRow<'_>,
    vx_o: &mut [f64],
    vz_o: &mut [f64],
) {
    let (ua, va) = step_momentum_cell(ix, p, r);
    let (ub, vb) = step_momentum_cell(ix + 1, p, r);
    vx_o[ix] = ua;
    vz_o[ix] = va;
    vx_o[ix + 1] = ub;
    vz_o[ix + 1] = vb;
}

#[cfg(not(target_arch = "wasm32"))]
#[inline(always)]
pub(crate) fn step_momentum_interior_row(
    int_pair_end: usize,
    p: &MomParams,
    c: &MomSimdConsts,
    r: &MomRow<'_>,
    vx_r: &mut [f64],
    vz_r: &mut [f64],
) {
    let n = int_pair_end + 1;
    if int_pair_end < 3
        || r.bed_r.len() < n
        || r.wh_r.len() < n
        || r.fx_r.len() < n
        || r.fz_r.len() < n
        || r.set_r.len() < n
        || r.set_m.len() < n
        || r.set_p.len() < n
        || r.su_r.len() < n
        || r.su_m.len() < n
        || r.su_p.len() < n
        || r.sv_r.len() < n
        || r.sv_m.len() < n
        || r.sv_p.len() < n
        || vx_r.len() < n
        || vz_r.len() < n
    {
        return;
    }
    let (
        bed_r,
        wh_r,
        fx_r,
        fz_r,
        set_r,
        set_m,
        set_p,
        su_r,
        su_m,
        su_p,
        sv_r,
        sv_m,
        sv_p,
        vx_o,
        vz_o,
    ) = (
        &r.bed_r[..n],
        &r.wh_r[..n],
        &r.fx_r[..n],
        &r.fz_r[..n],
        &r.set_r[..n],
        &r.set_m[..n],
        &r.set_p[..n],
        &r.su_r[..n],
        &r.su_m[..n],
        &r.su_p[..n],
        &r.sv_r[..n],
        &r.sv_m[..n],
        &r.sv_p[..n],
        &mut vx_r[..n],
        &mut vz_r[..n],
    );

    let pairs = (int_pair_end - 1) >> 1;
    for pair in 0..pairs {
        let k = pair << 1;
        let ix = k + 1;
        let ix1 = k + 2;
        let ix2 = k + 3;
        let d0 = -bed_r[ix] + set_r[ix];
        let d1 = -bed_r[ix1] + set_r[ix1];
        if d0 > MIN_CIRC_DEPTH && d1 > MIN_CIRC_DEPTH {
            let d_v = F64x2::new(d0, d1);
            let set_l = F64x2::new(set_r[k], set_r[ix]);
            let set_right = F64x2::new(set_r[ix1], set_r[ix2]);
            let set_dn = F64x2::new(set_m[ix], set_m[ix1]);
            let set_up = F64x2::new(set_p[ix], set_p[ix1]);

            let deta_dx = (set_right - set_l) * c.inv_2dx_v;
            let deta_dz = (set_up - set_dn) * c.inv_2dx_v;

            let u0 = F64x2::new(su_r[ix], su_r[ix1]);
            let v0 = F64x2::new(sv_r[ix], sv_r[ix1]);
            let u_l = F64x2::new(su_r[k], su_r[ix]);
            let u_r = F64x2::new(su_r[ix1], su_r[ix2]);
            let u_m = F64x2::new(su_m[ix], su_m[ix1]);
            let u_p = F64x2::new(su_p[ix], su_p[ix1]);
            let v_l = F64x2::new(sv_r[k], sv_r[ix]);
            let v_r = F64x2::new(sv_r[ix1], sv_r[ix2]);
            let v_m = F64x2::new(sv_m[ix], sv_m[ix1]);
            let v_p = F64x2::new(sv_p[ix], sv_p[ix1]);

            let u_pos = u0.ge(c.zero);
            let v_pos = v0.ge(c.zero);
            let du_dx = F64x2::select(u_pos, u0 - u_l, u_r - u0) * c.inv_dx_v;
            let du_dz = F64x2::select(v_pos, u0 - u_m, u_p - u0) * c.inv_dx_v;
            let dv_dx = F64x2::select(u_pos, v0 - v_l, v_r - v0) * c.inv_dx_v;
            let dv_dz = F64x2::select(v_pos, v0 - v_m, v_p - v0) * c.inv_dx_v;

            let lap_u = (u_l + u_r + u_m + u_p - c.four * u0) * c.visc_dt_v;
            let lap_v = (v_l + v_r + v_m + v_p - c.four * v0) * c.visc_dt_v;

            let fx = F64x2::new(fx_r[ix], fx_r[ix1]);
            let fz = F64x2::new(fz_r[ix], fz_r[ix1]);
            let ax = fx - c.g_v * deta_dx - u0 * du_dx - v0 * du_dz;
            let az = fz - c.g_v * deta_dz - u0 * dv_dx - v0 * dv_dz;

            let d_eff = d_v.max(c.min_d_v);
            let wh = F64x2::new(wh_r[ix], wh_r[ix1]);
            let u_orb = c.k022 * wh * (c.g_v / d_eff).sqrt();
            let speed_eff = (u0 * u0 + v0 * v0 + u_orb * u_orb).sqrt() + c.k005;
            let drag = c.bf_v * speed_eff / d_eff;
            let denom = c.one + c.sub_dt_v * drag;

            let u_new = (u0 + c.sub_dt_v * ax + lap_u) / denom;
            let v_new = (v0 + c.sub_dt_v * az + lap_v) / denom;
            let mag2 = u_new * u_new + v_new * v_new;
            if mag2.gt(c.max_spd2_v).any() {
                clamp_pair_speed(u_new, v_new, mag2, c.max_spd2, vx_o, vz_o, ix);
            } else {
                let [u0_o, u1_o] = u_new.to_array();
                let [v0_o, v1_o] = v_new.to_array();
                vx_o[ix] = u0_o;
                vx_o[ix1] = u1_o;
                vz_o[ix] = v0_o;
                vz_o[ix1] = v1_o;
            }
        } else {
            step_momentum_pair_fallback(ix, p, r, vx_o, vz_o);
        }
    }
}

#[cfg(target_arch = "wasm32")]
#[inline(always)]
pub(crate) fn step_momentum_pair_simd_wasm(
    ix: usize,
    d0: f64,
    d1: f64,
    c: &MomSimdConsts,
    r: &MomRow<'_>,
    vx_r: &mut [f64],
    vz_r: &mut [f64],
) {
    let d_v = F64x2::new(d0, d1);
    let set_l = F64x2::load(&r.set_r[ix - 1..]);
    let set_right = F64x2::load(&r.set_r[ix + 1..]);
    let set_dn = F64x2::load(&r.set_m[ix..]);
    let set_up = F64x2::load(&r.set_p[ix..]);

    let deta_dx = (set_right - set_l) * c.inv_2dx_v;
    let deta_dz = (set_up - set_dn) * c.inv_2dx_v;

    let u0 = F64x2::load(&r.su_r[ix..]);
    let v0 = F64x2::load(&r.sv_r[ix..]);
    let u_l = F64x2::load(&r.su_r[ix - 1..]);
    let u_r = F64x2::load(&r.su_r[ix + 1..]);
    let u_m = F64x2::load(&r.su_m[ix..]);
    let u_p = F64x2::load(&r.su_p[ix..]);
    let v_l = F64x2::load(&r.sv_r[ix - 1..]);
    let v_r = F64x2::load(&r.sv_r[ix + 1..]);
    let v_m = F64x2::load(&r.sv_m[ix..]);
    let v_p = F64x2::load(&r.sv_p[ix..]);

    let u_pos = u0.ge(c.zero);
    let v_pos = v0.ge(c.zero);
    let du_dx = F64x2::select(u_pos, u0 - u_l, u_r - u0) * c.inv_dx_v;
    let du_dz = F64x2::select(v_pos, u0 - u_m, u_p - u0) * c.inv_dx_v;
    let dv_dx = F64x2::select(u_pos, v0 - v_l, v_r - v0) * c.inv_dx_v;
    let dv_dz = F64x2::select(v_pos, v0 - v_m, v_p - v0) * c.inv_dx_v;

    let lap_u = (u_l + u_r + u_m + u_p - c.four * u0) * c.visc_dt_v;
    let lap_v = (v_l + v_r + v_m + v_p - c.four * v0) * c.visc_dt_v;

    let fx = F64x2::load(&r.fx_r[ix..]);
    let fz = F64x2::load(&r.fz_r[ix..]);
    let ax = fx - c.g_v * deta_dx - u0 * du_dx - v0 * du_dz;
    let az = fz - c.g_v * deta_dz - u0 * dv_dx - v0 * dv_dz;

    let d_eff = d_v.max(c.min_d_v);
    let wh = F64x2::load(&r.wh_r[ix..]);
    let u_orb = c.k022 * wh * (c.g_v / d_eff).sqrt();
    let speed_eff = (u0 * u0 + v0 * v0 + u_orb * u_orb).sqrt() + c.k005;
    let drag = c.bf_v * speed_eff / d_eff;
    let denom = c.one + c.sub_dt_v * drag;

    let u_new = (u0 + c.sub_dt_v * ax + lap_u) / denom;
    let v_new = (v0 + c.sub_dt_v * az + lap_v) / denom;
    let mag2 = u_new * u_new + v_new * v_new;
    if mag2.gt(c.max_spd2_v).any() {
        clamp_pair_speed(u_new, v_new, mag2, c.max_spd2, vx_r, vz_r, ix);
    } else {
        u_new.store(&mut vx_r[ix..]);
        v_new.store(&mut vz_r[ix..]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Verifies `step_momentum_interior_row` matches `step_momentum_cell`
    /// bit-for-bit on interior wet cells, including speed clamping and shallow fallback.
    #[test]
    fn momentum_interior_row_matches_scalar_cell_bit_for_bit() {
        let width = 8;
        let p = MomParams {
            width,
            sub_dt: 0.02,
            inv_dx: 1.0 / 1.1,
            inv_2dx: 0.5 / 1.1,
            visc_dt: 0.01,
            bottom_friction: 0.008,
            offshore_setdown: 0.0,
        };
        let c = MomSimdConsts::from_params(&p);
        let bed_r = [-2.0, -1.8, -1.6, -1.4, -0.05, -1.0, -0.8, 0.2];
        let bed_m = [-2.0; 8];
        let bed_p = [-2.0; 8];
        let wh_r = [1.2, 1.1, 1.0, 0.9, 0.2, 0.8, 0.7, 0.0];
        let fx_r = [0.0, 0.3, 450.0, -0.2, 0.1, 0.4, 0.1, 0.0];
        let fz_r = [0.0, 0.2, 0.1, -0.4, 0.0, 0.3, 0.0, 0.0];
        let set_r = [-0.02, 0.01, 0.05, 0.08, -0.06, 0.1, 0.05, 0.0];
        let set_m = [-0.01, 0.0, 0.04, 0.07, 0.02, 0.09, 0.04, 0.0];
        let set_p = [-0.02, 0.02, 0.06, 0.09, 0.03, 0.11, 0.05, 0.0];
        let su_r = [0.1, 0.2, -0.3, 0.4, 0.0, -0.2, 0.1, 0.0];
        let su_m = [0.1, 0.15, -0.25, 0.35, 0.0, -0.15, 0.05, 0.0];
        let su_p = [0.1, 0.25, -0.35, 0.45, 0.0, -0.25, 0.15, 0.0];
        let sv_r = [0.05, -0.1, 0.2, -0.15, 0.0, 0.3, -0.05, 0.0];
        let sv_m = [0.05, -0.12, 0.18, -0.12, 0.0, 0.28, -0.02, 0.0];
        let sv_p = [0.05, -0.08, 0.22, -0.18, 0.0, 0.32, -0.08, 0.0];
        let r = MomRow {
            bed_r: &bed_r,
            bed_m: &bed_m,
            bed_p: &bed_p,
            wh_r: &wh_r,
            fx_r: &fx_r,
            fz_r: &fz_r,
            set_r: &set_r,
            set_m: &set_m,
            set_p: &set_p,
            su_r: &su_r,
            su_m: &su_m,
            su_p: &su_p,
            sv_r: &sv_r,
            sv_m: &sv_m,
            sv_p: &sv_p,
        };

        let mut vx_simd = [0.0; 8];
        let mut vz_simd = [0.0; 8];
        step_momentum_interior_row(5, &p, &c, &r, &mut vx_simd, &mut vz_simd);

        for ix in 1..5 {
            let (u_ref, v_ref) = step_momentum_cell(ix, &p, &r);
            assert_eq!(
                vx_simd[ix].to_bits(),
                u_ref.to_bits(),
                "vx mismatch ix={ix}"
            );
            assert_eq!(
                vz_simd[ix].to_bits(),
                v_ref.to_bits(),
                "vz mismatch ix={ix}"
            );
        }
        // Offshore boundary cell 0 uses Flather radiation BC; dry cell 7 zeros out.
        let expected_u0 =
            -sqrt(GRAVITY / (-bed_r[0] + set_r[0]).max(0.25)) * (set_r[1] - p.offshore_setdown);
        assert_eq!(step_momentum_cell(0, &p, &r), (expected_u0, sv_r[1] * 0.96));
        assert_eq!(step_momentum_cell(7, &p, &r), (0.0, 0.0));
    }

    /// Verifies `flather_offshore_velocity` returns zero cross-shore flow at
    /// equilibrium, radiates excess setup seaward, floors shallow depths at
    /// `0.25 m`, and clamps speed to `±MAX_CURRENT_SPEED`.
    #[test]
    fn flather_offshore_velocity_radiates_and_clamps() {
        let (u_eq, v_eq) = flather_offshore_velocity(4.0, -0.02, 0.5, -0.02);
        assert_eq!(u_eq, 0.0);
        assert!((v_eq - 0.48).abs() < 1e-12);

        let (u_pos, _) = flather_offshore_velocity(4.0, 0.10, 0.0, -0.02);
        assert!(u_pos < 0.0);

        let (u_shallow, _) = flather_offshore_velocity(0.10, 0.05, 0.0, 0.0);
        let (u_floor, _) = flather_offshore_velocity(0.25, 0.05, 0.0, 0.0);
        assert_eq!(u_shallow.to_bits(), u_floor.to_bits());

        let (u_hi, _) = flather_offshore_velocity(0.25, 5.0, 0.0, 0.0);
        assert_eq!(u_hi, -MAX_CURRENT_SPEED);
        let (u_lo, _) = flather_offshore_velocity(0.25, -5.0, 0.0, 0.0);
        assert_eq!(u_lo, MAX_CURRENT_SPEED);
    }
}
