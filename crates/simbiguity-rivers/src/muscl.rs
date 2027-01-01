//! Second-order well-balanced MUSCL face-flux accumulators (Audusse et al. 2004 §3.2).
//!
//! Uses packed `minmod` slopes computed in [`crate::reconstruct`] to reconstruct interface
//! depths, free surfaces, beds, and velocities, evaluates Audusse hydrostatic-reconstructed
//! HLL fluxes with 2-wide SIMD, and applies the centered second-order bed-slope source term.

#[cfg(not(all(target_arch = "wasm32", not(target_feature = "simd128"))))]
use simbiguity_math::simd::F64x2;

use crate::field::Boundary;
use crate::reconstruct::{add_centered_bed_source_range, ghost_state, Slope4};
use crate::wetdry::{GRAVITY, H_DRY};

/// Scalar 1-lane Audusse hydrostatic-reconstructed HLL face flux + corrected
/// momenta `(f_h, mom_l, mom_r, f_t)` in exact IEEE-754 order matching `F64x2`.
#[cfg(all(target_arch = "wasm32", not(target_feature = "simd128")))]
#[inline(never)]
#[allow(clippy::too_many_arguments)]
pub(crate) fn scalar_audusse_corrected(
    z_l: f64,
    h_l: f64,
    u_l: f64,
    v_l: f64,
    z_r: f64,
    h_r: f64,
    u_r: f64,
    v_r: f64,
) -> (f64, f64, f64, f64) {
    let z_star = z_l.max(z_r);
    let hl_s = (h_l + (z_l - z_star)).max(0.0);
    let hr_s = (h_r + (z_r - z_star)).max(0.0);

    let wet_l = hl_s > H_DRY;
    let wet_r = hr_s > H_DRY;
    let cl_s = if wet_l {
        simbiguity_math::float::sqrt(GRAVITY * hl_s)
    } else {
        0.0
    };
    let cr_s = if wet_r {
        simbiguity_math::float::sqrt(GRAVITY * hr_s)
    } else {
        0.0
    };

    let u_star = 0.5 * (u_l + u_r) + cl_s - cr_s;
    let c_star = 0.5 * (cl_s + cr_s) + 0.25 * (u_l - u_r);
    let s_l_wet = (u_l - cl_s).min(u_star - c_star);
    let s_r_wet = (u_r + cr_s).max(u_star + c_star);
    let s_l = if wet_l {
        if wet_r {
            s_l_wet
        } else {
            u_l - cl_s
        }
    } else if wet_r {
        u_r - 2.0 * cr_s
    } else {
        0.0
    };
    let s_r = if wet_r {
        if wet_l {
            s_r_wet
        } else {
            u_r + cr_s
        }
    } else if wet_l {
        u_l + 2.0 * cl_s
    } else {
        0.0
    };
    let s_l_neg = s_l.min(0.0);
    let s_r_pos = s_r.max(0.0);
    let denom = s_r_pos - s_l_neg;
    let inv = if denom > 0.0 { 1.0 / denom } else { 0.0 };
    let sl_sr = s_l_neg * s_r_pos;

    let hu_l = hl_s * u_l;
    let hu_r = hr_s * u_r;
    let fl_mom_n = hu_l * u_l + (0.5 * GRAVITY) * hl_s * hl_s;
    let fr_mom_n = hu_r * u_r + (0.5 * GRAVITY) * hr_s * hr_s;
    let fl_mom_t = hu_l * v_l;
    let fr_mom_t = hu_r * v_r;

    let f_h = (s_r_pos * hu_l - s_l_neg * hu_r + sl_sr * (hr_s - hl_s)) * inv;
    let f_mn = (s_r_pos * fl_mom_n - s_l_neg * fr_mom_n + sl_sr * (hu_r - hu_l)) * inv;
    let f_mt = (s_r_pos * fl_mom_t - s_l_neg * fr_mom_t + sl_sr * (hr_s * v_r - hl_s * v_l)) * inv;
    let ml = f_mn + (0.5 * GRAVITY) * (h_l * h_l - hl_s * hl_s);
    let mr = f_mn + (0.5 * GRAVITY) * (h_r * h_r - hr_s * hr_s);
    (f_h, ml, mr, f_mt)
}

