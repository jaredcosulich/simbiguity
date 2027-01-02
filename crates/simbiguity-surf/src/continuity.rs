//! Conservative 2D shallow-water continuity substep (`d(setup)/dt = -div(D * u)`)
//! with gentle free-surface smoothing to suppress Nyquist checkerboarding.

use simbiguity_math::float::sqrt;

use crate::currents::MIN_CIRC_DEPTH;
use crate::dispersion::GRAVITY;

/// Upper bound (`m`) on wave set-up elevation for numerical stability without
/// artificially clipping shallow shoreline set-up.
const MAX_SETUP: f64 = 1.4;

/// Advances the offshore boundary cell (`ix = 0`) using a Flather outgoing
/// long-wave radiation condition toward `offshore_setdown`.
#[cfg_attr(not(target_arch = "wasm32"), inline(always))]
#[cfg_attr(target_arch = "wasm32", inline(never))]
#[allow(clippy::too_many_arguments)]
fn flather_offshore_setup(
    still_h: f64,
    bed_1: f64,
    s0: f64,
    s1: f64,
    u0: f64,
    u1: f64,
    sub_dt: f64,
    inv_dx: f64,
    offshore_setdown: f64,
) -> f64 {
    if still_h <= MIN_CIRC_DEPTH {
        return 0.0;
    }
    let d_c = (still_h + s0).max(MIN_CIRC_DEPTH);
    let qx_r = if -bed_1 > MIN_CIRC_DEPTH {
        let d_r = (-bed_1 + s1).max(MIN_CIRC_DEPTH);
        0.5 * (d_c * u0 + d_r * u1)
    } else {
        0.0
    };
    let u_l = -sqrt(GRAVITY / d_c.max(0.25)) * (s0 - offshore_setdown);
    let qx_l = d_c * u_l;
    let min_s = -0.5 * still_h.min(0.6);
    (s0 - sub_dt * (qx_r - qx_l) * inv_dx).clamp(min_s, MAX_SETUP)
}

/// Updates a single wet/boundary cell (`ix >= 1`) in exact Gauss-Seidel order
/// with zero-flux dry walls and 4% wet-neighbor smoothing.
#[inline(always)]
#[allow(clippy::too_many_arguments)]
fn step_continuity_cell(
    width: usize,
    ix: usize,
    row: usize,
    row_m: usize,
    row_p: usize,
    sub_dt: f64,
    inv_dx: f64,
    bed: &[f64],
    vel_x: &[f64],
    vel_z: &[f64],
    setup: &mut [f64],
) {
    let idx = row + ix;
    let still_h = -bed[idx];
    if still_h <= MIN_CIRC_DEPTH {
        setup[idx] = 0.0;
        return;
    }
    let s_c = setup[idx];
    let d_c = (still_h + s_c).max(MIN_CIRC_DEPTH);

    let wet_r = ix + 1 < width && -bed[idx + 1] > MIN_CIRC_DEPTH;
    let wet_l = -bed[idx - 1] > MIN_CIRC_DEPTH;
    let wet_m = -bed[row_m + ix] > MIN_CIRC_DEPTH;
    let wet_p = -bed[row_p + ix] > MIN_CIRC_DEPTH;

    let qx_r = if wet_r {
        let d_r = (-bed[idx + 1] + setup[idx + 1]).max(MIN_CIRC_DEPTH);
        0.5 * (d_c * vel_x[idx] + d_r * vel_x[idx + 1])
    } else {
        0.0
    };
    let qx_l = if wet_l {
        let d_l = (-bed[idx - 1] + setup[idx - 1]).max(MIN_CIRC_DEPTH);
        0.5 * (d_l * vel_x[idx - 1] + d_c * vel_x[idx])
    } else {
        0.0
    };
    let qz_p = if wet_p {
        let d_p = (-bed[row_p + ix] + setup[row_p + ix]).max(MIN_CIRC_DEPTH);
        0.5 * (d_c * vel_z[idx] + d_p * vel_z[row_p + ix])
    } else {
        0.0
    };
    let qz_m = if wet_m {
        let d_m = (-bed[row_m + ix] + setup[row_m + ix]).max(MIN_CIRC_DEPTH);
        0.5 * (d_m * vel_z[row_m + ix] + d_c * vel_z[idx])
    } else {
        0.0
    };

    let div_q = (qx_r - qx_l + qz_p - qz_m) * inv_dx;
    let mut avg_n = s_c;
    let mut cnt = 1.0;
    if wet_l {
        avg_n += setup[idx - 1];
        cnt += 1.0;
    }
    if wet_r {
        avg_n += setup[idx + 1];
        cnt += 1.0;
    }
    if wet_m {
        avg_n += setup[row_m + ix];
        cnt += 1.0;
    }
    if wet_p {
        avg_n += setup[row_p + ix];
        cnt += 1.0;
    }
    let smoothed = s_c * 0.96 + (avg_n / cnt) * 0.04;
    setup[idx] = (smoothed - sub_dt * div_q).clamp(-0.5 * still_h.min(0.6), MAX_SETUP);
}

