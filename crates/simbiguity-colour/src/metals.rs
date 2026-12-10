//! Measured complex refractive indices (`n + i·k`) for catalog metals and
//! standard thin-film media.
//!
//! Metals owe their colours to wavelength-dependent electronic absorption:
//! gold absorbs blue and violet light below ~500 nm while reflecting red and
//! green almost completely, and copper's absorption edge sits slightly redder
//! near ~580 nm. Evaluating the exact Born & Wolf conductor Fresnel equations
//! ([`crate::spectrum::conductor_fresnel`]) across the visible spectrum
//! produces both the true normal-incidence colour and the accurate shift toward
//! white at grazing angles.
//!
//! ## Sources
//!
//! - **Gold (Au), Silver (Ag), Copper (Cu)**: P. B. Johnson & R. W. Christy,
//!   *Optical Constants of the Noble Metals*, Phys. Rev. B 6, 4370 (1972).
//! - **Aluminium (Al)**: A. D. Rakić, A. B. Djurišić, J. M. Elazar & M. L.
//!   Majewski, *Optical properties of metallic films for vertical-cavity
//!   optoelectronic devices*, Applied Optics 37(22), 5271–5283 (1998).
//! - **Iron (Fe), Chromium (Cr)**: P. B. Johnson & R. W. Christy, *Optical
//!   constants of transition metals: Ti, V, Cr, Mn, Fe, Co, Ni, and Pd*,
//!   Phys. Rev. B 9, 5056 (1974), cross-checked against Querry (1985) / Palik.
//! - **Brass (Cu₇₀Zn₃₀)**: Querry (1985) / Palik handbook yellow-brass optical
//!   constants across the visible band.

use crate::error::ColourError;
use crate::fresnel::{interp_nk, spectrum_to_linear_srgb, thin_film_reflectance_nm, ComplexIndex};
use crate::spectrum::{Spectrum, SAMPLES};

/// Refractive index of a soap-water thin film (`n ≈ 1.33`).
pub const SOAP_FILM_IOR: f64 = 1.33;
/// Refractive index of a mineral-oil film floating on water (`n ≈ 1.47`).
pub const OIL_FILM_IOR: f64 = 1.47;
/// Representative visible refractive index of heat-tint iron oxide
/// (`Fe₃O₄` / `Fe₂O₃`) on tempered carbon steel (`n ≈ 2.40`).
pub const IRON_OXIDE_IOR: f64 = 2.40;
/// Representative visible refractive index of copper(I) oxide (`Cu₂O`) tarnish
/// on aged brass (`n ≈ 2.50`).
pub const BRASS_OXIDE_IOR: f64 = 2.50;

/// Measured optical constants (`n + i·k`) for one metal across the visible
/// spectrum, cited to its literature source.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MetalOptical {
    /// Stable id matching `simbiguity-materials` optical-constant keys
    /// (e.g. `"gold"`, `"copper"`, `"iron"`).
    pub id: &'static str,
    /// Human-readable name (e.g. `"Gold"`).
    pub name: &'static str,
    /// Chemical symbol or alloy label (e.g. `"Au"`, `"Cu70Zn30"`).
    pub symbol: &'static str,
    /// Literature source for the measured `(n, k)` table.
    pub source: &'static str,
    /// Measured `(wavelength_nm, n, k)` control points spanning 380–780 nm.
    pub points: &'static [(f64, f64, f64)],
}

impl MetalOptical {
    /// Interpolated `(n, k)` at wavelength `nm` (nanometres).
    pub fn at(&self, nm: f64) -> (f64, f64) {
        interp_nk(self.points, nm)
    }

    /// Expands the control points into a full 81-sample [`ComplexIndex`] table.
    pub fn complex_index(&self) -> ComplexIndex {
        ComplexIndex::from_control_points(self.points)
    }

    /// Exact unpolarised conductor Fresnel reflectance across 380–780 nm at
    /// air incident angle cosine `cos_theta`.
    pub fn fresnel_spectrum(&self, cos_theta: f64) -> Spectrum {
        self.complex_index().fresnel_spectrum(cos_theta)
    }

