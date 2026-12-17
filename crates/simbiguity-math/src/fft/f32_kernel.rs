//! Single-precision (`f32`) radix-4 SIMD butterfly and column-strip kernels.

#[cfg(not(all(target_arch = "wasm32", not(target_feature = "simd128"))))]
use crate::simd::F32x4;

use super::f32_core::TwiddleRefsF32;

#[cfg(not(all(target_arch = "wasm32", not(target_feature = "simd128"))))]
#[cfg_attr(not(target_arch = "wasm32"), inline(always))]
pub(super) fn ld4(s: &[f32], i: usize) -> F32x4 {
    F32x4::new(s[i], s[i + 1], s[i + 2], s[i + 3])
}

#[cfg(not(all(target_arch = "wasm32", not(target_feature = "simd128"))))]
#[cfg_attr(not(target_arch = "wasm32"), inline(always))]
pub(super) fn st4(s: &mut [f32], i: usize, v: F32x4) {
    let [a, b, c, d] = v.to_array();
    s[i] = a;
    s[i + 1] = b;
    s[i + 2] = c;
    s[i + 3] = d;
}

/// Scales every element of `slice` by `factor` using four-wide [`F32x4`] SIMD.
#[cfg(not(all(target_arch = "wasm32", not(target_feature = "simd128"))))]
#[inline]
pub(super) fn scale_f32_simd(slice: &mut [f32], factor: f32) {
    let s = F32x4::splat(factor);
    let quads = slice.len() / 4;
    let aligned = quads * 4;
    let body = &mut slice[..aligned];
    for p in 0..quads {
        let i = p * 4;
        st4(body, i, ld4(body, i) * s);
    }
    for x in &mut slice[aligned..] {
        *x *= factor;
    }
}

/// Scales every element of `slice` by `factor` (compact scalar WASM build).
#[cfg(all(target_arch = "wasm32", not(target_feature = "simd128")))]
pub(super) fn scale_f32_simd(slice: &mut [f32], factor: f32) {
    for x in slice {
        *x *= factor;
    }
}

/// Twiddle-free scalar radix-4 butterfly used in Stage 1 of 1D `f32` transforms.
#[cfg_attr(not(target_arch = "wasm32"), inline)]
#[cfg_attr(target_arch = "wasm32", inline(never))]
#[allow(clippy::too_many_arguments)]
pub(super) fn radix4_stage1_scalar(
    inverse: bool,
    x0r: f32,
    x0i: f32,
    x1r: f32,
    x1i: f32,
    x2r: f32,
    x2i: f32,
    x3r: f32,
    x3i: f32,
) -> ([f32; 4], [f32; 4]) {
    let a0r = x0r + x2r;
    let a0i = x0i + x2i;
    let a1r = x0r - x2r;
    let a1i = x0i - x2i;
    let a2r = x1r + x3r;
    let a2i = x1i + x3i;
    let a3r = x1r - x3r;
    let a3i = x1i - x3i;

    let y0r = a0r + a2r;
    let y0i = a0i + a2i;
    let y2r = a0r - a2r;
    let y2i = a0i - a2i;
    let (y1r, y1i, y3r, y3i) = if inverse {
        (a1r - a3i, a1i + a3r, a1r + a3i, a1i - a3r)
    } else {
        (a1r + a3i, a1i - a3r, a1r - a3i, a1i + a3r)
    };
    ([y0r, y1r, y2r, y3r], [y0i, y1i, y2i, y3i])
}

/// Twiddle-free four-wide [`F32x4`] radix-4 butterfly.
#[cfg(not(all(target_arch = "wasm32", not(target_feature = "simd128"))))]
#[inline]
#[allow(clippy::too_many_arguments)]
pub(super) fn radix4_stage1_f32x4(
    inverse: bool,
    x0r: F32x4,
    x0i: F32x4,
    x1r: F32x4,
    x1i: F32x4,
    x2r: F32x4,
    x2i: F32x4,
    x3r: F32x4,
    x3i: F32x4,
) -> ([F32x4; 4], [F32x4; 4]) {
    let a0r = x0r + x2r;
    let a0i = x0i + x2i;
    let a1r = x0r - x2r;
    let a1i = x0i - x2i;
    let a2r = x1r + x3r;
    let a2i = x1i + x3i;
    let a3r = x1r - x3r;
    let a3i = x1i - x3i;

    let y0r = a0r + a2r;
    let y0i = a0i + a2i;
    let y2r = a0r - a2r;
    let y2i = a0i - a2i;
    let (y1r, y1i, y3r, y3i) = if inverse {
        (a1r - a3i, a1i + a3r, a1r + a3i, a1i - a3r)
    } else {
        (a1r + a3i, a1i - a3r, a1r - a3i, a1i + a3r)
    };
    ([y0r, y1r, y2r, y3r], [y0i, y1i, y2i, y3i])
}

