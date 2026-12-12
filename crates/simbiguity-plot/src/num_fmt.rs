//! `core::fmt`-free integer, fixed-point, and scientific-notation string writers
//! for release WASM bridges and chart tick labels.
//!
//! Avoiding `format!`, `write!`, and `core::fmt::float` keeps `flt2dec` (~19 KB)
//! out of every 2D plot bridge's release WASM binary.

use alloc::string::String;

/// Appends `"NaN"`, `"inf"`, or `"-inf"` when `value` is non-finite and returns `true`.
fn push_non_finite(out: &mut String, value: f64) -> bool {
    if value.is_nan() {
        out.push_str("NaN");
        return true;
    }
    if value.is_infinite() {
        if value.is_sign_negative() {
            out.push_str("-inf");
        } else {
            out.push_str("inf");
        }
        return true;
    }
    false
}

/// Appends an unsigned 64-bit integer in base 10 without `core::fmt`.
pub(crate) fn push_u64(out: &mut String, mut n: u64) {
    if n == 0 {
        out.push('0');
        return;
    }
    let mut buf = [0u8; 20];
    let mut i = buf.len();
    while n > 0 {
        i -= 1;
        buf[i] = b'0' + (n % 10) as u8;
        n /= 10;
    }
    for &b in &buf[i..] {
        out.push(b as char);
    }
}

/// Appends `.` followed by `dec` fractional digits (1..=6), optionally trimming
/// trailing fractional zeros and the decimal point when all fractional digits are zero.
fn push_frac_digits(out: &mut String, mut frac_part: u64, dec: u32, trim_zeros: bool) {
    let mut frac_buf = [b'0'; 6];
    let mut idx = dec as usize;
    while idx > 0 {
        idx -= 1;
        frac_buf[idx] = b'0' + (frac_part % 10) as u8;
        frac_part /= 10;
    }
    let mut end = dec as usize;
    if trim_zeros {
        while end > 0 && frac_buf[end - 1] == b'0' {
            end -= 1;
        }
    }
    if end > 0 {
        out.push('.');
        for &b in &frac_buf[..end] {
            out.push(b as char);
        }
    }
}

/// Fallback fixed-point writer for magnitudes `abs * 10^dec >= 9e15` where
/// scaling into `u64` would lose precision or overflow.
fn push_large_fixed(out: &mut String, abs: f64, negative: bool, dec: u32, trim_zeros: bool) {
    if negative {
        out.push('-');
    }
    let mut reduced = abs;
    let mut trailing_zeros = 0usize;
    while reduced >= 1.0e15 && trailing_zeros < 320 {
        reduced *= 0.1;
        trailing_zeros += 1;
    }
    push_u64(out, simbiguity_math::float::round(reduced) as u64);
    for _ in 0..trailing_zeros {
        out.push('0');
    }
    if dec > 0 && !trim_zeros {
        out.push('.');
        for _ in 0..dec {
            out.push('0');
        }
    }
}

/// Appends `value` formatted as a fixed-point decimal with up to `decimals`
/// fractional digits (0..=6) without pulling `core::fmt` or `flt2dec` into
/// WASM release builds. When `trim_zeros` is true, trailing fractional zeros
/// and a trailing decimal point are omitted.
pub(crate) fn push_fixed_f64(out: &mut String, value: f64, decimals: u32, trim_zeros: bool) {
    if push_non_finite(out, value) {
        return;
    }
    let dec = decimals.min(6);
    let scale = 10_u64.pow(dec);
    let abs = simbiguity_math::float::abs(value);
    if abs * (scale as f64) < 9.0e15 {
        let scaled = simbiguity_math::float::round(abs * (scale as f64)) as u64;
        if value < 0.0 && scaled != 0 {
            out.push('-');
        }
        push_u64(out, scaled / scale);
        if dec > 0 {
            push_frac_digits(out, scaled % scale, dec, trim_zeros);
        }
        return;
    }
    push_large_fixed(out, abs, value < 0.0, dec, trim_zeros);
}

