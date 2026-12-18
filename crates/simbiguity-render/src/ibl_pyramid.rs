//! Compact octahedral GGX mip-pyramid packing, filtered importance-sampled
//! prefiltering, and trilinear sampling shared by [`crate::SkyIbl`] and
//! [`crate::ReflectionProbes`].
//!
//! ## Layout
//!
//! For `top_inner` (e.g. `256` for sky IBL, `64` for local reflection probes)
//! and `mip_count` roughness levels (`roughness = m / (mip_count - 1)`):
//!
//! - Mip `0` has inner resolution `top_inner × top_inner` (`tile = top_inner + 2`
//!   with a 1-texel octahedral wrapped border) at `(0, 0)`.
//! - Mip `m >= 1` has inner resolution `inner(m) = (top_inner >> m).max(4)`
//!   (`tile = inner(m) + 2`), stacked vertically in column 1 at
//!   `x0 = top_inner + 2`, `y0 = sum_{k=1..m} (inner(k) + 2)`.
//!
//! For `SkyIbl` (`top_inner = 256, mip_count = 5`), mips `256, 128, 64, 32, 16`
//! pack into `388 × 258` (3.3× fewer texels than a uniform `5 × 258 × 258` strip).

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_math::{clamp_f64, float, Vec3};

use crate::brdf::PI;
use crate::pathtrace::basis;
use crate::probes::oct_decode;

pub use crate::ibl_pyramid_sample::{
    box_parallax_direction, fill_uniform_oct_pyramid, oct_pyramid_atlas_size,
    oct_pyramid_mip_inner, oct_pyramid_mip_rect, sample_oct_pyramid,
};

/// Radical-inverse base-2 Van der Corput sequence for deterministic Hammersley
/// GGX prefiltering samples.
#[inline]
pub(crate) fn van_der_corput(mut bits: u32) -> f64 {
    bits = bits.rotate_right(16);
    bits = ((bits & 0x5555_5555) << 1) | ((bits & 0xAAAA_AAAA) >> 1);
    bits = ((bits & 0x3333_3333) << 2) | ((bits & 0xCCCC_CCCC) >> 2);
    bits = ((bits & 0x0F0F_0F0F) << 4) | ((bits & 0xF0F0_F0F0) >> 4);
    bits = ((bits & 0x00FF_00FF) << 8) | ((bits & 0xFF00_FF00) >> 8);
    f64::from(bits) * (1.0 / 4_294_967_296.0)
}

#[inline(never)]
fn copy_texel(buf: &mut [f32], src_px: usize, dst_px: usize) {
    let s = src_px * 4;
    let d = dst_px * 4;
    if let Some(src) = buf.get(s..s + 4) {
        let px = [src[0], src[1], src[2], src[3]];
        if let Some(dst) = buf.get_mut(d..d + 4) {
            dst[0] = px[0];
            dst[1] = px[1];
            dst[2] = px[2];
            dst[3] = px[3];
        }
    }
}

/// Copies the 1-texel octahedral border wrap around a tile placed at
/// `(base_x, base_y)` with inner size `inner` inside an RGBA32F buffer of
/// stride `atlas_width`.
#[inline(never)]
pub(crate) fn wrap_oct_border(
    buf: &mut [f32],
    atlas_width: usize,
    base_x: usize,
    base_y: usize,
    inner: usize,
) {
    let base = base_y * atlas_width + base_x;
    let at = |x: usize, y: usize| base + y * atlas_width + x;
    for i in 0..inner {
        let mir = inner - 1 - i;
        copy_texel(buf, at(1 + mir, 1), at(1 + i, 0));
        copy_texel(buf, at(1 + mir, inner), at(1 + i, inner + 1));
        copy_texel(buf, at(1, 1 + mir), at(0, 1 + i));
        copy_texel(buf, at(inner, 1 + mir), at(inner + 1, 1 + i));
    }
    copy_texel(buf, at(inner, inner), at(0, 0));
    copy_texel(buf, at(1, inner), at(inner + 1, 0));
    copy_texel(buf, at(inner, 1), at(0, inner + 1));
    copy_texel(buf, at(1, 1), at(inner + 1, inner + 1));
}

