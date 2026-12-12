//! Snowpack density, thermal conductivity, albedo aging, and compaction.
//!
//! - **Fresh snowfall density** follows Hedstrom & Pomeroy (1998):
//!   `ρ_fresh(T) = 67.92 + 51.25 · exp(T / 2.59)` kg/m³ for air temperature `T`
//!   in °C (`T ≤ 0`), yielding ~100 kg/m³ near −1.2 °C and lighter powder at
//!   colder temperatures.
//! - **Compaction** follows Anderson (1976), combining destructive metamorphism
//!   (rounding of dendritic crystals) and overburden settling under the weight
//!   of the snowpack itself. Every compaction step preserves snow water
//!   equivalent (`SWE = depth × density`) exactly.
//! - **Albedo** decays exponentially from `0.85` (fresh snow) toward `0.50`
//!   (aged granular snow) after USACE (1956) and Warren & Wiscombe (1980).
//! - **Thermal conductivity** follows Sturm et al. (1997) as a function of
//!   snow density.

use simbiguity_math::float::exp;

/// Fresh-snow broadband solar albedo (USACE 1956; Warren & Wiscombe 1980).
pub const FRESH_SNOW_ALBEDO: f64 = 0.85;

/// Old/aged granular snow broadband solar albedo (USACE 1956; Warren & Wiscombe 1980).
pub const OLD_SNOW_ALBEDO: f64 = 0.50;

/// Minimum allowed snowpack density (very cold light powder), kg/m³.
pub const MIN_SNOW_DENSITY: f64 = 50.0;

/// Maximum density reached by natural seasonal compaction (dense old snow /
/// firn), kg/m³.
pub const MAX_COMPACTED_DENSITY: f64 = 550.0;

/// Density of liquid water used to convert SWE (kg/m²) to water depth (mm),
/// kg/m³ (`1 kg/m² = 1 mm` of liquid water).
pub const WATER_DENSITY: f64 = 1000.0;

/// Fresh snowfall density (kg/m³) from air temperature `temp_c` (°C) using
/// Hedstrom & Pomeroy (1998):
///
/// `ρ_fresh(T) = 67.92 + 51.25 · exp(T / 2.59)`
///
/// Clamped to `[50, 250]` kg/m³ so wet sleet near `+1 °C` and Arctic cold stay
/// within physical bounds.
pub fn fresh_snow_density(temp_c: f64) -> f64 {
    let t = temp_c.clamp(-40.0, 2.0);
    let rho = 67.92 + 51.25 * exp(t / 2.59);
    rho.clamp(MIN_SNOW_DENSITY, 250.0)
}

/// Snowpack broadband solar albedo as a function of snow age `age_s` (seconds)
/// and whether the pack is actively melting (`melting`).
///
/// Decays exponentially from [`FRESH_SNOW_ALBEDO`] (`0.85`) to
/// [`OLD_SNOW_ALBEDO`] (`0.50`) with a ~4-day time constant when warm/melting
/// and ~10-day time constant when cold and dry (USACE 1956; Verseghy 1991).
pub fn snow_albedo(age_s: f64, melting: bool) -> f64 {
    let age_days = (age_s.max(0.0)) / 86_400.0;
    let tau_days = if melting { 3.5 } else { 10.0 };
    OLD_SNOW_ALBEDO + (FRESH_SNOW_ALBEDO - OLD_SNOW_ALBEDO) * exp(-age_days / tau_days)
}

/// Effective thermal conductivity of snow `k_snow(ρ)` in W/(m·K) from density
/// `density_kg_m3` using Sturm et al. (1997).
pub fn snow_conductivity(density_kg_m3: f64) -> f64 {
    let g_cm3 = (density_kg_m3.clamp(MIN_SNOW_DENSITY, 600.0)) / 1000.0;
    if g_cm3 < 0.156 {
        0.023 + 0.234 * g_cm3
    } else {
        0.138 - 1.01 * g_cm3 + 3.233 * g_cm3 * g_cm3
    }
}

/// Snow water equivalent (mm of liquid water, numerically identical to kg/m²)
/// for a layer of thickness `depth_m` (metres) and `density_kg_m3` (kg/m³).
///
/// Ten centimetres (`0.10 m`) of fresh snow at `100 kg/m³` is `10.0 mm` of
/// water.
pub fn swe_mm(depth_m: f64, density_kg_m3: f64) -> f64 {
    if depth_m <= 0.0 || density_kg_m3 <= 0.0 {
        return 0.0;
    }
    (depth_m * density_kg_m3) * (1000.0 / WATER_DENSITY)
}

/// Advances snowpack density by `dt_s` seconds under Anderson (1976)
/// overburden compaction and destructive metamorphism, returning the updated
/// `(depth_m, density_kg_m3)` while conserving SWE (`depth × density`).
pub fn compact_snow(
    depth_m: f64,
    density_kg_m3: f64,
    snow_temp_c: f64,
    liquid_water_kg_m2: f64,
    dt_s: f64,
) -> (f64, f64) {
    if depth_m <= 0.0 || density_kg_m3 <= 0.0 || dt_s <= 0.0 {
        return (depth_m.max(0.0), density_kg_m3.max(MIN_SNOW_DENSITY));
    }
    let swe = depth_m * density_kg_m3;
    let rho = density_kg_m3.clamp(MIN_SNOW_DENSITY, MAX_COMPACTED_DENSITY);
    let t_below = (-snow_temp_c).max(0.0);

    // Anderson (1976) constants converted to SI (s^-1, kg/m^3, kg/m^2):
    // 1. Overburden compaction: proportional to half the pack's SWE load.
    let c1 = 2.8e-6; // (m^2 / kg) / s
    let c2 = 0.021; // m^3 / kg
    let overburden = c1 * (0.5 * swe) * exp(-0.08 * t_below - c2 * rho);

    // 2. Destructive metamorphism (settling of new dendritic snow toward ~150 kg/m^3).
    let c3 = 2.778e-6; // s^-1 (~0.01 / h)
    let c4 = 0.046; // m^3 / kg
    let rho_d = 150.0;
    let wet_boost = if liquid_water_kg_m2 > 0.0 { 2.0 } else { 1.0 };
    let excess = (rho - rho_d).max(0.0);
    let meta = c3 * wet_boost * exp(-0.046 * t_below - c4 * excess);

    // Exponential update avoids overshoot even at large time steps.
    let rate = (overburden + meta).max(0.0);
    let new_rho = simbiguity_math::clamp_f64(rho * exp(rate * dt_s), rho, MAX_COMPACTED_DENSITY);
    let new_depth = swe / new_rho;
    (new_depth, new_rho)
}
