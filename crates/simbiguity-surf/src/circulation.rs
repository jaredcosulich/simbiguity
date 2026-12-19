//! Wave-averaged 2D shallow-water circulation solver (wave setup, setdown,
//! longshore drift, and sandbar-gap rip currents).

use simbiguity_math::float::sqrt;
use simbiguity_math::simd::F64x2;
use simbiguity_math::stencil::upwind_grad_2d_x2;

use crate::continuity::{step_continuity_substep, step_continuity_substep_scalar};
use crate::currents::MIN_CIRC_DEPTH;
use crate::dispersion::GRAVITY;

/// Maximum depth-averaged current speed (`m/s`) for numerical stability.
const MAX_CURRENT_SPEED: f64 = 4.0;

/// Horizontal eddy viscosity (`m²/s`) providing lateral shear mixing across
/// rip-channel and breaker-line jets.
const EDDY_VISCOSITY: f64 = 0.45;

#[derive(Clone, Copy)]
struct MomRow<'a> {
    bed_r: &'a [f64],
    bed_m: &'a [f64],
    bed_p: &'a [f64],
    wh_r: &'a [f64],
    fx_r: &'a [f64],
    fz_r: &'a [f64],
    set_r: &'a [f64],
    set_m: &'a [f64],
    set_p: &'a [f64],
    su_r: &'a [f64],
    su_m: &'a [f64],
    su_p: &'a [f64],
    sv_r: &'a [f64],
    sv_m: &'a [f64],
    sv_p: &'a [f64],
}

#[derive(Clone, Copy)]
struct MomParams {
    width: usize,
    sub_dt: f64,
    inv_dx: f64,
    inv_2dx: f64,
    visc_dt: f64,
    bottom_friction: f64,
}

#[derive(Clone, Copy)]
struct MomSimdConsts {
    inv_dx_v: F64x2,
    inv_2dx_v: F64x2,
    visc_dt_v: F64x2,
    sub_dt_v: F64x2,
    g_v: F64x2,
    bf_v: F64x2,
    four: F64x2,
    one: F64x2,
    min_d_v: F64x2,
    k022: F64x2,
    k005: F64x2,
    max_spd2: f64,
}

