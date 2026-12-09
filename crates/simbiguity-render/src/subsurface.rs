//! Measured subsurface scattering: Burley's normalised diffusion profile,
//! Christensen–Burley albedo/mean-free-path fits, Henyey–Greenstein phase
//! sampling, and thin-object transmission.
//!
//! Light entering marble, candle wax, skin, milk, jade or soap scatters inside
//! the bulk before emerging nearby. The reference path tracer simulates this
//! directly with a volumetric random walk using [`hg_phase`] and [`hg_sample`]
//! (Chiang, Kutz & Burley 2016); the live renderer approximates it with a
//! separable screen-space blur of the diffuse lighting weighted by
//! [`burley_profile`] (Christensen & Burley 2015; Jimenez et al. 2015) plus a
//! thickness-attenuated back-lit transmission term (Barré-Brisebois & Bouchard
//! 2011).

use simbiguity_core::Rng;
use simbiguity_math::{float, Vec3};

use crate::brdf::PI;
use crate::pathtrace::basis;

/// Clamped upper limit for Henyey–Greenstein phase asymmetry `|g|`.
const MAX_G: f64 = 0.999;

/// Burley's normalised diffusion reflectance profile `R(r, d)` per unit area
/// (`m⁻²`) at radial distance `r > 0` (m) with shape parameter `d > 0` (m)
/// (Christensen & Burley 2015, Eq. 3):
///
/// ```text
/// R(r, d) = (exp(-r / d) + exp(-r / (3 d))) / (8 π d r)
/// ```
///
/// Satisfies `∫₀^∞ R(r, d) · 2πr dr = 1` exactly for any `d > 0`.
pub fn burley_profile(r: f64, d: f64) -> f64 {
    if !r.is_finite() || !d.is_finite() || r <= 0.0 || d <= 0.0 {
        return 0.0;
    }
    let inv_d = 1.0 / d;
    let e1 = float::exp(-r * inv_d);
    let e3 = float::exp(-r * inv_d / 3.0);
    (e1 + e3) / (8.0 * PI * d * r)
}

/// Cumulative radial distribution `F(r, d) = ∫₀^r R(t, d) · 2πt dt` of
/// Burley's normalised diffusion profile:
///
/// ```text
/// F(r, d) = 1 - 1/4 · exp(-r / d) - 3/4 · exp(-r / (3 d))
/// ```
pub fn burley_cdf(r: f64, d: f64) -> f64 {
    if !r.is_finite() || !d.is_finite() || r <= 0.0 || d <= 0.0 {
        return 0.0;
    }
    let inv_d = 1.0 / d;
    (1.0 - 0.25 * float::exp(-r * inv_d) - 0.75 * float::exp(-r * inv_d / 3.0)).clamp(0.0, 1.0)
}

/// Exact inverse of [`burley_cdf`]: maps a uniform random number `u ∈ [0, 1)`
/// to an importance-sampled scattering radius `r ≥ 0` (m) distributed
/// proportionally to `2πr · R(r, d)`.
///
/// Setting `x = exp(-r / (3 d))` turns `F(r, d) = u` into the depressed cubic
/// `x³ + 3 x = 4 (1 - u)`, which has one positive real root given by Cardano's
/// formula `x = a - 1 / a` with `a = (2(1-u) + √(1 + 4(1-u)²))^(1/3)`.
pub fn burley_cdf_inverse(u: f64, d: f64) -> f64 {
    if !u.is_finite() || !d.is_finite() || d <= 0.0 || u <= 0.0 {
        return 0.0;
    }
    let u = u.min(1.0 - 1e-12);
    let c = 4.0 * (1.0 - u);
    let half_c = 2.0 * (1.0 - u);
    let s = float::sqrt(half_c * half_c + 1.0);
    let a = float::exp(float::ln(half_c + s) / 3.0);
    let mut x = (a - 1.0 / a).max(1e-15);
    // One Newton step removes any floating-point rounding near u → 1.
    let f = x * x * x + 3.0 * x - c;
    let df = 3.0 * x * x + 3.0;
    x = (x - f / df).clamp(1e-15, 1.0);
    (-3.0 * d * float::ln(x)).max(0.0)
}