#[inline(never)]
fn write_px(buf: &mut [f32], idx: usize, rgb: [f64; 3]) {
    if let Some(dst) = buf.get_mut(idx..idx + 4) {
        for k in 0..3 {
            let v = rgb[k];
            dst[k] = if v.is_finite() {
                clamp_f64(v, 0.0, MAX_HALF_FLOAT_RADIANCE) as f32
            } else {
                0.0
            };
        }
        dst[3] = 1.0;
    }
}

/// Prefilters `eval(dir)` into a compact octahedral GGX mip pyramid and writes
/// it directly into `out` starting at row `y_offset` of an atlas with width
/// `atlas_width`.
///
/// Uses filtered importance sampling (Křivánek & Colbert 2008 / Karis 2013):
/// `eval(dir)` is evaluated once per mip-0 texel, a fast 2×2 box-filtered mip
/// chain is built into a scratch pyramid with the same packed layout, and mips
/// `1..mip_count` are GGX-importance-sampled from that mip chain with
/// solid-angle LOD selection. This eliminates sun-disk fireflies and keeps
/// 256×256 sky prefiltering fast even in WebAssembly.
#[inline]
pub fn prefilter_ggx_octahedral_pyramid_into(
    eval: &impl Fn(Vec3) -> [f64; 3],
    mip_count: u32,
    top_inner: u32,
    atlas_width: u32,
    y_offset: u32,
    out: &mut [f32],
) {
    prefilter_pyramid_into_dyn(eval, mip_count, top_inner, atlas_width, y_offset, out);
}

/// Maximum linear radiance stored in half-float (`RGBA16F`) IBL pyramids so
/// sun discs never overflow to `Infinity` and corrupt bloom pyramids with NaN.
const MAX_HALF_FLOAT_RADIANCE: f64 = 60_000.0;

#[inline(never)]
fn fill_top_mip_and_copy(
    eval: &dyn Fn(Vec3) -> [f64; 3],
    top: u32,
    bw: usize,
    aw: usize,
    yo: usize,
    box_buf: &mut [f32],
    out: &mut [f32],
) {
    let top_f = f64::from(top);
    for iy in 0..top {
        let v = ((f64::from(iy) + 0.5) / top_f) * 2.0 - 1.0;
        for ix in 0..top {
            let u = ((f64::from(ix) + 0.5) / top_f) * 2.0 - 1.0;
            let c = eval(oct_decode([u, v]));
            let d = ((iy as usize + 1) * bw + (ix as usize + 1)) * 4;
            write_px(box_buf, d, c);
        }
    }
    wrap_oct_border(box_buf, bw, 0, 0, top as usize);
    let tile0 = (top + 2) as usize;
    let row_floats = tile0 * 4;
    for y in 0..tile0 {
        let s = y * bw * 4;
        let d = (yo + y) * aw * 4;
        if let (Some(src), Some(dst)) = (
            box_buf.get(s..s + row_floats),
            out.get_mut(d..d + row_floats),
        ) {
            for (o, &v) in dst.iter_mut().zip(src) {
                *o = v;
            }
        }
    }
}

#[inline(never)]
fn build_box_mip_chain(mips: u32, top: u32, bw: usize, box_buf: &mut [f32]) {
    for m in 1..mips {
        let (sx0, sy0, si, _) = oct_pyramid_mip_rect(top, m - 1);
        let (dx0, dy0, di, _) = oct_pyramid_mip_rect(top, m);
        let (sx0, sy0, si) = (sx0 as usize, sy0 as usize, si as usize);
        let (dx0, dy0, di) = (dx0 as usize, dy0 as usize, di as usize);
        for iy in 0..di {
            for ix in 0..di {
                let mut sum = [0.0f64; 3];
                for tap in 0..4usize {
                    let py = sy0 + 1 + (iy * 2 + (tap >> 1)).min(si - 1);
                    let px = sx0 + 1 + (ix * 2 + (tap & 1)).min(si - 1);
                    let o = (py * bw + px) * 4;
                    if let Some(src) = box_buf.get(o..o + 3) {
                        for k in 0..3 {
                            sum[k] += f64::from(src[k]) * 0.25;
                        }
                    }
                }
                let d = ((dy0 + iy + 1) * bw + dx0 + ix + 1) * 4;
                write_px(box_buf, d, sum);
            }
        }
        wrap_oct_border(box_buf, bw, dx0, dy0, di);
    }
}

