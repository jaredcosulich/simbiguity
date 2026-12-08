//! Deterministic 128-bit SIMD vectors ([`F64x2`] and [`F32x4`]) built solely on
//! `core::arch`.
//!
//! # What SIMD is
//!
//! A scalar CPU instruction takes one number (or one pair of numbers) and
//! produces one result. **SIMD** (*Single Instruction, Multiple Data*) packs
//! several independent numbers—called **lanes**—into one wide register and
//! executes the same operation on every lane in a single instruction.
//!
//! Every modern browser supports WebAssembly 128-bit SIMD (`simd128`), and
//! every `x86_64` CPU (SSE2) and 64-bit ARM CPU (`aarch64` NEON) has matching
//! 128-bit vector registers:
//!
//! - [`F64x2`] holds **2 lanes** of IEEE-754 `f64` (2 × 64 = 128 bits).
//! - [`F32x4`] holds **4 lanes** of IEEE-754 `f32` (4 × 32 = 128 bits).
//!
//! On targets without 128-bit SIMD (including the scalar WebAssembly build
//! served to older browsers), both types fall back to plain `[f64; 2]` and
//! `[f32; 4]` arrays with the exact same operations.
//!
//! # Why results stay bit-identical to scalar code
//!
//! Determinism across native x86, ARM, SIMD WebAssembly, and scalar
//! WebAssembly requires every lane to round the exact same way on every
//! machine:
//!
//! 1. **IEEE-754 element-wise operations only.** Addition, subtraction,
//!    multiplication, division, square root, `floor`, and sign-bit operations
//!    are completely specified by IEEE-754. Every target produces the exact
//!    same 64-bit or 32-bit pattern for every input.
//! 2. **No FMA (fused multiply-add).** An FMA instruction computes `a * b + c`
//!    with a single rounding at the end instead of rounding `a * b` first and
//!    then rounding the sum. That single-rounding shortcut can differ by up to
//!    1 ulp from separate `mul` and `add`, and WebAssembly's baseline `simd128`
//!    does not guarantee FMA anyway (`relaxed-simd` is explicitly non-portable).
//!    Excluding FMA keeps SIMD and scalar answers bit-identical everywhere.
//! 3. **Exact `min`/`max` semantics.** Hardware `min`/`max` instructions differ
//!    across architectures on `-0.0` vs `+0.0` and `NaN`. Here `min(a, b)` is
//!    defined identically on every backend as `if a < b { a } else { b }` and
//!    `max(a, b)` as `if a > b { a } else { b }`.
//! 4. **Fixed reduction order.** Floating-point addition is not associative:
//!    `(a + b) + c` can differ from `a + (b + c)`. Callers that reduce across
//!    lanes must preserve the exact summation order of their scalar twin.

#![allow(unsafe_code)]
#![allow(unused_unsafe)]

use core::ops::{
    Add, AddAssign, BitAnd, BitOr, Div, DivAssign, Mul, MulAssign, Neg, Not, Sub, SubAssign,
};

/// IEEE-754 correctly rounded `f64` square root in pure Rust (`no_std`).
///
/// Produces the exact same 64-bit pattern as hardware `sqrtsd` / `fsqrt` /
/// `f64.sqrt` for every `f64` input, including subnormals, `±0.0`, `±inf`,
/// negative values and `NaN`.
#[allow(dead_code)]
pub(crate) fn sqrt_ieee_f64_scalar(x: f64) -> f64 {
    if x.is_nan() || x < 0.0 {
        return f64::NAN;
    }
    if x == 0.0 || x == f64::INFINITY {
        return x;
    }
    let bits = x.to_bits();
    let exp_bits = (bits >> 52) as i32;
    let (mut exp, mut sig): (i32, u64) = if exp_bits == 0 {
        let shift = bits.leading_zeros() as i32 - 11;
        (-1022 - shift, bits << shift)
    } else {
        (
            exp_bits - 1023,
            (1u64 << 52) | (bits & 0x000F_FFFF_FFFF_FFFF),
        )
    };
    if (exp & 1) != 0 {
        sig <<= 1;
        exp -= 1;
    }
    let out_exp = (exp >> 1) + 1023;
    let n: u128 = (sig as u128) << 52;
    let norm_bits = if sig >= (1u64 << 53) {
        (1024u64 << 52) | ((sig >> 1) & 0x000F_FFFF_FFFF_FFFF)
    } else {
        (1023u64 << 52) | (sig & 0x000F_FFFF_FFFF_FFFF)
    };
    let norm_x = f64::from_bits(norm_bits);
    let mut y = f64::from_bits((norm_x.to_bits() >> 1) + 0x1FF8_0000_0000_0000);
    for _ in 0..6 {
        y = 0.5 * (y + norm_x / y);
    }
    let mut q: u128 = if y >= 2.0 {
        1u128 << 53
    } else {
        ((1u64 << 52) | (y.to_bits() & 0x000F_FFFF_FFFF_FFFF)) as u128
    };
    while q * q > n {
        q -= 1;
    }
    while (q + 1) * (q + 1) <= n {
        q += 1;
    }
    // Round to nearest: sqrt(n) > q + 1/2 <=> 4n > 4q^2 + 4q + 1 <=> n > q^2 + q.
    // An exact tie is impossible because 4n is even and (2q + 1)^2 is odd.
    if n > q * q + q {
        q += 1;
    }
    let (final_exp, final_frac) = if q >= (1u128 << 53) {
        ((out_exp + 1) as u64, 0u64)
    } else {
        (out_exp as u64, (q as u64) & 0x000F_FFFF_FFFF_FFFF)
    };
    f64::from_bits((final_exp << 52) | final_frac)
}

/// IEEE-754 correctly rounded `f32` square root in pure Rust (`no_std`).
#[allow(dead_code)]
pub(crate) fn sqrt_ieee_f32_scalar(x: f32) -> f32 {
    if x.is_nan() || x < 0.0 {
        return f32::NAN;
    }
    if x == 0.0 || x == f32::INFINITY {
        return x;
    }
    let bits = x.to_bits();
    let exp_bits = (bits >> 23) as i32;
    let (mut exp, mut sig): (i32, u32) = if exp_bits == 0 {
        let shift = bits.leading_zeros() as i32 - 8;
        (-126 - shift, bits << shift)
    } else {
        (exp_bits - 127, (1u32 << 23) | (bits & 0x007F_FFFF))
    };
    if (exp & 1) != 0 {
        sig <<= 1;
        exp -= 1;
    }
    let out_exp = (exp >> 1) + 127;
    let n: u64 = (sig as u64) << 23;
    let norm_bits = if sig >= (1u32 << 24) {
        (128u32 << 23) | ((sig >> 1) & 0x007F_FFFF)
    } else {
        (127u32 << 23) | (sig & 0x007F_FFFF)
    };
    let norm_x = f32::from_bits(norm_bits);
    let mut y = f32::from_bits((norm_x.to_bits() >> 1) + 0x1FC0_0000);
    for _ in 0..5 {
        y = 0.5 * (y + norm_x / y);
    }
    let mut q: u64 = if y >= 2.0 {
        1u64 << 24
    } else {
        ((1u32 << 23) | (y.to_bits() & 0x007F_FFFF)) as u64
    };
    while q * q > n {
        q -= 1;
    }
    while (q + 1) * (q + 1) <= n {
        q += 1;
    }
    if n > q * q + q {
        q += 1;
    }
    let (final_exp, final_frac) = if q >= (1u64 << 24) {
        ((out_exp + 1) as u32, 0u32)
    } else {
        (out_exp as u32, (q as u32) & 0x007F_FFFF)
    };
    f32::from_bits((final_exp << 23) | final_frac)
}

#[cfg(not(any(
    all(target_arch = "wasm32", target_feature = "simd128"),
    all(target_arch = "x86_64", target_feature = "sse2"),
    all(target_arch = "aarch64", target_feature = "neon"),
)))]
fn floor_f32_scalar(x: f32) -> f32 {
    let ax = f32::from_bits(x.to_bits() & !(1u32 << 31));
    if !x.is_finite() || ax >= 8_388_608.0 {
        return x;
    }
    let t = f32::from_bits(
        (((x as i32) as f32).to_bits() & !(1u32 << 31)) | (x.to_bits() & (1u32 << 31)),
    );
    if t > x {
        t - 1.0
    } else {
        t
    }
}

/// Scalar IEEE-754 `f64` square root, using the hardware instruction when
/// available and the exact pure-Rust fallback otherwise.
#[inline(always)]
pub(crate) fn sqrt_f64(x: f64) -> f64 {
    #[cfg(all(target_arch = "x86_64", target_feature = "sse2"))]
    {
        use core::arch::x86_64::*;
        // SAFETY: `target_feature = "sse2"` is enabled on this target.
        unsafe { _mm_cvtsd_f64(_mm_sqrt_sd(_mm_setzero_pd(), _mm_set_sd(x))) }
    }
    #[cfg(all(target_arch = "wasm32", target_feature = "simd128"))]
    {
        F64x2::new(x, 0.0).sqrt().lane(0)
    }
    #[cfg(all(target_arch = "aarch64", target_feature = "neon"))]
    {
        F64x2::new(x, 0.0).sqrt().lane(0)
    }
    #[cfg(not(any(
        all(target_arch = "wasm32", target_feature = "simd128"),
        all(target_arch = "x86_64", target_feature = "sse2"),
        all(target_arch = "aarch64", target_feature = "neon"),
    )))]
    {
        sqrt_ieee_f64_scalar(x)
    }
}

// ===========================================================================
// Backend: WebAssembly 128-bit SIMD (`wasm32` + `simd128`)
// ===========================================================================

#[cfg(all(target_arch = "wasm32", target_feature = "simd128"))]
mod backend {
    use core::arch::wasm32::*;

    pub(super) type Raw64 = v128;
    pub(super) type RawMask64 = v128;
    pub(super) type Raw32 = v128;
    pub(super) type RawMask32 = v128;

    #[inline(always)]
    pub(super) fn m64_from_bools(b: [bool; 2]) -> RawMask64 {
        u64x2(if b[0] { !0u64 } else { 0 }, if b[1] { !0u64 } else { 0 })
    }
    #[inline(always)]
    pub(super) fn m64_to_bools(m: RawMask64) -> [bool; 2] {
        [
            u64x2_extract_lane::<0>(m) != 0,
            u64x2_extract_lane::<1>(m) != 0,
        ]
    }
    #[inline(always)]
    pub(super) fn m64_and(a: RawMask64, b: RawMask64) -> RawMask64 {
        v128_and(a, b)
    }
    #[inline(always)]
    pub(super) fn m64_or(a: RawMask64, b: RawMask64) -> RawMask64 {
        v128_or(a, b)
    }
    #[inline(always)]
    pub(super) fn m64_not(a: RawMask64) -> RawMask64 {
        v128_not(a)
    }
    #[inline(always)]
    pub(super) fn m64_any(a: RawMask64) -> bool {
        i64x2_bitmask(a) != 0
    }
    #[inline(always)]
    pub(super) fn m64_all(a: RawMask64) -> bool {
        i64x2_bitmask(a) == 0b11
    }

