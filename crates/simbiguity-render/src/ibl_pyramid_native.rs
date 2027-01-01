//! Native (non-WASM) SIMD-accelerated GGX prefiltering for octahedral mip
//! pyramids, using compact `[f64; 3]` box mips and ground-hemisphere fast paths.

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_math::simd::F64x2;
use simbiguity_math::{clamp_f64, float, Vec3};

use crate::brdf::PI;
use crate::ibl_pyramid::{
    basis_fast, oct_decode_fast, oct_encode_unit_uv, van_der_corput, wrap_oct_border, write_px,
};
use crate::ibl_pyramid_sample::oct_pyramid_mip_rect;

const GGX_SAMPLES: usize = 32;

#[derive(Clone, Copy)]
struct GgxSample {
    lx: f64,
    ly: f64,
    lz: f64,
    sin_t: f64,
    y_lim: f64,
    off0: usize,
    stride0: usize,
    inner0_f: f64,
    mw0: f64,
    off1: usize,
    stride1: usize,
    inner1_f: f64,
    mw1: f64,
}

impl GgxSample {
    const ZERO: Self = Self {
        lx: 0.0,
        ly: 0.0,
        lz: 0.0,
        sin_t: 0.0,
        y_lim: -2.0,
        off0: 0,
        stride0: 0,
        inner0_f: 0.0,
        mw0: 0.0,
        off1: 0,
        stride1: 0,
        inner1_f: 0.0,
        mw1: 0.0,
    };
}

struct CompactBoxMips {
    texels: Vec<[f64; 3]>,
    meta: Vec<(usize, usize, u32)>,
    ground_rgb: [f64; 3],
    mip_y_limit: [f64; 16],
}

#[inline(always)]
fn oct_encode_unit_uv_x2(lx: F64x2, ly: F64x2, lz: F64x2) -> (F64x2, F64x2) {
    let zero = F64x2::splat(0.0);
    let one = F64x2::splat(1.0);
    let neg_one = F64x2::splat(-1.0);
    let half = F64x2::splat(0.5);
    let l1 = lx.abs() + ly.abs() + lz.abs();
    let inv = one / l1;
    let u = lx * inv;
    let v = ly * inv;
    let su = F64x2::select(u.lt(zero), neg_one, one);
    let sv = F64x2::select(v.lt(zero), neg_one, one);
    let fu = (one - v.abs()) * su;
    let fv = (one - u.abs()) * sv;
    let pos_z = lz.ge(zero);
    let ou = F64x2::select(pos_z, u, fu);
    let ov = F64x2::select(pos_z, v, fv);
    (ou * half + half, ov * half + half)
}

#[inline(always)]
#[allow(clippy::too_many_arguments)]
fn sample_mip_bilinear_f64(
    compact: &[[f64; 3]],
    off: usize,
    stride: usize,
    inner_f: f64,
    mw: f64,
    u: f64,
    v: f64,
    out_rg: &mut F64x2,
    out_b: &mut f64,
) {
    let fx = 0.5 + u * inner_f;
    let fy = 0.5 + v * inner_f;
    let x0 = fx as i32;
    let y0 = fy as i32;
    let r0 = off
        .wrapping_add((y0 as usize).wrapping_mul(stride))
        .wrapping_add(x0 as usize);
    let end = r0.wrapping_add(stride).wrapping_add(2);
    if end <= compact.len() && r0 < end {
        let win = &compact[r0..end];
        let p00 = &win[0];
        let mw_v = F64x2::splat(mw);
        let tx = fx - f64::from(x0);
        let ty = fy - f64::from(y0);
        let tx_v = F64x2::splat(tx);
        let ty_v = F64x2::splat(ty);
        let p10 = &win[1];
        let p01 = &win[stride];
        let p11 = &win[stride + 1];
        let rg00 = F64x2::new(p00[0], p00[1]);
        let rg10 = F64x2::new(p10[0], p10[1]);
        let rg01 = F64x2::new(p01[0], p01[1]);
        let rg11 = F64x2::new(p11[0], p11[1]);
        let top_rg = rg00 + (rg10 - rg00) * tx_v;
        let bot_rg = rg01 + (rg11 - rg01) * tx_v;
        *out_rg += (top_rg + (bot_rg - top_rg) * ty_v) * mw_v;
        let top_b = p00[2] + (p10[2] - p00[2]) * tx;
        let bot_b = p01[2] + (p11[2] - p01[2]) * tx;
        *out_b += (top_b + (bot_b - top_b) * ty) * mw;
    }
}

