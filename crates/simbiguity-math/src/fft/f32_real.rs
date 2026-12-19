//! Real-signal packing (`rfft`, `irfft`, `irfft2d_square_unnormalized`) for
//! [`FftPlanF32`] (`f32`).

use alloc::vec;
use alloc::vec::Vec;
use core::f64::consts::TAU;

#[cfg(target_arch = "wasm32")]
use super::f32_core::Radix4CoreF32;
use super::f32_kernel::scale_f32_simd;
use super::f32_plan::FftPlanF32;
use super::{sin_cos_twiddle, validate_len, validate_min_len, FftError, STACK_SCRATCH_MAX};

/// Precomputes `cos(2π k / len)` and `sin(2π k / len)` for `k = 0..len/4` in `f32`.
pub(super) fn build_real_twiddles_f32(len: usize) -> (Vec<f32>, Vec<f32>) {
    let quarter = len / 4;
    let mut tw_re = vec![0.0_f32; quarter];
    let mut tw_im = vec![0.0_f32; quarter];
    if quarter > 0 {
        let step = TAU / (len as f64);
        for (k, (r, im)) in tw_re.iter_mut().zip(tw_im.iter_mut()).enumerate() {
            let (s, c) = sin_cos_twiddle((k as f64) * step);
            *r = c as f32;
            *im = s as f32;
        }
    }
    (tw_re, tw_im)
}

impl FftPlanF32 {
    /// Forward 1D real-to-complex FFT (`N` real samples -> `N/2 + 1` Hermitian
    /// bins) using real-signal packing over an `N/2`-point complex FFT.
    pub fn rfft(
        &self,
        input: &[f32],
        out_re: &mut [f32],
        out_im: &mut [f32],
    ) -> Result<(), FftError> {
        let n = self.core.len;
        let half_plus = n / 2 + 1;
        validate_len(input.len(), n)?;
        validate_len(out_re.len(), half_plus)?;
        validate_len(out_im.len(), half_plus)?;
        if n == 1 {
            out_re[0] = input[0];
            out_im[0] = 0.0;
            return Ok(());
        }
        let m = n / 2;
        if m <= STACK_SCRATCH_MAX {
            let mut z_re = [0.0_f32; STACK_SCRATCH_MAX];
            let mut z_im = [0.0_f32; STACK_SCRATCH_MAX];
            let mut s_re = [0.0_f32; STACK_SCRATCH_MAX];
            let mut s_im = [0.0_f32; STACK_SCRATCH_MAX];
            self.rfft_inner(
                input,
                out_re,
                out_im,
                &mut z_re[..m],
                &mut z_im[..m],
                &mut s_re[..m],
                &mut s_im[..m],
            );
        } else {
            let mut z_re = vec![0.0_f32; m];
            let mut z_im = vec![0.0_f32; m];
            let mut s_re = vec![0.0_f32; m];
            let mut s_im = vec![0.0_f32; m];
            self.rfft_inner(
                input, out_re, out_im, &mut z_re, &mut z_im, &mut s_re, &mut s_im,
            );
        }
        Ok(())
    }

    /// Inverse 1D complex-to-real FFT (`N/2 + 1` Hermitian bins -> `N` real
    /// samples, divided by `N`) using real-signal packing.
    pub fn irfft(&self, in_re: &[f32], in_im: &[f32], out: &mut [f32]) -> Result<(), FftError> {
        self.irfft_unnormalized(in_re, in_im, out)?;
        let inv_n = 1.0_f32 / (self.core.len as f32);
        scale_f32_simd(out, inv_n);
        Ok(())
    }

    /// Unnormalized inverse 1D complex-to-real FFT (`N/2 + 1` Hermitian bins ->
    /// `N` real samples).
    pub fn irfft_unnormalized(
        &self,
        in_re: &[f32],
        in_im: &[f32],
        out: &mut [f32],
    ) -> Result<(), FftError> {
        let n = self.core.len;
        let half_plus = n / 2 + 1;
        validate_len(in_re.len(), half_plus)?;
        validate_len(in_im.len(), half_plus)?;
        validate_len(out.len(), n)?;
        if n == 1 {
            out[0] = in_re[0];
            return Ok(());
        }
        let m = n / 2;
        if m <= STACK_SCRATCH_MAX {
            let mut z_re = [0.0_f32; STACK_SCRATCH_MAX];
            let mut z_im = [0.0_f32; STACK_SCRATCH_MAX];
            let mut s_re = [0.0_f32; STACK_SCRATCH_MAX];
            let mut s_im = [0.0_f32; STACK_SCRATCH_MAX];
            self.irfft_inner(
                in_re,
                in_im,
                out,
                &mut z_re[..m],
                &mut z_im[..m],
                &mut s_re[..m],
                &mut s_im[..m],
            );
        } else {
            let mut z_re = vec![0.0_f32; m];
            let mut z_im = vec![0.0_f32; m];
            let mut s_re = vec![0.0_f32; m];
            let mut s_im = vec![0.0_f32; m];
            self.irfft_inner(
                in_re, in_im, out, &mut z_re, &mut z_im, &mut s_re, &mut s_im,
            );
        }
        Ok(())
    }