/// 2-wide SIMD Audusse hydrostatic-reconstructed HLL face flux plus hydrostatic
/// bed-slope momentum corrections `(f_h, mom_l, mom_r, f_t)`.
#[cfg(not(all(target_arch = "wasm32", not(target_feature = "simd128"))))]
#[inline(always)]
#[allow(clippy::too_many_arguments)]
fn face_audusse_corrected_x2(
    z_l: F64x2,
    h_l: F64x2,
    u_l: F64x2,
    v_l: F64x2,
    z_r: F64x2,
    h_r: F64x2,
    u_r: F64x2,
    v_r: F64x2,
) -> ([f64; 2], [f64; 2], [f64; 2], [f64; 2]) {
    let v_zero = F64x2::splat(0.0);
    let v_half = F64x2::splat(0.5);
    let v_quarter = F64x2::splat(0.25);
    let v_one = F64x2::splat(1.0);
    let v_two = F64x2::splat(2.0);
    let v_g = F64x2::splat(GRAVITY);
    let v_half_g = F64x2::splat(0.5 * GRAVITY);
    let v_hdry = F64x2::splat(H_DRY);

    let z_star = z_l.max(z_r);
    let hl_s = (h_l + (z_l - z_star)).max(v_zero);
    let hr_s = (h_r + (z_r - z_star)).max(v_zero);

    let wet_l = hl_s.gt(v_hdry);
    let wet_r = hr_s.gt(v_hdry);
    let cl_s = F64x2::select(wet_l, (v_g * hl_s).sqrt(), v_zero);
    let cr_s = F64x2::select(wet_r, (v_g * hr_s).sqrt(), v_zero);

    let u_star = v_half * (u_l + u_r) + cl_s - cr_s;
    let c_star = v_half * (cl_s + cr_s) + v_quarter * (u_l - u_r);
    let s_l_wet = (u_l - cl_s).min(u_star - c_star);
    let s_r_wet = (u_r + cr_s).max(u_star + c_star);
    let s_l = F64x2::select(
        wet_l,
        F64x2::select(wet_r, s_l_wet, u_l - cl_s),
        F64x2::select(wet_r, u_r - v_two * cr_s, v_zero),
    );
    let s_r = F64x2::select(
        wet_r,
        F64x2::select(wet_l, s_r_wet, u_r + cr_s),
        F64x2::select(wet_l, u_l + v_two * cl_s, v_zero),
    );
    let s_l_neg = s_l.min(v_zero);
    let s_r_pos = s_r.max(v_zero);
    let denom = s_r_pos - s_l_neg;
    let inv = F64x2::select(denom.gt(v_zero), v_one / denom, v_zero);
    let sl_sr = s_l_neg * s_r_pos;

    let hu_l = hl_s * u_l;
    let hu_r = hr_s * u_r;
    let fl_mom_n = hu_l * u_l + v_half_g * hl_s * hl_s;
    let fr_mom_n = hu_r * u_r + v_half_g * hr_s * hr_s;
    let fl_mom_t = hu_l * v_l;
    let fr_mom_t = hu_r * v_r;

    let f_h = (s_r_pos * hu_l - s_l_neg * hu_r + sl_sr * (hr_s - hl_s)) * inv;
    let f_mn = (s_r_pos * fl_mom_n - s_l_neg * fr_mom_n + sl_sr * (hu_r - hu_l)) * inv;
    let f_mt = (s_r_pos * fl_mom_t - s_l_neg * fr_mom_t + sl_sr * (hr_s * v_r - hl_s * v_l)) * inv;
    let ml = f_mn + v_half_g * (h_l * h_l - hl_s * hl_s);
    let mr = f_mn + v_half_g * (h_r * h_r - hr_s * hr_s);
    (
        f_h.to_array(),
        ml.to_array(),
        mr.to_array(),
        f_mt.to_array(),
    )
}

