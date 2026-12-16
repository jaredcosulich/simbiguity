//! Closed-box water-cycle simulation: Magnus evaporation and lid condensation.

use simbiguity_core::{Rng, Seconds, Simulation, Snapshot};
use simbiguity_math::float::exp;

use super::{clamp_range, KELVIN_OFFSET, R_VAPOUR};
use crate::derived::{clamp01, dew_point, saturation_vapour_pressure};
use crate::error::{in_range, WeatherError};

/// Configuration for a sealed-jar water-cycle box ([`ClosedJar`]).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ClosedJarConfig {
    /// Headspace air volume inside the jar, m³ (default `0.002` m³ = 2 L).
    pub volume_m3: f64,
    /// Exposed area of the liquid water pool at the bottom, m² (default `0.01` m²).
    pub water_area_m2: f64,
    /// Exposed area of the lid where condensation can form, m² (default `0.01` m²).
    pub lid_area_m2: f64,
    /// Temperature of the liquid water pool, °C.
    pub water_temp_c: f64,
    /// Temperature of the jar's internal air, °C.
    pub air_temp_c: f64,
    /// Temperature of the jar's lid, °C (cooler than the air's dew point mists).
    pub lid_temp_c: f64,
    /// Starting relative humidity of the jar air, `0..=1`.
    pub initial_rh: f64,
    /// Starting liquid water mass in the bottom pool, g.
    pub initial_water_g: f64,
    /// Convective vapour mass-transfer coefficient `k_m`, m/s (default `0.004`).
    pub transfer_coeff_m_per_s: f64,
}

impl ClosedJarConfig {
    /// A 2 L jar at uniform room temperature (22 °C) starting at 30% humidity:
    /// evaporates cleanly until `RH = 1.00`.
    pub const ISOTHERMAL_JAR: ClosedJarConfig = ClosedJarConfig {
        volume_m3: 0.002,
        water_area_m2: 0.01,
        lid_area_m2: 0.01,
        water_temp_c: 22.0,
        air_temp_c: 22.0,
        lid_temp_c: 22.0,
        initial_rh: 0.30,
        initial_water_g: 200.0,
        transfer_coeff_m_per_s: 0.004,
    };

    /// A 2 L jar warmed at its base (32 °C) under a cool lid (14 °C): rapid
    /// evaporation saturates the air and beads mist across the cold lid.
    pub const WARM_BASE_COOL_LID: ClosedJarConfig = ClosedJarConfig {
        volume_m3: 0.002,
        water_area_m2: 0.01,
        lid_area_m2: 0.01,
        water_temp_c: 32.0,
        air_temp_c: 26.0,
        lid_temp_c: 14.0,
        initial_rh: 0.35,
        initial_water_g: 200.0,
        transfer_coeff_m_per_s: 0.004,
    };

    /// Validates all parameters are finite and in physical ranges.
    pub fn validate(&self) -> Result<ClosedJarConfig, WeatherError> {
        use WeatherError::InvalidParameter as P;
        in_range(self.volume_m3, 1e-5, 100.0, P("volume_m3"))?;
        in_range(self.water_area_m2, 1e-5, 100.0, P("water_area_m2"))?;
        in_range(self.lid_area_m2, 1e-5, 100.0, P("lid_area_m2"))?;
        in_range(self.water_temp_c, 0.0, 95.0, P("water_temp_c"))?;
        in_range(self.air_temp_c, -20.0, 95.0, P("air_temp_c"))?;
        in_range(self.lid_temp_c, -20.0, 95.0, P("lid_temp_c"))?;
        in_range(self.initial_rh, 0.0, 1.0, P("initial_rh"))?;
        in_range(self.initial_water_g, 0.0, 1e6, P("initial_water_g"))?;
        in_range(
            self.transfer_coeff_m_per_s,
            1e-5,
            1.0,
            P("transfer_coeff_m_per_s"),
        )?;
        Ok(*self)
    }
}

impl Default for ClosedJarConfig {
    fn default() -> ClosedJarConfig {
        ClosedJarConfig::ISOTHERMAL_JAR
    }
}