#[inline(always)]
fn sample_ggx_taps(
    compact: &[[f64; 3]],
    s: &GgxSample,
    su: f64,
    sv: f64,
    sum_rg: &mut F64x2,
    sum_b: &mut f64,
) {
    if s.mw0 > 0.0 {
        sample_mip_bilinear_f64(
            compact, s.off0, s.stride0, s.inner0_f, s.mw0, su, sv, sum_rg, sum_b,
        );
    }
    if s.mw1 > 0.0 {
        sample_mip_bilinear_f64(
            compact, s.off1, s.stride1, s.inner1_f, s.mw1, su, sv, sum_rg, sum_b,
        );
    }
}

#[inline(never)]
fn pack_compact_box_mips(
    box_buf: &[f32],
    bw: usize,
    mips: u32,
    top: u32,
    start_mip: u32,
) -> CompactBoxMips {
    let mut meta = vec![(0usize, 0usize, 0u32); mips as usize];
    let mut total = 0usize;
    for m in start_mip..mips {
        let (_, _, inner, tile) = oct_pyramid_mip_rect(top, m);
        let t = tile as usize;
        meta[m as usize] = (total, t, inner);
        total += t * t;
    }
    let mut compact = vec![[0.0f64; 3]; total];
    let (grx, gry, g_in, _) = oct_pyramid_mip_rect(top, mips - 1);
    let goff = ((gry as usize + 1) * bw + grx as usize + 1 + (g_in as usize / 2)) * 4;
    let ground_rgb = [
        f64::from(box_buf[goff]),
        f64::from(box_buf[goff + 1]),
        f64::from(box_buf[goff + 2]),
    ];
    let mut mip_y_limit = [-2.0_f64; 16];

    for m in start_mip..mips.min(16) {
        let (rx, ry, inner, tile) = oct_pyramid_mip_rect(top, m);
        let (off, stride, _) = meta[m as usize];
        let t = tile as usize;
        let bx = rx as usize;
        let by = ry as usize;
        for y in 0..t {
            let src_row = (by + y) * bw + bx;
            let dst_row = off + y * stride;
            for x in 0..t {
                let s = (src_row + x) * 4;
                compact[dst_row + x] = [
                    f64::from(box_buf[s]),
                    f64::from(box_buf[s + 1]),
                    f64::from(box_buf[s + 2]),
                ];
            }
        }
        let inner_f = f64::from(inner);
        let cell_pad = 3.0 / inner_f;
        let mut y_lim = 1.0_f64;
        for y in 0..(t - 1) {
            let v_lo = (((y as f64 - 0.5) / inner_f).clamp(0.0, 1.0)) * 2.0 - 1.0;
            if v_lo > y_lim + cell_pad {
                continue;
            }
            let r0 = off + y * stride;
            let r1 = r0 + stride;
            for x in 0..(t - 1) {
                let is_ground = compact[r0 + x] == ground_rgb
                    && compact[r0 + x + 1] == ground_rgb
                    && compact[r1 + x] == ground_rgb
                    && compact[r1 + x + 1] == ground_rgb;
                if !is_ground {
                    let u_c = (((x as f64) / inner_f).clamp(0.0, 1.0)) * 2.0 - 1.0;
                    let safe_y = oct_decode_fast(u_c, v_lo).y - cell_pad;
                    if safe_y < y_lim {
                        y_lim = safe_y;
                    }
                }
            }
        }
        mip_y_limit[m as usize] = y_lim;
    }
    CompactBoxMips {
        texels: compact,
        meta,
        ground_rgb,
        mip_y_limit,
    }
}

