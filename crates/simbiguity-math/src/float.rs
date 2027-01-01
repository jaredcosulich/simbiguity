//! Deterministic float functions for `no_std`.
//!
//! The Rust `core` library has no `sqrt`, `sin` or `exp` for `f64`: those live
//! in `std`, which calls the platform's C math library. Different platforms'
//! math libraries round differently in the last bit, which is enough to make
//! two runs of the "same" simulation drift apart — one native, one in a
//! browser. So simbiguity computes these itself, using only IEEE-754 `+ - * /`
//! (which every platform rounds identically). The result is bit-identical on
//! x86, ARM and WASM, with or without the `std` feature.
//!
//! Each function documents its accuracy. "ulp" means *unit in the last place*:
//! the gap between a float and the next representable float. An error of
//! 1 ulp is the best you can do without exact arithmetic.
//!
//! The techniques here are the classic ones (see fdlibm, the reference C math
//! library): **range reduction** shrinks the input into a small interval where
//! a short **polynomial** is accurate, then the answer is scaled back out.

// The polynomial and π/2, ln 2 split constants are copied digit-for-digit
// from fdlibm so readers can check them against the reference; the extra
// digits round to the same `f64`.
#![allow(clippy::excessive_precision)]

use core::f64::consts::{FRAC_PI_2, LN_10, LN_2, PI};

const SIGN_MASK: u64 = 1 << 63;
/// 2^52: every `f64` at or above this magnitude is already an integer.
const TWO_POW_52: f64 = 4_503_599_627_370_496.0;

/// Absolute value (exact).
#[inline]
pub fn abs(x: f64) -> f64 {
    f64::from_bits(x.to_bits() & !SIGN_MASK)
}

/// Clamps `x` to `[lo, hi]` without the panicking bound check in `f64::clamp`.
///
/// Unlike [`f64::clamp`], which panics with float `Debug` formatting when `lo`
/// or `hi` are not compile-time constants (linking ~19 KB of `flt2dec` into
/// release WASM builds), this uses `x.max(lo).min(hi)` and never panics.
#[inline]
pub fn clamp_f64(x: f64, lo: f64, hi: f64) -> f64 {
    x.max(lo).min(hi)
}

/// Clamps `x` to `[lo, hi]` without the panicking bound check in `f32::clamp`.
///
/// Uses `x.max(lo).min(hi)` so dynamic bounds never pull float formatting into
/// release WASM builds.
#[inline]
pub fn clamp_f32(x: f32, lo: f32, hi: f32) -> f32 {
    x.max(lo).min(hi)
}

/// `x` with the sign of `sign` (exact).
#[inline]
pub fn copysign(x: f64, sign: f64) -> f64 {
    f64::from_bits((x.to_bits() & !SIGN_MASK) | (sign.to_bits() & SIGN_MASK))
}

/// The largest float strictly less than `x` (exact). `next_down(0.0)` is the
/// smallest negative subnormal; NaN and −∞ come back unchanged.
pub fn next_down(x: f64) -> f64 {
    if x.is_nan() || x == f64::NEG_INFINITY {
        return x;
    }
    if x == 0.0 {
        return -f64::from_bits(1);
    }
    let bits = x.to_bits();
    if x > 0.0 {
        f64::from_bits(bits - 1)
    } else {
        f64::from_bits(bits + 1)
    }
}

/// Rounds toward zero (exact).
pub fn trunc(x: f64) -> f64 {
    if !x.is_finite() || abs(x) >= TWO_POW_52 {
        return x;
    }
    copysign((x as i64) as f64, x)
}

/// Rounds toward negative infinity (exact).
pub fn floor(x: f64) -> f64 {
    let t = trunc(x);
    if t > x {
        t - 1.0
    } else {
        t
    }
}

/// Rounds to the nearest integer, halfway cases away from zero (exact).
pub fn round(x: f64) -> f64 {
    let t = trunc(x);
    if abs(x - t) >= 0.5 {
        t + copysign(1.0, x)
    } else {
        t
    }
}

/// Multiplies `x` by 2^`k` by building the power of two from its bits.
fn scale_pow2(x: f64, k: i32) -> f64 {
    // A normal power of two covers exponents -1022..=1023. Split larger
    // shifts into two factors so the factor itself never over/underflows.
    fn pow2(k: i32) -> f64 {
        f64::from_bits(((k + 1023) as u64) << 52)
    }
    if (-1022..=1023).contains(&k) {
        x * pow2(k)
    } else {
        let half = k / 2;
        x * pow2(half) * pow2(k - half)
    }
}

/// Square root, IEEE-754 correctly rounded (0 ulp) and bit-identical across
/// native x86/ARM, SIMD WebAssembly, and scalar WebAssembly.
/// Negative inputs return NaN.
#[inline]
pub fn sqrt(x: f64) -> f64 {
    crate::simd::sqrt_f64(x)
}

/// Newton iterations for √x on a positive normal `x`, from a first guess
/// made by halving the exponent bits.
#[cfg(test)]
fn sqrt_newton(x: f64) -> f64 {
    let mut y = f64::from_bits((x.to_bits() >> 1) + 0x1FF8_0000_0000_0000);
    for _ in 0..6 {
        y = 0.5 * (y + x / y);
    }
    y
}

