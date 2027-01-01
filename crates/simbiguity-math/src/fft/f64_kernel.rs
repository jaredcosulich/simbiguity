//! Double-precision (`f64`) radix-4 SIMD butterfly and column-strip kernels.

use crate::simd::F64x2;

#[cfg(not(target_arch = "wasm32"))]
use super::f64_core::TwiddleRefs;

#[cfg_attr(not(target_arch = "wasm32"), inline(always))]
pub(super) fn ld2(s: &[f64], i: usize) -> F64x2 {
    F64x2::new(s[i], s[i + 1])
}

#[cfg_attr(not(target_arch = "wasm32"), inline(always))]
pub(super) fn st2(s: &mut [f64], i: usize, v: F64x2) {
    let [a, b] = v.to_array();
    s[i] = a;
    s[i + 1] = b;
}

/// Scales every element of `slice` by `factor` using two-wide [`F64x2`] SIMD.
#[inline]
pub(super) fn scale_f64_simd(slice: &mut [f64], factor: f64) {
    let s = F64x2::splat(factor);
    let pairs = slice.len() / 2;
    let even = pairs * 2;
    let body = &mut slice[..even];
    for p in 0..pairs {
        let i = p * 2;
        st2(body, i, ld2(body, i) * s);
    }
    if even < slice.len() {
        slice[even] *= factor;
    }
}

/// Twiddle-free scalar radix-4 butterfly used in Stage 1 of 1D `f64` transforms.
#[cfg_attr(not(target_arch = "wasm32"), inline)]
#[cfg_attr(target_arch = "wasm32", inline(never))]
#[allow(clippy::too_many_arguments)]
pub(super) fn radix4_stage1_scalar(
    inverse: bool,
    x0r: f64,
    x0i: f64,
    x1r: f64,
    x1i: f64,
    x2r: f64,
    x2i: f64,
    x3r: f64,
    x3i: f64,
) -> ([f64; 4], [f64; 4]) {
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

/// Twiddle-free two-wide [`F64x2`] radix-4 butterfly.
#[cfg(not(target_arch = "wasm32"))]
#[inline(always)]
#[allow(clippy::too_many_arguments)]
pub(super) fn radix4_stage1_f64x2(
    inverse: bool,
    x0r: F64x2,
    x0i: F64x2,
    x1r: F64x2,
    x1i: F64x2,
    x2r: F64x2,
    x2i: F64x2,
    x3r: F64x2,
    x3i: F64x2,
) -> ([F64x2; 4], [F64x2; 4]) {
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

/// Twiddled two-wide [`F64x2`] radix-4 decimation-in-time butterfly.
#[cfg(not(target_arch = "wasm32"))]
#[inline(always)]
#[allow(clippy::too_many_arguments)]
pub(super) fn radix4_butterfly_f64x2(
    inverse: bool,
    x0r: F64x2,
    x0i: F64x2,
    x1r: F64x2,
    x1i: F64x2,
    x2r: F64x2,
    x2i: F64x2,
    x3r: F64x2,
    x3i: F64x2,
    w1r: F64x2,
    w1i: F64x2,
    w2r: F64x2,
    w2i: F64x2,
    w3r: F64x2,
    w3i: F64x2,
) -> ([F64x2; 4], [F64x2; 4]) {
    let t1r = w1r * x1r - w1i * x1i;
    let t1i = w1r * x1i + w1i * x1r;
    let t2r = w2r * x2r - w2i * x2i;
    let t2i = w2r * x2i + w2i * x2r;
    let t3r = w3r * x3r - w3i * x3i;
    let t3i = w3r * x3i + w3i * x3r;
    radix4_stage1_f64x2(inverse, x0r, x0i, t1r, t1i, t2r, t2i, t3r, t3i)
}

/// Applies one in-place radix-4 block of quarter-size `q` (`q >= 2`, even).
#[cfg(not(target_arch = "wasm32"))]
pub(super) fn radix4_block_f64(
    inverse: bool,
    blk_r: &mut [f64],
    blk_i: &mut [f64],
    q: usize,
    tw: &TwiddleRefs<'_>,
    tw_off: usize,
) {
    let (r01, r23) = blk_r.split_at_mut(2 * q);
    let (r0, r1) = r01.split_at_mut(q);
    let (r2, r3) = r23.split_at_mut(q);
    let (i01, i23) = blk_i.split_at_mut(2 * q);
    let (i0, i1) = i01.split_at_mut(q);
    let (i2, i3) = i23.split_at_mut(q);

    let pairs = q / 2;
    for p in 0..pairs {
        let j = p * 2;
        let tj = tw_off + j;
        let (yr, yi) = radix4_butterfly_f64x2(
            inverse,
            ld2(r0, j),
            ld2(i0, j),
            ld2(r1, j),
            ld2(i1, j),
            ld2(r2, j),
            ld2(i2, j),
            ld2(r3, j),
            ld2(i3, j),
            ld2(tw.w1r, tj),
            ld2(tw.w1i, tj),
            ld2(tw.w2r, tj),
            ld2(tw.w2i, tj),
            ld2(tw.w3r, tj),
            ld2(tw.w3i, tj),
        );
        st2(r0, j, yr[0]);
        st2(i0, j, yi[0]);
        st2(r1, j, yr[1]);
        st2(i1, j, yi[1]);
        st2(r2, j, yr[2]);
        st2(i2, j, yi[2]);
        st2(r3, j, yr[3]);
        st2(i3, j, yi[3]);
    }
}

/// Runs one radix-4 stage in place across an L1 `8 * n` column strip.
#[cfg(not(target_arch = "wasm32"))]
pub(super) fn column_strip_8_stage(
    inverse: bool,
    sr: &mut [f64],
    si: &mut [f64],
    n: usize,
    q: usize,
    tw: &TwiddleRefs<'_>,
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
            let (w1r, w1i) = (F64x2::splat(tw.w1r[tj]), F64x2::splat(tw.w1i[tj]));
            let (w2r, w2i) = (F64x2::splat(tw.w2r[tj]), F64x2::splat(tw.w2i[tj]));
            let (w3r, w3i) = (F64x2::splat(tw.w3r[tj]), F64x2::splat(tw.w3i[tj]));
            let base = j * 8;
            let r0j = &mut r0[base..base + 8];
            let i0j = &mut i0[base..base + 8];
            let r1j = &mut r1[base..base + 8];
            let i1j = &mut i1[base..base + 8];
            let r2j = &mut r2[base..base + 8];
            let i2j = &mut i2[base..base + 8];
            let r3j = &mut r3[base..base + 8];
            let i3j = &mut i3[base..base + 8];
            for lane in 0..4 {
                let p = lane * 2;
                let (yr, yi) = radix4_butterfly_f64x2(
                    inverse,
                    ld2(r0j, p),
                    ld2(i0j, p),
                    ld2(r1j, p),
                    ld2(i1j, p),
                    ld2(r2j, p),
                    ld2(i2j, p),
                    ld2(r3j, p),
                    ld2(i3j, p),
                    w1r,
                    w1i,
                    w2r,
                    w2i,
                    w3r,
                    w3i,
                );
                st2(r0j, p, yr[0]);
                st2(i0j, p, yi[0]);
                st2(r1j, p, yr[1]);
                st2(i1j, p, yi[1]);
                st2(r2j, p, yr[2]);
                st2(i2j, p, yi[2]);
                st2(r3j, p, yr[3]);
                st2(i3j, p, yi[3]);
            }
        }
        blk_off += m8;
    }
}
