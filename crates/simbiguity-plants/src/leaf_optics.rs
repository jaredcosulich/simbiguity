//! PROSPECT-style leaf optics and seasonal pigment phenology.
//!
//! Leaf reflectance `R(λ)` and transmittance `T(λ)` are computed at all 81
//! visible/red-edge wavelengths (380–780 nm, 5 nm steps) from the cited
//! specific absorption coefficients in [`simbiguity_colour::pigment_data`]
//! (chlorophyll *a*, chlorophyll *b*, β-carotene, and anthocyanins) using a
//! simplified PROSPECT N-plate diffusing-slab model (Jacquemoud & Baret 1990).
//!
//! Spectra are converted to linear sRGB under CIE D65 daylight via
//! [`simbiguity_colour::cie::surface_xyz`], so summer green, birch yellow and
//! maple crimson emerge directly from pigment biochemistry rather than
//! hand-picked RGB tables.

use simbiguity_colour::cie::{surface_xyz, Xyz};
use simbiguity_colour::pigment_data::{
    ANTHOCYANIN_ABSORPTION, BETA_CAROTENE_ABSORPTION, CHLOROPHYLL_A_ABSORPTION,
    CHLOROPHYLL_B_ABSORPTION,
};
use simbiguity_colour::spectrum::{Spectrum, SAMPLES};
use simbiguity_math::float;

use crate::error::PlantError;
use crate::species::Species;

/// Epidermal refractive index of a typical broadleaf cuticle (Jacquemoud &
/// Baret 1990, ~1.45 in the visible).
const LEAF_IOR: f64 = 1.45;

/// Average diffuse reflectance at the air → cuticle interface for `n = 1.45`.
const SURFACE_REFLECTANCE: f64 = 0.040;

/// Baseline cell-wall / water absorption optical depth per layer in the visible.
const BASELINE_ABSORPTION: f64 = 0.018;

/// Pigment concentrations (`µg / cm²`) and mesophyll structure of a leaf.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LeafPigments {
    /// Chlorophyll *a* concentration (`µg / cm²`).
    pub chl_a: f64,
    /// Chlorophyll *b* concentration (`µg / cm²`).
    pub chl_b: f64,
    /// Carotenoid (β-carotene) concentration (`µg / cm²`).
    pub carotenoid: f64,
    /// Vacuolar anthocyanin concentration (`µg / cm²`).
    pub anthocyanin: f64,
    /// PROSPECT mesophyll structure parameter `N` (effective plate count, `≥ 1`).
    pub mesophyll_n: f64,
}

impl LeafPigments {
    /// Typical lush summer broadleaf concentrations (green peak near 550 nm).
    pub const fn summer_broadleaf() -> LeafPigments {
        LeafPigments {
            chl_a: 32.0,
            chl_b: 11.0,
            carotenoid: 9.0,
            anthocyanin: 0.0,
            mesophyll_n: 1.5,
        }
    }

    /// Typical autumn birch concentrations (chlorophyll depleted, carotenoids
    /// unmasked → golden yellow).
    pub const fn autumn_yellow() -> LeafPigments {
        LeafPigments {
            chl_a: 1.5,
            chl_b: 0.5,
            carotenoid: 10.5,
            anthocyanin: 0.2,
            mesophyll_n: 1.4,
        }
    }

    /// Typical autumn maple concentrations (low chlorophyll + strong
    /// anthocyanin synthesis → glowing crimson red).
    pub const fn autumn_red() -> LeafPigments {
        LeafPigments {
            chl_a: 2.0,
            chl_b: 0.7,
            carotenoid: 7.5,
            anthocyanin: 20.0,
            mesophyll_n: 1.45,
        }
    }
}

/// Seasonal phenology snapshot for a species at a given day of year and
/// temperature.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SeasonState {
    /// Day of year (`1..=366`).
    pub day_of_year: f64,
    /// Ambient air temperature, °C.
    pub temperature_c: f64,
    /// Fraction of leaves currently retained on the tree (`0` = bare winter,
    /// `1` = full canopy).
    pub leaf_fraction: f64,
    /// Blade expansion maturity (`0.25` at bud break → `1.0` full-sized leaf).
    pub leaf_scale_factor: f64,
    /// Current foliar pigment concentrations (`µg / cm²`).
    pub pigments: LeafPigments,
}

