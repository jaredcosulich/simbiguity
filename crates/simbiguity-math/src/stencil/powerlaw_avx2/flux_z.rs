//! 256-bit AVX2 Z-face flux assembly for staggered-grid power-law diffusion.

#![allow(unsafe_code)]

use core::arch::x86_64::*;

use super::{eval_diffusivity_x4, scalar_diffusivity, StaggeredPowerLawParams};

#[derive(Clone, Copy)]
struct FluxZConsts {
    inv_dx: f64,
    has_def: bool,
    has_sliding: bool,
    def_coeff_v: __m256d,
    slide_coeff_v: __m256d,
    zero: __m256d,
    one: __m256d,
    half: __m256d,
    h_dry_v: __m256d,
    inv_dx_v: __m256d,
    q_inv_dx_v: __m256d,
    z_first_xscale_v: __m256d,
    z_last_xscale_v: __m256d,
    neg_zero: __m256d,
}

#[target_feature(enable = "avx2")]
#[inline]
#[allow(clippy::too_many_arguments)]
unsafe fn flux_z_wet_block4_avx2<const BOTH: bool>(
    c: &FluxZConsts,
    h0: __m256d,
    h1: __m256d,
    wet: __m256d,
    s0_c: __m256d,
    s1_c: __m256d,
    s0_prev: __m256d,
    s0_next: __m256d,
    s1_prev: __m256d,
    s1_next: __m256d,
    xscale_v: __m256d,
    fz_ptr: *mut f64,
    out0_ptr: *mut f64,
    out1_ptr: *mut f64,
    max_diff_v: __m256d,
) -> __m256d {
    let hf = _mm256_mul_pd(c.half, _mm256_add_pd(h0, h1));
    let sz = _mm256_mul_pd(_mm256_sub_pd(s1_c, s0_c), c.inv_dx_v);
    let dx0 = _mm256_sub_pd(s0_next, s0_prev);
    let dx1 = _mm256_sub_pd(s1_next, s1_prev);
    let sx = _mm256_mul_pd(_mm256_add_pd(dx0, dx1), xscale_v);
    let g2 = _mm256_add_pd(_mm256_mul_pd(sx, sx), _mm256_mul_pd(sz, sz));
    let d_tot = eval_diffusivity_x4::<BOTH>(
        hf,
        g2,
        wet,
        c.h_dry_v,
        c.zero,
        c.one,
        c.has_def,
        c.def_coeff_v,
        c.has_sliding,
        c.slide_coeff_v,
    );
    let next_max = _mm256_max_pd(max_diff_v, d_tot);
    let f = _mm256_blendv_pd(
        c.zero,
        _mm256_mul_pd(_mm256_xor_pd(d_tot, c.neg_zero), sz),
        wet,
    );
    _mm256_storeu_pd(fz_ptr, f);
    let pos = _mm256_blendv_pd(c.zero, f, _mm256_cmp_pd(f, c.zero, _CMP_GT_OQ));
    let neg = _mm256_blendv_pd(c.zero, f, _mm256_cmp_pd(f, c.zero, _CMP_LT_OQ));
    _mm256_storeu_pd(out0_ptr, _mm256_add_pd(_mm256_loadu_pd(out0_ptr), pos));
    _mm256_storeu_pd(out1_ptr, _mm256_sub_pd(_mm256_loadu_pd(out1_ptr), neg));
    next_max
}

#[target_feature(enable = "avx2")]
#[inline]
#[allow(clippy::too_many_arguments)]
unsafe fn flux_z_scalar_cell(
    p: &StaggeredPowerLawParams,
    c: &FluxZConsts,
    ix: usize,
    ix_prev: usize,
    ix_next: usize,
    x_scale: f64,
    th0: *const f64,
    th1: *const f64,
    s0: *const f64,
    s1: *const f64,
    fz: *mut f64,
    out0: *mut f64,
    out1: *mut f64,
    max_diff_v: __m256d,
) -> __m256d {
    let h0 = *th0.add(ix);
    let h1 = *th1.add(ix);
    if h0 <= p.h_dry && h1 <= p.h_dry {
        *fz.add(ix) = 0.0;
        return max_diff_v;
    }
    let hf = 0.5 * (h0 + h1);
    let sz = (*s1.add(ix) - *s0.add(ix)) * c.inv_dx;
    let sx =
        ((*s0.add(ix_next) - *s0.add(ix_prev)) + (*s1.add(ix_next) - *s1.add(ix_prev))) * x_scale;
    let g2 = sx * sx + sz * sz;
    let d = scalar_diffusivity(
        hf,
        g2,
        p.h_dry,
        c.has_def,
        p.def_coeff,
        c.has_sliding,
        p.slide_coeff,
    );
    let next_max = _mm256_max_pd(max_diff_v, _mm256_set1_pd(d));
    let f = -d * sz;
    *fz.add(ix) = f;
    if f > 0.0 {
        *out0.add(ix) += f;
    } else if f < 0.0 {
        *out1.add(ix) -= f;
    }
    next_max
}