fn ggx_src_lod(cos_h2: f64, a2: f64, inv_n: f64, omega_p: f64, max_lod: f64) -> f64 {
    let denom = cos_h2 * (a2 - 1.0) + 1.0;
    let d_h = a2 / (PI * denom * denom).max(1e-12);
    let pdf_l = (0.25 * d_h).max(1e-8);
    let ratio = ((inv_n / pdf_l) / omega_p).max(1.0);
    let bits = ratio.to_bits();
    let exp = ((bits >> 52) & 0x7ff) as i32 - 1023;
    let frac = ((bits & 0x000f_ffff_ffff_ffff) as f64) * (1.0 / 4_503_599_627_370_496.0);
    clamp_f64(0.5 * (f64::from(exp) + frac), 0.0, max_lod)
}

fn needs_mip0_for_ggx(omega_p: f64, max_lod: f64, inv_max_lod: f64, inv_n: f64) -> bool {
    let a = (inv_max_lod * inv_max_lod).max(1e-4);
    let a2 = a * a;
    let u1 = 0.5 * inv_n;
    let cos_h2 = clamp_f64((1.0 - u1) / (1.0 + (a2 - 1.0) * u1), 0.0, 1.0);
    ggx_src_lod(cos_h2, a2, inv_n, omega_p, max_lod) < 1.0
}

#[allow(clippy::too_many_arguments)]
fn build_ggx_samples_native(
    mip: u32,
    omega_p: f64,
    m_max: u32,
    max_lod: f64,
    inv_max_lod: f64,
    mip_meta: &[(usize, usize, u32)],
    mip_y_limit: &[f64; 16],
) -> ([GgxSample; GGX_SAMPLES], usize, [f64; GGX_SAMPLES + 1]) {
    let inv_n = 1.0 / (GGX_SAMPLES as f64);
    let roughness = f64::from(mip) * inv_max_lod;
    let a = (roughness * roughness).max(1e-4);
    let a2 = a * a;
    let mut samples = [GgxSample::ZERO; GGX_SAMPLES];
    let mut n_active = 0usize;

    for s in 0..(GGX_SAMPLES as u32) {
        let u1 = (f64::from(s) + 0.5) * inv_n;
        let u2 = van_der_corput(s);
        let cos_h2 = clamp_f64((1.0 - u1) / (1.0 + (a2 - 1.0) * u1), 0.0, 1.0);
        let lz = 2.0 * cos_h2 - 1.0;
        if lz <= 0.0 {
            continue;
        }
        let cos_h = float::sqrt(cos_h2);
        let sin_h = float::sqrt((1.0 - cos_h2).max(0.0));
        let (sp, cp) = float::sin_cos(2.0 * PI * u2);
        let src_lod = ggx_src_lod(cos_h2, a2, inv_n, omega_p, max_lod);
        let lod = clamp_f64(src_lod * inv_max_lod, 0.0, 1.0) * max_lod;
        let m0 = (lod as u32).min(m_max);
        let m1 = (m0 + 1).min(m_max);
        let mfrac = lod - f64::from(m0);
        let (off0, stride0, in0) = mip_meta[m0 as usize];
        let (off1, stride1, in1) = mip_meta[m1 as usize];
        let mw0 = if 1.0 - mfrac > 1e-6 {
            (1.0 - mfrac) * lz
        } else {
            0.0
        };
        let mw1 = if mfrac > 1e-6 { mfrac * lz } else { 0.0 };
        let mut y_lim = 1.0_f64;
        if mw0 > 0.0 && (m0 as usize) < 16 {
            y_lim = y_lim.min(mip_y_limit[m0 as usize]);
        }
        if mw1 > 0.0 && (m1 as usize) < 16 {
            y_lim = y_lim.min(mip_y_limit[m1 as usize]);
        }
        let two_ch_sh = 2.0 * cos_h * sin_h;
        samples[n_active] = GgxSample {
            lx: two_ch_sh * cp,
            ly: two_ch_sh * sp,
            lz,
            sin_t: two_ch_sh,
            y_lim,
            off0,
            stride0,
            inner0_f: f64::from(in0),
            mw0,
            off1,
            stride1,
            inner1_f: f64::from(in1),
            mw1,
        };
        n_active += 1;
    }

    let mut prefix_w = [0.0f64; GGX_SAMPLES + 1];
    for (i, s) in samples[..n_active].iter().enumerate() {
        prefix_w[i + 1] = prefix_w[i] + s.lz;
    }
    (samples, n_active, prefix_w)
}

