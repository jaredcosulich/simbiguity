//! Conservative 2D shallow-water continuity substep (`d(setup)/dt = -div(D * u)`)
//! with gentle free-surface smoothing to suppress Nyquist checkerboarding.

use crate::currents::MIN_CIRC_DEPTH;

/// Single conservative continuity substep `d(setup)/dt = -div(D * u)` with
/// gentle free-surface smoothing to suppress Nyquist checkerboarding.
///
/// Updates `setup` in exact in-place Gauss-Seidel order while hoisting
/// row slices and the all-wet interior branch.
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
    setup: &mut [f64],
) {
    for iz in 0..height {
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

        for ix in 0..width {
            let idx = row + ix;
            let still_h = -bed_r[ix];
            if still_h <= MIN_CIRC_DEPTH {
                setup[idx] = 0.0;
                continue;
            }
            if ix == 0 {
                setup[idx] = offshore_setdown;
                continue;
            }

            let s_c = setup[idx];
            let d_c = (still_h + s_c).max(MIN_CIRC_DEPTH);

            let wet_r = ix + 1 < width && -bed_r[ix + 1] > MIN_CIRC_DEPTH;
            let wet_l = -bed_r[ix - 1] > MIN_CIRC_DEPTH;
            let wet_m = -bed_m[ix] > MIN_CIRC_DEPTH;
            let wet_p = -bed_p[ix] > MIN_CIRC_DEPTH;

            let (div_q, avg_n, cnt) = if wet_r && wet_l && wet_m && wet_p {
                let s_l = setup[idx - 1];
                let s_r = setup[idx + 1];
                let s_m = setup[row_m + ix];
                let s_p = setup[row_p + ix];
                let d_r = (-bed_r[ix + 1] + s_r).max(MIN_CIRC_DEPTH);
                let d_l = (-bed_r[ix - 1] + s_l).max(MIN_CIRC_DEPTH);
                let d_p = (-bed_p[ix] + s_p).max(MIN_CIRC_DEPTH);
                let d_m = (-bed_m[ix] + s_m).max(MIN_CIRC_DEPTH);

                let qx_r = 0.5 * (d_c * vx_r[ix] + d_r * vx_r[ix + 1]);
                let qx_l = 0.5 * (d_l * vx_r[ix - 1] + d_c * vx_r[ix]);
                let qz_p = 0.5 * (d_c * vz_r[ix] + d_p * vz_p[ix]);
                let qz_m = 0.5 * (d_m * vz_m[ix] + d_c * vz_r[ix]);

                let div_q = (qx_r - qx_l + qz_p - qz_m) * inv_dx;
                let avg_n = (((s_c + s_l) + s_r) + s_m) + s_p;
                (div_q, avg_n, 5.0)
            } else {
                let qx_r = if wet_r {
                    let d_r = (-bed_r[ix + 1] + setup[idx + 1]).max(MIN_CIRC_DEPTH);
                    0.5 * (d_c * vx_r[ix] + d_r * vx_r[ix + 1])
                } else {
                    0.0
                };
                let qx_l = if wet_l {
                    let d_l = (-bed_r[ix - 1] + setup[idx - 1]).max(MIN_CIRC_DEPTH);
                    0.5 * (d_l * vx_r[ix - 1] + d_c * vx_r[ix])
                } else {
                    0.0
                };
                let qz_p = if wet_p {
                    let d_p = (-bed_p[ix] + setup[row_p + ix]).max(MIN_CIRC_DEPTH);
                    0.5 * (d_c * vz_r[ix] + d_p * vz_p[ix])
                } else {
                    0.0
                };
                let qz_m = if wet_m {
                    let d_m = (-bed_m[ix] + setup[row_m + ix]).max(MIN_CIRC_DEPTH);
                    0.5 * (d_m * vz_m[ix] + d_c * vz_r[ix])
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
                (div_q, avg_n, cnt)
            };

            let smoothed = s_c * 0.96 + (avg_n / cnt) * 0.04;
            let max_setup = (0.65 * still_h).clamp(0.15, 1.4);
            setup[idx] = (smoothed - sub_dt * div_q).clamp(-0.5 * still_h.min(0.6), max_setup);
        }
    }
}

/// Scalar reference twin of [`step_continuity_substep`].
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