#[target_feature(enable = "avx2")]
#[inline]
#[allow(clippy::too_many_arguments)]
unsafe fn flux_z_wide_row_avx2<const BOTH: bool>(
    p: &StaggeredPowerLawParams,
    c: &FluxZConsts,
    w: usize,
    th0: *const f64,
    th1: *const f64,
    s0: *const f64,
    s1: *const f64,
    fz: *mut f64,
    out0: *mut f64,
    out1: *mut f64,
    mut max_diff_v: __m256d,
) -> __m256d {
    let h0 = _mm256_loadu_pd(th0);
    let h1 = _mm256_loadu_pd(th1);
    let wet = _mm256_or_pd(
        _mm256_cmp_pd(h0, c.h_dry_v, _CMP_GT_OQ),
        _mm256_cmp_pd(h1, c.h_dry_v, _CMP_GT_OQ),
    );
    if _mm256_movemask_pd(wet) == 0 {
        _mm256_storeu_pd(fz, c.zero);
    } else {
        let s0_c = _mm256_loadu_pd(s0);
        let s1_c = _mm256_loadu_pd(s1);
        max_diff_v = flux_z_wet_block4_avx2::<BOTH>(
            c,
            h0,
            h1,
            wet,
            s0_c,
            s1_c,
            _mm256_permute4x64_pd(s0_c, 0b10_01_00_00),
            _mm256_loadu_pd(s0.add(1)),
            _mm256_permute4x64_pd(s1_c, 0b10_01_00_00),
            _mm256_loadu_pd(s1.add(1)),
            c.z_first_xscale_v,
            fz,
            out0,
            out1,
            max_diff_v,
        );
    }

    let mut ix = 4usize;
    let end_inner = w - 4;
    while ix + 4 <= end_inner {
        let h0 = _mm256_loadu_pd(th0.add(ix));
        let h1 = _mm256_loadu_pd(th1.add(ix));
        let wet = _mm256_or_pd(
            _mm256_cmp_pd(h0, c.h_dry_v, _CMP_GT_OQ),
            _mm256_cmp_pd(h1, c.h_dry_v, _CMP_GT_OQ),
        );
        if _mm256_movemask_pd(wet) == 0 {
            _mm256_storeu_pd(fz.add(ix), c.zero);
        } else {
            max_diff_v = flux_z_wet_block4_avx2::<BOTH>(
                c,
                h0,
                h1,
                wet,
                _mm256_loadu_pd(s0.add(ix)),
                _mm256_loadu_pd(s1.add(ix)),
                _mm256_loadu_pd(s0.add(ix - 1)),
                _mm256_loadu_pd(s0.add(ix + 1)),
                _mm256_loadu_pd(s1.add(ix - 1)),
                _mm256_loadu_pd(s1.add(ix + 1)),
                c.q_inv_dx_v,
                fz.add(ix),
                out0.add(ix),
                out1.add(ix),
                max_diff_v,
            );
        }
        ix += 4;
    }
    while ix < end_inner {
        max_diff_v = flux_z_scalar_cell(
            p,
            c,
            ix,
            ix - 1,
            ix + 1,
            0.25 * c.inv_dx,
            th0,
            th1,
            s0,
            s1,
            fz,
            out0,
            out1,
            max_diff_v,
        );
        ix += 1;
    }

    let h0 = _mm256_loadu_pd(th0.add(end_inner));
    let h1 = _mm256_loadu_pd(th1.add(end_inner));
    let wet = _mm256_or_pd(
        _mm256_cmp_pd(h0, c.h_dry_v, _CMP_GT_OQ),
        _mm256_cmp_pd(h1, c.h_dry_v, _CMP_GT_OQ),
    );
    if _mm256_movemask_pd(wet) == 0 {
        _mm256_storeu_pd(fz.add(end_inner), c.zero);
    } else {
        let s0_c = _mm256_loadu_pd(s0.add(end_inner));
        let s1_c = _mm256_loadu_pd(s1.add(end_inner));
        max_diff_v = flux_z_wet_block4_avx2::<BOTH>(
            c,
            h0,
            h1,
            wet,
            s0_c,
            s1_c,
            _mm256_loadu_pd(s0.add(end_inner - 1)),
            _mm256_permute4x64_pd(s0_c, 0b11_11_10_01),
            _mm256_loadu_pd(s1.add(end_inner - 1)),
            _mm256_permute4x64_pd(s1_c, 0b11_11_10_01),
            c.z_last_xscale_v,
            fz.add(end_inner),
            out0.add(end_inner),
            out1.add(end_inner),
            max_diff_v,
        );
    }
    max_diff_v
}

