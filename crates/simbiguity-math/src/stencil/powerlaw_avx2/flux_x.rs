//! 256-bit AVX2 X-face flux assembly for staggered-grid power-law diffusion.

#![allow(unsafe_code)]

use core::arch::x86_64::*;

use super::{eval_diffusivity_x4, scalar_diffusivity, StaggeredPowerLawParams};

#[target_feature(enable = "avx2")]
#[inline]
#[allow(clippy::too_many_arguments)]
unsafe fn flux_x_scalar_tail(
    p: &StaggeredPowerLawParams,
    ix_start: usize,
    x_stride: usize,
    inv_dx: f64,
    z_scale: f64,
    has_def: bool,
    has_sliding: bool,
    th_r: *const f64,
    sc: *const f64,
    sp: *const f64,
    sn: *const f64,
    fx: *mut f64,
    out_r: *mut f64,
    mut carry: f64,
    mut max_diff_v: __m256d,
) -> (f64, __m256d) {
    let h_dry = p.h_dry;
    let mut ix = ix_start;
    while ix < x_stride {
        let h0 = *th_r.add(ix);
        let h1 = *th_r.add(ix + 1);
        let f = if h0 <= h_dry && h1 <= h_dry {
            0.0
        } else {
            let hf = 0.5 * (h0 + h1);
            let sx = (*sc.add(ix + 1) - *sc.add(ix)) * inv_dx;
            let sz = ((*sn.add(ix) - *sp.add(ix)) + (*sn.add(ix + 1) - *sp.add(ix + 1))) * z_scale;
            let g2 = sx * sx + sz * sz;
            let d = scalar_diffusivity(
                hf,
                g2,
                h_dry,
                has_def,
                p.def_coeff,
                has_sliding,
                p.slide_coeff,
            );
            max_diff_v = _mm256_max_pd(max_diff_v, _mm256_set1_pd(d));
            -d * sx
        };
        *fx.add(ix) = f;
        if f > 0.0 {
            *out_r.add(ix) = carry + f;
            carry = 0.0;
        } else if f < 0.0 {
            *out_r.add(ix) = carry;
            carry = -f;
        } else {
            *out_r.add(ix) = carry;
            carry = 0.0;
        }
        ix += 1;
    }
    (carry, max_diff_v)
}

