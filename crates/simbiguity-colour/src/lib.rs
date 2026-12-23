//! # simbiguity-colour
//!
//! Colour is physics before it is RGB. A lamp gives off some light at
//! every wavelength, a surface sends back some fraction of each, and the
//! eye sums the product into three signals. This crate follows that chain
//! step by step:
//!
//! - **Spectra** ([`spectrum::Spectrum`]): 81 samples, 380–780 nm in 5 nm
//!   steps, for lights and for surfaces; CIE daylight D65, the tungsten
//!   bulb (illuminant A) and any black body by Planck's law.
//! - **The eye** ([`cie`]): the CIE 1931 colour-matching functions, XYZ,
//!   chromaticity and linear sRGB.
//! - **Difference** ([`difference`]): CIELAB, ΔE 2000 ("below 1 is
//!   invisible, above 5 is obvious") and the Bradford adaptation that
//!   keeps a white page white under any lamp.
//! - **Pigments** ([`pigments`]): measured reflectance spectra of 23
//!   historical artists' pigments, from lead white to bone black.
//! - **Paint** ([`paint`]): Kubelka–Munk mixing, layers over a ground,
//!   fading and darkening, and matching a colour with given pigments.
//! - **Metamerism** ([`metamerism`]): two greens that match by lamplight
//!   and part in daylight.
//! - **Bands** ([`bands`]): spectra cut to 8 bands, cheap enough for the
//!   renderer to shade with, and checked against the full calculation.
//! - **Black bodies** ([`blackbody`]): the colour of a filament, a candle
//!   or a star from its temperature, as screen RGB.
//! - **Photometry** ([`photometry`]): luminous efficacy (lm/W), luminous
//!   flux (lm) and 8-band spectral power for any spectral distribution.
//! - **Lamps** ([`lamps`]): physical incandescent, phosphor-white LED and
//!   sooty candle spectra, plus McCamy CCT and Ohno Duv readouts.
//!
//! ## Assumptions
//!
//! The 2° standard observer (a small patch seen straight on); surfaces
//! that scatter evenly in every direction (no gloss); no fluorescence.
//!
//! Everything is pure and uses only the deterministic float functions in
//! `simbiguity-math`, so the same inputs give bit-identical answers
//! natively and in WASM. This is a foundation crate of data and maths:
//! the renderer, the sky, the circuits engine's glowing filament and
//! games can all use it.
#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::unreachable
    )
)]
#![no_std]
#![forbid(unsafe_code)]
#![deny(missing_docs)]

extern crate alloc;
#[cfg(any(test, feature = "std"))]
extern crate std;

pub mod bands;
pub mod blackbody;
mod cct;
pub mod cie;
pub mod difference;
pub mod error;
pub mod fresnel;
pub mod lamps;
pub mod metals;
pub mod metamerism;
pub mod paint;
pub mod photometry;
pub mod pigment_data;
pub mod pigments;
pub mod spectrum;
mod tables;
pub mod uplift;

pub use bands::{Bands, BANDS, BAND_EDGES_NM};
pub use blackbody::{
    band_fraction, blackbody_rgb, fraction_above, fraction_below, WIEN_DISPLACEMENT_NM_K,
};
pub use cie::{cct_mccamy, duv, light_xyz, surface_xyz, to_srgb8, white_point, Xyz};
pub use difference::{adapt, delta_e_2000, difference_under, lab_under, Lab};
pub use error::ColourError;
pub use lamps::{
    candle_power, white_led_params, white_led_power, CANDLE_EMISSIVITY_EXPONENT,
    CANDLE_SOOT_TEMP_K, LED_BLUE_FWHM_NM, LED_BLUE_PEAK_NM, LED_MAX_CCT_K, LED_MIN_CCT_K,
    LED_PHOSPHOR_FWHM_NM,
};
pub use metals::{
    metal_by_id, MetalOptical, BRASS_OXIDE_IOR, IRON_OXIDE_IOR, METALS, OIL_FILM_IOR, SOAP_FILM_IOR,
};
pub use metamerism::{lamplight_greens, MetamericPair};
pub use paint::{k_over_s, match_mix, r_infinity, Paint};
pub use photometry::{
    bands_of, blackbody_efficacy, luminous_efficacy, luminous_flux, photopic_sensitivity,
    LUMINOUS_EFFICACY_PEAK,
};
pub use pigment_data::{
    ANTHOCYANIN_ABSORPTION, BETA_CAROTENE_ABSORPTION, CHLOROPHYLL_A_ABSORPTION,
    CHLOROPHYLL_B_ABSORPTION,
};
pub use pigments::{pigment_by_id, Pigment, PIGMENTS};
pub use spectrum::{
    conductor_fresnel, conductor_fresnel_sp, dielectric_fresnel, dielectric_fresnel_sp,
    spectrum_to_linear_srgb, thin_film_reflectance, thin_film_reflectance_nm, ComplexIndex,
    Spectrum,
};