/// Scalar 1-lane MUSCL reconstruction + Audusse-HLL flux + hydrostatic
/// bed-slope momentum corrections `(f_h, mom_l, mom_r, f_t)`.
#[cfg(all(target_arch = "wasm32", not(target_feature = "simd128")))]
#[inline(never)]
#[allow(clippy::too_many_arguments)]
fn eval_muscl_face_x1(
    bed_l: f64,
    h_l_c: f64,
    vn_l_c: f64,
    vt_l_c: f64,
    sl: &Slope4,
    bed_r: f64,
    h_r_c: f64,
    vn_r_c: f64,
    vt_r_c: f64,
    sr: &Slope4,
    swap_uv: bool,
) -> (f64, f64, f64, f64) {
    let h_l = h_l_c + 0.5 * sl[0];
    let z_l = (bed_l + h_l_c + 0.5 * sl[1]) - h_l;
    let (sn_l, st_l) = if swap_uv {
        (sl[3], sl[2])
    } else {
        (sl[2], sl[3])
    };
    let (sn_r, st_r) = if swap_uv {
        (sr[3], sr[2])
    } else {
        (sr[2], sr[3])
    };
    let u_l = vn_l_c + 0.5 * sn_l;
    let v_l = vt_l_c + 0.5 * st_l;
    let h_r = h_r_c - 0.5 * sr[0];
    let z_r = (bed_r + h_r_c - 0.5 * sr[1]) - h_r;
    let u_r = vn_r_c - 0.5 * sn_r;
    let v_r = vt_r_c - 0.5 * st_r;
    scalar_audusse_corrected(z_l, h_l, u_l, v_l, z_r, h_r, u_r, v_r)
}

/// Scalar boundary helper delegating to [`eval_muscl_face_pair`] with zero
/// slopes on native and SIMD builds so only one HLL kernel is emitted.
#[cfg(not(all(target_arch = "wasm32", not(target_feature = "simd128"))))]
#[cfg_attr(target_arch = "wasm32", inline(never))]
#[allow(clippy::too_many_arguments)]
pub(crate) fn scalar_audusse_corrected(
    z_l: f64,
    h_l: f64,
    u_l: f64,
    v_l: f64,
    z_r: f64,
    h_r: f64,
    u_r: f64,
    v_r: f64,
) -> (f64, f64, f64, f64) {
    let zero = [0.0; 4];
    let (fh, ml, mr, ft) = eval_muscl_face_pair(
        F64x2::splat(z_l),
        F64x2::splat(h_l),
        F64x2::splat(u_l),
        F64x2::splat(v_l),
        &zero,
        &zero,
        F64x2::splat(z_r),
        F64x2::splat(h_r),
        F64x2::splat(u_r),
        F64x2::splat(v_r),
        &zero,
        &zero,
        false,
    );
    (fh[0], ml[0], mr[0], ft[0])
}

/// Evaluates two MUSCL-reconstructed Audusse-HLL faces from pre-loaded pairs,
/// returning `(f_h, mom_l, mom_r, f_t)`.
#[cfg(not(all(target_arch = "wasm32", not(target_feature = "simd128"))))]
#[cfg_attr(target_arch = "wasm32", inline(never))]
#[cfg_attr(not(target_arch = "wasm32"), inline(always))]
#[allow(clippy::too_many_arguments)]
fn eval_muscl_face_pair(
    bed_l: F64x2,
    hl_c: F64x2,
    vn_l: F64x2,
    vt_l: F64x2,
    sl0: &Slope4,
    sl1: &Slope4,
    bed_r: F64x2,
    hr_c: F64x2,
    vn_r: F64x2,
    vt_r: F64x2,
    sr0: &Slope4,
    sr1: &Slope4,
    swap_uv: bool,
) -> ([f64; 2], [f64; 2], [f64; 2], [f64; 2]) {
    let v_half = F64x2::splat(0.5);
    let h_l = hl_c + v_half * F64x2::new(sl0[0], sl1[0]);
    let z_l = (bed_l + hl_c + v_half * F64x2::new(sl0[1], sl1[1])) - h_l;
    let (sn_l, st_l) = if swap_uv {
        (F64x2::new(sl0[3], sl1[3]), F64x2::new(sl0[2], sl1[2]))
    } else {
        (F64x2::new(sl0[2], sl1[2]), F64x2::new(sl0[3], sl1[3]))
    };
    let u_l = vn_l + v_half * sn_l;
    let v_l = vt_l + v_half * st_l;

    let h_r = hr_c - v_half * F64x2::new(sr0[0], sr1[0]);
    let z_r = (bed_r + hr_c - v_half * F64x2::new(sr0[1], sr1[1])) - h_r;
    let (sn_r, st_r) = if swap_uv {
        (F64x2::new(sr0[3], sr1[3]), F64x2::new(sr0[2], sr1[2]))
    } else {
        (F64x2::new(sr0[2], sr1[2]), F64x2::new(sr0[3], sr1[3]))
    };
    let u_r = vn_r - v_half * sn_r;
    let v_r = vt_r - v_half * st_r;

    face_audusse_corrected_x2(z_l, h_l, u_l, v_l, z_r, h_r, u_r, v_r)
}

