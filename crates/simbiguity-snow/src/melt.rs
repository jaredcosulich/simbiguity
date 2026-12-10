//! Surface energy balance and snowmelt.
//!
//! Each snow-covered element exchanges energy with the sun, sky and air:
//!
//! ```text
//! Q_net = Q_sw + Q_lw + Q_h   [W/m²]
//! ```
//!
//! - **Shortwave** `Q_sw = (1 − α) · (S_dir · max(0, n · sun) + S_diff · sky)`,
//!   where snow albedo `α` decays with age from `0.85` (fresh) toward `0.50`
//!   (old). South-facing slopes receive much larger `n · sun` than shaded
//!   north slopes, and thin snow over dark surfaces absorbs additional solar
//!   energy.
//! - **Longwave** `Q_lw = ε · (ε_sky · σ · T_air⁴ − σ · T_s⁴)`.
//! - **Sensible heat** `Q_h = ρ_air · c_p · C_h · (u₀ + u) · (T_air − T_s)`.
//!
//! Positive energy first warms the snowpack's cold content to `0 °C`
//! (`c_ice = 2040 J/(kg·K)`); any surplus melts solid snow at the latent heat
//! of fusion [`LATENT_HEAT_FUSION_J_PER_KG`] (`334 kJ/kg`).

use simbiguity_math::float::sqrt;
use simbiguity_math::Vec3;

use crate::pack::snow_albedo;
use crate::{SnowElement, WeatherInputs};

/// Specific latent heat of fusion of ice/snow `L_f`, J/kg (`334 kJ/kg`).
pub const LATENT_HEAT_FUSION_J_PER_KG: f64 = 334_000.0;

/// Specific heat capacity of ice crystals `c_ice`, J/(kg·K) (Incropera).
pub const ICE_SPECIFIC_HEAT_J_PER_KG_K: f64 = 2040.0;

/// Stefan–Boltzmann constant `σ`, W/(m²·K⁴).
pub const STEFAN_BOLTZMANN: f64 = 5.670_374_419e-8;

/// Thermal infrared emissivity of snow (Warren & Wiscombe 1980).
pub const SNOW_EMISSIVITY: f64 = 0.98;

/// Freezing temperature of water in kelvin (`0 °C`).
pub const ZERO_C_KELVIN: f64 = 273.15;

/// Bulk turbulent sensible-heat transfer coefficient `C_h` over snow.
const SENSIBLE_TRANSFER_COEFF: f64 = 0.0020;

/// Air density near freezing, kg/m³.
const AIR_DENSITY: f64 = 1.29;

/// Specific heat of air at constant pressure, J/(kg·K).
const AIR_SPECIFIC_HEAT: f64 = 1005.0;

/// Maximum capillary liquid-water holding fraction of solid snow SWE (7 %).
const LIQUID_RETENTION_FRACTION: f64 = 0.07;

/// Breakdown of surface energy fluxes for one element, in W/m².
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EnergyFlux {
    /// Absorbed shortwave (solar) radiation, W/m² (always `≥ 0`).
    pub shortwave_w_m2: f64,
    /// Net longwave (thermal infrared) radiation, W/m².
    pub longwave_w_m2: f64,
    /// Turbulent sensible heat flux from air and wind, W/m².
    pub sensible_w_m2: f64,
    /// Total net energy flux into the surface, W/m².
    pub net_w_m2: f64,
    /// Effective broadband albedo used for shortwave absorption (`0..=1`).
    pub albedo: f64,
}

/// Exact energy (joules) required to warm `mass_kg` of snow/ice from `temp_c`
/// (`≤ 0 °C`) to `0 °C` and melt it completely into liquid water at `0 °C`.
///
/// For `1.0 kg` at `0.0 °C`, this returns `334_000.0 J` (`334 kJ`).
pub fn melt_energy_joules(mass_kg: f64, temp_c: f64) -> f64 {
    if mass_kg <= 0.0 {
        return 0.0;
    }
    let cold_c = (-temp_c).max(0.0);
    mass_kg * (ICE_SPECIFIC_HEAT_J_PER_KG_K * cold_c + LATENT_HEAT_FUSION_J_PER_KG)
}

