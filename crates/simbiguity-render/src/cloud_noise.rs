//! Fast deterministic tileable 3D Perlin lattice noise and Perlin–Worley base
//! shape volume generation (`128³`) for volumetric clouds ([`crate::clouds`]).

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_core::Rng;
#[cfg(not(all(target_arch = "wasm32", not(target_feature = "simd128"))))]
use simbiguity_math::F32x4;

use crate::cloud_noise_worley::{accumulate_worley_grid, worley_points};

#[inline]
pub(crate) fn clamp01_f32(x: f32) -> f32 {
    if x.is_nan() {
        0.0
    } else {
        x.clamp(0.0, 1.0)
    }
}

#[inline]
fn remap_clamped_f32(v: f32, in_lo: f32, in_hi: f32) -> f32 {
    let span = in_hi - in_lo;
    if span.abs() < 1e-6 {
        if v >= in_hi {
            1.0
        } else {
            0.0
        }
    } else {
        clamp01_f32((v - in_lo) / span)
    }
}

#[inline]
fn fade_f32(t: f32) -> f32 {
    t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
}

#[inline(always)]
#[cfg(all(target_arch = "wasm32", not(target_feature = "simd128")))]
fn lerp_f32(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// Evaluates the `(x_coeff, yz_const)` linear form of the 3D Perlin gradient
/// dot product `g · (x, y, z) = x_coeff * x + yz_const` so `y` and `z` terms
/// are hoisted across an entire `x`-cell run.
#[inline(never)]
pub(crate) fn grad3_yz_coeff(hash: u8, y: f32, z: f32) -> (f32, f32) {
    match hash & 15 {
        0 | 12 => (1.0, y),
        1 | 14 => (-1.0, y),
        2 => (1.0, -y),
        3 => (-1.0, -y),
        4 => (1.0, z),
        5 => (-1.0, z),
        6 => (1.0, -z),
        7 => (-1.0, -z),
        8 => (0.0, y + z),
        9 | 13 => (0.0, -y + z),
        10 => (0.0, y - z),
        _ => (0.0, -y - z),
    }
}

#[inline(always)]
#[cfg(not(all(target_arch = "wasm32", not(target_feature = "simd128"))))]
fn lerp_x4(a: F32x4, b: F32x4, t: F32x4) -> F32x4 {
    a + (b - a) * t
}

#[cfg(not(all(target_arch = "wasm32", not(target_feature = "simd128"))))]
#[cold]
#[inline(never)]
fn load_x4_rem(src: &[f32], start: usize, rem: usize, pad: f32) -> F32x4 {
    let mut a = [pad; 4];
    for (j, slot) in a.iter_mut().enumerate().take(rem) {
        *slot = src[start + j];
    }
    F32x4::from_array(a)
}

/// Loads up to 4 contiguous `f32` lanes from `src[start..]` into an [`F32x4`],
/// padding unused trailing lanes with `pad`.
#[cfg(not(all(target_arch = "wasm32", not(target_feature = "simd128"))))]
#[inline(always)]
pub(crate) fn load_x4_tail(src: &[f32], start: usize, rem: usize, pad: f32) -> F32x4 {
    if rem == 4 {
        F32x4::load(&src[start..start + 4])
    } else {
        load_x4_rem(src, start, rem, pad)
    }
}

#[cfg(not(all(target_arch = "wasm32", not(target_feature = "simd128"))))]
#[cold]
#[inline(never)]
fn add_x4_rem(dst: &mut [f32], start: usize, rem: usize, delta: F32x4) {
    let arr = delta.to_array();
    for (j, &v) in arr.iter().enumerate().take(rem) {
        dst[start + j] += v;
    }
}

/// Adds up to 4 contiguous `f32` lanes from `delta` into `dst[start..]`.
#[cfg(not(all(target_arch = "wasm32", not(target_feature = "simd128"))))]
#[inline(always)]
pub(crate) fn add_x4_tail(dst: &mut [f32], start: usize, rem: usize, delta: F32x4) {
    if rem == 4 {
        let slot = &mut dst[start..start + 4];
        (F32x4::load(slot) + delta).store(slot);
    } else {
        add_x4_rem(dst, start, rem, delta);
    }
}

pub(crate) fn build_perm(rng: &mut Rng) -> [u8; 256] {
    let mut p = [0u8; 256];
    for (i, slot) in p.iter_mut().enumerate() {
        *slot = i as u8;
    }
    for i in (1..256).rev() {
        let j = (rng.next_u64() as usize) % (i + 1);
        p.swap(i, j);
    }
    p
}

/// Evaluates one periodic tileable 3D Perlin octave across a full `s³` grid
/// using cell-hoisted lattice lookups (and 4-wide [`F32x4`] SIMD on SIMD
/// targets), accumulating `weight * sample`.
#[inline(never)]
pub(crate) fn accumulate_perlin_grid(
    s: usize,
    period: usize,
    perm: &[u8; 256],
    weight: f32,
    dst: &mut [f32],
) {
    let pf = period as f32 / s as f32;
    let mut xs0 = vec![0usize; s];
    let mut xs1 = vec![0usize; s];
    let mut fxs = vec![0.0f32; s];
    let mut sxs = vec![0.0f32; s];
    for i in 0..s {
        let v = (i as f32 + 0.5) * pf;
        let iv = v as usize;
        let f = v - iv as f32;
        xs0[i] = iv % period;
        xs1[i] = (xs0[i] + 1) % period;
        fxs[i] = f;
        sxs[i] = fade_f32(f);
    }

    #[cfg(not(all(target_arch = "wasm32", not(target_feature = "simd128"))))]
    let (one, w_v) = (F32x4::splat(1.0), F32x4::splat(weight));

    for z in 0..s {
        let (z0, z1, fz, sz) = (xs0[z], xs1[z], fxs[z], sxs[z]);
        let fz1 = fz - 1.0;
        #[cfg(not(all(target_arch = "wasm32", not(target_feature = "simd128"))))]
        let sz_v = F32x4::splat(sz);
        let z_base = z * s;
        for y in 0..s {
            let (y0, y1, fy, sy) = (xs0[y], xs1[y], fxs[y], sxs[y]);
            let fy1 = fy - 1.0;
            #[cfg(not(all(target_arch = "wasm32", not(target_feature = "simd128"))))]
            let sy_v = F32x4::splat(sy);
            let row_base = (y + z_base) * s;

            let mut x_start = 0usize;
            while x_start < s {
                let (x0, x1) = (xs0[x_start], xs1[x_start]);
                let mut x_end = x_start + 1;
                while x_end < s && xs0[x_end] == x0 {
                    x_end += 1;
                }

                let a0 = perm[x0 & 255] as usize;
                let a1 = perm[x1 & 255] as usize;
                let bs = [
                    perm[(a0 + y0) & 255] as usize,
                    perm[(a1 + y0) & 255] as usize,
                    perm[(a0 + y1) & 255] as usize,
                    perm[(a1 + y1) & 255] as usize,
                ];
                let mut cx = [0.0f32; 8];
                let mut cyz = [0.0f32; 8];
                for k in 0..4 {
                    let y_off = if k < 2 { fy } else { fy1 };
                    (cx[k], cyz[k]) = grad3_yz_coeff(perm[(bs[k] + z0) & 255], y_off, fz);
                    (cx[k + 4], cyz[k + 4]) = grad3_yz_coeff(perm[(bs[k] + z1) & 255], y_off, fz1);
                }

                #[cfg(not(all(target_arch = "wasm32", not(target_feature = "simd128"))))]
                {
                    let (v_cx0, v_c0) = (F32x4::splat(cx[0]), F32x4::splat(cyz[0]));
                    let (v_cx1, v_c1) = (F32x4::splat(cx[1]), F32x4::splat(cyz[1]));
                    let (v_cx2, v_c2) = (F32x4::splat(cx[2]), F32x4::splat(cyz[2]));
                    let (v_cx3, v_c3) = (F32x4::splat(cx[3]), F32x4::splat(cyz[3]));
                    let (v_cx4, v_c4) = (F32x4::splat(cx[4]), F32x4::splat(cyz[4]));
                    let (v_cx5, v_c5) = (F32x4::splat(cx[5]), F32x4::splat(cyz[5]));
                    let (v_cx6, v_c6) = (F32x4::splat(cx[6]), F32x4::splat(cyz[6]));
                    let (v_cx7, v_c7) = (F32x4::splat(cx[7]), F32x4::splat(cyz[7]));

                    let mut xi = x_start;
                    while xi < x_end {
                        let rem = (x_end - xi).min(4);
                        let fx = load_x4_tail(&fxs, xi, rem, 0.0);
                        let fx1 = fx - one;
                        let sx = load_x4_tail(&sxs, xi, rem, 0.0);
                        let nx00 = lerp_x4(v_cx0 * fx + v_c0, v_cx1 * fx1 + v_c1, sx);
                        let nx10 = lerp_x4(v_cx2 * fx + v_c2, v_cx3 * fx1 + v_c3, sx);
                        let nx01 = lerp_x4(v_cx4 * fx + v_c4, v_cx5 * fx1 + v_c5, sx);
                        let nx11 = lerp_x4(v_cx6 * fx + v_c6, v_cx7 * fx1 + v_c7, sx);
                        let val =
                            lerp_x4(lerp_x4(nx00, nx10, sy_v), lerp_x4(nx01, nx11, sy_v), sz_v);
                        add_x4_tail(dst, row_base + xi, rem, w_v * val);
                        xi += rem;
                    }
                }

                #[cfg(all(target_arch = "wasm32", not(target_feature = "simd128")))]
                for xi in x_start..x_end {
                    let (fx, sx) = (fxs[xi], sxs[xi]);
                    let fx1 = fx - 1.0;
                    let nx00 = lerp_f32(cx[0] * fx + cyz[0], cx[1] * fx1 + cyz[1], sx);
                    let nx10 = lerp_f32(cx[2] * fx + cyz[2], cx[3] * fx1 + cyz[3], sx);
                    let nx01 = lerp_f32(cx[4] * fx + cyz[4], cx[5] * fx1 + cyz[5], sx);
                    let nx11 = lerp_f32(cx[6] * fx + cyz[6], cx[7] * fx1 + cyz[7], sx);
                    let val = lerp_f32(lerp_f32(nx00, nx10, sy), lerp_f32(nx01, nx11, sy), sz);
                    dst[row_base + xi] += weight * val;
                }

                x_start = x_end;
            }
        }
    }
}

/// Combines Perlin and Worley fBm buffers with the Schneider–Vos cauliflower
/// carve and applies monotonic per-y-slice histogram equalisation in sequential
/// `(z, y, x)` memory order.
#[inline]
pub(crate) fn equalize_slice_histograms(
    s: usize,
    perlin_buf: &[f32],
    worley_buf: &[f32],
) -> Vec<u8> {
    let total = s * s * s;
    let mut data = vec![0u8; total];
    let mut hists = vec![0u32; s * 256];
    for z in 0..s {
        let z_base = z * s;
        for y in 0..s {
            let row = (y + z_base) * s;
            let hist_base = y * 256;
            for x in 0..s {
                let i = row + x;
                let perlin = clamp01_f32(0.5 + 0.55 * perlin_buf[i]);
                let worley = clamp01_f32(worley_buf[i]);
                let pw = remap_clamped_f32(perlin, 1.0 - worley, 1.0);
                let raw = clamp01_f32(0.52 * pw + 0.48 * worley);
                let b = (raw * 255.0).clamp(0.0, 255.0) as usize;
                hists[hist_base + b] += 1;
                data[i] = b as u8;
            }
        }
    }

    let denom = ((s * s) as f64).max(1.0);
    let mut luts = vec![0u8; s * 256];
    for y in 0..s {
        let base = y * 256;
        let mut acc = 0u32;
        for i in 0..256 {
            let count = hists[base + i];
            acc += count;
            let cdf = (f64::from(acc) - 0.5 * f64::from(count)) / denom;
            luts[base + i] = (cdf.clamp(0.0, 1.0) * 255.0 + 0.5).min(255.0) as u8;
        }
    }
    for z in 0..s {
        let z_base = z * s;
        for y in 0..s {
            let row = (y + z_base) * s;
            let base = y * 256;
            for cell in &mut data[row..row + s] {
                *cell = luts[base + *cell as usize];
            }
        }
    }
    data
}

/// Generates the deterministic, tileable, per-y-slice histogram-equalised
/// 3D Perlin–Worley base shape volume (`s³` R8 bytes, `x` fastest).
pub(crate) fn generate_base_shape_volume(seed: u64, size: u32) -> Vec<u8> {
    let s = size.max(4) as usize;
    let total = s * s * s;
    let mut rng = Rng::new(seed);

    let perm = build_perm(&mut rng);
    let w3 = worley_points(3, &mut rng);
    let w6 = worley_points(6, &mut rng);
    let w12 = worley_points(12, &mut rng);

    let mut perlin_buf = vec![0.0f32; total];
    accumulate_perlin_grid(s, 2, &perm, 0.48, &mut perlin_buf);
    accumulate_perlin_grid(s, 4, &perm, 0.27, &mut perlin_buf);
    accumulate_perlin_grid(s, 8, &perm, 0.16, &mut perlin_buf);
    if s >= 16 {
        accumulate_perlin_grid(s, 16, &perm, 0.09, &mut perlin_buf);
    }

    let mut worley_buf = vec![0.0f32; total];
    accumulate_worley_grid(s, 3, &w3, 0.58, &mut worley_buf);
    accumulate_worley_grid(s, 6, &w6, 0.27, &mut worley_buf);
    accumulate_worley_grid(s, 12, &w12, 0.15, &mut worley_buf);

    equalize_slice_histograms(s, &perlin_buf, &worley_buf)
}
