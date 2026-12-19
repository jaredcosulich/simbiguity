//! Compact `wasm32` radix-4 `f64` FFT core bit-identical to the native
//! [`F64x2`](crate::simd::F64x2) kernel while minimizing `.wasm` bundle size.

use alloc::vec::Vec;
use core::f64::consts::TAU;

use super::f64_kernel::radix4_stage1_scalar;
use super::{gather_index, sin_cos_twiddle};

#[inline]
fn at(s: &[f64], i: usize) -> f64 {
    s.get(i).copied().unwrap_or(0.0)
}

#[inline]
fn set(s: &mut [f64], i: usize, v: f64) {
    if let Some(slot) = s.get_mut(i) {
        *slot = v;
    }
}

#[inline(never)]
fn store4(sr: &mut [f64], si: &mut [f64], base: usize, step: usize, yr: [f64; 4], yi: [f64; 4]) {
    for p in 0..4 {
        let idx = base + p * step;
        set(sr, idx, yr[p]);
        set(si, idx, yi[p]);
    }
}

/// Compact mixed radix-2/4 `f64` FFT tables for `wasm32`.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Radix4Core {
    pub(super) len: usize,
    /// Interleaved `[c1, s1, c2, s2, c3, s3]` per `(stage, j)` twiddle slot.
    tw: Vec<[f64; 6]>,
}

impl Radix4Core {
    #[inline(never)]
    pub(super) fn new(len: usize) -> Self {
        let odd_radix2 = (len.trailing_zeros() & 1) == 1;
        let mut tw = Vec::new();
        let mut q = if odd_radix2 { 2usize } else { 4usize };
        while q < len {
            let m = q * 4;
            let step = TAU / (m as f64);
            for j in 0..q {
                let jf = j as f64;
                let mut e = [0.0_f64; 6];
                for p in 0..3 {
                    let (s, c) = sin_cos_twiddle((((p + 1) as f64) * jf) * step);
                    e[p * 2] = c;
                    e[p * 2 + 1] = s;
                }
                tw.push(e);
            }
            q = m;
        }
        Self { len, tw }
    }

    /// 1D SoA transform in place using caller-provided scratch (`>= self.len`).
    #[inline(never)]
    pub(super) fn transform_1d(
        &self,
        inverse: bool,
        re: &mut [f64],
        im: &mut [f64],
        scratch_re: &mut [f64],
        scratch_im: &mut [f64],
    ) {
        let n = self.len;
        if n <= 1 {
            return;
        }
        let bits = n.trailing_zeros();
        let odd_radix2 = (bits & 1) == 1;
        if odd_radix2 {
            let half = n / 2;
            for g in 0..half {
                let base = gather_index(2 * g, bits);
                let (r0, i0) = (at(re, base), at(im, base));
                let (r1, i1) = (at(re, base + half), at(im, base + half));
                let dst = g * 2;
                set(scratch_re, dst, r0 + r1);
                set(scratch_im, dst, i0 + i1);
                set(scratch_re, dst + 1, r0 - r1);
                set(scratch_im, dst + 1, i0 - i1);
            }
        } else {
            let q1 = n / 4;
            for g in 0..q1 {
                let base = gather_index(4 * g, bits);
                let (yr, yi) = radix4_stage1_scalar(
                    inverse,
                    at(re, base),
                    at(im, base),
                    at(re, base + q1),
                    at(im, base + q1),
                    at(re, base + q1 * 2),
                    at(im, base + q1 * 2),
                    at(re, base + q1 * 3),
                    at(im, base + q1 * 3),
                );
                let dst = g * 4;
                store4(scratch_re, scratch_im, dst, 1, yr, yi);
            }
        }

        let mut q = if odd_radix2 { 2usize } else { 4usize };
        let mut tw_off = 0usize;
        while q * 4 <= n {
            let m = q * 4;
            let mut k = 0usize;
            while k < n {
                for j in 0..q {
                    let Some(e) = self.tw.get(tw_off + j) else {
                        return;
                    };
                    let (w1r, w1i) = (e[0], if inverse { e[1] } else { -e[1] });
                    let (w2r, w2i) = (e[2], if inverse { e[3] } else { -e[3] });
                    let (w3r, w3i) = (e[4], if inverse { e[5] } else { -e[5] });
                    let i0 = k + j;
                    let (i1, i2, i3) = (i0 + q, i0 + q * 2, i0 + q * 3);
                    let (x1r, x1i) = (at(scratch_re, i1), at(scratch_im, i1));
                    let (x2r, x2i) = (at(scratch_re, i2), at(scratch_im, i2));
                    let (x3r, x3i) = (at(scratch_re, i3), at(scratch_im, i3));
                    let (yr, yi) = radix4_stage1_scalar(
                        inverse,
                        at(scratch_re, i0),
                        at(scratch_im, i0),
                        w1r * x1r - w1i * x1i,
                        w1r * x1i + w1i * x1r,
                        w2r * x2r - w2i * x2i,
                        w2r * x2i + w2i * x2r,
                        w3r * x3r - w3i * x3i,
                        w3r * x3i + w3i * x3r,
                    );
                    store4(scratch_re, scratch_im, i0, q, yr, yi);
                }
                k += m;
            }
            tw_off += q;
            q = m;
        }

        for i in 0..n {
            set(re, i, at(scratch_re, i));
            set(im, i, at(scratch_im, i));
        }
    }

    /// Transforms 8 adjacent columns by delegating to [`Self::column_single`].
    #[allow(clippy::too_many_arguments)]
    pub(super) fn column_strip_8(
        &self,
        inverse: bool,
        re: &mut [f64],
        im: &mut [f64],
        stride: usize,
        col: usize,
        scratch_re: &mut [f64],
        scratch_im: &mut [f64],
    ) {
        for c in 0..8 {
            self.column_single(inverse, re, im, stride, col + c, scratch_re, scratch_im);
        }
    }

    /// Transforms a single column `col` of an `n × stride` SoA grid in place.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn column_single(
        &self,
        inverse: bool,
        re: &mut [f64],
        im: &mut [f64],
        stride: usize,
        col: usize,
        scratch_re: &mut [f64],
        scratch_im: &mut [f64],
    ) {
        let n = self.len;
        if scratch_re.len() < 2 * n || scratch_im.len() < 2 * n {
            return;
        }
        let (col_r, tmp_r) = scratch_re.split_at_mut(n);
        let (col_i, tmp_i) = scratch_im.split_at_mut(n);
        for r in 0..n {
            set(col_r, r, at(re, r * stride + col));
            set(col_i, r, at(im, r * stride + col));
        }
        self.transform_1d(inverse, col_r, col_i, tmp_r, tmp_i);
        for r in 0..n {
            set(re, r * stride + col, at(col_r, r));
            set(im, r * stride + col, at(col_i, r));
        }
    }
}
