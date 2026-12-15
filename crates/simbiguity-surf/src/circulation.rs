//! Wave-averaged 2D shallow-water circulation solver (wave setup, setdown,
//! longshore drift, and sandbar-gap rip currents).

use simbiguity_math::float::sqrt;

use crate::currents::MIN_CIRC_DEPTH;
use crate::dispersion::GRAVITY;

/// Maximum depth-averaged current speed (`m/s`) for numerical stability.
const MAX_CURRENT_SPEED: f64 = 4.0;

/// Horizontal eddy viscosity (`m²/s`) providing lateral shear mixing across
/// rip-channel and breaker-line jets.
const EDDY_VISCOSITY: f64 = 0.45;

/// Single forward-backward momentum substep with radiation-stress forcing,
/// free-surface pressure gradient, upwind advection, lateral eddy diffusion,
/// and semi-implicit wave-current quadratic bottom drag.
#[allow(clippy::too_many_arguments)]
fn step_momentum_substep(
    width: usize,
    height: usize,
    sub_dt: f64,
    inv_dx: f64,
    inv_2dx: f64,
    visc_dt: f64,
    bottom_friction: f64,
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

    for iz in 0..height {
        let iz_m = if iz == 0 { height - 1 } else { iz - 1 };
        let iz_p = if iz + 1 == height { 0 } else { iz + 1 };
        let row = iz * width;
        let row_m = iz_m * width;
        let row_p = iz_p * width;

        for ix in 0..width {
            let idx = row + ix;
            let still_h = -bed[idx];
            let d = still_h + setup[idx];
            if still_h <= MIN_CIRC_DEPTH || d <= MIN_CIRC_DEPTH {
                vel_x[idx] = 0.0;
                vel_z[idx] = 0.0;
                continue;
            }
            if ix == 0 {
                vel_x[idx] = scratch_u[row + 1] * 0.96;
                vel_z[idx] = scratch_v[row + 1] * 0.96;
                continue;
            }

            let wet_r = ix + 1 < width && -bed[idx + 1] > MIN_CIRC_DEPTH;
            let wet_l = -bed[idx - 1] > MIN_CIRC_DEPTH;
            let wet_m = -bed[row_m + ix] > MIN_CIRC_DEPTH;
            let wet_p = -bed[row_p + ix] > MIN_CIRC_DEPTH;

            let deta_dx = if wet_r && wet_l {
                (setup[idx + 1] - setup[idx - 1]) * inv_2dx
            } else if wet_l {
                (setup[idx] - setup[idx - 1]) * inv_dx
            } else if wet_r {
                (setup[idx + 1] - setup[idx]) * inv_dx
            } else {
                0.0
            };

            let deta_dz = if wet_p && wet_m {
                (setup[row_p + ix] - setup[row_m + ix]) * inv_2dx
            } else if wet_m {
                (setup[idx] - setup[row_m + ix]) * inv_dx
            } else if wet_p {
                (setup[row_p + ix] - setup[idx]) * inv_dx
            } else {
                0.0
            };

            let u0 = scratch_u[idx];
            let v0 = scratch_v[idx];

            let du_dx = if u0 >= 0.0 && wet_l {
                (u0 - scratch_u[idx - 1]) * inv_dx
            } else if u0 < 0.0 && wet_r {
                (scratch_u[idx + 1] - u0) * inv_dx
            } else {
                0.0
            };
            let dv_dx = if u0 >= 0.0 && wet_l {
                (v0 - scratch_v[idx - 1]) * inv_dx
            } else if u0 < 0.0 && wet_r {
                (scratch_v[idx + 1] - v0) * inv_dx
            } else {
                0.0
            };
            let du_dz = if v0 >= 0.0 && wet_m {
                (u0 - scratch_u[row_m + ix]) * inv_dx
            } else if v0 < 0.0 && wet_p {
                (scratch_u[row_p + ix] - u0) * inv_dx
            } else {
                0.0
            };
            let dv_dz = if v0 >= 0.0 && wet_m {
                (v0 - scratch_v[row_m + ix]) * inv_dx
            } else if v0 < 0.0 && wet_p {
                (scratch_v[row_p + ix] - v0) * inv_dx
            } else {
                0.0
            };

            let lap_u = (if wet_l { scratch_u[idx - 1] } else { 0.0 }
                + if wet_r { scratch_u[idx + 1] } else { 0.0 }
                + if wet_m { scratch_u[row_m + ix] } else { u0 }
                + if wet_p { scratch_u[row_p + ix] } else { u0 }
                - 4.0 * u0)
                * visc_dt;
            let lap_v = (if wet_l { scratch_v[idx - 1] } else { 0.0 }
                + if wet_r { scratch_v[idx + 1] } else { 0.0 }
                + if wet_m { scratch_v[row_m + ix] } else { v0 }
                + if wet_p { scratch_v[row_p + ix] } else { v0 }
                - 4.0 * v0)
                * visc_dt;

            let ax = force_x[idx] - GRAVITY * deta_dx - u0 * du_dx - v0 * du_dz;
            let az = force_z[idx] - GRAVITY * deta_dz - u0 * dv_dx - v0 * dv_dz;

            let u_orb = 0.22 * wave_height[idx] * sqrt(GRAVITY / d.max(0.25));
            let speed_eff = sqrt(u0 * u0 + v0 * v0 + u_orb * u_orb) + 0.05;
            let drag = bottom_friction * speed_eff / d.max(0.25);
            let denom = 1.0 + sub_dt * drag;

            let mut u_new = (u0 + sub_dt * ax + lap_u) / denom;
            let mut v_new = (v0 + sub_dt * az + lap_v) / denom;

            if !wet_r && u_new > 0.0 {
                u_new = 0.0;
            }
            let mag2 = u_new * u_new + v_new * v_new;
            if mag2 > MAX_CURRENT_SPEED * MAX_CURRENT_SPEED {
                let s = MAX_CURRENT_SPEED / sqrt(mag2);
                u_new *= s;
                v_new *= s;
            }

            vel_x[idx] = u_new;
            vel_z[idx] = v_new;
        }
    }
}

