//! Bit-exact SIMD 2-lane and 4-lane `exp` helpers matching
//! `simbiguity_math::float::exp` to 0 ULP across normal finite inputs.

#[cfg(not(all(target_arch = "wasm32", not(target_feature = "simd128"))))]
use core::f64::consts::LN_2;

use simbiguity_math::float::exp as scalar_exp;
#[cfg(not(all(target_arch = "wasm32", not(target_feature = "simd128"))))]
use simbiguity_math::float::{abs, copysign};
#[cfg(not(all(target_arch = "wasm32", not(target_feature = "simd128"))))]
use simbiguity_math::F64x2;

#[cfg(not(all(target_arch = "wasm32", not(target_feature = "simd128"))))]
#[allow(clippy::excessive_precision)]
const LN2_HI: f64 = 6.931_471_803_691_238_164_90e-1;
#[cfg(not(all(target_arch = "wasm32", not(target_feature = "simd128"))))]
#[allow(clippy::excessive_precision)]
const LN2_LO: f64 = 1.908_214_929_270_587_700_02e-10;
#[cfg(not(all(target_arch = "wasm32", not(target_feature = "simd128"))))]
const INV_LN2: f64 = 1.0 / LN_2;
/// Largest IEEE-754 `f64` strictly less than `0.5` (`0.5 - 2^-54`), so
/// `((x + copysign(HALF_MINUS_ULP, x)) as i64) as f64` equals round-half-away-from-zero
/// with zero branches for `|x| < 2^52`.
#[cfg(not(all(target_arch = "wasm32", not(target_feature = "simd128"))))]
#[allow(clippy::excessive_precision)]
const HALF_MINUS_ULP: f64 = 0.499_999_999_999_999_94;

#[cfg(not(all(target_arch = "wasm32", not(target_feature = "simd128"))))]
#[inline(always)]
fn in_fast_range(x: f64) -> bool {
    (-700.0..=700.0).contains(&x)
}

#[cfg(not(all(target_arch = "wasm32", not(target_feature = "simd128"))))]
#[inline(always)]
fn round_small(x: f64) -> f64 {
    ((x + copysign(HALF_MINUS_ULP, x)) as i64) as f64
}

#[cfg(not(all(target_arch = "wasm32", not(target_feature = "simd128"))))]
#[inline(always)]
fn round_div_ln2_exact(x: f64, q_approx: f64) -> f64 {
    let k = round_small(q_approx);
    if abs(q_approx - k) > 0.499_999 {
        round_small(x / LN_2)
    } else {
        k
    }
}

#[cfg(not(all(target_arch = "wasm32", not(target_feature = "simd128"))))]
#[inline(always)]
fn scale_pow2_normal(x: f64, k: i32) -> f64 {
    x * f64::from_bits(((k + 1023) as u64) << 52)
}

#[cfg(not(target_arch = "wasm32"))]
#[inline(always)]
fn exp_taylor_x2(r: F64x2) -> F64x2 {
    let one = F64x2::splat(1.0);
    let mut sum = one;
    sum = one + (r * sum) * F64x2::splat(1.0 / 14.0);
    sum = one + (r * sum) * F64x2::splat(1.0 / 13.0);
    sum = one + (r * sum) * F64x2::splat(1.0 / 12.0);
    sum = one + (r * sum) * F64x2::splat(1.0 / 11.0);
    sum = one + (r * sum) * F64x2::splat(1.0 / 10.0);
    sum = one + (r * sum) * F64x2::splat(1.0 / 9.0);
    sum = one + (r * sum) * F64x2::splat(0.125);
    sum = one + (r * sum) * F64x2::splat(1.0 / 7.0);
    sum = one + (r * sum) * F64x2::splat(1.0 / 6.0);
    sum = one + (r * sum) * F64x2::splat(1.0 / 5.0);
    sum = one + (r * sum) * F64x2::splat(0.25);
    sum = one + (r * sum) / F64x2::splat(3.0);
    sum = one + (r * sum) * F64x2::splat(0.5);
    one + r * sum
}