    /// Exact conductor Fresnel reflectance integrated under CIE D65 daylight
    /// to linear sRGB (`0..=1`).
    pub fn fresnel_linear_srgb(&self, cos_theta: f64) -> [f64; 3] {
        spectrum_to_linear_srgb(&self.fresnel_spectrum(cos_theta))
    }

    /// Exact Airy thin-film reflectance spectrum for a lossless dielectric film
    /// (`n_film`, thickness `thickness_nm` nm) over this metal at air incidence
    /// `cos_theta`.
    pub fn thin_film_spectrum(&self, n_film: f64, thickness_nm: f64, cos_theta: f64) -> Spectrum {
        let mut values = [0.0; SAMPLES];
        for (i, v) in values.iter_mut().enumerate() {
            let nm = Spectrum::wavelength(i);
            let (n, k) = interp_nk(self.points, nm);
            *v = thin_film_reflectance_nm(nm, n_film, thickness_nm, n, k, cos_theta);
        }
        Spectrum { values }
    }

    /// Exact Airy thin-film reflectance over this metal integrated under CIE
    /// D65 daylight to linear sRGB (`0..=1`).
    pub fn thin_film_linear_srgb(
        &self,
        n_film: f64,
        thickness_nm: f64,
        cos_theta: f64,
    ) -> [f64; 3] {
        spectrum_to_linear_srgb(&self.thin_film_spectrum(n_film, thickness_nm, cos_theta))
    }
}

/// Gold (Au): Johnson & Christy (1972), Phys. Rev. B 6, 4370, Table I.
const GOLD_POINTS: &[(f64, f64, f64)] = &[
    (381.5, 1.66, 1.956),
    (397.4, 1.66, 1.956),
    (413.3, 1.64, 1.958),
    (430.5, 1.60, 1.944),
    (450.9, 1.50, 1.878),
    (471.4, 1.31, 1.849),
    (495.9, 0.96, 1.860),
    (520.9, 0.62, 2.081),
    (548.6, 0.43, 2.455),
    (582.1, 0.29, 2.863),
    (616.8, 0.21, 3.272),
    (659.5, 0.16, 3.697),
    (704.5, 0.14, 4.103),
    (756.0, 0.14, 4.542),
    (821.1, 0.16, 5.083),
];

/// Silver (Ag): Johnson & Christy (1972), Phys. Rev. B 6, 4370, Table I.
const SILVER_POINTS: &[(f64, f64, f64)] = &[
    (381.5, 0.05, 1.864),
    (397.4, 0.05, 2.070),
    (413.3, 0.05, 2.275),
    (430.5, 0.04, 2.462),
    (450.9, 0.04, 2.657),
    (471.4, 0.05, 2.869),
    (495.9, 0.05, 3.093),
    (520.9, 0.05, 3.324),
    (548.6, 0.06, 3.586),
    (582.1, 0.05, 3.858),
    (616.8, 0.06, 4.152),
    (659.5, 0.05, 4.483),
    (704.5, 0.04, 4.838),
    (756.0, 0.03, 5.242),
    (821.1, 0.04, 5.727),
];

/// Copper (Cu): Johnson & Christy (1972), Phys. Rev. B 6, 4370, Table I.
const COPPER_POINTS: &[(f64, f64, f64)] = &[
    (381.5, 1.32, 2.030),
    (397.4, 1.32, 2.116),
    (413.3, 1.28, 2.207),
    (430.5, 1.25, 2.305),
    (450.9, 1.24, 2.397),
    (471.4, 1.22, 2.470),
    (495.9, 1.18, 2.564),
    (520.9, 1.12, 2.595),
    (548.6, 0.94, 2.574),
    (582.1, 0.64, 2.780),
    (616.8, 0.30, 3.205),
    (659.5, 0.22, 3.747),
    (704.5, 0.21, 4.205),
    (756.0, 0.24, 4.665),
    (821.1, 0.26, 5.180),
];