    /// Unnormalized 2D complex-to-real inverse FFT on an `N × (N/2 + 1)`
    /// Hermitian half-spectrum into an `N × N` real grid, halving the work of
    /// a complex 2D inverse FFT.
    pub fn irfft2d_square_unnormalized(
        &self,
        half_re: &mut [f32],
        half_im: &mut [f32],
        out: &mut [f32],
        scratch_re: &mut [f32],
        scratch_im: &mut [f32],
    ) -> Result<(), FftError> {
        let n = self.core.len;
        let cols = n / 2 + 1;
        validate_len(half_re.len(), n * cols)?;
        validate_len(half_im.len(), n * cols)?;
        validate_len(out.len(), n * n)?;
        let need = self.scratch_len_2d();
        validate_min_len(scratch_re.len(), need)?;
        validate_min_len(scratch_im.len(), need)?;
        if n == 1 {
            out[0] = half_re[0];
            return Ok(());
        }

        let mut col = 0usize;
        while col + 8 <= cols {
            self.core
                .column_strip_8(true, half_re, half_im, cols, col, scratch_re, scratch_im);
            col += 8;
        }
        while col < cols {
            self.core
                .column_single(true, half_re, half_im, cols, col, scratch_re, scratch_im);
            col += 1;
        }

        let m = n / 2;
        let (z_re, s_re) = scratch_re[..2 * m].split_at_mut(m);
        let (z_im, s_im) = scratch_im[..2 * m].split_at_mut(m);
        for row in 0..n {
            let in_off = row * cols;
            let out_off = row * n;
            self.irfft_inner(
                &half_re[in_off..in_off + cols],
                &half_im[in_off..in_off + cols],
                &mut out[out_off..out_off + n],
                z_re,
                z_im,
                s_re,
                s_im,
            );
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn rfft_inner(
        &self,
        input: &[f32],
        out_re: &mut [f32],
        out_im: &mut [f32],
        z_re: &mut [f32],
        z_im: &mut [f32],
        s_re: &mut [f32],
        s_im: &mut [f32],
    ) {
        #[cfg(not(target_arch = "wasm32"))]
        let (half_core, real_tw_re, real_tw_im) = {
            let Some(half_core) = self.half_core.as_ref() else {
                return;
            };
            (half_core, &self.real_tw_re[..], &self.real_tw_im[..])
        };
        #[cfg(target_arch = "wasm32")]
        let (owned_half, owned_re, owned_im) = {
            if self.core.len < 2 {
                return;
            }
            let (tw_re, tw_im) = build_real_twiddles_f32(self.core.len);
            (Radix4CoreF32::new(self.core.len / 2), tw_re, tw_im)
        };
        #[cfg(target_arch = "wasm32")]
        let (half_core, real_tw_re, real_tw_im) = (&owned_half, &owned_re[..], &owned_im[..]);
        let m = half_core.len;
        for k in 0..m {
            z_re[k] = input[2 * k];
            z_im[k] = input[2 * k + 1];
        }
        half_core.transform_1d(false, z_re, z_im, s_re, s_im);

        out_re[0] = z_re[0] + z_im[0];
        out_im[0] = 0.0;
        out_re[m] = z_re[0] - z_im[0];
        out_im[m] = 0.0;

        if m >= 2 {
            let mid = m / 2;
            out_re[mid] = z_re[mid];
            out_im[mid] = -z_im[mid];
            for k in 1..mid {
                let mk = m - k;
                let (zar, zai) = (z_re[k], z_im[k]);
                let (zbr, zbi) = (z_re[mk], z_im[mk]);

                let er = 0.5_f32 * (zar + zbr);
                let ei = 0.5_f32 * (zai - zbi);
                let or = 0.5_f32 * (zai + zbi);
                let oi = -0.5_f32 * (zar - zbr);

                let (c, s) = (real_tw_re[k], real_tw_im[k]);
                let tr = c * or + s * oi;
                let ti = c * oi - s * or;

                out_re[k] = er + tr;
                out_im[k] = ei + ti;
                out_re[mk] = er - tr;
                out_im[mk] = ti - ei;
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn irfft_inner(
        &self,
        in_re: &[f32],
        in_im: &[f32],
        out: &mut [f32],
        z_re: &mut [f32],
        z_im: &mut [f32],
        s_re: &mut [f32],
        s_im: &mut [f32],
    ) {
        #[cfg(not(target_arch = "wasm32"))]
        let (half_core, real_tw_re, real_tw_im) = {
            let Some(half_core) = self.half_core.as_ref() else {
                return;
            };
            (half_core, &self.real_tw_re[..], &self.real_tw_im[..])
        };
        #[cfg(target_arch = "wasm32")]
        let (owned_half, owned_re, owned_im) = {
            if self.core.len < 2 {
                return;
            }
            let (tw_re, tw_im) = build_real_twiddles_f32(self.core.len);
            (Radix4CoreF32::new(self.core.len / 2), tw_re, tw_im)
        };
        #[cfg(target_arch = "wasm32")]
        let (half_core, real_tw_re, real_tw_im) = (&owned_half, &owned_re[..], &owned_im[..]);
        let m = half_core.len;
        z_re[0] = in_re[0] + in_re[m];
        z_im[0] = in_re[0] - in_re[m];

        if m >= 2 {
            let mid = m / 2;
            z_re[mid] = 2.0_f32 * in_re[mid];
            z_im[mid] = -2.0_f32 * in_im[mid];
            for k in 1..mid {
                let mk = m - k;
                let (ar, ai) = (in_re[k], in_im[k]);
                let (br, bi) = (in_re[mk], in_im[mk]);

                let er = ar + br;
                let ei = ai - bi;
                let dr = ar - br;
                let di = ai + bi;

                let (c, s) = (real_tw_re[k], real_tw_im[k]);
                let or = c * dr - s * di;
                let oi = c * di + s * dr;

                z_re[k] = er - oi;
                z_im[k] = ei + or;
                z_re[mk] = er + oi;
                z_im[mk] = -ei + or;
            }
        }

        half_core.transform_1d(true, z_re, z_im, s_re, s_im);
        for k in 0..m {
            out[2 * k] = z_re[k];
            out[2 * k + 1] = z_im[k];
        }
    }
}