/// Newton can settle one ulp high: returns the float just below `y` when its
/// square is closer to `x`, otherwise `y`.
#[cfg(test)]
fn round_down_if_closer(y: f64, x: f64) -> f64 {
    let below = f64::from_bits(y.to_bits() - 1);
    if abs(below * below - x) < abs(y * y - x) {
        below
    } else {
        y
    }
}

// Cody–Waite split of π/2: the first part has trailing zero bits, so
// `q * PIO2_1` is exact for any quadrant count `q` below 2^20.
const PIO2_1: f64 = 1.570_796_326_734_125_614_17e0;
const PIO2_2: f64 = 6.077_100_506_303_965_976_60e-11;
const PIO2_3: f64 = 2.022_266_248_711_166_455_80e-21;

/// Reduces `x` to `r` in about [-π/4, π/4] and a quadrant `q` (mod 4) with
/// `x = q·π/2 + r`. Accurate for |x| < ~1.6e6; beyond that `sin`/`cos`
/// lose digits (simulations never need angles that large).
fn reduce_quadrant(x: f64) -> (f64, i64) {
    let q = round(x * (2.0 / PI));
    let r = ((x - q * PIO2_1) - q * PIO2_2) - q * PIO2_3;
    (r, (q as i64) & 3)
}

/// sin on [-π/4, π/4] (fdlibm `__kernel_sin` coefficients).
fn kernel_sin(x: f64) -> f64 {
    const S1: f64 = -1.666_666_666_666_663_243_48e-1;
    const S2: f64 = 8.333_333_333_322_489_461_24e-3;
    const S3: f64 = -1.984_126_982_985_794_931_34e-4;
    const S4: f64 = 2.755_731_370_707_006_767_89e-6;
    const S5: f64 = -2.505_076_025_340_686_341_95e-8;
    const S6: f64 = 1.589_690_995_211_550_102_21e-10;
    let z = x * x;
    x + x * z * (S1 + z * (S2 + z * (S3 + z * (S4 + z * (S5 + z * S6)))))
}

/// cos on [-π/4, π/4] (fdlibm `__kernel_cos` coefficients).
fn kernel_cos(x: f64) -> f64 {
    const C1: f64 = 4.166_666_666_666_660_190_37e-2;
    const C2: f64 = -1.388_888_888_887_410_957_49e-3;
    const C3: f64 = 2.480_158_728_947_672_941_78e-5;
    const C4: f64 = -2.755_731_435_139_066_330_35e-7;
    const C5: f64 = 2.087_572_321_298_174_827_90e-9;
    const C6: f64 = -1.135_964_755_778_819_482_65e-11;
    let z = x * x;
    1.0 - 0.5 * z + z * z * (C1 + z * (C2 + z * (C3 + z * (C4 + z * (C5 + z * C6)))))
}

/// Sine and cosine together (one range reduction). Within 2e-16 absolute
/// error for |x| < 1.6e6. Non-finite inputs return NaN.
pub fn sin_cos(x: f64) -> (f64, f64) {
    if !x.is_finite() {
        return (f64::NAN, f64::NAN);
    }
    let (r, q) = reduce_quadrant(x);
    let (s, c) = (kernel_sin(r), kernel_cos(r));
    match q {
        0 => (s, c),
        1 => (c, -s),
        2 => (-s, -c),
        _ => (-c, s),
    }
}

/// Sine. See [`sin_cos`] for accuracy.
pub fn sin(x: f64) -> f64 {
    #[cfg(not(target_arch = "wasm32"))]
    {
        if !x.is_finite() {
            return f64::NAN;
        }
        let (r, q) = reduce_quadrant(x);
        match q {
            0 => kernel_sin(r),
            1 => kernel_cos(r),
            2 => -kernel_sin(r),
            _ => -kernel_cos(r),
        }
    }
    #[cfg(target_arch = "wasm32")]
    {
        sin_cos(x).0
    }
}

/// Cosine. See [`sin_cos`] for accuracy.
pub fn cos(x: f64) -> f64 {
    #[cfg(not(target_arch = "wasm32"))]
    {
        if !x.is_finite() {
            return f64::NAN;
        }
        let (r, q) = reduce_quadrant(x);
        match q {
            0 => kernel_cos(r),
            1 => -kernel_sin(r),
            2 => -kernel_cos(r),
            _ => kernel_sin(r),
        }
    }
    #[cfg(target_arch = "wasm32")]
    {
        sin_cos(x).1
    }
}

/// Tangent, as `sin / cos` (relative error grows near the poles at ±π/2).
pub fn tan(x: f64) -> f64 {
    let (s, c) = sin_cos(x);
    s / c
}

const LN2_HI: f64 = 6.931_471_803_691_238_164_90e-1;
const LN2_LO: f64 = 1.908_214_929_270_587_700_02e-10;

/// e^x, within 2 ulp.
///
/// Writes `x = k·ln2 + r` with |r| ≤ ln2/2, so `e^x = 2^k · e^r`. The power
/// of two is exact (it only sets exponent bits) and `e^r` is a short Taylor
/// series because `r` is small.
pub fn exp(x: f64) -> f64 {
    if x.is_nan() {
        return x;
    }
    if x > 709.782_712_893_384 {
        return f64::INFINITY;
    }
    if x < -745.133_219_101_941_1 {
        return 0.0;
    }
    let k = round(x / LN_2);
    let r = (x - k * LN2_HI) - k * LN2_LO;
    scale_pow2(exp_taylor(r), k as i32)
}

