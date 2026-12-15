//! Positivity-preserving HLL finite-volume fluxes, steep deflection berm wall
//! reflection, and symmetric donor-cell flux limiting for Savage-Hutter flow.

use simbiguity_math::float::sqrt;

use crate::savage_hutter::{BedGeometry, Boundary, SolverScratch};
use crate::voellmy::{DRY_DEPTH_EPS, GRAVITY};

/// 1D HLL numerical flux across a cell interface along the normal axis.
///
/// Inputs are `(h, q_norm, q_tan, k_earth, cos_theta)` on the left and right
/// sides of the interface. Returns `(flux_h, flux_q_norm, flux_q_tan)`.
#[inline]
#[allow(clippy::too_many_arguments)]
pub fn hll_flux_1d(
    hl: f64,
    qnl: f64,
    qtl: f64,
    kl: f64,
    cl: f64,
    hr: f64,
    qnr: f64,
    qtr: f64,
    kr: f64,
    cr: f64,
) -> (f64, f64, f64) {
    if hl <= DRY_DEPTH_EPS && hr <= DRY_DEPTH_EPS {
        return (0.0, 0.0, 0.0);
    }

    let (unl, utl, wave_l) = if hl > DRY_DEPTH_EPS {
        (qnl / hl, qtl / hl, sqrt((kl * GRAVITY * hl * cl).max(0.0)))
    } else {
        (0.0, 0.0, 0.0)
    };

    let (unr, utr, wave_r) = if hr > DRY_DEPTH_EPS {
        (qnr / hr, qtr / hr, sqrt((kr * GRAVITY * hr * cr).max(0.0)))
    } else {
        (0.0, 0.0, 0.0)
    };

    let sl = (unl - wave_l).min(unr - wave_r);
    let sr = (unl + wave_l).max(unr + wave_r);

    let fl_h = qnl;
    let fl_qn = qnl * unl + 0.5 * kl * GRAVITY * hl * hl * cl;
    let fl_qt = qnl * utl;

    if sl >= 0.0 {
        return (fl_h, fl_qn, fl_qt);
    }

    let fr_h = qnr;
    let fr_qn = qnr * unr + 0.5 * kr * GRAVITY * hr * hr * cr;
    let fr_qt = qnr * utr;

    if sr <= 0.0 {
        return (fr_h, fr_qn, fr_qt);
    }

    let denom = sr - sl;
    if denom <= 1.0e-15 {
        return (
            0.5 * (fl_h + fr_h),
            0.5 * (fl_qn + fr_qn),
            0.5 * (fl_qt + fr_qt),
        );
    }
    let inv = 1.0 / denom;
    let prod = sl * sr;
    (
        (sr * fl_h - sl * fr_h + prod * (hr - hl)) * inv,
        (sr * fl_qn - sl * fr_qn + prod * (qnr - qnl)) * inv,
        (sr * fl_qt - sl * fr_qt + prod * (qtr - qtl)) * inv,
    )
}

