//! Savage-Hutter shallow granular flow structures, conservative flux-divergence
//! update, basal snowpack entrainment, and substep entry points.

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_math::float::sqrt;
use simbiguity_math::F64x2;

pub use crate::earth_pressure::{compute_bed_geometry, rankine_earth_pressure};
pub(crate) use crate::earth_pressure::{
    compute_earth_pressure_field, compute_earth_pressure_field_scalar, max_wave_speed,
    max_wave_speed_scalar,
};
pub use crate::flux::hll_flux_1d;
use crate::flux::{
    apply_donor_positivity_scaling, apply_donor_positivity_scaling_scalar, compute_x_fluxes,
    compute_x_fluxes_scalar, compute_z_fluxes, compute_z_fluxes_scalar,
};
use crate::voellmy::{apply_voellmy_friction, apply_voellmy_friction_x2, VoellmyParams};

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

#[cfg_attr(not(target_arch = "wasm32"), inline(always))]
fn apply_basal_entrainment_cell(
    h_new: &mut f64,
    qx_flux: f64,
    qz_flux: f64,
    snowpack_cell: &mut f64,
    params: &VoellmyParams,
    dt: f64,
    cell_area: f64,
) -> f64 {
    if *h_new > 0.05 && *snowpack_cell > 1.0e-4 {
        let speed = sqrt(qx_flux * qx_flux + qz_flux * qz_flux) / *h_new;
        let excess = speed - params.entrainment_threshold_speed;
        if excess > 0.0 {
            let erode = (params.entrainment_rate * excess * dt).min(*snowpack_cell);
            *snowpack_cell -= erode;
            *h_new += erode;
            return erode * cell_area;
        }
    }
    0.0
}

/// Applies conservative flux divergence, optional basal snowpack entrainment,
/// and exact stick-stop Voellmy-Salm friction using row slices and [`F64x2`].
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
    let neg_dtdx = F64x2::splat(-dtdx);
    let zero = F64x2::splat(0.0);
    let h_ent_min = F64x2::splat(0.05);
    let sp_min = F64x2::splat(1.0e-4);
    let has_ent = params.entrainment_rate > 0.0;

    for iz in 0..height {
        let row = iz * width;
        let fxrow = iz * x_stride;
        let fz_top = iz * width;
        let fz_bot = (iz + 1) * width;

        let fxh = &scratch.fx_h[fxrow..fxrow + x_stride];
        let fxqx = &scratch.fx_qx[fxrow..fxrow + x_stride];
        let fxqz = &scratch.fx_qz[fxrow..fxrow + x_stride];
        let fzth = &scratch.fz_h[fz_top..fz_top + width];
        let fzbh = &scratch.fz_h[fz_bot..fz_bot + width];
        let fztqx = &scratch.fz_qx[fz_top..fz_top + width];
        let fzbqx = &scratch.fz_qx[fz_bot..fz_bot + width];
        let fztqz = &scratch.fz_qz[fz_top..fz_top + width];
        let fzbqz = &scratch.fz_qz[fz_bot..fz_bot + width];

        let hr = &h[row..row + width];
        let qxr = &qx[row..row + width];
        let qzr = &qz[row..row + width];
        let gxr = &geom.gx[row..row + width];
        let gzr = &geom.gz[row..row + width];
        let ctr = &geom.cos_theta[row..row + width];
        let spr = &mut snowpack[row..row + width];
        let nhr = &mut scratch.next_h[row..row + width];
        let nqxr = &mut scratch.next_qx[row..row + width];
        let nqzr = &mut scratch.next_qz[row..row + width];

        let mut ix = 0;
        while ix + 2 <= width {
            let dh = neg_dtdx
                * ((F64x2::from_array([fxh[ix + 1], fxh[ix + 2]])
                    - F64x2::from_array([fxh[ix], fxh[ix + 1]]))
                    + (F64x2::from_array([fzbh[ix], fzbh[ix + 1]])
                        - F64x2::from_array([fzth[ix], fzth[ix + 1]])));
            let dqx = neg_dtdx
                * ((F64x2::from_array([fxqx[ix + 1], fxqx[ix + 2]])
                    - F64x2::from_array([fxqx[ix], fxqx[ix + 1]]))
                    + (F64x2::from_array([fzbqx[ix], fzbqx[ix + 1]])
                        - F64x2::from_array([fztqx[ix], fztqx[ix + 1]])));
            let dqz = neg_dtdx
                * ((F64x2::from_array([fxqz[ix + 1], fxqz[ix + 2]])
                    - F64x2::from_array([fxqz[ix], fxqz[ix + 1]]))
                    + (F64x2::from_array([fzbqz[ix], fzbqz[ix + 1]])
                        - F64x2::from_array([fztqz[ix], fztqz[ix + 1]])));

            let mut h_new = (F64x2::from_array([hr[ix], hr[ix + 1]]) + dh).max(zero);
            let qx_flux = F64x2::from_array([qxr[ix], qxr[ix + 1]]) + dqx;
            let qz_flux = F64x2::from_array([qzr[ix], qzr[ix + 1]]) + dqz;

            if has_ent {
                let spv = F64x2::from_array([spr[ix], spr[ix + 1]]);
                if (h_new.gt(h_ent_min) & spv.gt(sp_min)).any() {
                    let mut ha = h_new.to_array();
                    let qxa = qx_flux.to_array();
                    let qza = qz_flux.to_array();
                    for lane in 0..2 {
                        entrained_vol += apply_basal_entrainment_cell(
                            &mut ha[lane],
                            qxa[lane],
                            qza[lane],
                            &mut spr[ix + lane],
                            params,
                            dt,
                            cell_area,
                        );
                    }
                    h_new = F64x2::from_array(ha);
                }
            }

            let (qx_new, qz_new) = apply_voellmy_friction_x2(
                qx_flux,
                qz_flux,
                h_new,
                F64x2::from_array([gxr[ix], gxr[ix + 1]]),
                F64x2::from_array([gzr[ix], gzr[ix + 1]]),
                F64x2::from_array([ctr[ix], ctr[ix + 1]]),
                params.mu,
                params.xi,
                dt,
            );
            let [h0, h1] = h_new.to_array();
            let [x0, x1] = qx_new.to_array();
            let [z0, z1] = qz_new.to_array();
            nhr[ix] = h0;
            nhr[ix + 1] = h1;
            nqxr[ix] = x0;
            nqxr[ix + 1] = x1;
            nqzr[ix] = z0;
            nqzr[ix + 1] = z1;
            ix += 2;
        }

        if ix < width {
            let dh = -dtdx * ((fxh[ix + 1] - fxh[ix]) + (fzbh[ix] - fzth[ix]));
            let dqx = -dtdx * ((fxqx[ix + 1] - fxqx[ix]) + (fzbqx[ix] - fztqx[ix]));
            let dqz = -dtdx * ((fxqz[ix + 1] - fxqz[ix]) + (fzbqz[ix] - fztqz[ix]));

            let mut h_new = (hr[ix] + dh).max(0.0);
            let qx_flux = qxr[ix] + dqx;
            let qz_flux = qzr[ix] + dqz;
            if has_ent {
                entrained_vol += apply_basal_entrainment_cell(
                    &mut h_new,
                    qx_flux,
                    qz_flux,
                    &mut spr[ix],
                    params,
                    dt,
                    cell_area,
                );
            }
            let (qx_new, qz_new) = apply_voellmy_friction(
                qx_flux, qz_flux, h_new, gxr[ix], gzr[ix], ctr[ix], params.mu, params.xi, dt,
            );
            nhr[ix] = h_new;
            nqxr[ix] = qx_new;
            nqzr[ix] = qz_new;
        }
    }

    h.copy_from_slice(&scratch.next_h);
    qx.copy_from_slice(&scratch.next_qx);
    qz.copy_from_slice(&scratch.next_qz);
    entrained_vol
}

