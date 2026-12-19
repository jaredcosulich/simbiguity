//! Deterministic structure-of-arrays (SoA) radix-4 SIMD Fast Fourier Transform.
//!
//! Every twiddle factor comes from [`crate::float::sin_cos`] and every
//! butterfly uses plain IEEE-754 `+`, `−` and `*` (no fused multiply–add)
//! through [`crate::simd::F64x2`] and [`crate::simd::F32x4`] in a fixed index
//! order, so 1D, 2D, and real-packed transforms are bit-identical across
//! native x86/ARM, SIMD WebAssembly (`simd128`), and scalar WebAssembly.
//!
//! ## Conventions
//!
//! - Forward transform ([`fft_in_place`], [`FftPlan::fft_soa`]):
//!   `X[k] = Σ_{n=0}^{N-1} x[n] · e^{-i 2π k n / N}`.
//! - Inverse transform ([`ifft_in_place`], [`FftPlan::ifft_soa`]):
//!   `x[n] = (1/N) Σ_{k=0}^{N-1} X[k] · e^{+i 2π k n / N}`.
//! - Real-signal packing ([`FftPlan::rfft`], [`FftPlan::irfft`],
//!   [`FftPlan::irfft2d_square_unnormalized`]): evaluates an `N`-point real
//!   transform via an `N/2`-point complex transform over `N/2 + 1` Hermitian
//!   bins.
//! - 2D transforms ([`fft2d`], [`ifft2d`], [`FftPlan::ifft2d_soa_unnormalized`])
//!   store rows contiguously (`row * width + col`) and run row transforms
//!   followed by SIMD column-strip transforms with no full-grid transpose.
//!
//! For repeated transforms of the same size (such as a spectral ocean stepped
//! every frame), build an [`FftPlan`] (`f64`) or [`FftPlanF32`] (`f32`) once
//! to reuse digit-reversal indices and stage twiddle tables.

mod complex;
mod f32_core;
mod f32_kernel;
mod f32_plan;
mod f32_real;
#[cfg(not(target_arch = "wasm32"))]
mod f64_core;
#[cfg(target_arch = "wasm32")]
#[path = "fft/f64_core_wasm.rs"]
mod f64_core;
mod f64_kernel;
mod f64_real;

pub use complex::{Complex, FftError};
pub use f32_plan::FftPlanF32;

use alloc::vec;
use alloc::vec::Vec;

use f64_core::Radix4Core;
use f64_kernel::scale_f64_simd;
#[cfg(not(target_arch = "wasm32"))]
use f64_real::build_real_twiddles_f64;

/// Maximum 1D transform length handled with stack-allocated scratch buffers.
pub(super) const STACK_SCRATCH_MAX: usize = 512;

/// Non-inlined `wasm32` wrapper around [`crate::float::sin_cos`] so `opt-level = 3`
/// does not duplicate trig polynomials across FFT twiddle-table constructors.
#[cfg_attr(target_arch = "wasm32", inline(never))]
#[cfg_attr(not(target_arch = "wasm32"), inline)]
pub(super) fn sin_cos_twiddle(angle: f64) -> (f64, f64) {
    crate::float::sin_cos(angle)
}

/// Computes the source index gathered into slot `idx` before mixed radix-2/4
/// decimation-in-time butterflies for a `2^bits` transform.
#[inline]
pub(super) fn gather_index(mut idx: usize, mut bits: u32) -> usize {
    let mut src = 0usize;
    if (bits & 1) == 1 {
        src = idx & 1;
        idx >>= 1;
        bits -= 1;
    }
    while bits >= 2 {
        src = (src << 2) | (idx & 3);
        idx >>= 2;
        bits -= 2;
    }
    src
}

/// Builds `(odd_radix2, gather_base)` for a power-of-two length `len`.
pub(super) fn build_gather_base(len: usize) -> (bool, Vec<usize>) {
    let bits = len.trailing_zeros();
    let odd_radix2 = (bits & 1) == 1;
    if len <= 1 {
        return (odd_radix2, Vec::new());
    }
    let step = if odd_radix2 { 2usize } else { 4usize };
    let count = len / step;
    let mut gather_base = vec![0usize; count];
    for (g, slot) in gather_base.iter_mut().enumerate() {
        *slot = gather_index(step * g, bits);
    }
    (odd_radix2, gather_base)
}

