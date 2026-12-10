//! Deterministic radix-2 Fast Fourier Transform (Cooley–Tukey).
//!
//! Every twiddle factor comes from [`crate::float::sin_cos`] and every
//! butterfly uses plain IEEE-754 `+`, `−` and `*` (no fused multiply–add), in
//! a fixed index order, so 1D and 2D transforms are bit-identical across
//! native x86/ARM and WebAssembly.
//!
//! ## Conventions
//!
//! - Forward transform ([`fft_in_place`]): `X[k] = Σ_{n=0}^{N-1} x[n] · e^{-i 2π k n / N}`.
//! - Inverse transform ([`ifft_in_place`]): `x[n] = (1/N) Σ_{k=0}^{N-1} X[k] · e^{+i 2π k n / N}`.
//! - 2D transforms ([`fft2d`], [`ifft2d`]) store rows contiguously (`row * width + col`)
//!   and apply the 1D transform along rows then along columns.
//!
//! For repeated transforms of the same size (such as a spectral ocean stepped
//! every frame), build an [`FftPlan`] once to reuse the bit-reversal table and
//! stage twiddle factors.

use alloc::vec;
use alloc::vec::Vec;
use core::f64::consts::TAU;
use core::fmt;
use core::ops::{Add, AddAssign, Mul, MulAssign, Neg, Sub, SubAssign};

use crate::float;

/// A double-precision complex number `re + i·im`.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Complex {
    /// Real part.
    pub re: f64,
    /// Imaginary part.
    pub im: f64,
}

impl Complex {
    /// Additive identity `0 + 0i`.
    pub const ZERO: Complex = Complex { re: 0.0, im: 0.0 };
    /// Multiplicative identity `1 + 0i`.
    pub const ONE: Complex = Complex { re: 1.0, im: 0.0 };
    /// Imaginary unit `0 + 1i`.
    pub const I: Complex = Complex { re: 0.0, im: 1.0 };

    /// Constructs `re + i·im`.
    #[inline]
    pub const fn new(re: f64, im: f64) -> Complex {
        Complex { re, im }
    }

    /// Constructs `r · e^{i·theta} = r·cos(theta) + i·r·sin(theta)` using
    /// deterministic [`crate::float::sin_cos`].
    #[inline]
    pub fn from_polar(r: f64, theta: f64) -> Complex {
        let (s, c) = float::sin_cos(theta);
        Complex {
            re: r * c,
            im: r * s,
        }
    }

    /// Complex conjugate `re − i·im`.
    #[inline]
    pub const fn conj(self) -> Complex {
        Complex {
            re: self.re,
            im: -self.im,
        }
    }

    /// Squared magnitude `re² + im²`.
    #[inline]
    pub fn norm_sq(self) -> f64 {
        self.re * self.re + self.im * self.im
    }

    /// Magnitude `√(re² + im²)`.
    #[inline]
    pub fn norm(self) -> f64 {
        float::sqrt(self.norm_sq())
    }

    /// Scales both parts by a real scalar `s`.
    #[inline]
    pub fn scale(self, s: f64) -> Complex {
        Complex {
            re: self.re * s,
            im: self.im * s,
        }
    }
}

impl Add for Complex {
    type Output = Complex;
    #[inline]
    fn add(self, rhs: Complex) -> Complex {
        Complex {
            re: self.re + rhs.re,
            im: self.im + rhs.im,
        }
    }
}

impl AddAssign for Complex {
    #[inline]
    fn add_assign(&mut self, rhs: Complex) {
        self.re += rhs.re;
        self.im += rhs.im;
    }
}

impl Sub for Complex {
    type Output = Complex;
    #[inline]
    fn sub(self, rhs: Complex) -> Complex {
        Complex {
            re: self.re - rhs.re,
            im: self.im - rhs.im,
        }
    }
}

impl SubAssign for Complex {
    #[inline]
    fn sub_assign(&mut self, rhs: Complex) {
        self.re -= rhs.re;
        self.im -= rhs.im;
    }
}

impl Mul for Complex {
    type Output = Complex;
    #[inline]
    fn mul(self, rhs: Complex) -> Complex {
        Complex {
            re: self.re * rhs.re - self.im * rhs.im,
            im: self.re * rhs.im + self.im * rhs.re,
        }
    }
}

impl MulAssign for Complex {
    #[inline]
    fn mul_assign(&mut self, rhs: Complex) {
        *self = *self * rhs;
    }
}

impl Neg for Complex {
    type Output = Complex;
    #[inline]
    fn neg(self) -> Complex {
        Complex {
            re: -self.re,
            im: -self.im,
        }
    }
}

