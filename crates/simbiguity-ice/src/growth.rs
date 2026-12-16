//! Closed-form ice growth references (Stefan, Anderson 1961, Lebedev 1938) and
//! snow thermal-insulation equivalence.
//!
//! All physical constants match `simbiguity-snow` (`k_ice = 2.2 W/(m·K)`,
//! `ρ_ice = 917 kg/m³`, `L_f = 334 kJ/kg`) without introducing an
//! engine-to-engine dependency.

use simbiguity_math::float::{powf, sqrt};

/// Thermal conductivity of freshwater ice near 0 °C, W/(m·K) (Ashton 1986).
pub const ICE_CONDUCTIVITY: f64 = 2.2;

/// Density of clear congelation ice, kg/m³.
pub const ICE_DENSITY: f64 = 917.0;

/// Density of white snow-ice (frozen slush), kg/m³ (Leppäranta 1983).
pub const SNOW_ICE_DENSITY: f64 = 880.0;

/// Thermal conductivity of white snow-ice, W/(m·K).
pub const SNOW_ICE_CONDUCTIVITY: f64 = 1.8;

/// Latent heat of fusion of water/ice, J/kg.
pub const LATENT_HEAT_FUSION: f64 = 334_000.0;

/// Specific heat capacity of liquid water near 0 °C, J/(kg·K).
pub const WATER_SPECIFIC_HEAT: f64 = 4_186.0;

/// Default thermal conductivity of settled snow cover on ice, W/(m·K)
/// (Sturm et al. 1997 for ~250–300 kg/m³ snow).
pub const DEFAULT_SNOW_CONDUCTIVITY: f64 = 0.20;

/// Reference freshwater density used in buoyancy calculations, kg/m³.
pub const FRESH_WATER_DENSITY_REF: f64 = 1_000.0;

/// Reference polar seawater density (`S = 35 psu`, `T ≈ −1.9 °C`), kg/m³.
pub const SEAWATER_DENSITY_REF: f64 = 1_026.0;

/// Seconds in one mean solar day.
pub const SECONDS_PER_DAY: f64 = 86_400.0;

/// General Stefan's law thickness (metres) for bare ice after `seconds` at
/// `delta_t_c` degrees below freezing (`ΔT = T_f − T_air > 0`):
///
/// `h = √(2 · k_ice · ΔT · t / (ρ_ice · L_f))`
pub fn stefan_thickness(
    delta_t_c: f64,
    seconds: f64,
    k_ice: f64,
    rho_ice: f64,
    latent_heat: f64,
) -> f64 {
    if delta_t_c <= 0.0 || seconds <= 0.0 || k_ice <= 0.0 || rho_ice <= 0.0 || latent_heat <= 0.0 {
        return 0.0;
    }
    sqrt(2.0 * k_ice * delta_t_c * seconds / (rho_ice * latent_heat))
}

/// Stefan's law bare-ice thickness (metres) from cumulative freezing
/// degree-days (`fdd`, °C·days) using textbook constants (`k = 2.2 W/(m·K)`,
/// `ρ = 917 kg/m³`, `L_f = 334 kJ/kg`).
///
/// Gives `0.3523 m` (`35.23 cm`) at `100 °C·days` (`α ≈ 3.523 cm / √(°C·day)`).
pub fn stefan_thickness_from_fdd(fdd: f64) -> f64 {
    if fdd <= 0.0 || !fdd.is_finite() {
        return 0.0;
    }
    stefan_thickness(
        fdd,
        SECONDS_PER_DAY,
        ICE_CONDUCTIVITY,
        ICE_DENSITY,
        LATENT_HEAT_FUSION,
    )
}

/// Anderson (1961) empirical lake-ice thickness (centimetres) from cumulative
/// freezing degree-days (`fdd`, °C·days): positive root of
/// `h² + 5.1·h = 6.7·FDD`.
///
/// Gives `23.46 cm` at `FDD = 100 °C·days`.
pub fn anderson_1961_thickness_cm(fdd: f64) -> f64 {
    if fdd <= 0.0 || !fdd.is_finite() {
        return 0.0;
    }
    0.5 * (-5.1 + sqrt(5.1 * 5.1 + 4.0 * 6.7 * fdd))
}

/// Lebedev (1938) empirical sea-ice thickness (centimetres) from cumulative
/// freezing degree-days (`fdd`, °C·days): `h = 1.33 · FDD^0.58`.
///
/// Gives `73.09 cm` at `FDD = 1000 °C·days`.
pub fn lebedev_thickness_cm(fdd: f64) -> f64 {
    if fdd <= 0.0 || !fdd.is_finite() {
        return 0.0;
    }
    1.33 * powf(fdd, 0.58)
}

/// Equivalent thickness of solid ice (metres) that has the same thermal
/// resistance as `snow_depth_m` metres of snow:
///
/// `h_eq = h_s · (k_ice / k_snow)`
///
/// For `h_s = 0.10 m`, `k_snow = 0.20 W/(m·K)`, `k_ice = 2.2 W/(m·K)`,
/// returns `1.10 m`.
pub fn snow_equivalent_ice_m(snow_depth_m: f64, k_snow: f64, k_ice: f64) -> f64 {
    if snow_depth_m <= 0.0
        || k_snow <= 0.0
        || k_ice <= 0.0
        || !snow_depth_m.is_finite()
        || !k_snow.is_finite()
        || !k_ice.is_finite()
    {
        return 0.0;
    }
    snow_depth_m * (k_ice / k_snow)
}
