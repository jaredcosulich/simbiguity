//! Wave-averaged 2D shallow-water circulation solver (wave setup, setdown,
//! longshore drift, and sandbar-gap rip currents).

use simbiguity_math::float::sqrt;

#[cfg(not(target_arch = "wasm32"))]
use crate::continuity::step_continuity_substep;
use crate::continuity::step_continuity_substep_scalar;
#[cfg(target_arch = "wasm32")]
use crate::currents::MIN_CIRC_DEPTH;
use crate::dispersion::GRAVITY;
#[cfg(not(target_arch = "wasm32"))]
use crate::momentum_kernels::step_momentum_interior_row;
#[cfg(target_arch = "wasm32")]
use crate::momentum_kernels::step_momentum_pair_simd_wasm;
use crate::momentum_kernels::{step_momentum_cell, MomParams, MomRow, MomSimdConsts};

/// Horizontal eddy viscosity (`m²/s`) providing lateral shear mixing across
/// rip-channel and breaker-line jets.
const EDDY_VISCOSITY: f64 = 0.45;

/// Single forward-backward momentum substep reading `(in_u, in_v)` and writing
/// `(out_u, out_v)` without copying dry columns or re-checking static interior
/// bed-neighbor masks.
#[inline(never)]
#[allow(clippy::too_many_arguments)]
fn step_momentum_substep<const USE_SIMD: bool>(
    height: usize,
    p: &MomParams,
    bed: &[f64],
    wave_height: &[f64],
    force_x: &[f64],
    force_z: &[f64],
    setup: &[f64],
    #[cfg(not(target_arch = "wasm32"))] row_bounds: &[u32],
    in_u: &[f64],
    in_v: &[f64],
    out_u: &mut [f64],
    out_v: &mut [f64],
) {
    let c = MomSimdConsts::from_params(p);
    let width = p.width;
    if width == 0 {
        return;
    }

    #[allow(clippy::needless_range_loop)]
    for iz in 0..height {
        #[cfg(not(target_arch = "wasm32"))]
        let packed = row_bounds[iz];
        #[cfg(not(target_arch = "wasm32"))]
        let we = (packed & 0xffff) as usize;
        #[cfg(target_arch = "wasm32")]
        let we = width;
        if we == 0 {
            continue;
        }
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
            su_r: &in_u[row..row + width],
            su_m: &in_u[row_m..row_m + width],
            su_p: &in_u[row_p..row_p + width],
            sv_r: &in_v[row..row + width],
            sv_m: &in_v[row_m..row_m + width],
            sv_p: &in_v[row_p..row_p + width],
        };
        let vx_r = &mut out_u[row..row + width];
        let vz_r = &mut out_v[row..row + width];

        if !USE_SIMD {
            for ix in 0..we {
                let (u, v) = step_momentum_cell(ix, p, &r);
                vx_r[ix] = u;
                vz_r[ix] = v;
            }
            continue;
        }

        let (u0_edge, v0_edge) = step_momentum_cell(0, p, &r);
        vx_r[0] = u0_edge;
        vz_r[0] = v0_edge;

        #[cfg(not(target_arch = "wasm32"))]
        let mut ix = {
            let ie = ((packed >> 16) as usize).min(we);
            let int_pair_end = if ie > 1 { 1 + ((ie - 1) & !1) } else { 1 };
            if int_pair_end >= 3 {
                step_momentum_interior_row(int_pair_end, p, &c, &r, vx_r, vz_r);
            }
            int_pair_end
        };
        #[cfg(target_arch = "wasm32")]
        let mut ix = {
            let mut k = 1usize;
            while k + 2 < width {
                let sh0 = -r.bed_r[k];
                let sh1 = -r.bed_r[k + 1];
                let d0 = sh0 + r.set_r[k];
                let d1 = sh1 + r.set_r[k + 1];
                if sh0 > MIN_CIRC_DEPTH
                    && sh1 > MIN_CIRC_DEPTH
                    && d0 > MIN_CIRC_DEPTH
                    && d1 > MIN_CIRC_DEPTH
                    && -r.bed_r[k - 1] > MIN_CIRC_DEPTH
                    && -r.bed_r[k + 2] > MIN_CIRC_DEPTH
                    && -r.bed_m[k] > MIN_CIRC_DEPTH
                    && -r.bed_m[k + 1] > MIN_CIRC_DEPTH
                    && -r.bed_p[k] > MIN_CIRC_DEPTH
                    && -r.bed_p[k + 1] > MIN_CIRC_DEPTH
                {
                    step_momentum_pair_simd_wasm(k, d0, d1, &c, &r, vx_r, vz_r);
                } else {
                    let (ua, va) = step_momentum_cell(k, p, &r);
                    let (ub, vb) = step_momentum_cell(k + 1, p, &r);
                    vx_r[k] = ua;
                    vz_r[k] = va;
                    vx_r[k + 1] = ub;
                    vz_r[k + 1] = vb;
                }
                k += 2;
            }
            k
        };

        while ix < we {
            let (u, v) = step_momentum_cell(ix, p, &r);
            vx_r[ix] = u;
            vz_r[ix] = v;
            ix += 1;
        }
    }
}

/// Advances the 2D wave-averaged shallow-water circulation (`setup`, `vel_x`,
/// `vel_z`) by `dt` seconds using CFL-safe explicit forward-backward updates
/// with semi-implicit quadratic bottom friction and lateral eddy viscosity.
#[inline(never)]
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
    #[cfg(not(target_arch = "wasm32"))] row_bounds: &[u32],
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
        offshore_setdown,
    };

    #[cfg(not(target_arch = "wasm32"))]
    for (iz, &packed) in row_bounds.iter().enumerate().take(height) {
        let we = (packed & 0xffff) as usize;
        if we < width {
            let row = iz * width;
            setup[row + we..row + width].fill(0.0);
            vel_x[row + we..row + width].fill(0.0);
            vel_z[row + we..row + width].fill(0.0);
            scratch_u[row + we..row + width].fill(0.0);
            scratch_v[row + we..row + width].fill(0.0);
        }
    }

    for sub in 0..substeps {
        let (in_u, in_v, out_u, out_v): (&[f64], &[f64], &mut [f64], &mut [f64]) = if (sub & 1) == 0
        {
            (&*vel_x, &*vel_z, &mut *scratch_u, &mut *scratch_v)
        } else {
            (&*scratch_u, &*scratch_v, &mut *vel_x, &mut *vel_z)
        };
        step_momentum_substep::<USE_SIMD>(
            height,
            &mom_params,
            bed,
            wave_height,
            force_x,
            force_z,
            setup,
            #[cfg(not(target_arch = "wasm32"))]
            row_bounds,
            in_u,
            in_v,
            out_u,
            out_v,
        );
        #[cfg(not(target_arch = "wasm32"))]
        if USE_SIMD {
            step_continuity_substep(
                width,
                height,
                sub_dt,
                inv_dx,
                offshore_setdown,
                bed,
                out_u,
                out_v,
                row_bounds,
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
                out_u,
                out_v,
                setup,
            );
        }
        #[cfg(target_arch = "wasm32")]
        step_continuity_substep_scalar(
            width,
            height,
            sub_dt,
            inv_dx,
            offshore_setdown,
            bed,
            out_u,
            out_v,
            setup,
        );
    }
    if (substeps & 1) == 1 {
        vel_x.copy_from_slice(scratch_u);
        vel_z.copy_from_slice(scratch_v);
    }
}
