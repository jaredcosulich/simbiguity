//! 256-bit AVX2 outflow limiter and fused row divergence, mass-balance,
//! calving, and surface-update pass for staggered-grid power-law diffusion.

#![allow(unsafe_code)]

use core::arch::x86_64::*;

use super::{scalar_balance_rate, StaggeredPowerLawParams};

#[derive(Clone, Copy)]
struct RowUpdateConsts {
    sub_dt: f64,
    dt_over_dx: f64,
    w: usize,
    h_rows: usize,
    open_ends: bool,
    has_precip_scale: bool,
    zero: __m256d,
    neg_zero: __m256d,
    dtdx_v: __m256d,
    dt_v: __m256d,
    ela_v: __m256d,
    grad_v: __m256d,
    precip_v: __m256d,
    max_acc_v: __m256d,
    min_abl_v: __m256d,
    sec_yr_v: __m256d,
}

#[target_feature(enable = "avx2")]
#[inline(never)]
unsafe fn compute_outflow_limiter_avx2(
    n: usize,
    dt_over_dx: f64,
    outflow: &[f64],
    thickness: &[f64],
    scale: &mut [f64],
) {
    let zero = _mm256_setzero_pd();
    let one = _mm256_set1_pd(1.0);
    let dtdx_v = _mm256_set1_pd(dt_over_dx);

    let mut i = 0usize;
    while i + 4 <= n {
        let out = _mm256_loadu_pd(outflow.as_ptr().add(i));
        let h = _mm256_loadu_pd(thickness.as_ptr().add(i));
        let out_dh = _mm256_mul_pd(out, dtdx_v);
        let lim = _mm256_and_pd(
            _mm256_cmp_pd(out_dh, h, _CMP_GT_OQ),
            _mm256_cmp_pd(out_dh, zero, _CMP_GT_OQ),
        );
        if _mm256_movemask_pd(lim) == 0 {
            _mm256_storeu_pd(scale.as_mut_ptr().add(i), one);
        } else {
            let nz = _mm256_and_pd(lim, _mm256_cmp_pd(h, zero, _CMP_GT_OQ));
            let val = if _mm256_movemask_pd(nz) != 0 {
                let safe = _mm256_blendv_pd(one, out_dh, nz);
                _mm256_blendv_pd(one, _mm256_blendv_pd(zero, _mm256_div_pd(h, safe), nz), lim)
            } else {
                _mm256_blendv_pd(one, zero, lim)
            };
            _mm256_storeu_pd(scale.as_mut_ptr().add(i), val);
        }
        i += 4;
    }
    while i < n {
        let out_dh = *outflow.as_ptr().add(i) * dt_over_dx;
        let h_i = *thickness.as_ptr().add(i);
        *scale.as_mut_ptr().add(i) = if out_dh > h_i && out_dh > 0.0 {
            if h_i > 0.0 {
                h_i / out_dh
            } else {
                0.0
            }
        } else {
            1.0
        };
        i += 1;
    }
}

#[target_feature(enable = "avx2")]
#[inline]
unsafe fn scale_fz_row_avx2(
    c: &RowUpdateConsts,
    fz: *const f64,
    sc: *const f64,
    sc1: *const f64,
    fz_curr_ptr: *mut f64,
) {
    let mut k = 0usize;
    while k + 4 <= c.w {
        let f = _mm256_loadu_pd(fz.add(k));
        let s0 = _mm256_loadu_pd(sc.add(k));
        let s1 = _mm256_loadu_pd(sc1.add(k));
        let s = _mm256_blendv_pd(s1, s0, _mm256_cmp_pd(f, c.zero, _CMP_GT_OQ));
        _mm256_storeu_pd(
            fz_curr_ptr.add(k),
            _mm256_mul_pd(_mm256_mul_pd(f, s), c.dtdx_v),
        );
        k += 4;
    }
    while k < c.w {
        let f = *fz.add(k);
        let s = if f > 0.0 { *sc.add(k) } else { *sc1.add(k) };
        *fz_curr_ptr.add(k) = f * s * c.dt_over_dx;
        k += 1;
    }
}

