//! Single-pass height-field derivation of tangent-space Sobel normals,
//! normalised height maps and two-ring cavity ambient occlusion.

use simbiguity_math::float;
#[cfg(not(all(target_arch = "wasm32", not(target_feature = "simd128"))))]
use simbiguity_math::F64x2;

use crate::image::{unorm8, Image};
use crate::normal::encode_component;

/// Per-tile constants for deriving normal, height and cavity-AO maps from a
/// scalar height field.
struct DeriveParams {
    n: usize,
    r2: usize,
    inv_denom: f64,
    min_h: f64,
    inv_range: f64,
    scale: f64,
}

/// Five wrapped height rows feeding Sobel normals and two-ring cavity AO for
/// one scanline.
struct HeightRows<'a> {
    d: &'a [f64],
    c: &'a [f64],
    u: &'a [f64],
    m2: &'a [f64],
    p2: &'a [f64],
}

/// Mutable RGBA8 scanline buffers written by height-map derivation.
struct DerivedRowOutputs<'a> {
    normal: &'a mut [u8],
    height: &'a mut [u8],
    ao: &'a mut [u8],
    mr: &'a mut [u8],
}

/// Packs one texel's derived normal, normalised height and cavity AO into all
/// four scanline output buffers (including packed `metal_rough.r`).
#[inline(always)]
fn pack_derived_texel(
    out: &mut DerivedRowOutputs<'_>,
    o: usize,
    normal_xyz: [f64; 3],
    hb: u8,
    ab: u8,
) {
    out.normal[o + 3] = 255;
    out.normal[o] = encode_component(normal_xyz[0]);
    out.normal[o + 1] = encode_component(normal_xyz[1]);
    out.normal[o + 2] = encode_component(normal_xyz[2]);
    out.height[o + 3] = 255;
    out.height[o] = hb;
    out.height[o + 1] = hb;
    out.height[o + 2] = hb;
    out.ao[o + 3] = 255;
    out.ao[o] = ab;
    out.ao[o + 1] = ab;
    out.ao[o + 2] = ab;
    out.mr[o] = ab;
}

/// Fills flat lavender normals `(128, 128, 255, 255)` and unoccluded `255`
/// height/AO/ORM.r maps for a constant or zero-scale height field.
fn fill_flat_maps(normal: &mut Image, height: &mut Image, ao: &mut Image, metal_rough: &mut Image) {
    for p in normal.pixels.chunks_exact_mut(4) {
        p[0] = 128;
        p[1] = 128;
        p[2] = 255;
        p[3] = 255;
    }
    height.pixels.fill(255);
    ao.pixels.fill(255);
    for p in metal_rough.pixels.chunks_exact_mut(4) {
        p[0] = 255;
    }
}

/// Writes one wrapped texel of normal, height, AO and packed ORM occlusion.
fn derive_texel_wrapped(
    p: &DeriveParams,
    r: &HeightRows<'_>,
    x: usize,
    out: &mut DerivedRowOutputs<'_>,
) {
    let n = p.n;
    let xl = if x == 0 { n - 1 } else { x - 1 };
    let xr = if x + 1 == n { 0 } else { x + 1 };
    let xm2 = (x + n - p.r2) % n;
    let xp2 = (x + p.r2) % n;
    let gx = (r.d[xr] + 2.0 * r.c[xr] + r.u[xr]) - (r.d[xl] + 2.0 * r.c[xl] + r.u[xl]);
    let gy = (r.u[xl] + 2.0 * r.u[x] + r.u[xr]) - (r.d[xl] + 2.0 * r.d[x] + r.d[xr]);
    let dx = gx * p.inv_denom;
    let dy = gy * p.inv_denom;
    let inv_len = 1.0 / float::sqrt(dx * dx + dy * dy + 1.0);
    let h0 = r.c[x];
    let hb = unorm8((h0 - p.min_h) * p.inv_range);
    let near = 0.25 * (r.c[xl] + r.c[xr] + r.d[x] + r.u[x]);
    let wide = 0.25 * (r.c[xm2] + r.c[xp2] + r.m2[x] + r.p2[x]);
    let dip = (0.55 * (near - h0) + 0.45 * (wide - h0)).max(0.0);
    let ab = unorm8((1.0 / (1.0 + dip * p.scale)).clamp(0.15, 1.0));
    pack_derived_texel(out, x * 4, [-dx * inv_len, -dy * inv_len, inv_len], hb, ab);
}

