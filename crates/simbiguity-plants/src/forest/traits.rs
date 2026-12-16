//! Cited species gap-model traits, Beer–Lambert canopy light extinction,
//! JABOWA/SORTIE allometry, and Yoda's −3/2 self-thinning slope helper.
//!
//! Trait values follow Botkin, Janak & Wallis (1972, *J. Ecol.* 60:849–872),
//! Pacala et al. (1996, *Ecol. Monogr.* 66:1–43), and Bugmann (2001,
//! *Climatic Change* 51:259–305).

use core::f64::consts::PI;

use simbiguity_math::float;

use crate::species::SpeciesKind;

/// Standard spherical-leaf Beer–Lambert canopy extinction coefficient `k`
/// (Monsi & Saeki 1953).
pub const DEFAULT_EXTINCTION_K: f64 = 0.5;

/// Number of built-in species in [`SpeciesKind::ALL`].
pub const SPECIES_COUNT: usize = SpeciesKind::ALL.len();

/// Ecological and allometric traits governing how a species competes for light,
/// grows, recruits, and dies in an individual-based forest gap model.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ForestTraits {
    /// Species identifier.
    pub kind: SpeciesKind,
    /// True for shade-intolerant early-successional pioneers (birch, pine).
    pub is_pioneer: bool,
    /// True for shade-tolerant late-successional climax species (beech, maple).
    pub is_shade_tolerant: bool,
    /// Relative shade tolerance in `[0, 1]` (`0` = intolerant pioneer, `1` = deep-shade climax).
    pub shade_tolerance: f64,
    /// Maximum stem diameter at breast height `D_max` (cm; Botkin et al. 1972).
    pub max_diameter_cm: f64,
    /// Maximum asymptotic tree height `H_max` (m; Botkin et al. 1972, Bugmann 2001).
    pub max_height_m: f64,
    /// JABOWA growth-rate scaling constant `G` (cm/yr scale factor).
    pub growth_rate: f64,
    /// Typical physiological longevity `AGE_max` (years).
    pub max_age_years: u32,
    /// Crown radius per metre of stem DBH (`R_crown = ratio * D_m`).
    pub crown_radius_ratio: f64,
    /// Upper cap on horizontal crown radius (m).
    pub max_crown_radius_m: f64,
    /// Fraction of total tree height occupied by live crown (`0..=1`).
    pub crown_depth_ratio: f64,
    /// Specific leaf area index inside the tree's crown footprint (`m² leaf / m² crown`).
    pub crown_lai: f64,
    /// Minimum relative forest-floor light `I / I_0` required for seedling establishment.
    pub light_min_establish: f64,
    /// Annual baseline seed-rain arrival rate (viable seeds / ha / yr).
    pub seed_rain_per_ha: f64,
    /// Oven-dry wood density (kg/m³) for allometric above-ground biomass `M`.
    pub wood_density_kg_m3: f64,
}