#[cfg(not(target_arch = "wasm32"))]
#[inline(always)]
#[allow(clippy::too_many_arguments)]
fn step_continuity_interior_row(
    ie: usize,
    sub_dt: f64,
    inv_dx: f64,
    bed_r: &[f64],
    bed_m: &[f64],
    bed_p: &[f64],
    vx_r: &[f64],
    vz_r: &[f64],
    vz_m: &[f64],
    vz_p: &[f64],
    setup_m: &[f64],
    setup_p: &[f64],
    setup_r: &mut [f64],
) {
    #[cfg(not(target_arch = "wasm32"))]
    let n = ie + 1;
    #[cfg(not(target_arch = "wasm32"))]
    if bed_r.len() < n
        || bed_m.len() < n
        || bed_p.len() < n
        || vx_r.len() < n
        || vz_r.len() < n
        || vz_m.len() < n
        || vz_p.len() < n
        || setup_m.len() < n
        || setup_p.len() < n
        || setup_r.len() < n
    {
        return;
    }
    #[cfg(not(target_arch = "wasm32"))]
    let (bed_r, bed_m, bed_p, vx_r, vz_r, vz_m, vz_p, setup_m, setup_p, setup_r) = (
        &bed_r[..n],
        &bed_m[..n],
        &bed_p[..n],
        &vx_r[..n],
        &vz_r[..n],
        &vz_m[..n],
        &vz_p[..n],
        &setup_m[..n],
        &setup_p[..n],
        &mut setup_r[..n],
    );

    let mut s_l = setup_r[0];
    let mut d_l_vx = (-bed_r[0] + s_l).max(MIN_CIRC_DEPTH) * vx_r[0];
    let mut s_c = setup_r[1];
    let mut d_c = (-bed_r[1] + s_c).max(MIN_CIRC_DEPTH);
    let mut d_c_vx = d_c * vx_r[1];

    for ix in 1..ie {
        let ix1 = ix + 1;
        let still_h = -bed_r[ix];
        let s_r = setup_r[ix1];
        let s_m = setup_m[ix];
        let s_p = setup_p[ix];
        let d_r = (-bed_r[ix1] + s_r).max(MIN_CIRC_DEPTH);
        let d_p = (-bed_p[ix] + s_p).max(MIN_CIRC_DEPTH);
        let d_m = (-bed_m[ix] + s_m).max(MIN_CIRC_DEPTH);
        let d_r_vx = d_r * vx_r[ix1];
        let d_c_vz = d_c * vz_r[ix];

        let qx_r = 0.5 * (d_c_vx + d_r_vx);
        let qx_l = 0.5 * (d_l_vx + d_c_vx);
        let qz_p = 0.5 * (d_c_vz + d_p * vz_p[ix]);
        let qz_m = 0.5 * (d_m * vz_m[ix] + d_c_vz);

        let div_q = (qx_r - qx_l + qz_p - qz_m) * inv_dx;
        let avg_n = (((s_c + s_l) + s_r) + s_m) + s_p;
        let smoothed = s_c * 0.96 + (avg_n / 5.0) * 0.04;
        let min_s = -0.5 * still_h.min(0.6);
        let s_new = (smoothed - sub_dt * div_q).max(min_s).min(MAX_SETUP);
        setup_r[ix] = s_new;

        s_l = s_new;
        d_l_vx = (still_h + s_new).max(MIN_CIRC_DEPTH) * vx_r[ix];
        s_c = s_r;
        d_c = d_r;
        d_c_vx = d_r_vx;
    }
}

/// Single conservative continuity substep `d(setup)/dt = -div(D * u)` with
/// gentle free-surface smoothing to suppress Nyquist checkerboarding.
///
/// Updates `setup` in exact in-place Gauss-Seidel order while hoisting
/// row slices and the all-wet interior branch.
#[cfg(not(target_arch = "wasm32"))]
#[inline(never)]
#[allow(clippy::too_many_arguments)]
pub(crate) fn step_continuity_substep(
    width: usize,
    height: usize,
    sub_dt: f64,
    inv_dx: f64,
    offshore_setdown: f64,
    bed: &[f64],
    vel_x: &[f64],
    vel_z: &[f64],
    row_bounds: &[u32],
    setup: &mut [f64],
) {
    if width == 0 {
        return;
    }
    for (iz, &packed) in row_bounds.iter().enumerate().take(height) {
        let we = (packed & 0xffff) as usize;
        if we == 0 {
            continue;
        }
        let iz_m = if iz == 0 { height - 1 } else { iz - 1 };
        let iz_p = if iz + 1 == height { 0 } else { iz + 1 };
        let row = iz * width;
        let row_m = iz_m * width;
        let row_p = iz_p * width;

        let bed_r = &bed[row..row + width];
        let bed_m = &bed[row_m..row_m + width];
        let bed_p = &bed[row_p..row_p + width];
        let vx_r = &vel_x[row..row + width];
        let vz_r = &vel_z[row..row + width];
        let vz_m = &vel_z[row_m..row_m + width];
        let vz_p = &vel_z[row_p..row_p + width];

        setup[row] = flather_offshore_setup(
            -bed_r[0],
            bed_r[1],
            setup[row],
            setup[row + 1],
            vx_r[0],
            vx_r[1],
            sub_dt,
            inv_dx,
            offshore_setdown,
        );

        let ie = ((packed >> 16) as usize).min(we);
        let tail_start = if ie > 1 && iz > 0 && iz + 1 < height {
            let (before, rest) = setup.split_at_mut(row);
            let (setup_r, after) = rest.split_at_mut(width);
            let setup_m = &before[row_m..row_m + width];
            let setup_p = &after[..width];
            step_continuity_interior_row(
                ie, sub_dt, inv_dx, bed_r, bed_m, bed_p, vx_r, vz_r, vz_m, vz_p, setup_m, setup_p,
                setup_r,
            );
            ie
        } else {
            1
        };

        for ix in tail_start..we {
            step_continuity_cell(
                width, ix, row, row_m, row_p, sub_dt, inv_dx, bed, vel_x, vel_z, setup,
            );
        }
    }
}