/// Christensen & Burley (2015) diffuse-surface scaling factor `s(A)` relating
/// the diffusion mean free path `ℓ` to the profile shape parameter
/// `d = ℓ / s(A)`:
///
/// ```text
/// s(A) = 1.9 - A + 3.5 · (A - 0.8)²
/// ```
pub fn burley_scaling(albedo: f64) -> f64 {
    let a = albedo.clamp(0.0, 1.0);
    let t = a - 0.8;
    1.9 - a + 3.5 * t * t
}

/// Burley profile shape parameter `d` (m) from diffuse surface albedo `A` and
/// diffusion mean free path `mfp` (m): `d = mfp / s(A)`.
pub fn burley_d(albedo: f64, mfp: f64) -> f64 {
    if !mfp.is_finite() || mfp <= 0.0 {
        return 0.0;
    }
    mfp / burley_scaling(albedo)
}

/// Semi-infinite diffuse surface reflectance `A(α)` from reduced
/// single-scattering albedo `α ∈ [0, 1]` under diffuse illumination
/// (van de Hulst 1980; Christensen & Burley 2015):
///
/// ```text
/// s = √(1 - α),   A(α) = (1 - s)(1 - 0.139 s) / (1 + 1.170 s)
/// ```
pub fn albedo_from_single_scatter(alpha: f64) -> f64 {
    let a = alpha.clamp(0.0, 1.0);
    if a <= 0.0 {
        return 0.0;
    }
    if a >= 1.0 {
        return 1.0;
    }
    let s = float::sqrt((1.0 - a).max(0.0));
    ((1.0 - s) * (1.0 - 0.139 * s) / (1.0 + 1.170 * s)).clamp(0.0, 1.0)
}

/// Chiang, Kutz & Burley (2016) inverse fit mapping desired diffuse surface
/// albedo `A ∈ [0, 1]` to reduced single-scattering albedo `α(A)`:
///
/// ```text
/// α(A) = 1 - exp(-5.09406 A + 2.61188 A² - 4.31805 A³)
/// ```
pub fn single_scatter_from_albedo(albedo: f64) -> f64 {
    let a = albedo.clamp(0.0, 1.0);
    if a <= 0.0 {
        return 0.0;
    }
    if a >= 1.0 {
        return 1.0;
    }
    let poly = -5.09406 * a + 2.61188 * a * a - 4.31805 * a * a * a;
    (1.0 - float::exp(poly)).clamp(0.0, 1.0)
}

/// Semi-infinite diffuse surface albedo from transport mean free path
/// `mfp = 1 / σ_t'` (m) and absorption coefficient `sigma_a` (`m⁻¹`) via
/// Christensen & Burley's fit: `α' = clamp(1 - σ_a · mfp, 0, 1)`.
pub fn albedo_from_mfp(mfp: f64, sigma_a: f64) -> f64 {
    if !mfp.is_finite() || !sigma_a.is_finite() || mfp <= 0.0 {
        return 0.0;
    }
    let alpha = (1.0 - sigma_a.max(0.0) * mfp).clamp(0.0, 1.0);
    albedo_from_single_scatter(alpha)
}

/// Semi-infinite diffuse surface albedo from scattering coefficient `sigma_s`
/// (`m⁻¹`), absorption `sigma_a` (`m⁻¹`) and phase asymmetry `g ∈ (-1, 1)`
/// using similarity theory `σ_s' = (1 - g) σ_s`.
pub fn albedo_from_coefficients(sigma_s: f64, sigma_a: f64, g: f64) -> f64 {
    let g = g.clamp(-MAX_G, MAX_G);
    let ss_p = sigma_s.max(0.0) * (1.0 - g);
    let sa = sigma_a.max(0.0);
    let st_p = ss_p + sa;
    if st_p <= 0.0 {
        return 0.0;
    }
    albedo_from_single_scatter(ss_p / st_p)
}