    #[inline(always)]
    pub(super) fn f64_splat(v: f64) -> Raw64 {
        f64x2_splat(v)
    }
    #[inline(always)]
    pub(super) fn f64_new(a: f64, b: f64) -> Raw64 {
        f64x2(a, b)
    }
    #[inline(always)]
    pub(super) fn f64_from_array(a: [f64; 2]) -> Raw64 {
        f64x2(a[0], a[1])
    }
    #[inline(always)]
    pub(super) fn f64_to_array(v: Raw64) -> [f64; 2] {
        [f64x2_extract_lane::<0>(v), f64x2_extract_lane::<1>(v)]
    }
    #[inline(always)]
    pub(super) fn f64_lane(v: Raw64, idx: usize) -> f64 {
        if idx == 0 {
            f64x2_extract_lane::<0>(v)
        } else {
            f64x2_extract_lane::<1>(v)
        }
    }
    #[inline(always)]
    pub(super) fn f64_add(a: Raw64, b: Raw64) -> Raw64 {
        f64x2_add(a, b)
    }
    #[inline(always)]
    pub(super) fn f64_sub(a: Raw64, b: Raw64) -> Raw64 {
        f64x2_sub(a, b)
    }
    #[inline(always)]
    pub(super) fn f64_mul(a: Raw64, b: Raw64) -> Raw64 {
        f64x2_mul(a, b)
    }
    #[inline(always)]
    pub(super) fn f64_div(a: Raw64, b: Raw64) -> Raw64 {
        f64x2_div(a, b)
    }
    #[inline(always)]
    pub(super) fn f64_neg(a: Raw64) -> Raw64 {
        f64x2_neg(a)
    }
    #[inline(always)]
    pub(super) fn f64_abs(a: Raw64) -> Raw64 {
        f64x2_abs(a)
    }
    #[inline(always)]
    pub(super) fn f64_sqrt(a: Raw64) -> Raw64 {
        f64x2_sqrt(a)
    }
    #[inline(always)]
    pub(super) fn f64_floor(a: Raw64) -> Raw64 {
        f64x2_floor(a)
    }
    #[inline(always)]
    pub(super) fn f64_min(a: Raw64, b: Raw64) -> Raw64 {
        f64x2_pmin(b, a)
    }
    #[inline(always)]
    pub(super) fn f64_max(a: Raw64, b: Raw64) -> Raw64 {
        f64x2_pmax(b, a)
    }
    #[inline(always)]
    pub(super) fn f64_lt(a: Raw64, b: Raw64) -> RawMask64 {
        f64x2_lt(a, b)
    }
    #[inline(always)]
    pub(super) fn f64_le(a: Raw64, b: Raw64) -> RawMask64 {
        f64x2_le(a, b)
    }
    #[inline(always)]
    pub(super) fn f64_gt(a: Raw64, b: Raw64) -> RawMask64 {
        f64x2_gt(a, b)
    }
    #[inline(always)]
    pub(super) fn f64_ge(a: Raw64, b: Raw64) -> RawMask64 {
        f64x2_ge(a, b)
    }
    #[inline(always)]
    pub(super) fn f64_eq(a: Raw64, b: Raw64) -> RawMask64 {
        f64x2_eq(a, b)
    }
    #[inline(always)]
    pub(super) fn f64_ne(a: Raw64, b: Raw64) -> RawMask64 {
        f64x2_ne(a, b)
    }
    #[inline(always)]
    pub(super) fn f64_select(m: RawMask64, t: Raw64, f: Raw64) -> Raw64 {
        v128_bitselect(t, f, m)
    }

    #[inline(always)]
    pub(super) fn m32_from_bools(b: [bool; 4]) -> RawMask32 {
        u32x4(
            if b[0] { !0u32 } else { 0 },
            if b[1] { !0u32 } else { 0 },
            if b[2] { !0u32 } else { 0 },
            if b[3] { !0u32 } else { 0 },
        )
    }
    #[inline(always)]
    pub(super) fn m32_to_bools(m: RawMask32) -> [bool; 4] {
        [
            u32x4_extract_lane::<0>(m) != 0,
            u32x4_extract_lane::<1>(m) != 0,
            u32x4_extract_lane::<2>(m) != 0,
            u32x4_extract_lane::<3>(m) != 0,
        ]
    }
    #[inline(always)]
    pub(super) fn m32_and(a: RawMask32, b: RawMask32) -> RawMask32 {
        v128_and(a, b)
    }
    #[inline(always)]
    pub(super) fn m32_or(a: RawMask32, b: RawMask32) -> RawMask32 {
        v128_or(a, b)
    }
    #[inline(always)]
    pub(super) fn m32_not(a: RawMask32) -> RawMask32 {
        v128_not(a)
    }
    #[inline(always)]
    pub(super) fn m32_any(a: RawMask32) -> bool {
        i32x4_bitmask(a) != 0
    }
    #[inline(always)]
    pub(super) fn m32_all(a: RawMask32) -> bool {
        i32x4_bitmask(a) == 0b1111
    }

    #[inline(always)]
    pub(super) fn f32_splat(v: f32) -> Raw32 {
        f32x4_splat(v)
    }
    #[inline(always)]
    pub(super) fn f32_new(a: f32, b: f32, c: f32, d: f32) -> Raw32 {
        f32x4(a, b, c, d)
    }
    #[inline(always)]
    pub(super) fn f32_from_array(a: [f32; 4]) -> Raw32 {
        f32x4(a[0], a[1], a[2], a[3])
    }
    #[inline(always)]
    pub(super) fn f32_to_array(v: Raw32) -> [f32; 4] {
        [
            f32x4_extract_lane::<0>(v),
            f32x4_extract_lane::<1>(v),
            f32x4_extract_lane::<2>(v),
            f32x4_extract_lane::<3>(v),
        ]
    }
    #[inline(always)]
    pub(super) fn f32_add(a: Raw32, b: Raw32) -> Raw32 {
        f32x4_add(a, b)
    }
    #[inline(always)]
    pub(super) fn f32_sub(a: Raw32, b: Raw32) -> Raw32 {
        f32x4_sub(a, b)
    }
    #[inline(always)]
    pub(super) fn f32_mul(a: Raw32, b: Raw32) -> Raw32 {
        f32x4_mul(a, b)
    }
    #[inline(always)]
    pub(super) fn f32_div(a: Raw32, b: Raw32) -> Raw32 {
        f32x4_div(a, b)
    }
    #[inline(always)]
    pub(super) fn f32_neg(a: Raw32) -> Raw32 {
        f32x4_neg(a)
    }
    #[inline(always)]
    pub(super) fn f32_abs(a: Raw32) -> Raw32 {
        f32x4_abs(a)
    }
    #[inline(always)]
    pub(super) fn f32_sqrt(a: Raw32) -> Raw32 {
        f32x4_sqrt(a)
    }
    #[inline(always)]
    pub(super) fn f32_floor(a: Raw32) -> Raw32 {
        f32x4_floor(a)
    }
    #[inline(always)]
    pub(super) fn f32_min(a: Raw32, b: Raw32) -> Raw32 {
        f32x4_pmin(b, a)
    }
    #[inline(always)]
    pub(super) fn f32_max(a: Raw32, b: Raw32) -> Raw32 {
        f32x4_pmax(b, a)
    }
    #[inline(always)]
    pub(super) fn f32_lt(a: Raw32, b: Raw32) -> RawMask32 {
        f32x4_lt(a, b)
    }
    #[inline(always)]
    pub(super) fn f32_le(a: Raw32, b: Raw32) -> RawMask32 {
        f32x4_le(a, b)
    }
    #[inline(always)]
    pub(super) fn f32_gt(a: Raw32, b: Raw32) -> RawMask32 {
        f32x4_gt(a, b)
    }
    #[inline(always)]
    pub(super) fn f32_ge(a: Raw32, b: Raw32) -> RawMask32 {
        f32x4_ge(a, b)
    }
    #[inline(always)]
    pub(super) fn f32_eq(a: Raw32, b: Raw32) -> RawMask32 {
        f32x4_eq(a, b)
    }
    #[inline(always)]
    pub(super) fn f32_ne(a: Raw32, b: Raw32) -> RawMask32 {
        f32x4_ne(a, b)
    }
    #[inline(always)]
    pub(super) fn f32_select(m: RawMask32, t: Raw32, f: Raw32) -> Raw32 {
        v128_bitselect(t, f, m)
    }
}

// ===========================================================================
// Backend: x86_64 SSE2 (`x86_64` + `sse2`)
// ===========================================================================

#[cfg(all(target_arch = "x86_64", target_feature = "sse2"))]
mod backend {
    use core::arch::x86_64::*;

    pub(super) type Raw64 = __m128d;
    pub(super) type RawMask64 = __m128d;
    pub(super) type Raw32 = __m128;
    pub(super) type RawMask32 = __m128;

    #[inline(always)]
    pub(super) fn m64_from_bools(b: [bool; 2]) -> RawMask64 {
        let bits = [
            f64::from_bits(if b[0] { !0u64 } else { 0 }),
            f64::from_bits(if b[1] { !0u64 } else { 0 }),
        ];
        // SAFETY: `bits` has 2 elements and SSE2 is enabled.
        unsafe { _mm_loadu_pd(bits.as_ptr()) }
    }
    #[inline(always)]
    pub(super) fn m64_to_bools(m: RawMask64) -> [bool; 2] {
        // SAFETY: SSE2 is enabled.
        let bits = unsafe { _mm_movemask_pd(m) };
        [(bits & 1) != 0, (bits & 2) != 0]
    }
    #[inline(always)]
    pub(super) fn m64_and(a: RawMask64, b: RawMask64) -> RawMask64 {
        // SAFETY: SSE2 is enabled.
        unsafe { _mm_and_pd(a, b) }
    }
    #[inline(always)]
    pub(super) fn m64_or(a: RawMask64, b: RawMask64) -> RawMask64 {
        // SAFETY: SSE2 is enabled.
        unsafe { _mm_or_pd(a, b) }
    }
    #[inline(always)]
    pub(super) fn m64_not(a: RawMask64) -> RawMask64 {
        // SAFETY: SSE2 is enabled.
        unsafe {
            let ones = _mm_castsi128_pd(_mm_set1_epi32(-1));
            _mm_xor_pd(a, ones)
        }
    }
    #[inline(always)]
    pub(super) fn m64_any(a: RawMask64) -> bool {
        // SAFETY: SSE2 is enabled.
        unsafe { _mm_movemask_pd(a) != 0 }
    }
    #[inline(always)]
    pub(super) fn m64_all(a: RawMask64) -> bool {
        // SAFETY: SSE2 is enabled.
        unsafe { _mm_movemask_pd(a) == 0b11 }
    }