/// Appends `value` in lower-case scientific notation with `decimals` fractional
/// digits (e.g. `1.23e-4` or `1.0e7`) without `core::fmt` or `flt2dec`.
pub(crate) fn push_sci_f64(out: &mut String, value: f64, decimals: u32) {
    if push_non_finite(out, value) {
        return;
    }
    let dec = decimals.min(6);
    if value == 0.0 {
        push_fixed_f64(out, 0.0, dec, false);
        out.push_str("e0");
        return;
    }
    if value < 0.0 {
        out.push('-');
    }
    let mut m = simbiguity_math::float::abs(value);
    let mut exp: i32 = 0;
    while m >= 10.0 && exp < 320 {
        m *= 0.1;
        exp += 1;
    }
    while m < 1.0 && exp > -320 {
        m *= 10.0;
        exp -= 1;
    }
    let scale = 10_u64.pow(dec) as f64;
    let mut rounded = simbiguity_math::float::round(m * scale) / scale;
    if rounded >= 10.0 {
        rounded *= 0.1;
        exp += 1;
    }
    push_fixed_f64(out, rounded, dec, false);
    out.push('e');
    if exp < 0 {
        out.push('-');
    }
    push_u64(out, exp.unsigned_abs() as u64);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Verifies `push_u64` formats zero, typical integers, and `u64::MAX`
    /// identically to decimal base-10 notation without invoking `core::fmt`.
    #[test]
    fn push_u64_formats_zero_typical_and_max() {
        let fmt = |n| {
            let mut s = String::new();
            push_u64(&mut s, n);
            s
        };
        assert_eq!(fmt(0), "0");
        assert_eq!(fmt(7), "7");
        assert_eq!(fmt(10_240), "10240");
        assert_eq!(fmt(u64::MAX), "18446744073709551615");
    }

    /// Verifies `push_fixed_f64` formats typical decimals, carries across
    /// rounding boundaries, suppresses `-0.0`, clamps `decimals > 6`, and
    /// trims trailing fractional zeros when requested.
    #[test]
    fn push_fixed_f64_handles_rounding_trimming_and_negative_zero() {
        let fmt = |v, d, trim| {
            let mut s = String::new();
            push_fixed_f64(&mut s, v, d, trim);
            s
        };
        assert_eq!(fmt(0.0, 0, false), "0");
        assert_eq!(fmt(-0.0001, 2, false), "0.00");
        assert_eq!(fmt(-12.346, 2, false), "-12.35");
        assert_eq!(fmt(0.999, 2, false), "1.00");
        assert_eq!(fmt(50.5, 4, true), "50.5");
        assert_eq!(fmt(10.0, 4, true), "10");
        assert_eq!(fmt(1.234_567_8, 9, false), "1.234568");
    }

    /// Verifies `push_fixed_f64` handles non-finite inputs and large values
    /// above the `u64` scaling threshold (`>= 9e15`) without overflowing.
    #[test]
    fn push_fixed_f64_handles_non_finite_and_large_magnitudes() {
        let fmt = |v, d, trim| {
            let mut s = String::new();
            push_fixed_f64(&mut s, v, d, trim);
            s
        };
        assert_eq!(fmt(f64::NAN, 2, false), "NaN");
        assert_eq!(fmt(f64::INFINITY, 2, false), "inf");
        assert_eq!(fmt(f64::NEG_INFINITY, 2, false), "-inf");
        assert_eq!(fmt(1.0e17, 0, false), "100000000000000000");
        assert_eq!(fmt(-2.0e16, 2, false), "-20000000000000000.00");
        assert_eq!(fmt(2.0e16, 2, true), "20000000000000000");
    }

    /// Verifies `push_sci_f64` formats zero, positive/negative exponents,
    /// mantissa rounding carry (`9.99 -> 1.0e1`), and non-finite sentinels.
    #[test]
    fn push_sci_f64_handles_exponents_carry_and_non_finite() {
        let fmt = |v, d| {
            let mut s = String::new();
            push_sci_f64(&mut s, v, d);
            s
        };
        assert_eq!(fmt(0.0, 2), "0.00e0");
        assert_eq!(fmt(1.0e7, 1), "1.0e7");
        assert_eq!(fmt(-3.21e-4, 2), "-3.21e-4");
        assert_eq!(fmt(9.99, 1), "1.0e1");
        assert_eq!(fmt(f64::NAN, 1), "NaN");
        assert_eq!(fmt(f64::INFINITY, 1), "inf");
        assert_eq!(fmt(f64::NEG_INFINITY, 1), "-inf");
    }
}