/// Verifies `got == expected` or returns [`FftError::DimensionMismatch`].
#[inline]
pub(super) fn validate_len(got: usize, expected: usize) -> Result<(), FftError> {
    if got != expected {
        return Err(FftError::DimensionMismatch { expected, got });
    }
    Ok(())
}

/// Verifies `got >= min_expected` or returns [`FftError::DimensionMismatch`].
#[inline]
pub(super) fn validate_min_len(got: usize, min_expected: usize) -> Result<(), FftError> {
    if got < min_expected {
        return Err(FftError::DimensionMismatch {
            expected: min_expected,
            got,
        });
    }
    Ok(())
}

/// Precomputed radix-4 digit-reversal indices, SoA SIMD twiddle tables, and
/// real-signal packing tables for a fixed power-of-two transform length `N`.
#[derive(Debug, Clone, PartialEq)]
pub struct FftPlan {
    core: Radix4Core,
    #[cfg(not(target_arch = "wasm32"))]
    half_core: Option<Radix4Core>,
    /// `cos(2π k / N)` for `k = 0..N/4` (real-signal packing twiddles).
    #[cfg(not(target_arch = "wasm32"))]
    real_tw_re: Vec<f64>,
    /// `sin(2π k / N)` for `k = 0..N/4` (real-signal packing twiddles).
    #[cfg(not(target_arch = "wasm32"))]
    real_tw_im: Vec<f64>,
}

impl FftPlan {
    /// Builds a reusable radix-4 SIMD plan for length `len` (must be a power of two).
    pub fn new(len: usize) -> Result<FftPlan, FftError> {
        if !len.is_power_of_two() {
            return Err(FftError::NotPowerOfTwo(len));
        }
        let core = Radix4Core::new(len);
        #[cfg(not(target_arch = "wasm32"))]
        {
            let half_core = (len >= 2).then(|| Radix4Core::new(len / 2));
            let (real_tw_re, real_tw_im) = build_real_twiddles_f64(len);
            Ok(FftPlan {
                core,
                half_core,
                real_tw_re,
                real_tw_im,
            })
        }
        #[cfg(target_arch = "wasm32")]
        Ok(FftPlan { core })
    }

    /// The transform length `N` this plan was built for.
    #[inline]
    pub fn len(&self) -> usize {
        self.core.len
    }