#[inline(never)]
fn prefilter_ggx_mips(
    box_buf: &[f32],
    bw_u: u32,
    mips: u32,
    top: u32,
    aw: usize,
    yo: usize,
    out: &mut [f32],
) {
    let top_f = f64::from(top);
    let omega_p = 4.0 * PI / (top_f * top_f);
    let max_lod = f64::from(mips - 1);
    let inv_max_lod = 1.0 / max_lod;
    for mip in 1..mips {
        let (rx, ry, inner, _) = oct_pyramid_mip_rect(top, mip);
        let roughness = f64::from(mip) * inv_max_lod;
        let a = (roughness * roughness).max(1e-4);
        let a2 = a * a;
        const SAMPLES: u32 = 32;
        let inv_n = 1.0 / f64::from(SAMPLES);
        let inner_f = f64::from(inner);
        let mut samples = [(0.0f64, 0.0f64, 0.0f64, 0.0f64); SAMPLES as usize];
        for s in 0..SAMPLES {
            let u1 = (f64::from(s) + 0.5) * inv_n;
            let u2 = van_der_corput(s);
            let cos_h2 = clamp_f64((1.0 - u1) / (1.0 + (a2 - 1.0) * u1), 0.0, 1.0);
            let cos_h = float::sqrt(cos_h2);
            let sin_h = float::sqrt((1.0 - cos_h2).max(0.0));
            let (sp, cp) = float::sin_cos(2.0 * PI * u2);
            let denom = cos_h2 * (a2 - 1.0) + 1.0;
            let d_h = a2 / (PI * denom * denom).max(1e-12);
            let pdf_l = (0.25 * d_h).max(1e-8);
            let ratio = ((inv_n / pdf_l) / omega_p).max(1.0);
            // Fast IEEE-754 log2(ratio) avoids pulling software `ln` into small WASM builds.
            let bits = ratio.to_bits();
            let exp = ((bits >> 52) & 0x7ff) as i32 - 1023;
            let frac = ((bits & 0x000f_ffff_ffff_ffff) as f64) * (1.0 / 4_503_599_627_370_496.0);
            let src_lod = clamp_f64(0.5 * (f64::from(exp) + frac), 0.0, max_lod);
            samples[s as usize] = (sin_h * cp, sin_h * sp, cos_h, src_lod * inv_max_lod);
        }

        for iy in 0..inner {
            let v = ((f64::from(iy) + 0.5) / inner_f) * 2.0 - 1.0;
            for ix in 0..inner {
                let u = ((f64::from(ix) + 0.5) / inner_f) * 2.0 - 1.0;
                let r = oct_decode([u, v]);
                let (t, b) = basis(r);
                let mut sum = [0.0f64; 3];
                let mut w_sum = 0.0;
                for &(sx, sy, ch, lod_rough) in &samples {
                    let h = t * sx + b * sy + r * ch;
                    let l = h * (2.0 * r.dot(h)) - r;
                    let nl = r.dot(l);
                    if nl > 0.0 {
                        let rad = sample_oct_pyramid(box_buf, bw_u, 0, mips, top, l, lod_rough);
                        for k in 0..3 {
                            sum[k] += rad[k] * nl;
                        }
                        w_sum += nl;
                    }
                }
                let color = if w_sum > 1e-12 {
                    [sum[0] / w_sum, sum[1] / w_sum, sum[2] / w_sum]
                } else {
                    sample_oct_pyramid(box_buf, bw_u, 0, mips, top, r, 0.0)
                };
                let dst =
                    ((yo + ry as usize + iy as usize + 1) * aw + rx as usize + ix as usize + 1) * 4;
                write_px(out, dst, color);
            }
        }
        wrap_oct_border(out, aw, rx as usize, yo + ry as usize, inner as usize);
    }
}

