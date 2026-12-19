//! Precomputed mixed radix-2/4 tables and 1D/column-strip drivers for `f32` FFTs.

use alloc::vec;
use alloc::vec::Vec;
use core::f64::consts::TAU;

#[cfg(not(all(target_arch = "wasm32", not(target_feature = "simd128"))))]
use super::f32_kernel::{column_strip_8_stage, ld4, radix4_stage1_f32x4, st4};
use super::f32_kernel::{radix4_block_f32, radix4_stage1_scalar};
use super::{build_gather_base, sin_cos_twiddle};

/// Precomputed radix-4 (plus optional leading radix-2) digit-reversal and
/// packed SoA twiddle tables in `f32`.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Radix4CoreF32 {
    pub(super) len: usize,
    odd_radix2: bool,
    gather_base: Vec<usize>,
    tw_stride: usize,
    /// Nine contiguous planes of length `tw_stride`:
    /// `[w1r, w2r, w3r, w1i_fwd, w2i_fwd, w3i_fwd, w1i_inv, w2i_inv, w3i_inv]`.
    tw: Vec<f32>,
}

/// Borrowed view of forward or inverse `f32` radix-4 stage twiddle tables.
pub(super) struct TwiddleRefsF32<'a> {
    pub(super) w1r: &'a [f32],
    pub(super) w1i: &'a [f32],
    pub(super) w2r: &'a [f32],
    pub(super) w2i: &'a [f32],
    pub(super) w3r: &'a [f32],
    pub(super) w3i: &'a [f32],
}

impl Radix4CoreF32 {
    #[cfg_attr(target_arch = "wasm32", inline(never))]
    pub(super) fn new(len: usize) -> Self {
        let (odd_radix2, gather_base) = build_gather_base(len);
        let mut tw_stride = 0usize;
        let mut q = if odd_radix2 { 2usize } else { 4usize };
        while q < len {
            tw_stride += q;
            q *= 4;
        }
        let mut tw = vec![0.0_f32; 9 * tw_stride];
        let mut off = 0usize;
        let mut q = if odd_radix2 { 2usize } else { 4usize };
        while q < len {
            let m = q * 4;
            let step = TAU / (m as f64);
            for j in 0..q {
                let jf = j as f64;
                let idx = off + j;
                for p in 0..3 {
                    let (s, c) = sin_cos_twiddle(((p + 1) as f64) * jf * step);
                    tw[p * tw_stride + idx] = c as f32;
                    tw[(3 + p) * tw_stride + idx] = (-s) as f32;
                    tw[(6 + p) * tw_stride + idx] = s as f32;
                }
            }
            off += q;
            q = m;
        }

        Self {
            len,
            odd_radix2,
            gather_base,
            tw_stride,
            tw,
        }
    }