/// Computes the surface energy balance (W/m²) on `elem` under `weather`.
pub fn surface_energy_flux(elem: &SnowElement, weather: &WeatherInputs) -> EnergyFlux {
    let melting = elem.temperature_c >= -0.05 && weather.air_temp_c > -1.0;
    let pack_albedo = snow_albedo(elem.age_s, melting);
    // Thin snow (< 3 cm) lets dark underlying surfaces (slate, soil) absorb
    // extra solar warmth, helping patches clear faster.
    let opacity = (elem.depth_m / 0.03).clamp(0.0, 1.0);
    let sub_albedo = elem.substrate_albedo.clamp(0.02, 0.95);
    let albedo = sub_albedo + (pack_albedo - sub_albedo) * opacity;

    let sun_cos = unit_dot(elem.normal, weather.sun_direction).max(0.0);
    let sky = elem.sky_visibility.clamp(0.0, 1.0);
    let direct = weather.direct_solar_w_m2.max(0.0) * sun_cos;
    let diffuse = weather.diffuse_solar_w_m2.max(0.0) * sky;
    let shortwave_w_m2 = (1.0 - albedo) * (direct + diffuse);

    let cloud = weather.cloud_cover.clamp(0.0, 1.0);
    let sky_eps = (0.72 + 0.24 * cloud).clamp(0.70, 0.98);
    let t_air_k = (weather.air_temp_c + ZERO_C_KELVIN).max(180.0);
    let t_surf_k = (elem.temperature_c.min(0.0) + ZERO_C_KELVIN).max(180.0);
    let t_air_4 = t_air_k * t_air_k * t_air_k * t_air_k;
    let t_surf_4 = t_surf_k * t_surf_k * t_surf_k * t_surf_k;
    let longwave_w_m2 = SNOW_EMISSIVITY * STEFAN_BOLTZMANN * (sky_eps * t_air_4 - t_surf_4) * sky;

    let wind_speed = sqrt(weather.wind.x * weather.wind.x + weather.wind.z * weather.wind.z);
    let sensible_w_m2 = AIR_DENSITY
        * AIR_SPECIFIC_HEAT
        * SENSIBLE_TRANSFER_COEFF
        * (0.5 + wind_speed)
        * (weather.air_temp_c - elem.temperature_c.min(0.0));

    let net_w_m2 = shortwave_w_m2 + longwave_w_m2 + sensible_w_m2;
    EnergyFlux {
        shortwave_w_m2,
        longwave_w_m2,
        sensible_w_m2,
        net_w_m2,
        albedo,
    }
}

/// Applies a net surface energy flux `flux_w_m2` (W/m²) to `elem` over `dt_s`
/// seconds, returning the melted SWE (kg/m²) and drained runoff (kg/m²).
///
/// Positive energy first warms the pack to `0 °C`, then melts solid snow at
/// `L_f = 334 kJ/kg`. Negative energy refreezes held liquid water before
/// cooling the snowpack below `0 °C`.
pub fn apply_energy_balance(
    elem: &mut SnowElement,
    flux_w_m2: f64,
    air_temp_c: f64,
    dt_s: f64,
) -> (f64, f64) {
    if elem.depth_m <= 0.0 || dt_s <= 0.0 || !flux_w_m2.is_finite() {
        return (0.0, 0.0);
    }

    let mut swe = elem.swe_kg_m2();
    let energy_j_m2 = flux_w_m2 * dt_s;
    let mut melted_swe = 0.0;
    let mut runoff = 0.0;

    if energy_j_m2 > 0.0 {
        let mut remaining_j = energy_j_m2;

        // 1. Warm cold content to 0 °C.
        if elem.temperature_c < 0.0 && swe > 0.0 {
            let cold_content_j = swe * ICE_SPECIFIC_HEAT_J_PER_KG_K * (-elem.temperature_c);
            if remaining_j >= cold_content_j {
                remaining_j -= cold_content_j;
                elem.temperature_c = 0.0;
            } else {
                elem.temperature_c += remaining_j / (swe * ICE_SPECIFIC_HEAT_J_PER_KG_K);
                remaining_j = 0.0;
            }
        }

        // 2. Melt solid snow at L_f = 334 kJ/kg.
        if remaining_j > 0.0 && swe > 0.0 {
            let potential_melt = remaining_j / LATENT_HEAT_FUSION_J_PER_KG;
            melted_swe = potential_melt.min(swe);
            swe -= melted_swe;
            elem.liquid_water_kg_m2 += melted_swe;
        }
    } else if energy_j_m2 < 0.0 {
        let mut cooling_j = -energy_j_m2;

        // 1. Refreeze retained liquid water first.
        if elem.liquid_water_kg_m2 > 0.0 {
            let freeze_capacity = cooling_j / LATENT_HEAT_FUSION_J_PER_KG;
            let refrozen = freeze_capacity.min(elem.liquid_water_kg_m2);
            elem.liquid_water_kg_m2 -= refrozen;
            swe += refrozen;
            cooling_j -= refrozen * LATENT_HEAT_FUSION_J_PER_KG;
        }

        // 2. Cool solid snowpack below 0 °C (bounded by air temperature floor).
        if cooling_j > 0.0 && swe > 0.0 {
            let dt_cool = cooling_j / (swe * ICE_SPECIFIC_HEAT_J_PER_KG_K);
            let floor_c = air_temp_c.min(-40.0).min(elem.temperature_c);
            elem.temperature_c = (elem.temperature_c - dt_cool).max(floor_c).min(0.0);
        }
    }

    // 3. Drain liquid water above capillary holding capacity.
    if swe <= 1e-12 {
        runoff += elem.liquid_water_kg_m2;
        elem.clear_snow();
    } else {
        elem.depth_m = swe / elem.density_kg_m3;
        let max_liquid = LIQUID_RETENTION_FRACTION * swe;
        if elem.liquid_water_kg_m2 > max_liquid {
            runoff += elem.liquid_water_kg_m2 - max_liquid;
            elem.liquid_water_kg_m2 = max_liquid;
        }
    }

    (melted_swe, runoff)
}

#[inline]
fn unit_dot(a: Vec3, b: Vec3) -> f64 {
    let la = sqrt(a.x * a.x + a.y * a.y + a.z * a.z);
    let lb = sqrt(b.x * b.x + b.y * b.y + b.z * b.z);
    if la <= 0.0 || lb <= 0.0 {
        return 0.0;
    }
    (a.x * b.x + a.y * b.y + a.z * b.z) / (la * lb)
}
