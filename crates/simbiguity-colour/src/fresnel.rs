//! Exact Fresnel reflectance for dielectrics and absorbing conductors
//! (`n + i·k`), plus Airy thin-film interference across the visible spectrum.
//!
//! - [`dielectric_fresnel_sp`] / [`dielectric_fresnel`]: exact Snell + Fresnel
//!   equations for air onto a lossless dielectric (`n`), including Brewster's
//!   angle where `R_p = 0`.
//! - [`conductor_fresnel_sp`] / [`conductor_fresnel`]: exact Born & Wolf
//!   equations for air onto an absorbing conductor (`n + i·k`).
//! - [`thin_film_reflectance_nm`] / [`thin_film_reflectance`]: exact Airy
//!   summation of all internal reflections in a lossless dielectric film over
//!   either a dielectric or metallic substrate.

use simbiguity_math::float;

use crate::cie::surface_xyz;
use crate::spectrum::{Spectrum, SAMPLES};

/// Complex refractive index `n + i·k` sampled across the 81 visible
/// wavelengths (`380–780 nm` in `5 nm` steps).
///
/// `n(λ)` is the real refractive index and `k(λ)` is the extinction
/// coefficient (`0` for a lossless dielectric, large for a metal).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ComplexIndex {
    /// Real refractive index `n(λ)` at each sample wavelength.
    pub n: Spectrum,
    /// Extinction coefficient `k(λ)` at each sample wavelength.
    pub k: Spectrum,
}

impl ComplexIndex {
    /// A complex-index table from its `n(λ)` and `k(λ)` spectra.
    pub const fn new(n: Spectrum, k: Spectrum) -> ComplexIndex {
        ComplexIndex { n, k }
    }

    /// Builds a table by linearly interpolating measured `(wavelength_nm, n, k)`
    /// control points (sorted by ascending wavelength) onto the 81 visible
    /// samples. Outside the endpoints the nearest endpoint is clamped.
    pub fn from_control_points(points: &[(f64, f64, f64)]) -> ComplexIndex {
        let mut n_vals = [1.0; SAMPLES];
        let mut k_vals = [0.0; SAMPLES];
        if !points.is_empty() {
            for i in 0..SAMPLES {
                let nm = Spectrum::wavelength(i);
                let (n, k) = interp_nk(points, nm);
                n_vals[i] = n;
                k_vals[i] = k;
            }
        }
        ComplexIndex {
            n: Spectrum::new(n_vals),
            k: Spectrum::new(k_vals),
        }
    }

    /// Interpolated `(n, k)` at wavelength `nm` (nanometres).
    pub fn at(&self, nm: f64) -> (f64, f64) {
        (self.n.at(nm), self.k.at(nm))
    }

    /// Exact unpolarised conductor Fresnel reflectance across all 81
    /// wavelengths for light arriving from air at angle `cos_theta`.
    pub fn fresnel_spectrum(&self, cos_theta: f64) -> Spectrum {
        let mut values = [0.0; SAMPLES];
        for (i, v) in values.iter_mut().enumerate() {
            *v = conductor_fresnel(self.n.values[i], self.k.values[i], cos_theta);
        }
        Spectrum { values }
    }

    /// Exact conductor Fresnel reflectance integrated under CIE D65 daylight
    /// to linear sRGB (clamped to `0..=1` per channel).
    pub fn fresnel_linear_srgb(&self, cos_theta: f64) -> [f64; 3] {
        spectrum_to_linear_srgb(&self.fresnel_spectrum(cos_theta))
    }

    /// Exact Airy thin-film reflectance spectrum for a lossless dielectric film
    /// (`n_film`, thickness `thickness_nm`) sitting over this substrate at
    /// air incidence `cos_theta`.
    pub fn thin_film_spectrum(&self, n_film: f64, thickness_nm: f64, cos_theta: f64) -> Spectrum {
        let mut values = [0.0; SAMPLES];
        for (i, v) in values.iter_mut().enumerate() {
            *v = thin_film_reflectance_nm(
                Spectrum::wavelength(i),
                n_film,
                thickness_nm,
                self.n.values[i],
                self.k.values[i],
                cos_theta,
            );
        }
        Spectrum { values }
    }

