//! Passive coastal tracer advection (aerated whitewater foam and Rhodamine WT
//! rip-current dye) with positive-preserving upwind transport, diffusion, and
//! exponential decay.

use simbiguity_math::float::exp;

/// First-order positive-preserving upwind advection + gentle decay + source
/// injection for passive coastal tracers (`foam` and `dye`).
#[allow(clippy::too_many_arguments)]
pub(crate) fn advect_tracer(
    width: usize,
    height: usize,
    cell_size: f64,
    dt: f64,
    decay_rate: f64,
    diffusivity: f64,
    stokes_x_scale: f64,
    bed: &[f64],
    vel_x: &[f64],
    vel_z: &[f64],
    wave_height: &[f64],
    source: Option<&[f64]>,
    source_rate: f64,
    field: &mut [f64],
    scratch: &mut [f64],
) {
    scratch.copy_from_slice(field);
    let inv_dx = 1.0 / cell_size;
    let diff_c = (diffusivity * dt * inv_dx * inv_dx).min(0.16);
    let decay = exp(-decay_rate * dt);

    for iz in 0..height {
        let iz_m = if iz == 0 { height - 1 } else { iz - 1 };
        let iz_p = if iz + 1 == height { 0 } else { iz + 1 };
        let row = iz * width;
        let row_m = iz_m * width;
        let row_p = iz_p * width;

        for ix in 0..width {
            let idx = row + ix;
            let still_h = -bed[idx];
            if still_h <= -0.45 {
                // High dry beach above maximum swash reach.
                field[idx] = scratch[idx] * decay;
                continue;
            }
            let c0 = scratch[idx];
            let stokes_x = if still_h > 0.05 {
                stokes_x_scale * wave_height[idx]
            } else {
                0.0
            };
            let ux = vel_x[idx] + stokes_x;
            let uz = vel_z[idx];

            let c_l = if ix > 0 { scratch[idx - 1] } else { 0.0 };
            let c_r = if ix + 1 < width { scratch[idx + 1] } else { c0 };
            let c_m = scratch[row_m + ix];
            let c_p = scratch[row_p + ix];

            let adv_x = if ux >= 0.0 {
                ux * (c0 - c_l) * inv_dx
            } else {
                ux * (c_r - c0) * inv_dx
            };
            let adv_z = if uz >= 0.0 {
                uz * (c0 - c_m) * inv_dx
            } else {
                uz * (c_p - c0) * inv_dx
            };

            let lap = (c_l + c_r + c_m + c_p - 4.0 * c0) * diff_c;
            let src = source.map_or(0.0, |s| s[idx] * source_rate * dt);
            let next = ((c0 - dt * (adv_x + adv_z) + lap) * decay + src).clamp(0.0, 1.5);
            field[idx] = next;
        }
    }
}