/// Base-10 exponential `10^x`, computed deterministically as `exp(x · ln 10)`.
#[inline]
pub fn pow10(x: f64) -> f64 {
    exp(x * LN_10)
}

/// e^r for small |r| (≤ ln2/2): the Taylor series to r^14/14!, evaluated by
/// Horner's rule from the top.
fn exp_taylor(r: f64) -> f64 {
    let mut sum = 1.0;
    let mut n = 14.0;
    while n >= 1.0 {
        sum = 1.0 + r * sum / n;
        n -= 1.0;
    }
    sum
}

/// `Σ ±zʲ / (2j+1)` over odd denominators `1, 3, …, top` (Horner's rule from
/// the top). With `alternating` the signs go `+ − + …` (the atan series);
/// without, all terms are positive (the atanh series behind `ln`).
fn odd_series(z: f64, top: u32, alternating: bool) -> f64 {
    let mut series = 0.0;
    for k in (1..=top).rev().step_by(2) {
        let sign = if alternating && (k / 2) % 2 == 1 {
            -1.0
        } else {
            1.0
        };
        series = sign / k as f64 + z * series;
    }
    series
}

/// Splits a positive normal `x` into `(e, m)` with `x = 2^e · m` and
/// `m` in [√½, √2], so `ln m` is small and its series converges fast.
fn split_mantissa(x: f64) -> (i64, f64) {
    let bits = x.to_bits();
    let mut e = ((bits >> 52) & 0x7FF) as i64 - 1023;
    let mut m = f64::from_bits((bits & 0x000F_FFFF_FFFF_FFFF) | 0x3FF0_0000_0000_0000);
    if m > core::f64::consts::SQRT_2 {
        m *= 0.5;
        e += 1;
    }
    (e, m)
}

/// Natural logarithm, within 2 ulp. `ln(0) = -∞`; negative inputs give NaN.
///
/// Splits `x = 2^e · m` with m in [√½, √2], so `ln x = e·ln2 + ln m`, then
/// uses `ln m = 2·atanh(s)` with `s = (m−1)/(m+1)`, whose odd series
/// `2(s + s³/3 + s⁵/5 + …)` converges fast because |s| ≤ 0.172.
pub fn ln(x: f64) -> f64 {
    if x.is_nan() || x < 0.0 {
        return f64::NAN;
    }
    if x == 0.0 {
        return f64::NEG_INFINITY;
    }
    if x == f64::INFINITY {
        return x;
    }
    if x < f64::MIN_POSITIVE {
        return ln(scale_pow2(x, 54)) - 54.0 * LN_2;
    }
    let (e, m) = split_mantissa(x);
    let s = (m - 1.0) / (m + 1.0);
    let series = odd_series(s * s, 23, false);
    let e = e as f64;
    e * LN2_HI + (e * LN2_LO + 2.0 * s * series)
}

/// Base-10 logarithm `log₁₀(x)`, computed deterministically as `ln(x) / ln 10`.
/// `log10(0) = -∞`; negative inputs give NaN.
#[inline]
pub fn log10(x: f64) -> f64 {
    ln(x) / LN_10
}

/// Arctangent, in [-π/2, π/2], within 4 ulp.
///
/// Uses `atan(t) = π/2 − atan(1/t)` to bring |t| ≤ 1, then the half-angle
/// identity `atan(t) = 2·atan(t / (1 + √(1+t²)))` twice to bring |t| ≤ 0.2,
/// where the series `t − t³/3 + t⁵/5 − …` converges quickly.
pub fn atan(x: f64) -> f64 {
    if x.is_nan() {
        return x;
    }
    let (u, flip) = atan_reduce(abs(x));
    let small = 4.0 * u * odd_series(u * u, 25, true);
    let result = if flip { FRAC_PI_2 - small } else { small };
    copysign(result, x)
}

/// Range reduction for `atan` on `t ≥ 0`: returns `(u, flip)` with
/// `atan(t) = 4·atan(u)` when `!flip` and `π/2 − 4·atan(u)` when `flip`,
/// and `u ≤ tan(π/16) ≈ 0.199`.
fn atan_reduce(t: f64) -> (f64, bool) {
    let (mut u, flip) = if t > 1.0 { (1.0 / t, true) } else { (t, false) };
    for _ in 0..2 {
        u /= 1.0 + sqrt(1.0 + u * u);
    }
    (u, flip)
}

/// `√(1 − x²)`, computed as `√((1 − x)(1 + x))` to keep precision near ±1:
/// the leg opposite `x` in a unit right triangle.
fn unit_complement(x: f64) -> f64 {
    sqrt((1.0 - x) * (1.0 + x))
}

