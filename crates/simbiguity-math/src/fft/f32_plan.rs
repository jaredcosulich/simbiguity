//! Single-precision (`f32`) structure-of-arrays radix-4 SIMD FFT plan built on
//! [`crate::simd::F32x4`].
//!
//! Used by display-precision ocean cascades where four-wide `f32` SIMD lanes
//! double throughput and halve cache footprint while staying bit-identical
//! between native x86/ARM, SIMD WebAssembly (`simd128`), and scalar
//! WebAssembly builds.

use alloc::vec;
#[cfg(not(target_arch = "wasm32"))]
use alloc::vec::Vec;

use super::f32_core::Radix4CoreF32;
use super::f32_kernel::scale_f32_simd;
#[cfg(not(target_arch = "wasm32"))]
use super::f32_real::build_real_twiddles_f32;
use super::{validate_len, validate_min_len, FftError, STACK_SCRATCH_MAX};

/// Reusable single-precision (`f32`) radix-4 SIMD FFT plan with SoA layout and
/// real-signal packing.
#[derive(Debug, Clone, PartialEq)]
pub struct FftPlanF32 {
    pub(super) core: Radix4CoreF32,
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) half_core: Option<Radix4CoreF32>,
    /// `cos(2π k / N)` for `k = 0..N/4` (real-signal packing twiddles).
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) real_tw_re: Vec<f32>,
    /// `sin(2π k / N)` for `k = 0..N/4` (real-signal packing twiddles).
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) real_tw_im: Vec<f32>,
}

impl FftPlanF32 {
    /// Builds a reusable `f32` radix-4 SIMD plan for power-of-two length `len`.
    pub fn new(len: usize) -> Result<FftPlanF32, FftError> {
        if !len.is_power_of_two() {
            return Err(FftError::NotPowerOfTwo(len));
        }
        let core = Radix4CoreF32::new(len);
        #[cfg(not(target_arch = "wasm32"))]
        let half_core = (len >= 2).then(|| Radix4CoreF32::new(len / 2));
        #[cfg(not(target_arch = "wasm32"))]
        let (real_tw_re, real_tw_im) = build_real_twiddles_f32(len);
        Ok(FftPlanF32 {
            core,
            #[cfg(not(target_arch = "wasm32"))]
            half_core,
            #[cfg(not(target_arch = "wasm32"))]
            real_tw_re,
            #[cfg(not(target_arch = "wasm32"))]
            real_tw_im,
        })
    }

    /// Transform length `N`.
    #[inline]
    pub fn len(&self) -> usize {
        self.core.len
    }

