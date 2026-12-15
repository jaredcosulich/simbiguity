//! Thin-film Airy interference colours and Newton's colour sequence for
//! free-standing soap films in air.
//!
//! All spectral reflectance and CIE colourimetry reuse `simbiguity-colour`
//! (`thin_film_reflectance`, `thin_film_reflectance_nm`, `surface_xyz`,
//! `Spectrum::d65`).

use alloc::vec::Vec;

use simbiguity_colour::cie::surface_xyz;
use simbiguity_colour::fresnel::{thin_film_reflectance, thin_film_reflectance_nm};
use simbiguity_colour::spectrum::Spectrum;
use simbiguity_math::float;

/// Refractive index of a dilute aqueous surfactant soap film (`n = 1.33`).
pub const SOAP_FILM_IOR: f64 = 1.33;

/// Typical common-black-film (CBF) equilibrium thickness (`30 nm`), stabilised
/// by electrostatic double-layer repulsion.
pub const COMMON_BLACK_FILM_NM: f64 = 30.0;

/// Typical Newton-black-film (NBF) thickness (`5 nm`), a bilayer held apart by
/// steric hydration forces.
pub const NEWTON_BLACK_FILM_NM: f64 = 5.0;

/// Airy reflectance at a single wavelength `wavelength_nm` (nm) for a
/// free-standing dielectric film (`n_film`, thickness `thickness_nm` nm) in
/// air (`n₀ = n₂ = 1.0`) at incident angle cosine `cos_theta`.
pub fn film_reflectance_nm(
    wavelength_nm: f64,
    n_film: f64,
    thickness_nm: f64,
    cos_theta: f64,
) -> f64 {
    thin_film_reflectance_nm(wavelength_nm, n_film, thickness_nm, 1.0, 0.0, cos_theta)
}

/// Exact Airy reflectance spectrum across `380–780 nm` for a free-standing
/// dielectric film (`n_film`, thickness `thickness_nm` nm) with air on both
/// sides (`n = 1.0`) at incident angle cosine `cos_theta`.
pub fn film_reflectance(n_film: f64, thickness_nm: f64, cos_theta: f64) -> Spectrum {
    thin_film_reflectance(n_film, thickness_nm, 1.0, 0.0, cos_theta)
}

/// Linear sRGB colour (`0..=1` per channel) of a free-standing soap film
/// (`n = 1.33`) of `thickness_nm` (nm) viewed at incident angle cosine
/// `cos_theta` under the given `illuminant` spectrum.
pub fn film_colour_srgb(thickness_nm: f64, cos_theta: f64, illuminant: &Spectrum) -> [f64; 3] {
    film_colour_srgb_with_ior(SOAP_FILM_IOR, thickness_nm, cos_theta, illuminant)
}

/// Linear sRGB colour (`0..=1` per channel) of a free-standing dielectric film
/// of refractive index `n_film` and `thickness_nm` (nm) at `cos_theta` under
/// `illuminant`.
pub fn film_colour_srgb_with_ior(
    n_film: f64,
    thickness_nm: f64,
    cos_theta: f64,
    illuminant: &Spectrum,
) -> [f64; 3] {
    let reflectance = film_reflectance(n_film, thickness_nm, cos_theta);
    let Ok(xyz) = surface_xyz(&reflectance, illuminant) else {
        return [0.0; 3];
    };
    xyz.to_linear_srgb().map(|c| float::clamp_f64(c, 0.0, 1.0))
}

/// Linear sRGB colour (`0..=1`) of a free-standing soap film (`n = 1.33`) under
/// CIE D65 daylight.
pub fn film_colour_d65(thickness_nm: f64, cos_theta: f64) -> [f64; 3] {
    let d65 = Spectrum::d65();
    film_colour_srgb(thickness_nm, cos_theta, &d65)
}

/// Generates Newton's interference colour sequence for a free-standing soap
/// film (`n = 1.33`) at normal incidence under CIE D65 daylight from `0 nm`
/// up to `max_nm` in increments of `step_nm`.
///
/// Each returned entry is `(thickness_nm, linear_srgb)`. Returns an empty
/// vector if `step_nm <= 0` or `max_nm < 0` or non-finite.
pub fn newton_sequence(max_nm: f64, step_nm: f64) -> Vec<(f64, [f64; 3])> {
    if !max_nm.is_finite() || !step_nm.is_finite() || step_nm <= 0.0 || max_nm < 0.0 {
        return Vec::new();
    }
    let d65 = Spectrum::d65();
    let count = (float::floor(max_nm / step_nm) as usize).saturating_add(1);
    let mut table = Vec::with_capacity(count.min(4096));
    let mut i = 0usize;
    loop {
        let d = i as f64 * step_nm;
        if d > max_nm + 1e-9 {
            break;
        }
        let clamped_d = d.min(max_nm);
        table.push((clamped_d, film_colour_srgb(clamped_d, 1.0, &d65)));
        i += 1;
        if i > 100_000 {
            break;
        }
    }
    table
}

/// First-order constructive-interference thickness `d = λ / (4 n)` (nm) for a
/// free-standing film in air at normal incidence.
///
/// The front reflection suffers a `π` phase shift (`air → soap`) while the
/// back reflection (`soap → air`) does not, so constructive interference
/// occurs when the round-trip optical path `2 n d = λ / 2`.
pub fn first_order_peak_thickness(wavelength_nm: f64, n_film: f64) -> f64 {
    if !wavelength_nm.is_finite() || !n_film.is_finite() || n_film <= 0.0 || wavelength_nm <= 0.0 {
        return 0.0;
    }
    wavelength_nm / (4.0 * n_film)
}

/// Returns `true` when `thickness_nm` lies in the black-film regime
/// (`≤ 35 nm`), where destructive interference from the front-surface `π`
/// phase flip suppresses visible reflectance almost completely.
pub fn is_black(thickness_nm: f64) -> bool {
    thickness_nm.is_finite() && thickness_nm <= 35.0
}