    /// Exact Airy thin-film reflectance over this substrate integrated under
    /// CIE D65 daylight to linear sRGB (clamped to `0..=1` per channel).
    pub fn thin_film_linear_srgb(
        &self,
        n_film: f64,
        thickness_nm: f64,
        cos_theta: f64,
    ) -> [f64; 3] {
        spectrum_to_linear_srgb(&self.thin_film_spectrum(n_film, thickness_nm, cos_theta))
    }
}

/// Linearly interpolates `(nm, n, k)` from sorted control points.
pub(crate) fn interp_nk(points: &[(f64, f64, f64)], nm: f64) -> (f64, f64) {
    if points.is_empty() {
        return (1.0, 0.0);
    }
    if nm <= points[0].0 || points.len() == 1 {
        return (points[0].1, points[0].2);
    }
    let last = points[points.len() - 1];
    if nm >= last.0 {
        return (last.1, last.2);
    }
    for w in points.windows(2) {
        let (w0, n0, k0) = w[0];
        let (w1, n1, k1) = w[1];
        if nm <= w1 {
            let span = w1 - w0;
            if span <= 0.0 {
                return (n0, k0);
            }
            let t = (nm - w0) / span;
            return (n0 + t * (n1 - n0), k0 + t * (k1 - k0));
        }
    }
    (last.1, last.2)
}

/// Integrates a reflectance `Spectrum` under CIE D65 daylight into clamped
/// linear sRGB (`0..=1`).
pub fn spectrum_to_linear_srgb(reflectance: &Spectrum) -> [f64; 3] {
    let d65 = Spectrum::d65();
    let Ok(xyz) = surface_xyz(reflectance, &d65) else {
        return [0.0; 3];
    };
    xyz.to_linear_srgb().map(|c| c.clamp(0.0, 1.0))
}

/// Small internal complex number (`re + i·im`) for exact Fresnel and Airy
/// amplitude calculations.
#[derive(Clone, Copy)]
struct C64 {
    re: f64,
    im: f64,
}

impl C64 {
    const fn new(re: f64, im: f64) -> C64 {
        C64 { re, im }
    }

    const fn real(re: f64) -> C64 {
        C64 { re, im: 0.0 }
    }

    fn add(self, o: C64) -> C64 {
        C64::new(self.re + o.re, self.im + o.im)
    }

    fn sub(self, o: C64) -> C64 {
        C64::new(self.re - o.re, self.im - o.im)
    }

    fn mul(self, o: C64) -> C64 {
        C64::new(
            self.re * o.re - self.im * o.im,
            self.re * o.im + self.im * o.re,
        )
    }

    fn div(self, o: C64) -> C64 {
        let d = o.re * o.re + o.im * o.im;
        if d <= 1e-30 {
            return C64::real(0.0);
        }
        C64::new(
            (self.re * o.re + self.im * o.im) / d,
            (self.im * o.re - self.re * o.im) / d,
        )
    }

    fn norm_sq(self) -> f64 {
        self.re * self.re + self.im * self.im
    }

    /// Principal square root with `re ≥ 0` (and `im ≥ 0` when `im ≥ 0`), so
    /// wave attenuation inside an absorbing conductor (`k ≥ 0`) stays physical.
    fn sqrt_principal(self) -> C64 {
        let r = float::sqrt(self.re * self.re + self.im * self.im);
        let u = float::sqrt((0.5 * (r + self.re)).max(0.0));
        let v = float::sqrt((0.5 * (r - self.re)).max(0.0));
        C64::new(u, if self.im < 0.0 { -v } else { v })
    }
}

/// Exact Fresnel reflectances `(R_s, R_p)` for s- and p-polarised light moving
/// from air (`n₀ = 1`) onto a lossless dielectric of refractive index `n` at
/// incident angle cosine `cos_theta`.
///
/// At Brewster's angle (`θ_B = arctan n`), `R_p = 0`.
pub fn dielectric_fresnel_sp(n: f64, cos_theta: f64) -> (f64, f64) {
    let cos_i = cos_theta.clamp(0.0, 1.0);
    if !(n.is_finite() && n > 0.0) {
        return (1.0, 1.0);
    }
    let sin2_i = (1.0 - cos_i * cos_i).max(0.0);
    let sin2_t = sin2_i / (n * n);
    if sin2_t >= 1.0 {
        return (1.0, 1.0);
    }
    let cos_t = float::sqrt((1.0 - sin2_t).max(0.0));
    let rs = (cos_i - n * cos_t) / (cos_i + n * cos_t);
    let rp = (n * cos_i - cos_t) / (n * cos_i + cos_t);
    (rs * rs, rp * rp)
}

