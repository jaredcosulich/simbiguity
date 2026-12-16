//! Nocturnal surface radiative cooling, dew/frost deposition and radiation fog.

use simbiguity_core::{Rng, Seconds, Simulation, Snapshot};
use simbiguity_math::float::exp;

use super::{
    clamp_range, fog_visibility_m, latent_heat_vapourisation, saturation_mixing_ratio,
    CLEAR_VISIBILITY_M, CP_DRY, EPSILON, KELVIN_OFFSET, LATENT_HEAT_SUBLIMATION, RHO_AIR, R_DRY,
    STANDARD_PRESSURE_HPA,
};
use crate::derived::{clamp01, dew_point, relative_humidity, saturation_vapour_pressure};
use crate::error::{in_range, WeatherError};

/// Configuration for a nocturnal surface energy-balance and radiation-fog
/// simulation ([`NightSurface`]).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NightSurfaceConfig {
    /// Starting grass / ground surface temperature at sunset, °C.
    pub initial_surface_temp_c: f64,
    /// Starting near-surface (2 m) air temperature at sunset, °C.
    pub initial_air_temp_c: f64,
    /// Starting near-surface air dew point, °C (`<= initial_air_temp_c`).
    pub initial_dew_point_c: f64,
    /// Clear-sky net outgoing longwave radiation from the surface, W/m²
    /// (typically 55–85 W/m² on a clear night).
    pub net_longwave_w_per_m2: f64,
    /// Cloud cover fraction, `0..=1` (clouds blanket outgoing longwave loss).
    pub cloud_cover: f64,
    /// Near-surface wind speed, m/s (calm nights `< 1 m/s` favour dew and fog).
    pub wind_speed_m_s: f64,
    /// Effective areal heat capacity of the radiating turf/topsoil layer, J/(m²·K).
    pub surface_heat_capacity_j_per_m2_k: f64,
    /// Depth of the shallow nocturnal boundary air layer, m.
    pub air_layer_depth_m: f64,
}

impl NightSurfaceConfig {
    /// A clear, calm autumn/spring night starting at sunset (20:00): grass at
    /// 14 °C, air at 15 °C, dew point 11.5 °C, 72 W/m² net longwave loss and a
    /// light 0.5 m/s drift — dew forms before midnight and radiation fog thickens
    /// by dawn.
    pub const CLEAR_CALM_NIGHT: NightSurfaceConfig = NightSurfaceConfig {
        initial_surface_temp_c: 14.0,
        initial_air_temp_c: 15.0,
        initial_dew_point_c: 11.5,
        net_longwave_w_per_m2: 72.0,
        cloud_cover: 0.0,
        wind_speed_m_s: 0.5,
        surface_heat_capacity_j_per_m2_k: 65_000.0,
        air_layer_depth_m: 48.0,
    };

    /// A clear, cold winter night starting just above freezing: surface cools
    /// past both 0 °C and the dew point, depositing hoar frost (`frost_mm`).
    pub const FROSTY_NIGHT: NightSurfaceConfig = NightSurfaceConfig {
        initial_surface_temp_c: 2.0,
        initial_air_temp_c: 3.0,
        initial_dew_point_c: -0.5,
        net_longwave_w_per_m2: 72.0,
        cloud_cover: 0.0,
        wind_speed_m_s: 0.4,
        surface_heat_capacity_j_per_m2_k: 65_000.0,
        air_layer_depth_m: 48.0,
    };

