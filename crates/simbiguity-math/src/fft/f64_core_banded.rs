//! Banded native radix-4 8-column strip driver for sparse-band `f64` 2D FFTs.

use crate::simd::F64x2;

use super::f64_core::Radix4Core;
use super::f64_kernel::{ld2, radix4_stage1_f64x2, st2};

#[inline(always)]
fn banded_stage1_row0_only(
    re: &[f64],
    im: &[f64],
    s0: usize,
    sr: &mut [f64],
    si: &mut [f64],
    d0: usize,
) {
    for lane in 0..4 {
        let h = lane * 2;
        let (r0, i0) = (ld2(re, s0 + h), ld2(im, s0 + h));
        st2(sr, d0 + h, r0);
        st2(si, d0 + h, i0);
        st2(sr, d0 + 8 + h, r0);
        st2(si, d0 + 8 + h, i0);
        st2(sr, d0 + 16 + h, r0);
        st2(si, d0 + 16 + h, i0);
        st2(sr, d0 + 24 + h, r0);
        st2(si, d0 + 24 + h, i0);
    }
}

#[inline(always)]
#[allow(clippy::too_many_arguments)]
fn banded_stage1_row3_only(
    inverse: bool,
    re: &[f64],
    im: &[f64],
    s3: usize,
    zero: F64x2,
    sr: &mut [f64],
    si: &mut [f64],
    d0: usize,
) {
    for lane in 0..4 {
        let h = lane * 2;
        let (r3, i3) = (ld2(re, s3 + h), ld2(im, s3 + h));
        let nr3 = zero - r3;
        let ni3 = zero - i3;
        let (y1r, y1i, y3r, y3i) = if inverse {
            (zero - ni3, nr3, ni3, zero - nr3)
        } else {
            (ni3, zero - nr3, zero - ni3, nr3)
        };
        st2(sr, d0 + h, r3);
        st2(si, d0 + h, i3);
        st2(sr, d0 + 8 + h, y1r);
        st2(si, d0 + 8 + h, y1i);
        st2(sr, d0 + 16 + h, nr3);
        st2(si, d0 + 16 + h, ni3);
        st2(sr, d0 + 24 + h, y3r);
        st2(si, d0 + 24 + h, y3i);
    }
}

#[inline(always)]
#[allow(clippy::too_many_arguments)]
fn banded_stage1_row0_and_row3(
    inverse: bool,
    re: &[f64],
    im: &[f64],
    s0: usize,
    s3: usize,
    zero: F64x2,
    sr: &mut [f64],
    si: &mut [f64],
    d0: usize,
) {
    for lane in 0..4 {
        let h = lane * 2;
        let (yr, yi) = radix4_stage1_f64x2(
            inverse,
            ld2(re, s0 + h),
            ld2(im, s0 + h),
            zero,
            zero,
            zero,
            zero,
            ld2(re, s3 + h),
            ld2(im, s3 + h),
        );
        st2(sr, d0 + h, yr[0]);
        st2(si, d0 + h, yi[0]);
        st2(sr, d0 + 8 + h, yr[1]);
        st2(si, d0 + 8 + h, yi[1]);
        st2(sr, d0 + 16 + h, yr[2]);
        st2(si, d0 + 16 + h, yi[2]);
        st2(sr, d0 + 24 + h, yr[3]);
        st2(si, d0 + 24 + h, yi[3]);
    }
}

impl Radix4Core {
    /// Transforms 8 adjacent columns (`col..col+8`) when only rows
    /// `0..=active_max_z` and `(n - active_max_z)..n` (with `active_max_z < n / 4`
    /// and even radix-4 power of two) carry non-zero frequency energy, skipping
    /// reads from inactive middle rows in stage 1.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn column_strip_8_banded(
        &self,
        inverse: bool,
        re: &mut [f64],
        im: &mut [f64],
        stride: usize,
        col: usize,
        active_max_z: usize,
        scratch_re: &mut [f64],
        scratch_im: &mut [f64],
    ) {
        let n = self.len;
        let sr = &mut scratch_re[..8 * n];
        let si = &mut scratch_im[..8 * n];
        self.column_strip_8_stage1_banded(inverse, re, im, stride, col, active_max_z, sr, si);
        self.finish_column_strip_8(inverse, re, im, stride, col, sr, si, 4);
    }

    #[allow(clippy::too_many_arguments)]
    fn column_strip_8_stage1_banded(
        &self,
        inverse: bool,
        re: &[f64],
        im: &[f64],
        stride: usize,
        col: usize,
        active_max_z: usize,
        sr: &mut [f64],
        si: &mut [f64],
    ) {
        let n = self.len;
        let q1 = n / 4;
        let q3 = q1 * 3;
        let zero = F64x2::splat(0.0);
        for (g, &base) in self.gather_base.iter().enumerate() {
            let d0 = (g * 4) * 8;
            let has_0 = base <= active_max_z;
            let has_3 = active_max_z > 0 && base >= q1 - active_max_z;
            match (has_0, has_3) {
                (false, false) => {
                    sr[d0..d0 + 32].fill(0.0);
                    si[d0..d0 + 32].fill(0.0);
                }
                (true, false) => {
                    banded_stage1_row0_only(re, im, base * stride + col, sr, si, d0);
                }
                (false, true) => {
                    banded_stage1_row3_only(
                        inverse,
                        re,
                        im,
                        (base + q3) * stride + col,
                        zero,
                        sr,
                        si,
                        d0,
                    );
                }
                (true, true) => {
                    banded_stage1_row0_and_row3(
                        inverse,
                        re,
                        im,
                        base * stride + col,
                        (base + q3) * stride + col,
                        zero,
                        sr,
                        si,
                        d0,
                    );
                }
            }
        }
    }
}
