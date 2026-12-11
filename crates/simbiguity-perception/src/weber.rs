//! Weber's law, Fechner's logarithmic scale and Stevens's power law.
//!
//! Ernst Heinrich Weber (1834) observed that the smallest noticeable increase
//! in a stimulus — the just-noticeable difference (JND) `ΔI` — is proportional
//! to the baseline intensity `I`: `ΔI = k · I`. Gustav Fechner (1860)
//! integrated Weber's law to obtain a logarithmic sensation scale
//! `S = k_s · ln(I / I_0)`. S. S. Stevens (1957, 1975) measured direct
//! magnitude estimations across sensory modalities and showed that perceived
//! magnitude follows a power law `ψ = k_s · I^a`, with modality-specific
//! exponents ranging from `0.33` (compressive brightness) to `3.5`
//! (expansive electric shock).

use simbiguity_math::float;

use crate::error::{check_finite, check_positive, PerceptionError};

/// A sensory continuum with cited Weber fractions and Stevens power-law exponents.
///
/// Weber fractions are representative mid-range psychophysical values
/// (Teghtsoonian 1971; Gescheider 1997). Stevens exponents are from
/// S. S. Stevens, *Psychophysics: Introduction to Its Perceptual, Neural, and
/// Social Prospects* (1975, Table 1, p. 15).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Modality {
    /// Apparent brightness of a 5° target in the dark (Stevens exponent `0.33`).
    Brightness,
    /// Loudness of a 3000 Hz binaural tone (Stevens exponent `0.67`).
    Loudness,
    /// Visual line length (Stevens exponent `1.0`).
    LineLength,
    /// Heaviness of lifted weights (Stevens exponent `1.45`, Weber `k ≈ 0.02`).
    Heaviness,
    /// Perceived warmth on the arm (Stevens exponent `1.6`).
    Warmth,
    /// Perceived cold on the arm (Stevens exponent `1.0`).
    Cold,
    /// Saltiness of sodium chloride solutions (Stevens exponent `1.4`).
    TasteSalt,
    /// Odour intensity of heptane (Stevens exponent `0.6`).
    Smell,
    /// Electric shock at 60 Hz through the fingers (Stevens exponent `3.5`).
    ElectricShock,
}

impl Modality {
    /// Representative Weber fraction `k = ΔI / I` for this sensory continuum.
    ///
    /// Values follow Teghtsoonian (1971) and standard psychophysics tables
    /// (e.g. `0.02` for lifted weights, `0.079` for brightness, `0.048` for
    /// loudness, `0.029` for line length).
    pub const fn weber_fraction(self) -> f64 {
        match self {
            Self::Brightness => 0.079,
            Self::Loudness => 0.048,
            Self::LineLength => 0.029,
            Self::Heaviness => 0.020,
            Self::Warmth => 0.015,
            Self::Cold => 0.015,
            Self::TasteSalt => 0.083,
            Self::Smell => 0.104,
            Self::ElectricShock => 0.013,
        }
    }

    /// Cited Stevens (1975) power-law exponent `a` in `ψ = k · I^a`.
    pub const fn stevens_exponent(self) -> f64 {
        match self {
            Self::Brightness => 0.33,
            Self::Loudness => 0.67,
            Self::LineLength => 1.0,
            Self::Heaviness => 1.45,
            Self::Warmth => 1.6,
            Self::Cold => 1.0,
            Self::TasteSalt => 1.4,
            Self::Smell => 0.6,
            Self::ElectricShock => 3.5,
        }
    }

    /// Human-readable name of the modality.
    pub const fn label(self) -> &'static str {
        match self {
            Self::Brightness => "Brightness (5° target)",
            Self::Loudness => "Loudness (3 kHz tone)",
            Self::LineLength => "Visual line length",
            Self::Heaviness => "Heaviness (lifted weights)",
            Self::Warmth => "Warmth on skin",
            Self::Cold => "Cold on skin",
            Self::TasteSalt => "Saltiness (NaCl)",
            Self::Smell => "Odour intensity (heptane)",
            Self::ElectricShock => "Electric shock (60 Hz)",
        }
    }
}

/// Computes the just-noticeable difference `ΔI = k · I` under Weber's law.
///
/// Both `intensity` (in any positive physical unit, such as grams or cd/m²)
/// and `weber_fraction` must be strictly positive and finite.
pub fn jnd(intensity: f64, weber_fraction: f64) -> Result<f64, PerceptionError> {
    let i = check_positive("intensity", intensity)?;
    let k = check_positive("weber_fraction", weber_fraction)?;
    Ok(k * i)
}

/// Computes the Weber fraction `k = ΔI / I` from a measured JND and baseline intensity.
pub fn weber_fraction(delta_i: f64, intensity: f64) -> Result<f64, PerceptionError> {
    let di = check_positive("delta_i", delta_i)?;
    let i = check_positive("intensity", intensity)?;
    Ok(di / i)
}

/// Computes Fechner's logarithmic sensation magnitude `S = k_scale · ln(I / I_0)`.
///
/// `intensity`, absolute threshold `threshold_i0`, and scale factor `k_scale`
/// must all be strictly positive and finite. Returns `0.0` when `I == I_0`
/// and negative values for sub-threshold intensities.
pub fn fechner_sensation(
    intensity: f64,
    threshold_i0: f64,
    k_scale: f64,
) -> Result<f64, PerceptionError> {
    let i = check_positive("intensity", intensity)?;
    let i0 = check_positive("threshold_i0", threshold_i0)?;
    let k = check_positive("k_scale", k_scale)?;
    Ok(k * float::ln(i / i0))
}

/// Computes Stevens's power-law perceived magnitude `ψ = k_scale · I^exponent`.
///
/// `intensity` and `k_scale` must be strictly positive and finite; `exponent`
/// must be finite and positive.
pub fn stevens_magnitude(
    intensity: f64,
    exponent: f64,
    k_scale: f64,
) -> Result<f64, PerceptionError> {
    let i = check_positive("intensity", intensity)?;
    let a = check_positive("exponent", exponent)?;
    let k = check_positive("k_scale", k_scale)?;
    Ok(k * float::powf(i, a))
}

/// Computes the ratio of two Stevens magnitudes `(I_2 / I_1)^exponent`.
///
/// Independent of the arbitrary scale constant `k_scale`.
pub fn stevens_ratio(i1: f64, i2: f64, exponent: f64) -> Result<f64, PerceptionError> {
    let a1 = check_positive("i1", i1)?;
    let a2 = check_positive("i2", i2)?;
    let exp = check_finite("exponent", exponent)?;
    Ok(float::powf(a2 / a1, exp))
}