/// Converts measured diffusion mean free path `mfp = 1 / σ_tr` (m), reduced
/// single-scattering albedo `alpha` (`α' ∈ [0, 1)`), and phase asymmetry
/// `g ∈ (-1, 1)` into volume scattering and absorption coefficients
/// `(sigma_s, sigma_a)` in `m⁻¹` for the volumetric random walk:
///
/// ```text
/// σ_t' = 1 / (mfp · √(3 (1 - α')))
/// σ_s' = α' · σ_t',   σ_a = (1 - α') · σ_t',   σ_s = σ_s' / (1 - g)
/// ```
pub fn coefficients_from_mfp_albedo(
    mfp: [f64; 3],
    single_scatter_albedo: [f64; 3],
    g: f64,
) -> ([f64; 3], [f64; 3]) {
    let g = g.clamp(-MAX_G, MAX_G);
    let inv_1_minus_g = 1.0 / (1.0 - g);
    let mut sigma_s = [0.0; 3];
    let mut sigma_a = [0.0; 3];
    for c in 0..3 {
        let l = mfp[c];
        if !l.is_finite() || l <= 0.0 {
            continue;
        }
        let a = single_scatter_albedo[c].clamp(0.0, 0.999_999);
        let one_minus_a = (1.0 - a).max(1e-6);
        let sigma_t_prime = 1.0 / (l * float::sqrt(3.0 * one_minus_a));
        let sigma_s_prime = a * sigma_t_prime;
        sigma_a[c] = one_minus_a * sigma_t_prime;
        sigma_s[c] = sigma_s_prime * inv_1_minus_g;
    }
    (sigma_s, sigma_a)
}

/// Henyey–Greenstein phase function `p(cos θ, g)` per steradian:
///
/// ```text
/// p(μ, g) = (1 - g²) / (4 π · (1 + g² - 2 g μ)^(3/2))
/// ```
///
/// Integrates to `1` over the unit sphere and has mean cosine `∫ μ p dω = g`.
pub fn hg_phase(cos_theta: f64, g: f64) -> f64 {
    let g = g.clamp(-MAX_G, MAX_G);
    let mu = cos_theta.clamp(-1.0, 1.0);
    let denom = (1.0 + g * g - 2.0 * g * mu).max(1e-12);
    (1.0 - g * g) / (4.0 * PI * denom * float::sqrt(denom))
}

/// Exact inverse-CDF cosine of the scattering angle `cos θ` for the
/// Henyey–Greenstein phase function given uniform `u ∈ [0, 1)`.
pub fn hg_sample_cos_theta(g: f64, u: f64) -> f64 {
    let g = g.clamp(-MAX_G, MAX_G);
    let u = u.clamp(0.0, 1.0);
    if float::abs(g) < 1e-4 {
        return 1.0 - 2.0 * u;
    }
    let s = (1.0 - g * g) / (1.0 - g + 2.0 * g * u);
    ((1.0 + g * g - s * s) / (2.0 * g)).clamp(-1.0, 1.0)
}

/// Importance-samples a scattered unit direction from the Henyey–Greenstein
/// phase function with asymmetry `g` around incoming unit travel direction
/// `dir`.
pub fn hg_sample(g: f64, dir: Vec3, rng: &mut Rng) -> Vec3 {
    let cos_theta = hg_sample_cos_theta(g, rng.next_f64());
    let sin_theta = float::sqrt((1.0 - cos_theta * cos_theta).max(0.0));
    let phi = 2.0 * PI * rng.next_f64();
    let (s_phi, c_phi) = float::sin_cos(phi);
    let (t, b) = basis(dir);
    (t * (sin_theta * c_phi) + b * (sin_theta * s_phi) + dir * cos_theta)
        .normalize()
        .unwrap_or(dir)
}

