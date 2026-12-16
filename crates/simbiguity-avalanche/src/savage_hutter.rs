//! Savage-Hutter Rankine active/passive earth pressure, terrain slope
//! geometry, positivity-preserving HLL shallow granular flux solver, and basal
//! snowpack entrainment.

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_math::float::{clamp_f64, cos, sqrt};

use crate::flux::{apply_donor_positivity_scaling, compute_x_fluxes, compute_z_fluxes};
use crate::voellmy::{apply_voellmy_friction, VoellmyParams, DRY_DEPTH_EPS, GRAVITY};

pub use crate::flux::hll_flux_1d;

/// Domain boundary behavior for the shallow granular grid.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Boundary {
    /// Zero normal flux on all four domain edges (strictly conserves mass).
    Closed,
    /// Free outflow across all four domain edges.
    Open,
    /// Periodic wrap along `x` and closed walls along `z` (for infinite uniform chute tests).
    PeriodicX,
}

/// Precomputed per-cell terrain slope geometry (`cos θ` and bed-parallel gravity).
#[derive(Debug, Clone, PartialEq)]
pub struct BedGeometry {
    /// Cosine of local terrain slope angle `cos(θ) = 1 / sqrt(1 + |∇b|²)`.
    pub cos_theta: Vec<f64>,
    /// Bed-parallel gravitational acceleration component along `x` (`-g b_x cos θ`).
    pub gx: Vec<f64>,
    /// Bed-parallel gravitational acceleration component along `z` (`-g b_z cos θ`).
    pub gz: Vec<f64>,
}

/// Scratch buffers reused across steps so `step()` performs zero allocations.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct SolverScratch {
    pub(crate) k_earth: Vec<f64>,
    pub(crate) fx_h: Vec<f64>,
    pub(crate) fx_qx: Vec<f64>,
    pub(crate) fx_qz: Vec<f64>,
    pub(crate) fz_h: Vec<f64>,
    pub(crate) fz_qx: Vec<f64>,
    pub(crate) fz_qz: Vec<f64>,
    pub(crate) alpha: Vec<f64>,
    pub(crate) next_h: Vec<f64>,
    pub(crate) next_qx: Vec<f64>,
    pub(crate) next_qz: Vec<f64>,
}

impl SolverScratch {
    pub(crate) fn new(width: usize, height: usize) -> Self {
        let n = width * height;
        let x_faces = (width + 1) * height;
        let z_faces = width * (height + 1);
        Self {
            k_earth: vec![1.0; n],
            fx_h: vec![0.0; x_faces],
            fx_qx: vec![0.0; x_faces],
            fx_qz: vec![0.0; x_faces],
            fz_h: vec![0.0; z_faces],
            fz_qx: vec![0.0; z_faces],
            fz_qz: vec![0.0; z_faces],
            alpha: vec![1.0; n],
            next_h: vec![0.0; n],
            next_qx: vec![0.0; n],
            next_qz: vec![0.0; n],
        }
    }
}

/// Computes Rankine active/passive earth-pressure coefficient `K` from internal
/// friction angle `phi_rad`, basal friction angle `delta_rad`, and horizontal
/// velocity divergence `div_u` (`s⁻¹`).
///
/// - `div_u > 0` (extensional spreading): approaches `K_act <= 1.0`.
/// - `div_u < 0` (compressional piling): approaches `K_pass >= 1.0`.
/// - `phi_rad == 0` (inviscid hydrostatic limit): returns `1.0`.
#[inline]
pub fn rankine_earth_pressure(phi_rad: f64, delta_rad: f64, div_u: f64) -> f64 {
    if phi_rad <= 1.0e-6 {
        return 1.0;
    }
    let phi = clamp_f64(phi_rad, 0.0, 1.05);
    let delta = clamp_f64(delta_rad, 0.0, (phi - 0.005).max(0.0));
    let c_phi = cos(phi);
    let c_delta = cos(delta).max(1.0e-6);
    let ratio = c_phi / c_delta;
    let disc = sqrt((1.0 - ratio * ratio).max(0.0));
    let inv_c2 = 2.0 / (c_phi * c_phi);
    let k_act = clamp_f64(inv_c2 * (1.0 - disc) - 1.0, 0.2, 1.0);
    let k_pass = clamp_f64(inv_c2 * (1.0 + disc) - 1.0, 1.0, 4.0);

    // Smooth switch between passive (div_u < 0) and active (div_u > 0).
    let eps = 0.05;
    let w_act = 0.5 * (1.0 + div_u / sqrt(div_u * div_u + eps * eps));
    k_pass + (k_act - k_pass) * w_act
}