#[inline]
#[allow(clippy::too_many_arguments)]
fn face_flux_with_berm_wall(
    hl: f64,
    qnl: f64,
    qtl: f64,
    kl: f64,
    cl: f64,
    bl: f64,
    hr: f64,
    qnr: f64,
    qtr: f64,
    kr: f64,
    cr: f64,
    br: f64,
    dx: f64,
    mu: f64,
) -> (f64, f64, f64) {
    // Static Coulomb angle-of-repose lock at resting wet-dry margins: prevents
    // dry-bed HLL dam-break creep when a stationary lobe sits below `tan θ = μ`.
    if hr <= DRY_DEPTH_EPS && hl > DRY_DEPTH_EPS && qnl.abs() <= 1.0e-3 * hl {
        let surf_slope = ((bl + kl * hl) - br) / dx;
        if surf_slope <= mu * cl {
            let p = 0.5 * kl * GRAVITY * hl * hl * cl;
            return (0.0, p, 0.0);
        }
    } else if hl <= DRY_DEPTH_EPS && hr > DRY_DEPTH_EPS && qnr.abs() <= 1.0e-3 * hr {
        let surf_slope = ((br + kr * hr) - bl) / dx;
        if surf_slope <= mu * cr {
            let p = 0.5 * kr * GRAVITY * hr * hr * cr;
            return (0.0, p, 0.0);
        }
    }

    // Reflect oncoming flow against a steep adverse terrain step (such as a
    // V-shaped deflection berm) whenever its depth plus damped kinetic runup
    // head cannot surmount the uphill wall elevation. Also prevent unphysical
    // uphill HLL diffusion from a deeper pool sitting strictly below an upper
    // ledge (`br + hr < bl` or `bl + hl < br`).
    if br > bl + 1.0 && hl > DRY_DEPTH_EPS {
        let u = (qnl / hl).max(0.0);
        let runup = hl + 0.12 * u * u / GRAVITY;
        if br > bl + runup + 0.15 {
            if hr <= DRY_DEPTH_EPS || qnr >= 0.0 {
                let p = 0.5 * kl * GRAVITY * hl * hl * cl;
                return (0.0, p, 0.0);
            }
            // Lower cell `l` cannot climb the step; upper cell `r` drains freely down into `l`.
            return hll_flux_1d(0.0, 0.0, 0.0, kl, cl, hr, qnr, qtr, kr, cr);
        }
    } else if bl > br + 1.0 && hr > DRY_DEPTH_EPS {
        let u = (-qnr / hr).max(0.0);
        let runup = hr + 0.12 * u * u / GRAVITY;
        if bl > br + runup + 0.15 {
            if hl <= DRY_DEPTH_EPS || qnl <= 0.0 {
                let p = 0.5 * kr * GRAVITY * hr * hr * cr;
                return (0.0, p, 0.0);
            }
            // Lower cell `r` cannot climb the step; upper cell `l` drains freely down into `r`.
            return hll_flux_1d(hl, qnl, qtl, kl, cl, 0.0, 0.0, 0.0, kr, cr);
        }
    }
    hll_flux_1d(hl, qnl, qtl, kl, cl, hr, qnr, qtr, kr, cr)
}