    #[inline(always)]
    pub(super) fn f64_splat(v: f64) -> Raw64 {
        // SAFETY: SSE2 is enabled.
        unsafe { _mm_set1_pd(v) }
    }
    #[inline(always)]
    pub(super) fn f64_new(a: f64, b: f64) -> Raw64 {
        // SAFETY: SSE2 is enabled.
        unsafe { _mm_setr_pd(a, b) }
    }
    #[inline(always)]
    pub(super) fn f64_from_array(a: [f64; 2]) -> Raw64 {
        // SAFETY: `a` has 2 elements and SSE2 is enabled.
        unsafe { _mm_loadu_pd(a.as_ptr()) }
    }
    #[inline(always)]
    pub(super) fn f64_to_array(v: Raw64) -> [f64; 2] {
        let mut out = [0.0f64; 2];
        // SAFETY: `out` has 2 elements and SSE2 is enabled.
        unsafe { _mm_storeu_pd(out.as_mut_ptr(), v) };
        out
    }
    #[inline(always)]
    pub(super) fn f64_lane(v: Raw64, idx: usize) -> f64 {
        // SAFETY: SSE2 is enabled.
        if idx == 0 {
            unsafe { _mm_cvtsd_f64(v) }
        } else {
            unsafe { _mm_cvtsd_f64(_mm_unpackhi_pd(v, v)) }
        }
    }
    #[inline(always)]
    pub(super) fn f64_add(a: Raw64, b: Raw64) -> Raw64 {
        // SAFETY: SSE2 is enabled.
        unsafe { _mm_add_pd(a, b) }
    }
    #[inline(always)]
    pub(super) fn f64_sub(a: Raw64, b: Raw64) -> Raw64 {
        // SAFETY: SSE2 is enabled.
        unsafe { _mm_sub_pd(a, b) }
    }
    #[inline(always)]
    pub(super) fn f64_mul(a: Raw64, b: Raw64) -> Raw64 {
        // SAFETY: SSE2 is enabled.
        unsafe { _mm_mul_pd(a, b) }
    }
    #[inline(always)]
    pub(super) fn f64_div(a: Raw64, b: Raw64) -> Raw64 {
        // SAFETY: SSE2 is enabled.
        unsafe { _mm_div_pd(a, b) }
    }
    #[inline(always)]
    pub(super) fn f64_neg(a: Raw64) -> Raw64 {
        // SAFETY: SSE2 is enabled.
        unsafe { _mm_xor_pd(a, _mm_set1_pd(-0.0)) }
    }
    #[inline(always)]
    pub(super) fn f64_abs(a: Raw64) -> Raw64 {
        // SAFETY: SSE2 is enabled.
        unsafe { _mm_andnot_pd(_mm_set1_pd(-0.0), a) }
    }
    #[inline(always)]
    pub(super) fn f64_sqrt(a: Raw64) -> Raw64 {
        // SAFETY: SSE2 is enabled.
        unsafe { _mm_sqrt_pd(a) }
    }
    #[inline(always)]
    pub(super) fn f64_floor(a: Raw64) -> Raw64 {
        #[cfg(target_feature = "sse4.1")]
        {
            // SAFETY: SSE4.1 is enabled.
            unsafe { _mm_floor_pd(a) }
        }
        #[cfg(not(target_feature = "sse4.1"))]
        {
            // Branchless IEEE-754 floor via round-to-nearest with 2^52.
            // SAFETY: SSE2 is enabled.
            unsafe {
                let sign_mask = _mm_set1_pd(-0.0);
                let two52 = _mm_set1_pd(4_503_599_627_370_496.0);
                let sign = _mm_and_pd(a, sign_mask);
                let abs_x = _mm_andnot_pd(sign_mask, a);
                let in_range = _mm_cmplt_pd(abs_x, two52);
                let s = _mm_or_pd(two52, sign);
                let r_mag = _mm_andnot_pd(sign_mask, _mm_sub_pd(_mm_add_pd(a, s), s));
                let r = _mm_or_pd(r_mag, sign);
                let too_big = _mm_cmpgt_pd(r, a);
                let sub_one = _mm_and_pd(too_big, _mm_set1_pd(1.0));
                let floored = _mm_sub_pd(r, sub_one);
                _mm_or_pd(_mm_and_pd(in_range, floored), _mm_andnot_pd(in_range, a))
            }
        }
    }
    #[inline(always)]
    pub(super) fn f64_min(a: Raw64, b: Raw64) -> Raw64 {
        // SAFETY: SSE2 `minpd(a, b)` computes `a < b ? a : b`.
        unsafe { _mm_min_pd(a, b) }
    }
    #[inline(always)]
    pub(super) fn f64_max(a: Raw64, b: Raw64) -> Raw64 {
        // SAFETY: SSE2 `maxpd(a, b)` computes `a > b ? a : b`.
        unsafe { _mm_max_pd(a, b) }
    }
    #[inline(always)]
    pub(super) fn f64_lt(a: Raw64, b: Raw64) -> RawMask64 {
        // SAFETY: SSE2 is enabled.
        unsafe { _mm_cmplt_pd(a, b) }
    }
    #[inline(always)]
    pub(super) fn f64_le(a: Raw64, b: Raw64) -> RawMask64 {
        // SAFETY: SSE2 is enabled.
        unsafe { _mm_cmple_pd(a, b) }
    }
    #[inline(always)]
    pub(super) fn f64_gt(a: Raw64, b: Raw64) -> RawMask64 {
        // SAFETY: SSE2 is enabled.
        unsafe { _mm_cmpgt_pd(a, b) }
    }
    #[inline(always)]
    pub(super) fn f64_ge(a: Raw64, b: Raw64) -> RawMask64 {
        // SAFETY: SSE2 is enabled.
        unsafe { _mm_cmpge_pd(a, b) }
    }
    #[inline(always)]
    pub(super) fn f64_eq(a: Raw64, b: Raw64) -> RawMask64 {
        // SAFETY: SSE2 is enabled.
        unsafe { _mm_cmpeq_pd(a, b) }
    }
    #[inline(always)]
    pub(super) fn f64_ne(a: Raw64, b: Raw64) -> RawMask64 {
        // SAFETY: SSE2 is enabled.
        unsafe { _mm_cmpneq_pd(a, b) }
    }
    #[inline(always)]
    pub(super) fn f64_select(m: RawMask64, t: Raw64, f: Raw64) -> Raw64 {
        // SAFETY: SSE2 is enabled.
        unsafe { _mm_or_pd(_mm_and_pd(m, t), _mm_andnot_pd(m, f)) }
    }

    #[inline(always)]
    pub(super) fn m32_from_bools(b: [bool; 4]) -> RawMask32 {
        let bits = [
            f32::from_bits(if b[0] { !0u32 } else { 0 }),
            f32::from_bits(if b[1] { !0u32 } else { 0 }),
            f32::from_bits(if b[2] { !0u32 } else { 0 }),
            f32::from_bits(if b[3] { !0u32 } else { 0 }),
        ];
        // SAFETY: `bits` has 4 elements and SSE is enabled.
        unsafe { _mm_loadu_ps(bits.as_ptr()) }
    }
    #[inline(always)]
    pub(super) fn m32_to_bools(m: RawMask32) -> [bool; 4] {
        // SAFETY: SSE is enabled.
        let bits = unsafe { _mm_movemask_ps(m) };
        [
            (bits & 1) != 0,
            (bits & 2) != 0,
            (bits & 4) != 0,
            (bits & 8) != 0,
        ]
    }
    #[inline(always)]
    pub(super) fn m32_and(a: RawMask32, b: RawMask32) -> RawMask32 {
        // SAFETY: SSE is enabled.
        unsafe { _mm_and_ps(a, b) }
    }
    #[inline(always)]
    pub(super) fn m32_or(a: RawMask32, b: RawMask32) -> RawMask32 {
        // SAFETY: SSE is enabled.
        unsafe { _mm_or_ps(a, b) }
    }
    #[inline(always)]
    pub(super) fn m32_not(a: RawMask32) -> RawMask32 {
        // SAFETY: SSE2 is enabled.
        unsafe {
            let ones = _mm_castsi128_ps(_mm_set1_epi32(-1));
            _mm_xor_ps(a, ones)
        }
    }
    #[inline(always)]
    pub(super) fn m32_any(a: RawMask32) -> bool {
        // SAFETY: SSE is enabled.
        unsafe { _mm_movemask_ps(a) != 0 }
    }
    #[inline(always)]
    pub(super) fn m32_all(a: RawMask32) -> bool {
        // SAFETY: SSE is enabled.
        unsafe { _mm_movemask_ps(a) == 0b1111 }
    }

    #[inline(always)]
    pub(super) fn f32_splat(v: f32) -> Raw32 {
        // SAFETY: SSE is enabled.
        unsafe { _mm_set1_ps(v) }
    }
    #[inline(always)]
    pub(super) fn f32_new(a: f32, b: f32, c: f32, d: f32) -> Raw32 {
        // SAFETY: SSE is enabled.
        unsafe { _mm_setr_ps(a, b, c, d) }
    }
    #[inline(always)]
    pub(super) fn f32_from_array(a: [f32; 4]) -> Raw32 {
        // SAFETY: `a` has 4 elements and SSE is enabled.
        unsafe { _mm_loadu_ps(a.as_ptr()) }
    }
    #[inline(always)]
    pub(super) fn f32_to_array(v: Raw32) -> [f32; 4] {
        let mut out = [0.0f32; 4];
        // SAFETY: `out` has 4 elements and SSE is enabled.
        unsafe { _mm_storeu_ps(out.as_mut_ptr(), v) };
        out
    }
    #[inline(always)]
    pub(super) fn f32_add(a: Raw32, b: Raw32) -> Raw32 {
        // SAFETY: SSE is enabled.
        unsafe { _mm_add_ps(a, b) }
    }
    #[inline(always)]
    pub(super) fn f32_sub(a: Raw32, b: Raw32) -> Raw32 {
        // SAFETY: SSE is enabled.
        unsafe { _mm_sub_ps(a, b) }
    }
    #[inline(always)]
    pub(super) fn f32_mul(a: Raw32, b: Raw32) -> Raw32 {
        // SAFETY: SSE is enabled.
        unsafe { _mm_mul_ps(a, b) }
    }
    #[inline(always)]
    pub(super) fn f32_div(a: Raw32, b: Raw32) -> Raw32 {
        // SAFETY: SSE is enabled.
        unsafe { _mm_div_ps(a, b) }
    }
    #[inline(always)]
    pub(super) fn f32_neg(a: Raw32) -> Raw32 {
        // SAFETY: SSE is enabled.
        unsafe { _mm_xor_ps(a, _mm_set1_ps(-0.0)) }
    }
    #[inline(always)]
    pub(super) fn f32_abs(a: Raw32) -> Raw32 {
        // SAFETY: SSE is enabled.
        unsafe { _mm_andnot_ps(_mm_set1_ps(-0.0), a) }
    }
    #[inline(always)]
    pub(super) fn f32_sqrt(a: Raw32) -> Raw32 {
        // SAFETY: SSE is enabled.
        unsafe { _mm_sqrt_ps(a) }
    }
    #[inline(always)]
    pub(super) fn f32_floor(a: Raw32) -> Raw32 {
        #[cfg(target_feature = "sse4.1")]
        {
            // SAFETY: SSE4.1 is enabled.
            unsafe { _mm_floor_ps(a) }
        }
        #[cfg(not(target_feature = "sse4.1"))]
        {
            // SAFETY: SSE2 is enabled.
            unsafe {
                let sign_mask = _mm_set1_ps(-0.0);
                let two23 = _mm_set1_ps(8_388_608.0);
                let sign = _mm_and_ps(a, sign_mask);
                let abs_x = _mm_andnot_ps(sign_mask, a);
                let in_range = _mm_cmplt_ps(abs_x, two23);
                let s = _mm_or_ps(two23, sign);
                let r_mag = _mm_andnot_ps(sign_mask, _mm_sub_ps(_mm_add_ps(a, s), s));
                let r = _mm_or_ps(r_mag, sign);
                let too_big = _mm_cmpgt_ps(r, a);
                let sub_one = _mm_and_ps(too_big, _mm_set1_ps(1.0));
                let floored = _mm_sub_ps(r, sub_one);
                _mm_or_ps(_mm_and_ps(in_range, floored), _mm_andnot_ps(in_range, a))
            }
        }
    }
    #[inline(always)]
    pub(super) fn f32_min(a: Raw32, b: Raw32) -> Raw32 {
        // SAFETY: SSE `minps(a, b)` computes `a < b ? a : b`.
        unsafe { _mm_min_ps(a, b) }
    }
    #[inline(always)]
    pub(super) fn f32_max(a: Raw32, b: Raw32) -> Raw32 {
        // SAFETY: SSE `maxps(a, b)` computes `a > b ? a : b`.
        unsafe { _mm_max_ps(a, b) }
    }
    #[inline(always)]
    pub(super) fn f32_lt(a: Raw32, b: Raw32) -> RawMask32 {
        // SAFETY: SSE is enabled.
        unsafe { _mm_cmplt_ps(a, b) }
    }
    #[inline(always)]
    pub(super) fn f32_le(a: Raw32, b: Raw32) -> RawMask32 {
        // SAFETY: SSE is enabled.
        unsafe { _mm_cmple_ps(a, b) }
    }
    #[inline(always)]
    pub(super) fn f32_gt(a: Raw32, b: Raw32) -> RawMask32 {
        // SAFETY: SSE is enabled.
        unsafe { _mm_cmpgt_ps(a, b) }
    }
    #[inline(always)]
    pub(super) fn f32_ge(a: Raw32, b: Raw32) -> RawMask32 {
        // SAFETY: SSE is enabled.
        unsafe { _mm_cmpge_ps(a, b) }
    }
    #[inline(always)]
    pub(super) fn f32_eq(a: Raw32, b: Raw32) -> RawMask32 {
        // SAFETY: SSE is enabled.
        unsafe { _mm_cmpeq_ps(a, b) }
    }
    #[inline(always)]
    pub(super) fn f32_ne(a: Raw32, b: Raw32) -> RawMask32 {
        // SAFETY: SSE is enabled.
        unsafe { _mm_cmpneq_ps(a, b) }
    }
    #[inline(always)]
    pub(super) fn f32_select(m: RawMask32, t: Raw32, f: Raw32) -> Raw32 {
        // SAFETY: SSE is enabled.
        unsafe { _mm_or_ps(_mm_and_ps(m, t), _mm_andnot_ps(m, f)) }
    }
}