/// 1D separable Burley kernel `K(x, d) = (exp(-|x|/d) + exp(-|x|/(3 d))) / (8 d)`
/// used by `site/js/shaders/sss.frag`. Integrates to `1` over `(-∞, ∞)`.
pub fn burley_separable_kernel(x: f64, d: f64) -> f64 {
    if !x.is_finite() || !d.is_finite() || d <= 0.0 {
        return 0.0;
    }
    let ax = float::abs(x);
    let inv_d = 1.0 / d;
    (float::exp(-ax * inv_d) + float::exp(-ax * inv_d / 3.0)) / (8.0 * d)
}

/// Thin-object back-lit transmission transmittance `T(thickness, d)` per
/// channel, given by the complementary Burley radial CDF
/// `1 - F(thickness, d) = 1/4 exp(-t/d) + 3/4 exp(-t/(3 d))` (port of the
/// thin-transmission factor in `site/js/shaders/pbr.frag`).
pub fn thin_transmittance(thickness: f64, d: [f64; 3]) -> [f64; 3] {
    let t = thickness.max(0.0);
    let mut out = [0.0; 3];
    for c in 0..3 {
        if d[c] > 0.0 && d[c].is_finite() {
            out[c] = 1.0 - burley_cdf(t, d[c]);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Numerical integral `∫₀^∞ R(r, d) · 2πr dr` of Burley's normalised
    /// diffusion profile must equal `1.0 ± 1e-3` across a range of shape
    /// parameters `d`.
    #[test]
    fn burley_profile_integrates_to_one() {
        for d in [0.001, 0.005, 0.02, 0.5] {
            // Composite midpoint quadrature out to 40·d where tail < 1e-6.
            let r_max = 40.0 * d;
            let n = 40_000;
            let dr = r_max / n as f64;
            let mut integral = 0.0;
            for i in 0..n {
                let r = (i as f64 + 0.5) * dr;
                integral += burley_profile(r, d) * (2.0 * PI * r) * dr;
            }
            assert!(
                (integral - 1.0).abs() <= 1e-3,
                "d={d}: ∫ R(r,d) 2πr dr = {integral:.6} (expected 1.0 ± 1e-3)"
            );
        }
        assert_eq!(burley_profile(0.0, 0.01), 0.0);
        assert_eq!(burley_profile(-1.0, 0.01), 0.0);
        assert_eq!(burley_profile(0.01, 0.0), 0.0);
        assert_eq!(burley_profile(f64::NAN, 0.01), 0.0);
    }

    /// Henyey–Greenstein phase function integrates to `1.0 ± 1e-3` over the
    /// unit sphere (`∫_{-1}^1 p(μ, g) · 2π dμ = 1`) at `g = 0.8` (and other `g`).
    #[test]
    fn hg_phase_normalised() {
        let n = 20_000;
        let dmu = 2.0 / n as f64;
        for g in [0.8, 0.0, -0.6, 0.95] {
            let mut integral = 0.0;
            for i in 0..n {
                let mu = -1.0 + (i as f64 + 0.5) * dmu;
                integral += hg_phase(mu, g) * 2.0 * PI * dmu;
            }
            assert!(
                (integral - 1.0).abs() <= 1e-3,
                "g={g}: ∫ p dω = {integral:.6} (expected 1.0 ± 1e-3)"
            );
        }
    }

    /// The mean cosine `∫ μ p(μ, g) dω` of the Henyey–Greenstein phase function
    /// (both analytically integrated and via [`hg_sample`] Monte Carlo sampling)
    /// must equal `g = 0.8 ± 1e-3`.
    #[test]
    fn hg_mean_cosine_is_g() {
        let g = 0.8;
        let n = 20_000;
        let dmu = 2.0 / n as f64;
        let mut mean_quad = 0.0;
        for i in 0..n {
            let mu = -1.0 + (i as f64 + 0.5) * dmu;
            mean_quad += mu * hg_phase(mu, g) * 2.0 * PI * dmu;
        }
        assert!(
            (mean_quad - g).abs() <= 1e-3,
            "quadrature mean cosine = {mean_quad:.6} (expected {g} ± 1e-3)"
        );

        // Also check the inverse-CDF sampler `hg_sample` against the same g.
        let mut rng = Rng::new(0x47_5A11_91E0_0001);
        let dir = Vec3::new(0.3, 0.8, -0.5).normalize().unwrap();
        let samples = 200_000;
        let mut sum_cos = 0.0;
        for _ in 0..samples {
            let out = hg_sample(g, dir, &mut rng);
            assert!((out.length() - 1.0).abs() < 1e-6);
            sum_cos += out.dot(dir);
        }
        let mean_mc = sum_cos / samples as f64;
        assert!(
            (mean_mc - g).abs() <= 2e-3,
            "Monte Carlo mean cosine = {mean_mc:.6} (expected {g} ± 2e-3)"
        );
    }

    /// `burley_cdf_inverse` is the exact inverse of `burley_cdf` across `(0, 1)`,
    /// and handles boundary/invalid inputs gracefully.
    #[test]
    fn burley_cdf_and_inverse_round_trip() {
        let d = 0.0085;
        for u in [0.01, 0.1, 0.25, 0.5, 0.75, 0.9, 0.99, 0.999] {
            let r = burley_cdf_inverse(u, d);
            let u_back = burley_cdf(r, d);
            assert!((u_back - u).abs() < 1e-9, "u={u}: r={r}, cdf(r)={u_back}");
        }
        assert_eq!(burley_cdf(0.0, d), 0.0);
        assert_eq!(burley_cdf(-1.0, d), 0.0);
        assert_eq!(burley_cdf_inverse(0.0, d), 0.0);
        assert_eq!(burley_cdf_inverse(-0.5, d), 0.0);
        assert_eq!(burley_cdf_inverse(0.5, 0.0), 0.0);
        assert_eq!(burley_cdf_inverse(f64::NAN, d), 0.0);
    }

    /// Christensen–Burley scaling, `burley_d`, single-scatter albedo round-trip,
    /// `albedo_from_mfp`, `albedo_from_coefficients`, and `coefficients_from_mfp_albedo`
    /// satisfy physical monotonicity and self-consistency.
    #[test]
    fn albedo_and_coefficient_conversions_are_consistent() {
        // Scaling factor `s(A)` is positive and finite over [0, 1].
        for a in [0.0, 0.25, 0.5, 0.8, 1.0] {
            let s = burley_scaling(a);
            assert!(s > 0.5 && s < 5.0, "s({a}) = {s}");
        }
        assert_eq!(burley_d(0.8, 0.0), 0.0);
        assert_eq!(burley_d(0.8, -0.01), 0.0);
        assert!((burley_d(0.8, 0.011) - 0.01).abs() < 1e-12);

        // `albedo_from_single_scatter` (van de Hulst 1980, index-matched) and
        // `single_scatter_from_albedo` (Chiang et al. 2016, dielectric boundary)
        // are both strictly monotonic over [0, 1] and satisfy exact endpoints.
        assert_eq!(albedo_from_single_scatter(0.0), 0.0);
        assert_eq!(albedo_from_single_scatter(1.0), 1.0);
        assert_eq!(single_scatter_from_albedo(0.0), 0.0);
        assert_eq!(single_scatter_from_albedo(1.0), 1.0);
        // Spot-check van de Hulst fit at α = 0.9: (1 - √0.1)(1 - 0.139√0.1)/(1 + 1.170√0.1) ≈ 0.47717.
        assert!((albedo_from_single_scatter(0.9) - 0.47717).abs() < 1e-4);
        let mut prev_alpha = 0.0;
        let mut prev_albedo = 0.0;
        for a in [0.1, 0.3, 0.5, 0.75, 0.9, 0.98] {
            let alpha = single_scatter_from_albedo(a);
            let a_back = albedo_from_single_scatter(alpha);
            assert!(alpha > prev_alpha && alpha < 1.0, "a={a}: alpha={alpha}");
            assert!(a_back > prev_albedo && a_back < 1.0, "a={a}: back={a_back}");
            // Because internal Fresnel reflection traps light, a dielectric needs
            // slightly higher single-scattering albedo α than index-matched to
            // reach the same diffuse reflectance A.
            assert!(alpha > a, "a={a}: alpha={alpha}");
            prev_alpha = alpha;
            prev_albedo = a_back;
        }

        // `albedo_from_mfp` decreases with higher absorption and handles invalid mfp.
        assert_eq!(albedo_from_mfp(0.0, 1.0), 0.0);
        assert_eq!(albedo_from_mfp(f64::NAN, 1.0), 0.0);
        let a_low_abs = albedo_from_mfp(0.01, 1.0);
        let a_high_abs = albedo_from_mfp(0.01, 20.0);
        assert!(a_low_abs > a_high_abs && a_high_abs > 0.0);

        // `coefficients_from_mfp_albedo` -> `albedo_from_coefficients` recovers diffuse albedo.
        let mfp = [0.00851, 0.00556, 0.00395];
        let alpha = [0.99, 0.95, 0.85];
        let g = 0.7;
        let (sigma_s, sigma_a) = coefficients_from_mfp_albedo(mfp, alpha, g);
        for c in 0..3 {
            assert!(sigma_s[c] > 0.0 && sigma_a[c] > 0.0);
            let recovered = albedo_from_coefficients(sigma_s[c], sigma_a[c], g);
            let expected = albedo_from_single_scatter(alpha[c]);
            assert!(
                (recovered - expected).abs() < 1e-6,
                "ch={c}: recovered={recovered}, expected={expected}"
            );
        }
        assert_eq!(albedo_from_coefficients(0.0, 0.0, 0.5), 0.0);
        assert_eq!(
            coefficients_from_mfp_albedo([0.0, -1.0, f64::NAN], alpha, 0.5),
            ([0.0; 3], [0.0; 3])
        );
    }

    /// 1D separable Burley kernel integrates to `1.0 ± 1e-3` over `(-∞, ∞)`,
    /// and `thin_transmittance` decreases monotonically from 1 at thickness 0
    /// toward 0 at large thickness.
    #[test]
    fn separable_kernel_and_thin_transmittance_behave_physically() {
        let d = 0.01;
        let x_max = 40.0 * d;
        let n = 40_000;
        let dx = (2.0 * x_max) / n as f64;
        let mut sum = 0.0;
        for i in 0..n {
            let x = -x_max + (i as f64 + 0.5) * dx;
            sum += burley_separable_kernel(x, d) * dx;
        }
        assert!((sum - 1.0).abs() <= 1e-3, "1D kernel integral = {sum:.6}");
        assert_eq!(burley_separable_kernel(0.0, 0.0), 0.0);
        assert_eq!(burley_separable_kernel(f64::NAN, d), 0.0);

        // Isotropic HG sampling hits the |g| < 1e-4 branch cleanly.
        assert!((hg_sample_cos_theta(0.0, 0.0) - 1.0).abs() < 1e-12);
        assert!((hg_sample_cos_theta(0.0, 0.5)).abs() < 1e-12);
        assert!((hg_sample_cos_theta(0.0, 1.0) + 1.0).abs() < 1e-12);

        // Thin-object transmittance: T(0) = 1, red transmits more than blue for skin.
        let skin_d = [0.00367, 0.00137, 0.00068];
        let t0 = thin_transmittance(0.0, skin_d);
        let t_thin = thin_transmittance(0.005, skin_d);
        let t_thick = thin_transmittance(0.030, skin_d);
        assert_eq!(t0, [1.0; 3]);
        assert!(t_thin[0] > t_thin[1] && t_thin[1] > t_thin[2]);
        for c in 0..3 {
            assert!(t_thin[c] > t_thick[c] && t_thick[c] >= 0.0);
        }
        assert_eq!(thin_transmittance(0.01, [0.0, -1.0, f64::NAN]), [0.0; 3]);
    }
}