    /// Validates all parameters are finite and physically sensible.
    pub fn validate(&self) -> Result<NightSurfaceConfig, WeatherError> {
        use WeatherError::InvalidParameter as P;
        in_range(
            self.initial_surface_temp_c,
            -60.0,
            50.0,
            P("initial_surface_temp_c"),
        )?;
        in_range(
            self.initial_air_temp_c,
            -60.0,
            50.0,
            P("initial_air_temp_c"),
        )?;
        in_range(
            self.initial_dew_point_c,
            -70.0,
            self.initial_air_temp_c + 1e-9,
            P("initial_dew_point_c"),
        )?;
        in_range(
            self.net_longwave_w_per_m2,
            0.0,
            200.0,
            P("net_longwave_w_per_m2"),
        )?;
        in_range(self.cloud_cover, 0.0, 1.0, P("cloud_cover"))?;
        in_range(self.wind_speed_m_s, 0.0, 40.0, P("wind_speed_m_s"))?;
        in_range(
            self.surface_heat_capacity_j_per_m2_k,
            5_000.0,
            500_000.0,
            P("surface_heat_capacity_j_per_m2_k"),
        )?;
        in_range(self.air_layer_depth_m, 2.0, 200.0, P("air_layer_depth_m"))?;
        Ok(*self)
    }
}

impl Default for NightSurfaceConfig {
    fn default() -> NightSurfaceConfig {
        NightSurfaceConfig::CLEAR_CALM_NIGHT
    }
}

/// Observable state of [`NightSurface`] at one moment in the night.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NightSurfaceState {
    /// Elapsed time since sunset, seconds.
    pub elapsed_s: f64,
    /// Ground / grass surface temperature, °C.
    pub surface_temp_c: f64,
    /// Near-surface (2 m) air temperature, °C.
    pub air_temp_c: f64,
    /// Near-surface air dew point, °C.
    pub dew_point_c: f64,
    /// Near-surface air relative humidity, `0..=1`.
    pub relative_humidity: f64,
    /// Accumulated liquid dew on the surface, mm (`kg/m²`). Zero whenever the
    /// surface stays at or above the dew point.
    pub dew_mm: f64,
    /// Accumulated hoar frost deposited below 0 °C, mm water equivalent (`kg/m²`)
    /// — a plain number `simbiguity-snow` can consume directly.
    pub frost_mm: f64,
    /// Suspended radiation-fog liquid water content, g/m³ (`0` when clear).
    pub fog_lwc_g_per_m3: f64,
    /// Horizontal meteorological visibility, m (`< 1000 m` is fog, capped at
    /// `20_000 m` in clear air).
    pub visibility_m: f64,
}

/// Runtime inputs accepted by [`NightSurface`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum NightSurfaceInput {
    /// Updates clear-sky net outgoing longwave radiation, W/m².
    SetNetLongwave(f64),
    /// Updates cloud cover fraction (`0..=1`).
    SetCloudCover(f64),
    /// Updates near-surface wind speed (m/s).
    SetWindSpeed(f64),
}

/// Nocturnal surface energy balance tracking radiative cooling, dew, frost
/// (below 0 °C) and radiation fog. Implements [`Simulation`] and [`Snapshot`].
#[derive(Debug, Clone, PartialEq)]
pub struct NightSurface {
    config: NightSurfaceConfig,
    soil_temp_c: f64,
    air_mixing_ratio: f64,
    rng: Rng,
    state: NightSurfaceState,
}

impl NightSurface {
    /// Creates a new nocturnal surface simulation from `config` and a `seed`.
    pub fn new(config: NightSurfaceConfig, seed: u64) -> Result<NightSurface, WeatherError> {
        let config = config.validate()?;
        let td = config.initial_dew_point_c.min(config.initial_air_temp_c);
        let rh = relative_humidity(config.initial_air_temp_c, td);
        let r = saturation_mixing_ratio(td, STANDARD_PRESSURE_HPA);
        Ok(NightSurface {
            config,
            soil_temp_c: config.initial_surface_temp_c,
            air_mixing_ratio: r,
            rng: Rng::new(seed),
            state: NightSurfaceState {
                elapsed_s: 0.0,
                surface_temp_c: config.initial_surface_temp_c,
                air_temp_c: config.initial_air_temp_c,
                dew_point_c: td,
                relative_humidity: rh,
                dew_mm: 0.0,
                frost_mm: 0.0,
                fog_lwc_g_per_m3: 0.0,
                visibility_m: CLEAR_VISIBILITY_M,
            },
        })
    }

