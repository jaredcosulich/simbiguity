//! Ice bearing-capacity teaching model: Gold (1971) `P = A · h²`.
//!
//! **Educational notice:** This module implements Gold's (1971) empirical
//! engineering correlation for uniform, sound freshwater lake ice as a physics
//! teaching aid. Real lake ice varies with currents, springs, cracks, snow
//! load, and thermal stress — **this is not real-world ice safety advice**.

use simbiguity_math::float::sqrt;

/// Conservative recommended working-load factor `A` in Gold (1971), kg/cm².
pub const GOLD_RECOMMENDED_A: f64 = 3.5;

/// Typical breakthrough / failure factor `A` in Gold (1971), kg/cm².
pub const GOLD_FAILURE_A: f64 = 17.5;

/// Common engineering equivalence factor for opaque white snow-ice relative to
/// clear black congelation ice (white ice counts at half thickness).
pub const SNOW_ICE_EQUIVALENCE: f64 = 0.5;

/// Plain-language disclaimer shown alongside every bearing-capacity readout.
pub const SAFETY_DISCLAIMER: &str =
    "Educational physics model (Gold 1971) — not real-world ice safety advice.";

/// Standard teaching load categories for floating lake ice.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum LoadClass {
    /// Below the recommended conservative walker limit (`< 10 cm` effective ice).
    Unsafe,
    /// Single person on foot (`>= 350 kg` conservative capacity, `~10 cm` at `A = 3.5`).
    Person,
    /// Snowmobile / ATV (`>= 600 kg` conservative capacity, `~13.1 cm` at `A = 3.5`).
    Snowmobile,
    /// Passenger car (`>= 1400 kg` conservative capacity, `20.0 cm` at `A = 3.5`).
    Car,
    /// Light pickup truck (`>= 2500 kg` conservative capacity, `~26.7 cm` at `A = 3.5`).
    LightTruck,
}

impl LoadClass {
    /// Representative reference mass (kg) used for this load badge at `A = 3.5`.
    pub const fn reference_mass_kg(self) -> f64 {
        match self {
            Self::Unsafe => 0.0,
            Self::Person => 350.0,
            Self::Snowmobile => 600.0,
            Self::Car => 1_400.0,
            Self::LightTruck => 2_500.0,
        }
    }

    /// Short human-readable label.
    pub const fn label(self) -> &'static str {
        match self {
            Self::Unsafe => "Stay off ice",
            Self::Person => "Walker",
            Self::Snowmobile => "Snowmobile",
            Self::Car => "Car",
            Self::LightTruck => "Light truck",
        }
    }
}

/// Effective bearing thickness in centimetres, counting clear black ice at 100%
/// and white snow-ice at 50% (`h_eff = (h_black + 0.5 · h_snow_ice) × 100`).
pub fn effective_thickness_cm(black_ice_m: f64, snow_ice_m: f64) -> f64 {
    (black_ice_m.max(0.0) + SNOW_ICE_EQUIVALENCE * snow_ice_m.max(0.0)) * 100.0
}

/// Gold (1971) allowable load `P = A · h_eff²` in kilograms.
///
/// For `black_ice_m = 0.20 m`, `snow_ice_m = 0.0`, `coeff_a = 3.5 kg/cm²`,
/// returns `1400.0 kg`.
pub fn gold_safe_load_kg(black_ice_m: f64, snow_ice_m: f64, coeff_a: f64) -> f64 {
    if coeff_a <= 0.0 || !coeff_a.is_finite() {
        return 0.0;
    }
    let h_cm = effective_thickness_cm(black_ice_m, snow_ice_m);
    coeff_a * h_cm * h_cm
}

/// Minimum effective clear-ice thickness (cm) required for `mass_kg` under
/// Gold's formula `h = √(P / A)`.
pub fn required_thickness_cm(mass_kg: f64, coeff_a: f64) -> f64 {
    if mass_kg <= 0.0 || coeff_a <= 0.0 || !mass_kg.is_finite() || !coeff_a.is_finite() {
        return 0.0;
    }
    sqrt(mass_kg / coeff_a)
}

/// Highest conservative [`LoadClass`] supported by `(black_ice_m, snow_ice_m)`
/// under Gold's recommended factor (`A = 3.5 kg/cm²`).
pub fn load_class_for_ice(black_ice_m: f64, snow_ice_m: f64) -> LoadClass {
    let capacity = gold_safe_load_kg(black_ice_m, snow_ice_m, GOLD_RECOMMENDED_A);
    if capacity >= LoadClass::LightTruck.reference_mass_kg() {
        LoadClass::LightTruck
    } else if capacity >= LoadClass::Car.reference_mass_kg() {
        LoadClass::Car
    } else if capacity >= LoadClass::Snowmobile.reference_mass_kg() {
        LoadClass::Snowmobile
    } else if capacity >= LoadClass::Person.reference_mass_kg() {
        LoadClass::Person
    } else {
        LoadClass::Unsafe
    }
}