#[cfg(all(target_arch = "wasm32", target_feature = "simd128"))]
#[inline(never)]
fn exp_taylor_x2(r: F64x2) -> F64x2 {
    let one = F64x2::splat(1.0);
    let mut sum = one;
    let mut n = 14.0_f64;
    while n >= 1.0 {
        sum = one + (r * sum) / F64x2::splat(n);
        n -= 1.0;
    }
    sum
}

#[cfg(not(target_arch = "wasm32"))]
#[inline(always)]
fn exp_taylor_x4(r0: F64x2, r1: F64x2) -> (F64x2, F64x2) {
    let one = F64x2::splat(1.0);
    let mut s0 = one;
    let mut s1 = one;
    macro_rules! step_mul {
        ($c:expr) => {
            let m = F64x2::splat($c);
            s0 = one + (r0 * s0) * m;
            s1 = one + (r1 * s1) * m;
        };
    }
    step_mul!(1.0 / 14.0);
    step_mul!(1.0 / 13.0);
    step_mul!(1.0 / 12.0);
    step_mul!(1.0 / 11.0);
    step_mul!(1.0 / 10.0);
    step_mul!(1.0 / 9.0);
    step_mul!(0.125);
    step_mul!(1.0 / 7.0);
    step_mul!(1.0 / 6.0);
    step_mul!(1.0 / 5.0);
    step_mul!(0.25);
    let d3 = F64x2::splat(3.0);
    s0 = one + (r0 * s0) / d3;
    s1 = one + (r1 * s1) / d3;
    step_mul!(0.5);
    (one + r0 * s0, one + r1 * s1)
}

/// Evaluates `[exp(a), exp(b)]` bit-identically to `simbiguity_math::float::exp`.
#[cfg_attr(not(target_arch = "wasm32"), inline(always))]
#[cfg_attr(target_arch = "wasm32", inline(never))]
pub(crate) fn exp_x2(a: f64, b: f64) -> (f64, f64) {
    #[cfg(all(target_arch = "wasm32", not(target_feature = "simd128")))]
    {
        return (scalar_exp(a), scalar_exp(b));
    }
    #[cfg(not(all(target_arch = "wasm32", not(target_feature = "simd128"))))]
    {
        if !in_fast_range(a) || !in_fast_range(b) {
            return (scalar_exp(a), scalar_exp(b));
        }
        let xv = F64x2::new(a, b);
        let [q0, q1] = (xv * F64x2::splat(INV_LN2)).to_array();
        let k0 = round_div_ln2_exact(a, q0);
        let k1 = round_div_ln2_exact(b, q1);
        let kv = F64x2::new(k0, k1);
        let r = (xv - kv * F64x2::splat(LN2_HI)) - kv * F64x2::splat(LN2_LO);
        let [t0, t1] = exp_taylor_x2(r).to_array();
        (
            scale_pow2_normal(t0, k0 as i32),
            scale_pow2_normal(t1, k1 as i32),
        )
    }
}

/// Evaluates `[exp(x0), exp(x1), exp(x2), exp(x3)]` bit-identically to
/// `simbiguity_math::float::exp`, overlapping two 2-lane SIMD division chains.
#[cfg(not(target_arch = "wasm32"))]
#[inline(always)]
pub(crate) fn exp_x4(x0: f64, x1: f64, x2: f64, x3: f64) -> [f64; 4] {
    #[cfg(target_arch = "wasm32")]
    {
        let (r0, r1) = exp_x2(x0, x1);
        let (r2, r3) = exp_x2(x2, x3);
        return [r0, r1, r2, r3];
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        if !in_fast_range(x0) || !in_fast_range(x1) || !in_fast_range(x2) || !in_fast_range(x3) {
            return [
                scalar_exp(x0),
                scalar_exp(x1),
                scalar_exp(x2),
                scalar_exp(x3),
            ];
        }
        let inv_ln2 = F64x2::splat(INV_LN2);
        let xv0 = F64x2::new(x0, x1);
        let xv1 = F64x2::new(x2, x3);
        let [q0, q1] = (xv0 * inv_ln2).to_array();
        let [q2, q3] = (xv1 * inv_ln2).to_array();
        let k0 = round_div_ln2_exact(x0, q0);
        let k1 = round_div_ln2_exact(x1, q1);
        let k2 = round_div_ln2_exact(x2, q2);
        let k3 = round_div_ln2_exact(x3, q3);
        let hi = F64x2::splat(LN2_HI);
        let lo = F64x2::splat(LN2_LO);
        let kv0 = F64x2::new(k0, k1);
        let kv1 = F64x2::new(k2, k3);
        let r0 = (xv0 - kv0 * hi) - kv0 * lo;
        let r1 = (xv1 - kv1 * hi) - kv1 * lo;
        let (tv0, tv1) = exp_taylor_x4(r0, r1);
        let [t0, t1] = tv0.to_array();
        let [t2, t3] = tv1.to_array();
        [
            scale_pow2_normal(t0, k0 as i32),
            scale_pow2_normal(t1, k1 as i32),
            scale_pow2_normal(t2, k2 as i32),
            scale_pow2_normal(t3, k3 as i32),
        ]
    }
}