// ===========================================================================
// Backend: aarch64 NEON (`aarch64` + `neon`)
// ===========================================================================

#[cfg(all(target_arch = "aarch64", target_feature = "neon"))]
mod backend {
    use core::arch::aarch64::*;

    pub(super) type Raw64 = float64x2_t;
    pub(super) type RawMask64 = uint64x2_t;
    pub(super) type Raw32 = float32x4_t;
    pub(super) type RawMask32 = uint32x4_t;

    #[inline(always)]
    pub(super) fn m64_from_bools(b: [bool; 2]) -> RawMask64 {
        let a = [if b[0] { !0u64 } else { 0 }, if b[1] { !0u64 } else { 0 }];
        // SAFETY: `a` has 2 elements and NEON is enabled.
        unsafe { vld1q_u64(a.as_ptr()) }
    }
    #[inline(always)]
    pub(super) fn m64_to_bools(m: RawMask64) -> [bool; 2] {
        // SAFETY: NEON is enabled.
        unsafe { [vgetq_lane_u64::<0>(m) != 0, vgetq_lane_u64::<1>(m) != 0] }
    }
    #[inline(always)]
    pub(super) fn m64_and(a: RawMask64, b: RawMask64) -> RawMask64 {
        // SAFETY: NEON is enabled.
        unsafe { vandq_u64(a, b) }
    }
    #[inline(always)]
    pub(super) fn m64_or(a: RawMask64, b: RawMask64) -> RawMask64 {
        // SAFETY: NEON is enabled.
        unsafe { vorrq_u64(a, b) }
    }
    #[inline(always)]
    pub(super) fn m64_not(a: RawMask64) -> RawMask64 {
        // SAFETY: NEON is enabled.
        unsafe { vreinterpretq_u64_u32(vmvnq_u32(vreinterpretq_u32_u64(a))) }
    }
    #[inline(always)]
    pub(super) fn m64_any(a: RawMask64) -> bool {
        let [x, y] = m64_to_bools(a);
        x || y
    }
    #[inline(always)]
    pub(super) fn m64_all(a: RawMask64) -> bool {
        let [x, y] = m64_to_bools(a);
        x && y
    }

    #[inline(always)]
    pub(super) fn f64_splat(v: f64) -> Raw64 {
        // SAFETY: NEON is enabled.
        unsafe { vdupq_n_f64(v) }
    }
    #[inline(always)]
    pub(super) fn f64_new(a: f64, b: f64) -> Raw64 {
        let arr = [a, b];
        // SAFETY: `arr` has 2 elements and NEON is enabled.
        unsafe { vld1q_f64(arr.as_ptr()) }
    }
    #[inline(always)]
    pub(super) fn f64_from_array(a: [f64; 2]) -> Raw64 {
        // SAFETY: `a` has 2 elements and NEON is enabled.
        unsafe { vld1q_f64(a.as_ptr()) }
    }
    #[inline(always)]
    pub(super) fn f64_to_array(v: Raw64) -> [f64; 2] {
        let mut out = [0.0f64; 2];
        // SAFETY: `out` has 2 elements and NEON is enabled.
        unsafe { vst1q_f64(out.as_mut_ptr(), v) };
        out
    }
    #[inline(always)]
    pub(super) fn f64_lane(v: Raw64, idx: usize) -> f64 {
        // SAFETY: NEON is enabled.
        if idx == 0 {
            unsafe { vgetq_lane_f64::<0>(v) }
        } else {
            unsafe { vgetq_lane_f64::<1>(v) }
        }
    }
    #[inline(always)]
    pub(super) fn f64_add(a: Raw64, b: Raw64) -> Raw64 {
        // SAFETY: NEON is enabled.
        unsafe { vaddq_f64(a, b) }
    }
    #[inline(always)]
    pub(super) fn f64_sub(a: Raw64, b: Raw64) -> Raw64 {
        // SAFETY: NEON is enabled.
        unsafe { vsubq_f64(a, b) }
    }
    #[inline(always)]
    pub(super) fn f64_mul(a: Raw64, b: Raw64) -> Raw64 {
        // SAFETY: NEON is enabled.
        unsafe { vmulq_f64(a, b) }
    }
    #[inline(always)]
    pub(super) fn f64_div(a: Raw64, b: Raw64) -> Raw64 {
        // SAFETY: NEON is enabled.
        unsafe { vdivq_f64(a, b) }
    }
    #[inline(always)]
    pub(super) fn f64_neg(a: Raw64) -> Raw64 {
        // SAFETY: NEON is enabled.
        unsafe { vnegq_f64(a) }
    }
    #[inline(always)]
    pub(super) fn f64_abs(a: Raw64) -> Raw64 {
        // SAFETY: NEON is enabled.
        unsafe { vabsq_f64(a) }
    }
    #[inline(always)]
    pub(super) fn f64_sqrt(a: Raw64) -> Raw64 {
        // SAFETY: NEON is enabled.
        unsafe { vsqrtq_f64(a) }
    }
    #[inline(always)]
    pub(super) fn f64_floor(a: Raw64) -> Raw64 {
        // SAFETY: NEON is enabled.
        unsafe { vrndmq_f64(a) }
    }
    #[inline(always)]
    pub(super) fn f64_min(a: Raw64, b: Raw64) -> Raw64 {
        // SAFETY: NEON is enabled.
        unsafe { vbslq_f64(vcltq_f64(a, b), a, b) }
    }
    #[inline(always)]
    pub(super) fn f64_max(a: Raw64, b: Raw64) -> Raw64 {
        // SAFETY: NEON is enabled.
        unsafe { vbslq_f64(vcgtq_f64(a, b), a, b) }
    }
    #[inline(always)]
    pub(super) fn f64_lt(a: Raw64, b: Raw64) -> RawMask64 {
        // SAFETY: NEON is enabled.
        unsafe { vcltq_f64(a, b) }
    }
    #[inline(always)]
    pub(super) fn f64_le(a: Raw64, b: Raw64) -> RawMask64 {
        // SAFETY: NEON is enabled.
        unsafe { vcleq_f64(a, b) }
    }
    #[inline(always)]
    pub(super) fn f64_gt(a: Raw64, b: Raw64) -> RawMask64 {
        // SAFETY: NEON is enabled.
        unsafe { vcgtq_f64(a, b) }
    }
    #[inline(always)]
    pub(super) fn f64_ge(a: Raw64, b: Raw64) -> RawMask64 {
        // SAFETY: NEON is enabled.
        unsafe { vcgeq_f64(a, b) }
    }
    #[inline(always)]
    pub(super) fn f64_eq(a: Raw64, b: Raw64) -> RawMask64 {
        // SAFETY: NEON is enabled.
        unsafe { vceqq_f64(a, b) }
    }
    #[inline(always)]
    pub(super) fn f64_ne(a: Raw64, b: Raw64) -> RawMask64 {
        m64_not(f64_eq(a, b))
    }
    #[inline(always)]
    pub(super) fn f64_select(m: RawMask64, t: Raw64, f: Raw64) -> Raw64 {
        // SAFETY: NEON is enabled.
        unsafe { vbslq_f64(m, t, f) }
    }

    #[inline(always)]
    pub(super) fn m32_from_bools(b: [bool; 4]) -> RawMask32 {
        let a = [
            if b[0] { !0u32 } else { 0 },
            if b[1] { !0u32 } else { 0 },
            if b[2] { !0u32 } else { 0 },
            if b[3] { !0u32 } else { 0 },
        ];
        // SAFETY: `a` has 4 elements and NEON is enabled.
        unsafe { vld1q_u32(a.as_ptr()) }
    }
    #[inline(always)]
    pub(super) fn m32_to_bools(m: RawMask32) -> [bool; 4] {
        let mut out = [0u32; 4];
        // SAFETY: `out` has 4 elements and NEON is enabled.
        unsafe { vst1q_u32(out.as_mut_ptr(), m) };
        [out[0] != 0, out[1] != 0, out[2] != 0, out[3] != 0]
    }
    #[inline(always)]
    pub(super) fn m32_and(a: RawMask32, b: RawMask32) -> RawMask32 {
        // SAFETY: NEON is enabled.
        unsafe { vandq_u32(a, b) }
    }
    #[inline(always)]
    pub(super) fn m32_or(a: RawMask32, b: RawMask32) -> RawMask32 {
        // SAFETY: NEON is enabled.
        unsafe { vorrq_u32(a, b) }
    }
    #[inline(always)]
    pub(super) fn m32_not(a: RawMask32) -> RawMask32 {
        // SAFETY: NEON is enabled.
        unsafe { vmvnq_u32(a) }
    }
    #[inline(always)]
    pub(super) fn m32_any(a: RawMask32) -> bool {
        let b = m32_to_bools(a);
        b[0] || b[1] || b[2] || b[3]
    }
    #[inline(always)]
    pub(super) fn m32_all(a: RawMask32) -> bool {
        let b = m32_to_bools(a);
        b[0] && b[1] && b[2] && b[3]
    }

