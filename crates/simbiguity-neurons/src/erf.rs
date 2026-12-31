//! Deterministic `#![no_std]` Gauss error function `erf(x)` used by linear
//! passive cable charging (`semi_infinite_charging_fraction`).
//!
//! Kept local to `simbiguity-neurons` so this change does not touch the shared
//! `simbiguity-math` crate; self-contained for a direct move to
//! `simbiguity_math::float` later.

use core::f64::consts::FRAC_2_SQRT_PI;
use simbiguity_math::float::{abs, copysign, exp};

/// Evaluates `erf(ax)` for `0 < ax <= 3` via the all-positive power series
/// `erf(x) = (2/√π) · e^(−x²) · Σ 2ᵏ x^(2k+1) / (2k+1)!!`, avoiding
/// alternating-series cancellation.
fn erf_series(ax: f64) -> f64 {
    let x2 = ax * ax;
    let two_x2 = 2.0 * x2;
    let mut term = ax;
    let mut sum = term;
    let mut k = 1u32;
    while k < 100 {
        term *= two_x2 / (2 * k + 1) as f64;
        sum += term;
        if term <= sum * 1e-16 {
            break;
        }
        k += 1;
    }
    let val = FRAC_2_SQRT_PI * exp(-x2) * sum;
    if val > 1.0 {
        1.0
    } else {
        val
    }
}

/// Evaluates `erfc(ax)` on `ax > 3` via Laplace's continued fraction
/// (Abramowitz & Stegun 7.1.14):
/// `erfc(x) = (e^(−x²) / √π) / (x + (1/2)/(x + (2/2)/(x + …)))`.
fn erfc_continued_fraction(ax: f64) -> f64 {
    let mut cf = 0.0;
    let mut k = 48u32;
    while k >= 1 {
        cf = (0.5 * k as f64) / (ax + cf);
        k -= 1;
    }
    (0.5 * FRAC_2_SQRT_PI) * exp(-ax * ax) / (ax + cf)
}

/// Gauss error function `erf(x) = (2/√π) ∫₀ˣ e^(−t²) dt`, accurate to within
/// `1e-14` across the entire real line and bit-identical across platforms.
///
/// Dispatches to the all-positive power series for `|x| ≤ 3` and Laplace's
/// continued fraction for `erfc(|x|)` on `(3, 6)`. Beyond `|x| ≥ 6`,
/// `erfc(|x|) < 2.2e-17` rounds to `erf(±|x|) = ±1.0` in `f64`.
pub(crate) fn erf(x: f64) -> f64 {
    if x.is_nan() || x == 0.0 {
        return x;
    }
    let ax = abs(x);
    if ax >= 6.0 {
        return copysign(1.0, x);
    }
    let magnitude = if ax <= 3.0 {
        erf_series(ax)
    } else {
        1.0 - erfc_continued_fraction(ax)
    };
    copysign(magnitude, x)
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::f64::consts::FRAC_1_SQRT_2;

    /// `erf` matches high-precision tabulated reference values across both the
    /// power-series regime (`|x| <= 3`) and the continued-fraction regime
    /// (`3 < |x| < 6`) to well within `1e-12`, and is strictly odd.
    #[test]
    fn erf_matches_tabulated_values_within_1e_12() {
        let table = [
            (0.0, 0.0),
            (0.1, 0.112_462_916_018_284_9),
            (0.5, 0.520_499_877_813_046_5),
            (FRAC_1_SQRT_2, 0.682_689_492_137_085_9),
            (1.0, 0.842_700_792_949_714_9),
            (1.5, 0.966_105_146_475_310_7),
            (2.0, 0.995_322_265_018_952_7),
            (2.5, 0.999_593_047_982_555),
            (3.0, 0.999_977_909_503_001_4),
            (3.5, 0.999_999_256_901_627_7),
            (4.0, 0.999_999_984_582_742_1),
            (5.0, 0.999_999_999_998_462_6),
        ];
        for (x, expected) in table {
            let got = erf(x);
            let err = abs(got - expected);
            assert!(
                err <= 1e-12,
                "erf({x}) = {got:.16}, expected {expected:.16} (err {err:.3e})"
            );
            assert_eq!(erf(-x), -got, "erf must be odd at x = {x}");
        }
    }

    /// The series and continued-fraction branches agree seamlessly across the
    /// `|x| = 3` handoff so there is no step discontinuity at the crossover.
    #[test]
    fn erf_branches_agree_across_crossover() {
        for x in [2.5, 2.9, 3.0, 3.1, 3.5] {
            let via_series = erf_series(x);
            let via_cf = 1.0 - erfc_continued_fraction(x);
            let diff = abs(via_series - via_cf);
            assert!(
                diff <= 1e-13,
                "series ({via_series:.16}) vs cf ({via_cf:.16}) differed by {diff:.3e} at x={x}"
            );
        }
    }

    /// `erf` preserves signed zero, saturates to `±1.0` for `|x| >= 6` and
    /// infinities, and propagates `NaN`.
    #[test]
    fn erf_handles_special_and_extreme_inputs() {
        assert_eq!(erf(0.0), 0.0);
        assert!(erf(0.0).is_sign_positive());
        assert_eq!(erf(-0.0), 0.0);
        assert!(erf(-0.0).is_sign_negative());
        assert_eq!(erf(6.0), 1.0);
        assert_eq!(erf(-6.0), -1.0);
        assert_eq!(erf(100.0), 1.0);
        assert_eq!(erf(f64::INFINITY), 1.0);
        assert_eq!(erf(f64::NEG_INFINITY), -1.0);
        assert!(erf(f64::NAN).is_nan());
    }
}