/// Precomputes local terrain slope cosine and bed-parallel gravity accelerations.
pub fn compute_bed_geometry(bed: &[f64], width: usize, height: usize, dx: f64) -> BedGeometry {
    let n = width * height;
    let mut cos_theta = vec![1.0; n];
    let mut gx = vec![0.0; n];
    let mut gz = vec![0.0; n];
    let inv_dx = 1.0 / dx;

    for iz in 0..height {
        let row = iz * width;
        for ix in 0..width {
            let bx = if ix == 0 {
                (bed[row + 1] - bed[row]) * inv_dx
            } else if ix + 1 == width {
                (bed[row + ix] - bed[row + ix - 1]) * inv_dx
            } else {
                (bed[row + ix + 1] - bed[row + ix - 1]) * (0.5 * inv_dx)
            };

            let bz = if iz == 0 {
                (bed[row + width + ix] - bed[row + ix]) * inv_dx
            } else if iz + 1 == height {
                (bed[row + ix] - bed[row - width + ix]) * inv_dx
            } else {
                (bed[row + width + ix] - bed[row - width + ix]) * (0.5 * inv_dx)
            };

            let c = 1.0 / sqrt(1.0 + bx * bx + bz * bz);
            let idx = row + ix;
            cos_theta[idx] = c;
            gx[idx] = -GRAVITY * bx * c;
            gz[idx] = -GRAVITY * bz * c;
        }
    }

    BedGeometry { cos_theta, gx, gz }
}

/// Computes the maximum wave + flow speed across the grid for CFL sub-stepping.
pub(crate) fn max_wave_speed(
    h: &[f64],
    qx: &[f64],
    qz: &[f64],
    cos_theta: &[f64],
    k_max: f64,
) -> f64 {
    let mut vmax = 0.0_f64;
    for i in 0..h.len() {
        let hi = h[i];
        if hi > DRY_DEPTH_EPS {
            let inv_h = 1.0 / hi;
            let vx = (qx[i] * inv_h).abs();
            let vz = (qz[i] * inv_h).abs();
            let c = sqrt((k_max * GRAVITY * hi * cos_theta[i]).max(0.0));
            let s = vx.max(vz) + c;
            if s > vmax {
                vmax = s;
            }
        }
    }
    vmax
}

/// Evaluates Rankine active/passive earth-pressure coefficient `K_earth` at each cell.
#[allow(clippy::too_many_arguments)]
fn compute_earth_pressure_field(
    width: usize,
    height: usize,
    inv_dx: f64,
    boundary: Boundary,
    phi: f64,
    delta: f64,
    h: &[f64],
    qx: &[f64],
    qz: &[f64],
    k_earth: &mut [f64],
) {
    for iz in 0..height {
        let row = iz * width;
        for ix in 0..width {
            let idx = row + ix;
            if h[idx] <= DRY_DEPTH_EPS {
                k_earth[idx] = 1.0;
                continue;
            }
            let u_at = |x: usize, z: usize| -> (f64, f64) {
                let k = z * width + x;
                let hk = h[k];
                if hk > DRY_DEPTH_EPS {
                    (qx[k] / hk, qz[k] / hk)
                } else {
                    (0.0, 0.0)
                }
            };
            let xl = if ix > 0 {
                ix - 1
            } else if boundary == Boundary::PeriodicX {
                width - 1
            } else {
                0
            };
            let xr = if ix + 1 < width {
                ix + 1
            } else if boundary == Boundary::PeriodicX {
                0
            } else {
                width - 1
            };
            let zl = iz.saturating_sub(1);
            let zr = (iz + 1).min(height - 1);
            let du_dx = (u_at(xr, iz).0 - u_at(xl, iz).0) * (0.5 * inv_dx);
            let dw_dz = (u_at(ix, zr).1 - u_at(ix, zl).1) * (0.5 * inv_dx);
            k_earth[idx] = rankine_earth_pressure(phi, delta, du_dx + dw_dz);
        }
    }
}

