//! Analytical Kuramoto order parameter, frequency distributions, and
//! midpoint-quantile frequency helpers.
//!
//! For a Gaussian frequency distribution `N(mean, σ²)`, Kuramoto's
//! self-consistency condition (Kuramoto 1975; Strogatz 2000) for the steady-state
//! phase coherence `r ∈ (0, 1)` above `K_c = √(8/π) · σ` is
//!
//! `1 = K · ∫_{-π/2}^{π/2} cos²θ · g(K r sin θ) dθ`,
//!
//! where `g` is the zero-mean Gaussian density with standard deviation `σ`.

use alloc::vec::Vec;
use core::f64::consts::{FRAC_PI_2, PI};

use simbiguity_core::Rng;
use simbiguity_math::float;

use crate::error::{check_finite, check_positive, RhythmsError};

/// Even panel count for composite Simpson quadrature over `[0, θ_max]`.
const SIMPSON_PANELS: usize = 128;

/// Cutoff in units of `σ`: `exp(-0.5 * 9²) ≈ 2.6e-18`, below `f64` precision.
const GAUSSIAN_TAIL_SIGMA: f64 = 9.0;

/// Natural-frequency distribution for a Kuramoto population, with a closed-form
/// critical coupling `K_c` in the large-`N` limit.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum FrequencyDistribution {
    /// Cauchy / Lorentzian distribution `g(ω) = (γ/π) / ((ω − center)² + γ²)`.
    ///
    /// Critical coupling: `K_c = 2γ`, with exact steady-state order parameter
    /// `r = √(1 − K_c / K)` for `K ≥ K_c`.
    Lorentzian {
        /// Median angular frequency `ω₀` (rad/s).
        center: f64,
        /// Half-width at half-maximum `γ > 0` (rad/s).
        gamma: f64,
    },
    /// Gaussian distribution `N(mean, std_dev²)`.
    ///
    /// Critical coupling: `K_c = √(8/π) · std_dev`, with steady-state order
    /// parameter given by Kuramoto's self-consistency integral.
    Gaussian {
        /// Mean angular frequency `ω₀` (rad/s).
        mean: f64,
        /// Standard deviation `σ > 0` (rad/s).
        std_dev: f64,
    },
}

impl FrequencyDistribution {
    /// Validates distribution parameters.
    pub fn validate(&self) -> Result<(), RhythmsError> {
        match *self {
            FrequencyDistribution::Lorentzian { center, gamma } => {
                check_finite("center", center)?;
                check_positive("gamma", gamma)?;
            }
            FrequencyDistribution::Gaussian { mean, std_dev } => {
                check_finite("mean", mean)?;
                check_positive("std_dev", std_dev)?;
            }
        }
        Ok(())
    }

    /// Analytical critical coupling `K_c` (rad/s) for the onset of synchrony
    /// in the thermodynamic limit (`N → ∞`, zero noise).
    pub fn critical_coupling(&self) -> f64 {
        match *self {
            FrequencyDistribution::Lorentzian { gamma, .. } => 2.0 * gamma,
            FrequencyDistribution::Gaussian { std_dev, .. } => float::sqrt(8.0 / PI) * std_dev,
        }
    }

    /// Analytical asymptotic order parameter `r∞` in the thermodynamic limit
    /// (`N → ∞`, zero noise), returning `Some(0.0)` at or below `K_c`.
    ///
    /// - For [`FrequencyDistribution::Lorentzian`], `r∞ = √(1 − K_c / K)`.
    /// - For [`FrequencyDistribution::Gaussian`], solves Kuramoto's
    ///   self-consistency condition
    ///   `1 = K · ∫_{-π/2}^{π/2} cos²θ · g(K r sin θ) dθ` (Kuramoto 1975;
    ///   Strogatz 2000).
    pub fn theoretical_order(&self, coupling: f64) -> Option<f64> {
        match *self {
            FrequencyDistribution::Lorentzian { .. } => {
                let kc = self.critical_coupling();
                if coupling <= kc {
                    Some(0.0)
                } else {
                    Some(float::sqrt(1.0 - kc / coupling))
                }
            }
            FrequencyDistribution::Gaussian { std_dev, .. } => {
                gaussian_theoretical_order(std_dev, coupling)
            }
        }
    }