#[target_feature(enable = "avx2")]
#[inline(never)]
pub(super) unsafe fn flux_x_avx2<const BOTH: bool>(
    p: &StaggeredPowerLawParams,
    thickness: &[f64],
    surface: &[f64],
    flux_x: &mut [f64],
    outflow: &mut [f64],
) -> __m256d {
    let w = p.width;
    let h_rows = p.height;
    let x_stride = w - 1;
    let inv_dx = 1.0 / p.cell_size;
    let h_dry = p.h_dry;
    let has_def = BOTH || p.def_coeff > 0.0;
    let has_sliding = BOTH || p.slide_coeff > 0.0;

    let def_coeff_v = _mm256_set1_pd(p.def_coeff);
    let slide_coeff_v = _mm256_set1_pd(p.slide_coeff);
    let zero = _mm256_setzero_pd();
    let one = _mm256_set1_pd(1.0);
    let half = _mm256_set1_pd(0.5);
    let h_dry_v = _mm256_set1_pd(h_dry);
    let inv_dx_v = _mm256_set1_pd(inv_dx);
    let neg_zero = _mm256_set1_pd(-0.0);
    let mut max_diff_v = zero;

    for iz in 0..h_rows {
        let row = iz * w;
        let f_row = iz * x_stride;
        let row_prev = iz.saturating_sub(1) * w;
        let row_next = (iz + 1).min(h_rows - 1) * w;
        let z_scale = if iz > 0 && iz + 1 < h_rows {
            0.25 * inv_dx
        } else {
            0.5 * inv_dx
        };
        let z_scale_v = _mm256_set1_pd(z_scale);

        let th_r = thickness.as_ptr().add(row);
        let sc = surface.as_ptr().add(row);
        let sp = surface.as_ptr().add(row_prev);
        let sn = surface.as_ptr().add(row_next);
        let fx = flux_x.as_mut_ptr().add(f_row);
        let out_r = outflow.as_mut_ptr().add(row);

        let mut prev_neg_v = zero;
        let mut ix = 0usize;
        while ix + 4 <= x_stride {
            let h0 = _mm256_loadu_pd(th_r.add(ix));
            let h1 = _mm256_loadu_pd(th_r.add(ix + 1));
            let wet = _mm256_or_pd(
                _mm256_cmp_pd(h0, h_dry_v, _CMP_GT_OQ),
                _mm256_cmp_pd(h1, h_dry_v, _CMP_GT_OQ),
            );
            if _mm256_movemask_pd(wet) == 0 {
                _mm256_storeu_pd(fx.add(ix), zero);
                let rot_prev = _mm256_permute4x64_pd(prev_neg_v, 0b11_11_11_11);
                let out_v = _mm256_blend_pd(zero, _mm256_sub_pd(zero, rot_prev), 0b0001);
                _mm256_storeu_pd(out_r.add(ix), out_v);
                prev_neg_v = zero;
                ix += 4;
                continue;
            }
            let hf = _mm256_mul_pd(half, _mm256_add_pd(h0, h1));
            let sx = _mm256_mul_pd(
                _mm256_sub_pd(_mm256_loadu_pd(sc.add(ix + 1)), _mm256_loadu_pd(sc.add(ix))),
                inv_dx_v,
            );
            let d0 = _mm256_sub_pd(_mm256_loadu_pd(sn.add(ix)), _mm256_loadu_pd(sp.add(ix)));
            let d1 = _mm256_sub_pd(
                _mm256_loadu_pd(sn.add(ix + 1)),
                _mm256_loadu_pd(sp.add(ix + 1)),
            );
            let sz = _mm256_mul_pd(_mm256_add_pd(d0, d1), z_scale_v);
            let g2 = _mm256_add_pd(_mm256_mul_pd(sx, sx), _mm256_mul_pd(sz, sz));

            let d_tot = eval_diffusivity_x4::<BOTH>(
                hf,
                g2,
                wet,
                h_dry_v,
                zero,
                one,
                has_def,
                def_coeff_v,
                has_sliding,
                slide_coeff_v,
            );
            max_diff_v = _mm256_max_pd(max_diff_v, d_tot);
            let f = _mm256_blendv_pd(zero, _mm256_mul_pd(_mm256_xor_pd(d_tot, neg_zero), sx), wet);
            _mm256_storeu_pd(fx.add(ix), f);

            let pos = _mm256_blendv_pd(zero, f, _mm256_cmp_pd(f, zero, _CMP_GT_OQ));
            let neg = _mm256_blendv_pd(zero, f, _mm256_cmp_pd(f, zero, _CMP_LT_OQ));
            let neg_rot = _mm256_permute4x64_pd(neg, 0b10_01_00_11);
            let prev_rot = _mm256_permute4x64_pd(prev_neg_v, 0b11_11_11_11);
            let shifted_neg = _mm256_blend_pd(neg_rot, prev_rot, 0b0001);
            _mm256_storeu_pd(out_r.add(ix), _mm256_sub_pd(pos, shifted_neg));
            prev_neg_v = neg;
            ix += 4;
        }
        let carry_in = -_mm256_cvtsd_f64(_mm256_permute4x64_pd(prev_neg_v, 0b11_11_11_11));
        let (carry_out, next_max) = flux_x_scalar_tail(
            p,
            ix,
            x_stride,
            inv_dx,
            z_scale,
            has_def,
            has_sliding,
            th_r,
            sc,
            sp,
            sn,
            fx,
            out_r,
            carry_in,
            max_diff_v,
        );
        max_diff_v = next_max;
        *out_r.add(x_stride) = carry_out;
    }
    max_diff_v
}