/// Exact unpolarised Fresnel reflectance `½ (R_s + R_p)` for light moving from
/// air (`n₀ = 1`) onto a lossless dielectric of refractive index `n` at
/// incident angle cosine `cos_theta`.
pub fn dielectric_fresnel(n: f64, cos_theta: f64) -> f64 {
    let (rs, rp) = dielectric_fresnel_sp(n, cos_theta);
    0.5 * (rs + rp)
}

/// Exact Born & Wolf conductor Fresnel reflectances `(R_s, R_p)` for s- and
/// p-polarised light arriving from air (`n₀ = 1`) onto a medium with complex
/// refractive index `n + i·k` at angle cosine `cos_theta`.
pub fn conductor_fresnel_sp(n: f64, k: f64, cos_theta: f64) -> (f64, f64) {
    let cos_i = cos_theta.clamp(0.0, 1.0);
    if cos_i <= 0.0 {
        return (1.0, 1.0);
    }
    let sin2_i = (1.0 - cos_i * cos_i).max(0.0);
    let n_hat = C64::new(n.max(0.0), k.max(0.0));
    let n2 = n_hat.mul(n_hat);
    let g = C64::new(n2.re - sin2_i, n2.im).sqrt_principal();
    let ci = C64::real(cos_i);
    let rs = ci.sub(g).div(ci.add(g)).norm_sq().clamp(0.0, 1.0);
    let n2_ci = C64::new(n2.re * cos_i, n2.im * cos_i);
    let rp = n2_ci.sub(g).div(n2_ci.add(g)).norm_sq().clamp(0.0, 1.0);
    (rs, rp)
}

/// Exact unpolarised conductor Fresnel reflectance `½ (R_s + R_p)` (Born &
/// Wolf) for light arriving from air (`n₀ = 1`) onto a medium with complex
/// refractive index `n + i·k` at angle cosine `cos_theta`.
pub fn conductor_fresnel(n: f64, k: f64, cos_theta: f64) -> f64 {
    let (rs, rp) = conductor_fresnel_sp(n, k, cos_theta);
    0.5 * (rs + rp)
}

/// Exact Airy thin-film unpolarised reflectance at a single wavelength
/// `wavelength_nm` (nm) for a lossless dielectric film (`n_film`, thickness
/// `thickness_nm` nm) between air (`n₀ = 1`) and a substrate with complex
/// index `n_base + i·k_base` at air incident angle cosine `cos_theta`.
///
/// Sums all internal reflections in the film analytically:
/// `r = (r₀₁ + r₁₂ e^{iφ}) / (1 + r₀₁ r₁₂ e^{iφ})` with phase
/// `φ = 4π n_film d cos θ₁ / λ`, averaged over s and p polarisations.
pub fn thin_film_reflectance_nm(
    wavelength_nm: f64,
    n_film: f64,
    thickness_nm: f64,
    n_base: f64,
    k_base: f64,
    cos_theta: f64,
) -> f64 {
    let cos_0 = cos_theta.clamp(0.0, 1.0);
    if cos_0 <= 0.0 {
        return 1.0;
    }
    if !(thickness_nm.is_finite() && thickness_nm > 0.0) || !(n_film.is_finite() && n_film > 0.0) {
        return conductor_fresnel(n_base, k_base, cos_0);
    }
    let lambda = wavelength_nm.max(1.0);
    let sin2_0 = (1.0 - cos_0 * cos_0).max(0.0);
    let sin2_1 = sin2_0 / (n_film * n_film);
    if sin2_1 >= 1.0 {
        return 1.0;
    }
    let cos_1 = float::sqrt((1.0 - sin2_1).max(0.0));

    let n2 = C64::new(n_base.max(0.0), k_base.max(0.0));
    let n2_sq = n2.mul(n2);
    let g2 = C64::new(n2_sq.re - sin2_0, n2_sq.im).sqrt_principal();

    let n1_c1 = C64::real(n_film * cos_1);
    let r01_s = C64::real((cos_0 - n_film * cos_1) / (cos_0 + n_film * cos_1));
    let r12_s = n1_c1.sub(g2).div(n1_c1.add(g2));

    let r01_p = C64::real((n_film * cos_0 - cos_1) / (n_film * cos_0 + cos_1));
    let n2_sq_c1 = C64::new(n2_sq.re * cos_1, n2_sq.im * cos_1);
    let n1_g2 = C64::new(n_film * g2.re, n_film * g2.im);
    let r12_p = n2_sq_c1.sub(n1_g2).div(n2_sq_c1.add(n1_g2));

    let phi = 4.0 * core::f64::consts::PI * n_film * thickness_nm * cos_1 / lambda;
    let (sin_p, cos_p) = float::sin_cos(phi);
    let phase = C64::new(cos_p, sin_p);

    let airy = |r01: C64, r12: C64| -> f64 {
        let r12_e = r12.mul(phase);
        let num = r01.add(r12_e);
        let den = C64::real(1.0).add(r01.mul(r12_e));
        if den.norm_sq() <= 1e-30 {
            1.0
        } else {
            num.div(den).norm_sq().clamp(0.0, 1.0)
        }
    };

    0.5 * (airy(r01_s, r12_s) + airy(r01_p, r12_p))
}