#[inline(never)]
fn prefilter_pyramid_into_dyn(
    eval: &dyn Fn(Vec3) -> [f64; 3],
    mip_count: u32,
    top_inner: u32,
    atlas_width: u32,
    y_offset: u32,
    out: &mut [f32],
) {
    let mips = mip_count.max(1);
    let top = top_inner.max(4);
    let aw = atlas_width as usize;
    let yo = y_offset as usize;
    let (bw_u, bh_u) = oct_pyramid_atlas_size(mips, top);
    let bw = bw_u as usize;
    let mut box_buf = vec![0.0f32; bw * bh_u as usize * 4];

    fill_top_mip_and_copy(eval, top, bw, aw, yo, &mut box_buf, out);
    if mips <= 1 {
        return;
    }
    build_box_mip_chain(mips, top, bw, &mut box_buf);
    prefilter_ggx_mips(&box_buf, bw_u, mips, top, aw, yo, out);
}

/// Allocates and prefilters a standalone octahedral GGX mip pyramid, returning
/// `(atlas_width, atlas_height, texels)`.
#[inline]
pub fn prefilter_ggx_octahedral_pyramid(
    eval: &impl Fn(Vec3) -> [f64; 3],
    mip_count: u32,
    top_inner: u32,
) -> (u32, u32, Vec<f32>) {
    prefilter_pyramid_dyn(eval, mip_count, top_inner)
}

#[inline(never)]
pub(crate) fn prefilter_pyramid_dyn(
    eval: &dyn Fn(Vec3) -> [f64; 3],
    mip_count: u32,
    top_inner: u32,
) -> (u32, u32, Vec<f32>) {
    let (aw, ah) = oct_pyramid_atlas_size(mip_count, top_inner);
    let mut out = vec![0.0f32; (aw as usize) * (ah as usize) * 4];
    prefilter_pyramid_into_dyn(eval, mip_count, top_inner, aw, 0, &mut out);
    (aw, ah, out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `prefilter_ggx_octahedral_pyramid` preserves constant radiance across
    /// all roughness mips, clamps infinite/oversized sun spikes safely below
    /// `RGBA16F` overflow, and blurs sharp directional peaks as roughness rises.
    #[test]
    fn prefilter_pyramid_preserves_constant_clamps_spikes_and_blurs_roughness() {
        let (w, h, uniform) = prefilter_ggx_octahedral_pyramid(&|_| [30.0, 60.0, 90.0], 5, 32);
        assert_eq!((w, h), oct_pyramid_atlas_size(5, 32));
        for rough in [0.0, 0.5, 1.0] {
            let s = sample_oct_pyramid(&uniform, w, 0, 5, 32, Vec3::Y, rough);
            assert!((s[0] - 30.0).abs() < 0.5);
            assert!((s[2] - 90.0).abs() < 1.0);
        }

        // Half-float safety clamp prevents NaN/Inf bloom corruption.
        let (cw, _, clamped) = prefilter_ggx_octahedral_pyramid(
            &|d| {
                if d.y > 0.9 {
                    [1.0e9, f64::NAN, -5.0]
                } else {
                    [10.0; 3]
                }
            },
            3,
            16,
        );
        assert!(clamped
            .iter()
            .all(|v| v.is_finite() && *v <= 60_000.0 && *v >= 0.0));
        let peak = sample_oct_pyramid(&clamped, cw, 0, 3, 16, Vec3::Y, 0.0);
        assert!(peak[0] <= 60_000.0 && peak[1] == 0.0 && peak[2] == 0.0);

        // Directional lobe loses peak sharpness monotonically at higher roughness.
        let (dw, _, dir_tex) = prefilter_ggx_octahedral_pyramid(
            &|d| {
                let lobe = d.y.max(0.0).powi(32) * 1_000.0;
                [10.0 + lobe; 3]
            },
            5,
            32,
        );
        let mirror_peak = sample_oct_pyramid(&dir_tex, dw, 0, 5, 32, Vec3::Y, 0.0)[0];
        let rough_peak = sample_oct_pyramid(&dir_tex, dw, 0, 5, 32, Vec3::Y, 1.0)[0];
        assert!(
            mirror_peak > rough_peak * 2.0,
            "mirror={mirror_peak} rough={rough_peak}"
        );
    }
}