/// Why an FFT call refused its input.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FftError {
    /// A transform length was zero or not a power of two.
    NotPowerOfTwo(usize),
    /// The slice length did not match the plan size or `width * height`.
    DimensionMismatch {
        /// Expected element count.
        expected: usize,
        /// Actual element count supplied.
        got: usize,
    },
}

impl fmt::Display for FftError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            FftError::NotPowerOfTwo(n) => {
                write!(f, "radix-2 FFT length must be a power of two, got {n}")
            }
            FftError::DimensionMismatch { expected, got } => {
                write!(f, "FFT buffer has length {got}, expected {expected}")
            }
        }
    }
}

#[cfg(feature = "std")]
impl std::error::Error for FftError {}

/// Precomputed bit-reversal indices and twiddle tables for a fixed power-of-two
/// transform length `N`.
#[derive(Debug, Clone, PartialEq)]
pub struct FftPlan {
    len: usize,
    bit_rev: Vec<usize>,
    /// Packed stage twiddles for the forward transform (`e^{-i 2π j / m}`),
    /// offset `m/2 - 1` for stage size `m = 2, 4, …, N`.
    twiddles_fwd: Vec<Complex>,
    /// Packed stage twiddles for the inverse transform (`e^{+i 2π j / m}`).
    twiddles_inv: Vec<Complex>,
}

impl FftPlan {
    /// Builds a reusable radix-2 plan for length `len` (must be a power of two).
    pub fn new(len: usize) -> Result<FftPlan, FftError> {
        if !len.is_power_of_two() {
            return Err(FftError::NotPowerOfTwo(len));
        }
        let bits = len.trailing_zeros();
        let mut bit_rev = vec![0usize; len];
        for (i, slot) in bit_rev.iter_mut().enumerate() {
            let rev = if bits == 0 {
                0
            } else {
                i.reverse_bits() >> (usize::BITS - bits)
            };
            *slot = rev;
        }
        let mut twiddles_fwd = Vec::with_capacity(len.saturating_sub(1));
        let mut twiddles_inv = Vec::with_capacity(len.saturating_sub(1));
        let mut half = 1usize;
        while half < len {
            let m = half * 2;
            let step = TAU / (m as f64);
            for j in 0..half {
                let angle = (j as f64) * step;
                let (s, c) = float::sin_cos(angle);
                twiddles_fwd.push(Complex::new(c, -s));
                twiddles_inv.push(Complex::new(c, s));
            }
            half = m;
        }
        Ok(FftPlan {
            len,
            bit_rev,
            twiddles_fwd,
            twiddles_inv,
        })
    }

    /// The transform length `N` this plan was built for.
    #[inline]
    pub fn len(&self) -> usize {
        self.len
    }

    /// Always `false` because valid FFT lengths are powers of two (`≥ 1`).
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Forward 1D FFT in place using this plan.
    pub fn fft(&self, data: &mut [Complex]) -> Result<(), FftError> {
        if data.len() != self.len {
            return Err(FftError::DimensionMismatch {
                expected: self.len,
                got: data.len(),
            });
        }
        self.transform_raw(data, &self.twiddles_fwd);
        Ok(())
    }

    /// Inverse 1D FFT in place using this plan (divides by `N`).
    pub fn ifft(&self, data: &mut [Complex]) -> Result<(), FftError> {
        self.ifft_unnormalized(data)?;
        let inv_n = 1.0 / (self.len as f64);
        for c in data.iter_mut() {
            c.re *= inv_n;
            c.im *= inv_n;
        }
        Ok(())
    }

    /// Unnormalized inverse 1D sum `Σ_k X[k] · e^{+i 2π k n / N}` in place.
    pub fn ifft_unnormalized(&self, data: &mut [Complex]) -> Result<(), FftError> {
        if data.len() != self.len {
            return Err(FftError::DimensionMismatch {
                expected: self.len,
                got: data.len(),
            });
        }
        self.transform_raw(data, &self.twiddles_inv);
        Ok(())
    }