    #[inline(always)]
    pub(super) fn f32_splat(v: f32) -> Raw32 {
        // SAFETY: NEON is enabled.
        unsafe { vdupq_n_f32(v) }
    }
    #[inline(always)]
    pub(super) fn f32_new(a: f32, b: f32, c: f32, d: f32) -> Raw32 {
        let arr = [a, b, c, d];
        // SAFETY: `arr` has 4 elements and NEON is enabled.
        unsafe { vld1q_f32(arr.as_ptr()) }
    }
    #[inline(always)]
    pub(super) fn f32_from_array(a: [f32; 4]) -> Raw32 {
        // SAFETY: `a` has 4 elements and NEON is enabled.
        unsafe { vld1q_f32(a.as_ptr()) }
    }
    #[inline(always)]
    pub(super) fn f32_to_array(v: Raw32) -> [f32; 4] {
        let mut out = [0.0f32; 4];
        // SAFETY: `out` has 4 elements and NEON is enabled.
        unsafe { vst1q_f32(out.as_mut_ptr(), v) };
        out
    }
    #[inline(always)]
    pub(super) fn f32_add(a: Raw32, b: Raw32) -> Raw32 {
        // SAFETY: NEON is enabled.
        unsafe { vaddq_f32(a, b) }
    }
    #[inline(always)]
    pub(super) fn f32_sub(a: Raw32, b: Raw32) -> Raw32 {
        // SAFETY: NEON is enabled.
        unsafe { vsubq_f32(a, b) }
    }
    #[inline(always)]
    pub(super) fn f32_mul(a: Raw32, b: Raw32) -> Raw32 {
        // SAFETY: NEON is enabled.
        unsafe { vmulq_f32(a, b) }
    }
    #[inline(always)]
    pub(super) fn f32_div(a: Raw32, b: Raw32) -> Raw32 {
        // SAFETY: NEON is enabled.
        unsafe { vdivq_f32(a, b) }
    }
    #[inline(always)]
    pub(super) fn f32_neg(a: Raw32) -> Raw32 {
        // SAFETY: NEON is enabled.
        unsafe { vnegq_f32(a) }
    }
    #[inline(always)]
    pub(super) fn f32_abs(a: Raw32) -> Raw32 {
        // SAFETY: NEON is enabled.
        unsafe { vabsq_f32(a) }
    }
    #[inline(always)]
    pub(super) fn f32_sqrt(a: Raw32) -> Raw32 {
        // SAFETY: NEON is enabled.
        unsafe { vsqrtq_f32(a) }
    }
    #[inline(always)]
    pub(super) fn f32_floor(a: Raw32) -> Raw32 {
        // SAFETY: NEON is enabled.
        unsafe { vrndmq_f32(a) }
    }
    #[inline(always)]
    pub(super) fn f32_min(a: Raw32, b: Raw32) -> Raw32 {
        // SAFETY: NEON is enabled.
        unsafe { vbslq_f32(vcltq_f32(a, b), a, b) }
    }
    #[inline(always)]
    pub(super) fn f32_max(a: Raw32, b: Raw32) -> Raw32 {
        // SAFETY: NEON is enabled.
        unsafe { vbslq_f32(vcgtq_f32(a, b), a, b) }
    }
    #[inline(always)]
    pub(super) fn f32_lt(a: Raw32, b: Raw32) -> RawMask32 {
        // SAFETY: NEON is enabled.
        unsafe { vcltq_f32(a, b) }
    }
    #[inline(always)]
    pub(super) fn f32_le(a: Raw32, b: Raw32) -> RawMask32 {
        // SAFETY: NEON is enabled.
        unsafe { vcleq_f32(a, b) }
    }
    #[inline(always)]
    pub(super) fn f32_gt(a: Raw32, b: Raw32) -> RawMask32 {
        // SAFETY: NEON is enabled.
        unsafe { vcgtq_f32(a, b) }
    }
    #[inline(always)]
    pub(super) fn f32_ge(a: Raw32, b: Raw32) -> RawMask32 {
        // SAFETY: NEON is enabled.
        unsafe { vcgeq_f32(a, b) }
    }
    #[inline(always)]
    pub(super) fn f32_eq(a: Raw32, b: Raw32) -> RawMask32 {
        // SAFETY: NEON is enabled.
        unsafe { vceqq_f32(a, b) }
    }
    #[inline(always)]
    pub(super) fn f32_ne(a: Raw32, b: Raw32) -> RawMask32 {
        m32_not(f32_eq(a, b))
    }
    #[inline(always)]
    pub(super) fn f32_select(m: RawMask32, t: Raw32, f: Raw32) -> Raw32 {
        // SAFETY: NEON is enabled.
        unsafe { vbslq_f32(m, t, f) }
    }
}

// ===========================================================================
// Backend: Scalar fallback (including non-SIMD `wasm32-unknown-unknown`)
// ===========================================================================

#[cfg(not(any(
    all(target_arch = "wasm32", target_feature = "simd128"),
    all(target_arch = "x86_64", target_feature = "sse2"),
    all(target_arch = "aarch64", target_feature = "neon"),
)))]
mod backend {
    use super::{floor_f32_scalar, sqrt_ieee_f32_scalar, sqrt_ieee_f64_scalar};
    use crate::float;

    pub(super) type Raw64 = [f64; 2];
    pub(super) type RawMask64 = [bool; 2];
    pub(super) type Raw32 = [f32; 4];
    pub(super) type RawMask32 = [bool; 4];

    #[inline(always)]
    pub(super) fn m64_from_bools(b: [bool; 2]) -> RawMask64 {
        b
    }
    #[inline(always)]
    pub(super) fn m64_to_bools(m: RawMask64) -> [bool; 2] {
        m
    }
    #[inline(always)]
    pub(super) fn m64_and(a: RawMask64, b: RawMask64) -> RawMask64 {
        [a[0] && b[0], a[1] && b[1]]
    }
    #[inline(always)]
    pub(super) fn m64_or(a: RawMask64, b: RawMask64) -> RawMask64 {
        [a[0] || b[0], a[1] || b[1]]
    }
    #[inline(always)]
    pub(super) fn m64_not(a: RawMask64) -> RawMask64 {
        [!a[0], !a[1]]
    }
    #[inline(always)]
    pub(super) fn m64_any(a: RawMask64) -> bool {
        a[0] || a[1]
    }
    #[inline(always)]
    pub(super) fn m64_all(a: RawMask64) -> bool {
        a[0] && a[1]
    }

    #[inline(always)]
    pub(super) fn f64_splat(v: f64) -> Raw64 {
        [v, v]
    }
    #[inline(always)]
    pub(super) fn f64_new(a: f64, b: f64) -> Raw64 {
        [a, b]
    }
    #[inline(always)]
    pub(super) fn f64_from_array(a: [f64; 2]) -> Raw64 {
        a
    }
    #[inline(always)]
    pub(super) fn f64_to_array(v: Raw64) -> [f64; 2] {
        v
    }
    #[inline(always)]
    pub(super) fn f64_lane(v: Raw64, idx: usize) -> f64 {
        v[idx]
    }
    #[inline(always)]
    pub(super) fn f64_add(a: Raw64, b: Raw64) -> Raw64 {
        [a[0] + b[0], a[1] + b[1]]
    }
    #[inline(always)]
    pub(super) fn f64_sub(a: Raw64, b: Raw64) -> Raw64 {
        [a[0] - b[0], a[1] - b[1]]
    }
    #[inline(always)]
    pub(super) fn f64_mul(a: Raw64, b: Raw64) -> Raw64 {
        [a[0] * b[0], a[1] * b[1]]
    }
    #[inline(always)]
    pub(super) fn f64_div(a: Raw64, b: Raw64) -> Raw64 {
        [a[0] / b[0], a[1] / b[1]]
    }
    #[inline(always)]
    pub(super) fn f64_neg(a: Raw64) -> Raw64 {
        [-a[0], -a[1]]
    }
    #[inline(always)]
    pub(super) fn f64_abs(a: Raw64) -> Raw64 {
        [float::abs(a[0]), float::abs(a[1])]
    }
    #[inline(always)]
    pub(super) fn f64_sqrt(a: Raw64) -> Raw64 {
        [sqrt_ieee_f64_scalar(a[0]), sqrt_ieee_f64_scalar(a[1])]
    }
    #[inline(always)]
    pub(super) fn f64_floor(a: Raw64) -> Raw64 {
        [float::floor(a[0]), float::floor(a[1])]
    }
    #[inline(always)]
    pub(super) fn f64_min(a: Raw64, b: Raw64) -> Raw64 {
        [
            if a[0] < b[0] { a[0] } else { b[0] },
            if a[1] < b[1] { a[1] } else { b[1] },
        ]
    }
    #[inline(always)]
    pub(super) fn f64_max(a: Raw64, b: Raw64) -> Raw64 {
        [
            if a[0] > b[0] { a[0] } else { b[0] },
            if a[1] > b[1] { a[1] } else { b[1] },
        ]
    }
    #[inline(always)]
    pub(super) fn f64_lt(a: Raw64, b: Raw64) -> RawMask64 {
        [a[0] < b[0], a[1] < b[1]]
    }
    #[inline(always)]
    pub(super) fn f64_le(a: Raw64, b: Raw64) -> RawMask64 {
        [a[0] <= b[0], a[1] <= b[1]]
    }
    #[inline(always)]
    pub(super) fn f64_gt(a: Raw64, b: Raw64) -> RawMask64 {
        [a[0] > b[0], a[1] > b[1]]
    }
    #[inline(always)]
    pub(super) fn f64_ge(a: Raw64, b: Raw64) -> RawMask64 {
        [a[0] >= b[0], a[1] >= b[1]]
    }
    #[inline(always)]
    pub(super) fn f64_eq(a: Raw64, b: Raw64) -> RawMask64 {
        [a[0] == b[0], a[1] == b[1]]
    }
    #[inline(always)]
    pub(super) fn f64_ne(a: Raw64, b: Raw64) -> RawMask64 {
        [a[0] != b[0], a[1] != b[1]]
    }
    #[inline(always)]
    pub(super) fn f64_select(m: RawMask64, t: Raw64, f: Raw64) -> Raw64 {
        [
            if m[0] { t[0] } else { f[0] },
            if m[1] { t[1] } else { f[1] },
        ]
    }

    #[inline(always)]
    pub(super) fn m32_from_bools(b: [bool; 4]) -> RawMask32 {
        b
    }
    #[inline(always)]
    pub(super) fn m32_to_bools(m: RawMask32) -> [bool; 4] {
        m
    }
    #[inline(always)]
    pub(super) fn m32_and(a: RawMask32, b: RawMask32) -> RawMask32 {
        [a[0] && b[0], a[1] && b[1], a[2] && b[2], a[3] && b[3]]
    }
    #[inline(always)]
    pub(super) fn m32_or(a: RawMask32, b: RawMask32) -> RawMask32 {
        [a[0] || b[0], a[1] || b[1], a[2] || b[2], a[3] || b[3]]
    }
    #[inline(always)]
    pub(super) fn m32_not(a: RawMask32) -> RawMask32 {
        [!a[0], !a[1], !a[2], !a[3]]
    }
    #[inline(always)]
    pub(super) fn m32_any(a: RawMask32) -> bool {
        a[0] || a[1] || a[2] || a[3]
    }
    #[inline(always)]
    pub(super) fn m32_all(a: RawMask32) -> bool {
        a[0] && a[1] && a[2] && a[3]
    }