#[allow(clippy::too_many_arguments)]
fn apply_conservative_update_scalar(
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
    let has_ent = params.entrainment_rate > 0.0;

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
            if has_ent {
                entrained_vol += apply_basal_entrainment_cell(
                    &mut h_new,
                    qx_flux,
                    qz_flux,
                    &mut snowpack[idx],
                    params,
                    dt,
                    cell_area,
                );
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

#[allow(clippy::too_many_arguments)]
fn step_dense_substep_impl<const USE_SIMD: bool>(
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
    let dtdx = dt * inv_dx;

    if USE_SIMD {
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
        apply_donor_positivity_scaling(width, height, dtdx, h, scratch);
        apply_conservative_update(
            width, height, dx, dt, dtdx, params, geom, h, qx, qz, snowpack, scratch,
        )
    } else {
        compute_earth_pressure_field_scalar(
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
        compute_x_fluxes_scalar(
            width, height, dx, params.mu, boundary, bed, geom, h, qx, qz, scratch,
        );
        compute_z_fluxes_scalar(
            width, height, dx, params.mu, boundary, bed, geom, h, qx, qz, scratch,
        );
        apply_donor_positivity_scaling_scalar(width, height, dtdx, h, scratch);
        apply_conservative_update_scalar(
            width, height, dx, dt, dtdx, params, geom, h, qx, qz, snowpack, scratch,
        )
    }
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
    step_dense_substep_impl::<true>(
        width, height, dx, dt, boundary, params, bed, geom, h, qx, qz, snowpack, scratch,
    )
}

/// Scalar reference twin of [`step_dense_substep`].
#[allow(clippy::too_many_arguments)]
pub(crate) fn step_dense_substep_scalar(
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
    step_dense_substep_impl::<false>(
        width, height, dx, dt, boundary, params, bed, geom, h, qx, qz, snowpack, scratch,
    )
}