/// Evaluates all X-direction faces (west boundary, MUSCL interior, east boundary)
/// and adds the centered X bed-slope source term into `(dh_r, dhu_r, dhv_r)`.
#[cfg_attr(target_arch = "wasm32", inline(never))]
#[allow(clippy::too_many_arguments)]
pub(crate) fn accumulate_x_faces_row(
    west_bc: Boundary,
    east_bc: Boundary,
    bed_r: &[f64],
    d_r: &[f64],
    u_r: &[f64],
    v_r: &[f64],
    sx: &[Slope4],
    dh_r: &mut [f64],
    dhu_r: &mut [f64],
    dhv_r: &mut [f64],
) {
    let w = d_r
        .len()
        .min(bed_r.len())
        .min(u_r.len())
        .min(v_r.len())
        .min(sx.len())
        .min(dh_r.len())
        .min(dhu_r.len())
        .min(dhv_r.len());
    let (bed_r, d_r, u_r, v_r, sx) = (&bed_r[..w], &d_r[..w], &u_r[..w], &v_r[..w], &sx[..w]);
    let (dh_r, dhu_r, dhv_r) = (&mut dh_r[..w], &mut dhu_r[..w], &mut dhv_r[..w]);

    let (mut carry_h, mut carry_mr, mut carry_t) = {
        let (hi0, ui0, vi0) = (d_r[0], u_r[0], v_r[0]);
        let z_inner = if w > 1 { bed_r[1] } else { bed_r[0] };
        let (zg, hg, ug, vg) = ghost_state(west_bc, 1.0, bed_r[0], z_inner, hi0, ui0, vi0);
        let (mut fh, _, mr, ft) = scalar_audusse_corrected(zg, hg, ug, vg, bed_r[0], hi0, ui0, vi0);
        if matches!(west_bc, Boundary::Closed) {
            fh = 0.0;
        }
        (fh, mr, ft)
    };

    let n_faces = w - 1;
    #[cfg(all(target_arch = "wasm32", not(target_feature = "simd128")))]
    for x in 0..n_faces {
        let (fh, ml, mr, ft) = eval_muscl_face_x1(
            bed_r[x],
            d_r[x],
            u_r[x],
            v_r[x],
            &sx[x],
            bed_r[x + 1],
            d_r[x + 1],
            u_r[x + 1],
            v_r[x + 1],
            &sx[x + 1],
            false,
        );
        dh_r[x] = carry_h - fh;
        dhu_r[x] = carry_mr - ml;
        dhv_r[x] = carry_t - ft;
        carry_h = fh;
        carry_mr = mr;
        carry_t = ft;
    }
    #[cfg(not(all(target_arch = "wasm32", not(target_feature = "simd128"))))]
    {
        let mut x = 0;
        while x < n_faces {
            let pair = x + 1 < n_faces;
            let x1 = if pair { x + 1 } else { x };
            let (fh, mla, mra, ft) = eval_muscl_face_pair(
                F64x2::new(bed_r[x], bed_r[x1]),
                F64x2::new(d_r[x], d_r[x1]),
                F64x2::new(u_r[x], u_r[x1]),
                F64x2::new(v_r[x], v_r[x1]),
                &sx[x],
                &sx[x1],
                F64x2::new(bed_r[x + 1], bed_r[x1 + 1]),
                F64x2::new(d_r[x + 1], d_r[x1 + 1]),
                F64x2::new(u_r[x + 1], u_r[x1 + 1]),
                F64x2::new(v_r[x + 1], v_r[x1 + 1]),
                &sx[x + 1],
                &sx[x1 + 1],
                false,
            );
            dh_r[x] = carry_h - fh[0];
            dhu_r[x] = carry_mr - mla[0];
            dhv_r[x] = carry_t - ft[0];
            if pair {
                dh_r[x1] = fh[0] - fh[1];
                dhu_r[x1] = mra[0] - mla[1];
                dhv_r[x1] = ft[0] - ft[1];
                carry_h = fh[1];
                carry_mr = mra[1];
                carry_t = ft[1];
            } else {
                carry_h = fh[0];
                carry_mr = mra[0];
                carry_t = ft[0];
            }
            x += 2;
        }
    }

    let last = w - 1;
    let (hi, ui, vi, zi) = (d_r[last], u_r[last], v_r[last], bed_r[last]);
    let z_inner = if w > 1 { bed_r[last - 1] } else { zi };
    let (zg, hg, ug, vg) = ghost_state(east_bc, -1.0, zi, z_inner, hi, ui, vi);
    let (mut fh, ml, _, ft) = scalar_audusse_corrected(zi, hi, ui, vi, zg, hg, ug, vg);
    if matches!(east_bc, Boundary::Closed) {
        fh = 0.0;
    }
    dh_r[last] = carry_h - fh;
    dhu_r[last] = carry_mr - ml;
    dhv_r[last] = carry_t - ft;

    if last > 1 {
        add_centered_bed_source_range(1, last, bed_r, d_r, sx, dhu_r);
    }
}

