//! Pond and lake ice growth by Stefan's law with snow insulation.
//!
//! Standing water at `0 °C` freezes from the top down as heat conducts upward
//! through the existing ice slab (thickness `h`) and any snow blanket
//! (thickness `h_s`) on top (Ashton 1986; Leppäranta 1993):
//!
//! ```text
//! ρ_ice · L_f · (h / k_ice + h_s / k_snow) · dh/dt = ΔT
//! ```
//!
//! With bare ice (`h_s = 0`), integrating at constant freezing temperature
//! `ΔT = -T_air > 0` yields Stefan's classic square-root law:
//!
//! ```text
//! h(t) = √(2 · k_ice · ΔT · t / (ρ_ice · L_f))
//! ```
//!
//! For `k_ice = 2.2 W/(m·K)`, `ρ_ice = 917 kg/m³`, `L_f = 334 kJ/kg`, one day
//! at `−10 °C` grows `11.14 cm` of ice, and four days grows exactly twice as
//! much (`22.28 cm`).
//!
//! Above `0 °C`, ice thaws in reverse from sensible and radiative heat input.

use simbiguity_math::float::sqrt;

use crate::error::{check_positive, SnowError};
use crate::melt::LATENT_HEAT_FUSION_J_PER_KG;

/// Thermal conductivity of freshwater lake ice near 0 °C, W/(m·K) (Ashton 1986).
pub const DEFAULT_ICE_CONDUCTIVITY: f64 = 2.2;

/// Density of freshwater ice, kg/m³ (Serway & Jewett; Incropera).
pub const DEFAULT_ICE_DENSITY: f64 = 917.0;

/// Typical thermal conductivity of insulating snow cover on lake ice, W/(m·K)
/// (Sturm et al. 1997 for settled ~250 kg/m³ snow).
pub const DEFAULT_SNOW_INSULATION_CONDUCTIVITY: f64 = 0.20;

/// Surface heat-transfer coefficient for ice thaw above 0 °C, W/(m²·K)
/// (Ashton 1986, typical open-pond sensible + longwave thaw rate).
const THAW_HEAT_TRANSFER_W_M2_K: f64 = 20.0;

/// Closed-form Stefan's law thickness (metres) for bare lake ice after
/// `seconds` at `delta_t_c` degrees below freezing (`ΔT > 0`):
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

/// Pond or lake ice cover growing by Stefan's law with snow insulation and
/// thawing above freezing.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Ice {
    /// Current ice thickness, metres (`≥ 0`).
    pub thickness_m: f64,
    /// Cumulative freezing degree-days (°C·days) experienced since creation.
    pub freezing_degree_days: f64,
    /// Thermal conductivity of ice `k_ice`, W/(m·K).
    pub k_ice: f64,
    /// Density of ice `ρ_ice`, kg/m³.
    pub rho_ice: f64,
    /// Latent heat of fusion `L_f`, J/kg.
    pub latent_heat: f64,
    /// Thermal conductivity of snow resting on the ice `k_snow`, W/(m·K).
    pub k_snow: f64,
}

impl Default for Ice {
    fn default() -> Self {
        Self::new()
    }
}

impl Ice {
    /// Open water (`thickness_m = 0.0`) with standard freshwater lake-ice
    /// constants (`k_ice = 2.2 W/(m·K)`, `ρ_ice = 917 kg/m³`,
    /// `L_f = 334 kJ/kg`, `k_snow = 0.20 W/(m·K)`).
    pub const fn new() -> Self {
        Self {
            thickness_m: 0.0,
            freezing_degree_days: 0.0,
            k_ice: DEFAULT_ICE_CONDUCTIVITY,
            rho_ice: DEFAULT_ICE_DENSITY,
            latent_heat: LATENT_HEAT_FUSION_J_PER_KG,
            k_snow: DEFAULT_SNOW_INSULATION_CONDUCTIVITY,
        }
    }

    /// Creates an ice slab with validated custom thermophysical constants.
    pub fn with_params(
        k_ice: f64,
        rho_ice: f64,
        latent_heat: f64,
        k_snow: f64,
    ) -> Result<Self, SnowError> {
        Ok(Self {
            thickness_m: 0.0,
            freezing_degree_days: 0.0,
            k_ice: check_positive(k_ice, "k_ice")?,
            rho_ice: check_positive(rho_ice, "rho_ice")?,
            latent_heat: check_positive(latent_heat, "latent_heat")?,
            k_snow: check_positive(k_snow, "k_snow")?,
        })
    }

    /// Current ice thickness in centimetres.
    #[inline]
    pub fn thickness_cm(&self) -> f64 {
        self.thickness_m * 100.0
    }

    /// Advances the pond ice by `dt_s` seconds under air temperature
    /// `air_temp_c` (°C) and insulating snow cover `snow_depth_m` (metres),
    /// using [`Self::k_snow`].
    pub fn step(&mut self, dt_s: f64, air_temp_c: f64, snow_depth_m: f64) {
        self.step_with_snow_k(dt_s, air_temp_c, snow_depth_m, self.k_snow, 0.0);
    }

    /// Advances the pond ice by `dt_s` seconds with an explicit snow thermal
    /// conductivity `k_snow` (W/(m·K)) and optional extra absorbed solar flux
    /// `absorbed_solar_w_m2` (W/m²) during thaw.
    pub fn step_with_snow_k(
        &mut self,
        dt_s: f64,
        air_temp_c: f64,
        snow_depth_m: f64,
        k_snow: f64,
        absorbed_solar_w_m2: f64,
    ) {
        if dt_s <= 0.0 || !dt_s.is_finite() || !air_temp_c.is_finite() {
            return;
        }
        let h0 = self.thickness_m.max(0.0);
        let denom = self.rho_ice * self.latent_heat;
        if denom <= 0.0 {
            return;
        }

        if air_temp_c < 0.0 {
            let delta_t = -air_temp_c;
            self.freezing_degree_days += delta_t * (dt_s / 86_400.0);
            let snow_h = snow_depth_m.max(0.0);
            let r_snow = if snow_h > 0.0 && k_snow > 0.0 {
                self.k_ice * (snow_h / k_snow)
            } else {
                0.0
            };
            // Exact integral of ρ·L·(h/k_ice + h_s/k_snow) dh = ΔT dt:
            // (h1 + r_snow)^2 = (h0 + r_snow)^2 + 2·k_ice·ΔT·dt / (ρ·L)
            let shifted = h0 + r_snow;
            let rhs = shifted * shifted + 2.0 * self.k_ice * delta_t * dt_s / denom;
            self.thickness_m = (sqrt(rhs) - r_snow).max(h0);
        } else if h0 > 0.0 {
            let q_thaw = THAW_HEAT_TRANSFER_W_M2_K * air_temp_c + absorbed_solar_w_m2.max(0.0);
            // Snow blanket slows thaw slightly until it clears.
            let shield = 1.0 / (1.0 + snow_depth_m.max(0.0) * 15.0);
            let dh = (q_thaw * shield * dt_s) / denom;
            self.thickness_m = (h0 - dh).max(0.0);
        }
    }
}