/// Computed optical properties of a leaf from [`model_leaf_optics`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LeafOptics {
    /// Hemispherical reflectance spectrum `R(λ)` over 380–780 nm (`0..=1`).
    pub reflectance: Spectrum,
    /// Hemispherical transmittance spectrum `T(λ)` over 380–780 nm (`0..=1`).
    pub transmittance: Spectrum,
    /// Linear sRGB reflected albedo under CIE D65 daylight (`0..=1`).
    pub reflectance_rgb: [f32; 3],
    /// Linear sRGB transmitted colour under CIE D65 daylight (`0..=1`).
    pub transmittance_rgb: [f32; 3],
    /// Diffuse transmission fraction `T / (R + T)` for `simbiguity_render::Material::transmission_diffuse`.
    pub transmission_diffuse: f32,
    /// Wavelength (nm) of peak reflectance in the visible band (400–700 nm).
    pub peak_visible_nm: f64,
}

/// Exponential integral `E₁(x) = ∫_x^∞ (e^(-t) / t) dt` for `x > 0`.
///
/// Uses the polynomial / rational approximations of Abramowitz & Stegun
/// (5.1.53 for `0 < x ≤ 1`, 5.1.56 for `x > 1`), accurate to `< 2 × 10⁻⁷`
/// using only deterministic `simbiguity-math::float` operations.
fn exp_integral_e1(x: f64) -> f64 {
    if x <= 0.0 || !x.is_finite() {
        return 0.0;
    }
    if x <= 1.0 {
        let p = -0.577_215_66
            + x * (0.999_991_93
                + x * (-0.249_910_55
                    + x * (0.055_199_68 + x * (-0.009_760_04 + x * 0.001_078_57))));
        p - float::ln(x)
    } else {
        let num = x * (x * (x * (x + 8.573_328_740_1) + 18.059_016_973_0) + 8.634_760_892_5)
            + 0.267_773_734_3;
        let den = x * (x * (x * (x + 9.573_322_345_4) + 25.632_956_148_6) + 21.099_653_082_7)
            + 3.958_496_922_8;
        (num / den) * float::exp(-x) / x
    }
}

/// Elementary plate hemispherical transmittance `τ(k) = (1 − k) e^(-k) + k² E₁(k)`
/// (Allen et al. 1969; Jacquemoud & Baret 1990 eq. 3).
fn plate_transmittance(k: f64) -> f64 {
    if k <= 1e-9 {
        return 1.0;
    }
    if k > 40.0 {
        return 0.0;
    }
    let t = (1.0 - k) * float::exp(-k) + k * k * exp_integral_e1(k);
    t.clamp(0.0, 1.0)
}

/// Composes two diffusing layers `(r_a, t_a)` over `(r_b, t_b)` via Stokes'
/// multiple-reflection sum.
fn compose_layers(r_a: f64, t_a: f64, r_b: f64, t_b: f64) -> (f64, f64) {
    let denom = (1.0 - r_a * r_b).max(1e-12);
    let r = r_a + (t_a * t_a * r_b) / denom;
    let t = (t_a * t_b) / denom;
    (r.clamp(0.0, 1.0), t.clamp(0.0, 1.0))
}