    /// Unnormalized 2D inverse FFT on a square `N × N` grid (`data.len() == N*N`)
    /// using caller-provided `scratch` of length `≥ N*N` to avoid allocations.
    pub fn ifft2d_square_unnormalized(
        &self,
        data: &mut [Complex],
        scratch: &mut [Complex],
    ) -> Result<(), FftError> {
        let n = self.len;
        let expected = n * n;
        if data.len() != expected {
            return Err(FftError::DimensionMismatch {
                expected,
                got: data.len(),
            });
        }
        if scratch.len() < expected {
            return Err(FftError::DimensionMismatch {
                expected,
                got: scratch.len(),
            });
        }
        // 1. Transform each row in place.
        for row in 0..n {
            let start = row * n;
            self.transform_raw(&mut data[start..start + n], &self.twiddles_inv);
        }
        // 2. Transpose into scratch so each column becomes a contiguous row.
        transpose_square(data, &mut scratch[..expected], n);
        // 3. Transform each transposed column.
        for col in 0..n {
            let start = col * n;
            self.transform_raw(&mut scratch[start..start + n], &self.twiddles_inv);
        }
        // 4. Transpose back into data.
        transpose_square(&scratch[..expected], data, n);
        Ok(())
    }

    #[inline]
    fn transform_raw(&self, data: &mut [Complex], twiddles: &[Complex]) {
        let n = self.len;
        if n <= 1 {
            return;
        }
        // Bit-reversal permutation.
        for i in 0..n {
            let j = self.bit_rev[i];
            if i < j {
                data.swap(i, j);
            }
        }
        // Iterative decimation-in-time butterflies, stage sizes 2, 4, …, N.
        let mut half = 1usize;
        let mut tw_offset = 0usize;
        while half < n {
            let m = half * 2;
            let stage_tw = &twiddles[tw_offset..tw_offset + half];
            let mut k = 0usize;
            while k < n {
                for j in 0..half {
                    let w = stage_tw[j];
                    let u = data[k + j];
                    let v = data[k + j + half];
                    let t_re = w.re * v.re - w.im * v.im;
                    let t_im = w.re * v.im + w.im * v.re;
                    data[k + j] = Complex {
                        re: u.re + t_re,
                        im: u.im + t_im,
                    };
                    data[k + j + half] = Complex {
                        re: u.re - t_re,
                        im: u.im - t_im,
                    };
                }
                k += m;
            }
            tw_offset += half;
            half = m;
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

/// Forward 1D radix-2 Cooley–Tukey FFT in place.
///
/// `data.len()` must be a power of two.
pub fn fft_in_place(data: &mut [Complex]) -> Result<(), FftError> {
    let plan = FftPlan::new(data.len())?;
    plan.fft(data)
}

/// Inverse 1D radix-2 Cooley–Tukey FFT in place (divides by `data.len()`).
///
/// `data.len()` must be a power of two.
pub fn ifft_in_place(data: &mut [Complex]) -> Result<(), FftError> {
    let plan = FftPlan::new(data.len())?;
    plan.ifft(data)
}

/// Forward 2D radix-2 FFT in place over a row-major `width × height` buffer.
///
/// Both `width` and `height` must be powers of two, and `data.len()` must
/// equal `width * height`.
pub fn fft2d(data: &mut [Complex], width: usize, height: usize) -> Result<(), FftError> {
    transform_2d(data, width, height, false)
}

/// Inverse 2D radix-2 FFT in place over a row-major `width × height` buffer
/// (divides by `width * height`).
///
/// Both `width` and `height` must be powers of two, and `data.len()` must
/// equal `width * height`.
pub fn ifft2d(data: &mut [Complex], width: usize, height: usize) -> Result<(), FftError> {
    transform_2d(data, width, height, true)
}

fn transform_2d(
    data: &mut [Complex],
    width: usize,
    height: usize,
    inverse: bool,
) -> Result<(), FftError> {
    let row_plan = FftPlan::new(width)?;
    let col_plan = FftPlan::new(height)?;
    let expected = width.saturating_mul(height);
    if data.len() != expected {
        return Err(FftError::DimensionMismatch {
            expected,
            got: data.len(),
        });
    }
    // Transform rows.
    for r in 0..height {
        let start = r * width;
        if inverse {
            row_plan.ifft(&mut data[start..start + width])?;
        } else {
            row_plan.fft(&mut data[start..start + width])?;
        }
    }
    // Transpose into contiguous columns, transform, and transpose back.
    let mut cols = vec![Complex::ZERO; expected];
    for r in 0..height {
        let row_base = r * width;
        for c in 0..width {
            cols[c * height + r] = data[row_base + c];
        }
    }
    for c in 0..width {
        let start = c * height;
        if inverse {
            col_plan.ifft(&mut cols[start..start + height])?;
        } else {
            col_plan.fft(&mut cols[start..start + height])?;
        }
    }
    for r in 0..height {
        let row_base = r * width;
        for c in 0..width {
            data[row_base + c] = cols[c * height + r];
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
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
}