impl ForestTraits {
    /// Returns the cited JABOWA / SORTIE / Bugmann (2001) forest-gap parameter
    /// set for `kind`.
    pub const fn for_species(kind: SpeciesKind) -> ForestTraits {
        match kind {
            // Silver birch (*Betula pendula*): classic wind-dispersed pioneer.
            // Fast early height surge, airy crown, short-lived, shade-intolerant.
            SpeciesKind::Birch => ForestTraits {
                kind,
                is_pioneer: true,
                is_shade_tolerant: false,
                shade_tolerance: 0.14,
                max_diameter_cm: 65.0,
                max_height_m: 28.0,
                growth_rate: 235.0,
                max_age_years: 105,
                crown_radius_ratio: 7.2,
                max_crown_radius_m: 4.5,
                crown_depth_ratio: 0.55,
                crown_lai: 2.2,
                light_min_establish: 0.42,
                seed_rain_per_ha: 950.0,
                wood_density_kg_m3: 620.0,
            },
            // Scots pine (*Pinus sylvestris*): light-demanding pioneer conifer.
            SpeciesKind::Pine => ForestTraits {
                kind,
                is_pioneer: true,
                is_shade_tolerant: false,
                shade_tolerance: 0.24,
                max_diameter_cm: 100.0,
                max_height_m: 34.0,
                growth_rate: 185.0,
                max_age_years: 210,
                crown_radius_ratio: 6.4,
                max_crown_radius_m: 5.0,
                crown_depth_ratio: 0.48,
                crown_lai: 3.1,
                light_min_establish: 0.34,
                seed_rain_per_ha: 420.0,
                wood_density_kg_m3: 500.0,
            },
            // English oak (*Quercus robur*): mid-successional, intermediate shade
            // tolerance, long-lived canopy co-dominant.
            SpeciesKind::Oak => ForestTraits {
                kind,
                is_pioneer: false,
                is_shade_tolerant: false,
                shade_tolerance: 0.44,
                max_diameter_cm: 165.0,
                max_height_m: 38.0,
                growth_rate: 145.0,
                max_age_years: 420,
                crown_radius_ratio: 9.2,
                max_crown_radius_m: 8.5,
                crown_depth_ratio: 0.62,
                crown_lai: 3.8,
                light_min_establish: 0.20,
                seed_rain_per_ha: 140.0,
                wood_density_kg_m3: 700.0,
            },
            // Sugar / red maple (*Acer rubrum* / *A. saccharum*): shade-tolerant
            // sub-climax tree that persists in understory banks.
            SpeciesKind::Maple => ForestTraits {
                kind,
                is_pioneer: false,
                is_shade_tolerant: true,
                shade_tolerance: 0.80,
                max_diameter_cm: 120.0,
                max_height_m: 34.0,
                growth_rate: 142.0,
                max_age_years: 290,
                crown_radius_ratio: 8.6,
                max_crown_radius_m: 7.4,
                crown_depth_ratio: 0.66,
                crown_lai: 4.5,
                light_min_establish: 0.04,
                seed_rain_per_ha: 190.0,
                wood_density_kg_m3: 630.0,
            },
            // European beech (*Fagus sylvatica*): deeply shade-tolerant climax
            // dominant; casts dense shade, tall, long-lived.
            SpeciesKind::Beech => ForestTraits {
                kind,
                is_pioneer: false,
                is_shade_tolerant: true,
                shade_tolerance: 0.94,
                max_diameter_cm: 145.0,
                max_height_m: 42.0,
                growth_rate: 150.0,
                max_age_years: 400,
                crown_radius_ratio: 9.0,
                max_crown_radius_m: 8.2,
                crown_depth_ratio: 0.68,
                crown_lai: 5.4,
                light_min_establish: 0.02,
                seed_rain_per_ha: 230.0,
                wood_density_kg_m3: 710.0,
            },
            // Orchard apple (*Malus domestica*): compact mid-tolerant understory tree.
            SpeciesKind::Apple => ForestTraits {
                kind,
                is_pioneer: false,
                is_shade_tolerant: false,
                shade_tolerance: 0.36,
                max_diameter_cm: 55.0,
                max_height_m: 12.0,
                growth_rate: 110.0,
                max_age_years: 90,
                crown_radius_ratio: 8.0,
                max_crown_radius_m: 4.5,
                crown_depth_ratio: 0.72,
                crown_lai: 3.2,
                light_min_establish: 0.25,
                seed_rain_per_ha: 40.0,
                wood_density_kg_m3: 680.0,
            },
            // Hornbeam / boxwood shrub: low shade-tolerant understory layer.
            SpeciesKind::Hedge => ForestTraits {
                kind,
                is_pioneer: false,
                is_shade_tolerant: true,
                shade_tolerance: 0.76,
                max_diameter_cm: 18.0,
                max_height_m: 6.0,
                growth_rate: 70.0,
                max_age_years: 65,
                crown_radius_ratio: 7.5,
                max_crown_radius_m: 2.2,
                crown_depth_ratio: 0.85,
                crown_lai: 3.6,
                light_min_establish: 0.05,
                seed_rain_per_ha: 40.0,
                wood_density_kg_m3: 600.0,
            },
        }
    }
}