/// Exact Airy thin-film reflectance across all 81 visible wavelengths
/// (`380–780 nm`) for a dielectric film of refractive index `n_film` and
/// thickness `thickness_nm` (nm) over a constant-index substrate
/// `n_base + i·k_base`, viewed from air at angle cosine `cos_theta`.
pub fn thin_film_reflectance(
    n_film: f64,
    thickness_nm: f64,
    n_base: f64,
    k_base: f64,
    cos_theta: f64,
) -> Spectrum {
    Spectrum::from_fn(|nm| {
        thin_film_reflectance_nm(nm, n_film, thickness_nm, n_base, k_base, cos_theta)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Acceptance test: gold at 550 nm (n = 0.43, k = 2.46) has exact normal
    /// reflectance ((n-1)^2 + k^2) / ((n+1)^2 + k^2) = 0.788 ± 0.002.
    #[test]
    fn conductor_fresnel_gold_550nm_normal() {
        let r = conductor_fresnel(0.43, 2.46, 1.0);
        assert!(
            (r - 0.788).abs() <= 0.002,
            "expected 0.788 ± 0.002, got {r}"
        );
        let (rs, rp) = conductor_fresnel_sp(0.43, 2.46, 1.0);
        assert!(
            (rs - rp).abs() < 1e-12,
            "normal incidence is polarisation-invariant"
        );
    }

    /// Acceptance test: lossless glass (n = 1.5) reflects exactly 4% head-on.
    #[test]
    fn dielectric_fresnel_glass_normal() {
        let r = dielectric_fresnel(1.5, 1.0);
        assert!((r - 0.04).abs() <= 1e-6, "expected 0.04 ± 1e-6, got {r}");
    }

    /// Acceptance test: at Brewster's angle arctan(1.5) ≈ 56.31°, p-polarised
    /// dielectric reflectance vanishes while s-polarised reflectance stays positive.
    #[test]
    fn dielectric_brewster_angle_p_is_zero() {
        let mut best_deg = 0.0;
        let mut best_rp = f64::INFINITY;
        for step in 0..=9000 {
            let deg = step as f64 * 0.01;
            let cos_theta = deg.to_radians().cos();
            let (_rs, rp) = dielectric_fresnel_sp(1.5, cos_theta);
            if rp < best_rp {
                best_rp = rp;
                best_deg = deg;
            }
        }
        assert!(
            (best_deg - 56.31).abs() <= 0.01,
            "Brewster angle expected 56.31° ± 0.01°, got {best_deg}°"
        );
        assert!(
            best_rp < 1e-6,
            "R_p at Brewster angle must be ~0, got {best_rp}"
        );
        let brewster_cos = 1.5_f64.atan().cos();
        let (rs, rp) = dielectric_fresnel_sp(1.5, brewster_cos);
        assert!(rp < 1e-12 && rs > 0.1);
    }

    /// Acceptance test: at grazing incidence (cos θ = 0), every conductor
    /// reflects 1.0 ± 1e-6 regardless of its optical constants.
    #[test]
    fn conductor_fresnel_grazing_is_one() {
        for (n, k) in [(0.43, 2.46), (0.06, 3.59), (2.90, 2.93), (1.50, 0.0)] {
            let r = conductor_fresnel(n, k, 0.0);
            assert!(
                (r - 1.0).abs() <= 1e-6,
                "expected 1.0 ± 1e-6 at grazing for ({n},{k}), got {r}"
            );
        }
    }

    /// Acceptance test: a free-standing soap film (n = 1.33, d = 100 nm) in air
    /// has its first constructive interference peak at λ = 4 n d = 532 nm ± 2 nm.
    #[test]
    fn soap_film_first_bright_reflection_wavelength() {
        let mut peak_nm = 380.0;
        let mut peak_r = -1.0;
        for nm_i in 380..=780 {
            let nm = nm_i as f64;
            let r = thin_film_reflectance_nm(nm, 1.33, 100.0, 1.0, 0.0, 1.0);
            if r > peak_r {
                peak_r = r;
                peak_nm = nm;
            }
        }
        assert!(
            (peak_nm - 532.0).abs() <= 2.0,
            "expected first bright peak at 532 nm ± 2 nm, got {peak_nm} nm (R={peak_r})"
        );
    }

    /// Zero thickness reduces Airy thin-film reflectance to bare substrate
    /// Fresnel, and dielectric Fresnel agrees with conductor Fresnel at k = 0.
    #[test]
    fn thin_film_zero_thickness_matches_bare_substrate() {
        for cos_theta in [1.0, 0.7, 0.25, 0.0] {
            let bare = conductor_fresnel(0.43, 2.46, cos_theta);
            let film0 = thin_film_reflectance_nm(550.0, 2.4, 0.0, 0.43, 2.46, cos_theta);
            assert!(
                (bare - film0).abs() < 1e-12,
                "{cos_theta}: {bare} vs {film0}"
            );

            let d_f = dielectric_fresnel(1.5, cos_theta);
            let c_f = conductor_fresnel(1.5, 0.0, cos_theta);
            assert!((d_f - c_f).abs() < 1e-10, "{cos_theta}: {d_f} vs {c_f}");
        }
    }

    /// ComplexIndex interpolates control points, clamps out-of-range wavelengths,
    /// and converts flat reflectance spectra cleanly to linear sRGB.
    #[test]
    fn complex_index_and_spectrum_to_linear_srgb_behave_cleanly() {
        let idx = ComplexIndex::from_control_points(&[(400.0, 1.0, 2.0), (700.0, 2.0, 5.0)]);
        let (n_mid, k_mid) = idx.at(550.0);
        assert!((n_mid - 1.5).abs() < 1e-9 && (k_mid - 3.5).abs() < 1e-9);
        assert_eq!(idx.at(380.0), (1.0, 2.0));
        assert_eq!(idx.at(780.0), (2.0, 5.0));

        let spec = idx.fresnel_spectrum(1.0);
        assert!(spec
            .values
            .iter()
            .all(|&r| (0.0..=1.0).contains(&r) && r > 0.3));
        let tf_spec = idx.thin_film_spectrum(1.5, 100.0, 1.0);
        assert!(tf_spec.values.iter().all(|&r| (0.0..=1.0).contains(&r)));
        let soap_spec = thin_film_reflectance(1.33, 100.0, 1.0, 0.0, 1.0);
        assert!(soap_spec.at(532.0) > soap_spec.at(400.0));

        let white = spectrum_to_linear_srgb(&Spectrum::constant(1.0));
        for c in white {
            assert!(
                (c - 1.0).abs() < 1e-3,
                "white reflectance should map to ~1.0, got {white:?}"
            );
        }
        let black = spectrum_to_linear_srgb(&Spectrum::constant(0.0));
        assert_eq!(black, [0.0, 0.0, 0.0]);
    }
}