    #[inline]
    fn twiddles(&self, inverse: bool) -> TwiddleRefsF32<'_> {
        let s = self.tw_stride;
        let im_base = if inverse { 6 * s } else { 3 * s };
        TwiddleRefsF32 {
            w1r: &self.tw[0..s],
            w2r: &self.tw[s..2 * s],
            w3r: &self.tw[2 * s..3 * s],
            w1i: &self.tw[im_base..im_base + s],
            w2i: &self.tw[im_base + s..im_base + 2 * s],
            w3i: &self.tw[im_base + 2 * s..im_base + 3 * s],
        }
    }

    /// 1D SoA transform in place using caller-provided scratch (`>= self.len`).
    #[cfg_attr(target_arch = "wasm32", inline(never))]
    pub(super) fn transform_1d(
        &self,
        inverse: bool,
        re: &mut [f32],
        im: &mut [f32],
        scratch_re: &mut [f32],
        scratch_im: &mut [f32],
    ) {
        let n = self.len;
        if n <= 1 || re.len() < n || im.len() < n || scratch_re.len() < n || scratch_im.len() < n {
            return;
        }

        let sr = &mut scratch_re[..n];
        let si = &mut scratch_im[..n];
        self.stage1_1d(inverse, &re[..n], &im[..n], sr, si);

        let tw = self.twiddles(inverse);
        let mut q = if self.odd_radix2 { 2usize } else { 4usize };
        let mut tw_off = 0usize;
        while q * 4 <= n {
            let m = q * 4;
            let mut k = 0usize;
            while k < n {
                radix4_block_f32(
                    inverse,
                    &mut sr[k..k + m],
                    &mut si[k..k + m],
                    q,
                    &tw,
                    tw_off,
                );
                k += m;
            }
            tw_off += q;
            q = m;
        }
        re[..n].copy_from_slice(sr);
        im[..n].copy_from_slice(si);
    }

    fn stage1_1d(&self, inverse: bool, re: &[f32], im: &[f32], sr: &mut [f32], si: &mut [f32]) {
        let n = self.len;
        if self.odd_radix2 {
            let half = n / 2;
            for (g, &base) in self.gather_base.iter().enumerate() {
                let (r0, i0) = (re[base], im[base]);
                let (r1, i1) = (re[base + half], im[base + half]);
                let dst = g * 2;
                sr[dst] = r0 + r1;
                si[dst] = i0 + i1;
                sr[dst + 1] = r0 - r1;
                si[dst + 1] = i0 - i1;
            }
        } else {
            let q1 = n / 4;
            let q2 = q1 * 2;
            let q3 = q1 * 3;
            for (g, &base) in self.gather_base.iter().enumerate() {
                let (yr, yi) = radix4_stage1_scalar(
                    inverse,
                    re[base],
                    im[base],
                    re[base + q1],
                    im[base + q1],
                    re[base + q2],
                    im[base + q2],
                    re[base + q3],
                    im[base + q3],
                );
                let dst = g * 4;
                sr[dst] = yr[0];
                sr[dst + 1] = yr[1];
                sr[dst + 2] = yr[2];
                sr[dst + 3] = yr[3];
                si[dst] = yi[0];
                si[dst + 1] = yi[1];
                si[dst + 2] = yi[2];
                si[dst + 3] = yi[3];
            }
        }
    }

    /// Transforms 8 adjacent columns (`col..col+8`) of an `n × stride` SoA grid
    /// using two `F32x4` vectors per row inside an L1-resident `8 * n` scratch strip.
    #[cfg_attr(target_arch = "wasm32", inline(never))]
    #[allow(clippy::too_many_arguments)]
    pub(super) fn column_strip_8(
        &self,
        inverse: bool,
        re: &mut [f32],
        im: &mut [f32],
        stride: usize,
        col: usize,
        scratch_re: &mut [f32],
        scratch_im: &mut [f32],
    ) {
        #[cfg(all(target_arch = "wasm32", not(target_feature = "simd128")))]
        {
            for c in 0..8 {
                self.column_single(inverse, re, im, stride, col + c, scratch_re, scratch_im);
            }
        }
        #[cfg(not(all(target_arch = "wasm32", not(target_feature = "simd128"))))]
        {
            let n = self.len;
            if n <= 4 {
                for c in 0..8 {
                    self.column_single(inverse, re, im, stride, col + c, scratch_re, scratch_im);
                }
                return;
            }
            let sr = &mut scratch_re[..8 * n];
            let si = &mut scratch_im[..8 * n];
            self.column_strip_8_stage1(inverse, re, im, stride, col, sr, si);

            let tw = self.twiddles(inverse);
            let mut q = if self.odd_radix2 { 2usize } else { 4usize };
            let mut tw_off = 0usize;
            while q * 4 <= n {
                column_strip_8_stage(inverse, sr, si, n, q, &tw, tw_off);
                tw_off += q;
                q *= 4;
            }
            for r in 0..n {
                let src = r * 8;
                let dst = r * stride + col;
                re[dst..dst + 8].copy_from_slice(&sr[src..src + 8]);
                im[dst..dst + 8].copy_from_slice(&si[src..src + 8]);
            }
        }
    }

    #[cfg(not(all(target_arch = "wasm32", not(target_feature = "simd128"))))]
    #[allow(clippy::too_many_arguments)]
    fn column_strip_8_stage1(
        &self,
        inverse: bool,
        re: &[f32],
        im: &[f32],
        stride: usize,
        col: usize,
        sr: &mut [f32],
        si: &mut [f32],
    ) {
        let n = self.len;
        if self.odd_radix2 {
            let half = n / 2;
            for (g, &base) in self.gather_base.iter().enumerate() {
                let s0 = base * stride + col;
                let s1 = (base + half) * stride + col;
                let d0 = (g * 2) * 8;
                for lane in 0..2 {
                    let h = lane * 4;
                    let (r0, i0) = (ld4(re, s0 + h), ld4(im, s0 + h));
                    let (r1, i1) = (ld4(re, s1 + h), ld4(im, s1 + h));
                    st4(sr, d0 + h, r0 + r1);
                    st4(si, d0 + h, i0 + i1);
                    st4(sr, d0 + 8 + h, r0 - r1);
                    st4(si, d0 + 8 + h, i0 - i1);
                }
            }
        } else {
            let q1 = n / 4;
            let q2 = q1 * 2;
            let q3 = q1 * 3;
            for (g, &base) in self.gather_base.iter().enumerate() {
                let s0 = base * stride + col;
                let s1 = (base + q1) * stride + col;
                let s2 = (base + q2) * stride + col;
                let s3 = (base + q3) * stride + col;
                let d0 = (g * 4) * 8;
                for lane in 0..2 {
                    let h = lane * 4;
                    let (yr, yi) = radix4_stage1_f32x4(
                        inverse,
                        ld4(re, s0 + h),
                        ld4(im, s0 + h),
                        ld4(re, s1 + h),
                        ld4(im, s1 + h),
                        ld4(re, s2 + h),
                        ld4(im, s2 + h),
                        ld4(re, s3 + h),
                        ld4(im, s3 + h),
                    );
                    st4(sr, d0 + h, yr[0]);
                    st4(si, d0 + h, yi[0]);
                    st4(sr, d0 + 8 + h, yr[1]);
                    st4(si, d0 + 8 + h, yi[1]);
                    st4(sr, d0 + 16 + h, yr[2]);
                    st4(si, d0 + 16 + h, yi[2]);
                    st4(sr, d0 + 24 + h, yr[3]);
                    st4(si, d0 + 24 + h, yi[3]);
                }
            }
        }
    }

    /// Transforms a single column `col` of an `n × stride` SoA grid in place
    /// using `scratch_re`/`scratch_im` of length `>= 2 * n`.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn column_single(
        &self,
        inverse: bool,
        re: &mut [f32],
        im: &mut [f32],
        stride: usize,
        col: usize,
        scratch_re: &mut [f32],
        scratch_im: &mut [f32],
    ) {
        let n = self.len;
        let (col_r, tmp_r) = scratch_re[..2 * n].split_at_mut(n);
        let (col_i, tmp_i) = scratch_im[..2 * n].split_at_mut(n);
        for r in 0..n {
            col_r[r] = re[r * stride + col];
            col_i[r] = im[r * stride + col];
        }
        self.transform_1d(inverse, col_r, col_i, tmp_r, tmp_i);
        for r in 0..n {
            re[r * stride + col] = col_r[r];
            im[r * stride + col] = col_i[r];
        }
    }
}