    /// Always `false` because valid FFT lengths are powers of two (`≥ 1`).
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.core.len == 0
    }

    /// Minimum length required for each scratch slice (`scratch_re`, `scratch_im`)
    /// passed to [`Self::ifft2d_soa_unnormalized`] or
    /// [`Self::irfft2d_square_unnormalized`] (`8 * N`).
    #[inline]
    pub fn scratch_len_2d(&self) -> usize {
        self.core.len * 8
    }

    /// Forward 1D FFT in place over AoS [`Complex`] samples using this plan.
    pub fn fft(&self, data: &mut [Complex]) -> Result<(), FftError> {
        validate_len(data.len(), self.core.len)?;
        self.transform_aos(false, data);
        Ok(())
    }

    /// Inverse 1D FFT in place over AoS [`Complex`] samples (divides by `N`).
    pub fn ifft(&self, data: &mut [Complex]) -> Result<(), FftError> {
        self.ifft_unnormalized(data)?;
        let inv_n = 1.0 / (self.core.len as f64);
        for c in data.iter_mut() {
            c.re *= inv_n;
            c.im *= inv_n;
        }
        Ok(())
    }

    /// Unnormalized inverse 1D sum `Σ_k X[k] · e^{+i 2π k n / N}` in place.
    pub fn ifft_unnormalized(&self, data: &mut [Complex]) -> Result<(), FftError> {
        validate_len(data.len(), self.core.len)?;
        self.transform_aos(true, data);
        Ok(())
    }

    /// Forward 1D SoA FFT in place (`re.len() == im.len() == N`).
    pub fn fft_soa(&self, re: &mut [f64], im: &mut [f64]) -> Result<(), FftError> {
        validate_len(re.len(), self.core.len)?;
        validate_len(im.len(), self.core.len)?;
        self.transform_soa_alloc_free(false, re, im);
        Ok(())
    }

    /// Inverse 1D SoA FFT in place (divides by `N`).
    pub fn ifft_soa(&self, re: &mut [f64], im: &mut [f64]) -> Result<(), FftError> {
        self.ifft_soa_unnormalized(re, im)?;
        let inv_n = 1.0 / (self.core.len as f64);
        scale_f64_simd(re, inv_n);
        scale_f64_simd(im, inv_n);
        Ok(())
    }

    /// Unnormalized inverse 1D SoA FFT in place.
    pub fn ifft_soa_unnormalized(&self, re: &mut [f64], im: &mut [f64]) -> Result<(), FftError> {
        validate_len(re.len(), self.core.len)?;
        validate_len(im.len(), self.core.len)?;
        self.transform_soa_alloc_free(true, re, im);
        Ok(())
    }

    /// Unnormalized 2D inverse FFT on a square `N × N` AoS grid (`data.len() == N*N`)
    /// using caller-provided `scratch` of length `≥ N*N` to avoid allocations.
    pub fn ifft2d_square_unnormalized(
        &self,
        data: &mut [Complex],
        scratch: &mut [Complex],
    ) -> Result<(), FftError> {
        let n = self.core.len;
        let expected = n * n;
        validate_len(data.len(), expected)?;
        validate_min_len(scratch.len(), expected)?;
        for row in 0..n {
            let start = row * n;
            self.transform_aos(true, &mut data[start..start + n]);
        }
        transpose_square(data, &mut scratch[..expected], n);
        for col in 0..n {
            let start = col * n;
            self.transform_aos(true, &mut scratch[start..start + n]);
        }
        transpose_square(&scratch[..expected], data, n);
        Ok(())
    }

    /// Unnormalized 2D SoA inverse FFT on a square `N × N` grid using
    /// caller-provided `scratch_re` and `scratch_im` of length `>= 8 * N`
    /// ([`Self::scratch_len_2d`]) with zero per-call heap allocations and no
    /// full-grid transpose.
    pub fn ifft2d_soa_unnormalized(
        &self,
        re: &mut [f64],
        im: &mut [f64],
        scratch_re: &mut [f64],
        scratch_im: &mut [f64],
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
        grids: &mut [(&mut [f64], &mut [f64])],
        scratch_re: &mut [f64],
        scratch_im: &mut [f64],
    ) -> Result<(), FftError> {
        for (re, im) in grids.iter_mut() {
            self.ifft2d_soa_unnormalized(re, im, scratch_re, scratch_im)?;
        }
        Ok(())
    }

    fn transform_soa_alloc_free(&self, inverse: bool, re: &mut [f64], im: &mut [f64]) {
        let n = self.core.len;
        if n <= STACK_SCRATCH_MAX {
            let mut sr = [0.0_f64; STACK_SCRATCH_MAX];
            let mut si = [0.0_f64; STACK_SCRATCH_MAX];
            self.core
                .transform_1d(inverse, re, im, &mut sr[..n], &mut si[..n]);
        } else {
            let mut sr = vec![0.0_f64; n];
            let mut si = vec![0.0_f64; n];
            self.core.transform_1d(inverse, re, im, &mut sr, &mut si);
        }
    }

    fn transform_aos(&self, inverse: bool, data: &mut [Complex]) {
        let n = self.core.len;
        if n <= 1 {
            return;
        }
        let mut buf = vec![0.0_f64; 4 * n];
        let mut chunks = buf.chunks_exact_mut(n);
        let (Some(re), Some(im), Some(sr), Some(si)) =
            (chunks.next(), chunks.next(), chunks.next(), chunks.next())
        else {
            return;
        };
        for ((c, r), i) in data.iter().zip(re.iter_mut()).zip(im.iter_mut()) {
            *r = c.re;
            *i = c.im;
        }
        self.core.transform_1d(inverse, re, im, sr, si);
        for ((c, &r), &i) in data.iter_mut().zip(re.iter()).zip(im.iter()) {
            *c = Complex { re: r, im: i };
        }
    }
}

/// Cache-blocked square transpose (`dst[c * n + r] = src[r * n + c]`).
fn transpose_square(src: &[Complex], dst: &mut [Complex], n: usize) {
    const BLOCK: usize = 16;
    let mut r0 = 0usize;
    while r0 < n {
        let r_end = (r0 + BLOCK).min(n);
        let mut c0 = 0usize;
        while c0 < n {
            let c_end = (c0 + BLOCK).min(n);
            for r in r0..r_end {
                let src_row = r * n;
                for c in c0..c_end {
                    dst[c * n + r] = src[src_row + c];
                }
            }
            c0 += BLOCK;
        }
        r0 += BLOCK;
    }
}

/// Forward 1D radix-4 SIMD FFT in place.
///
/// `data.len()` must be a power of two.
pub fn fft_in_place(data: &mut [Complex]) -> Result<(), FftError> {
    transform_1d_aos_one_shot(false, data)
}