/// Single conservative continuity substep `d(setup)/dt = -div(D * u)` with
/// gentle free-surface smoothing to suppress Nyquist checkerboarding.
#[allow(clippy::too_many_arguments)]
fn step_continuity_substep(
    width: usize,
    height: usize,
    sub_dt: f64,
    inv_dx: f64,
    offshore_setdown: f64,
    bed: &[f64],
    vel_x: &[f64],
    vel_z: &[f64],
    setup: &mut [f64],
) {
    for iz in 0..height {
        let iz_m = if iz == 0 { height - 1 } else { iz - 1 };
        let iz_p = if iz + 1 == height { 0 } else { iz + 1 };
        let row = iz * width;
        let row_m = iz_m * width;
        let row_p = iz_p * width;

        for ix in 0..width {
            let idx = row + ix;
            let still_h = -bed[idx];
            if still_h <= MIN_CIRC_DEPTH {
                setup[idx] = 0.0;
                continue;
            }
            if ix == 0 {
                setup[idx] = offshore_setdown;
                continue;
            }

            let d_c = (still_h + setup[idx]).max(MIN_CIRC_DEPTH);

            let qx_r = if ix + 1 < width && -bed[idx + 1] > MIN_CIRC_DEPTH {
                let d_r = (-bed[idx + 1] + setup[idx + 1]).max(MIN_CIRC_DEPTH);
                0.5 * (d_c * vel_x[idx] + d_r * vel_x[idx + 1])
            } else {
                0.0
            };
            let qx_l = if -bed[idx - 1] > MIN_CIRC_DEPTH {
                let d_l = (-bed[idx - 1] + setup[idx - 1]).max(MIN_CIRC_DEPTH);
                0.5 * (d_l * vel_x[idx - 1] + d_c * vel_x[idx])
            } else {
                0.0
            };
            let qz_p = if -bed[row_p + ix] > MIN_CIRC_DEPTH {
                let d_p = (-bed[row_p + ix] + setup[row_p + ix]).max(MIN_CIRC_DEPTH);
                0.5 * (d_c * vel_z[idx] + d_p * vel_z[row_p + ix])
            } else {
                0.0
            };
            let qz_m = if -bed[row_m + ix] > MIN_CIRC_DEPTH {
                let d_m = (-bed[row_m + ix] + setup[row_m + ix]).max(MIN_CIRC_DEPTH);
                0.5 * (d_m * vel_z[row_m + ix] + d_c * vel_z[idx])
            } else {
                0.0
            };

            let div_q = (qx_r - qx_l + qz_p - qz_m) * inv_dx;
            let mut avg_n = setup[idx];
            let mut cnt = 1.0;
            if ix > 0 && -bed[idx - 1] > MIN_CIRC_DEPTH {
                avg_n += setup[idx - 1];
                cnt += 1.0;
            }
            if ix + 1 < width && -bed[idx + 1] > MIN_CIRC_DEPTH {
                avg_n += setup[idx + 1];
                cnt += 1.0;
            }
            if -bed[row_m + ix] > MIN_CIRC_DEPTH {
                avg_n += setup[row_m + ix];
                cnt += 1.0;
            }
            if -bed[row_p + ix] > MIN_CIRC_DEPTH {
                avg_n += setup[row_p + ix];
                cnt += 1.0;
            }
            let smoothed = setup[idx] * 0.96 + (avg_n / cnt) * 0.04;
            let max_setup = (0.65 * still_h).clamp(0.15, 1.4);
            setup[idx] = (smoothed - sub_dt * div_q).clamp(-0.5 * still_h.min(0.6), max_setup);
        }
    }
}

/// Advances the 2D wave-averaged shallow-water circulation (`setup`, `vel_x`,
/// `vel_z`) by `dt` seconds using CFL-safe explicit forward-backward updates
/// with semi-implicit quadratic bottom friction and lateral eddy viscosity.
#[allow(clippy::too_many_arguments)]
pub(crate) fn step_circulation(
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
    let inv_2dx = 0.5 / cell_size;
    let visc_dt = (EDDY_VISCOSITY * sub_dt * inv_dx * inv_dx).min(0.18);

    for _ in 0..substeps {
        step_momentum_substep(
            width,
            height,
            sub_dt,
            inv_dx,
            inv_2dx,
            visc_dt,
            bottom_friction,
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
    }
}