/// Evaluates MUSCL Z-direction interior faces between row `z - 1` (`_p`) and
/// row `z` (`_c`), subtracting from `prev` and adding to `cur` ring slots.
#[cfg_attr(target_arch = "wasm32", inline(never))]
#[allow(clippy::too_many_arguments)]
pub(crate) fn accumulate_z_faces_pair(
    bed_p: &[f64],
    bed_c: &[f64],
    d_p: &[f64],
    d_c: &[f64],
    u_p: &[f64],
    u_c: &[f64],
    v_p: &[f64],
    v_c: &[f64],
    sz_p: &[Slope4],
    sz_c: &[Slope4],
    dh_prev: &mut [f64],
    dhu_prev: &mut [f64],
    dhv_prev: &mut [f64],
    dh_cur: &mut [f64],
    dhu_cur: &mut [f64],
    dhv_cur: &mut [f64],
) {
    let w = d_c
        .len()
        .min(bed_p.len())
        .min(bed_c.len())
        .min(d_p.len())
        .min(u_p.len())
        .min(u_c.len())
        .min(v_p.len())
        .min(v_c.len())
        .min(sz_p.len())
        .min(sz_c.len())
        .min(dh_prev.len())
        .min(dhu_prev.len())
        .min(dhv_prev.len())
        .min(dh_cur.len())
        .min(dhu_cur.len())
        .min(dhv_cur.len());
    let (bed_p, bed_c, d_p, d_c) = (&bed_p[..w], &bed_c[..w], &d_p[..w], &d_c[..w]);
    let (u_p, u_c, v_p, v_c) = (&u_p[..w], &u_c[..w], &v_p[..w], &v_c[..w]);
    let (sz_p, sz_c) = (&sz_p[..w], &sz_c[..w]);
    let (dh_prev, dhu_prev, dhv_prev) = (&mut dh_prev[..w], &mut dhu_prev[..w], &mut dhv_prev[..w]);
    let (dh_cur, dhu_cur, dhv_cur) = (&mut dh_cur[..w], &mut dhu_cur[..w], &mut dhv_cur[..w]);

    #[cfg(all(target_arch = "wasm32", not(target_feature = "simd128")))]
    for x in 0..w {
        let (fh, ml, mr, ft) = eval_muscl_face_x1(
            bed_p[x], d_p[x], v_p[x], u_p[x], &sz_p[x], bed_c[x], d_c[x], v_c[x], u_c[x], &sz_c[x],
            true,
        );
        dh_prev[x] -= fh;
        dhv_prev[x] -= ml;
        dhu_prev[x] -= ft;
        dh_cur[x] += fh;
        dhv_cur[x] += mr;
        dhu_cur[x] += ft;
    }
    #[cfg(not(all(target_arch = "wasm32", not(target_feature = "simd128"))))]
    {
        let mut x = 0;
        while x < w {
            let pair = x + 1 < w;
            let x1 = if pair { x + 1 } else { x };
            let (fh, mla, mra, ft) = eval_muscl_face_pair(
                F64x2::new(bed_p[x], bed_p[x1]),
                F64x2::new(d_p[x], d_p[x1]),
                F64x2::new(v_p[x], v_p[x1]),
                F64x2::new(u_p[x], u_p[x1]),
                &sz_p[x],
                &sz_p[x1],
                F64x2::new(bed_c[x], bed_c[x1]),
                F64x2::new(d_c[x], d_c[x1]),
                F64x2::new(v_c[x], v_c[x1]),
                F64x2::new(u_c[x], u_c[x1]),
                &sz_c[x],
                &sz_c[x1],
                true,
            );
            dh_prev[x] -= fh[0];
            dhv_prev[x] -= mla[0];
            dhu_prev[x] -= ft[0];
            dh_cur[x] += fh[0];
            dhv_cur[x] += mra[0];
            dhu_cur[x] += ft[0];
            if pair {
                dh_prev[x1] -= fh[1];
                dhv_prev[x1] -= mla[1];
                dhu_prev[x1] -= ft[1];
                dh_cur[x1] += fh[1];
                dhv_cur[x1] += mra[1];
                dhu_cur[x1] += ft[1];
            }
            x += 2;
        }
    }
}