/// Inverse 1D radix-4 SIMD FFT in place (divides by `data.len()`).
///
/// `data.len()` must be a power of two.
pub fn ifft_in_place(data: &mut [Complex]) -> Result<(), FftError> {
    transform_1d_aos_one_shot(true, data)
}

fn transform_1d_aos_one_shot(inverse: bool, data: &mut [Complex]) -> Result<(), FftError> {
    let n = data.len();
    if !n.is_power_of_two() {
        return Err(FftError::NotPowerOfTwo(n));
    }
    if n <= 1 {
        return Ok(());
    }
    let core = Radix4Core::new(n);
    let mut re = vec![0.0_f64; n];
    let mut im = vec![0.0_f64; n];
    let mut sr = vec![0.0_f64; n];
    let mut si = vec![0.0_f64; n];
    for (i, c) in data.iter().enumerate() {
        re[i] = c.re;
        im[i] = c.im;
    }
    core.transform_1d(inverse, &mut re, &mut im, &mut sr, &mut si);
    if inverse {
        let inv_n = 1.0 / (n as f64);
        scale_f64_simd(&mut re, inv_n);
        scale_f64_simd(&mut im, inv_n);
    }
    for (i, c) in data.iter_mut().enumerate() {
        *c = Complex {
            re: re[i],
            im: im[i],
        };
    }
    Ok(())
}

/// Forward 2D radix-4 SIMD FFT in place over a row-major `width × height` buffer.
///
/// Both `width` and `height` must be powers of two, and `data.len()` must
/// equal `width * height`.
pub fn fft2d(data: &mut [Complex], width: usize, height: usize) -> Result<(), FftError> {
    transform_2d(false, data, width, height)
}

/// Inverse 2D radix-4 SIMD FFT in place over a row-major `width × height` buffer
/// (divides by `width * height`).
///
/// Both `width` and `height` must be powers of two, and `data.len()` must
/// equal `width * height`.
pub fn ifft2d(data: &mut [Complex], width: usize, height: usize) -> Result<(), FftError> {
    transform_2d(true, data, width, height)
}