    #[inline(always)]
    pub(super) fn f32_splat(v: f32) -> Raw32 {
        [v, v, v, v]
    }
    #[inline(always)]
    pub(super) fn f32_new(a: f32, b: f32, c: f32, d: f32) -> Raw32 {
        [a, b, c, d]
    }
    #[inline(always)]
    pub(super) fn f32_from_array(a: [f32; 4]) -> Raw32 {
        a
    }
    #[inline(always)]
    pub(super) fn f32_to_array(v: Raw32) -> [f32; 4] {
        v
    }
    #[inline(always)]
    pub(super) fn f32_add(a: Raw32, b: Raw32) -> Raw32 {
        [a[0] + b[0], a[1] + b[1], a[2] + b[2], a[3] + b[3]]
    }
    #[inline(always)]
    pub(super) fn f32_sub(a: Raw32, b: Raw32) -> Raw32 {
        [a[0] - b[0], a[1] - b[1], a[2] - b[2], a[3] - b[3]]
    }
    #[inline(always)]
    pub(super) fn f32_mul(a: Raw32, b: Raw32) -> Raw32 {
        [a[0] * b[0], a[1] * b[1], a[2] * b[2], a[3] * b[3]]
    }
    #[inline(always)]
    pub(super) fn f32_div(a: Raw32, b: Raw32) -> Raw32 {
        [a[0] / b[0], a[1] / b[1], a[2] / b[2], a[3] / b[3]]
    }
    #[inline(always)]
    pub(super) fn f32_neg(a: Raw32) -> Raw32 {
        [-a[0], -a[1], -a[2], -a[3]]
    }
    #[inline(always)]
    pub(super) fn f32_abs(a: Raw32) -> Raw32 {
        let mask = !(1u32 << 31);
        [
            f32::from_bits(a[0].to_bits() & mask),
            f32::from_bits(a[1].to_bits() & mask),
            f32::from_bits(a[2].to_bits() & mask),
            f32::from_bits(a[3].to_bits() & mask),
        ]
    }
    #[inline(always)]
    pub(super) fn f32_sqrt(a: Raw32) -> Raw32 {
        [
            sqrt_ieee_f32_scalar(a[0]),
            sqrt_ieee_f32_scalar(a[1]),
            sqrt_ieee_f32_scalar(a[2]),
            sqrt_ieee_f32_scalar(a[3]),
        ]
    }
    #[inline(always)]
    pub(super) fn f32_floor(a: Raw32) -> Raw32 {
        [
            floor_f32_scalar(a[0]),
            floor_f32_scalar(a[1]),
            floor_f32_scalar(a[2]),
            floor_f32_scalar(a[3]),
        ]
    }
    #[inline(always)]
    pub(super) fn f32_min(a: Raw32, b: Raw32) -> Raw32 {
        [
            if a[0] < b[0] { a[0] } else { b[0] },
            if a[1] < b[1] { a[1] } else { b[1] },
            if a[2] < b[2] { a[2] } else { b[2] },
            if a[3] < b[3] { a[3] } else { b[3] },
        ]
    }
    #[inline(always)]
    pub(super) fn f32_max(a: Raw32, b: Raw32) -> Raw32 {
        [
            if a[0] > b[0] { a[0] } else { b[0] },
            if a[1] > b[1] { a[1] } else { b[1] },
            if a[2] > b[2] { a[2] } else { b[2] },
            if a[3] > b[3] { a[3] } else { b[3] },
        ]
    }
    #[inline(always)]
    pub(super) fn f32_lt(a: Raw32, b: Raw32) -> RawMask32 {
        [a[0] < b[0], a[1] < b[1], a[2] < b[2], a[3] < b[3]]
    }
    #[inline(always)]
    pub(super) fn f32_le(a: Raw32, b: Raw32) -> RawMask32 {
        [a[0] <= b[0], a[1] <= b[1], a[2] <= b[2], a[3] <= b[3]]
    }
    #[inline(always)]
    pub(super) fn f32_gt(a: Raw32, b: Raw32) -> RawMask32 {
        [a[0] > b[0], a[1] > b[1], a[2] > b[2], a[3] > b[3]]
    }
    #[inline(always)]
    pub(super) fn f32_ge(a: Raw32, b: Raw32) -> RawMask32 {
        [a[0] >= b[0], a[1] >= b[1], a[2] >= b[2], a[3] >= b[3]]
    }
    #[inline(always)]
    pub(super) fn f32_eq(a: Raw32, b: Raw32) -> RawMask32 {
        [a[0] == b[0], a[1] == b[1], a[2] == b[2], a[3] == b[3]]
    }
    #[inline(always)]
    pub(super) fn f32_ne(a: Raw32, b: Raw32) -> RawMask32 {
        [a[0] != b[0], a[1] != b[1], a[2] != b[2], a[3] != b[3]]
    }
    #[inline(always)]
    pub(super) fn f32_select(m: RawMask32, t: Raw32, f: Raw32) -> Raw32 {
        [
            if m[0] { t[0] } else { f[0] },
            if m[1] { t[1] } else { f[1] },
            if m[2] { t[2] } else { f[2] },
            if m[3] { t[3] } else { f[3] },
        ]
    }
}

// ===========================================================================
// Public portable SIMD types (one definition for all targets)
// ===========================================================================

/// Two IEEE-754 `f64` lanes packed into a 128-bit SIMD register (or a
/// `[f64; 2]` fallback on targets without 128-bit SIMD).
#[derive(Clone, Copy)]
pub struct F64x2(backend::Raw64);

/// Two-lane comparison mask for [`F64x2::select`].
#[derive(Clone, Copy)]
pub struct Mask64x2(backend::RawMask64);

/// Four IEEE-754 `f32` lanes packed into a 128-bit SIMD register (or a
/// `[f32; 4]` fallback on targets without 128-bit SIMD).
#[derive(Clone, Copy)]
pub struct F32x4(backend::Raw32);

/// Four-lane comparison mask for [`F32x4::select`].
#[derive(Clone, Copy)]
pub struct Mask32x4(backend::RawMask32);

impl Mask64x2 {
    /// Builds a mask from two booleans.
    #[inline(always)]
    pub fn from_bools(b: [bool; 2]) -> Self {
        Self(backend::m64_from_bools(b))
    }

    /// Unpacks the mask into two booleans.
    #[inline(always)]
    pub fn to_bools(self) -> [bool; 2] {
        backend::m64_to_bools(self.0)
    }

    /// Whether any lane is true.
    #[inline(always)]
    pub fn any(self) -> bool {
        backend::m64_any(self.0)
    }

    /// Whether every lane is true.
    #[inline(always)]
    pub fn all(self) -> bool {
        backend::m64_all(self.0)
    }
}

impl BitAnd for Mask64x2 {
    type Output = Self;
    #[inline(always)]
    fn bitand(self, rhs: Self) -> Self {
        Self(backend::m64_and(self.0, rhs.0))
    }
}

impl BitOr for Mask64x2 {
    type Output = Self;
    #[inline(always)]
    fn bitor(self, rhs: Self) -> Self {
        Self(backend::m64_or(self.0, rhs.0))
    }
}

impl Not for Mask64x2 {
    type Output = Self;
    #[inline(always)]
    fn not(self) -> Self {
        Self(backend::m64_not(self.0))
    }
}

impl F64x2 {
    /// Number of `f64` lanes in one vector.
    pub const LANES: usize = 2;

    /// Repeats `v` across both lanes.
    #[inline(always)]
    pub fn splat(v: f64) -> Self {
        Self(backend::f64_splat(v))
    }

    /// Builds a vector from lanes `(a, b)`.
    #[inline(always)]
    pub fn new(a: f64, b: f64) -> Self {
        Self(backend::f64_new(a, b))
    }

    /// Builds a vector from `[lane0, lane1]`.
    #[inline(always)]
    pub fn from_array(a: [f64; 2]) -> Self {
        Self(backend::f64_from_array(a))
    }

    /// Unpacks the vector into `[lane0, lane1]`.
    #[inline(always)]
    pub fn to_array(self) -> [f64; 2] {
        backend::f64_to_array(self.0)
    }

    /// Loads two contiguous `f64`s from `src[0..2]`.
    #[inline(always)]
    pub fn load(src: &[f64]) -> Self {
        Self::from_array([src[0], src[1]])
    }

    /// Stores both lanes into `dst[0..2]`.
    #[inline(always)]
    pub fn store(self, dst: &mut [f64]) {
        let a = self.to_array();
        dst[0] = a[0];
        dst[1] = a[1];
    }

    /// Extracts lane `0` or `1`.
    #[inline(always)]
    pub fn lane(self, idx: usize) -> f64 {
        backend::f64_lane(self.0, idx)
    }

    /// Lane-wise exact absolute value.
    #[inline(always)]
    pub fn abs(self) -> Self {
        Self(backend::f64_abs(self.0))
    }

    /// Lane-wise IEEE-754 correctly rounded square root.
    #[inline(always)]
    pub fn sqrt(self) -> Self {
        Self(backend::f64_sqrt(self.0))
    }

    /// Lane-wise IEEE-754 floor, bit-identical to [`crate::float::floor`].
    #[inline(always)]
    pub fn floor(self) -> Self {
        Self(backend::f64_floor(self.0))
    }

    /// Lane-wise `if self < other { self } else { other }`.
    #[inline(always)]
    pub fn min(self, other: Self) -> Self {
        Self(backend::f64_min(self.0, other.0))
    }

    /// Lane-wise `if self > other { self } else { other }`.
    #[inline(always)]
    pub fn max(self, other: Self) -> Self {
        Self(backend::f64_max(self.0, other.0))
    }

    /// Clamps each lane to `[lo, hi]` (`lo <= hi`).
    #[inline(always)]
    pub fn clamp(self, lo: Self, hi: Self) -> Self {
        Self::select(self.lt(lo), lo, Self::select(self.gt(hi), hi, self))
    }

    /// Lane-wise `<`.
    #[inline(always)]
    pub fn lt(self, other: Self) -> Mask64x2 {
        Mask64x2(backend::f64_lt(self.0, other.0))
    }

    /// Lane-wise `<=`.
    #[inline(always)]
    pub fn le(self, other: Self) -> Mask64x2 {
        Mask64x2(backend::f64_le(self.0, other.0))
    }

    /// Lane-wise `>`.
    #[inline(always)]
    pub fn gt(self, other: Self) -> Mask64x2 {
        Mask64x2(backend::f64_gt(self.0, other.0))
    }

    /// Lane-wise `>=`.
    #[inline(always)]
    pub fn ge(self, other: Self) -> Mask64x2 {
        Mask64x2(backend::f64_ge(self.0, other.0))
    }

    /// Lane-wise `==`.
    #[inline(always)]
    pub fn eq(self, other: Self) -> Mask64x2 {
        Mask64x2(backend::f64_eq(self.0, other.0))
    }

    /// Lane-wise `!=`.
    #[inline(always)]
    pub fn ne(self, other: Self) -> Mask64x2 {
        Mask64x2(backend::f64_ne(self.0, other.0))
    }

    /// Selects lanes from `if_true` where `mask` is true, else `if_false`.
    #[inline(always)]
    pub fn select(mask: Mask64x2, if_true: Self, if_false: Self) -> Self {
        Self(backend::f64_select(mask.0, if_true.0, if_false.0))
    }
}

impl Mask32x4 {
    /// Builds a mask from four booleans.
    #[inline(always)]
    pub fn from_bools(b: [bool; 4]) -> Self {
        Self(backend::m32_from_bools(b))
    }

    /// Unpacks the mask into four booleans.
    #[inline(always)]
    pub fn to_bools(self) -> [bool; 4] {
        backend::m32_to_bools(self.0)
    }

    /// Whether any lane is true.
    #[inline(always)]
    pub fn any(self) -> bool {
        backend::m32_any(self.0)
    }

    /// Whether every lane is true.
    #[inline(always)]
    pub fn all(self) -> bool {
        backend::m32_all(self.0)
    }
}

impl BitAnd for Mask32x4 {
    type Output = Self;
    #[inline(always)]
    fn bitand(self, rhs: Self) -> Self {
        Self(backend::m32_and(self.0, rhs.0))
    }
}

impl BitOr for Mask32x4 {
    type Output = Self;
    #[inline(always)]
    fn bitor(self, rhs: Self) -> Self {
        Self(backend::m32_or(self.0, rhs.0))
    }
}

