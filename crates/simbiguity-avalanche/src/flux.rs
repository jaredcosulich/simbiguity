//! Grid-wide x- and z-interface HLL flux assembly for Savage-Hutter flow.

use simbiguity_math::F64x2;

pub use crate::flux_hll::hll_flux_1d;
use crate::flux_hll::{eval_face_pair_simd, face_flux_with_berm_wall};
pub(crate) use crate::flux_limit::{
    apply_donor_positivity_scaling, apply_donor_positivity_scaling_scalar,
};
use crate::savage_hutter::{BedGeometry, Boundary, SolverScratch};
use crate::voellmy::GRAVITY;

#[allow(clippy::too_many_arguments)]
fn write_x_boundary_fluxes(
    row: usize,
    frow: usize,
    width: usize,
    boundary: Boundary,
    h: &[f64],
    qx: &[f64],
    qz: &[f64],
    cos_t: &[f64],
    scratch: &mut SolverScratch,
) {
    let k_earth = &scratch.k_earth;
    let last = row + width - 1;
    let flast = frow + width;
    match boundary {
        Boundary::Closed => {
            scratch.fx_h[frow] = 0.0;
            scratch.fx_qx[frow] = 0.5 * k_earth[row] * GRAVITY * h[row] * h[row] * cos_t[row];
            scratch.fx_qz[frow] = 0.0;
            scratch.fx_h[flast] = 0.0;
            scratch.fx_qx[flast] = 0.5 * k_earth[last] * GRAVITY * h[last] * h[last] * cos_t[last];
            scratch.fx_qz[flast] = 0.0;
        }
        Boundary::Open => {
            let (fh, fqn, fqt) = hll_flux_1d(
                h[row],
                qx[row],
                qz[row],
                k_earth[row],
                cos_t[row],
                h[row],
                qx[row],
                qz[row],
                k_earth[row],
                cos_t[row],
            );
            scratch.fx_h[frow] = fh.min(0.0);
            scratch.fx_qx[frow] = fqn;
            scratch.fx_qz[frow] = fqt;

            let (fh, fqn, fqt) = hll_flux_1d(
                h[last],
                qx[last],
                qz[last],
                k_earth[last],
                cos_t[last],
                h[last],
                qx[last],
                qz[last],
                k_earth[last],
                cos_t[last],
            );
            scratch.fx_h[flast] = fh.max(0.0);
            scratch.fx_qx[flast] = fqn;
            scratch.fx_qz[flast] = fqt;
        }
        Boundary::PeriodicX => {
            let (fh, fqn, fqt) = hll_flux_1d(
                h[last],
                qx[last],
                qz[last],
                k_earth[last],
                cos_t[last],
                h[row],
                qx[row],
                qz[row],
                k_earth[row],
                cos_t[row],
            );
            scratch.fx_h[frow] = fh;
            scratch.fx_qx[frow] = fqn;
            scratch.fx_qz[frow] = fqt;
            scratch.fx_h[flast] = fh;
            scratch.fx_qx[flast] = fqn;
            scratch.fx_qz[flast] = fqt;
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn write_z_boundary_fluxes(
    width: usize,
    height: usize,
    boundary: Boundary,
    h: &[f64],
    qx: &[f64],
    qz: &[f64],
    cos_t: &[f64],
    scratch: &mut SolverScratch,
) {
    let k_earth = &scratch.k_earth;
    for ix in 0..width {
        let top = ix;
        let bot = (height - 1) * width + ix;
        let flast = height * width + ix;
        match boundary {
            Boundary::Closed | Boundary::PeriodicX => {
                scratch.fz_h[ix] = 0.0;
                scratch.fz_qx[ix] = 0.0;
                scratch.fz_qz[ix] = 0.5 * k_earth[top] * GRAVITY * h[top] * h[top] * cos_t[top];
                scratch.fz_h[flast] = 0.0;
                scratch.fz_qx[flast] = 0.0;
                scratch.fz_qz[flast] = 0.5 * k_earth[bot] * GRAVITY * h[bot] * h[bot] * cos_t[bot];
            }
            Boundary::Open => {
                let (fh, fqn, fqt) = hll_flux_1d(
                    h[top],
                    qz[top],
                    qx[top],
                    k_earth[top],
                    cos_t[top],
                    h[top],
                    qz[top],
                    qx[top],
                    k_earth[top],
                    cos_t[top],
                );
                scratch.fz_h[ix] = fh.min(0.0);
                scratch.fz_qx[ix] = fqt;
                scratch.fz_qz[ix] = fqn;

                let (fh, fqn, fqt) = hll_flux_1d(
                    h[bot],
                    qz[bot],
                    qx[bot],
                    k_earth[bot],
                    cos_t[bot],
                    h[bot],
                    qz[bot],
                    qx[bot],
                    k_earth[bot],
                    cos_t[bot],
                );
                scratch.fz_h[flast] = fh.max(0.0);
                scratch.fz_qx[flast] = fqt;
                scratch.fz_qz[flast] = fqn;
            }
        }
    }
}

/// Evaluates all `x`-interface HLL fluxes using row slices and [`F64x2`].
#[allow(clippy::too_many_arguments)]
pub(crate) fn compute_x_fluxes(
    width: usize,
    height: usize,
    dx: f64,
    mu: f64,
    boundary: Boundary,
    bed: &[f64],
    geom: &BedGeometry,
    h: &[f64],
    qx: &[f64],
    qz: &[f64],
    scratch: &mut SolverScratch,
) {
    let x_stride = width + 1;
    let cos_t = &geom.cos_theta;

    for iz in 0..height {
        let row = iz * width;
        let frow = iz * x_stride;
        write_x_boundary_fluxes(row, frow, width, boundary, h, qx, qz, cos_t, scratch);

        let hr_row = &h[row..row + width];
        let qx_row = &qx[row..row + width];
        let qz_row = &qz[row..row + width];
        let ke_row = &scratch.k_earth[row..row + width];
        let ct_row = &cos_t[row..row + width];
        let bd_row = &bed[row..row + width];
        let fxh = &mut scratch.fx_h[frow..frow + x_stride];
        let fxqx = &mut scratch.fx_qx[frow..frow + x_stride];
        let fxqz = &mut scratch.fx_qz[frow..frow + x_stride];

        let mut ix = 1;
        while ix + 2 <= width {
            let (fh, fqn, fqt) = eval_face_pair_simd(
                F64x2::from_array([hr_row[ix - 1], hr_row[ix]]),
                F64x2::from_array([qx_row[ix - 1], qx_row[ix]]),
                F64x2::from_array([qz_row[ix - 1], qz_row[ix]]),
                F64x2::from_array([ke_row[ix - 1], ke_row[ix]]),
                F64x2::from_array([ct_row[ix - 1], ct_row[ix]]),
                F64x2::from_array([bd_row[ix - 1], bd_row[ix]]),
                F64x2::from_array([hr_row[ix], hr_row[ix + 1]]),
                F64x2::from_array([qx_row[ix], qx_row[ix + 1]]),
                F64x2::from_array([qz_row[ix], qz_row[ix + 1]]),
                F64x2::from_array([ke_row[ix], ke_row[ix + 1]]),
                F64x2::from_array([ct_row[ix], ct_row[ix + 1]]),
                F64x2::from_array([bd_row[ix], bd_row[ix + 1]]),
                dx,
                mu,
            );
            fxh[ix] = fh[0];
            fxh[ix + 1] = fh[1];
            fxqx[ix] = fqn[0];
            fxqx[ix + 1] = fqn[1];
            fxqz[ix] = fqt[0];
            fxqz[ix + 1] = fqt[1];
            ix += 2;
        }
        if ix < width {
            let (fh, fqn, fqt) = face_flux_with_berm_wall(
                hr_row[ix - 1],
                qx_row[ix - 1],
                qz_row[ix - 1],
                ke_row[ix - 1],
                ct_row[ix - 1],
                bd_row[ix - 1],
                hr_row[ix],
                qx_row[ix],
                qz_row[ix],
                ke_row[ix],
                ct_row[ix],
                bd_row[ix],
                dx,
                mu,
            );
            fxh[ix] = fh;
            fxqx[ix] = fqn;
            fxqz[ix] = fqt;
        }
    }
}

/// Scalar reference twin of [`compute_x_fluxes`].
#[allow(clippy::too_many_arguments)]
pub(crate) fn compute_x_fluxes_scalar(
    width: usize,
    height: usize,
    dx: f64,
    mu: f64,
    boundary: Boundary,
    bed: &[f64],
    geom: &BedGeometry,
    h: &[f64],
    qx: &[f64],
    qz: &[f64],
    scratch: &mut SolverScratch,
) {
    let x_stride = width + 1;
    for iz in 0..height {
        let row = iz * width;
        let frow = iz * x_stride;
        write_x_boundary_fluxes(
            row,
            frow,
            width,
            boundary,
            h,
            qx,
            qz,
            &geom.cos_theta,
            scratch,
        );

        for ix in 1..width {
            let l = row + ix - 1;
            let r = row + ix;
            let (fh, fqn, fqt) = face_flux_with_berm_wall(
                h[l],
                qx[l],
                qz[l],
                scratch.k_earth[l],
                geom.cos_theta[l],
                bed[l],
                h[r],
                qx[r],
                qz[r],
                scratch.k_earth[r],
                geom.cos_theta[r],
                bed[r],
                dx,
                mu,
            );
            let fidx = frow + ix;
            scratch.fx_h[fidx] = fh;
            scratch.fx_qx[fidx] = fqn;
            scratch.fx_qz[fidx] = fqt;
        }
    }
}

/// Evaluates all `z`-interface HLL fluxes using row slices and [`F64x2`].
#[allow(clippy::too_many_arguments)]
pub(crate) fn compute_z_fluxes(
    width: usize,
    height: usize,
    dx: f64,
    mu: f64,
    boundary: Boundary,
    bed: &[f64],
    geom: &BedGeometry,
    h: &[f64],
    qx: &[f64],
    qz: &[f64],
    scratch: &mut SolverScratch,
) {
    let cos_t = &geom.cos_theta;
    write_z_boundary_fluxes(width, height, boundary, h, qx, qz, cos_t, scratch);

    for iz in 1..height {
        let frow = iz * width;
        let lrow = (iz - 1) * width;
        let rrow = iz * width;

        let hl_r = &h[lrow..lrow + width];
        let hr_r = &h[rrow..rrow + width];
        let qzl_r = &qz[lrow..lrow + width];
        let qzr_r = &qz[rrow..rrow + width];
        let qxl_r = &qx[lrow..lrow + width];
        let qxr_r = &qx[rrow..rrow + width];
        let kl_r = &scratch.k_earth[lrow..lrow + width];
        let kr_r = &scratch.k_earth[rrow..rrow + width];
        let cl_r = &cos_t[lrow..lrow + width];
        let cr_r = &cos_t[rrow..rrow + width];
        let bl_r = &bed[lrow..lrow + width];
        let br_r = &bed[rrow..rrow + width];
        let fzh = &mut scratch.fz_h[frow..frow + width];
        let fzqx = &mut scratch.fz_qx[frow..frow + width];
        let fzqz = &mut scratch.fz_qz[frow..frow + width];

        let mut ix = 0;
        while ix + 2 <= width {
            let (fh, fqn, fqt) = eval_face_pair_simd(
                F64x2::from_array([hl_r[ix], hl_r[ix + 1]]),
                F64x2::from_array([qzl_r[ix], qzl_r[ix + 1]]),
                F64x2::from_array([qxl_r[ix], qxl_r[ix + 1]]),
                F64x2::from_array([kl_r[ix], kl_r[ix + 1]]),
                F64x2::from_array([cl_r[ix], cl_r[ix + 1]]),
                F64x2::from_array([bl_r[ix], bl_r[ix + 1]]),
                F64x2::from_array([hr_r[ix], hr_r[ix + 1]]),
                F64x2::from_array([qzr_r[ix], qzr_r[ix + 1]]),
                F64x2::from_array([qxr_r[ix], qxr_r[ix + 1]]),
                F64x2::from_array([kr_r[ix], kr_r[ix + 1]]),
                F64x2::from_array([cr_r[ix], cr_r[ix + 1]]),
                F64x2::from_array([br_r[ix], br_r[ix + 1]]),
                dx,
                mu,
            );
            fzh[ix] = fh[0];
            fzh[ix + 1] = fh[1];
            fzqx[ix] = fqt[0];
            fzqx[ix + 1] = fqt[1];
            fzqz[ix] = fqn[0];
            fzqz[ix + 1] = fqn[1];
            ix += 2;
        }
        if ix < width {
            let (fh, fqn, fqt) = face_flux_with_berm_wall(
                hl_r[ix], qzl_r[ix], qxl_r[ix], kl_r[ix], cl_r[ix], bl_r[ix], hr_r[ix], qzr_r[ix],
                qxr_r[ix], kr_r[ix], cr_r[ix], br_r[ix], dx, mu,
            );
            fzh[ix] = fh;
            fzqx[ix] = fqt;
            fzqz[ix] = fqn;
        }
    }
}

/// Scalar reference twin of [`compute_z_fluxes`].
#[allow(clippy::too_many_arguments)]
pub(crate) fn compute_z_fluxes_scalar(
    width: usize,
    height: usize,
    dx: f64,
    mu: f64,
    boundary: Boundary,
    bed: &[f64],
    geom: &BedGeometry,
    h: &[f64],
    qx: &[f64],
    qz: &[f64],
    scratch: &mut SolverScratch,
) {
    write_z_boundary_fluxes(width, height, boundary, h, qx, qz, &geom.cos_theta, scratch);

    for iz in 1..height {
        let frow = iz * width;
        let lrow = (iz - 1) * width;
        let rrow = iz * width;
        for ix in 0..width {
            let l = lrow + ix;
            let r = rrow + ix;
            let (fh, fqn, fqt) = face_flux_with_berm_wall(
                h[l],
                qz[l],
                qx[l],
                scratch.k_earth[l],
                geom.cos_theta[l],
                bed[l],
                h[r],
                qz[r],
                qx[r],
                scratch.k_earth[r],
                geom.cos_theta[r],
                bed[r],
                dx,
                mu,
            );
            let fidx = frow + ix;
            scratch.fz_h[fidx] = fh;
            scratch.fz_qx[fidx] = fqt;
            scratch.fz_qz[fidx] = fqn;
        }
    }
}
