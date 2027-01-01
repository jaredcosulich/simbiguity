//! Precomputed mixed radix-2/4 tables and 1D/column-strip drivers for `f64` FFTs.

use alloc::vec;
use alloc::vec::Vec;
use core::f64::consts::TAU;

use crate::float;

use super::build_gather_base;
use super::f64_kernel::{
    column_strip_8_stage, ld2, radix4_block_f64, radix4_stage1_f64x2, radix4_stage1_scalar, st2,
};

/// Precomputed mixed radix-2/4 digit-reversal indices and packed SoA twiddle
/// tables for one `f64` power-of-two length `N`.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Radix4Core {
    pub(super) len: usize,
    pub(super) odd_radix2: bool,
    pub(super) gather_base: Vec<usize>,
    tw_stride: usize,
    /// Nine contiguous planes of length `tw_stride`:
    /// `[w1r, w2r, w3r, w1i_fwd, w2i_fwd, w3i_fwd, w1i_inv, w2i_inv, w3i_inv]`.
    tw: Vec<f64>,
}

/// Borrowed view of forward or inverse radix-4 stage twiddle tables.
pub(super) struct TwiddleRefs<'a> {
    pub(super) w1r: &'a [f64],
    pub(super) w1i: &'a [f64],
    pub(super) w2r: &'a [f64],
    pub(super) w2i: &'a [f64],
    pub(super) w3r: &'a [f64],
    pub(super) w3i: &'a [f64],
}

impl Radix4Core {
    pub(super) fn new(len: usize) -> Self {
        let (odd_radix2, gather_base) = build_gather_base(len);
        let mut tw_stride = 0usize;
        let mut q = if odd_radix2 { 2usize } else { 4usize };
        while q < len {
            tw_stride += q;
            q *= 4;
        }
        let mut tw = vec![0.0_f64; 9 * tw_stride];
        let mut off = 0usize;
        let mut q = if odd_radix2 { 2usize } else { 4usize };
        while q < len {
            let m = q * 4;
            let step = TAU / (m as f64);
            for j in 0..q {
                let jf = j as f64;
                let idx = off + j;
                for p in 0..3 {
                    let (s, c) = float::sin_cos((((p + 1) as f64) * jf) * step);
                    if let Some(slot) = tw.get_mut(p * tw_stride + idx) {
                        *slot = c;
                    }
                    if let Some(slot) = tw.get_mut((3 + p) * tw_stride + idx) {
                        *slot = -s;
                    }
                    if let Some(slot) = tw.get_mut((6 + p) * tw_stride + idx) {
                        *slot = s;
                    }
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
    fn twiddles(&self, inverse: bool) -> TwiddleRefs<'_> {
        let s = self.tw_stride;
        let im_base = if inverse { 6 * s } else { 3 * s };
        TwiddleRefs {
            w1r: &self.tw[0..s],
            w2r: &self.tw[s..2 * s],
            w3r: &self.tw[2 * s..3 * s],
            w1i: &self.tw[im_base..im_base + s],
            w2i: &self.tw[im_base + s..im_base + 2 * s],
            w3i: &self.tw[im_base + 2 * s..im_base + 3 * s],
        }
    }

    /// 1D SoA transform in place using caller-provided scratch (`>= self.len`).
    pub(super) fn transform_1d(
        &self,
        inverse: bool,
        re: &mut [f64],
        im: &mut [f64],
        scratch_re: &mut [f64],
        scratch_im: &mut [f64],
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
                radix4_block_f64(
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

    fn stage1_1d(&self, inverse: bool, re: &[f64], im: &[f64], sr: &mut [f64], si: &mut [f64]) {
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
                sr[dst..dst + 4].copy_from_slice(&yr);
                si[dst..dst + 4].copy_from_slice(&yi);
            }
        }
    }

    /// Transforms 8 adjacent columns (`col..col+8`, one 64-byte cache line per
    /// row) of an `n × stride` SoA grid using `F64x2` SIMD inside an `8 * n`
    /// scratch strip, avoiding full-grid transposes.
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
        let start_q = if self.odd_radix2 { 2usize } else { 4usize };
        self.finish_column_strip_8(inverse, re, im, stride, col, sr, si, start_q);
    }

    /// Runs post-stage-1 radix-4 stages over the `8 × n` strip scratch and
    /// scatters the transformed columns back to `re`/`im`.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn finish_column_strip_8(
        &self,
        inverse: bool,
        re: &mut [f64],
        im: &mut [f64],
        stride: usize,
        col: usize,
        sr: &mut [f64],
        si: &mut [f64],
        mut q: usize,
    ) {
        let n = self.len;
        let tw = self.twiddles(inverse);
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

    #[allow(clippy::too_many_arguments)]
    fn column_strip_8_stage1(
        &self,
        inverse: bool,
        re: &[f64],
        im: &[f64],
        stride: usize,
        col: usize,
        sr: &mut [f64],
        si: &mut [f64],
    ) {
        let n = self.len;
        if self.odd_radix2 {
            let half = n / 2;
            for (g, &base) in self.gather_base.iter().enumerate() {
                let s0 = base * stride + col;
                let s1 = (base + half) * stride + col;
                let d0 = (g * 2) * 8;
                for lane in 0..4 {
                    let h = lane * 2;
                    let (r0, i0) = (ld2(re, s0 + h), ld2(im, s0 + h));
                    let (r1, i1) = (ld2(re, s1 + h), ld2(im, s1 + h));
                    st2(sr, d0 + h, r0 + r1);
                    st2(si, d0 + h, i0 + i1);
                    st2(sr, d0 + 8 + h, r0 - r1);
                    st2(si, d0 + 8 + h, i0 - i1);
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
                let re0 = &re[s0..s0 + 8];
                let im0 = &im[s0..s0 + 8];
                let re1 = &re[s1..s1 + 8];
                let im1 = &im[s1..s1 + 8];
                let re2 = &re[s2..s2 + 8];
                let im2 = &im[s2..s2 + 8];
                let re3 = &re[s3..s3 + 8];
                let im3 = &im[s3..s3 + 8];
                let sr_blk = &mut sr[d0..d0 + 32];
                let si_blk = &mut si[d0..d0 + 32];
                for lane in 0..4 {
                    let h = lane * 2;
                    let (yr, yi) = radix4_stage1_f64x2(
                        inverse,
                        ld2(re0, h),
                        ld2(im0, h),
                        ld2(re1, h),
                        ld2(im1, h),
                        ld2(re2, h),
                        ld2(im2, h),
                        ld2(re3, h),
                        ld2(im3, h),
                    );
                    st2(sr_blk, h, yr[0]);
                    st2(si_blk, h, yi[0]);
                    st2(sr_blk, 8 + h, yr[1]);
                    st2(si_blk, 8 + h, yi[1]);
                    st2(sr_blk, 16 + h, yr[2]);
                    st2(si_blk, 16 + h, yi[2]);
                    st2(sr_blk, 24 + h, yr[3]);
                    st2(si_blk, 24 + h, yi[3]);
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
        re: &mut [f64],
        im: &mut [f64],
        stride: usize,
        col: usize,
        scratch_re: &mut [f64],
        scratch_im: &mut [f64],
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