/// Evaluates reflectance and transmittance of one elementary mesophyll plate
/// with optical depth `k`, then stacks `n_layers ≥ 1` identical plates via
/// Stokes' recurrence.
fn prospect_n_plates(k: f64, n_layers: f64) -> (f64, f64) {
    let n = n_layers.clamp(1.0, 6.0);
    let tau = plate_transmittance(k / n);
    let r_s = SURFACE_REFLECTANCE;
    let t_a = 1.0 - r_s;
    let r_i = 1.0 - t_a / (LEAF_IOR * LEAF_IOR);
    let t_i = 1.0 - r_i;
    let denom = (1.0 - r_i * r_i * tau * tau).max(1e-12);
    let r1 = (r_s + t_a * t_i * r_i * tau * tau / denom).clamp(0.0, 1.0);
    let t1 = (t_a * t_i * tau / denom).clamp(0.0, 1.0);

    let whole = float::floor(n) as usize;
    let frac = n - whole as f64;
    let (mut r_lo, mut t_lo) = (r1, t1);
    for _ in 1..whole {
        (r_lo, t_lo) = compose_layers(r_lo, t_lo, r1, t1);
    }
    if frac <= 1e-9 {
        return (r_lo, t_lo);
    }
    let (r_hi, t_hi) = compose_layers(r_lo, t_lo, r1, t1);
    (r_lo + (r_hi - r_lo) * frac, t_lo + (t_hi - t_lo) * frac)
}

/// Computes full 81-band leaf reflectance and transmittance spectra and their
/// D65 linear sRGB colours from [`LeafPigments`].
pub fn model_leaf_optics(pigments: &LeafPigments) -> LeafOptics {
    let ca = pigments.chl_a.max(0.0);
    let cb = pigments.chl_b.max(0.0);
    let cc = pigments.carotenoid.max(0.0);
    let can = pigments.anthocyanin.max(0.0);
    let n = pigments.mesophyll_n.clamp(1.0, 6.0);

    let mut r_vals = [0.0; SAMPLES];
    let mut t_vals = [0.0; SAMPLES];
    for i in 0..SAMPLES {
        let k = ca * CHLOROPHYLL_A_ABSORPTION[i]
            + cb * CHLOROPHYLL_B_ABSORPTION[i]
            + cc * BETA_CAROTENE_ABSORPTION[i]
            + can * ANTHOCYANIN_ABSORPTION[i]
            + BASELINE_ABSORPTION;
        let (r, t) = prospect_n_plates(k, n);
        r_vals[i] = r;
        t_vals[i] = t;
    }

    let reflectance = Spectrum::new(r_vals);
    let transmittance = Spectrum::new(t_vals);

    // Find peak reflectance wavelength inside the visible band (400..=700 nm,
    // indices 4..=64).
    let mut peak_idx = 4usize;
    let mut peak_val = r_vals[4];
    for (i, &v) in r_vals.iter().enumerate().take(65).skip(4) {
        if v > peak_val {
            peak_val = v;
            peak_idx = i;
        }
    }
    let peak_visible_nm = Spectrum::wavelength(peak_idx);

    let d65 = Spectrum::d65();
    let zero_xyz = Xyz {
        x: 0.0,
        y: 0.0,
        z: 0.0,
    };
    let r_xyz = surface_xyz(&reflectance, &d65).unwrap_or(zero_xyz);
    let t_xyz = surface_xyz(&transmittance, &d65).unwrap_or(zero_xyz);
    let r_lin = r_xyz.to_linear_srgb().map(|c| c.clamp(0.0, 1.0) as f32);
    let t_lin = t_xyz.to_linear_srgb().map(|c| c.clamp(0.0, 1.0) as f32);

    let r_lum = r_xyz.y.max(0.0);
    let t_lum = t_xyz.y.max(0.0);
    let transmission_diffuse = if r_lum + t_lum > 1e-6 {
        (t_lum / (r_lum + t_lum)).clamp(0.0, 0.85) as f32
    } else {
        0.0
    };

    LeafOptics {
        reflectance,
        transmittance,
        reflectance_rgb: r_lin,
        transmittance_rgb: t_lin,
        transmission_diffuse,
        peak_visible_nm,
    }
}