    /// Computes `n` deterministic midpoint-quantile natural frequencies
    /// `ωᵢ = F⁻¹((i + ½) / n)` in ascending order.
    pub fn quantile_frequencies(&self, n: usize) -> Result<Vec<f64>, RhythmsError> {
        quantile_frequencies(self, n)
    }

    /// Draws `n` natural frequencies using the seeded `rng`.
    ///
    /// For Lorentzian draws, uniform quantiles are kept strictly inside
    /// `(1e-6, 1 - 1e-6)` so no single sample overflows floating-point range
    /// while preserving the exact Cauchy tails across finite ensembles.
    pub fn sample(&self, n: usize, rng: &mut Rng) -> Result<Vec<f64>, RhythmsError> {
        self.validate()?;
        let mut out = Vec::with_capacity(n);
        match *self {
            FrequencyDistribution::Lorentzian { center, gamma } => {
                for _ in 0..n {
                    let u = rng.next_f64().clamp(1e-6, 1.0 - 1e-6);
                    out.push(center + gamma * float::tan(PI * (u - 0.5)));
                }
            }
            FrequencyDistribution::Gaussian { mean, std_dev } => {
                for _ in 0..n {
                    out.push(rng.normal_with(mean, std_dev));
                }
            }
        }
        Ok(out)
    }
}

/// Evaluates `cos²θ · exp(-½ (z sin θ)²)` at angle `theta`.
fn gaussian_integrand(z: f64, theta: f64) -> f64 {
    let (s, c) = float::sin_cos(theta);
    let u = z * s;
    c * c * float::exp(-0.5 * u * u)
}

/// Evaluates `K · ∫_{-π/2}^{π/2} cos²θ · g(K r sin θ) dθ` for a Gaussian
/// frequency density `g = N(0, std_dev²)` by fixed-panel Simpson quadrature.
fn gaussian_self_consistency_lhs(coupling: f64, std_dev: f64, r: f64) -> f64 {
    let z = coupling * r / std_dev;
    let theta_max = if z > GAUSSIAN_TAIL_SIGMA {
        float::asin(GAUSSIAN_TAIL_SIGMA / z)
    } else {
        FRAC_PI_2
    };
    let h = theta_max / (SIMPSON_PANELS as f64);

    // At θ = 0: cos²(0) · exp(0) = 1.0.
    let mut sum = 1.0;
    for i in 1..SIMPSON_PANELS {
        let weight = if i & 1 == 1 { 4.0 } else { 2.0 };
        sum += weight * gaussian_integrand(z, (i as f64) * h);
    }
    if z > GAUSSIAN_TAIL_SIGMA {
        sum += gaussian_integrand(z, theta_max);
    }

    let half_integral = sum * (h / 3.0);
    // Even integrand: 2 / √(2π) = √(2/π).
    float::sqrt(2.0 / PI) * (coupling / std_dev) * half_integral
}