#[cfg(test)]
mod tests {
    use alloc::vec;

    use super::*;
    use crate::reconstruct::{compute_slopes_3slice, compute_x_slopes_row};

    /// Computes exact linear slopes on smooth wet profiles and zeroes dry depth/velocity slopes.
    #[test]
    fn compute_slopes_3slice_recovers_linear_slopes_and_zeros_dry() {
        let bed_m = [0.0, 0.1, 0.2];
        let bed_c = [0.1, 0.2, 0.3];
        let bed_p = [0.2, 0.3, 0.4];
        let d_m = [1.0, 0.0, 0.5];
        let d_c = [1.2, 0.0, 0.3];
        let d_p = [1.4, 0.0, 0.1];
        let u_m = [1.0, 0.0, 2.0];
        let u_c = [1.5, 0.0, 1.5];
        let u_p = [2.0, 0.0, 1.0];
        let z0 = [0.0; 3];
        let mut out = [[0.0; 4]; 3];
        compute_slopes_3slice(
            &bed_m, &bed_c, &bed_p, &d_m, &d_c, &d_p, &u_m, &u_c, &u_p, &z0, &z0, &z0, &mut out,
        );
        assert!((out[0][0] - 0.2).abs() < 1e-14);
        assert!((out[0][1] - 0.3).abs() < 1e-14);
        assert!((out[0][2] - 0.5).abs() < 1e-14);
        assert_eq!(out[1][0], 0.0);
        assert!((out[1][1] - 0.1).abs() < 1e-14);
        assert_eq!(out[1][2], 0.0);
    }

    /// SIMD face_audusse_corrected_x2 matches scalar Audusse hydrostatic + HLL flux.
    #[test]
    fn face_audusse_corrected_x2_matches_scalar() {
        use crate::hll::hll_flux;
        use crate::reconstruct::{bed_slope_correction, hydrostatic_reconstruct};
        let r0 = hydrostatic_reconstruct(0.2, 0.8, 0.5, 0.6);
        let fl0 = hll_flux(r0.h_l, 0.5, -0.3, r0.h_r, 0.2, 0.4);
        let r1 = hydrostatic_reconstruct(0.1, 0.4, 0.8, 0.0);
        let fl1 = hll_flux(r1.h_l, 0.9, 0.1, r1.h_r, 0.0, 0.0);
        let (fh, mla, mra, ft) = face_audusse_corrected_x2(
            F64x2::new(0.2, 0.1),
            F64x2::new(0.8, 0.4),
            F64x2::new(0.5, 0.9),
            F64x2::new(-0.3, 0.1),
            F64x2::new(0.5, 0.8),
            F64x2::new(0.6, 0.0),
            F64x2::new(0.2, 0.0),
            F64x2::new(0.4, 0.0),
        );
        assert!((fh[0] - fl0.h).abs() < 1e-13);
        assert!((mla[0] - (fl0.mom_n + bed_slope_correction(0.8, r0.h_l))).abs() < 1e-13);
        assert!((mra[0] - (fl0.mom_n + bed_slope_correction(0.6, r0.h_r))).abs() < 1e-13);
        assert!((ft[0] - fl0.mom_t).abs() < 1e-13);

        assert!((fh[1] - fl1.h).abs() < 1e-13);
        assert!((mla[1] - (fl1.mom_n + bed_slope_correction(0.4, r1.h_l))).abs() < 1e-13);
        assert!((mra[1] - (fl1.mom_n + bed_slope_correction(0.0, r1.h_r))).abs() < 1e-13);
        assert!((ft[1] - fl1.mom_t).abs() < 1e-13);
    }

