//! Unit tests for `simbiguity_math::float::agm`.

use core::f64::consts::FRAC_PI_2;

use simbiguity_math::float::{agm, sqrt};

/// `agm` satisfies exact identities (`agm(x, x) = x`, symmetry, homogeneity),
/// reproduces Gauss's constant `1 / agm(1, √2)`, and evaluates complete
/// elliptic integrals `K(k) = (π / 2) / agm(1, √(1 − k²))`.
#[test]
fn agm_matches_exact_identities_and_gauss_constant() {
    assert_eq!(agm(3.5, 3.5), 3.5);
    assert!((agm(2.0, 8.0) - agm(8.0, 2.0)).abs() < 1e-15);
    assert!((agm(10.0, 40.0) - 5.0 * agm(2.0, 8.0)).abs() < 1e-14);

    // Gauss's constant G = 1 / agm(1, √2) = 0.83462684167407318628...
    let gauss = 1.0 / agm(1.0, sqrt(2.0));
    assert!((gauss - 0.834_626_841_674_073_2).abs() < 1e-15);

    // K(0) = π/2 and K(1/√2) = Γ(1/4)² / (4√π) = 1.8540746773013719...
    let k0 = FRAC_PI_2 / agm(1.0, 1.0);
    assert!((k0 - FRAC_PI_2).abs() < 1e-15);
    let k_half = FRAC_PI_2 / agm(1.0, sqrt(0.5));
    assert!((k_half - 1.854_074_677_301_372).abs() < 1e-14);
}

/// `agm` returns `0.0` when either input is zero and `NaN` for negative or
/// non-finite inputs.
#[test]
fn agm_handles_zero_negative_and_non_finite_inputs() {
    assert_eq!(agm(0.0, 5.0), 0.0);
    assert_eq!(agm(5.0, 0.0), 0.0);
    assert_eq!(agm(0.0, 0.0), 0.0);
    assert!(agm(-1.0, 2.0).is_nan());
    assert!(agm(2.0, -1.0).is_nan());
    assert!(agm(f64::NAN, 1.0).is_nan());
    assert!(agm(1.0, f64::INFINITY).is_nan());
}
