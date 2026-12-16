//! Byram's (1959) fireline intensity and flame length equations.
//!
//! Reference:
//! - Byram, G. M. (1959). *Combustion of forest fuels*. In K. P. Davis (Ed.),
//!   *Forest Fire: Control and Use* (pp. 61–89). McGraw-Hill.
//! - Alexander, M. E. (1982). *Calculating and interpreting forest fire
//!   intensities*. Canadian Journal of Botany, 60(4), 349–357.

use simbiguity_math::float::powf;

use crate::error::{check_non_negative, WildfireError};

/// Byram's (1959) SI flame-length coefficient: `L = 0.0775 * I^0.46` (m),
/// where `I` is fireline intensity in kW/m.
pub const BYRAM_FLAME_COEFF: f64 = 0.0775;

/// Byram's (1959) flame-length power exponent (`0.46`).
pub const BYRAM_FLAME_EXPONENT: f64 = 0.46;

/// Computes Byram's (1959) fireline intensity `I = H * w * R` in **kW/m**.
///
/// # Parameters
/// - `heat_yield_kj_kg`: low heat of combustion `H` (kJ/kg, typically `~18_000`–`18_608`).
/// - `fuel_consumed_kg_m2`: mass of fuel consumed per unit area `w` (kg/m²).
/// - `spread_rate_m_s`: forward rate of spread `R` (m/s).
///
/// # Units
/// `(kJ / kg) * (kg / m²) * (m / s) = kJ / (m · s) = kW / m`.
pub fn fireline_intensity(
    heat_yield_kj_kg: f64,
    fuel_consumed_kg_m2: f64,
    spread_rate_m_s: f64,
) -> Result<f64, WildfireError> {
    check_non_negative("heat_yield_kj_kg", heat_yield_kj_kg)?;
    check_non_negative("fuel_consumed_kg_m2", fuel_consumed_kg_m2)?;
    check_non_negative("spread_rate_m_s", spread_rate_m_s)?;
    Ok(heat_yield_kj_kg * fuel_consumed_kg_m2 * spread_rate_m_s)
}

/// Computes Byram's fireline intensity directly from Rothermel's heat per unit
/// area `H_A` (kJ/m²) and forward spread rate `R` (m/s): `I = H_A * R` (kW/m).
pub fn fireline_intensity_from_heat_per_area(
    heat_per_unit_area_kj_m2: f64,
    spread_rate_m_s: f64,
) -> Result<f64, WildfireError> {
    check_non_negative("heat_per_unit_area_kj_m2", heat_per_unit_area_kj_m2)?;
    check_non_negative("spread_rate_m_s", spread_rate_m_s)?;
    Ok(heat_per_unit_area_kj_m2 * spread_rate_m_s)
}

/// Computes Byram's (1959) surface flame length `L = 0.0775 * I^0.46` in **metres**
/// from fireline intensity `intensity_kw_m` (kW/m).
pub fn flame_length(intensity_kw_m: f64) -> Result<f64, WildfireError> {
    check_non_negative("intensity_kw_m", intensity_kw_m)?;
    if intensity_kw_m == 0.0 {
        return Ok(0.0);
    }
    Ok(BYRAM_FLAME_COEFF * powf(intensity_kw_m, BYRAM_FLAME_EXPONENT))
}