#[inline(always)]
#[allow(clippy::too_many_arguments)]
fn eval_ggx_texel_native(
    r: Vec3,
    box_buf: &[f32],
    bw: usize,
    top: u32,
    top_f: f64,
    compact: &[[f64; 3]],
    ground_rgb: [f64; 3],
    active: &[GgxSample],
    prefix_w: &[f64; GGX_SAMPLES + 1],
    inv_w_sum: f64,
    first_y_lim: f64,
) -> [f64; 3] {
    let n_active = active.len();
    let mut skip_k = 0usize;
    if r.y < first_y_lim && inv_w_sum > 0.0 {
        let r_horiz = float::sqrt((1.0 - r.y * r.y).max(0.0));
        while skip_k < n_active {
            let s = &active[skip_k];
            if r.y * s.lz + r_horiz * s.sin_t < s.y_lim {
                skip_k += 1;
            } else {
                break;
            }
        }
        if skip_k == n_active {
            return ground_rgb;
        }
    }

    let (t, b) = basis_fast(r);
    let tx = F64x2::splat(t.x);
    let ty = F64x2::splat(t.y);
    let tz = F64x2::splat(t.z);
    let bx_v = F64x2::splat(b.x);
    let by_v = F64x2::splat(b.y);
    let bz_v = F64x2::splat(b.z);
    let rx_v = F64x2::splat(r.x);
    let ry_v = F64x2::splat(r.y);
    let rz_v = F64x2::splat(r.z);
    let ground_rg = F64x2::new(ground_rgb[0], ground_rgb[1]);
    let ground_b = ground_rgb[2];
    let w_pref = prefix_w[skip_k];
    let mut sum_rg = ground_rg * F64x2::splat(w_pref);
    let mut sum_b = ground_b * w_pref;

    let mut si = skip_k;
    while si + 1 < n_active {
        let s0 = &active[si];
        let s1 = &active[si + 1];
        let slx = F64x2::new(s0.lx, s1.lx);
        let sly = F64x2::new(s0.ly, s1.ly);
        let slz = F64x2::new(s0.lz, s1.lz);
        let ly = ty * slx + by_v * sly + ry_v * slz;
        let [ly0, ly1] = ly.to_array();
        if ly0 < s0.y_lim && ly1 < s1.y_lim {
            let w = s0.lz + s1.lz;
            sum_rg += ground_rg * F64x2::splat(w);
            sum_b += ground_b * w;
        } else {
            let lx = tx * slx + bx_v * sly + rx_v * slz;
            let lz = tz * slx + bz_v * sly + rz_v * slz;
            let (su_v, sv_v) = oct_encode_unit_uv_x2(lx, ly, lz);
            let [su0, su1] = su_v.to_array();
            let [sv0, sv1] = sv_v.to_array();
            if ly0 < s0.y_lim {
                sum_rg += ground_rg * F64x2::splat(s0.lz);
                sum_b += ground_b * s0.lz;
            } else {
                sample_ggx_taps(compact, s0, su0, sv0, &mut sum_rg, &mut sum_b);
            }
            if ly1 < s1.y_lim {
                sum_rg += ground_rg * F64x2::splat(s1.lz);
                sum_b += ground_b * s1.lz;
            } else {
                sample_ggx_taps(compact, s1, su1, sv1, &mut sum_rg, &mut sum_b);
            }
        }
        si += 2;
    }
    while si < n_active {
        let s = &active[si];
        let ly = t.y * s.lx + b.y * s.ly + r.y * s.lz;
        if ly < s.y_lim {
            sum_rg += ground_rg * F64x2::splat(s.lz);
            sum_b += ground_b * s.lz;
        } else {
            let lx = t.x * s.lx + b.x * s.ly + r.x * s.lz;
            let lz = t.z * s.lx + b.z * s.ly + r.z * s.lz;
            let (su, sv) = oct_encode_unit_uv(lx, ly, lz);
            sample_ggx_taps(compact, s, su, sv, &mut sum_rg, &mut sum_b);
        }
        si += 1;
    }

    let [sr, sg] = sum_rg.to_array();
    if inv_w_sum > 0.0 {
        [sr * inv_w_sum, sg * inv_w_sum, sum_b * inv_w_sum]
    } else {
        let (su, sv) = oct_encode_unit_uv(r.x, r.y, r.z);
        let fx = 0.5 + su * top_f;
        let fy = 0.5 + sv * top_f;
        let x0 = (fx as usize).min((top + 1) as usize);
        let y0 = (fy as usize).min((top + 1) as usize);
        let po = (y0 * bw + x0) * 4;
        [
            f64::from(box_buf[po]),
            f64::from(box_buf[po + 1]),
            f64::from(box_buf[po + 2]),
        ]
    }
}

