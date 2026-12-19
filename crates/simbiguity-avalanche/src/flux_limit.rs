//! Symmetric donor-cell positivity flux limiting in SIMD ([`F64x2`]) and scalar forms.

use simbiguity_math::F64x2;

use crate::savage_hutter::SolverScratch;

fn compute_donor_alpha_simd(
    width: usize,
    height: usize,
    dtdx: f64,
    h: &[f64],
    scratch: &mut SolverScratch,
) {
    let x_stride = width + 1;
    let zero = F64x2::splat(0.0);
    let one = F64x2::splat(1.0);
    let dtdx_v = F64x2::splat(dtdx);

    for iz in 0..height {
        let row = iz * width;
        let fxrow = iz * x_stride;
        let fz_top = iz * width;
        let fz_bot = (iz + 1) * width;

        let fxh_r = &scratch.fx_h[fxrow..fxrow + x_stride];
        let fzt_r = &scratch.fz_h[fz_top..fz_top + width];
        let fzb_r = &scratch.fz_h[fz_bot..fz_bot + width];
        let h_r = &h[row..row + width];
        let al_r = &mut scratch.alpha[row..row + width];

        let mut ix = 0;
        while ix + 2 <= width {
            let out_flux = F64x2::from_array([fxh_r[ix + 1], fxh_r[ix + 2]]).max(zero)
                + (-F64x2::from_array([fxh_r[ix], fxh_r[ix + 1]])).max(zero)
                + F64x2::from_array([fzb_r[ix], fzb_r[ix + 1]]).max(zero)
                + (-F64x2::from_array([fzt_r[ix], fzt_r[ix + 1]])).max(zero);
            let out_h = dtdx_v * out_flux;
            let hv = F64x2::from_array([h_r[ix], h_r[ix + 1]]);
            let lim = out_h.gt(hv) & out_h.gt(zero);
            let safe = F64x2::select(lim, out_h, one);
            let alpha = F64x2::select(lim, (hv / safe).clamp(zero, one), one);
            let [a0, a1] = alpha.to_array();
            al_r[ix] = a0;
            al_r[ix + 1] = a1;
            ix += 2;
        }
        if ix < width {
            let out_flux = fxh_r[ix + 1].max(0.0)
                + (-fxh_r[ix]).max(0.0)
                + fzb_r[ix].max(0.0)
                + (-fzt_r[ix]).max(0.0);
            let out_h = dtdx * out_flux;
            al_r[ix] = if out_h > h_r[ix] && out_h > 0.0 {
                (h_r[ix] / out_h).clamp(0.0, 1.0)
            } else {
                1.0
            };
        }
    }
}

#[cfg_attr(not(target_arch = "wasm32"), inline(always))]
fn scale_face_scalar(
    idx: usize,
    a_pos: f64,
    a_neg: f64,
    fh_s: &mut [f64],
    fqx_s: &mut [f64],
    fqz_s: &mut [f64],
) {
    let fh = fh_s[idx];
    if fh != 0.0 {
        let a = if fh > 0.0 { a_pos } else { a_neg };
        if a < 1.0 {
            fh_s[idx] *= a;
            fqx_s[idx] *= a;
            fqz_s[idx] *= a;
        }
    }
}