#[target_feature(enable = "avx2")]
#[inline]
#[allow(clippy::too_many_arguments)]
unsafe fn update_open_boundary_row_avx2(
    c: &RowUpdateConsts,
    iz: usize,
    fx: *const f64,
    sc: *const f64,
    th: *mut f64,
    sf: *mut f64,
    bd: *const f64,
    fz_prev_ptr: *const f64,
    fz_curr_ptr: *const f64,
    calved_dh_sum: &mut f64,
) {
    let x_stride = c.w - 1;
    let mut fx_left_s = 0.0_f64;
    for ix in 0..c.w {
        let mut h = *th.add(ix) + fx_left_s;
        if ix < x_stride {
            let f_r = *fx.add(ix);
            let s = if f_r > 0.0 {
                *sc.add(ix)
            } else {
                *sc.add(ix + 1)
            };
            let fx_right_s = f_r * s * c.dt_over_dx;
            h -= fx_right_s;
            fx_left_s = fx_right_s;
        }
        if iz > 0 {
            h += *fz_prev_ptr.add(ix);
        }
        if iz + 1 < c.h_rows {
            h -= *fz_curr_ptr.add(ix);
        }
        if h > 0.0 {
            *calved_dh_sum += h;
            *th.add(ix) = 0.0;
        } else {
            *th.add(ix) = h;
        }
        *sf.add(ix) = *bd.add(ix) + *th.add(ix);
    }
}

#[target_feature(enable = "avx2")]
#[inline]
#[allow(clippy::too_many_arguments)]
unsafe fn update_edge_cell_avx2(
    p: &StaggeredPowerLawParams,
    c: &RowUpdateConsts,
    mut h: f64,
    iz: usize,
    ix: usize,
    th: *mut f64,
    sf: *mut f64,
    bd: *const f64,
    fz_prev_ptr: *const f64,
    fz_curr_ptr: *const f64,
    realized_dh_sum: &mut f64,
    calved_dh_sum: &mut f64,
) {
    if iz > 0 {
        h += *fz_prev_ptr.add(ix);
    }
    if iz + 1 < c.h_rows {
        h -= *fz_curr_ptr.add(ix);
    }
    if c.open_ends {
        if h > 0.0 {
            *calved_dh_sum += h;
            *th.add(ix) = 0.0;
        } else {
            *th.add(ix) = h;
        }
    } else {
        let h_cur = h.max(0.0);
        let dh_bal = scalar_balance_rate(*sf.add(ix), p) * c.sub_dt;
        let (h_next, r) = if h_cur + dh_bal <= 0.0 {
            (0.0, -h_cur)
        } else {
            (h_cur + dh_bal, dh_bal)
        };
        *th.add(ix) = h_next;
        *realized_dh_sum += r;
    }
    *sf.add(ix) = *bd.add(ix) + *th.add(ix);
}