/// Observable state of a [`ClosedJar`] water-cycle simulation.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ClosedJarState {
    /// Elapsed time, seconds.
    pub elapsed_s: f64,
    /// Water pool temperature, °C.
    pub water_temp_c: f64,
    /// Headspace air temperature, °C.
    pub air_temp_c: f64,
    /// Lid temperature, °C.
    pub lid_temp_c: f64,
    /// Current water-vapour partial pressure in the jar, hPa.
    pub vapour_pressure_hpa: f64,
    /// Saturation vapour pressure at `air_temp_c`, hPa.
    pub saturation_pressure_hpa: f64,
    /// Relative humidity of the headspace air (`0..=1`).
    pub relative_humidity: f64,
    /// Dew point of the headspace air, °C.
    pub dew_point_c: f64,
    /// Water vapour mass in the headspace, g.
    pub vapour_mass_g: f64,
    /// Remaining liquid water mass in the bottom pool, g.
    pub liquid_pool_g: f64,
    /// Condensed mist/droplet mass on the lid, g.
    pub lid_condensate_g: f64,
    /// Instantaneous evaporation rate from the pool, g/h.
    pub evaporation_rate_g_per_h: f64,
    /// Instantaneous condensation rate onto the lid, g/h.
    pub condensation_rate_g_per_h: f64,
    /// `true` when vapour is condensing onto the lid or mist is present on it.
    pub lid_misting: bool,
}

impl ClosedJarState {
    /// Total water mass across pool, headspace vapour and lid condensate, g.
    pub fn total_water_g(&self) -> f64 {
        self.liquid_pool_g + self.vapour_mass_g + self.lid_condensate_g
    }
}

/// Runtime inputs accepted by [`ClosedJar`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ClosedJarInput {
    /// Updates the water pool temperature, °C.
    SetWaterTemp(f64),
    /// Updates the headspace air temperature, °C.
    SetAirTemp(f64),
    /// Updates the lid temperature, °C.
    SetLidTemp(f64),
}

/// Closed-box water-cycle simulation: liquid water evaporates by the Magnus
/// vapour-pressure law until the headspace saturates, and condenses onto a
/// cooler lid. Implements [`Simulation`] and [`Snapshot`].
#[derive(Debug, Clone, PartialEq)]
pub struct ClosedJar {
    config: ClosedJarConfig,
    rng: Rng,
    state: ClosedJarState,
}

impl ClosedJar {
    /// Creates a new sealed jar from `config` and deterministic `seed`.
    pub fn new(config: ClosedJarConfig, seed: u64) -> Result<ClosedJar, WeatherError> {
        let config = config.validate()?;
        let es_air = saturation_vapour_pressure(config.air_temp_c);
        let e0 = config.initial_rh * es_air;
        let tk_air = config.air_temp_c + KELVIN_OFFSET;
        let vapour_g = (100.0 * e0 * config.volume_m3) / (R_VAPOUR * tk_air) * 1000.0;
        let td = dew_point(config.air_temp_c, config.initial_rh);
        Ok(ClosedJar {
            config,
            rng: Rng::new(seed),
            state: ClosedJarState {
                elapsed_s: 0.0,
                water_temp_c: config.water_temp_c,
                air_temp_c: config.air_temp_c,
                lid_temp_c: config.lid_temp_c,
                vapour_pressure_hpa: e0,
                saturation_pressure_hpa: es_air,
                relative_humidity: config.initial_rh,
                dew_point_c: td,
                vapour_mass_g: vapour_g,
                liquid_pool_g: config.initial_water_g,
                lid_condensate_g: 0.0,
                evaporation_rate_g_per_h: 0.0,
                condensation_rate_g_per_h: 0.0,
                lid_misting: false,
            },
        })
    }

    /// Convenience constructor for [`ClosedJarConfig::ISOTHERMAL_JAR`].
    pub fn isothermal(seed: u64) -> ClosedJar {
        match Self::new(ClosedJarConfig::ISOTHERMAL_JAR, seed) {
            Ok(j) => j,
            Err(_) => {
                let es = saturation_vapour_pressure(22.0);
                ClosedJar {
                    config: ClosedJarConfig::ISOTHERMAL_JAR,
                    rng: Rng::new(seed),
                    state: ClosedJarState {
                        elapsed_s: 0.0,
                        water_temp_c: 22.0,
                        air_temp_c: 22.0,
                        lid_temp_c: 22.0,
                        vapour_pressure_hpa: 0.30 * es,
                        saturation_pressure_hpa: es,
                        relative_humidity: 0.30,
                        dew_point_c: dew_point(22.0, 0.30),
                        vapour_mass_g: 0.011,
                        liquid_pool_g: 200.0,
                        lid_condensate_g: 0.0,
                        evaporation_rate_g_per_h: 0.0,
                        condensation_rate_g_per_h: 0.0,
                        lid_misting: false,
                    },
                }
            }
        }
    }

    /// The current configuration parameters.
    pub fn config(&self) -> &ClosedJarConfig {
        &self.config
    }