/// Twiddled four-wide [`F32x4`] radix-4 butterfly.
#[cfg(not(all(target_arch = "wasm32", not(target_feature = "simd128"))))]
#[inline]
#[allow(clippy::too_many_arguments)]
pub(super) fn radix4_butterfly_f32x4(
    inverse: bool,
    x0r: F32x4,
    x0i: F32x4,
    x1r: F32x4,
    x1i: F32x4,
    x2r: F32x4,
    x2i: F32x4,
    x3r: F32x4,
    x3i: F32x4,
    w1r: F32x4,
    w1i: F32x4,
    w2r: F32x4,
    w2i: F32x4,
    w3r: F32x4,
    w3i: F32x4,
) -> ([F32x4; 4], [F32x4; 4]) {
    let t1r = w1r * x1r - w1i * x1i;
    let t1i = w1r * x1i + w1i * x1r;
    let t2r = w2r * x2r - w2i * x2i;
    let t2i = w2r * x2i + w2i * x2r;
    let t3r = w3r * x3r - w3i * x3i;
    let t3i = w3r * x3i + w3i * x3r;
    radix4_stage1_f32x4(inverse, x0r, x0i, t1r, t1i, t2r, t2i, t3r, t3i)
}

/// Applies one in-place `f32` radix-4 block of quarter-size `q` (`q >= 2`, even).
#[cfg(not(all(target_arch = "wasm32", not(target_feature = "simd128"))))]
pub(super) fn radix4_block_f32(
    inverse: bool,
    blk_r: &mut [f32],
    blk_i: &mut [f32],
    q: usize,
    tw: &TwiddleRefsF32<'_>,
    tw_off: usize,
) {
    let (r01, r23) = blk_r.split_at_mut(2 * q);
    let (r0, r1) = r01.split_at_mut(q);
    let (r2, r3) = r23.split_at_mut(q);
    let (i01, i23) = blk_i.split_at_mut(2 * q);
    let (i0, i1) = i01.split_at_mut(q);
    let (i2, i3) = i23.split_at_mut(q);

    if q >= 4 {
        let quads = q / 4;
        for p in 0..quads {
            let j = p * 4;
            let tj = tw_off + j;
            let (yr, yi) = radix4_butterfly_f32x4(
                inverse,
                ld4(r0, j),
                ld4(i0, j),
                ld4(r1, j),
                ld4(i1, j),
                ld4(r2, j),
                ld4(i2, j),
                ld4(r3, j),
                ld4(i3, j),
                ld4(tw.w1r, tj),
                ld4(tw.w1i, tj),
                ld4(tw.w2r, tj),
                ld4(tw.w2i, tj),
                ld4(tw.w3r, tj),
                ld4(tw.w3i, tj),
            );
            st4(r0, j, yr[0]);
            st4(i0, j, yi[0]);
            st4(r1, j, yr[1]);
            st4(i1, j, yi[1]);
            st4(r2, j, yr[2]);
            st4(i2, j, yi[2]);
            st4(r3, j, yr[3]);
            st4(i3, j, yi[3]);
        }
    } else if q == 2 {
        let (yr, yi) = radix4_butterfly_f32x4(
            inverse,
            F32x4::new(r0[0], r0[1], 0.0, 0.0),
            F32x4::new(i0[0], i0[1], 0.0, 0.0),
            F32x4::new(r1[0], r1[1], 0.0, 0.0),
            F32x4::new(i1[0], i1[1], 0.0, 0.0),
            F32x4::new(r2[0], r2[1], 0.0, 0.0),
            F32x4::new(i2[0], i2[1], 0.0, 0.0),
            F32x4::new(r3[0], r3[1], 0.0, 0.0),
            F32x4::new(i3[0], i3[1], 0.0, 0.0),
            F32x4::new(tw.w1r[tw_off], tw.w1r[tw_off + 1], 0.0, 0.0),
            F32x4::new(tw.w1i[tw_off], tw.w1i[tw_off + 1], 0.0, 0.0),
            F32x4::new(tw.w2r[tw_off], tw.w2r[tw_off + 1], 0.0, 0.0),
            F32x4::new(tw.w2i[tw_off], tw.w2i[tw_off + 1], 0.0, 0.0),
            F32x4::new(tw.w3r[tw_off], tw.w3r[tw_off + 1], 0.0, 0.0),
            F32x4::new(tw.w3i[tw_off], tw.w3i[tw_off + 1], 0.0, 0.0),
        );
        let rs = [r0, r1, r2, r3];
        let is = [i0, i1, i2, i3];
        for k in 0..4 {
            let [a, b, _, _] = yr[k].to_array();
            rs[k][0] = a;
            rs[k][1] = b;
            let [a, b, _, _] = yi[k].to_array();
            is[k][0] = a;
            is[k][1] = b;
        }
    }
}