    /// Convenience constructor for [`NightSurfaceConfig::CLEAR_CALM_NIGHT`].
    pub fn clear_calm_night(seed: u64) -> NightSurface {
        match Self::new(NightSurfaceConfig::CLEAR_CALM_NIGHT, seed) {
            Ok(s) => s,
            Err(_) => NightSurface {
                config: NightSurfaceConfig::CLEAR_CALM_NIGHT,
                soil_temp_c: 14.0,
                air_mixing_ratio: 0.0085,
                rng: Rng::new(seed),
                state: NightSurfaceState {
                    elapsed_s: 0.0,
                    surface_temp_c: 14.0,
                    air_temp_c: 15.0,
                    dew_point_c: 11.5,
                    relative_humidity: 0.79,
                    dew_mm: 0.0,
                    frost_mm: 0.0,
                    fog_lwc_g_per_m3: 0.0,
                    visibility_m: CLEAR_VISIBILITY_M,
                },
            },
        }
    }

    /// The current configuration parameters.
    pub fn config(&self) -> &NightSurfaceConfig {
        &self.config
    }

    /// Advances a single internal substep of duration `dt` seconds (`<= 60 s`).
    fn step_sub(&mut self, dt: f64) {
        let c = self.config;
        let eddy = 1.0 + 0.03 * (2.0 * self.rng.next_f64() - 1.0);
        let u_wind = c.wind_speed_m_s * eddy;
        let u_eff = u_wind.max(0.25);

        let q_lw = c.net_longwave_w_per_m2 * (1.0 - 0.75 * clamp01(c.cloud_cover));
        let ch = 0.0028;
        let h_sens_coeff = 2.2 + RHO_AIR * CP_DRY * ch * u_eff;
        let h_sens = h_sens_coeff * (self.state.air_temp_c - self.state.surface_temp_c);
        let g_soil = 8.5 * (self.soil_temp_c - self.state.surface_temp_c);

        let td = self.state.dew_point_c;
        let mut dep_rate_kg_m2_s = 0.0;
        let mut q_latent = 0.0;
        if self.state.surface_temp_c < td {
            let e_air = saturation_vapour_pressure(td);
            let e_surf = saturation_vapour_pressure(self.state.surface_temp_c);
            let de = (e_air - e_surf).max(0.0);
            if de > 0.0 {
                let ce = 0.0045;
                let u_dep = (0.4 + 0.8 * u_wind).min(4.0);
                dep_rate_kg_m2_s = RHO_AIR * ce * u_dep * (EPSILON * de / STANDARD_PRESSURE_HPA);
                let latent = if self.state.surface_temp_c < 0.0 {
                    LATENT_HEAT_SUBLIMATION
                } else {
                    latent_heat_vapourisation(self.state.surface_temp_c)
                };
                q_latent = latent * dep_rate_kg_m2_s;
            }
        }

        let dt_surf = (h_sens + g_soil + q_latent - q_lw) * dt / c.surface_heat_capacity_j_per_m2_k;
        self.state.surface_temp_c = clamp_range(self.state.surface_temp_c + dt_surf, -65.0, 55.0);

        let dep_mm = dep_rate_kg_m2_s * dt;
        if dep_mm > 0.0 {
            if self.state.surface_temp_c < 0.0 {
                self.state.frost_mm += dep_mm;
            } else {
                self.state.dew_mm += dep_mm;
            }
        }

        let air_mass_per_m2 = RHO_AIR * c.air_layer_depth_m;
        let air_cap = air_mass_per_m2 * CP_DRY;
        let q_air_rad = 0.08 * q_lw;
        let mix_warm =
            (0.6 + 3.2 * (u_wind - 0.5).max(0.0)) * (c.initial_air_temp_c - self.state.air_temp_c);
        let dt_air = (-h_sens - q_air_rad + mix_warm) * dt / air_cap;
        self.state.air_temp_c = clamp_range(self.state.air_temp_c + dt_air, -65.0, 55.0);

        if dep_mm > 0.0 {
            let dr = (dep_mm / air_mass_per_m2).min(self.air_mixing_ratio * 0.25);
            self.air_mixing_ratio = (self.air_mixing_ratio - 0.35 * dr).max(1e-6);
        }

        let rs_air = saturation_mixing_ratio(self.state.air_temp_c, STANDARD_PRESSURE_HPA);
        if self.air_mixing_ratio > rs_air {
            let excess_r = self.air_mixing_ratio - rs_air;
            let lv = latent_heat_vapourisation(self.state.air_temp_c);
            let tk = self.state.air_temp_c + KELVIN_OFFSET;
            let denom = 1.0 + (lv * lv * rs_air * EPSILON) / (CP_DRY * R_DRY * tk * tk);
            let condensed_r = excess_r / denom;
            self.air_mixing_ratio = (self.air_mixing_ratio - condensed_r).max(1e-6);
            self.state.air_temp_c += condensed_r * lv / CP_DRY;
            self.state.fog_lwc_g_per_m3 += condensed_r * RHO_AIR * 1000.0;
        } else if self.state.fog_lwc_g_per_m3 > 0.0 {
            let deficit_g_m3 = (rs_air - self.air_mixing_ratio) * RHO_AIR * 1000.0;
            let evap_g_m3 = self.state.fog_lwc_g_per_m3.min(deficit_g_m3);
            self.state.fog_lwc_g_per_m3 -= evap_g_m3;
            self.air_mixing_ratio += evap_g_m3 / (RHO_AIR * 1000.0);
        }

        if self.state.fog_lwc_g_per_m3 > 0.0 {
            let settle_rate = (0.012 + 0.025 * (u_wind - 0.6).max(0.0)) / c.air_layer_depth_m;
            self.state.fog_lwc_g_per_m3 *= exp(-settle_rate * dt);
            if self.state.fog_lwc_g_per_m3 < 1e-6 {
                self.state.fog_lwc_g_per_m3 = 0.0;
            }
        }

        let e_now =
            (self.air_mixing_ratio * STANDARD_PRESSURE_HPA) / (EPSILON + self.air_mixing_ratio);
        let es_now = saturation_vapour_pressure(self.state.air_temp_c);
        let rh = clamp01(e_now / es_now);
        self.state.relative_humidity = rh;
        self.state.dew_point_c = dew_point(self.state.air_temp_c, rh).min(self.state.air_temp_c);
        self.state.visibility_m = fog_visibility_m(self.state.fog_lwc_g_per_m3);
        self.state.elapsed_s += dt;
    }
}