/// Aluminium (Al): Rakić et al. (1998), Applied Optics 37, 5271.
const ALUMINIUM_POINTS: &[(f64, f64, f64)] = &[
    (380.0, 0.44, 4.62),
    (400.0, 0.49, 4.86),
    (450.0, 0.62, 5.48),
    (500.0, 0.77, 6.08),
    (550.0, 0.96, 6.70),
    (600.0, 1.20, 7.26),
    (650.0, 1.48, 7.79),
    (700.0, 1.83, 8.31),
    (750.0, 2.28, 8.62),
    (780.0, 2.58, 8.60),
];

/// Iron (Fe): Johnson & Christy (1974), Phys. Rev. B 9, 5056 / Querry (1985).
const IRON_POINTS: &[(f64, f64, f64)] = &[
    (380.0, 1.84, 2.57),
    (400.0, 2.02, 2.71),
    (450.0, 2.54, 2.86),
    (500.0, 2.78, 2.91),
    (550.0, 2.90, 2.93),
    (600.0, 2.89, 2.98),
    (650.0, 2.88, 3.07),
    (700.0, 2.89, 3.19),
    (750.0, 2.91, 3.31),
    (780.0, 2.93, 3.38),
];

/// Yellow brass (Cu₇₀Zn₃₀): Querry (1985) / Palik visible-band optical constants.
#[allow(clippy::approx_constant)]
const BRASS_POINTS: &[(f64, f64, f64)] = &[
    (380.0, 1.58, 1.84),
    (400.0, 1.52, 1.90),
    (430.0, 1.40, 1.94),
    (460.0, 1.18, 2.02),
    (490.0, 0.82, 2.20),
    (520.0, 0.60, 2.42),
    (550.0, 0.50, 2.66),
    (580.0, 0.42, 2.90),
    (610.0, 0.38, 3.14),
    (650.0, 0.36, 3.45),
    (700.0, 0.37, 3.80),
    (780.0, 0.40, 4.30),
];

/// Chromium (Cr): Johnson & Christy (1974), Phys. Rev. B 9, 5056.
const CHROMIUM_POINTS: &[(f64, f64, f64)] = &[
    (380.0, 1.82, 2.75),
    (400.0, 2.04, 2.88),
    (450.0, 2.34, 3.18),
    (500.0, 2.76, 3.30),
    (550.0, 3.18, 3.33),
    (600.0, 3.19, 3.30),
    (650.0, 3.11, 3.33),
    (700.0, 3.07, 3.38),
    (750.0, 3.09, 3.43),
    (780.0, 3.12, 3.46),
];

/// Every catalog metal with measured optical constants.
pub static METALS: [MetalOptical; 7] = [
    MetalOptical {
        id: "gold",
        name: "Gold",
        symbol: "Au",
        source: "Johnson & Christy, Phys. Rev. B 6, 4370 (1972)",
        points: GOLD_POINTS,
    },
    MetalOptical {
        id: "silver",
        name: "Silver",
        symbol: "Ag",
        source: "Johnson & Christy, Phys. Rev. B 6, 4370 (1972)",
        points: SILVER_POINTS,
    },
    MetalOptical {
        id: "copper",
        name: "Copper",
        symbol: "Cu",
        source: "Johnson & Christy, Phys. Rev. B 6, 4370 (1972)",
        points: COPPER_POINTS,
    },
    MetalOptical {
        id: "aluminium",
        name: "Aluminium",
        symbol: "Al",
        source: "Rakić et al., Applied Optics 37, 5271 (1998)",
        points: ALUMINIUM_POINTS,
    },
    MetalOptical {
        id: "iron",
        name: "Iron / Steel",
        symbol: "Fe",
        source: "Johnson & Christy, Phys. Rev. B 9, 5056 (1974); Querry (1985)",
        points: IRON_POINTS,
    },
    MetalOptical {
        id: "brass",
        name: "Brass",
        symbol: "Cu70Zn30",
        source: "Querry (1985) / Palik handbook yellow brass",
        points: BRASS_POINTS,
    },
    MetalOptical {
        id: "chromium",
        name: "Chromium",
        symbol: "Cr",
        source: "Johnson & Christy, Phys. Rev. B 9, 5056 (1974)",
        points: CHROMIUM_POINTS,
    },
];