impl Not for Mask32x4 {
    type Output = Self;
    #[inline(always)]
    fn not(self) -> Self {
        Self(backend::m32_not(self.0))
    }
}

impl F32x4 {
    /// Number of `f32` lanes in one vector.
    pub const LANES: usize = 4;

    /// Repeats `v` across all four lanes.
    #[inline(always)]
    pub fn splat(v: f32) -> Self {
        Self(backend::f32_splat(v))
    }

    /// Builds a vector from lanes `(a, b, c, d)`.
    #[inline(always)]
    pub fn new(a: f32, b: f32, c: f32, d: f32) -> Self {
        Self(backend::f32_new(a, b, c, d))
    }

    /// Builds a vector from `[l0, l1, l2, l3]`.
    #[inline(always)]
    pub fn from_array(a: [f32; 4]) -> Self {
        Self(backend::f32_from_array(a))
    }

    /// Unpacks the vector into `[l0, l1, l2, l3]`.
    #[inline(always)]
    pub fn to_array(self) -> [f32; 4] {
        backend::f32_to_array(self.0)
    }

    /// Loads four contiguous `f32`s from `src[0..4]`.
    #[inline(always)]
    pub fn load(src: &[f32]) -> Self {
        Self::from_array([src[0], src[1], src[2], src[3]])
    }

    /// Stores all four lanes into `dst[0..4]`.
    #[inline(always)]
    pub fn store(self, dst: &mut [f32]) {
        let a = self.to_array();
        dst[0] = a[0];
        dst[1] = a[1];
        dst[2] = a[2];
        dst[3] = a[3];
    }

    /// Extracts lane `idx` (`0..4`).
    #[inline(always)]
    pub fn lane(self, idx: usize) -> f32 {
        self.to_array()[idx]
    }

    /// Lane-wise exact absolute value.
    #[inline(always)]
    pub fn abs(self) -> Self {
        Self(backend::f32_abs(self.0))
    }

    /// Lane-wise IEEE-754 correctly rounded square root.
    #[inline(always)]
    pub fn sqrt(self) -> Self {
        Self(backend::f32_sqrt(self.0))
    }

    /// Lane-wise IEEE-754 floor.
    #[inline(always)]
    pub fn floor(self) -> Self {
        Self(backend::f32_floor(self.0))
    }

    /// Lane-wise `if self < other { self } else { other }`.
    #[inline(always)]
    pub fn min(self, other: Self) -> Self {
        Self(backend::f32_min(self.0, other.0))
    }

    /// Lane-wise `if self > other { self } else { other }`.
    #[inline(always)]
    pub fn max(self, other: Self) -> Self {
        Self(backend::f32_max(self.0, other.0))
    }

    /// Clamps each lane to `[lo, hi]` (`lo <= hi`).
    #[inline(always)]
    pub fn clamp(self, lo: Self, hi: Self) -> Self {
        Self::select(self.lt(lo), lo, Self::select(self.gt(hi), hi, self))
    }

    /// Lane-wise `<`.
    #[inline(always)]
    pub fn lt(self, other: Self) -> Mask32x4 {
        Mask32x4(backend::f32_lt(self.0, other.0))
    }

    /// Lane-wise `<=`.
    #[inline(always)]
    pub fn le(self, other: Self) -> Mask32x4 {
        Mask32x4(backend::f32_le(self.0, other.0))
    }

    /// Lane-wise `>`.
    #[inline(always)]
    pub fn gt(self, other: Self) -> Mask32x4 {
        Mask32x4(backend::f32_gt(self.0, other.0))
    }

    /// Lane-wise `>=`.
    #[inline(always)]
    pub fn ge(self, other: Self) -> Mask32x4 {
        Mask32x4(backend::f32_ge(self.0, other.0))
    }

    /// Lane-wise `==`.
    #[inline(always)]
    pub fn eq(self, other: Self) -> Mask32x4 {
        Mask32x4(backend::f32_eq(self.0, other.0))
    }

    /// Lane-wise `!=`.
    #[inline(always)]
    pub fn ne(self, other: Self) -> Mask32x4 {
        Mask32x4(backend::f32_ne(self.0, other.0))
    }

    /// Selects lanes from `if_true` where `mask` is true, else `if_false`.
    #[inline(always)]
    pub fn select(mask: Mask32x4, if_true: Self, if_false: Self) -> Self {
        Self(backend::f32_select(mask.0, if_true.0, if_false.0))
    }
}

impl Add for F64x2 {
    type Output = Self;
    #[inline(always)]
    fn add(self, rhs: Self) -> Self {
        Self(backend::f64_add(self.0, rhs.0))
    }
}
impl Sub for F64x2 {
    type Output = Self;
    #[inline(always)]
    fn sub(self, rhs: Self) -> Self {
        Self(backend::f64_sub(self.0, rhs.0))
    }
}
impl Mul for F64x2 {
    type Output = Self;
    #[inline(always)]
    fn mul(self, rhs: Self) -> Self {
        Self(backend::f64_mul(self.0, rhs.0))
    }
}
impl Div for F64x2 {
    type Output = Self;
    #[inline(always)]
    fn div(self, rhs: Self) -> Self {
        Self(backend::f64_div(self.0, rhs.0))
    }
}
impl Neg for F64x2 {
    type Output = Self;
    #[inline(always)]
    fn neg(self) -> Self {
        Self(backend::f64_neg(self.0))
    }
}
impl AddAssign for F64x2 {
    #[inline(always)]
    fn add_assign(&mut self, rhs: Self) {
        *self = *self + rhs;
    }
}
impl SubAssign for F64x2 {
    #[inline(always)]
    fn sub_assign(&mut self, rhs: Self) {
        *self = *self - rhs;
    }
}
impl MulAssign for F64x2 {
    #[inline(always)]
    fn mul_assign(&mut self, rhs: Self) {
        *self = *self * rhs;
    }
}
impl DivAssign for F64x2 {
    #[inline(always)]
    fn div_assign(&mut self, rhs: Self) {
        *self = *self / rhs;
    }
}

impl Add for F32x4 {
    type Output = Self;
    #[inline(always)]
    fn add(self, rhs: Self) -> Self {
        Self(backend::f32_add(self.0, rhs.0))
    }
}
impl Sub for F32x4 {
    type Output = Self;
    #[inline(always)]
    fn sub(self, rhs: Self) -> Self {
        Self(backend::f32_sub(self.0, rhs.0))
    }
}
impl Mul for F32x4 {
    type Output = Self;
    #[inline(always)]
    fn mul(self, rhs: Self) -> Self {
        Self(backend::f32_mul(self.0, rhs.0))
    }
}
impl Div for F32x4 {
    type Output = Self;
    #[inline(always)]
    fn div(self, rhs: Self) -> Self {
        Self(backend::f32_div(self.0, rhs.0))
    }
}
impl Neg for F32x4 {
    type Output = Self;
    #[inline(always)]
    fn neg(self) -> Self {
        Self(backend::f32_neg(self.0))
    }
}
impl AddAssign for F32x4 {
    #[inline(always)]
    fn add_assign(&mut self, rhs: Self) {
        *self = *self + rhs;
    }
}
impl SubAssign for F32x4 {
    #[inline(always)]
    fn sub_assign(&mut self, rhs: Self) {
        *self = *self - rhs;
    }
}
impl MulAssign for F32x4 {
    #[inline(always)]
    fn mul_assign(&mut self, rhs: Self) {
        *self = *self * rhs;
    }
}
impl DivAssign for F32x4 {
    #[inline(always)]
    fn div_assign(&mut self, rhs: Self) {
        *self = *self / rhs;
    }
}