/// Applies conservative flux divergence, optional basal snowpack entrainment,
/// and exact stick-stop Voellmy-Salm friction across every grid cell.
#[allow(clippy::too_many_arguments)]
fn apply_conservative_update(
    width: usize,
    height: usize,
    dx: f64,
    dt: f64,
    dtdx: f64,
    params: &VoellmyParams,
    geom: &BedGeometry,
    h: &mut [f64],
    qx: &mut [f64],
    qz: &mut [f64],
    snowpack: &mut [f64],
    scratch: &mut SolverScratch,
) -> f64 {
    let x_stride = width + 1;
    let cell_area = dx * dx;
    let mut entrained_vol = 0.0_f64;

    for iz in 0..height {
        let row = iz * width;
        let fxrow = iz * x_stride;
        let fz_top = iz * width;
        let fz_bot = (iz + 1) * width;
        for ix in 0..width {
            let idx = row + ix;
            let dh = -dtdx
                * ((scratch.fx_h[fxrow + ix + 1] - scratch.fx_h[fxrow + ix])
                    + (scratch.fz_h[fz_bot + ix] - scratch.fz_h[fz_top + ix]));
            let dqx = -dtdx
                * ((scratch.fx_qx[fxrow + ix + 1] - scratch.fx_qx[fxrow + ix])
                    + (scratch.fz_qx[fz_bot + ix] - scratch.fz_qx[fz_top + ix]));
            let dqz = -dtdx
                * ((scratch.fx_qz[fxrow + ix + 1] - scratch.fx_qz[fxrow + ix])
                    + (scratch.fz_qz[fz_bot + ix] - scratch.fz_qz[fz_top + ix]));

            let mut h_new = (h[idx] + dh).max(0.0);
            let qx_flux = qx[idx] + dqx;
            let qz_flux = qz[idx] + dqz;

            if params.entrainment_rate > 0.0 && h_new > 0.05 && snowpack[idx] > 1.0e-4 {
                let speed = sqrt(qx_flux * qx_flux + qz_flux * qz_flux) / h_new;
                let excess = speed - params.entrainment_threshold_speed;
                if excess > 0.0 {
                    let erode = (params.entrainment_rate * excess * dt).min(snowpack[idx]);
                    snowpack[idx] -= erode;
                    h_new += erode;
                    entrained_vol += erode * cell_area;
                }
            }

            let (qx_new, qz_new) = apply_voellmy_friction(
                qx_flux,
                qz_flux,
                h_new,
                geom.gx[idx],
                geom.gz[idx],
                geom.cos_theta[idx],
                params.mu,
                params.xi,
                dt,
            );

            scratch.next_h[idx] = h_new;
            scratch.next_qx[idx] = qx_new;
            scratch.next_qz[idx] = qz_new;
        }
    }

    h.copy_from_slice(&scratch.next_h);
    qx.copy_from_slice(&scratch.next_qx);
    qz.copy_from_slice(&scratch.next_qz);
    entrained_vol
}

/// Advances the dense granular core `(h, qx, qz)` and basal `snowpack` by one
/// CFL-safe explicit substep `dt`, returning the entrained volume (m³) added
/// during this substep.
#[allow(clippy::too_many_arguments)]
pub(crate) fn step_dense_substep(
    width: usize,
    height: usize,
    dx: f64,
    dt: f64,
    boundary: Boundary,
    params: &VoellmyParams,
    bed: &[f64],
    geom: &BedGeometry,
    h: &mut [f64],
    qx: &mut [f64],
    qz: &mut [f64],
    snowpack: &mut [f64],
    scratch: &mut SolverScratch,
) -> f64 {
    let inv_dx = 1.0 / dx;
    let phi = params.internal_friction_rad();
    let delta = params.basal_friction_rad();

    compute_earth_pressure_field(
        width,
        height,
        inv_dx,
        boundary,
        phi,
        delta,
        h,
        qx,
        qz,
        &mut scratch.k_earth,
    );
    compute_x_fluxes(
        width, height, dx, params.mu, boundary, bed, geom, h, qx, qz, scratch,
    );
    compute_z_fluxes(
        width, height, dx, params.mu, boundary, bed, geom, h, qx, qz, scratch,
    );

    let dtdx = dt * inv_dx;
    apply_donor_positivity_scaling(width, height, dtdx, h, scratch);
    apply_conservative_update(
        width, height, dx, dt, dtdx, params, geom, h, qx, qz, snowpack, scratch,
    )
}