fn scale_x_fluxes_simd(width: usize, height: usize, scratch: &mut SolverScratch) {
    let x_stride = width + 1;
    let zero = F64x2::splat(0.0);
    let one = F64x2::splat(1.0);

    for iz in 0..height {
        let row = iz * width;
        let fxrow = iz * x_stride;
        let al_r = &scratch.alpha[row..row + width];
        let fxh = &mut scratch.fx_h[fxrow..fxrow + x_stride];
        let fxqx = &mut scratch.fx_qx[fxrow..fxrow + x_stride];
        let fxqz = &mut scratch.fx_qz[fxrow..fxrow + x_stride];

        scale_face_scalar(0, al_r[width - 1], al_r[0], fxh, fxqx, fxqz);

        let mut ix = 1;
        while ix + 2 <= width {
            let fh = F64x2::from_array([fxh[ix], fxh[ix + 1]]);
            let nz = fh.ne(zero);
            if nz.any() {
                let a = F64x2::select(
                    fh.gt(zero),
                    F64x2::from_array([al_r[ix - 1], al_r[ix]]),
                    F64x2::from_array([al_r[ix], al_r[ix + 1]]),
                );
                let scale = nz & a.lt(one);
                if scale.any() {
                    let s = F64x2::select(scale, a, one);
                    let [h0, h1] = (fh * s).to_array();
                    let [x0, x1] = (F64x2::from_array([fxqx[ix], fxqx[ix + 1]]) * s).to_array();
                    let [z0, z1] = (F64x2::from_array([fxqz[ix], fxqz[ix + 1]]) * s).to_array();
                    fxh[ix] = h0;
                    fxh[ix + 1] = h1;
                    fxqx[ix] = x0;
                    fxqx[ix + 1] = x1;
                    fxqz[ix] = z0;
                    fxqz[ix + 1] = z1;
                }
            }
            ix += 2;
        }
        if ix < width {
            scale_face_scalar(ix, al_r[ix - 1], al_r[ix], fxh, fxqx, fxqz);
        }
        scale_face_scalar(width, al_r[width - 1], al_r[0], fxh, fxqx, fxqz);
    }
}

fn scale_z_fluxes_simd(width: usize, height: usize, scratch: &mut SolverScratch) {
    let zero = F64x2::splat(0.0);
    let one = F64x2::splat(1.0);

    for iz in 0..=height {
        let frow = iz * width;
        let pos_row = if iz > 0 { (iz - 1) * width } else { 0 };
        let neg_row = if iz < height {
            iz * width
        } else {
            (height - 1) * width
        };
        let al_pos = &scratch.alpha[pos_row..pos_row + width];
        let al_neg = &scratch.alpha[neg_row..neg_row + width];
        let fzh = &mut scratch.fz_h[frow..frow + width];
        let fzqx = &mut scratch.fz_qx[frow..frow + width];
        let fzqz = &mut scratch.fz_qz[frow..frow + width];

        let mut ix = 0;
        while ix + 2 <= width {
            let fh = F64x2::from_array([fzh[ix], fzh[ix + 1]]);
            let nz = fh.ne(zero);
            if nz.any() {
                let a = F64x2::select(
                    fh.gt(zero),
                    F64x2::from_array([al_pos[ix], al_pos[ix + 1]]),
                    F64x2::from_array([al_neg[ix], al_neg[ix + 1]]),
                );
                let scale = nz & a.lt(one);
                if scale.any() {
                    let s = F64x2::select(scale, a, one);
                    let [h0, h1] = (fh * s).to_array();
                    let [x0, x1] = (F64x2::from_array([fzqx[ix], fzqx[ix + 1]]) * s).to_array();
                    let [z0, z1] = (F64x2::from_array([fzqz[ix], fzqz[ix + 1]]) * s).to_array();
                    fzh[ix] = h0;
                    fzh[ix + 1] = h1;
                    fzqx[ix] = x0;
                    fzqx[ix + 1] = x1;
                    fzqz[ix] = z0;
                    fzqz[ix + 1] = z1;
                }
            }
            ix += 2;
        }
        if ix < width {
            scale_face_scalar(ix, al_pos[ix], al_neg[ix], fzh, fzqx, fzqz);
        }
    }
}

/// Scales outgoing fluxes per donor cell using row slices and [`F64x2`].
pub(crate) fn apply_donor_positivity_scaling(
    width: usize,
    height: usize,
    dtdx: f64,
    h: &[f64],
    scratch: &mut SolverScratch,
) {
    compute_donor_alpha_simd(width, height, dtdx, h, scratch);
    scale_x_fluxes_simd(width, height, scratch);
    scale_z_fluxes_simd(width, height, scratch);
}

/// Scalar reference twin of [`apply_donor_positivity_scaling`].
pub(crate) fn apply_donor_positivity_scaling_scalar(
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