    /// Always `false` because valid FFT lengths are powers of two (`>= 1`).
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.core.len == 0
    }

    /// Minimum length of each scratch slice (`scratch_re`, `scratch_im`) for
    /// 2D SoA and real-packed transforms (`8 * N`).
    #[inline]
    pub fn scratch_len_2d(&self) -> usize {
        self.core.len * 8
    }

    /// Forward 1D SoA FFT in place (`re.len() == im.len() == N`).
    pub fn fft_soa(&self, re: &mut [f32], im: &mut [f32]) -> Result<(), FftError> {
        validate_len(re.len(), self.core.len)?;
        validate_len(im.len(), self.core.len)?;
        self.transform_1d_alloc_free(false, re, im);
        Ok(())
    }

    /// Inverse 1D SoA FFT in place (divides by `N`).
    pub fn ifft_soa(&self, re: &mut [f32], im: &mut [f32]) -> Result<(), FftError> {
        self.ifft_soa_unnormalized(re, im)?;
        let inv_n = 1.0_f32 / (self.core.len as f32);
        scale_f32_simd(re, inv_n);
        scale_f32_simd(im, inv_n);
        Ok(())
    }

    /// Unnormalized inverse 1D SoA FFT in place.
    pub fn ifft_soa_unnormalized(&self, re: &mut [f32], im: &mut [f32]) -> Result<(), FftError> {
        validate_len(re.len(), self.core.len)?;
        validate_len(im.len(), self.core.len)?;
        self.transform_1d_alloc_free(true, re, im);
        Ok(())
    }

    /// Unnormalized 2D SoA inverse FFT on a square `N × N` grid using
    /// caller-provided `scratch_re` and `scratch_im` of length `>= 8 * N`.
    pub fn ifft2d_soa_unnormalized(
        &self,
        re: &mut [f32],
        im: &mut [f32],
        scratch_re: &mut [f32],
        scratch_im: &mut [f32],
    ) -> Result<(), FftError> {
        let n = self.core.len;
        let expected = n * n;
        validate_len(re.len(), expected)?;
        validate_len(im.len(), expected)?;
        let need = self.scratch_len_2d();
        validate_min_len(scratch_re.len(), need)?;
        validate_min_len(scratch_im.len(), need)?;
        if n <= 1 {
            return Ok(());
        }

        for row in 0..n {
            let start = row * n;
            self.core.transform_1d(
                true,
                &mut re[start..start + n],
                &mut im[start..start + n],
                scratch_re,
                scratch_im,
            );
        }

        let mut col = 0usize;
        while col + 8 <= n {
            self.core
                .column_strip_8(true, re, im, n, col, scratch_re, scratch_im);
            col += 8;
        }
        while col < n {
            self.core
                .column_single(true, re, im, n, col, scratch_re, scratch_im);
            col += 1;
        }
        Ok(())
    }

    /// Batched unnormalized 2D SoA inverse FFTs sharing this plan and L1
    /// scratch across multiple `N × N` grids.
    pub fn ifft2d_batch_soa_unnormalized(
        &self,
        grids: &mut [(&mut [f32], &mut [f32])],
        scratch_re: &mut [f32],
        scratch_im: &mut [f32],
    ) -> Result<(), FftError> {
        for (re, im) in grids.iter_mut() {
            self.ifft2d_soa_unnormalized(re, im, scratch_re, scratch_im)?;
        }
        Ok(())
    }

    fn transform_1d_alloc_free(&self, inverse: bool, re: &mut [f32], im: &mut [f32]) {
        let n = self.core.len;
        if n <= STACK_SCRATCH_MAX {
            let mut sr = [0.0_f32; STACK_SCRATCH_MAX];
            let mut si = [0.0_f32; STACK_SCRATCH_MAX];
            self.core
                .transform_1d(inverse, re, im, &mut sr[..n], &mut si[..n]);
        } else {
            let mut sr = vec![0.0_f32; n];
            let mut si = vec![0.0_f32; n];
            self.core.transform_1d(inverse, re, im, &mut sr, &mut si);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fft::FftPlan;
    use crate::float;
    use core::f64::consts::TAU;

    /// Verifies `FftPlanF32` 1D complex SoA forward/inverse transforms, 1D real
    /// packing (`rfft`/`irfft`), and 2D SoA / batched / real-packed inverse FFTs
    /// match the `f64` reference across odd and even power-of-two sizes,
    /// including `N = 1, 2, 4, 8, 16, 32, 64` and heap-scratch `N = 1024`.
    #[test]
    fn fft_f32_matches_f64_reference_across_sizes_and_modes() {
        for n in [1usize, 2, 4, 8, 16, 32, 64] {
            let p32 = FftPlanF32::new(n).expect("valid f32 plan");
            let p64 = FftPlan::new(n).expect("valid f64 plan");
            assert_eq!(p32.len(), n);
            assert!(!p32.is_empty());

            let orig_re: Vec<f32> = (0..n)
                .map(|i| float::sin((i as f64) * 0.37 + 0.1) as f32)
                .collect();
            let orig_im: Vec<f32> = (0..n)
                .map(|i| float::cos((i as f64) * 0.29 - 0.4) as f32)
                .collect();
            let mut re32 = orig_re.clone();
            let mut im32 = orig_im.clone();
            let mut re64: Vec<f64> = orig_re.iter().map(|&v| f64::from(v)).collect();
            let mut im64: Vec<f64> = orig_im.iter().map(|&v| f64::from(v)).collect();

            p32.fft_soa(&mut re32, &mut im32).expect("f32 fft_soa");
            p64.fft_soa(&mut re64, &mut im64).expect("f64 fft_soa");
            for k in 0..n {
                assert!(
                    (f64::from(re32[k]) - re64[k]).abs() <= 1e-4 * (n as f64),
                    "n={n} bin {k} re mismatch"
                );
                assert!(
                    (f64::from(im32[k]) - im64[k]).abs() <= 1e-4 * (n as f64),
                    "n={n} bin {k} im mismatch"
                );
            }

            let mut unnorm_re32 = re32.clone();
            let mut unnorm_im32 = im32.clone();
            p32.ifft_soa_unnormalized(&mut unnorm_re32, &mut unnorm_im32)
                .expect("f32 ifft_soa_unnormalized");
            p32.ifft_soa(&mut re32, &mut im32).expect("f32 ifft_soa");
            for i in 0..n {
                assert!((re32[i] - orig_re[i]).abs() <= 1e-5);
                assert!((im32[i] - orig_im[i]).abs() <= 1e-5);
                assert!((unnorm_re32[i] - orig_re[i] * (n as f32)).abs() <= 1e-4 * (n as f32));
                assert!((unnorm_im32[i] - orig_im[i] * (n as f32)).abs() <= 1e-4 * (n as f32));
            }

            // 1D rfft / irfft / irfft_unnormalized parity with f64.
            let hp = n / 2 + 1;
            let mut hr32 = vec![0.0_f32; hp];
            let mut hi32 = vec![0.0_f32; hp];
            let mut hr64 = vec![0.0_f64; hp];
            let mut hi64 = vec![0.0_f64; hp];
            let real64: Vec<f64> = orig_re.iter().map(|&v| f64::from(v)).collect();
            p32.rfft(&orig_re, &mut hr32, &mut hi32).expect("f32 rfft");
            p64.rfft(&real64, &mut hr64, &mut hi64).expect("f64 rfft");
            for k in 0..hp {
                assert!((f64::from(hr32[k]) - hr64[k]).abs() <= 1e-4 * (n as f64));
                assert!((f64::from(hi32[k]) - hi64[k]).abs() <= 1e-4 * (n as f64));
            }
            let mut back32 = vec![0.0_f32; n];
            p32.irfft(&hr32, &hi32, &mut back32).expect("f32 irfft");
            let mut back32_unnorm = vec![0.0_f32; n];
            p32.irfft_unnormalized(&hr32, &hi32, &mut back32_unnorm)
                .expect("f32 irfft_unnormalized");
            for i in 0..n {
                assert!((back32[i] - orig_re[i]).abs() <= 1e-5);
                assert!((back32_unnorm[i] - orig_re[i] * (n as f32)).abs() <= 1e-4 * (n as f32));
            }
        }

        // 2D batched SoA + irfft2d_square_unnormalized on N = 16 and N = 8.
        for n in [1usize, 2, 4, 8, 16] {
            let p32 = FftPlanF32::new(n).expect("valid f32 plan");
            let p64 = FftPlan::new(n).expect("valid f64 plan");
            let total = n * n;
            let mut r32_a: Vec<f32> = (0..total)
                .map(|i| float::sin((i as f64) * 0.17) as f32)
                .collect();
            let mut i32_a: Vec<f32> = (0..total)
                .map(|i| float::cos((i as f64) * 0.23) as f32)
                .collect();
            let mut r32_b = r32_a.clone();
            let mut i32_b = i32_a.clone();
            let mut r64: Vec<f64> = r32_a.iter().map(|&v| f64::from(v)).collect();
            let mut i64: Vec<f64> = i32_a.iter().map(|&v| f64::from(v)).collect();
            let mut sr32 = vec![0.0_f32; p32.scratch_len_2d()];
            let mut si32 = vec![0.0_f32; p32.scratch_len_2d()];
            let mut sr64 = vec![0.0_f64; p64.scratch_len_2d()];
            let mut si64 = vec![0.0_f64; p64.scratch_len_2d()];
            let mut batch = [
                (r32_a.as_mut_slice(), i32_a.as_mut_slice()),
                (r32_b.as_mut_slice(), i32_b.as_mut_slice()),
            ];
            p32.ifft2d_batch_soa_unnormalized(&mut batch, &mut sr32, &mut si32)
                .expect("f32 batch 2d");
            p64.ifft2d_soa_unnormalized(&mut r64, &mut i64, &mut sr64, &mut si64)
                .expect("f64 2d");
            assert_eq!(r32_a, r32_b);
            assert_eq!(i32_a, i32_b);
            for k in 0..total {
                assert!((f64::from(r32_a[k]) - r64[k]).abs() <= 1e-3 * (total as f64));
                assert!((f64::from(i32_a[k]) - i64[k]).abs() <= 1e-3 * (total as f64));
            }

            // 2D irfft2d_square_unnormalized matches f64 irfft2d_square_unnormalized.
            let cols = n / 2 + 1;
            let mut half_r32 = vec![0.0_f32; n * cols];
            let mut half_i32 = vec![0.0_f32; n * cols];
            let mut half_r64 = vec![0.0_f64; n * cols];
            let mut half_i64 = vec![0.0_f64; n * cols];
            // Build Hermitian-consistent half-spectrum from a real spatial grid.
            let spatial: Vec<f32> = (0..total)
                .map(|i| float::sin(TAU * (i as f64) / (total as f64 + 1.0)) as f32)
                .collect();
            let mut row_re = vec![0.0_f32; cols];
            let mut row_im = vec![0.0_f32; cols];
            for row in 0..n {
                p32.rfft(&spatial[row * n..(row + 1) * n], &mut row_re, &mut row_im)
                    .expect("row rfft");
                for c in 0..cols {
                    half_r32[row * cols + c] = row_re[c];
                    half_i32[row * cols + c] = row_im[c];
                }
            }
            for col in 0..cols {
                let mut cr: Vec<f32> = (0..n).map(|r| half_r32[r * cols + col]).collect();
                let mut ci: Vec<f32> = (0..n).map(|r| half_i32[r * cols + col]).collect();
                p32.fft_soa(&mut cr, &mut ci).expect("col fft");
                for r in 0..n {
                    half_r32[r * cols + col] = cr[r];
                    half_i32[r * cols + col] = ci[r];
                    half_r64[r * cols + col] = f64::from(cr[r]);
                    half_i64[r * cols + col] = f64::from(ci[r]);
                }
            }
            let mut out32 = vec![0.0_f32; total];
            let mut out64 = vec![0.0_f64; total];
            p32.irfft2d_square_unnormalized(
                &mut half_r32,
                &mut half_i32,
                &mut out32,
                &mut sr32,
                &mut si32,
            )
            .expect("f32 irfft2d");
            p64.irfft2d_square_unnormalized(
                &mut half_r64,
                &mut half_i64,
                &mut out64,
                &mut sr64,
                &mut si64,
            )
            .expect("f64 irfft2d");
            let scale = total as f32;
            for k in 0..total {
                assert!((out32[k] / scale - spatial[k]).abs() <= 1e-4);
                assert!((f64::from(out32[k]) - out64[k]).abs() <= 1e-3 * (total as f64));
            }
        }

        // Exercise heap-scratch fallback (`N = 1024 > STACK_SCRATCH_MAX`).
        let big = FftPlanF32::new(1024).expect("1024 plan");
        let input: Vec<f32> = (0..1024)
            .map(|i| float::sin((i as f64) * 0.05) as f32)
            .collect();
        let mut re = input.clone();
        let mut im = vec![0.0_f32; 1024];
        big.fft_soa(&mut re, &mut im).expect("big f32 fft");
        big.ifft_soa(&mut re, &mut im).expect("big f32 ifft");
        for i in 0..1024 {
            assert!((re[i] - input[i]).abs() <= 1e-4);
        }
        let mut hr = vec![0.0_f32; 513];
        let mut hi = vec![0.0_f32; 513];
        let mut out = vec![0.0_f32; 1024];
        let big_real = FftPlanF32::new(2048).expect("2048 plan");
        let input2: Vec<f32> = (0..2048)
            .map(|i| float::cos((i as f64) * 0.03) as f32)
            .collect();
        let mut hr2 = vec![0.0_f32; 1025];
        let mut hi2 = vec![0.0_f32; 1025];
        let mut out2 = vec![0.0_f32; 2048];
        big.rfft(&input, &mut hr, &mut hi).expect("1024 rfft");
        big.irfft(&hr, &hi, &mut out).expect("1024 irfft");
        big_real
            .rfft(&input2, &mut hr2, &mut hi2)
            .expect("2048 heap rfft");
        big_real
            .irfft(&hr2, &hi2, &mut out2)
            .expect("2048 heap irfft");
        for i in 0..2048 {
            assert!((out2[i] - input2[i]).abs() <= 1e-4);
        }
    }

    /// Verifies `FftPlanF32` rejects non-power-of-two lengths and mismatched
    /// input/output/scratch slice lengths with typed `FftError` values.
    #[test]
    fn fft_f32_rejects_invalid_dimensions() {
        assert_eq!(FftPlanF32::new(0), Err(FftError::NotPowerOfTwo(0)));
        assert_eq!(FftPlanF32::new(10), Err(FftError::NotPowerOfTwo(10)));
        let p = FftPlanF32::new(8).expect("valid 8");
        let mut short = vec![0.0_f32; 4];
        let mut ok = vec![0.0_f32; 8];
        assert_eq!(
            p.fft_soa(&mut short, &mut ok),
            Err(FftError::DimensionMismatch {
                expected: 8,
                got: 4
            })
        );
        assert_eq!(
            p.ifft_soa(&mut ok, &mut short),
            Err(FftError::DimensionMismatch {
                expected: 8,
                got: 4
            })
        );
        let mut sq = vec![0.0_f32; 64];
        let mut sq2 = vec![0.0_f32; 64];
        let mut tiny = vec![0.0_f32; 8];
        let mut sc2 = vec![0.0_f32; 64];
        assert_eq!(
            p.ifft2d_soa_unnormalized(&mut sq, &mut sq2, &mut tiny, &mut sc2),
            Err(FftError::DimensionMismatch {
                expected: 64,
                got: 8
            })
        );
        let mut hr = vec![0.0_f32; 5];
        let mut hi = vec![0.0_f32; 4];
        assert_eq!(
            p.rfft(&ok, &mut hr, &mut hi),
            Err(FftError::DimensionMismatch {
                expected: 5,
                got: 4
            })
        );
        assert_eq!(
            p.irfft(&hr, &hi, &mut ok),
            Err(FftError::DimensionMismatch {
                expected: 5,
                got: 4
            })
        );
    }
}