/// Solves Kuramoto's self-consistency equation for a Gaussian frequency
/// distribution with standard deviation `std_dev` at all-to-all `coupling`.
///
/// Returns `Some(0.0)` for `coupling ≤ K_c = √(8/π) · std_dev`, `Some(r)` in
/// `(0, 1)` above threshold, and `None` when inputs are non-finite or
/// `std_dev ≤ 0`.
pub(crate) fn gaussian_theoretical_order(std_dev: f64, coupling: f64) -> Option<f64> {
    if !std_dev.is_finite() || std_dev <= 0.0 || !coupling.is_finite() {
        return None;
    }
    let kc = float::sqrt(8.0 / PI) * std_dev;
    if coupling <= kc {
        return Some(0.0);
    }
    let mut lo = 0.0;
    let mut hi = 1.0;
    for _ in 0..60 {
        let mid = 0.5 * (lo + hi);
        if gaussian_self_consistency_lhs(coupling, std_dev, mid) > 1.0 {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    Some(0.5 * (lo + hi))
}

/// Acklam's (2003) tail rational approximation for `q = √(-2 ln(tail_prob))`.
#[allow(clippy::excessive_precision)]
fn normal_tail_quantile(q: f64) -> f64 {
    const C1: f64 = -7.784_894_002_430_293e-03;
    const C2: f64 = -3.223_964_580_411_365e-01;
    const C3: f64 = -2.400_758_277_161_838e+00;
    const C4: f64 = -2.549_732_539_343_734e+00;
    const C5: f64 = 4.374_664_141_464_968e+00;
    const C6: f64 = 2.938_163_982_698_783e+00;

    const D1: f64 = 7.784_695_709_041_462e-03;
    const D2: f64 = 3.224_671_290_700_398e-01;
    const D3: f64 = 2.445_134_137_142_996e+00;
    const D4: f64 = 3.754_408_661_907_416e+00;

    (((((C1 * q + C2) * q + C3) * q + C4) * q + C5) * q + C6)
        / ((((D1 * q + D2) * q + D3) * q + D4) * q + 1.0)
}

/// Acklam's (2003) rational approximation to the inverse standard normal CDF
/// `Φ⁻¹(p)` for `p ∈ (0, 1)`, accurate to `|error| < 1.2e-9`.
#[allow(clippy::excessive_precision)]
pub(crate) fn normal_quantile(p: f64) -> f64 {
    const A1: f64 = -3.969_683_028_665_376e+01;
    const A2: f64 = 2.209_460_984_245_205e+02;
    const A3: f64 = -2.759_285_104_469_687e+02;
    const A4: f64 = 1.383_577_518_672_690e+02;
    const A5: f64 = -3.066_479_806_614_716e+01;
    const A6: f64 = 2.506_628_277_459_239e+00;

    const B1: f64 = -5.447_609_879_822_406e+01;
    const B2: f64 = 1.615_858_368_580_409e+02;
    const B3: f64 = -1.556_989_798_598_866e+02;
    const B4: f64 = 6.680_131_188_771_972e+01;
    const B5: f64 = -1.328_068_155_288_572e+01;

    const P_LOW: f64 = 0.02425;
    const P_HIGH: f64 = 1.0 - P_LOW;

    if p == 0.5 {
        return 0.0;
    }
    if p < P_LOW {
        normal_tail_quantile(float::sqrt(-2.0 * float::ln(p)))
    } else if p <= P_HIGH {
        let q = p - 0.5;
        let r = q * q;
        (((((A1 * r + A2) * r + A3) * r + A4) * r + A5) * r + A6) * q
            / (((((B1 * r + B2) * r + B3) * r + B4) * r + B5) * r + 1.0)
    } else {
        -normal_tail_quantile(float::sqrt(-2.0 * float::ln(1.0 - p)))
    }
}

/// Deterministic midpoint-quantile natural frequencies
/// `ωᵢ = F⁻¹((i + ½) / n)` for `i = 0..n`.
pub(crate) fn quantile_frequencies(
    dist: &FrequencyDistribution,
    n: usize,
) -> Result<Vec<f64>, RhythmsError> {
    dist.validate()?;
    let mut out = Vec::with_capacity(n);
    let nf = n as f64;
    match *dist {
        FrequencyDistribution::Lorentzian { center, gamma } => {
            for i in 0..n {
                let p = (i as f64 + 0.5) / nf;
                out.push(center + gamma * float::tan(PI * (p - 0.5)));
            }
        }
        FrequencyDistribution::Gaussian { mean, std_dev } => {
            for i in 0..n {
                let p = (i as f64 + 0.5) / nf;
                out.push(mean + std_dev * normal_quantile(p));
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Verifies `normal_quantile` against standard normal reference quantiles
    /// in the central region and both tails, plus exact odd symmetry around 0.5.
    #[test]
    fn normal_quantile_matches_reference_values_and_symmetry() {
        assert_eq!(normal_quantile(0.5), 0.0);
        assert!((normal_quantile(0.975) - 1.959_963_984_540_054).abs() < 1e-6);
        assert!((normal_quantile(0.841_344_746) - 1.0).abs() < 1e-6);
        // Tail branches: p < 0.02425 and p > 0.97575.
        assert!((normal_quantile(0.99) - 2.326_347_874).abs() < 1e-6);
        assert!((normal_quantile(0.01) + 2.326_347_874).abs() < 1e-6);
        assert!((normal_quantile(0.999) - 3.090_232_306).abs() < 1e-6);
        for p in [0.005, 0.02, 0.1, 0.25, 0.4] {
            assert!((normal_quantile(p) + normal_quantile(1.0 - p)).abs() < 1e-12);
        }
    }

    /// Verifies `gaussian_theoretical_order` solves Kuramoto's self-consistency
    /// equation above K_c, vanishes at or below K_c, handles the large-K/σ
    /// tail cutoff, and rejects invalid inputs.
    #[test]
    fn gaussian_theoretical_order_matches_self_consistency_and_edges() {
        let gauss = FrequencyDistribution::Gaussian {
            mean: 2.0,
            std_dev: 0.5,
        };
        let kc = gauss.critical_coupling();
        assert!((kc - float::sqrt(8.0 / PI) * 0.5).abs() < 1e-12);
        assert_eq!(gauss.theoretical_order(kc * 0.99), Some(0.0));
        assert_eq!(gauss.theoretical_order(kc), Some(0.0));
        assert_eq!(gauss.theoretical_order(-1.0), Some(0.0));

        assert!((gauss.theoretical_order(1.0).unwrap() - 0.715_174).abs() < 1e-6);
        assert!((gauss.theoretical_order(1.2).unwrap() - 0.851_001).abs() < 1e-6);
        assert!((gauss.theoretical_order(1.5).unwrap() - 0.925_182).abs() < 1e-6);
        assert!((gauss.theoretical_order(2.0).unwrap() - 0.964_247).abs() < 1e-6);

        // Large K/σ activates the 9σ quadrature cutoff and approaches r = 1.
        let strong = gauss.theoretical_order(50.0).unwrap();
        assert!(strong > 0.9999 && strong < 1.0);
        assert!((gaussian_self_consistency_lhs(50.0, 0.5, strong) - 1.0).abs() < 1e-6);

        assert_eq!(gaussian_theoretical_order(0.0, 1.0), None);
        assert_eq!(gaussian_theoretical_order(-0.5, 1.0), None);
        assert_eq!(gaussian_theoretical_order(f64::NAN, 1.0), None);
        assert_eq!(gaussian_theoretical_order(0.5, f64::INFINITY), None);
    }

    /// Verifies midpoint-quantile frequencies are strictly ascending, symmetric
    /// about the center/mean for both Gaussian and Lorentzian distributions,
    /// and propagate validation errors.
    #[test]
    fn quantile_frequencies_are_symmetric_sorted_and_validated() {
        let gauss = FrequencyDistribution::Gaussian {
            mean: 2.0,
            std_dev: 0.5,
        };
        assert_eq!(gauss.quantile_frequencies(0).unwrap(), Vec::<f64>::new());
        assert_eq!(gauss.quantile_frequencies(1).unwrap(), alloc::vec![2.0]);

        let g_freqs = gauss.quantile_frequencies(200).unwrap();
        assert_eq!(g_freqs.len(), 200);
        for w in g_freqs.windows(2) {
            assert!(w[0] < w[1]);
        }
        for i in 0..100 {
            let pair_mean = 0.5 * (g_freqs[i] + g_freqs[199 - i]);
            assert!((pair_mean - 2.0).abs() < 1e-12);
        }

        let lorentz = FrequencyDistribution::Lorentzian {
            center: 1.5,
            gamma: 0.4,
        };
        let l_freqs = lorentz.quantile_frequencies(40).unwrap();
        assert_eq!(l_freqs.len(), 40);
        for i in 0..20 {
            let pair_mean = 0.5 * (l_freqs[i] + l_freqs[39 - i]);
            assert!((pair_mean - 1.5).abs() < 1e-12);
        }

        let bad = FrequencyDistribution::Gaussian {
            mean: 0.0,
            std_dev: 0.0,
        };
        assert!(bad.quantile_frequencies(10).is_err());
    }

    /// Verifies `FrequencyDistribution` validation, critical coupling, seeded
    /// sampling, and Lorentzian analytical order.
    #[test]
    fn frequency_distribution_validation_and_sampling() {
        let gauss = FrequencyDistribution::Gaussian {
            mean: 1.0,
            std_dev: 0.5,
        };
        let mut rng = Rng::new(11);
        assert_eq!(gauss.sample(8, &mut rng).unwrap().len(), 8);

        let bad_lorentz = FrequencyDistribution::Lorentzian {
            center: 0.0,
            gamma: 0.0,
        };
        assert!(bad_lorentz.validate().is_err());
        let bad_gauss = FrequencyDistribution::Gaussian {
            mean: f64::NAN,
            std_dev: 1.0,
        };
        assert!(bad_gauss.validate().is_err());

        let lorentz = FrequencyDistribution::Lorentzian {
            center: 0.0,
            gamma: 0.5,
        };
        assert_eq!(lorentz.theoretical_order(0.5), Some(0.0));
        assert!(
            (lorentz.theoretical_order(2.0).unwrap() - core::f64::consts::FRAC_1_SQRT_2).abs()
                < 1e-12
        );
    }
}