    /// Advances one internal substep (`dt <= 5.0 s`) while conserving total
    /// water mass (`liquid_pool_g + vapour_mass_g + lid_condensate_g`).
    fn step_sub(&mut self, dt: f64) {
        let c = self.config;
        let tk_air = (self.state.air_temp_c + KELVIN_OFFSET).max(200.0);
        let g_per_hpa = (100.0 * c.volume_m3) / (R_VAPOUR * tk_air) * 1000.0;
        let e_now = self.state.vapour_mass_g / g_per_hpa;

        let es_water = saturation_vapour_pressure(self.state.water_temp_c);
        let es_lid = saturation_vapour_pressure(self.state.lid_temp_c);
        let es_air = saturation_vapour_pressure(self.state.air_temp_c);

        let k_water = c.transfer_coeff_m_per_s * c.water_area_m2 / c.volume_m3;
        let k_lid = c.transfer_coeff_m_per_s * c.lid_area_m2 / c.volume_m3;

        let pool_active = self.state.liquid_pool_g > 0.0 || e_now > es_water;
        let lid_active = e_now > es_lid || self.state.lid_condensate_g > 0.0;

        let kw = if pool_active { k_water } else { 0.0 };
        let kl = if lid_active { k_lid } else { 0.0 };
        let k_tot = kw + kl;

        let mut dm_evap_g = 0.0;
        let mut dm_cond_g = 0.0;

        if k_tot > 0.0 {
            let e_eq = (kw * es_water + kl * es_lid) / k_tot;
            let decay = exp(-k_tot * dt);
            let e_avg = e_eq + (e_now - e_eq) * (1.0 - decay) / (k_tot * dt);

            if pool_active {
                let raw_evap = kw * (es_water - e_avg) * g_per_hpa * dt;
                dm_evap_g = if raw_evap > 0.0 {
                    raw_evap.min(self.state.liquid_pool_g)
                } else {
                    raw_evap.max(-self.state.vapour_mass_g)
                };
            }
            if lid_active {
                let raw_cond = kl * (e_avg - es_lid) * g_per_hpa * dt;
                dm_cond_g = if raw_cond > 0.0 {
                    raw_cond.min((self.state.vapour_mass_g + dm_evap_g).max(0.0))
                } else {
                    raw_cond.max(-self.state.lid_condensate_g)
                };
            }
        }

        self.state.liquid_pool_g -= dm_evap_g;
        self.state.lid_condensate_g += dm_cond_g;
        self.state.vapour_mass_g = (self.state.vapour_mass_g + dm_evap_g - dm_cond_g).max(0.0);

        const DRIP_THRESHOLD_G: f64 = 0.25;
        if self.state.lid_condensate_g > DRIP_THRESHOLD_G {
            let drip =
                0.15 * (self.state.lid_condensate_g - DRIP_THRESHOLD_G) * (dt / 60.0).min(1.0);
            self.state.lid_condensate_g -= drip;
            self.state.liquid_pool_g += drip;
        }

        let e_after = self.state.vapour_mass_g / g_per_hpa;
        let rh = clamp01(e_after / es_air);

        self.state.vapour_pressure_hpa = e_after;
        self.state.saturation_pressure_hpa = es_air;
        self.state.relative_humidity = rh;
        self.state.dew_point_c = dew_point(self.state.air_temp_c, rh);
        self.state.evaporation_rate_g_per_h = dm_evap_g / dt * 3600.0;
        self.state.condensation_rate_g_per_h = dm_cond_g / dt * 3600.0;
        self.state.lid_misting = self.state.lid_condensate_g > 1e-5 || e_after > es_lid;
        self.state.elapsed_s += dt;
        let _ = self.rng.next_u64();
    }
}

impl Simulation for ClosedJar {
    type State = ClosedJarState;
    type Input = ClosedJarInput;

    fn step(&mut self, dt: Seconds) {
        let total = if dt.0.is_finite() && dt.0 > 0.0 {
            dt.0
        } else {
            0.0
        };
        if total <= 0.0 {
            return;
        }
        let max_sub = 5.0;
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

    fn apply(&mut self, input: ClosedJarInput) {
        match input {
            ClosedJarInput::SetWaterTemp(t) if t.is_finite() => {
                let t = clamp_range(t, 0.0, 95.0);
                self.config.water_temp_c = t;
                self.state.water_temp_c = t;
            }
            ClosedJarInput::SetAirTemp(t) if t.is_finite() => {
                let t = clamp_range(t, -20.0, 95.0);
                self.config.air_temp_c = t;
                self.state.air_temp_c = t;
            }
            ClosedJarInput::SetLidTemp(t) if t.is_finite() => {
                let t = clamp_range(t, -20.0, 95.0);
                self.config.lid_temp_c = t;
                self.state.lid_temp_c = t;
            }
            _ => {}
        }
    }

    fn state(&self) -> &ClosedJarState {
        &self.state
    }
}

impl Snapshot for ClosedJar {
    type Snapshot = ClosedJar;

    fn snapshot(&self) -> ClosedJar {
        self.clone()
    }

    fn restore(&mut self, snapshot: &ClosedJar) {
        *self = snapshot.clone();
    }
}
