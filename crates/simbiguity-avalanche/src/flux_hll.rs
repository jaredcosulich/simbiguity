//! 1D HLL numerical fluxes and steep deflection berm wall reflection in scalar
//! and two-lane [`F64x2`] SIMD forms.

use simbiguity_math::float::sqrt;
use simbiguity_math::F64x2;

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

/// Two-lane SIMD [`hll_flux_1d`], bit-identical per lane.
#[cfg_attr(not(target_arch = "wasm32"), inline(always))]
#[allow(clippy::too_many_arguments)]
fn hll_flux_1d_x2(
    hl: F64x2,
    qnl: F64x2,
    qtl: F64x2,
    kl: F64x2,
    cl: F64x2,
    hr: F64x2,
    qnr: F64x2,
    qtr: F64x2,
    kr: F64x2,
    cr: F64x2,
) -> (F64x2, F64x2, F64x2) {
    let zero = F64x2::splat(0.0);
    let half = F64x2::splat(0.5);
    let one = F64x2::splat(1.0);
    let g = F64x2::splat(GRAVITY);
    let eps = F64x2::splat(DRY_DEPTH_EPS);

    let wet_l = hl.gt(eps);
    let wet_r = hr.gt(eps);
    let active = wet_l | wet_r;

    let safe_hl = F64x2::select(wet_l, hl, one);
    let unl = F64x2::select(wet_l, qnl / safe_hl, zero);
    let utl = F64x2::select(wet_l, qtl / safe_hl, zero);
    let wave_l = F64x2::select(wet_l, (kl * g * hl * cl).max(zero).sqrt(), zero);

    let safe_hr = F64x2::select(wet_r, hr, one);
    let unr = F64x2::select(wet_r, qnr / safe_hr, zero);
    let utr = F64x2::select(wet_r, qtr / safe_hr, zero);
    let wave_r = F64x2::select(wet_r, (kr * g * hr * cr).max(zero).sqrt(), zero);

    let sl = (unl - wave_l).min(unr - wave_r);
    let sr = (unl + wave_l).max(unr + wave_r);

    let fl_h = qnl;
    let fl_qn = qnl * unl + half * kl * g * hl * hl * cl;
    let fl_qt = qnl * utl;

    let fr_h = qnr;
    let fr_qn = qnr * unr + half * kr * g * hr * hr * cr;
    let fr_qt = qnr * utr;

    let denom = sr - sl;
    let small_denom = denom.le(F64x2::splat(1.0e-15));
    let safe_denom = F64x2::select(small_denom, one, denom);
    let inv = one / safe_denom;
    let prod = sl * sr;

    let mid_h = F64x2::select(
        small_denom,
        half * (fl_h + fr_h),
        (sr * fl_h - sl * fr_h + prod * (hr - hl)) * inv,
    );
    let mid_qn = F64x2::select(
        small_denom,
        half * (fl_qn + fr_qn),
        (sr * fl_qn - sl * fr_qn + prod * (qnr - qnl)) * inv,
    );
    let mid_qt = F64x2::select(
        small_denom,
        half * (fl_qt + fr_qt),
        (sr * fl_qt - sl * fr_qt + prod * (qtr - qtl)) * inv,
    );

    let use_l = sl.ge(zero);
    let use_r = sr.le(zero);
    let fh = F64x2::select(
        active,
        F64x2::select(use_l, fl_h, F64x2::select(use_r, fr_h, mid_h)),
        zero,
    );
    let fqn = F64x2::select(
        active,
        F64x2::select(use_l, fl_qn, F64x2::select(use_r, fr_qn, mid_qn)),
        zero,
    );
    let fqt = F64x2::select(
        active,
        F64x2::select(use_l, fl_qt, F64x2::select(use_r, fr_qt, mid_qt)),
        zero,
    );
    (fh, fqn, fqt)
}

#[inline]
#[allow(clippy::too_many_arguments)]
pub(crate) fn face_flux_with_berm_wall(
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

    if br > bl + 1.0 && hl > DRY_DEPTH_EPS {
        let u = (qnl / hl).max(0.0);
        let runup = hl + 0.12 * u * u / GRAVITY;
        if br > bl + runup + 0.15 {
            if hr <= DRY_DEPTH_EPS || qnr >= 0.0 {
                let p = 0.5 * kl * GRAVITY * hl * hl * cl;
                return (0.0, p, 0.0);
            }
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
            return hll_flux_1d(hl, qnl, qtl, kl, cl, 0.0, 0.0, 0.0, kr, cr);
        }
    }
    hll_flux_1d(hl, qnl, qtl, kl, cl, hr, qnr, qtr, kr, cr)
}

#[cfg_attr(not(target_arch = "wasm32"), inline(always))]
#[allow(clippy::too_many_arguments)]
pub(crate) fn eval_face_pair_simd(
    hl: F64x2,
    qnl: F64x2,
    qtl: F64x2,
    kl: F64x2,
    cl: F64x2,
    bl: F64x2,
    hr: F64x2,
    qnr: F64x2,
    qtr: F64x2,
    kr: F64x2,
    cr: F64x2,
    br: F64x2,
    dx: f64,
    mu: f64,
) -> ([f64; 2], [f64; 2], [f64; 2]) {
    let eps = F64x2::splat(DRY_DEPTH_EPS);
    let one = F64x2::splat(1.0);
    let c1e3 = F64x2::splat(1.0e-3);

    let wet_l = hl.gt(eps);
    let wet_r = hr.gt(eps);
    if !(wet_l | wet_r).any() {
        return ([0.0, 0.0], [0.0, 0.0], [0.0, 0.0]);
    }
    let special = (!wet_r & wet_l & qnl.abs().le(c1e3 * hl))
        | (!wet_l & wet_r & qnr.abs().le(c1e3 * hr))
        | (br.gt(bl + one) & wet_l)
        | (bl.gt(br + one) & wet_r);
    if !special.any() {
        let (fh, fqn, fqt) = hll_flux_1d_x2(hl, qnl, qtl, kl, cl, hr, qnr, qtr, kr, cr);
        return (fh.to_array(), fqn.to_array(), fqt.to_array());
    }

    let hl_a = hl.to_array();
    let qnl_a = qnl.to_array();
    let qtl_a = qtl.to_array();
    let kl_a = kl.to_array();
    let cl_a = cl.to_array();
    let bl_a = bl.to_array();
    let hr_a = hr.to_array();
    let qnr_a = qnr.to_array();
    let qtr_a = qtr.to_array();
    let kr_a = kr.to_array();
    let cr_a = cr.to_array();
    let br_a = br.to_array();
    let (fh0, fqn0, fqt0) = face_flux_with_berm_wall(
        hl_a[0], qnl_a[0], qtl_a[0], kl_a[0], cl_a[0], bl_a[0], hr_a[0], qnr_a[0], qtr_a[0],
        kr_a[0], cr_a[0], br_a[0], dx, mu,
    );
    let (fh1, fqn1, fqt1) = face_flux_with_berm_wall(
        hl_a[1], qnl_a[1], qtl_a[1], kl_a[1], cl_a[1], bl_a[1], hr_a[1], qnr_a[1], qtr_a[1],
        kr_a[1], cr_a[1], br_a[1], dx, mu,
    );
    ([fh0, fh1], [fqn0, fqn1], [fqt0, fqt1])
}