#[cfg_attr(not(target_arch = "wasm32"), inline(always))]
fn step_momentum_cell(ix: usize, p: &MomParams, r: &MomRow<'_>) -> (f64, f64) {
    let still_h = -r.bed_r[ix];
    let d = still_h + r.set_r[ix];
    if still_h <= MIN_CIRC_DEPTH || d <= MIN_CIRC_DEPTH {
        return (0.0, 0.0);
    }
    if ix == 0 {
        return (r.su_r[1] * 0.96, r.sv_r[1] * 0.96);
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

#[cfg_attr(not(target_arch = "wasm32"), inline(always))]
fn step_momentum_interior_pair_simd(
    ix: usize,
    d0: f64,
    d1: f64,
    c: &MomSimdConsts,
    r: &MomRow<'_>,
    vx_r: &mut [f64],
    vz_r: &mut [f64],
) {
    let set_l = F64x2::from_array([r.set_r[ix - 1], r.set_r[ix]]);
    let set_right = F64x2::from_array([r.set_r[ix + 1], r.set_r[ix + 2]]);
    let set_dn = F64x2::from_array([r.set_m[ix], r.set_m[ix + 1]]);
    let set_up = F64x2::from_array([r.set_p[ix], r.set_p[ix + 1]]);

    let deta_dx = (set_right - set_l) * c.inv_2dx_v;
    let deta_dz = (set_up - set_dn) * c.inv_2dx_v;

    let u0 = F64x2::from_array([r.su_r[ix], r.su_r[ix + 1]]);
    let v0 = F64x2::from_array([r.sv_r[ix], r.sv_r[ix + 1]]);
    let u_l = F64x2::from_array([r.su_r[ix - 1], r.su_r[ix]]);
    let u_r = F64x2::from_array([r.su_r[ix + 1], r.su_r[ix + 2]]);
    let u_m = F64x2::from_array([r.su_m[ix], r.su_m[ix + 1]]);
    let u_p = F64x2::from_array([r.su_p[ix], r.su_p[ix + 1]]);
    let v_l = F64x2::from_array([r.sv_r[ix - 1], r.sv_r[ix]]);
    let v_r = F64x2::from_array([r.sv_r[ix + 1], r.sv_r[ix + 2]]);
    let v_m = F64x2::from_array([r.sv_m[ix], r.sv_m[ix + 1]]);
    let v_p = F64x2::from_array([r.sv_p[ix], r.sv_p[ix + 1]]);

    let (du_dx, du_dz) = upwind_grad_2d_x2(u0, u_l, u_r, u_m, u_p, u0, v0, c.inv_dx_v);
    let (dv_dx, dv_dz) = upwind_grad_2d_x2(v0, v_l, v_r, v_m, v_p, u0, v0, c.inv_dx_v);

    let lap_u = (u_l + u_r + u_m + u_p - c.four * u0) * c.visc_dt_v;
    let lap_v = (v_l + v_r + v_m + v_p - c.four * v0) * c.visc_dt_v;

    let fx = F64x2::from_array([r.fx_r[ix], r.fx_r[ix + 1]]);
    let fz = F64x2::from_array([r.fz_r[ix], r.fz_r[ix + 1]]);
    let ax = fx - c.g_v * deta_dx - u0 * du_dx - v0 * du_dz;
    let az = fz - c.g_v * deta_dz - u0 * dv_dx - v0 * dv_dz;

    let d_eff = F64x2::new(d0, d1).max(c.min_d_v);
    let wh = F64x2::from_array([r.wh_r[ix], r.wh_r[ix + 1]]);
    let u_orb = c.k022 * wh * (c.g_v / d_eff).sqrt();
    let speed_eff = (u0 * u0 + v0 * v0 + u_orb * u_orb).sqrt() + c.k005;
    let drag = c.bf_v * speed_eff / d_eff;
    let denom = c.one + c.sub_dt_v * drag;

    let u_new = (u0 + c.sub_dt_v * ax + lap_u) / denom;
    let v_new = (v0 + c.sub_dt_v * az + lap_v) / denom;
    let mag2 = u_new * u_new + v_new * v_new;

    let [mut u0_out, mut u1_out] = u_new.to_array();
    let [mut v0_out, mut v1_out] = v_new.to_array();
    let [m0, m1] = mag2.to_array();
    if m0 > c.max_spd2 {
        let s = MAX_CURRENT_SPEED / sqrt(m0);
        u0_out *= s;
        v0_out *= s;
    }
    if m1 > c.max_spd2 {
        let s = MAX_CURRENT_SPEED / sqrt(m1);
        u1_out *= s;
        v1_out *= s;
    }
    vx_r[ix] = u0_out;
    vx_r[ix + 1] = u1_out;
    vz_r[ix] = v0_out;
    vz_r[ix + 1] = v1_out;
}

/// Single forward-backward momentum substep with radiation-stress forcing,
/// free-surface pressure gradient, upwind advection, lateral eddy diffusion,
/// and semi-implicit wave-current quadratic bottom drag.
#[allow(clippy::too_many_arguments)]
fn step_momentum_substep<const USE_SIMD: bool>(
    height: usize,
    p: &MomParams,
    bed: &[f64],
    wave_height: &[f64],
    force_x: &[f64],
    force_z: &[f64],
    setup: &[f64],
    vel_x: &mut [f64],
    vel_z: &mut [f64],
    scratch_u: &mut [f64],
    scratch_v: &mut [f64],
) {
    scratch_u.copy_from_slice(vel_x);
    scratch_v.copy_from_slice(vel_z);

    let c = MomSimdConsts {
        inv_dx_v: F64x2::splat(p.inv_dx),
        inv_2dx_v: F64x2::splat(p.inv_2dx),
        visc_dt_v: F64x2::splat(p.visc_dt),
        sub_dt_v: F64x2::splat(p.sub_dt),
        g_v: F64x2::splat(GRAVITY),
        bf_v: F64x2::splat(p.bottom_friction),
        four: F64x2::splat(4.0),
        one: F64x2::splat(1.0),
        min_d_v: F64x2::splat(0.25),
        k022: F64x2::splat(0.22),
        k005: F64x2::splat(0.05),
        max_spd2: MAX_CURRENT_SPEED * MAX_CURRENT_SPEED,
    };

    let width = p.width;
    let simd_len = width.saturating_sub(2) & !1;

    for iz in 0..height {
        let iz_m = if iz == 0 { height - 1 } else { iz - 1 };
        let iz_p = if iz + 1 == height { 0 } else { iz + 1 };
        let row = iz * width;
        let row_m = iz_m * width;
        let row_p = iz_p * width;

        let r = MomRow {
            bed_r: &bed[row..row + width],
            bed_m: &bed[row_m..row_m + width],
            bed_p: &bed[row_p..row_p + width],
            wh_r: &wave_height[row..row + width],
            fx_r: &force_x[row..row + width],
            fz_r: &force_z[row..row + width],
            set_r: &setup[row..row + width],
            set_m: &setup[row_m..row_m + width],
            set_p: &setup[row_p..row_p + width],
            su_r: &scratch_u[row..row + width],
            su_m: &scratch_u[row_m..row_m + width],
            su_p: &scratch_u[row_p..row_p + width],
            sv_r: &scratch_v[row..row + width],
            sv_m: &scratch_v[row_m..row_m + width],
            sv_p: &scratch_v[row_p..row_p + width],
        };
        let vx_r = &mut vel_x[row..row + width];
        let vz_r = &mut vel_z[row..row + width];

        if !USE_SIMD {
            for ix in 0..width {
                let (u, v) = step_momentum_cell(ix, p, &r);
                vx_r[ix] = u;
                vz_r[ix] = v;
            }
            continue;
        }
        if width == 0 {
            continue;
        }
        let (u0_edge, v0_edge) = step_momentum_cell(0, p, &r);
        vx_r[0] = u0_edge;
        vz_r[0] = v0_edge;

        let mut off = 0;
        while off < simd_len {
            let ix = 1 + off;
            let sh0 = -r.bed_r[ix];
            let sh1 = -r.bed_r[ix + 1];
            let d0 = sh0 + r.set_r[ix];
            let d1 = sh1 + r.set_r[ix + 1];
            let dry0 = sh0 <= MIN_CIRC_DEPTH || d0 <= MIN_CIRC_DEPTH;
            let dry1 = sh1 <= MIN_CIRC_DEPTH || d1 <= MIN_CIRC_DEPTH;

            if dry0 && dry1 {
                vx_r[ix] = 0.0;
                vx_r[ix + 1] = 0.0;
                vz_r[ix] = 0.0;
                vz_r[ix + 1] = 0.0;
            } else if !dry0
                && !dry1
                && -r.bed_r[ix - 1] > MIN_CIRC_DEPTH
                && -r.bed_r[ix + 2] > MIN_CIRC_DEPTH
                && -r.bed_m[ix] > MIN_CIRC_DEPTH
                && -r.bed_m[ix + 1] > MIN_CIRC_DEPTH
                && -r.bed_p[ix] > MIN_CIRC_DEPTH
                && -r.bed_p[ix + 1] > MIN_CIRC_DEPTH
            {
                step_momentum_interior_pair_simd(ix, d0, d1, &c, &r, vx_r, vz_r);
            } else {
                let (ua, va) = step_momentum_cell(ix, p, &r);
                let (ub, vb) = step_momentum_cell(ix + 1, p, &r);
                vx_r[ix] = ua;
                vz_r[ix] = va;
                vx_r[ix + 1] = ub;
                vz_r[ix + 1] = vb;
            }
            off += 2;
        }

        for ix in (1 + simd_len)..width {
            let (u, v) = step_momentum_cell(ix, p, &r);
            vx_r[ix] = u;
            vz_r[ix] = v;
        }
    }
}

/// Advances the 2D wave-averaged shallow-water circulation (`setup`, `vel_x`,
/// `vel_z`) by `dt` seconds using CFL-safe explicit forward-backward updates
/// with semi-implicit quadratic bottom friction and lateral eddy viscosity.
#[allow(clippy::too_many_arguments)]
pub(crate) fn step_circulation<const USE_SIMD: bool>(
    width: usize,
    height: usize,
    cell_size: f64,
    dt: f64,
    bottom_friction: f64,
    max_depth: f64,
    offshore_setdown: f64,
    bed: &[f64],
    wave_height: &[f64],
    force_x: &[f64],
    force_z: &[f64],
    setup: &mut [f64],
    vel_x: &mut [f64],
    vel_z: &mut [f64],
    scratch_u: &mut [f64],
    scratch_v: &mut [f64],
) {
    let c_max = sqrt(GRAVITY * max_depth.max(1.0));
    let dt_cfl = (0.38 * cell_size / c_max.max(1.0)).min(0.05);
    let substeps = (((dt / dt_cfl) + 0.9999) as usize).clamp(1, 16);
    let sub_dt = dt / (substeps as f64);
    let inv_dx = 1.0 / cell_size;
    let mom_params = MomParams {
        width,
        sub_dt,
        inv_dx,
        inv_2dx: 0.5 / cell_size,
        visc_dt: (EDDY_VISCOSITY * sub_dt * inv_dx * inv_dx).min(0.18),
        bottom_friction,
    };

    for _ in 0..substeps {
        step_momentum_substep::<USE_SIMD>(
            height,
            &mom_params,
            bed,
            wave_height,
            force_x,
            force_z,
            setup,
            vel_x,
            vel_z,
            scratch_u,
            scratch_v,
        );
        if USE_SIMD {
            step_continuity_substep(
                width,
                height,
                sub_dt,
                inv_dx,
                offshore_setdown,
                bed,
                vel_x,
                vel_z,
                setup,
            );
        } else {
            step_continuity_substep_scalar(
                width,
                height,
                sub_dt,
                inv_dx,
                offshore_setdown,
                bed,
                vel_x,
                vel_z,
                setup,
            );
        }
    }
}