/// Scalar reference twin of [`step_continuity_substep`].
#[inline(never)]
#[allow(clippy::too_many_arguments)]
pub(crate) fn step_continuity_substep_scalar(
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
                setup[idx] = flather_offshore_setup(
                    still_h,
                    bed[idx + 1],
                    setup[idx],
                    setup[idx + 1],
                    vel_x[idx],
                    vel_x[idx + 1],
                    sub_dt,
                    inv_dx,
                    offshore_setdown,
                );
                continue;
            }
            step_continuity_cell(
                width, ix, row, row_m, row_p, sub_dt, inv_dx, bed, vel_x, vel_z, setup,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Verifies `flather_offshore_setup` holds equilibrium at `offshore_setdown`,
    /// drains excess setup seaward, restores deficit setup, and zeroes dry cells.
    #[test]
    fn flather_offshore_setup_radiates_excess_and_preserves_equilibrium() {
        let sd = -0.02;
        // Dry cell returns 0.0.
        assert_eq!(
            flather_offshore_setup(0.05, -2.0, 0.1, 0.1, 0.0, 0.0, 0.02, 0.8, sd),
            0.0
        );
        // Equilibrium at offshore_setdown with zero velocity stays unchanged.
        let eq = flather_offshore_setup(4.0, -3.9, sd, sd, 0.0, 0.0, 0.02, 0.8, sd);
        assert!((eq - sd).abs() < 1e-12);
        // Positive excess above setdown radiates outward, lowering setup toward setdown.
        let drained = flather_offshore_setup(4.0, -3.9, 0.12, 0.12, 0.0, 0.0, 0.02, 0.8, sd);
        assert!(drained < 0.12 && drained > sd);
        // Deficit below setdown relaxes upward toward setdown.
        let filled = flather_offshore_setup(4.0, -3.9, -0.15, -0.15, 0.0, 0.0, 0.02, 0.8, sd);
        assert!(filled > -0.15 && filled < sd);
        // Extreme positive flux clamps cleanly to MAX_SETUP.
        let clamped = flather_offshore_setup(4.0, -3.9, 1.39, 1.39, -3.0, -3.0, 0.1, 1.0, sd);
        assert_eq!(clamped, MAX_SETUP);
    }

    /// Verifies `step_continuity_cell` zeroes dry cells, applies conservative
    /// flux divergence on wet cells, and preserves bit-exact parity between
    /// `step_continuity_substep` and `step_continuity_substep_scalar`.
    #[test]
    fn continuity_cell_and_substep_match_scalar_bit_for_bit() {
        let w = 6;
        let h = 4;
        let mut bed = alloc::vec![-2.0; w * h];
        let mut setup_fast = alloc::vec![0.04; w * h];
        for iz in 0..h {
            bed[iz * w + 5] = 0.2;
            setup_fast[iz * w + 5] = 0.0;
        }
        let vel_x = alloc::vec![0.15; w * h];
        let vel_z = alloc::vec![-0.05; w * h];
        let mut setup_scalar = setup_fast.clone();
        let row_bounds = alloc::vec![(5u32) | (4u32 << 16); h];

        step_continuity_substep(
            w,
            h,
            0.02,
            0.8,
            -0.01,
            &bed,
            &vel_x,
            &vel_z,
            &row_bounds,
            &mut setup_fast,
        );
        step_continuity_substep_scalar(
            w,
            h,
            0.02,
            0.8,
            -0.01,
            &bed,
            &vel_x,
            &vel_z,
            &mut setup_scalar,
        );

        for i in 0..(w * h) {
            assert_eq!(setup_fast[i].to_bits(), setup_scalar[i].to_bits());
        }
        // Converging flux against the dry shoreline wall raises setup at ix = 4.
        assert!(setup_scalar[4] > 0.04);
        // `step_continuity_cell` directly zeroes a dry cell even if seeded non-zero.
        setup_scalar[5] = 0.25;
        step_continuity_cell(
            w,
            5,
            0,
            (h - 1) * w,
            w,
            0.02,
            0.8,
            &bed,
            &vel_x,
            &vel_z,
            &mut setup_scalar,
        );
        assert_eq!(setup_scalar[5], 0.0);
    }
}