/// Evaluates all `x`-interface HLL fluxes (domain boundaries + interior faces).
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
    for iz in 0..height {
        let row = iz * width;
        let frow = iz * x_stride;

        match boundary {
            Boundary::Closed => {
                scratch.fx_h[frow] = 0.0;
                scratch.fx_qx[frow] =
                    0.5 * scratch.k_earth[row] * GRAVITY * h[row] * h[row] * geom.cos_theta[row];
                scratch.fx_qz[frow] = 0.0;

                let last = row + width - 1;
                let flast = frow + width;
                scratch.fx_h[flast] = 0.0;
                scratch.fx_qx[flast] = 0.5
                    * scratch.k_earth[last]
                    * GRAVITY
                    * h[last]
                    * h[last]
                    * geom.cos_theta[last];
                scratch.fx_qz[flast] = 0.0;
            }
            Boundary::Open => {
                let first = row;
                let (fh, fqn, fqt) = hll_flux_1d(
                    h[first],
                    qx[first],
                    qz[first],
                    scratch.k_earth[first],
                    geom.cos_theta[first],
                    h[first],
                    qx[first],
                    qz[first],
                    scratch.k_earth[first],
                    geom.cos_theta[first],
                );
                scratch.fx_h[frow] = fh.min(0.0);
                scratch.fx_qx[frow] = fqn;
                scratch.fx_qz[frow] = fqt;

                let last = row + width - 1;
                let (fh, fqn, fqt) = hll_flux_1d(
                    h[last],
                    qx[last],
                    qz[last],
                    scratch.k_earth[last],
                    geom.cos_theta[last],
                    h[last],
                    qx[last],
                    qz[last],
                    scratch.k_earth[last],
                    geom.cos_theta[last],
                );
                let flast = frow + width;
                scratch.fx_h[flast] = fh.max(0.0);
                scratch.fx_qx[flast] = fqn;
                scratch.fx_qz[flast] = fqt;
            }
            Boundary::PeriodicX => {
                let l = row + width - 1;
                let r = row;
                let (fh, fqn, fqt) = hll_flux_1d(
                    h[l],
                    qx[l],
                    qz[l],
                    scratch.k_earth[l],
                    geom.cos_theta[l],
                    h[r],
                    qx[r],
                    qz[r],
                    scratch.k_earth[r],
                    geom.cos_theta[r],
                );
                scratch.fx_h[frow] = fh;
                scratch.fx_qx[frow] = fqn;
                scratch.fx_qz[frow] = fqt;
                let flast = frow + width;
                scratch.fx_h[flast] = fh;
                scratch.fx_qx[flast] = fqn;
                scratch.fx_qz[flast] = fqt;
            }
        }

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

/// Evaluates all `z`-interface HLL fluxes (domain boundaries + interior faces).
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
    for ix in 0..width {
        let top = ix;
        let bot = (height - 1) * width + ix;
        match boundary {
            Boundary::Closed | Boundary::PeriodicX => {
                scratch.fz_h[ix] = 0.0;
                scratch.fz_qx[ix] = 0.0;
                scratch.fz_qz[ix] =
                    0.5 * scratch.k_earth[top] * GRAVITY * h[top] * h[top] * geom.cos_theta[top];

                let flast = height * width + ix;
                scratch.fz_h[flast] = 0.0;
                scratch.fz_qx[flast] = 0.0;
                scratch.fz_qz[flast] =
                    0.5 * scratch.k_earth[bot] * GRAVITY * h[bot] * h[bot] * geom.cos_theta[bot];
            }
            Boundary::Open => {
                let (fh, fqn, fqt) = hll_flux_1d(
                    h[top],
                    qz[top],
                    qx[top],
                    scratch.k_earth[top],
                    geom.cos_theta[top],
                    h[top],
                    qz[top],
                    qx[top],
                    scratch.k_earth[top],
                    geom.cos_theta[top],
                );
                scratch.fz_h[ix] = fh.min(0.0);
                scratch.fz_qx[ix] = fqt;
                scratch.fz_qz[ix] = fqn;

                let (fh, fqn, fqt) = hll_flux_1d(
                    h[bot],
                    qz[bot],
                    qx[bot],
                    scratch.k_earth[bot],
                    geom.cos_theta[bot],
                    h[bot],
                    qz[bot],
                    qx[bot],
                    scratch.k_earth[bot],
                    geom.cos_theta[bot],
                );
                let flast = height * width + ix;
                scratch.fz_h[flast] = fh.max(0.0);
                scratch.fz_qx[flast] = fqt;
                scratch.fz_qz[flast] = fqn;
            }
        }
    }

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

/// Scales outgoing fluxes per donor cell so every cell maintains `h >= 0`
/// while preserving exact flux-form mass conservation across shared faces.
pub(crate) fn apply_donor_positivity_scaling(
    width: usize,
    height: usize,
    dtdx: f64,
    h: &[f64],
    scratch: &mut SolverScratch,
) {
    let x_stride = width + 1;
    for iz in 0..height {
        let row = iz * width;
        let fxrow = iz * x_stride;
        let fz_top = iz * width;
        let fz_bot = (iz + 1) * width;
        for ix in 0..width {
            let idx = row + ix;
            let out_flux = scratch.fx_h[fxrow + ix + 1].max(0.0)
                + (-scratch.fx_h[fxrow + ix]).max(0.0)
                + scratch.fz_h[fz_bot + ix].max(0.0)
                + (-scratch.fz_h[fz_top + ix]).max(0.0);
            let out_h = dtdx * out_flux;
            scratch.alpha[idx] = if out_h > h[idx] && out_h > 0.0 {
                (h[idx] / out_h).clamp(0.0, 1.0)
            } else {
                1.0
            };
        }
    }

    for iz in 0..height {
        let row = iz * width;
        let fxrow = iz * x_stride;
        for ix in 0..=width {
            let fidx = fxrow + ix;
            let fh = scratch.fx_h[fidx];
            if fh == 0.0 {
                continue;
            }
            let donor = if fh > 0.0 {
                if ix > 0 {
                    row + ix - 1
                } else {
                    row + width - 1
                }
            } else if ix < width {
                row + ix
            } else {
                row
            };
            let a = scratch.alpha[donor];
            if a < 1.0 {
                scratch.fx_h[fidx] *= a;
                scratch.fx_qx[fidx] *= a;
                scratch.fx_qz[fidx] *= a;
            }
        }
    }

    for iz in 0..=height {
        let frow = iz * width;
        for ix in 0..width {
            let fidx = frow + ix;
            let fh = scratch.fz_h[fidx];
            if fh == 0.0 {
                continue;
            }
            let donor = if fh > 0.0 {
                if iz > 0 {
                    (iz - 1) * width + ix
                } else {
                    ix
                }
            } else if iz < height {
                iz * width + ix
            } else {
                (height - 1) * width + ix
            };
            let a = scratch.alpha[donor];
            if a < 1.0 {
                scratch.fz_h[fidx] *= a;
                scratch.fz_qx[fidx] *= a;
                scratch.fz_qz[fidx] *= a;
            }
        }
    }
}