#[inline(never)]
#[allow(clippy::too_many_arguments)]
pub(crate) fn prefilter_ggx_mips(
    box_buf: &[f32],
    bw_u: u32,
    mips: u32,
    top: u32,
    aw: usize,
    yo: usize,
    out: &mut [f32],
) {
    let bw = bw_u as usize;
    let top_f = f64::from(top);
    let omega_p = 4.0 * PI / (top_f * top_f);
    let m_max = mips.saturating_sub(1);
    let max_lod = f64::from(m_max);
    let inv_max_lod = 1.0 / max_lod;
    let inv_n = 1.0 / (GGX_SAMPLES as f64);

    let need_mip0 = needs_mip0_for_ggx(omega_p, max_lod, inv_max_lod, inv_n);
    let packed = pack_compact_box_mips(box_buf, bw, mips, top, u32::from(!need_mip0));

    for mip in 1..mips {
        let (rx, ry, inner, _) = oct_pyramid_mip_rect(top, mip);
        let inner_f = f64::from(inner);
        let (samples, n_active, prefix_w) = build_ggx_samples_native(
            mip,
            omega_p,
            m_max,
            max_lod,
            inv_max_lod,
            &packed.meta,
            &packed.mip_y_limit,
        );
        let active = &samples[..n_active];
        let w_sum = prefix_w[n_active];
        let inv_w_sum = if w_sum > 1e-12 { 1.0 / w_sum } else { 0.0 };
        let first_y_lim = active.first().map_or(-2.0, |s| s.y_lim);

        for iy in 0..inner {
            let v = ((f64::from(iy) + 0.5) / inner_f) * 2.0 - 1.0;
            for ix in 0..inner {
                let u = ((f64::from(ix) + 0.5) / inner_f) * 2.0 - 1.0;
                let r = oct_decode_fast(u, v);
                let color = eval_ggx_texel_native(
                    r,
                    box_buf,
                    bw,
                    top,
                    top_f,
                    &packed.texels,
                    packed.ground_rgb,
                    active,
                    &prefix_w,
                    inv_w_sum,
                    first_y_lim,
                );
                let dst =
                    ((yo + ry as usize + iy as usize + 1) * aw + rx as usize + ix as usize + 1) * 4;
                write_px(out, dst, color);
            }
        }
        wrap_oct_border(out, aw, rx as usize, yo + ry as usize, inner as usize);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ibl_pyramid::prefilter_ggx_octahedral_pyramid;
    use crate::ibl_pyramid_sample::sample_oct_pyramid;

    /// Verifies `oct_encode_unit_uv_x2` matches scalar `oct_encode_unit_uv`
    /// bit-for-bit across upper and lower hemisphere directions.
    #[test]
    fn oct_encode_unit_uv_x2_matches_scalar_both_hemispheres() {
        let dirs = [
            Vec3::new(0.2, 0.9, -0.3).normalize().unwrap(),
            Vec3::new(-0.7, -0.4, 0.6).normalize().unwrap(),
            Vec3::new(0.6, -0.2, -0.75).normalize().unwrap(),
            Vec3::new(-0.1, 0.1, -0.98).normalize().unwrap(),
        ];
        for pair in dirs.chunks_exact(2) {
            let (d0, d1) = (pair[0], pair[1]);
            let (u_v, v_v) = oct_encode_unit_uv_x2(
                F64x2::new(d0.x, d1.x),
                F64x2::new(d0.y, d1.y),
                F64x2::new(d0.z, d1.z),
            );
            let [u0, u1] = u_v.to_array();
            let [v0, v1] = v_v.to_array();
            let (su0, sv0) = oct_encode_unit_uv(d0.x, d0.y, d0.z);
            let (su1, sv1) = oct_encode_unit_uv(d1.x, d1.y, d1.z);
            assert_eq!(u0.to_bits(), su0.to_bits());
            assert_eq!(v0.to_bits(), sv0.to_bits());
            assert_eq!(u1.to_bits(), su1.to_bits());
            assert_eq!(v1.to_bits(), sv1.to_bits());
        }
    }

    /// Verifies `needs_mip0_for_ggx`, `build_ggx_samples_native`, and
    /// `prefilter_ggx_mips` preserve constant ground hemispheres and produce
    /// smooth roughness blurring for a sky-plus-ground radiance dome.
    #[test]
    fn native_ggx_prefilter_handles_sky_ground_dome_and_sample_tables() {
        assert!(!needs_mip0_for_ggx(
            4.0 * PI / (64.0 * 64.0),
            2.0,
            0.5,
            1.0 / 32.0
        ));
        assert!(needs_mip0_for_ggx(
            4.0 * PI / (16.0 * 16.0),
            2.0,
            0.5,
            1.0 / 32.0
        ));

        let eval = |d: Vec3| {
            if d.y >= 0.0 {
                [1.0 + 3.0 * d.y, 1.5 + 2.0 * d.y, 2.5 + 4.0 * d.y]
            } else {
                [0.14, 0.22, 0.24]
            }
        };
        let (aw, _ah, texels) = prefilter_ggx_octahedral_pyramid(&eval, 5, 32);
        let nadir_sharp = sample_oct_pyramid(&texels, aw, 0, 5, 32, -Vec3::Y, 0.0);
        let nadir_mid = sample_oct_pyramid(&texels, aw, 0, 5, 32, -Vec3::Y, 0.25);
        for k in 0..3 {
            assert!((nadir_sharp[k] - eval(-Vec3::Y)[k]).abs() < 1e-4);
            assert!(nadir_mid[k] >= eval(-Vec3::Y)[k] - 1e-3 && nadir_mid[k] < 0.5);
        }
        let zenith = sample_oct_pyramid(&texels, aw, 0, 5, 32, Vec3::Y, 0.5);
        assert!(zenith[2] > zenith[0] && zenith[0] > 1.0);

        let ground = [0.14, 0.22, 0.24];
        let (uw, _uh, uniform) = prefilter_ggx_octahedral_pyramid(&|_| ground, 5, 32);
        let uniform_mid = sample_oct_pyramid(&uniform, uw, 0, 5, 32, -Vec3::Y, 0.25);
        for k in 0..3 {
            assert!((uniform_mid[k] - ground[k]).abs() < 1e-4);
        }
    }
}