/// Stable dense index (`0..7`) for a [`SpeciesKind`] matching [`SpeciesKind::ALL`].
#[inline]
pub const fn species_index(kind: SpeciesKind) -> usize {
    match kind {
        SpeciesKind::Oak => 0,
        SpeciesKind::Birch => 1,
        SpeciesKind::Maple => 2,
        SpeciesKind::Pine => 3,
        SpeciesKind::Apple => 4,
        SpeciesKind::Hedge => 5,
        SpeciesKind::Beech => 6,
    }
}

/// Beer–Lambert canopy light transmission `I / I_0 = exp(-k * LAI)`
/// (Monsi & Saeki 1953).
///
/// Negative `k` or `lai` inputs are clamped to `0.0` so transmission stays in `(0, 1]`.
#[inline]
pub fn beer_lambert_light(k: f64, lai: f64) -> f64 {
    if !(k.is_finite() && lai.is_finite()) {
        return 0.0;
    }
    let ke = if k > 0.0 { k } else { 0.0 };
    let l = if lai > 0.0 { lai } else { 0.0 };
    float::exp(-ke * l)
}

/// JABOWA parabolic height-diameter allometry `H(D)` in metres
/// (Botkin et al. 1972).
///
/// `H(D) = 1.37 + b2 * D - b3 * D²` with `H(D_max) = H_max`, smoothly tapered
/// down toward `0.45 m` for small seedlings with `D < 1.0 cm`.
pub fn height_from_dbh(diameter_cm: f64, traits: &ForestTraits) -> f64 {
    let d_max = traits.max_diameter_cm;
    let d = if diameter_cm < 0.1 {
        0.1
    } else if diameter_cm > d_max {
        d_max
    } else {
        diameter_cm
    };
    let h_span = (traits.max_height_m - 1.37).max(0.5);
    let b2 = 2.0 * h_span / d_max;
    let b3 = h_span / (d_max * d_max);
    let h_parab = 1.37 + b2 * d - b3 * d * d;
    if d < 1.0 {
        let t = d;
        0.45 + (h_parab - 0.45) * t
    } else {
        h_parab
    }
}

/// Horizontal crown radius (m) scaling linearly with DBH under geometric
/// similarity (`R_crown ∝ D`, `A_crown ∝ D²`) up to `max_crown_radius_m`.
pub fn crown_radius_from_dbh(diameter_cm: f64, traits: &ForestTraits) -> f64 {
    let raw = traits.crown_radius_ratio * (diameter_cm.max(0.1) * 0.01);
    if raw < 0.18 {
        0.18
    } else if raw > traits.max_crown_radius_m {
        traits.max_crown_radius_m
    } else {
        raw
    }
}

/// Crown base height (m) above ground.
#[inline]
pub fn crown_base_height(height_m: f64, traits: &ForestTraits) -> f64 {
    (height_m * (1.0 - traits.crown_depth_ratio)).max(0.1)
}

/// Total one-sided foliage area of a tree's crown (`m²`).
#[inline]
pub fn crown_leaf_area_m2(crown_radius_m: f64, traits: &ForestTraits) -> f64 {
    traits.crown_lai * PI * crown_radius_m * crown_radius_m
}

/// Stem basal area at breast height (`m²`) from DBH in cm.
#[inline]
pub fn stem_basal_area_m2(diameter_cm: f64) -> f64 {
    let r_m = diameter_cm.max(0.0) * 0.005;
    PI * r_m * r_m
}

/// Allometric above-ground dry biomass (kg): `M = f * ρ_wood * (π/4) * D² * H`.
///
/// With `H ∝ D` for young-to-mid trees and `A_crown ∝ D²`, biomass scales as
/// `D³ ∝ A_crown^(3/2)`, producing Yoda's −3/2 self-thinning trajectory under
/// canopy closure.
#[inline]
pub fn tree_biomass_kg(diameter_cm: f64, height_m: f64, traits: &ForestTraits) -> f64 {
    let d_m = diameter_cm.max(0.1) * 0.01;
    let vol_m3 = 0.48 * (PI * 0.25) * d_m * d_m * height_m.max(0.1);
    vol_m3 * traits.wood_density_kg_m3
}