    /// X-direction MUSCL flux plus centered bed-slope source cancels to machine zero
    /// for a lake at rest over a parabolic bowl with wet-dry shorelines.
    #[test]
    fn muscl_x_lake_at_rest_cancels_over_parabolic_shoreline() {
        let w = 21;
        let mut bed = vec![0.0; w];
        let mut depth = vec![0.0; w];
        for i in 0..w {
            let x = -2.0 + (i as f64) * 0.2;
            bed[i] = 0.5 * (x * x - 1.0);
            depth[i] = (0.0 - bed[i]).max(0.0);
        }
        let u = vec![0.0; w];
        let v = vec![0.0; w];
        let mut sx = vec![[0.0; 4]; w];
        compute_x_slopes_row(&bed, &depth, &u, &v, &mut sx);

        let mut dh = vec![0.0; w];
        let mut dhu = vec![0.0; w];
        let mut dhv = vec![0.0; w];
        accumulate_x_faces_row(
            Boundary::Closed,
            Boundary::Closed,
            &bed,
            &depth,
            &u,
            &v,
            &sx,
            &mut dh,
            &mut dhu,
            &mut dhv,
        );
        for i in 0..w {
            assert!(dh[i].abs() <= 1e-14, "cell {i} dh={}", dh[i]);
            assert!(dhu[i].abs() <= 1e-13, "cell {i} dhu={}", dhu[i]);
            assert!(dhv[i].abs() <= 1e-14, "cell {i} dhv={}", dhv[i]);
        }
    }

    /// Z-direction MUSCL slopes, faces, and centered bed-slope source preserve
    /// lake at rest across a sloped channel with dry banks.
    #[test]
    fn muscl_z_lake_at_rest_cancels_across_sloped_rows() {
        let w = 5;
        let bed_0: [f64; 5] = [0.2, 0.2, 0.2, 0.2, 0.2];
        let bed_1: [f64; 5] = [-0.2, -0.3, -0.1, -0.25, -0.15];
        let bed_2: [f64; 5] = [-0.6, -0.5, -0.4, -0.55, -0.45];
        let d_0 = [0.0; 5];
        let d_1: [f64; 5] = core::array::from_fn(|i| (-bed_1[i]).max(0.0));
        let d_2: [f64; 5] = core::array::from_fn(|i| (-bed_2[i]).max(0.0));
        let z0 = [0.0; 5];
        let mut sz = [[0.0; 4]; 5];
        compute_slopes_3slice(
            &bed_0, &bed_1, &bed_2, &d_0, &d_1, &d_2, &z0, &z0, &z0, &z0, &z0, &z0, &mut sz,
        );
        for s in &sz[..w] {
            assert_eq!(s[1], 0.0);
        }
        let sz_zero = [[0.0; 4]; 5];
        let (mut dh_p, mut dhu_p, mut dhv_p) = ([0.0; 5], [0.0; 5], [0.0; 5]);
        let (mut dh_c, mut dhu_c, mut dhv_c) = ([0.0; 5], [0.0; 5], [0.0; 5]);
        let (mut dh_2, mut dhu_2, mut dhv_2) = ([0.0; 5], [0.0; 5], [0.0; 5]);
        accumulate_z_faces_pair(
            &bed_0, &bed_1, &d_0, &d_1, &z0, &z0, &z0, &z0, &sz_zero, &sz, &mut dh_p, &mut dhu_p,
            &mut dhv_p, &mut dh_c, &mut dhu_c, &mut dhv_c,
        );
        accumulate_z_faces_pair(
            &bed_1, &bed_2, &d_1, &d_2, &z0, &z0, &z0, &z0, &sz, &sz_zero, &mut dh_c, &mut dhu_c,
            &mut dhv_c, &mut dh_2, &mut dhu_2, &mut dhv_2,
        );
        add_centered_bed_source_range(0, w, &bed_1, &d_1, &sz, &mut dhv_c);
        for i in 0..w {
            assert!(dh_c[i].abs() <= 1e-14, "col {i} dh={}", dh_c[i]);
            assert!(dhv_c[i].abs() <= 1e-13, "col {i} dhv={}", dhv_c[i]);
        }
    }
}