fn transform_2d(
    inverse: bool,
    data: &mut [Complex],
    width: usize,
    height: usize,
) -> Result<(), FftError> {
    if !width.is_power_of_two() {
        return Err(FftError::NotPowerOfTwo(width));
    }
    if !height.is_power_of_two() {
        return Err(FftError::NotPowerOfTwo(height));
    }
    let expected = width.saturating_mul(height);
    if data.len() != expected {
        return Err(FftError::DimensionMismatch {
            expected,
            got: data.len(),
        });
    }
    let row_core = Radix4Core::new(width);
    let col_core = Radix4Core::new(height);
    let mut re = vec![0.0_f64; expected];
    let mut im = vec![0.0_f64; expected];
    for (i, c) in data.iter().enumerate() {
        re[i] = c.re;
        im[i] = c.im;
    }

    let scratch_len = width.max(height * 2);
    let mut scratch_re = vec![0.0_f64; scratch_len];
    let mut scratch_im = vec![0.0_f64; scratch_len];

    for r in 0..height {
        let start = r * width;
        row_core.transform_1d(
            inverse,
            &mut re[start..start + width],
            &mut im[start..start + width],
            &mut scratch_re,
            &mut scratch_im,
        );
    }

    for col in 0..width {
        col_core.column_single(
            inverse,
            &mut re,
            &mut im,
            width,
            col,
            &mut scratch_re,
            &mut scratch_im,
        );
    }

    if inverse {
        let inv = 1.0 / (expected as f64);
        scale_f64_simd(&mut re, inv);
        scale_f64_simd(&mut im, inv);
    }
    for i in 0..expected {
        data[i] = Complex {
            re: re[i],
            im: im[i],
        };
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use core::f64::consts::TAU;

    use crate::float;

    use super::*;

    /// Plan acceptance test: `ifft(fft(x)) - x` has max error `<= 1e-12` at `N = 256`.
    #[test]
    fn fft_roundtrip_identity() {
        let n = 256usize;
        let orig: Vec<Complex> = (0..n)
            .map(|i| {
                let t = (i as f64) * 0.137;
                let (s, c) = float::sin_cos(t);
                Complex::new(c + 0.35 * (i as f64) / (n as f64), s - 0.5)
            })
            .collect();
        let mut buf = orig.clone();
        fft_in_place(&mut buf).expect("256 is power of two");
        ifft_in_place(&mut buf).expect("256 is power of two");
        let max_err = buf
            .iter()
            .zip(orig.iter())
            .map(|(a, b)| (*a - *b).norm())
            .fold(0.0_f64, f64::max);
        assert!(
            max_err <= 1e-12,
            "expected roundtrip error <= 1e-12, got {max_err:e}"
        );
    }

    /// Plan acceptance test: a single pure complex exponential puts all energy
    /// in one bin, with out-of-bin energy `<= 1e-12`.
    #[test]
    fn fft_of_single_sine_is_one_bin() {
        let n = 256usize;
        let bin = 17usize;
        let mut buf: Vec<Complex> = (0..n)
            .map(|i| Complex::from_polar(1.0, TAU * (bin as f64) * (i as f64) / (n as f64)))
            .collect();
        fft_in_place(&mut buf).expect("256 is power of two");
        let peak_err = (buf[bin] - Complex::new(n as f64, 0.0)).norm();
        assert!(peak_err <= 1e-12, "peak bin error {peak_err:e}");
        let outside_energy: f64 = buf
            .iter()
            .enumerate()
            .filter(|&(k, _)| k != bin)
            .map(|(_, c)| c.norm_sq())
            .sum();
        assert!(
            outside_energy <= 1e-12,
            "expected energy outside bin {bin} <= 1e-12, got {outside_energy:e}"
        );

        // Also verify real sine wave puts energy strictly in bins `bin` and `N - bin`.
        let mut real_sine: Vec<Complex> = (0..n)
            .map(|i| {
                let (s, _) = float::sin_cos(TAU * (bin as f64) * (i as f64) / (n as f64));
                Complex::new(s, 0.0)
            })
            .collect();
        fft_in_place(&mut real_sine).expect("256 is power of two");
        let sine_outside: f64 = real_sine
            .iter()
            .enumerate()
            .filter(|&(k, _)| k != bin && k != n - bin)
            .map(|(_, c)| c.norm_sq())
            .sum();
        assert!(
            sine_outside <= 1e-12,
            "real sine energy outside ±{bin} was {sine_outside:e}"
        );
    }

    /// 2D forward and inverse transforms invert each other to `<= 1e-12` on
    /// rectangular and square grids, and `ifft2d_square_unnormalized` matches `N²·ifft2d`.
    #[test]
    fn fft2d_and_plan_unnormalized_roundtrip() {
        let (w, h) = (32usize, 16usize);
        let orig: Vec<Complex> = (0..w * h)
            .map(|i| Complex::new(((i * 7) % 19) as f64 * 0.1, ((i * 11) % 13) as f64 * -0.07))
            .collect();
        let mut buf = orig.clone();
        fft2d(&mut buf, w, h).expect("32x16 valid");
        ifft2d(&mut buf, w, h).expect("32x16 valid");
        let max_err = buf
            .iter()
            .zip(orig.iter())
            .map(|(a, b)| (*a - *b).norm())
            .fold(0.0_f64, f64::max);
        assert!(max_err <= 1e-12, "2D roundtrip error {max_err:e}");

        // Compare FftPlan::ifft2d_square_unnormalized with ifft2d * N^2.
        let n = 16usize;
        let sq: Vec<Complex> = (0..n * n)
            .map(|i| Complex::new((i as f64) * 0.03, -(i as f64) * 0.02))
            .collect();
        let mut a = sq.clone();
        let mut b = sq;
        let mut scratch = vec![Complex::ZERO; n * n];
        let plan = FftPlan::new(n).expect("16 valid");
        plan.ifft2d_square_unnormalized(&mut a, &mut scratch)
            .expect("unnormalized ok");
        ifft2d(&mut b, n, n).expect("ifft2d ok");
        let scale = (n * n) as f64;
        let diff = a
            .iter()
            .zip(b.iter())
            .map(|(x, y)| (*x - y.scale(scale)).norm())
            .fold(0.0_f64, f64::max);
        assert!(diff <= 1e-11, "unnormalized 2D diff {diff:e}");

        let mut row = vec![Complex::ONE, Complex::I, Complex::ZERO, -Complex::ONE];
        let mut row_scaled = row.clone();
        let row_plan = FftPlan::new(4).expect("4 valid");
        row_plan
            .ifft_unnormalized(&mut row)
            .expect("1D unnormalized ok");
        row_plan.ifft(&mut row_scaled).expect("1D ifft ok");
        for (u, s) in row.iter().zip(row_scaled.iter()) {
            assert!((*u - s.scale(4.0)).norm() <= 1e-12);
        }
    }

    /// Invalid sizes (0, non-power-of-two, mismatched slice/scratch) return typed errors.
    #[test]
    fn fft_rejects_invalid_dimensions() {
        assert_eq!(FftPlan::new(0), Err(FftError::NotPowerOfTwo(0)));
        assert_eq!(FftPlan::new(12), Err(FftError::NotPowerOfTwo(12)));
        let plan = FftPlan::new(8).expect("8 is valid");
        assert_eq!(plan.len(), 8);
        assert!(!plan.is_empty());
        let mut short = vec![Complex::ZERO; 6];
        assert_eq!(
            plan.fft(&mut short),
            Err(FftError::DimensionMismatch {
                expected: 8,
                got: 6
            })
        );
        assert_eq!(
            fft2d(&mut short, 4, 4),
            Err(FftError::DimensionMismatch {
                expected: 16,
                got: 6
            })
        );
        let mut sq = vec![Complex::ZERO; 64];
        let mut tiny_scratch = vec![Complex::ZERO; 10];
        assert_eq!(
            plan.ifft2d_square_unnormalized(&mut sq, &mut tiny_scratch),
            Err(FftError::DimensionMismatch {
                expected: 64,
                got: 10
            })
        );
    }

    /// Complex arithmetic helpers satisfy algebraic identities.
    #[test]
    fn complex_arithmetic_identities() {
        let a = Complex::new(3.0, 4.0);
        let b = Complex::new(1.0, -2.0);
        assert!((a.norm() - 5.0).abs() <= 1e-15);
        assert_eq!(a * a.conj(), Complex::new(25.0, 0.0));
        assert_eq!(a + b, Complex::new(4.0, 2.0));
        assert_eq!(a - b, Complex::new(2.0, 6.0));
        assert_eq!(-b, Complex::new(-1.0, 2.0));
        let mut c = a;
        c += b;
        c -= b;
        c *= Complex::ONE;
        assert_eq!(c, a);
    }

    fn direct_dft_1d(input: &[Complex], inverse: bool) -> Vec<Complex> {
        let n = input.len();
        let sign = if inverse { 1.0 } else { -1.0 };
        let scale = if inverse { 1.0 / (n as f64) } else { 1.0 };
        let mut out = vec![Complex::ZERO; n];
        for (k, slot) in out.iter_mut().enumerate() {
            let mut sum = Complex::ZERO;
            for (j, &x) in input.iter().enumerate() {
                let angle = sign * TAU * (k as f64) * (j as f64) / (n as f64);
                sum += x * Complex::from_polar(1.0, angle);
            }
            *slot = sum.scale(scale);
        }
        out
    }

    /// Required plan acceptance test: radix-4 SIMD SoA/AoS 1D, real-packed 1D,
    /// 2D complex SoA, and 2D real-packed `f64` transforms match the direct
    /// textbook DFT within `<= 1e-12` across odd and even power-of-two sizes.
    #[test]
    fn fft_matches_reference_dft() {
        let mut worst_err = 0.0_f64;

        for n in [1usize, 2, 4, 8, 16, 32, 64] {
            let plan = FftPlan::new(n).expect("valid power-of-two plan");
            let input: Vec<Complex> = (0..n)
                .map(|i| {
                    let t = (i as f64) * 0.213 + 0.17;
                    let (s, c) = float::sin_cos(t);
                    Complex::new(c + 0.15 * s, 0.7 * s - 0.3 * c)
                })
                .collect();

            // 1D forward AoS and SoA vs direct DFT.
            let ref_fwd = direct_dft_1d(&input, false);
            let mut aos_fwd = input.clone();
            plan.fft(&mut aos_fwd).expect("fft aos");
            let mut soa_re: Vec<f64> = input.iter().map(|c| c.re).collect();
            let mut soa_im: Vec<f64> = input.iter().map(|c| c.im).collect();
            plan.fft_soa(&mut soa_re, &mut soa_im).expect("fft soa");
            for k in 0..n {
                worst_err = worst_err.max((aos_fwd[k] - ref_fwd[k]).norm());
                worst_err = worst_err.max((Complex::new(soa_re[k], soa_im[k]) - ref_fwd[k]).norm());
            }

            // 1D inverse AoS and SoA (normalized + unnormalized) vs direct IDFT.
            let ref_inv = direct_dft_1d(&ref_fwd, true);
            let mut soa_unnorm_re = soa_re.clone();
            let mut soa_unnorm_im = soa_im.clone();
            plan.ifft_soa_unnormalized(&mut soa_unnorm_re, &mut soa_unnorm_im)
                .expect("ifft soa unnormalized");
            plan.ifft(&mut aos_fwd).expect("ifft aos");
            plan.ifft_soa(&mut soa_re, &mut soa_im).expect("ifft soa");
            let inv_n = 1.0 / (n as f64);
            for k in 0..n {
                worst_err = worst_err.max((aos_fwd[k] - ref_inv[k]).norm());
                worst_err = worst_err.max((Complex::new(soa_re[k], soa_im[k]) - ref_inv[k]).norm());
                let scaled = Complex::new(soa_unnorm_re[k] * inv_n, soa_unnorm_im[k] * inv_n);
                worst_err = worst_err.max((scaled - ref_inv[k]).norm());
            }

            // 1D real-signal packing (`rfft` / `irfft` / `irfft_unnormalized`) vs direct DFT.
            let real_in: Vec<f64> = input.iter().map(|c| c.re).collect();
            let real_as_c: Vec<Complex> = real_in.iter().map(|&r| Complex::new(r, 0.0)).collect();
            let ref_real = direct_dft_1d(&real_as_c, false);
            let hp = n / 2 + 1;
            let mut out_re = vec![0.0_f64; hp];
            let mut out_im = vec![0.0_f64; hp];
            plan.rfft(&real_in, &mut out_re, &mut out_im).expect("rfft");
            for k in 0..hp {
                worst_err =
                    worst_err.max((Complex::new(out_re[k], out_im[k]) - ref_real[k]).norm());
            }
            let mut back = vec![0.0_f64; n];
            plan.irfft(&out_re, &out_im, &mut back).expect("irfft");
            let mut back_unnorm = vec![0.0_f64; n];
            plan.irfft_unnormalized(&out_re, &out_im, &mut back_unnorm)
                .expect("irfft unnormalized");
            for i in 0..n {
                worst_err = worst_err.max((back[i] - real_in[i]).abs());
                worst_err = worst_err.max((back_unnorm[i] * inv_n - real_in[i]).abs());
            }
        }

        // 2D batched SoA + 2D real-packed `irfft2d_square_unnormalized` vs direct 2D IDFT.
        for n in [1usize, 2, 4, 8, 16] {
            let plan = FftPlan::new(n).expect("valid 2D plan");
            let total = n * n;
            let mut re_a: Vec<f64> = (0..total).map(|i| float::sin((i as f64) * 0.19)).collect();
            let mut im_a: Vec<f64> = (0..total).map(|i| float::cos((i as f64) * 0.13)).collect();
            let mut re_b = re_a.clone();
            let mut im_b = im_a.clone();

            // Reference 2D unnormalized IDFT via separable direct 1D IDFTs.
            let mut ref_grid: Vec<Complex> =
                (0..total).map(|i| Complex::new(re_a[i], im_a[i])).collect();
            for r in 0..n {
                let row = direct_dft_1d(&ref_grid[r * n..(r + 1) * n], true);
                for c in 0..n {
                    ref_grid[r * n + c] = row[c].scale(n as f64);
                }
            }
            for c in 0..n {
                let col_in: Vec<Complex> = (0..n).map(|r| ref_grid[r * n + c]).collect();
                let col_out = direct_dft_1d(&col_in, true);
                for r in 0..n {
                    ref_grid[r * n + c] = col_out[r].scale(n as f64);
                }
            }

            let mut sr = vec![0.0_f64; plan.scratch_len_2d()];
            let mut si = vec![0.0_f64; plan.scratch_len_2d()];
            let mut batch = [
                (re_a.as_mut_slice(), im_a.as_mut_slice()),
                (re_b.as_mut_slice(), im_b.as_mut_slice()),
            ];
            plan.ifft2d_batch_soa_unnormalized(&mut batch, &mut sr, &mut si)
                .expect("2d batch soa");
            assert_eq!(re_a, re_b);
            assert_eq!(im_a, im_b);
            for i in 0..total {
                worst_err = worst_err.max((Complex::new(re_a[i], im_a[i]) - ref_grid[i]).norm());
            }

            // 2D complex-to-real `irfft2d_square_unnormalized` recovers real spatial grid * N^2.
            let cols = n / 2 + 1;
            let spatial: Vec<f64> = (0..total)
                .map(|i| float::sin((i as f64) * 0.31) + 0.4 * float::cos((i as f64) * 0.17))
                .collect();
            let mut half_re = vec![0.0_f64; n * cols];
            let mut half_im = vec![0.0_f64; n * cols];
            let mut row_re = vec![0.0_f64; cols];
            let mut row_im = vec![0.0_f64; cols];
            for r in 0..n {
                plan.rfft(&spatial[r * n..(r + 1) * n], &mut row_re, &mut row_im)
                    .expect("row rfft");
                for c in 0..cols {
                    half_re[r * cols + c] = row_re[c];
                    half_im[r * cols + c] = row_im[c];
                }
            }
            for c in 0..cols {
                let mut col_re: Vec<f64> = (0..n).map(|r| half_re[r * cols + c]).collect();
                let mut col_im: Vec<f64> = (0..n).map(|r| half_im[r * cols + c]).collect();
                plan.fft_soa(&mut col_re, &mut col_im).expect("col fft");
                for r in 0..n {
                    half_re[r * cols + c] = col_re[r];
                    half_im[r * cols + c] = col_im[r];
                }
            }
            let mut out = vec![0.0_f64; total];
            plan.irfft2d_square_unnormalized(
                &mut half_re,
                &mut half_im,
                &mut out,
                &mut sr,
                &mut si,
            )
            .expect("irfft2d");
            let scale = total as f64;
            for i in 0..total {
                worst_err = worst_err.max((out[i] / scale - spatial[i]).abs());
            }
        }

        assert!(
            worst_err <= 1e-12,
            "expected max error vs direct DFT <= 1e-12, got {worst_err:e}"
        );
    }

    /// Exercises heap-scratch fallback paths (`N > STACK_SCRATCH_MAX`) for AoS,
    /// SoA, and real-packed `f64` transforms plus dimension error checks.
    #[test]
    fn fft_f64_handles_heap_scratch_and_soa_dimension_errors() {
        let big = FftPlan::new(1024).expect("1024 plan");
        let orig: Vec<Complex> = (0..1024)
            .map(|i| Complex::new(float::sin((i as f64) * 0.04), float::cos((i as f64) * 0.07)))
            .collect();
        let mut aos = orig.clone();
        big.fft(&mut aos).expect("1024 aos fft");
        big.ifft(&mut aos).expect("1024 aos ifft");
        let mut re: Vec<f64> = orig.iter().map(|c| c.re).collect();
        let mut im: Vec<f64> = orig.iter().map(|c| c.im).collect();
        big.fft_soa(&mut re, &mut im).expect("1024 soa fft");
        big.ifft_soa(&mut re, &mut im).expect("1024 soa ifft");
        for i in 0..1024 {
            assert!((aos[i] - orig[i]).norm() <= 1e-11);
            assert!((Complex::new(re[i], im[i]) - orig[i]).norm() <= 1e-11);
        }

        let big_real = FftPlan::new(2048).expect("2048 plan");
        let r_in: Vec<f64> = (0..2048).map(|i| float::sin((i as f64) * 0.03)).collect();
        let mut hr = vec![0.0_f64; 1025];
        let mut hi = vec![0.0_f64; 1025];
        let mut r_out = vec![0.0_f64; 2048];
        big_real.rfft(&r_in, &mut hr, &mut hi).expect("2048 rfft");
        big_real.irfft(&hr, &hi, &mut r_out).expect("2048 irfft");
        for i in 0..2048 {
            assert!((r_out[i] - r_in[i]).abs() <= 1e-11);
        }

        let p = FftPlan::new(8).expect("8 plan");
        let mut short = vec![0.0_f64; 4];
        let mut ok = vec![0.0_f64; 8];
        assert!(p.fft_soa(&mut short, &mut ok).is_err());
        assert!(p.ifft_soa(&mut ok, &mut short).is_err());
        let mut sq = vec![0.0_f64; 64];
        let mut sq2 = vec![0.0_f64; 64];
        let mut sc2 = vec![0.0_f64; p.scratch_len_2d()];
        assert!(p
            .ifft2d_soa_unnormalized(&mut sq, &mut sq2, &mut short, &mut sc2)
            .is_err());
        let mut hr8 = vec![0.0_f64; 5];
        let mut hi8 = vec![0.0_f64; 4];
        assert!(p.rfft(&ok, &mut hr8, &mut hi8).is_err());
        assert!(p.irfft(&hr8, &hi8, &mut ok).is_err());
    }
}