/// Vectorised interior scanline pass (`x ∈ 2..n - 2`) for [`derive_height_maps`].
#[cfg(not(all(target_arch = "wasm32", not(target_feature = "simd128"))))]
fn derive_row_interior_simd(p: &DeriveParams, r: &HeightRows<'_>, out: &mut DerivedRowOutputs<'_>) {
    let inv_denom_v = F64x2::splat(p.inv_denom);
    let min_h_v = F64x2::splat(p.min_h);
    let inv_range_v = F64x2::splat(p.inv_range);
    let scale_v = F64x2::splat(p.scale);
    let one = F64x2::splat(1.0);
    let two = F64x2::splat(2.0);
    let quarter = F64x2::splat(0.25);
    let w_near = F64x2::splat(0.55);
    let w_wide = F64x2::splat(0.45);
    let zero = F64x2::splat(0.0);
    let min_occ = F64x2::splat(0.15);

    let pairs = (p.n - 4) / 2;
    let p2 = pairs * 2;
    let p8 = pairs * 8;
    let rd = &r.d[3..3 + p2];
    let rc = &r.c[4..4 + p2];
    let ru = &r.u[3..3 + p2];
    let rm2 = &r.m2[2..2 + p2];
    let rp2 = &r.p2[2..2 + p2];
    let mut out_p = DerivedRowOutputs {
        normal: &mut out.normal[8..8 + p8],
        height: &mut out.height[8..8 + p8],
        ao: &mut out.ao[8..8 + p8],
        mr: &mut out.mr[8..8 + p8],
    };

    let mut d0 = r.d[1];
    let mut d1 = r.d[2];
    let mut m_ll = r.c[0];
    let mut m_l1 = r.c[1];
    let mut h_0 = r.c[2];
    let mut h_1 = r.c[3];
    let mut u0 = r.u[1];
    let mut u1 = r.u[2];
    for i in 0..pairs {
        let k = i * 2;
        let (d2, d3) = (rd[k], rd[k + 1]);
        let (r2v, r3v) = (rc[k], rc[k + 1]);
        let (u2, u3) = (ru[k], ru[k + 1]);
        let d_l = F64x2::new(d0, d1);
        let d_c = F64x2::new(d1, d2);
        let d_r = F64x2::new(d2, d3);
        let m_l = F64x2::new(m_l1, h_0);
        let h0 = F64x2::new(h_0, h_1);
        let m_r = F64x2::new(h_1, r2v);
        let u_l = F64x2::new(u0, u1);
        let u_c = F64x2::new(u1, u2);
        let u_r = F64x2::new(u2, u3);

        let gx = (d_r + two * m_r + u_r) - (d_l + two * m_l + u_l);
        let gy = (u_l + two * u_c + u_r) - (d_l + two * d_c + d_r);
        let dx = gx * inv_denom_v;
        let dy = gy * inv_denom_v;
        let inv_len = one / (dx * dx + dy * dy + one).sqrt();
        let nx = (-dx * inv_len).to_array();
        let ny = (-dy * inv_len).to_array();
        let nz = inv_len.to_array();

        let h_norm = ((h0 - min_h_v) * inv_range_v).to_array();
        let near = quarter * (m_l + m_r + d_c + u_c);
        let wide = quarter
            * (F64x2::new(m_ll, m_l1)
                + F64x2::new(r2v, r3v)
                + F64x2::new(rm2[k], rm2[k + 1])
                + F64x2::new(rp2[k], rp2[k + 1]));
        let dip = (w_near * (near - h0) + w_wide * (wide - h0)).max(zero);
        let occ = (one / (one + dip * scale_v)).clamp(min_occ, one).to_array();

        let base = i * 8;
        for lane in 0..2 {
            let hb = unorm8(h_norm[lane]);
            let ab = unorm8(occ[lane]);
            pack_derived_texel(
                &mut out_p,
                base + lane * 4,
                [nx[lane], ny[lane], nz[lane]],
                hb,
                ab,
            );
        }

        d0 = d2;
        d1 = d3;
        m_ll = h_0;
        m_l1 = h_1;
        h_0 = r2v;
        h_1 = r3v;
        u0 = u2;
        u1 = u3;
    }
    if (p.n - 4) % 2 == 1 {
        derive_texel_wrapped(p, r, p.n - 3, out);
    }
}

