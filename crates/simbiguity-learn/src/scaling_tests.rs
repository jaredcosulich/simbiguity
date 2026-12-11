use super::*;
use simbiguity_math::float;

/// Fitting `L = 5 * C^(-0.1)` in log-log space recovers exponent `-0.1` to
/// within `1e-9`, prefactor `5.0`, and `R^2 = 1.0`.
#[test]
fn power_law_fit() {
    let scales = [10.0, 50.0, 200.0, 1_000.0, 5_000.0];
    let losses: Vec<f64> = scales.iter().map(|&c| 5.0 * float::powf(c, -0.1)).collect();

    let fit = fit_power_law(&scales, &losses).unwrap();
    assert!(
        float::abs(fit.exponent - (-0.1)) < 1e-9,
        "exponent = {}",
        fit.exponent
    );
    assert!(float::abs(fit.coeff - 5.0) < 1e-9, "coeff = {}", fit.coeff);
    assert!(
        float::abs(fit.r_squared - 1.0) < 1e-12,
        "r_squared = {}",
        fit.r_squared
    );
    for (&c, &l) in scales.iter().zip(losses.iter()) {
        assert!(float::abs(fit.predict(c) - l) < 1e-9);
    }
}

/// Power-law fitting rejects too few points, mismatched lengths, and non-positive
/// scales or losses.
#[test]
fn power_law_error_paths() {
    assert!(matches!(
        fit_power_law(&[10.0], &[1.0]),
        Err(LearnError::InvalidParameter { name: "scales", .. })
    ));
    assert!(matches!(
        fit_power_law(&[10.0, 20.0], &[1.0]),
        Err(LearnError::ShapeMismatch { .. })
    ));
    assert!(matches!(
        fit_power_law(&[0.0, 20.0], &[1.0, 0.5]),
        Err(LearnError::InvalidParameter { name: "scales", .. })
    ));
    assert!(matches!(
        fit_power_law(&[10.0, 20.0], &[1.0, -0.1]),
        Err(LearnError::InvalidParameter { name: "losses", .. })
    ));
}