impl Simulation for NightSurface {
    type State = NightSurfaceState;
    type Input = NightSurfaceInput;

    fn step(&mut self, dt: Seconds) {
        let total = if dt.0.is_finite() && dt.0 > 0.0 {
            dt.0
        } else {
            0.0
        };
        if total <= 0.0 {
            return;
        }
        let max_sub = 60.0;
        let mut remaining = total;
        while remaining > 1e-9 {
            let sub = if remaining > max_sub {
                max_sub
            } else {
                remaining
            };
            self.step_sub(sub);
            remaining -= sub;
        }
    }

    fn apply(&mut self, input: NightSurfaceInput) {
        match input {
            NightSurfaceInput::SetNetLongwave(v) if v.is_finite() => {
                self.config.net_longwave_w_per_m2 = clamp_range(v, 0.0, 200.0);
            }
            NightSurfaceInput::SetCloudCover(v) if v.is_finite() => {
                self.config.cloud_cover = clamp01(v);
            }
            NightSurfaceInput::SetWindSpeed(v) if v.is_finite() => {
                self.config.wind_speed_m_s = clamp_range(v, 0.0, 40.0);
            }
            _ => {}
        }
    }

    fn state(&self) -> &NightSurfaceState {
        &self.state
    }
}

impl Snapshot for NightSurface {
    type Snapshot = NightSurface;

    fn snapshot(&self) -> NightSurface {
        self.clone()
    }

    fn restore(&mut self, snapshot: &NightSurface) {
        *self = snapshot.clone();
    }
}
