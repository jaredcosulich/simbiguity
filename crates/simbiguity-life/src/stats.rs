//! Pearson's chi-squared (`χ²`) goodness-of-fit statistic and Gregor Mendel's
//! 1866 historical pea-cross datasets.

use crate::error::LifeError;
use crate::genetics::Rational;

/// Mendel's 1866 F2 count of round pea seeds (`5 474`).
pub const MENDEL_ROUND_PEAS: u64 = 5474;

/// Mendel's 1866 F2 count of wrinkled pea seeds (`1 850`; `5474 : 1850 ≈ 2.96 : 1`,
/// giving `χ² ≈ 0.2629` against `3 : 1`).
pub const MENDEL_WRINKLED_PEAS: u64 = 1850;

/// Mendel's 1866 F2 count of yellow-cotyledon pea seeds (`6 022`).
pub const MENDEL_YELLOW_PEAS: u64 = 6022;

/// Mendel's 1866 F2 count of green-cotyledon pea seeds (`2 001`; `χ² ≈ 0.0150`
/// against `3 : 1`).
pub const MENDEL_GREEN_PEAS: u64 = 2001;

/// Computes Pearson's chi-squared goodness-of-fit statistic
/// `χ² = Σ (Oᵢ − Eᵢ)² / Eᵢ` comparing `observed` counts against relative
/// `expected_weights` (e.g. `&[3.0, 1.0]` or `&[0.75, 0.25]`).
///
/// The expected weights are normalized by their sum `W = Σ wᵢ` and scaled by the
/// total sample size `N = Σ Oᵢ` so `Eᵢ = N · (wᵢ / W)`.
pub fn chi_squared(observed: &[u64], expected_weights: &[f64]) -> Result<f64, LifeError> {
    if observed.is_empty() || observed.len() != expected_weights.len() {
        return Err(LifeError::EmptySample);
    }
    let total_observed: u64 = observed.iter().copied().sum();
    if total_observed == 0 {
        return Err(LifeError::EmptySample);
    }

    let mut weight_sum = 0.0;
    for &w in expected_weights {
        if !w.is_finite() || w <= 0.0 {
            return Err(LifeError::InvalidParameter("expected_weights"));
        }
        weight_sum += w;
    }
    if !weight_sum.is_finite() || weight_sum <= 0.0 {
        return Err(LifeError::InvalidParameter("expected_weights"));
    }

    let n = total_observed as f64;
    let mut chi2 = 0.0;
    for (&obs, &w) in observed.iter().zip(expected_weights.iter()) {
        let expected = n * (w / weight_sum);
        let diff = (obs as f64) - expected;
        chi2 += (diff * diff) / expected;
    }
    Ok(chi2)
}

/// Computes Pearson's `χ²` statistic comparing `observed` category counts
/// against exact Punnett-square [`Rational`] expectations.
pub fn chi_squared_ratios(
    observed: &[u64],
    expected_ratios: &[Rational],
) -> Result<f64, LifeError> {
    if observed.is_empty() || observed.len() != expected_ratios.len() {
        return Err(LifeError::EmptySample);
    }
    let mut weights = alloc::vec::Vec::with_capacity(expected_ratios.len());
    for &r in expected_ratios {
        if r.num == 0 || r.den == 0 {
            return Err(LifeError::InvalidParameter("expected_ratios"));
        }
        weights.push(r.as_f64());
    }
    chi_squared(observed, &weights)
}