/// Smooth Hermite step from `0` at `edge0` to `1` at `edge1`.
fn smoothstep(edge0: f64, edge1: f64, x: f64) -> f64 {
    if (edge1 - edge0).abs() <= 1e-12 {
        return if x >= edge1 { 1.0 } else { 0.0 };
    }
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Computes seasonal pigment concentrations and canopy retention for `species`
/// on `day_of_year` (`1..=366`) at ambient air temperature `temperature_c` (°C).
///
/// Cool autumn temperatures (`< 14 °C`) accelerate chlorophyll breakdown and
/// boost vacuolar anthocyanin synthesis in anthocyanin-producing species such
/// as maples.
pub fn seasonal_pigments(
    species: &Species,
    day_of_year: f64,
    temperature_c: f64,
) -> Result<SeasonState, PlantError> {
    if !(day_of_year.is_finite() && (1.0..=366.0).contains(&day_of_year)) {
        return Err(PlantError::InvalidDayOfYear);
    }
    if !(temperature_c.is_finite() && (-60.0..=60.0).contains(&temperature_c)) {
        return Err(PlantError::InvalidParameter(
            "temperature_c must be in -60..=60",
        ));
    }

    if species.evergreen {
        // Evergreens keep their needles year-round with mild winter darkening.
        let winter_chill =
            0.88 + 0.12 * float::sin((day_of_year - 80.0) * core::f64::consts::TAU / 365.0);
        return Ok(SeasonState {
            day_of_year,
            temperature_c,
            leaf_fraction: 1.0,
            leaf_scale_factor: 1.0,
            pigments: LeafPigments {
                chl_a: species.summer_chl_a * winter_chill,
                chl_b: species.summer_chl_b * winter_chill,
                carotenoid: species.carotenoid,
                anthocyanin: 0.0,
                mesophyll_n: species.mesophyll_n,
            },
        });
    }

    // Cooler temperatures pull autumn senescence slightly earlier and deepen red.
    let temp_shift = ((12.0 - temperature_c) * 0.9).clamp(-10.0, 12.0);
    let bud = species.bud_break_doy;
    let peak = species.autumn_peak_doy - temp_shift;
    let drop = species.leaf_drop_doy - temp_shift * 0.6;

    // Spring flush (0 -> 1 over ~18 days after bud break) and autumn abscission.
    let spring_in = smoothstep(bud - 4.0, bud + 14.0, day_of_year);
    let autumn_stay = 1.0 - smoothstep(peak + 10.0, drop, day_of_year);
    let leaf_fraction = (spring_in * autumn_stay).clamp(0.0, 1.0);

    // Leaf blades expand from tender buds (0.28x) to full summer size over 32 days.
    let leaf_scale_factor = 0.28 + 0.72 * smoothstep(bud - 2.0, bud + 30.0, day_of_year);

    // Chlorophyll rises through late spring, peaks in summer, then breaks down
    // sharply into autumn senescence.
    let chl_spring = 0.28 + 0.72 * smoothstep(bud, bud + 38.0, day_of_year);
    let senescence = smoothstep(peak - 34.0, peak + 4.0, day_of_year);
    let chl_factor = (chl_spring * (1.0 - 0.95 * senescence)).clamp(0.02, 1.0);

    // Carotenoids stay steady through summer and decline gently only near drop.
    let car_fade = 1.0 - 0.35 * smoothstep(peak + 6.0, drop, day_of_year);
    let car_factor = ((0.55 + 0.45 * smoothstep(bud, bud + 25.0, day_of_year)) * car_fade).max(0.1);

    // Anthocyanins are synthesised during autumn senescence, especially in
    // cool weather (< 14 °C).
    let cool_boost = (0.45 + 0.85 * smoothstep(18.0, 6.0, temperature_c)).clamp(0.35, 1.3);
    let anth_curve = smoothstep(peak - 24.0, peak, day_of_year)
        * (1.0 - 0.25 * smoothstep(peak + 14.0, drop, day_of_year));

    Ok(SeasonState {
        day_of_year,
        temperature_c,
        leaf_fraction,
        leaf_scale_factor,
        pigments: LeafPigments {
            chl_a: species.summer_chl_a * chl_factor,
            chl_b: species.summer_chl_b * chl_factor,
            carotenoid: species.carotenoid * car_factor,
            anthocyanin: species.autumn_anthocyanin * anth_curve * cool_boost,
            mesophyll_n: species.mesophyll_n,
        },
    })
}
