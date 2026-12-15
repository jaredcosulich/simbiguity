//! Coupled suspended powder-snow cloud advection, entrainment from the dense
//! avalanche front, buoyant expansion, turbulent spreading, and particle settling.

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_math::float::{clamp_f64, exp, sqrt};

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

/// Beer-Lambert optical opacity `1 - exp(-κ ρ_p)` in `[0, 1]` for rendering
/// the backlit volumetric powder cloud.
#[inline]
pub fn optical_density(column_density: f64, kappa: f64) -> f64 {
    if column_density <= 0.0 || kappa <= 0.0 {
        return 0.0;
    }
    1.0 - exp(-kappa * column_density)
}

/// Advances the suspended powder-snow cloud by `dt` seconds, driven by dense
/// core velocity and local Froude number `Fr = v / sqrt(g h cos θ)`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn step_powder_cloud(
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
    let inv_dx = 1.0 / dx;
    let diff = (powder_params.diffusivity_m2_s * dt * inv_dx * inv_dx).min(0.22);
    let settle_decay = exp(-powder_params.settling_rate * dt);
    let drag_decay = exp(-0.45 * dt);

    for iz in 0..height {
        let row = iz * width;
        let z_prev = iz.saturating_sub(1);
        let z_next = (iz + 1).min(height - 1);
        for ix in 0..width {
            let idx = row + ix;
            let x_prev = ix.saturating_sub(1);
            let x_next = (ix + 1).min(width - 1);

            // Upwind advection of suspended powder density and cloud height.
            let ux = pvx[idx];
            let uz = pvz[idx];
            let rho_c = rho[idx];
            let ch_c = cloud_h[idx];

            let drho_x = if ux >= 0.0 {
                (rho_c - rho[row + x_prev]) * inv_dx
            } else {
                (rho[row + x_next] - rho_c) * inv_dx
            };
            let drho_z = if uz >= 0.0 {
                (rho_c - rho[z_prev * width + ix]) * inv_dx
            } else {
                (rho[z_next * width + ix] - rho_c) * inv_dx
            };

            let dch_x = if ux >= 0.0 {
                (ch_c - cloud_h[row + x_prev]) * inv_dx
            } else {
                (cloud_h[row + x_next] - ch_c) * inv_dx
            };
            let dch_z = if uz >= 0.0 {
                (ch_c - cloud_h[z_prev * width + ix]) * inv_dx
            } else {
                (cloud_h[z_next * width + ix] - ch_c) * inv_dx
            };

            let lap_rho = rho[row + x_prev]
                + rho[row + x_next]
                + rho[z_prev * width + ix]
                + rho[z_next * width + ix]
                - 4.0 * rho_c;
            let lap_ch = cloud_h[row + x_prev]
                + cloud_h[row + x_next]
                + cloud_h[z_prev * width + ix]
                + cloud_h[z_next * width + ix]
                - 4.0 * ch_c;

            let mut new_rho = (rho_c - dt * (ux * drho_x + uz * drho_z) + diff * lap_rho).max(0.0);
            let mut new_ch = (ch_c - dt * (ux * dch_x + uz * dch_z) + diff * lap_ch).max(0.0);
            let mut new_vx = ux * drag_decay;
            let mut new_vz = uz * drag_decay;

            // Entrainment source from high-speed supercritical dense core.
            let hi = h[idx];
            if voellmy.powder_entrainment > 0.0 && hi > DRY_DEPTH_EPS {
                let vx = qx[idx] / hi;
                let vz = qz[idx] / hi;
                let speed = sqrt(vx * vx + vz * vz);
                let excess = speed - powder_params.suspension_threshold_mps;
                if excess > 0.0 {
                    let wave = sqrt((GRAVITY * hi * cos_theta[idx]).max(1.0e-4));
                    let froude = clamp_f64(speed / wave, 0.0, 5.0);
                    let depth_factor = clamp_f64(hi / 1.5, 0.15, 1.8);
                    let source = voellmy.powder_entrainment
                        * (excess / 12.0)
                        * (0.35 + 0.35 * froude)
                        * depth_factor;
                    new_rho += source * dt;

                    // Buoyant plume billow height scales with Froude number and speed.
                    let target_h = clamp_f64(
                        4.0 + excess * (1.25 + 0.32 * froude),
                        0.0,
                        powder_params.max_height_m,
                    );
                    let grow = 1.0 - exp(-1.6 * dt);
                    if target_h > new_ch {
                        new_ch += (target_h - new_ch) * grow;
                    }

                    // Couple cloud velocity slightly ahead/along dense core velocity.
                    let vel_blend = 1.0 - exp(-2.4 * dt);
                    new_vx += (vx * 1.12 - new_vx) * vel_blend;
                    new_vz += (vz * 1.12 - new_vz) * vel_blend;
                }
            }

            // Particle gravitational settling.
            new_rho *= settle_decay;
            if new_rho < 1.0e-4 {
                new_rho = 0.0;
                new_ch *= exp(-0.9 * dt);
            } else {
                new_ch *= exp(-0.08 * dt);
            }
            if new_ch < 0.05 {
                new_ch = 0.0;
            }

            scratch.next_rho[idx] = new_rho.min(8.0);
            scratch.next_height[idx] = new_ch.min(powder_params.max_height_m);
            scratch.next_vx[idx] = clamp_f64(new_vx, -80.0, 80.0);
            scratch.next_vz[idx] = clamp_f64(new_vz, -80.0, 80.0);
        }
    }

    rho.copy_from_slice(&scratch.next_rho);
    cloud_h.copy_from_slice(&scratch.next_height);
    pvx.copy_from_slice(&scratch.next_vx);
    pvz.copy_from_slice(&scratch.next_vz);
}