#[target_feature(enable = "avx2")]
#[inline]
#[allow(clippy::too_many_arguments)]
unsafe fn update_interior_row_avx2(
    p: &StaggeredPowerLawParams,
    c: &RowUpdateConsts,
    iz: usize,
    fx: *const f64,
    sc: *const f64,
    th: *mut f64,
    sf: *mut f64,
    bd: *const f64,
    fz_prev_ptr: *const f64,
    fz_curr_ptr: *const f64,
    fx_left_in: f64,
    realized_dh_sum: &mut f64,
) -> f64 {
    let mut prev_fx_v = _mm256_set1_pd(fx_left_in);
    let mut ix = 1usize;
    while ix + 4 < c.w {
        let f_r = _mm256_loadu_pd(fx.add(ix));
        let s0 = _mm256_loadu_pd(sc.add(ix));
        let s1 = _mm256_loadu_pd(sc.add(ix + 1));
        let s = _mm256_blendv_pd(s1, s0, _mm256_cmp_pd(f_r, c.zero, _CMP_GT_OQ));
        let fx_right = _mm256_mul_pd(_mm256_mul_pd(f_r, s), c.dtdx_v);
        let fx_rot = _mm256_permute4x64_pd(fx_right, 0b10_01_00_11);
        let prev_rot = _mm256_permute4x64_pd(prev_fx_v, 0b11_11_11_11);
        let fx_left = _mm256_blend_pd(fx_rot, prev_rot, 0b0001);
        prev_fx_v = fx_right;

        let mut h = _mm256_sub_pd(
            _mm256_add_pd(_mm256_loadu_pd(th.add(ix)), fx_left),
            fx_right,
        );
        if iz > 0 {
            h = _mm256_add_pd(h, _mm256_loadu_pd(fz_prev_ptr.add(ix)));
        }
        if iz + 1 < c.h_rows {
            h = _mm256_sub_pd(h, _mm256_loadu_pd(fz_curr_ptr.add(ix)));
        }
        let h_cur = _mm256_max_pd(h, c.zero);
        let raw = _mm256_mul_pd(
            c.grad_v,
            _mm256_sub_pd(_mm256_loadu_pd(sf.add(ix)), c.ela_v),
        );
        let scaled = if c.has_precip_scale {
            _mm256_blendv_pd(
                raw,
                _mm256_mul_pd(raw, c.precip_v),
                _mm256_cmp_pd(raw, c.zero, _CMP_GT_OQ),
            )
        } else {
            raw
        };
        let clamped = _mm256_min_pd(_mm256_max_pd(scaled, c.min_abl_v), c.max_acc_v);
        let dh_bal = _mm256_mul_pd(_mm256_div_pd(clamped, c.sec_yr_v), c.dt_v);
        let sum_h = _mm256_add_pd(h_cur, dh_bal);
        let dep = _mm256_cmp_pd(sum_h, c.zero, _CMP_LE_OQ);
        let h_next = _mm256_blendv_pd(sum_h, c.zero, dep);
        let realized = _mm256_blendv_pd(dh_bal, _mm256_xor_pd(h_cur, c.neg_zero), dep);
        _mm256_storeu_pd(th.add(ix), h_next);
        _mm256_storeu_pd(
            sf.add(ix),
            _mm256_add_pd(_mm256_loadu_pd(bd.add(ix)), h_next),
        );
        let r_lo = _mm256_castpd256_pd128(realized);
        let r_hi = _mm256_extractf128_pd::<1>(realized);
        *realized_dh_sum += _mm_cvtsd_f64(r_lo);
        *realized_dh_sum += _mm_cvtsd_f64(_mm_unpackhi_pd(r_lo, r_lo));
        *realized_dh_sum += _mm_cvtsd_f64(r_hi);
        *realized_dh_sum += _mm_cvtsd_f64(_mm_unpackhi_pd(r_hi, r_hi));
        ix += 4;
    }

    let mut fx_left_s = _mm256_cvtsd_f64(_mm256_permute4x64_pd(prev_fx_v, 0b11_11_11_11));
    while ix < c.w - 1 {
        let f_r = *fx.add(ix);
        let s = if f_r > 0.0 {
            *sc.add(ix)
        } else {
            *sc.add(ix + 1)
        };
        let fx_right_s = f_r * s * c.dt_over_dx;
        let mut h = *th.add(ix) + fx_left_s - fx_right_s;
        fx_left_s = fx_right_s;
        if iz > 0 {
            h += *fz_prev_ptr.add(ix);
        }
        if iz + 1 < c.h_rows {
            h -= *fz_curr_ptr.add(ix);
        }
        let h_cur = h.max(0.0);
        let dh_bal = scalar_balance_rate(*sf.add(ix), p) * c.sub_dt;
        let (h_next, r) = if h_cur + dh_bal <= 0.0 {
            (0.0, -h_cur)
        } else {
            (h_cur + dh_bal, dh_bal)
        };
        *th.add(ix) = h_next;
        *sf.add(ix) = *bd.add(ix) + h_next;
        *realized_dh_sum += r;
        ix += 1;
    }
    fx_left_s
}