/// Angle of the point `(x, y)` from the positive x axis, in [-π, π].
pub fn atan2(y: f64, x: f64) -> f64 {
    if x.is_nan() || y.is_nan() {
        return f64::NAN;
    }
    if x == 0.0 {
        return if y == 0.0 {
            // Matches IEEE: atan2(±0, +0) = ±0, atan2(±0, −0) = ±π.
            if x.is_sign_negative() {
                copysign(PI, y)
            } else {
                y
            }
        } else {
            copysign(FRAC_PI_2, y)
        };
    }
    let a = atan(y / x);
    if x > 0.0 {
        a
    } else {
        a + copysign(PI, y)
    }
}

/// Arccosine, in [0, π]. Inputs outside [-1, 1] give NaN.
pub fn acos(x: f64) -> f64 {
    if !(-1.0..=1.0).contains(&x) {
        return f64::NAN;
    }
    atan2(unit_complement(x), x)
}

/// Arcsine, in [-π/2, π/2]. Inputs outside [-1, 1] give NaN.
pub fn asin(x: f64) -> f64 {
    if !(-1.0..=1.0).contains(&x) {
        return f64::NAN;
    }
    atan2(x, unit_complement(x))
}

/// `x` raised to the real power `p`, as `exp(p·ln x)`. Defined for `x > 0`;
/// a zero or negative base gives 0 (fractional powers of negatives are not
/// real numbers, and physical quantities that reach zero should stay zero).
pub fn powf(x: f64, p: f64) -> f64 {
    if x <= 0.0 {
        0.0
    } else {
        exp(p * ln(x))
    }
}

/// Hyperbolic cosine, `(eˣ + e⁻ˣ)/2`: the shape of a hanging chain.
pub fn cosh(x: f64) -> f64 {
    0.5 * (exp(x) + exp(-x))
}

/// Hyperbolic sine, `(eˣ − e⁻ˣ)/2`.
pub fn sinh(x: f64) -> f64 {
    0.5 * (exp(x) - exp(-x))
}

/// Computes the hyperbolic tangent of `x`.
pub fn tanh(x: f64) -> f64 {
    let ax = abs(x);
    if ax > 22.0 {
        return if x > 0.0 { 1.0 } else { -1.0 };
    }
    let e2x = exp(2.0 * ax);
    let t = (e2x - 1.0) / (e2x + 1.0);
    if x < 0.0 {
        -t
    } else {
        t
    }
}