/// Computes Sobel tangent-space normals, normalised height map, and cavity
/// ambient occlusion (also packed into `metal_rough.r`) in a single L1-hot
/// row pass over `heights`.
pub(super) fn derive_height_maps(
    heights: &[f64],
    min_h: f64,
    max_h: f64,
    size: u32,
    texel: f64,
    metal_rough: &mut Image,
) -> (Image, Image, Image, f64) {
    let n = size as usize;
    let range = if min_h.is_finite() && max_h.is_finite() {
        (max_h - min_h).max(0.0)
    } else {
        0.0
    };
    let mut normal = Image::new(size, size);
    let mut height = Image::new(size, size);
    let mut ao = Image::new(size, size);

    if range <= 1e-12 || texel <= 1e-12 {
        fill_flat_maps(&mut normal, &mut height, &mut ao, metal_rough);
        return (normal, height, ao, if range <= 1e-12 { 0.0 } else { range });
    }

    let params = DeriveParams {
        n,
        r2: 2usize.min(n.saturating_sub(1)),
        inv_denom: 1.0 / (8.0 * texel),
        min_h,
        inv_range: 1.0 / range,
        scale: 3.0 / texel,
    };

    for y in 0..n {
        let yd = if y == 0 { n - 1 } else { y - 1 };
        let yu = if y + 1 == n { 0 } else { y + 1 };
        let ym2 = (y + n - params.r2) % n;
        let yp2 = (y + params.r2) % n;
        let rows = HeightRows {
            d: &heights[yd * n..(yd + 1) * n],
            c: &heights[y * n..(y + 1) * n],
            u: &heights[yu * n..(yu + 1) * n],
            m2: &heights[ym2 * n..(ym2 + 1) * n],
            p2: &heights[yp2 * n..(yp2 + 1) * n],
        };
        let mut out = DerivedRowOutputs {
            normal: &mut normal.pixels[y * n * 4..(y + 1) * n * 4],
            height: &mut height.pixels[y * n * 4..(y + 1) * n * 4],
            ao: &mut ao.pixels[y * n * 4..(y + 1) * n * 4],
            mr: &mut metal_rough.pixels[y * n * 4..(y + 1) * n * 4],
        };

        #[cfg(not(all(target_arch = "wasm32", not(target_feature = "simd128"))))]
        if n >= 5 {
            derive_row_interior_simd(&params, &rows, &mut out);
            for bx in [0, 1, n - 2, n - 1] {
                derive_texel_wrapped(&params, &rows, bx, &mut out);
            }
            continue;
        }
        for x in 0..n {
            derive_texel_wrapped(&params, &rows, x, &mut out);
        }
    }

    (normal, height, ao, range)
}

#[cfg(test)]
mod tests {
    use alloc::vec::Vec;

    use super::*;
    use crate::normal::{encode_normals, normals_from_height};

    /// Flat, degenerate-texel, and non-finite height inputs must safely produce
    /// lavender flat normals `(128, 128, 255, 255)`, full `255` height/AO, and
    /// preserve positive height range when only `texel` is zero.
    #[test]
    fn flat_and_degenerate_inputs_produce_lavender_normals_and_full_ao() {
        let mut mr = Image::new(4, 4);
        let (n_flat, h_flat, ao_flat, r_flat) =
            derive_height_maps(&[0.01; 16], 0.01, 0.01, 4, 0.01, &mut mr);
        assert_eq!(r_flat, 0.0);
        assert_eq!(n_flat.get(1, 2), [128, 128, 255, 255]);
        assert_eq!(h_flat.get(1, 2), [255, 255, 255, 255]);
        assert_eq!(ao_flat.get(1, 2), [255, 255, 255, 255]);
        assert_eq!(mr.get(1, 2)[0], 255);

        let heights: Vec<f64> = (0..16).map(|i| (i as f64) * 0.001).collect();
        let (n_zero, _, _, r_zero) = derive_height_maps(&heights, 0.0, 0.015, 4, 0.0, &mut mr);
        assert!((r_zero - 0.015).abs() < 1e-12);
        assert_eq!(n_zero.get(0, 0), [128, 128, 255, 255]);

        let (n_nan, _, _, r_nan) =
            derive_height_maps(&heights, f64::NAN, f64::INFINITY, 4, 0.01, &mut mr);
        assert_eq!(r_nan, 0.0);
        assert_eq!(n_nan.get(2, 2), [128, 128, 255, 255]);
    }

    /// Fused `derive_height_maps` must match the reference `normals_from_height`
    /// and `encode_normals` pipeline bit-for-bit across small (`< 5`), odd
    /// (`>= 5`), and even (`>= 5`) tile widths, while packing identical AO into
    /// `ao` and `metal_rough.r`.
    #[test]
    fn derive_height_maps_matches_reference_sobel_for_small_odd_and_even_tiles() {
        for size in [1u32, 4, 5, 7, 16] {
            let n = size as usize;
            let heights: Vec<f64> = (0..n * n)
                .map(|i| {
                    let x = (i % n) as f64;
                    let y = (i / n) as f64;
                    0.002 * ((x * 0.7 + y * 1.1) % 3.0)
                })
                .collect();
            let min_h = heights.iter().copied().fold(f64::INFINITY, f64::min);
            let max_h = heights.iter().copied().fold(f64::NEG_INFINITY, f64::max);
            let texel = 0.5 / f64::from(size);
            let mut mr = Image::new(size, size);
            let (normal, height, ao, range) =
                derive_height_maps(&heights, min_h, max_h, size, texel, &mut mr);
            let expected_normals = if range > 1e-12 {
                encode_normals(
                    &normals_from_height(&heights, size, size, texel),
                    size,
                    size,
                )
            } else {
                normal.clone()
            };
            assert_eq!(normal, expected_normals, "normal mismatch size={size}");
            assert_eq!(height.width, size);
            for (mr_px, ao_px) in mr.pixels.chunks_exact(4).zip(ao.pixels.chunks_exact(4)) {
                assert_eq!(mr_px[0], ao_px[0], "ORM.r mismatch size={size}");
            }
        }
    }
}
