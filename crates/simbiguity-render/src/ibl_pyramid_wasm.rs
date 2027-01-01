//! Compact WebAssembly GGX prefiltering for octahedral mip pyramids, reusing
//! [`crate::pathtrace::basis`], [`crate::probes::oct_decode`], and
//! [`crate::ibl_pyramid_sample::sample_oct_pyramid`] so `.wasm` size stays below
//! the pre-change baseline while skipping per-texel half-vector reflections.

use simbiguity_math::{clamp_f64, float, Vec3};

use crate::brdf::PI;
use crate::ibl_pyramid::{van_der_corput, wrap_oct_border, write_px};
use crate::ibl_pyramid_sample::{oct_pyramid_mip_rect, sample_oct_pyramid};
use crate::pathtrace::basis;
use crate::probes::oct_decode;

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
    let top_f = f64::from(top);
    let omega_p = 4.0 * PI / (top_f * top_f);
    let max_lod = f64::from(mips.saturating_sub(1));
    let inv_max_lod = 1.0 / max_lod;
    const SAMPLES: u32 = 32;
    let inv_n = 1.0 / f64::from(SAMPLES);

    for mip in 1..mips {
        let (rx, ry, inner, _) = oct_pyramid_mip_rect(top, mip);
        let roughness = f64::from(mip) * inv_max_lod;
        let a = (roughness * roughness).max(1e-4);
        let a2 = a * a;
        let inner_f = f64::from(inner);
        let mut samples = [(0.0f64, 0.0f64, 0.0f64, 0.0f64); SAMPLES as usize];
        let mut w_sum = 0.0f64;
        for (s, slot) in samples.iter_mut().enumerate() {
            let u1 = (s as f64 + 0.5) * inv_n;
            let u2 = van_der_corput(s as u32);
            let cos_h2 = clamp_f64((1.0 - u1) / (1.0 + (a2 - 1.0) * u1), 0.0, 1.0);
            let lz = 2.0 * cos_h2 - 1.0;
            if lz <= 0.0 {
                continue;
            }
            let cos_h = float::sqrt(cos_h2);
            let sin_h = float::sqrt((1.0 - cos_h2).max(0.0));
            let (sp, cp) = float::sin_cos(2.0 * PI * u2);
            let denom = cos_h2 * (a2 - 1.0) + 1.0;
            let d_h = a2 / (PI * denom * denom).max(1e-12);
            let pdf_l = (0.25 * d_h).max(1e-8);
            let ratio = ((inv_n / pdf_l) / omega_p).max(1.0);
            let bits = ratio.to_bits();
            let exp = ((bits >> 52) & 0x7ff) as i32 - 1023;
            let frac = ((bits & 0x000f_ffff_ffff_ffff) as f64) * (1.0 / 4_503_599_627_370_496.0);
            let src_lod = clamp_f64(0.5 * (f64::from(exp) + frac), 0.0, max_lod);
            let two_ch_sh = 2.0 * cos_h * sin_h;
            *slot = (two_ch_sh * cp, two_ch_sh * sp, lz, src_lod * inv_max_lod);
            w_sum += lz;
        }
        let inv_w_sum = if w_sum > 1e-12 { 1.0 / w_sum } else { 0.0 };

        for iy in 0..inner {
            let v = ((f64::from(iy) + 0.5) / inner_f) * 2.0 - 1.0;
            for ix in 0..inner {
                let u = ((f64::from(ix) + 0.5) / inner_f) * 2.0 - 1.0;
                let r = oct_decode([u, v]);
                let (t, b) = basis(r);
                let mut sum = [0.0f64; 3];
                for &(lx, ly, lz, lod_rough) in &samples {
                    if lz <= 0.0 {
                        continue;
                    }
                    let l = Vec3::new(
                        t.x * lx + b.x * ly + r.x * lz,
                        t.y * lx + b.y * ly + r.y * lz,
                        t.z * lx + b.z * ly + r.z * lz,
                    );
                    let rad = sample_oct_pyramid(box_buf, bw_u, 0, mips, top, l, lod_rough);
                    for k in 0..3 {
                        sum[k] += rad[k] * lz;
                    }
                }
                let color = [sum[0] * inv_w_sum, sum[1] * inv_w_sum, sum[2] * inv_w_sum];
                let dst =
                    ((yo + ry as usize + iy as usize + 1) * aw + rx as usize + ix as usize + 1) * 4;
                write_px(out, dst, color);
            }
        }
        wrap_oct_border(out, aw, rx as usize, yo + ry as usize, inner as usize);
    }
}