#[target_feature(enable = "avx2")]
#[inline(never)]
#[allow(clippy::too_many_arguments)]
pub(super) unsafe fn limiter_and_row_update_avx2(
    p: &StaggeredPowerLawParams,
    sub_dt: f64,
    bed: &[f64],
    thickness: &mut [f64],
    surface: &mut [f64],
    flux_x: &[f64],
    flux_z: &[f64],
    outflow: &mut [f64],
    scale: &mut [f64],
) -> (f64, f64) {
    let w = p.width;
    let h_rows = p.height;
    let x_stride = w - 1;
    let dt_over_dx = sub_dt / p.cell_size;

    compute_outflow_limiter_avx2(w * h_rows, dt_over_dx, outflow, thickness, scale);

    let c = RowUpdateConsts {
        sub_dt,
        dt_over_dx,
        w,
        h_rows,
        open_ends: p.boundary_mode != 0,
        has_precip_scale: (p.precip_scale - 1.0).abs() > 0.0,
        zero: _mm256_setzero_pd(),
        neg_zero: _mm256_set1_pd(-0.0),
        dtdx_v: _mm256_set1_pd(dt_over_dx),
        dt_v: _mm256_set1_pd(sub_dt),
        ela_v: _mm256_set1_pd(p.effective_ela),
        grad_v: _mm256_set1_pd(p.balance_gradient),
        precip_v: _mm256_set1_pd(p.precip_scale),
        max_acc_v: _mm256_set1_pd(p.max_accumulation),
        min_abl_v: _mm256_set1_pd(p.min_ablation),
        sec_yr_v: _mm256_set1_pd(p.seconds_per_year),
    };
    let open_all = p.boundary_mode == 1;
    let mut realized_dh_sum = 0.0_f64;
    let mut calved_dh_sum = 0.0_f64;

    let (fz_buf_a, fz_buf_b) = outflow[..2 * w].split_at_mut(w);
    let mut fz_prev_ptr = fz_buf_a.as_mut_ptr();
    let mut fz_curr_ptr = fz_buf_b.as_mut_ptr();

    for iz in 0..h_rows {
        let row = iz * w;
        let fx = flux_x.as_ptr().add(iz * x_stride);
        let sc = scale.as_ptr().add(row);
        let th = thickness.as_mut_ptr().add(row);
        let sf = surface.as_mut_ptr().add(row);
        let bd = bed.as_ptr().add(row);

        if iz + 1 < h_rows {
            scale_fz_row_avx2(
                &c,
                flux_z.as_ptr().add(row),
                sc,
                scale.as_ptr().add(row + w),
                fz_curr_ptr,
            );
        }

        if open_all && (iz == 0 || iz + 1 == h_rows) {
            update_open_boundary_row_avx2(
                &c,
                iz,
                fx,
                sc,
                th,
                sf,
                bd,
                fz_prev_ptr,
                fz_curr_ptr,
                &mut calved_dh_sum,
            );
            core::mem::swap(&mut fz_prev_ptr, &mut fz_curr_ptr);
            continue;
        }

        let fx0_raw = *fx;
        let fx0_s = fx0_raw * (if fx0_raw > 0.0 { *sc } else { *sc.add(1) }) * dt_over_dx;
        update_edge_cell_avx2(
            p,
            &c,
            *th - fx0_s,
            iz,
            0,
            th,
            sf,
            bd,
            fz_prev_ptr,
            fz_curr_ptr,
            &mut realized_dh_sum,
            &mut calved_dh_sum,
        );
        let fx_last_s = update_interior_row_avx2(
            p,
            &c,
            iz,
            fx,
            sc,
            th,
            sf,
            bd,
            fz_prev_ptr,
            fz_curr_ptr,
            fx0_s,
            &mut realized_dh_sum,
        );
        update_edge_cell_avx2(
            p,
            &c,
            *th.add(w - 1) + fx_last_s,
            iz,
            w - 1,
            th,
            sf,
            bd,
            fz_prev_ptr,
            fz_curr_ptr,
            &mut realized_dh_sum,
            &mut calved_dh_sum,
        );
        core::mem::swap(&mut fz_prev_ptr, &mut fz_curr_ptr);
    }

    (realized_dh_sum, calved_dh_sum)
}