/// Applies one in-place `f32` radix-4 block of quarter-size `q` (compact scalar WASM).
#[cfg(all(target_arch = "wasm32", not(target_feature = "simd128")))]
pub(super) fn radix4_block_f32(
    inverse: bool,
    blk_r: &mut [f32],
    blk_i: &mut [f32],
    q: usize,
    tw: &TwiddleRefsF32<'_>,
    tw_off: usize,
) {
    let (r01, r23) = blk_r.split_at_mut(2 * q);
    let (r0, r1) = r01.split_at_mut(q);
    let (r2, r3) = r23.split_at_mut(q);
    let (i01, i23) = blk_i.split_at_mut(2 * q);
    let (i0, i1) = i01.split_at_mut(q);
    let (i2, i3) = i23.split_at_mut(q);

    for j in 0..q {
        let tj = tw_off + j;
        let (w1r, w1i) = (tw.w1r[tj], tw.w1i[tj]);
        let (w2r, w2i) = (tw.w2r[tj], tw.w2i[tj]);
        let (w3r, w3i) = (tw.w3r[tj], tw.w3i[tj]);
        let (x1r, x1i) = (r1[j], i1[j]);
        let (x2r, x2i) = (r2[j], i2[j]);
        let (x3r, x3i) = (r3[j], i3[j]);
        let (yr, yi) = radix4_stage1_scalar(
            inverse,
            r0[j],
            i0[j],
            w1r * x1r - w1i * x1i,
            w1r * x1i + w1i * x1r,
            w2r * x2r - w2i * x2i,
            w2r * x2i + w2i * x2r,
            w3r * x3r - w3i * x3i,
            w3r * x3i + w3i * x3r,
        );
        r0[j] = yr[0];
        i0[j] = yi[0];
        r1[j] = yr[1];
        i1[j] = yi[1];
        r2[j] = yr[2];
        i2[j] = yi[2];
        r3[j] = yr[3];
        i3[j] = yi[3];
    }
}

/// Runs one radix-4 stage in place across an L1 `8 * n` column strip.
#[cfg(not(all(target_arch = "wasm32", not(target_feature = "simd128"))))]
pub(super) fn column_strip_8_stage(
    inverse: bool,
    sr: &mut [f32],
    si: &mut [f32],
    n: usize,
    q: usize,
    tw: &TwiddleRefsF32<'_>,
    tw_off: usize,
) {
    let q8 = q * 8;
    let m8 = q8 * 4;
    let total8 = n * 8;

    let mut blk_off = 0usize;
    while blk_off < total8 {
        let (r01, r23) = sr[blk_off..blk_off + m8].split_at_mut(2 * q8);
        let (r0, r1) = r01.split_at_mut(q8);
        let (r2, r3) = r23.split_at_mut(q8);
        let (i01, i23) = si[blk_off..blk_off + m8].split_at_mut(2 * q8);
        let (i0, i1) = i01.split_at_mut(q8);
        let (i2, i3) = i23.split_at_mut(q8);

        for j in 0..q {
            let tj = tw_off + j;
            let (w1r, w1i) = (F32x4::splat(tw.w1r[tj]), F32x4::splat(tw.w1i[tj]));
            let (w2r, w2i) = (F32x4::splat(tw.w2r[tj]), F32x4::splat(tw.w2i[tj]));
            let (w3r, w3i) = (F32x4::splat(tw.w3r[tj]), F32x4::splat(tw.w3i[tj]));
            let base = j * 8;
            for lane in 0..2 {
                let p = base + lane * 4;
                let (yr, yi) = radix4_butterfly_f32x4(
                    inverse,
                    ld4(r0, p),
                    ld4(i0, p),
                    ld4(r1, p),
                    ld4(i1, p),
                    ld4(r2, p),
                    ld4(i2, p),
                    ld4(r3, p),
                    ld4(i3, p),
                    w1r,
                    w1i,
                    w2r,
                    w2i,
                    w3r,
                    w3i,
                );
                st4(r0, p, yr[0]);
                st4(i0, p, yi[0]);
                st4(r1, p, yr[1]);
                st4(i1, p, yi[1]);
                st4(r2, p, yr[2]);
                st4(i2, p, yi[2]);
                st4(r3, p, yr[3]);
                st4(i3, p, yi[3]);
            }
        }
        blk_off += m8;
    }
}