/// Optimal JABOWA annual DBH increment `dD_opt` (cm/yr) in full light with no
/// crowding (Botkin et al. 1972 eq. 2).
pub fn optimal_dbh_increment_cm(diameter_cm: f64, height_m: f64, traits: &ForestTraits) -> f64 {
    let d = diameter_cm.max(0.2);
    let d_max = traits.max_diameter_cm;
    let h_max_cm = traits.max_height_m * 100.0;
    let h_cm = height_m * 100.0;
    let span_cm = (h_max_cm - 137.0).max(50.0);
    let b2_cm = 2.0 * span_cm / d_max;
    let b3_cm = span_cm / (d_max * d_max);
    let size_term = (1.0 - (d * h_cm) / (d_max * h_max_cm)).max(0.0);
    let denom = (274.0 + 3.0 * b2_cm * d - 4.0 * b3_cm * d * d).max(120.0);
    traits.growth_rate * d * size_term / denom
}

/// Branch-free-safe clamp avoiding `f64::clamp` panic formatting in WASM builds.
#[inline]
pub(crate) fn clamp_f64(x: f64, lo: f64, hi: f64) -> f64 {
    if x < lo {
        lo
    } else if x > hi {
        hi
    } else {
        x
    }
}

/// Photosynthetic light-response multiplier `r_light(I) ∈ [0, 1]` as a function
/// of relative irradiance `light ∈ [0, 1]` and species `shade_tolerance`.
///
/// Shade-tolerant species saturate rapidly at low light and maintain positive
/// net photosynthesis down to ~2% full sunlight; pioneers require high light.
pub fn light_growth_modifier(light: f64, traits: &ForestTraits) -> f64 {
    let s = traits.shade_tolerance;
    let i_min = 0.014 + 0.14 * (1.0 - s) * (1.0 - s);
    if light <= i_min {
        return 0.0;
    }
    let i_clamped = if light > 1.0 { 1.0 } else { light };
    let alpha = 1.3 + 4.4 * s;
    let num = 1.0 - float::exp(-alpha * (i_clamped - i_min));
    let den = (1.0 - float::exp(-alpha * (1.0 - i_min))).max(1e-6);
    clamp_f64(num / den, 0.0, 1.0)
}

/// Relative seedling establishment factor in `[0, 1]` at forest-floor light
/// `floor_light ∈ [0, 1]`.
pub fn establishment_factor(floor_light: f64, traits: &ForestTraits) -> f64 {
    if floor_light < traits.light_min_establish {
        return 0.0;
    }
    let span = (1.0 - traits.light_min_establish).max(0.05);
    let norm = clamp_f64((floor_light - traits.light_min_establish) / span, 0.0, 1.0);
    if traits.is_pioneer {
        norm * norm
    } else if traits.is_shade_tolerant {
        // Shade-tolerant seedlings establish well across both shaded understory
        // and open gaps, with slight photoinhibition relief under partial shade.
        0.38 + 0.62 * float::sqrt(norm)
    } else {
        0.25 + 0.75 * norm
    }
}

/// Ordinary-least-squares slope of `ln(mean_mass)` versus `ln(density)` across
/// `(density, mean_mass)` observations (Yoda et al. 1963 self-thinning line,
/// theoretical value `−3/2 = −1.5`).
///
/// Filters out non-positive or non-finite samples; returns `0.0` if fewer than
/// two distinct density values remain.
pub fn self_thinning_slope(samples: &[(f64, f64)]) -> f64 {
    let mut n = 0.0_f64;
    let mut sx = 0.0_f64;
    let mut sy = 0.0_f64;
    let mut sxx = 0.0_f64;
    let mut sxy = 0.0_f64;

    for &(density, mean_mass) in samples {
        if !(density.is_finite() && mean_mass.is_finite() && density > 0.0 && mean_mass > 0.0) {
            continue;
        }
        let x = float::ln(density);
        let y = float::ln(mean_mass);
        n += 1.0;
        sx += x;
        sy += y;
        sxx += x * x;
        sxy += x * y;
    }
    if n < 2.0 {
        return 0.0;
    }
    let denom = n * sxx - sx * sx;
    if denom.abs() <= 1e-12 {
        return 0.0;
    }
    (n * sxy - sx * sy) / denom
}