#[target_feature(enable = "avx2")]
#[inline(never)]
pub(super) unsafe fn flux_z_avx2<const BOTH: bool>(
    p: &StaggeredPowerLawParams,
    thickness: &[f64],
    surface: &[f64],
    flux_z: &mut [f64],
    outflow: &mut [f64],
    mut max_diff_v: __m256d,
) -> f64 {
    let w = p.width;
    let h_rows = p.height;
    let inv_dx = 1.0 / p.cell_size;
    let c = FluxZConsts {
        inv_dx,
        has_def: BOTH || p.def_coeff > 0.0,
        has_sliding: BOTH || p.slide_coeff > 0.0,
        def_coeff_v: _mm256_set1_pd(p.def_coeff),
        slide_coeff_v: _mm256_set1_pd(p.slide_coeff),
        zero: _mm256_setzero_pd(),
        one: _mm256_set1_pd(1.0),
        half: _mm256_set1_pd(0.5),
        h_dry_v: _mm256_set1_pd(p.h_dry),
        inv_dx_v: _mm256_set1_pd(inv_dx),
        q_inv_dx_v: _mm256_set1_pd(0.25 * inv_dx),
        z_first_xscale_v: _mm256_setr_pd(0.5 * inv_dx, 0.25 * inv_dx, 0.25 * inv_dx, 0.25 * inv_dx),
        z_last_xscale_v: _mm256_setr_pd(0.25 * inv_dx, 0.25 * inv_dx, 0.25 * inv_dx, 0.5 * inv_dx),
        neg_zero: _mm256_set1_pd(-0.0),
    };

    for iz in 0..(h_rows - 1) {
        let row0 = iz * w;
        let row1 = row0 + w;
        let th0 = thickness.as_ptr().add(row0);
        let th1 = thickness.as_ptr().add(row1);
        let s0 = surface.as_ptr().add(row0);
        let s1 = surface.as_ptr().add(row1);
        let fz = flux_z.as_mut_ptr().add(row0);
        let out0 = outflow.as_mut_ptr().add(row0);
        let out1 = outflow.as_mut_ptr().add(row1);

        if w >= 8 {
            max_diff_v = flux_z_wide_row_avx2::<BOTH>(
                p, &c, w, th0, th1, s0, s1, fz, out0, out1, max_diff_v,
            );
        } else {
            for ix in 0..w {
                let x_scale = if ix > 0 && ix + 1 < w {
                    0.25 * inv_dx
                } else {
                    0.5 * inv_dx
                };
                max_diff_v = flux_z_scalar_cell(
                    p,
                    &c,
                    ix,
                    ix.saturating_sub(1),
                    (ix + 1).min(w - 1),
                    x_scale,
                    th0,
                    th1,
                    s0,
                    s1,
                    fz,
                    out0,
                    out1,
                    max_diff_v,
                );
            }
        }
    }

    let lo128 = _mm256_castpd256_pd128(max_diff_v);
    let hi128 = _mm256_extractf128_pd::<1>(max_diff_v);
    let m128 = _mm_max_pd(lo128, hi128);
    let m_hi = _mm_unpackhi_pd(m128, m128);
    _mm_cvtsd_f64(_mm_max_sd(m128, m_hi))
}