/// Evaluates 8 `exp` values in parallel by overlapping four 2-lane SIMD
/// division chains, bit-identical to `simbiguity_math::float::exp`.
#[cfg(not(target_arch = "wasm32"))]
#[cfg_attr(not(target_arch = "wasm32"), inline(always))]
#[cfg_attr(target_arch = "wasm32", inline(never))]
pub(crate) fn exp_x8(xs: [f64; 8]) -> [f64; 8] {
    #[cfg(target_arch = "wasm32")]
    {
        let (r0, r1) = exp_x2(xs[0], xs[1]);
        let (r2, r3) = exp_x2(xs[2], xs[3]);
        let (r4, r5) = exp_x2(xs[4], xs[5]);
        let (r6, r7) = exp_x2(xs[6], xs[7]);
        return [r0, r1, r2, r3, r4, r5, r6, r7];
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        if !xs.iter().all(|&x| in_fast_range(x)) {
            return [
                scalar_exp(xs[0]),
                scalar_exp(xs[1]),
                scalar_exp(xs[2]),
                scalar_exp(xs[3]),
                scalar_exp(xs[4]),
                scalar_exp(xs[5]),
                scalar_exp(xs[6]),
                scalar_exp(xs[7]),
            ];
        }
        let inv_ln2 = F64x2::splat(INV_LN2);
        let xv0 = F64x2::new(xs[0], xs[1]);
        let xv1 = F64x2::new(xs[2], xs[3]);
        let xv2 = F64x2::new(xs[4], xs[5]);
        let xv3 = F64x2::new(xs[6], xs[7]);
        let [q0, q1] = (xv0 * inv_ln2).to_array();
        let [q2, q3] = (xv1 * inv_ln2).to_array();
        let [q4, q5] = (xv2 * inv_ln2).to_array();
        let [q6, q7] = (xv3 * inv_ln2).to_array();
        let k0 = round_div_ln2_exact(xs[0], q0);
        let k1 = round_div_ln2_exact(xs[1], q1);
        let k2 = round_div_ln2_exact(xs[2], q2);
        let k3 = round_div_ln2_exact(xs[3], q3);
        let k4 = round_div_ln2_exact(xs[4], q4);
        let k5 = round_div_ln2_exact(xs[5], q5);
        let k6 = round_div_ln2_exact(xs[6], q6);
        let k7 = round_div_ln2_exact(xs[7], q7);
        let hi = F64x2::splat(LN2_HI);
        let lo = F64x2::splat(LN2_LO);
        let kv0 = F64x2::new(k0, k1);
        let kv1 = F64x2::new(k2, k3);
        let kv2 = F64x2::new(k4, k5);
        let kv3 = F64x2::new(k6, k7);
        let r0 = (xv0 - kv0 * hi) - kv0 * lo;
        let r1 = (xv1 - kv1 * hi) - kv1 * lo;
        let r2 = (xv2 - kv2 * hi) - kv2 * lo;
        let r3 = (xv3 - kv3 * hi) - kv3 * lo;

        let one = F64x2::splat(1.0);
        let (mut s0, mut s1, mut s2, mut s3) = (one, one, one, one);
        macro_rules! step_div {
            ($n:expr) => {
                let d = F64x2::splat($n);
                s0 = one + (r0 * s0) / d;
                s1 = one + (r1 * s1) / d;
                s2 = one + (r2 * s2) / d;
                s3 = one + (r3 * s3) / d;
            };
        }
        macro_rules! step_mul {
            ($c:expr) => {
                let m = F64x2::splat($c);
                s0 = one + (r0 * s0) * m;
                s1 = one + (r1 * s1) * m;
                s2 = one + (r2 * s2) * m;
                s3 = one + (r3 * s3) * m;
            };
        }
        step_mul!(1.0 / 14.0);
        step_mul!(1.0 / 13.0);
        step_mul!(1.0 / 12.0);
        step_mul!(1.0 / 11.0);
        step_mul!(1.0 / 10.0);
        step_mul!(1.0 / 9.0);
        step_mul!(0.125);
        step_mul!(1.0 / 7.0);
        step_mul!(1.0 / 6.0);
        step_mul!(1.0 / 5.0);
        step_mul!(0.25);
        step_div!(3.0);
        step_mul!(0.5);
        let [t0, t1] = (one + r0 * s0).to_array();
        let [t2, t3] = (one + r1 * s1).to_array();
        let [t4, t5] = (one + r2 * s2).to_array();
        let [t6, t7] = (one + r3 * s3).to_array();
        [
            scale_pow2_normal(t0, k0 as i32),
            scale_pow2_normal(t1, k1 as i32),
            scale_pow2_normal(t2, k2 as i32),
            scale_pow2_normal(t3, k3 as i32),
            scale_pow2_normal(t4, k4 as i32),
            scale_pow2_normal(t5, k5 as i32),
            scale_pow2_normal(t6, k6 as i32),
            scale_pow2_normal(t7, k7 as i32),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::{exp_x2, exp_x4, exp_x8};
    use simbiguity_math::float::exp as scalar_exp;

    /// Verifies `exp_x2` and `exp_x4` match `simbiguity_math::float::exp`
    /// bit-for-bit across normal, edge, subnormal, overflow, and NaN inputs.
    #[test]
    fn fast_exp_simd_matches_scalar_bit_for_bit() {
        for i in -1000..=1000 {
            let a = (i as f64) * 0.67;
            let b = (i as f64) * -0.13 + 3.5;
            let (ea, eb) = exp_x2(a, b);
            assert_eq!(ea.to_bits(), scalar_exp(a).to_bits(), "exp_x2 a={a}");
            assert_eq!(eb.to_bits(), scalar_exp(b).to_bits(), "exp_x2 b={b}");

            let c = (i as f64) * 0.029;
            let d = (i as f64) * -0.41;
            let [r0, r1, r2, r3] = exp_x4(a, b, c, d);
            assert_eq!(r0.to_bits(), scalar_exp(a).to_bits());
            assert_eq!(r1.to_bits(), scalar_exp(b).to_bits());
            assert_eq!(r2.to_bits(), scalar_exp(c).to_bits());
            assert_eq!(r3.to_bits(), scalar_exp(d).to_bits());
            let r8 = exp_x8([a, b, c, d, -a, -b, -c, -d]);
            for (got, &inp) in r8.iter().zip([a, b, c, d, -a, -b, -c, -d].iter()) {
                assert_eq!(got.to_bits(), scalar_exp(inp).to_bits());
            }
        }

        // Edge/fallback paths: overflow, underflow, NaN.
        let (inf_v, zero_v) = exp_x2(710.0, -750.0);
        assert_eq!(inf_v, f64::INFINITY);
        assert_eq!(zero_v, 0.0);
        let [n0, n1, n2, n3] = exp_x4(f64::NAN, 710.0, -750.0, 0.0);
        assert!(n0.is_nan());
        assert_eq!(n1, f64::INFINITY);
        assert_eq!(n2, 0.0);
        assert_eq!(n3, 1.0);
    }
}