impl core::fmt::Debug for F64x2 {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_tuple("F64x2").field(&self.to_array()).finish()
    }
}
impl PartialEq for F64x2 {
    fn eq(&self, other: &Self) -> bool {
        self.to_array() == other.to_array()
    }
}
impl Default for F64x2 {
    fn default() -> Self {
        Self::splat(0.0)
    }
}
impl core::fmt::Debug for Mask64x2 {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_tuple("Mask64x2").field(&self.to_bools()).finish()
    }
}
impl PartialEq for Mask64x2 {
    fn eq(&self, other: &Self) -> bool {
        self.to_bools() == other.to_bools()
    }
}
impl core::fmt::Debug for F32x4 {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_tuple("F32x4").field(&self.to_array()).finish()
    }
}
impl PartialEq for F32x4 {
    fn eq(&self, other: &Self) -> bool {
        self.to_array() == other.to_array()
    }
}
impl Default for F32x4 {
    fn default() -> Self {
        Self::splat(0.0)
    }
}
impl core::fmt::Debug for Mask32x4 {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_tuple("Mask32x4").field(&self.to_bools()).finish()
    }
}
impl PartialEq for Mask32x4 {
    fn eq(&self, other: &Self) -> bool {
        self.to_bools() == other.to_bools()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::float;

    /// Deterministic xorshift64* PRNG for seeded SIMD-vs-scalar verification.
    struct Seed(u64);

    impl Seed {
        fn next_u64(&mut self) -> u64 {
            self.0 ^= self.0 >> 12;
            self.0 ^= self.0 << 25;
            self.0 ^= self.0 >> 27;
            self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
        }

        fn next_f64(&mut self) -> f64 {
            let u = (self.next_u64() >> 11) as f64 * (1.0 / ((1u64 << 53) as f64));
            (u * 2.0 - 1.0) * 1000.0
        }

        fn next_f32(&mut self) -> f32 {
            let u = (self.next_u64() >> 40) as f32 * (1.0 / ((1u32 << 24) as f32));
            (u * 2.0 - 1.0) * 1000.0
        }
    }

    fn assert_f64_bits(a: f64, b: f64, label: &str) {
        if a.is_nan() && b.is_nan() {
            return;
        }
        assert_eq!(
            a.to_bits(),
            b.to_bits(),
            "{label}: {a:?} (0x{:016x}) != {b:?} (0x{:016x})",
            a.to_bits(),
            b.to_bits()
        );
    }

    fn assert_f32_bits(a: f32, b: f32, label: &str) {
        if a.is_nan() && b.is_nan() {
            return;
        }
        assert_eq!(
            a.to_bits(),
            b.to_bits(),
            "{label}: {a:?} (0x{:08x}) != {b:?} (0x{:08x})",
            a.to_bits(),
            b.to_bits()
        );
    }

    /// Verifies every `F64x2` arithmetic, rounding, comparison, clamp and
    /// selection operation matches IEEE-754 scalar arithmetic to 0 ulp across
    /// 10 000 seeded pairs and special boundary values (`±0.0`, `±inf`, `NaN`,
    /// subnormals, and `±2^52`).
    #[test]
    fn f64x2_operations_match_scalar_bit_for_bit() {
        let mut rng = Seed(0x51a0_f642);
        let specials = [
            0.0,
            -0.0,
            1.0,
            -1.0,
            0.5,
            -0.5,
            -2.1,
            2.9,
            -3.0,
            3.0,
            f64::from_bits(1),
            f64::MIN_POSITIVE,
            4_503_599_627_370_495.0,
            4_503_599_627_370_496.0,
            -4_503_599_627_370_495.0,
            -4_503_599_627_370_496.0,
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::NAN,
        ];
        for i in 0..10_000usize {
            let a = if i < specials.len() {
                [specials[i], specials[(i * 7 + 3) % specials.len()]]
            } else {
                [rng.next_f64(), rng.next_f64()]
            };
            let b = if i < specials.len() {
                [
                    specials[(i * 3 + 1) % specials.len()],
                    specials[(i * 5 + 2) % specials.len()],
                ]
            } else {
                [rng.next_f64(), rng.next_f64()]
            };
            let va = F64x2::from_array(a);
            let vb = F64x2::from_array(b);
            let mut buf = [0.0; 2];
            F64x2::load(&a).store(&mut buf);
            assert_f64_bits(buf[0], a[0], "load/store0");
            assert_f64_bits(buf[1], a[1], "load/store1");
            assert_f64_bits(va.lane(0), a[0], "lane0");
            assert_f64_bits(va.lane(1), a[1], "lane1");

            for l in 0..2 {
                assert_f64_bits((va + vb).to_array()[l], a[l] + b[l], "add");
                assert_f64_bits((va - vb).to_array()[l], a[l] - b[l], "sub");
                assert_f64_bits((va * vb).to_array()[l], a[l] * b[l], "mul");
                assert_f64_bits((va / vb).to_array()[l], a[l] / b[l], "div");
                assert_f64_bits((-va).to_array()[l], -a[l], "neg");
                assert_f64_bits(va.abs().to_array()[l], float::abs(a[l]), "abs");
                assert_f64_bits(va.sqrt().to_array()[l], sqrt_f64(a[l]), "sqrt");
                assert_f64_bits(va.floor().to_array()[l], float::floor(a[l]), "floor");
                let min_s = if a[l] < b[l] { a[l] } else { b[l] };
                let max_s = if a[l] > b[l] { a[l] } else { b[l] };
                assert_f64_bits(va.min(vb).to_array()[l], min_s, "min");
                assert_f64_bits(va.max(vb).to_array()[l], max_s, "max");
            }
            let mut acc = va;
            acc += vb;
            acc -= vb;
            acc *= F64x2::splat(2.0);
            acc /= F64x2::splat(2.0);
            for l in 0..2 {
                let s = ((a[l] + b[l]) - b[l]) * 2.0 / 2.0;
                assert_f64_bits(acc.to_array()[l], s, "assign ops");
            }
            assert_eq!(va.lt(vb).to_bools(), [a[0] < b[0], a[1] < b[1]]);
            assert_eq!(va.le(vb).to_bools(), [a[0] <= b[0], a[1] <= b[1]]);
            assert_eq!(va.gt(vb).to_bools(), [a[0] > b[0], a[1] > b[1]]);
            assert_eq!(va.ge(vb).to_bools(), [a[0] >= b[0], a[1] >= b[1]]);
            assert_eq!(va.eq(vb).to_bools(), [a[0] == b[0], a[1] == b[1]]);
            assert_eq!(va.ne(vb).to_bools(), [a[0] != b[0], a[1] != b[1]]);

            let lo = F64x2::splat(-5.0);
            let hi = F64x2::splat(5.0);
            let clamped = va.clamp(lo, hi).to_array();
            for l in 0..2 {
                let c = a[l].clamp(-5.0, 5.0);
                assert_f64_bits(clamped[l], c, "clamp");
            }
        }
    }

    /// Verifies `Mask64x2` and `Mask32x4` boolean conversions, logical
    /// combinators (`&`, `|`, `!`), `any`, `all` and lane selection match
    /// lane-wise booleans for all bit patterns.
    #[test]
    fn masks_and_select_match_boolean_logic() {
        for m0 in [false, true] {
            for m1 in [false, true] {
                let m = Mask64x2::from_bools([m0, m1]);
                assert_eq!(m.to_bools(), [m0, m1]);
                assert_eq!(m.any(), m0 || m1);
                assert_eq!(m.all(), m0 && m1);
                assert_eq!((!m).to_bools(), [!m0, !m1]);
                let other = Mask64x2::from_bools([true, false]);
                assert_eq!((m & other).to_bools(), [m0, false]);
                assert_eq!((m | other).to_bools(), [true, m1]);
                let sel = F64x2::select(m, F64x2::new(1.0, 2.0), F64x2::new(3.0, 4.0)).to_array();
                assert_eq!(
                    sel,
                    [if m0 { 1.0 } else { 3.0 }, if m1 { 2.0 } else { 4.0 }]
                );
            }
        }
        for bits in 0u8..16 {
            let b = [
                (bits & 1) != 0,
                (bits & 2) != 0,
                (bits & 4) != 0,
                (bits & 8) != 0,
            ];
            let m = Mask32x4::from_bools(b);
            assert_eq!(m.to_bools(), b);
            assert_eq!(m.any(), b.iter().any(|&x| x));
            assert_eq!(m.all(), b.iter().all(|&x| x));
            assert_eq!((!m).to_bools(), [!b[0], !b[1], !b[2], !b[3]]);
            let alt = Mask32x4::from_bools([true, false, true, false]);
            assert_eq!((m & alt).to_bools(), [b[0], false, b[2], false]);
            assert_eq!((m | alt).to_bools(), [true, b[1], true, b[3]]);
            let sel = F32x4::select(
                m,
                F32x4::new(1.0, 2.0, 3.0, 4.0),
                F32x4::new(5.0, 6.0, 7.0, 8.0),
            )
            .to_array();
            for l in 0..4 {
                assert_eq!(sel[l], if b[l] { (l + 1) as f32 } else { (l + 5) as f32 });
            }
        }
    }

    /// Verifies every `F32x4` arithmetic, rounding, comparison and clamp
    /// operation matches scalar IEEE-754 `f32` to 0 ulp across 10 000 seeded
    /// 4-tuples and special edge values.
    #[test]
    fn f32x4_operations_match_scalar_bit_for_bit() {
        let mut rng = Seed(0x51a0_f324);
        let specials = [
            0.0f32,
            -0.0,
            1.0,
            -1.0,
            -2.1,
            2.9,
            f32::from_bits(1),
            f32::MIN_POSITIVE,
            8_388_607.0,
            8_388_608.0,
            -8_388_607.0,
            -8_388_608.0,
            f32::INFINITY,
            f32::NEG_INFINITY,
            f32::NAN,
        ];
        for i in 0..10_000usize {
            let a = if i < specials.len() {
                [
                    specials[i],
                    specials[(i + 3) % specials.len()],
                    specials[(i + 7) % specials.len()],
                    specials[(i + 11) % specials.len()],
                ]
            } else {
                [
                    rng.next_f32(),
                    rng.next_f32(),
                    rng.next_f32(),
                    rng.next_f32(),
                ]
            };
            let b = [
                rng.next_f32(),
                rng.next_f32(),
                rng.next_f32(),
                rng.next_f32(),
            ];
            let va = F32x4::from_array(a);
            let vb = F32x4::from_array(b);
            let mut buf = [0.0f32; 4];
            F32x4::load(&a).store(&mut buf);
            for l in 0..4 {
                assert_f32_bits(buf[l], a[l], "f32 load/store");
                assert_f32_bits(va.lane(l), a[l], "f32 lane");
                assert_f32_bits((va + vb).to_array()[l], a[l] + b[l], "f32 add");
                assert_f32_bits((va - vb).to_array()[l], a[l] - b[l], "f32 sub");
                assert_f32_bits((va * vb).to_array()[l], a[l] * b[l], "f32 mul");
                assert_f32_bits((va / vb).to_array()[l], a[l] / b[l], "f32 div");
                assert_f32_bits((-va).to_array()[l], -a[l], "f32 neg");
                assert_f32_bits(
                    va.abs().to_array()[l],
                    f32::from_bits(a[l].to_bits() & !(1u32 << 31)),
                    "f32 abs",
                );
                assert_f32_bits(
                    va.sqrt().to_array()[l],
                    sqrt_ieee_f32_scalar(a[l]),
                    "f32 sqrt",
                );
                assert_f32_bits(va.floor().to_array()[l], a[l].floor(), "f32 floor");
                let min_s = if a[l] < b[l] { a[l] } else { b[l] };
                let max_s = if a[l] > b[l] { a[l] } else { b[l] };
                assert_f32_bits(va.min(vb).to_array()[l], min_s, "f32 min");
                assert_f32_bits(va.max(vb).to_array()[l], max_s, "f32 max");
            }
            assert_eq!(
                va.lt(vb).to_bools(),
                [a[0] < b[0], a[1] < b[1], a[2] < b[2], a[3] < b[3]]
            );
            assert_eq!(
                va.le(vb).to_bools(),
                [a[0] <= b[0], a[1] <= b[1], a[2] <= b[2], a[3] <= b[3]]
            );
            assert_eq!(
                va.gt(vb).to_bools(),
                [a[0] > b[0], a[1] > b[1], a[2] > b[2], a[3] > b[3]]
            );
            assert_eq!(
                va.ge(vb).to_bools(),
                [a[0] >= b[0], a[1] >= b[1], a[2] >= b[2], a[3] >= b[3]]
            );
            assert_eq!(
                va.eq(vb).to_bools(),
                [a[0] == b[0], a[1] == b[1], a[2] == b[2], a[3] == b[3]]
            );
            assert_eq!(
                va.ne(vb).to_bools(),
                [a[0] != b[0], a[1] != b[1], a[2] != b[2], a[3] != b[3]]
            );
        }
    }

    /// Verifies the pure-Rust scalar fallbacks `sqrt_ieee_f64_scalar` and
    /// `sqrt_ieee_f32_scalar` match hardware IEEE-754 square root to 0 ulp
    /// across subnormals, boundary powers of two, specials and 10 000 random
    /// inputs so non-SIMD WASM builds stay bit-identical to SIMD builds.
    #[test]
    fn pure_rust_ieee_sqrt_matches_hardware_to_zero_ulp() {
        let mut rng = Seed(0x5047_cafe);
        for x in [
            0.0f64,
            -0.0,
            -1.0,
            f64::NAN,
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::from_bits(1),
            f64::from_bits(2),
            f64::MIN_POSITIVE,
            f64::MIN_POSITIVE / 3.0,
            f64::MAX,
            0.25,
            1.0,
            2.0,
            3.0,
            4.0,
            f64::from_bits(0x3ff0_0000_0000_0001),
            f64::from_bits(0x3fef_ffff_ffff_ffff),
            f64::from_bits(0x3fff_ffff_ffff_ffff),
            f64::from_bits(0x400f_ffff_ffff_ffff),
            f64::from_bits(0x400f_ffff_ffff_fffe),
            f64::from_bits(0x7fef_ffff_ffff_ffff),
        ] {
            assert_f64_bits(sqrt_ieee_f64_scalar(x), x.sqrt(), "f64 special sqrt");
        }
        for fx in [
            0.0f32,
            -0.0,
            -1.0,
            f32::NAN,
            f32::INFINITY,
            f32::NEG_INFINITY,
            f32::from_bits(1),
            f32::MIN_POSITIVE,
            f32::from_bits(0x3fff_ffff),
            f32::from_bits(0x407f_ffff),
            f32::from_bits(0x407f_fffe),
            f32::MAX,
        ] {
            assert_f32_bits(sqrt_ieee_f32_scalar(fx), fx.sqrt(), "f32 special sqrt");
        }
        for _ in 0..10_000 {
            let bits = rng.next_u64() & !(1u64 << 63);
            let x = f64::from_bits(bits);
            assert_f64_bits(sqrt_ieee_f64_scalar(x), x.sqrt(), "f64 random sqrt");
            let fbits = (rng.next_u64() as u32) & !(1u32 << 31);
            let fx = f32::from_bits(fbits);
            assert_f32_bits(sqrt_ieee_f32_scalar(fx), fx.sqrt(), "f32 random sqrt");
        }
    }
}