/// Arithmetic–geometric mean of two non-negative finite numbers `a` and `b`.
///
/// Converges quadratically to machine precision in a few iterations; used to
/// evaluate complete elliptic integrals `K(k) = (π / 2) / agm(1, √(1 − k²))`.
/// Returns `0.0` if either input is `0.0`, and `NaN` for negative or
/// non-finite inputs.
pub fn agm(mut a: f64, mut b: f64) -> f64 {
    if !(a.is_finite() && b.is_finite() && a >= 0.0 && b >= 0.0) {
        return f64::NAN;
    }
    if a == 0.0 || b == 0.0 {
        return 0.0;
    }
    for _ in 0..16 {
        let next_a = 0.5 * (a + b);
        let next_b = sqrt(a * b);
        if abs(next_a - next_b) <= 1e-15 * next_a {
            return next_a;
        }
        a = next_a;
        b = next_b;
    }
    0.5 * (a + b)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::vec::Vec;

    /// Distance in representable floats between two finite same-sign values.
    fn ulps(a: f64, b: f64) -> u64 {
        (a.to_bits() as i64 - b.to_bits() as i64).unsigned_abs()
    }

    /// A deterministic spread of inputs in `[lo, hi]`.
    fn samples(lo: f64, hi: f64, n: usize) -> Vec<f64> {
        (0..=n)
            .map(|i| lo + (hi - lo) * (i as f64 / n as f64))
            .collect()
    }

    /// abs and copysign only touch the sign bit, so they must preserve
    /// signed zero, infinities and the magnitude exactly.
    #[test]
    fn abs_and_copysign_handle_sign_bit_exactly() {
        assert_eq!(abs(-3.5), 3.5);
        assert_eq!(abs(2.0), 2.0);
        assert!(abs(-0.0).is_sign_positive());
        assert_eq!(abs(f64::NEG_INFINITY), f64::INFINITY);
        assert_eq!(copysign(3.0, -1.0), -3.0);
        assert_eq!(copysign(-3.0, 1.0), 3.0);
        assert!(copysign(0.0, -1.0).is_sign_negative());
    }

    /// next_down must step toward −∞ for positive, negative and zero inputs
    /// alike, since a raw bits−1 steps the wrong way for negatives.
    #[test]
    fn next_down_steps_toward_negative_infinity() {
        assert!(next_down(1.0) < 1.0);
        assert_eq!(next_down(1.0).to_bits(), 1.0f64.to_bits() - 1);
        assert!(next_down(-1.0) < -1.0);
        assert_eq!(next_down(0.0), -f64::from_bits(1));
        assert_eq!(next_down(-0.0), -f64::from_bits(1));
        assert_eq!(next_down(f64::INFINITY), f64::MAX);
        assert_eq!(next_down(f64::NEG_INFINITY), f64::NEG_INFINITY);
        assert_eq!(next_down(-f64::MAX), f64::NEG_INFINITY);
        assert!(next_down(f64::NAN).is_nan());
    }

    /// trunc, floor and round are the building blocks of every range
    /// reduction; they must be exact, including negatives and halfway cases.
    #[test]
    fn trunc_floor_round_are_exact() {
        assert_eq!(trunc(2.7), 2.0);
        assert_eq!(trunc(-2.7), -2.0);
        assert!(trunc(-0.3).is_sign_negative());
        assert_eq!(floor(-2.1), -3.0);
        assert_eq!(floor(2.9), 2.0);
        assert_eq!(floor(-3.0), -3.0);
        assert_eq!(round(2.5), 3.0);
        assert_eq!(round(-2.5), -3.0);
        assert_eq!(round(2.49), 2.0);
        assert_eq!(trunc(1e300), 1e300);
        assert!(trunc(f64::NAN).is_nan());
        assert_eq!(floor(f64::NEG_INFINITY), f64::NEG_INFINITY);
    }

    /// The power-of-two scaler must stay exact past the normal exponent
    /// range by splitting the shift, which exp and the subnormal paths need.
    #[test]
    fn scale_pow2_splits_large_shifts() {
        assert_eq!(scale_pow2(1.0, 10), 1024.0);
        assert_eq!(scale_pow2(3.0, -1), 1.5);
        assert_eq!(scale_pow2(0.5, 1024), 2f64.powi(1023));
        assert_eq!(scale_pow2(1.0, -1074), f64::from_bits(1));
    }

    /// sqrt must be within 1 ulp of the correctly rounded platform result
    /// across many magnitudes, and exact on perfect squares.
    #[test]
    fn sqrt_matches_platform_within_one_ulp() {
        for x in [0.25, 2.0, 4.0, 9.0, 1e-300, 1e300, 123_456.789, f64::MAX] {
            assert!(ulps(sqrt(x), x.sqrt()) <= 1, "sqrt({x})");
        }
        for x in samples(1e-6, 1e6, 2000) {
            assert!(ulps(sqrt(x), x.sqrt()) <= 1, "sqrt({x})");
        }
        assert_eq!(sqrt(16.0), 4.0);
        assert_eq!(sqrt(1.0), 1.0);
    }

    /// Subnormals take a scaled detour; NaN, negatives, zero and infinity are
    /// special-cased and must come back as IEEE prescribes.
    #[test]
    fn sqrt_special_and_subnormal_inputs() {
        let tiny = f64::from_bits(1);
        assert!(ulps(sqrt(tiny), tiny.sqrt()) <= 1);
        let sub = f64::MIN_POSITIVE / 3.0;
        assert!(ulps(sqrt(sub), sub.sqrt()) <= 1);
        assert!(sqrt(-1.0).is_nan());
        assert!(sqrt(f64::NAN).is_nan());
        assert_eq!(sqrt(0.0), 0.0);
        assert!(sqrt(-0.0).is_sign_negative());
        assert_eq!(sqrt(f64::INFINITY), f64::INFINITY);
    }

    /// The Newton stage alone must already land within one ulp, so the
    /// correction only ever has a single neighbour to consider.
    #[test]
    fn sqrt_newton_converges_to_within_one_ulp() {
        for x in [2.0, 3.0, 10.0, 0.1, 1e10] {
            assert!(ulps(sqrt_newton(x), x.sqrt()) <= 1, "x={x}");
        }
    }

    /// The 1-ulp correction steps down only when the lower neighbour's
    /// square is strictly closer, and otherwise leaves the guess alone.
    #[test]
    fn round_down_if_closer_picks_the_nearer_neighbour() {
        let high = f64::from_bits(2.0f64.to_bits() + 1);
        assert_eq!(round_down_if_closer(high, 4.0), 2.0);
        assert_eq!(round_down_if_closer(2.0, 4.0), 2.0);
        let r = 2.0f64.sqrt();
        assert_eq!(round_down_if_closer(r, 2.0), r);
    }

    /// sin and cos must stay within 2e-16 absolute of the platform across
    /// all four quadrants and moderately large angles.
    #[test]
    fn sin_cos_match_platform() {
        for x in samples(-100.0, 100.0, 5000)
            .into_iter()
            .chain([1e5, -1e5, 1e6])
        {
            let (s, c) = sin_cos(x);
            assert!((s - x.sin()).abs() <= 2.5e-16, "sin({x})");
            assert!((c - x.cos()).abs() <= 2.5e-16, "cos({x})");
            assert_eq!(sin(x), s);
            assert_eq!(cos(x), c);
        }
        assert_eq!(sin_cos(0.0), (0.0, 1.0));
        let (s, c) = sin_cos(f64::INFINITY);
        assert!(s.is_nan() && c.is_nan());
        assert!(sin(f64::NAN).is_nan());
    }

    /// Quadrant reduction must leave a remainder within about π/4 and pick
    /// the quadrant that sin_cos's sign table expects.
    #[test]
    fn reduce_quadrant_lands_in_the_central_interval() {
        for x in samples(-50.0, 50.0, 997) {
            let (r, q) = reduce_quadrant(x);
            assert!(r.abs() <= core::f64::consts::FRAC_PI_4 + 1e-12, "x={x}");
            assert!((0..4).contains(&q));
        }
        assert_eq!(reduce_quadrant(PI).1, 2);
        assert_eq!(reduce_quadrant(FRAC_PI_2).1, 1);
    }

    /// tan is sin/cos, so it must agree with the platform away from poles.
    #[test]
    fn tan_matches_platform_away_from_poles() {
        for x in samples(-1.4, 1.4, 500) {
            let rel = ((tan(x) - x.tan()) / x.tan()).abs();
            assert!(rel < 1e-14 || (tan(x) - x.tan()).abs() < 1e-16, "x={x}");
        }
        assert_eq!(tan(0.0), 0.0);
    }

    /// exp must be within 2 ulp of the platform across its useful range.
    #[test]
    fn exp_matches_platform_within_two_ulp() {
        for x in samples(-700.0, 700.0, 4000)
            .into_iter()
            .chain(samples(-1.0, 1.0, 1000))
        {
            assert!(ulps(exp(x), x.exp()) <= 2, "exp({x})");
        }
        assert_eq!(exp(0.0), 1.0);
    }

    /// The overflow and underflow thresholds and the split scale path just
    /// inside them must give inf, zero, and finite gradual-underflow values.
    #[test]
    fn exp_thresholds_and_extremes() {
        assert_eq!(exp(710.0), f64::INFINITY);
        assert_eq!(exp(-746.0), 0.0);
        assert!(exp(f64::NAN).is_nan());
        assert!(exp(709.7).is_finite());
        assert!(ulps(exp(709.7), 709.7f64.exp()) <= 2);
        let sub = exp(-740.0);
        assert!(sub > 0.0 && sub < f64::MIN_POSITIVE);
        assert!(ulps(sub, (-740.0f64).exp()) <= 2);
    }

    /// The Taylor kernel must be exact at zero and accurate at the edges of
    /// its reduced interval.
    #[test]
    fn exp_taylor_is_accurate_on_reduced_interval() {
        assert_eq!(exp_taylor(0.0), 1.0);
        let h = LN_2 / 2.0;
        assert!(ulps(exp_taylor(h), h.exp()) <= 1);
        assert!(ulps(exp_taylor(-h), (-h).exp()) <= 1);
    }

    /// The odd-denominator series must start at 1, follow the requested sign
    /// pattern, and converge to atan/atanh identities for small z.
    #[test]
    fn odd_series_signs_and_values() {
        assert_eq!(odd_series(0.0, 25, true), 1.0);
        assert_eq!(odd_series(0.0, 23, false), 1.0);
        assert_eq!(odd_series(1.0, 3, true), 1.0 - 1.0 / 3.0);
        assert_eq!(odd_series(1.0, 3, false), 1.0 + 1.0 / 3.0);
        assert_eq!(odd_series(1.0, 5, true), 1.0 - 1.0 / 3.0 + 1.0 / 5.0);
        let u: f64 = 0.15;
        assert!(ulps(u * odd_series(u * u, 25, true), u.atan()) <= 2);
        assert!(ulps(u * odd_series(u * u, 23, false), u.atanh()) <= 2);
    }

    /// The mantissa split must reconstruct x and keep m in [√½, √2].
    #[test]
    fn split_mantissa_reconstructs_input() {
        assert_eq!(split_mantissa(1.0), (0, 1.0));
        assert_eq!(split_mantissa(2.0), (1, 1.0));
        assert_eq!(split_mantissa(1.5), (1, 0.75));
        assert_eq!(split_mantissa(0.5), (-1, 1.0));
        for x in [3.0, 1e-300, 7.25e200, 0.7] {
            let (e, m) = split_mantissa(x);
            assert!((core::f64::consts::FRAC_1_SQRT_2..=core::f64::consts::SQRT_2).contains(&m));
            assert_eq!(scale_pow2(m, e as i32), x);
        }
    }

    /// ln must be within 2 ulp of the platform and handle 0, negatives,
    /// infinity and subnormals.
    #[test]
    fn ln_matches_platform_and_special_cases() {
        for x in samples(1e-3, 1e3, 4000)
            .into_iter()
            .chain([1e-300, 1e300, 0.999_999, 1.000_001])
        {
            assert!(
                ulps(ln(x), x.ln()) <= 2 || (ln(x) - x.ln()).abs() < 1e-16,
                "ln({x})"
            );
        }
        assert_eq!(ln(1.0), 0.0);
        assert_eq!(ln(0.0), f64::NEG_INFINITY);
        assert!(ln(-1.0).is_nan());
        assert_eq!(ln(f64::INFINITY), f64::INFINITY);
        let sub = f64::MIN_POSITIVE / 1024.0;
        assert!(ulps(ln(sub), sub.ln()) <= 2);
    }

    /// atan must hit the known values exactly enough and stay within 4 ulp
    /// of the platform on both sides of the |x| = 1 reciprocal switch.
    #[test]
    fn atan_matches_platform_within_four_ulp() {
        assert!(ulps(atan(1.0), core::f64::consts::FRAC_PI_4) <= 1);
        assert!(ulps(atan(-1.0), -core::f64::consts::FRAC_PI_4) <= 1);
        for x in samples(-20.0, 20.0, 4001)
            .into_iter()
            .chain([1e10, -1e10, 1e-10])
        {
            if x == 0.0 {
                continue;
            }
            assert!(ulps(atan(x), x.atan()) <= 4, "atan({x})");
        }
        assert_eq!(atan(0.0), 0.0);
        assert_eq!(atan(f64::INFINITY), FRAC_PI_2);
        assert!(atan(f64::NAN).is_nan());
    }

    /// Reduction must flip above 1 and shrink u below tan(π/16) so the
    /// series converges.
    #[test]
    fn atan_reduce_flips_and_shrinks() {
        let (u, flip) = atan_reduce(0.5);
        assert!(!flip && u <= 0.2);
        let (u, flip) = atan_reduce(4.0);
        assert!(flip && u <= 0.2);
        assert!((4.0 * u.atan() - 0.25f64.atan()).abs() < 1e-15);
        assert_eq!(atan_reduce(0.0), (0.0, false));
        assert!(atan_reduce(1.0).0 <= 0.2 && !atan_reduce(1.0).1);
    }

    /// atan2 must match the platform in every quadrant and follow IEEE for
    /// signed zeros on the axes.
    #[test]
    fn atan2_quadrants_and_zeros() {
        for (y, x) in [
            (1.0, 1.0),
            (1.0, -1.0),
            (-1.0, -1.0),
            (-1.0, 1.0),
            (3.0, -0.5),
            (0.0, -2.0),
        ] {
            assert!(ulps(atan2(y, x), f64::atan2(y, x)) <= 4, "atan2({y},{x})");
        }
        assert_eq!(atan2(0.0, 0.0), 0.0);
        assert!(atan2(-0.0, 0.0).is_sign_negative());
        assert_eq!(atan2(0.0, -0.0), PI);
        assert_eq!(atan2(-0.0, -0.0), -PI);
        assert_eq!(atan2(2.0, 0.0), FRAC_PI_2);
        assert_eq!(atan2(-2.0, 0.0), -FRAC_PI_2);
        assert!(atan2(f64::NAN, 1.0).is_nan());
    }

    /// acos and asin must agree with the platform on [-1, 1] and reject
    /// out-of-domain inputs.
    #[test]
    fn acos_asin_match_platform_and_domain() {
        for x in samples(-1.0, 1.0, 2000) {
            assert!((acos(x) - x.acos()).abs() < 1e-15, "acos({x})");
            assert!((asin(x) - x.asin()).abs() < 1e-15, "asin({x})");
        }
        assert_eq!(acos(1.0), 0.0);
        assert_eq!(asin(1.0), FRAC_PI_2);
        assert!(acos(1.5).is_nan());
        assert!(asin(-1.01).is_nan());
        assert!(asin(f64::NAN).is_nan());
    }

    /// The unit complement is √(1−x²), exact at the ends and the middle.
    #[test]
    fn unit_complement_values() {
        assert_eq!(unit_complement(0.0), 1.0);
        assert_eq!(unit_complement(1.0), 0.0);
        assert_eq!(unit_complement(-1.0), 0.0);
        assert!((unit_complement(0.6) - 0.8).abs() < 1e-16);
    }

    /// Verifies misc float functions work properly
    #[test]
    fn float_misc_coverage() {
        assert_eq!(abs(-5.0), 5.0);
        assert_eq!(abs(5.0), 5.0);
        assert_eq!(copysign(5.0, -1.0), -5.0);
        assert_eq!(copysign(-5.0, 1.0), 5.0);
        assert!(next_down(1.0) < 1.0);
        assert_eq!(trunc(1.5), 1.0);
        assert_eq!(trunc(-1.5), -1.0);
        assert_eq!(floor(1.5), 1.0);
        assert_eq!(floor(-1.5), -2.0);
        assert_eq!(round(1.5), 2.0);
        assert_eq!(round(1.4), 1.0);
        assert_eq!(sqrt(4.0), 2.0);
        assert!(sqrt(-1.0).is_nan());
        let (s, c) = sin_cos(0.0);
        assert_eq!(s, 0.0);
        assert_eq!(c, 1.0);
        assert_eq!(sin(0.0), 0.0);
        assert_eq!(cos(0.0), 1.0);
        assert_eq!(tan(0.0), 0.0);
        assert_eq!(exp(0.0), 1.0);
        assert_eq!(ln(1.0), 0.0);
        assert!(ln(0.0).is_infinite());
        assert_eq!(atan(0.0), 0.0);
        assert_eq!(atan2(0.0, 1.0), 0.0);
        assert_eq!(tanh(0.0), 0.0);
    }

    /// `powf` is `exp(p·ln x)`: 2³ is 8, √9 is 3 and 1000^(1/3) is 10, all to
    /// within a few parts in 10¹⁵. Physics formulas like Hertz contact
    /// (`δ^(3/2)`, `(…)^(2/5)`) need fractional powers, and this is the one
    /// copy every engine shares.
    #[test]
    fn powf_matches_hand_computed_powers() {
        assert!((powf(2.0, 3.0) - 8.0).abs() < 1e-13);
        assert!((powf(9.0, 0.5) - 3.0).abs() < 1e-14);
        assert!((powf(1000.0, 1.0 / 3.0) - 10.0).abs() < 1e-13);
        assert!((powf(0.25, -0.5) - 2.0).abs() < 1e-14);
    }

    /// Zero and negative bases have no real fractional power; `powf` returns
    /// 0 for them rather than NaN, so a quantity that has shrunk to nothing
    /// (a dent, a vapour pressure) stays nothing instead of poisoning every
    /// sum it joins.
    #[test]
    fn powf_of_zero_or_negative_base_is_zero() {
        assert_eq!(powf(0.0, 0.4), 0.0);
        assert_eq!(powf(-8.0, 1.0 / 3.0), 0.0);
    }

    /// The hyperbolic functions from their definitions: `cosh 0 = 1`,
    /// `sinh 0 = 0`, and at x = 1 they are (e ± 1/e)/2 = 1.5431 and 1.1752.
    /// They always satisfy `cosh² − sinh² = 1`, the hyperbola's equation that
    /// gives them their name. A bar's vibration shapes are built from them.
    #[test]
    fn cosh_and_sinh_match_their_definitions() {
        assert_eq!(cosh(0.0), 1.0);
        assert_eq!(sinh(0.0), 0.0);
        assert!((cosh(1.0) - 1.543_080_634_815_243_7).abs() < 1e-14);
        assert!((sinh(1.0) - 1.175_201_193_643_801_4).abs() < 1e-14);
        assert_eq!(sinh(-1.0), -sinh(1.0));
        for x in [0.3, 2.0, 5.0] {
            let (c, s) = (cosh(x), sinh(x));
            assert!((c * c - s * s - 1.0).abs() < 1e-9 * c * c);
        }
    }

    /// `clamp_f64` and `clamp_f32` bound values inside `[lo, hi]` with dynamic
    /// bounds without panicking on inverted bounds or NaN inputs, so release
    /// WASM builds never link `core::fmt` float formatting via `f64::clamp`.
    #[test]
    fn clamp_f64_and_clamp_f32_bound_without_panicking() {
        let lo = -2.5_f64;
        let hi = 4.0_f64;
        assert_eq!(clamp_f64(1.25, lo, hi), 1.25);
        assert_eq!(clamp_f64(-10.0, lo, hi), lo);
        assert_eq!(clamp_f64(10.0, lo, hi), hi);
        assert_eq!(clamp_f64(f64::NEG_INFINITY, lo, hi), lo);
        assert_eq!(clamp_f64(f64::INFINITY, lo, hi), hi);
        // Inverted bounds do not panic (unlike f64::clamp) and return hi via max(lo).min(hi).
        assert_eq!(clamp_f64(3.0, 5.0, 2.0), 2.0);
        // NaN resolves cleanly without panicking.
        assert_eq!(clamp_f64(f64::NAN, lo, hi), lo);

        let lo32 = -1.5_f32;
        let hi32 = 3.5_f32;
        assert_eq!(clamp_f32(0.5, lo32, hi32), 0.5);
        assert_eq!(clamp_f32(-4.0, lo32, hi32), lo32);
        assert_eq!(clamp_f32(9.0, lo32, hi32), hi32);
        assert_eq!(clamp_f32(1.0, 4.0, 2.0), 2.0);
        assert_eq!(clamp_f32(f32::NAN, lo32, hi32), lo32);
    }

    /// `pow10` is ten to a power: 10³ = 1000, 10² = 100, 10⁰ = 1, 10⁻¹ = 0.1.
    #[test]
    fn pow10_is_ten_to_the_power() {
        assert!(((pow10(3.0) - 1000.0) / 1000.0).abs() <= 1e-12);
        assert!((pow10(2.0) - 100.0).abs() <= 1e-12);
        assert!((pow10(0.0) - 1.0).abs() <= 1e-15);
        assert!((pow10(-1.0) - 0.1).abs() <= 1e-15);
    }

    /// `log10` and `pow10` undo each other, and match the textbook values
    /// log₁₀ 1000 = 3 and 10⁻² = 0.01.
    #[test]
    fn log10_and_pow10_are_inverses() {
        assert!((log10(1000.0) - 3.0).abs() <= 1e-12);
        assert!((pow10(-2.0) - 0.01).abs() <= 1e-15);
        assert!((log10(pow10(0.0)) - 0.0).abs() <= 1e-12);
        let round_trip_error = (pow10(log10(0.158)) - 0.158).abs();
        assert!((round_trip_error - 0.0).abs() <= 1e-12);
    }

    /// Our deterministic log10 agrees with the platform's to rounding, on
    /// powers of ten and in between.
    #[test]
    fn log10_matches_std() {
        for x in [1.0, 10.0, 1000.0, 5000.0, 0.01, 2.0] {
            assert!((log10(x) - x.log10()).abs() < 1e-12, "{x}");
        }
    }

    /// `pow10` and `log10` handle special values (zero, negatives, overflow,
    /// underflow, infinity, and NaN) consistently with IEEE-754 expectations.
    #[test]
    fn pow10_and_log10_special_cases() {
        assert_eq!(pow10(400.0), f64::INFINITY);
        assert_eq!(pow10(-400.0), 0.0);
        assert!(pow10(f64::NAN).is_nan());
        assert_eq!(log10(1.0), 0.0);
        assert_eq!(log10(0.0), f64::NEG_INFINITY);
        assert!(log10(-1.0).is_nan());
        assert!(log10(f64::NAN).is_nan());
        assert_eq!(log10(f64::INFINITY), f64::INFINITY);
    }
}