/// Looks up a metal's measured optical constants by stable id (e.g. `"gold"`,
/// `"copper"`, `"iron"`), or returns [`ColourError::UnknownMetal`].
pub fn metal_by_id(id: &str) -> Result<&'static MetalOptical, ColourError> {
    METALS
        .iter()
        .find(|m| m.id == id)
        .ok_or(ColourError::UnknownMetal)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every catalog metal is reachable by id, carries a citation, and unknown
    /// ids return `ColourError::UnknownMetal`.
    #[test]
    fn lookup_and_metadata_cover_all_seven_metals() {
        for expected in [
            "gold",
            "silver",
            "copper",
            "aluminium",
            "iron",
            "brass",
            "chromium",
        ] {
            let m = metal_by_id(expected).unwrap();
            assert_eq!(m.id, expected);
            assert!(!m.name.is_empty() && !m.symbol.is_empty() && !m.source.is_empty());
            assert!(m.points.len() >= 10);
        }
        assert_eq!(metal_by_id("mithril"), Err(ColourError::UnknownMetal));
    }

    /// Gold is strongly yellow head-on (R > G > B), copper is reddish-pink
    /// (R > G, B), silver and aluminium are high-reflectance neutral white, and
    /// every metal converges to pure white [1, 1, 1] at grazing incidence.
    #[test]
    fn metal_colours_head_on_and_grazing_white() {
        let gold = metal_by_id("gold").unwrap().fresnel_linear_srgb(1.0);
        assert!(
            gold[0] > 0.90
                && gold[1] > 0.65
                && gold[2] < 0.45
                && gold[0] > gold[1]
                && gold[1] > gold[2],
            "gold={gold:?}"
        );

        let copper = metal_by_id("copper").unwrap().fresnel_linear_srgb(1.0);
        assert!(
            copper[0] > 0.85 && copper[0] > copper[1] && copper[1] > copper[2],
            "copper={copper:?}"
        );

        let silver = metal_by_id("silver").unwrap().fresnel_linear_srgb(1.0);
        assert!(
            silver[0] > 0.93 && silver[1] > 0.93 && silver[2] > 0.90,
            "silver={silver:?}"
        );

        let al = metal_by_id("aluminium").unwrap().fresnel_linear_srgb(1.0);
        assert!(al[0] > 0.88 && al[1] > 0.88 && al[2] > 0.88, "al={al:?}");

        for m in &METALS {
            let grazing = m.fresnel_linear_srgb(0.0);
            for c in grazing {
                assert!((c - 1.0).abs() < 1e-3, "{} grazing={grazing:?}", m.id);
            }
        }
    }

    /// Heating iron/steel grows an iron-oxide film (n ≈ 2.40) whose Airy
    /// interference shifts from neutral bare steel -> warm straw (~20 nm, R > B)
    /// -> cool temper blue (~52 nm, B > R).
    #[test]
    fn iron_oxide_temper_progression_straw_to_blue() {
        let iron = metal_by_id("iron").unwrap();
        let iron_idx = iron.complex_index();
        assert!(iron_idx.at(550.0).0 > 2.0 && iron_idx.at(550.0).1 > 2.0);
        let iron_f = iron.fresnel_spectrum(1.0);
        assert!(iron_f.values.iter().all(|&r| r > 0.4 && r < 0.8));
        let blue_spec = iron.thin_film_spectrum(IRON_OXIDE_IOR, 52.0, 1.0);
        assert!(blue_spec.at(450.0) > blue_spec.at(650.0));
        let bare = iron.thin_film_linear_srgb(IRON_OXIDE_IOR, 0.0, 1.0);
        let straw = iron.thin_film_linear_srgb(IRON_OXIDE_IOR, 22.0, 1.0);
        let blue = iron.thin_film_linear_srgb(IRON_OXIDE_IOR, 52.0, 1.0);
        assert!(
            (bare[0] - bare[2]).abs() < 0.08,
            "bare iron is neutral: {bare:?}"
        );
        assert!(
            straw[0] > straw[2] * 1.4,
            "22 nm iron oxide should be straw (R > B): {straw:?}"
        );
        assert!(
            blue[2] > blue[0] * 1.3,
            "52 nm iron oxide should be blue (B > R): {blue:?}"
        );
    }
}
