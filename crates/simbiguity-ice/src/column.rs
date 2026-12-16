//! 1D finite-volume vertical water column with enthalpy phase change,
//! implicit tridiagonal vertical diffusion, stack-merge convective adjustment,
//! ice/snow slab growth, snow-ice flooding, and brine rejection.
//!
//! Implements [`Simulation`] and [`Snapshot`] for deterministic stepping and
//! bit-exact save/restore.

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_core::{Rng, Seconds, Simulation, Snapshot};
use simbiguity_math::float::sqrt;

use crate::brine::{bulk_ice_salinity_psu, is_brine_permeable, rejected_salt_g_m2};
use crate::column_numerics::{column_fingerprint, convective_adjust_columns, diffuse_implicit};
use crate::error::{check_finite, check_non_negative, IceError};
use crate::growth::{
    ICE_CONDUCTIVITY, ICE_DENSITY, LATENT_HEAT_FUSION, SECONDS_PER_DAY, SNOW_ICE_CONDUCTIVITY,
    SNOW_ICE_DENSITY, WATER_SPECIFIC_HEAT,
};
use crate::snow_load::flood_snow_to_snow_ice;
use crate::water::freezing_point;

pub use crate::column_state::{
    ColumnConfig, ColumnForcing, ColumnInput, ColumnState, DEFAULT_SNOW_DENSITY,
};

/// Molecular thermal diffusivity of water near 0 °C, m²/s.
const MOLECULAR_THERMAL_DIFFUSIVITY: f64 = 1.4e-7;

/// Molecular salt diffusivity in water, m²/s.
const MOLECULAR_SALT_DIFFUSIVITY: f64 = 1.0e-9;

/// Background wind-stirred thermal diffusivity in open (ice-free) water, m²/s.
const OPEN_WATER_EDDY_DIFFUSIVITY: f64 = 2.5e-5;

/// Ice–water boundary heat transfer coefficient, W/(m²·K).
const ICE_WATER_TRANSFER_W_M2_K: f64 = 80.0;

/// Sensible + radiative thaw coefficient for warm air above freezing, W/(m²·K).
const THAW_TRANSFER_W_M2_K: f64 = 22.0;

/// 1D lake or ocean water column with floating ice cover, snowpack, convective
/// turnover, and brine rejection.
#[derive(Debug, Clone, PartialEq)]
pub struct IceColumn {
    state: ColumnState,
    forcing: ColumnForcing,
    air_transfer_w_m2_k: f64,
    rng: Rng,
    // Pre-allocated tridiagonal scratch arrays (Thomas algorithm).
    diag_b: Vec<f64>,
    rhs_d: Vec<f64>,
    c_prime: Vec<f64>,
    d_prime: Vec<f64>,
}

impl IceColumn {
    /// Constructs a validated [`IceColumn`] from `config`.
    pub fn new(config: ColumnConfig) -> Result<Self, IceError> {
        config.validate()?;
        let n = config.n_layers;
        let dz_m = config.depth_m / (n as f64);
        let tf = freezing_point(config.initial_salinity_psu, 0.0);
        let clamped_t = config.initial_temp_c.max(tf);
        let init_ice_s = if config.initial_black_ice_m + config.initial_snow_ice_m > 0.0
            && config.initial_salinity_psu > 0.0
        {
            bulk_ice_salinity_psu(config.initial_salinity_psu, 1.0e-6)
        } else {
            0.0
        };

        Ok(Self {
            state: ColumnState {
                elapsed_s: 0.0,
                depth_m: config.depth_m,
                dz_m,
                temp_c: vec![clamped_t; n],
                salinity_psu: vec![config.initial_salinity_psu; n],
                black_ice_m: config.initial_black_ice_m,
                snow_ice_m: config.initial_snow_ice_m,
                snow_depth_m: config.initial_snow_depth_m,
                snow_density_kg_m3: config.snow_density_kg_m3,
                snow_conductivity_w_m_k: config.snow_conductivity_w_m_k,
                ice_salinity_psu: init_ice_s,
                ice_surface_temp_c: tf,
                freezing_degree_days: 0.0,
                brine_rejected_g_m2: 0.0,
                flooded: false,
                turnover_events: 0,
            },
            forcing: ColumnForcing {
                snow_density_kg_m3: config.snow_density_kg_m3,
                snow_conductivity_w_m_k: config.snow_conductivity_w_m_k,
                ..ColumnForcing::default()
            },
            air_transfer_w_m2_k: config.air_transfer_w_m2_k,
            rng: Rng::new(config.seed),
            diag_b: vec![0.0; n],
            rhs_d: vec![0.0; n],
            c_prime: vec![0.0; n],
            d_prime: vec![0.0; n],
        })
    }

    /// Returns the active atmospheric and snow forcing.
    #[inline]
    pub fn forcing(&self) -> ColumnForcing {
        self.forcing
    }

    /// Returns the layer temperature slice (surface to bed), °C.
    #[inline]
    pub fn temperature_profile(&self) -> &[f64] {
        &self.state.temp_c
    }

    /// Returns the layer salinity slice (surface to bed), psu.
    #[inline]
    pub fn salinity_profile(&self) -> &[f64] {
        &self.state.salinity_psu
    }

    /// Advances the column by `dt_s` seconds under `forcing`.
    pub fn step_with_forcing(&mut self, dt_s: f64, forcing: ColumnForcing) {
        self.forcing = forcing;
        if !dt_s.is_finite() || dt_s <= 0.0 || !forcing.air_temp_c.is_finite() {
            return;
        }
        self.state.snow_density_kg_m3 = forcing.snow_density_kg_m3.max(50.0);
        self.state.snow_conductivity_w_m_k = forcing.snow_conductivity_w_m_k.max(0.02);

        // Substep at <= 900 s in open water (so autumn turnover resolves smoothly
        // right down to 3.98 °C without overshooting) and <= 3600 s under ice.
        let mut remaining = dt_s;
        while remaining > 1e-9 {
            let max_sub = if self.state.total_ice_m() <= 0.0 {
                900.0
            } else {
                3_600.0
            };
            let sub = remaining.min(max_sub);
            self.step_sub(sub);
            remaining -= sub;
        }
    }

    fn step_sub(&mut self, dt_s: f64) {
        let t_air = self.forcing.air_temp_c;
        let wind = self.forcing.wind_speed_m_s.max(0.0);
        let tf = self.state.surface_freezing_point_c();
        let rho_w = self.state.layer_density(0);

        self.state.elapsed_s += dt_s;
        self.state.flooded = false;

        self.diffuse_column(dt_s, wind);

        if self.state.total_ice_m() > 0.005 && t_air <= 1.0 && self.forcing.snowfall_m_per_day > 0.0
        {
            self.state.snow_depth_m += self.forcing.snowfall_m_per_day * (dt_s / SECONDS_PER_DAY);
        }

        if t_air < tf {
            self.state.freezing_degree_days += (tf - t_air) * (dt_s / SECONDS_PER_DAY);
        }

        self.step_surface_heat_and_phase(dt_s, t_air, wind, tf, rho_w);
        self.step_snow_flooding(dt_s, t_air, tf, rho_w);
        self.step_brine_drainage(dt_s, rho_w);

        if convective_adjust_columns(&mut self.state.temp_c, &mut self.state.salinity_psu) {
            self.state.turnover_events = self.state.turnover_events.saturating_add(1);
        }
    }

    fn diffuse_column(&mut self, dt_s: f64, wind: f64) {
        let dz = self.state.dz_m;
        let has_ice = self.state.total_ice_m() > 1e-5;
        let kappa_t = if has_ice {
            MOLECULAR_THERMAL_DIFFUSIVITY
        } else {
            OPEN_WATER_EDDY_DIFFUSIVITY * (1.0 + 0.15 * wind)
        };
        let kappa_s = if has_ice {
            MOLECULAR_SALT_DIFFUSIVITY
        } else {
            OPEN_WATER_EDDY_DIFFUSIVITY * 0.5 * (1.0 + 0.15 * wind)
        };
        diffuse_implicit(
            &mut self.state.temp_c,
            kappa_t,
            dt_s,
            dz,
            &mut self.diag_b,
            &mut self.rhs_d,
            &mut self.c_prime,
            &mut self.d_prime,
        );
        diffuse_implicit(
            &mut self.state.salinity_psu,
            kappa_s,
            dt_s,
            dz,
            &mut self.diag_b,
            &mut self.rhs_d,
            &mut self.c_prime,
            &mut self.d_prime,
        );
    }

    fn step_surface_heat_and_phase(
        &mut self,
        dt_s: f64,
        t_air: f64,
        wind: f64,
        tf: f64,
        rho_w: f64,
    ) {
        let t0 = self.state.temp_c[0];
        let s0 = self.state.salinity_psu[0];
        let cap_top = rho_w * WATER_SPECIFIC_HEAT * self.state.dz_m;

        if self.state.total_ice_m() <= 0.0 && t0 > tf + 1e-6 {
            let h_air = self.air_transfer_w_m2_k + 2.8 * wind;
            let q_atm = h_air * (t0 - t_air);
            let t_new = t0 - (q_atm * dt_s) / cap_top;
            if t_new < tf {
                let freeze_energy = cap_top * (tf - t_new);
                let dh = freeze_energy / (ICE_DENSITY * LATENT_HEAT_FUSION);
                self.state.temp_c[0] = tf;
                self.grow_black_ice(dh, dt_s, s0, rho_w);
            } else {
                self.state.temp_c[0] = t_new;
            }
            self.state.ice_surface_temp_c = self.state.temp_c[0];
        } else if t_air < tf {
            self.step_cold_ice_growth(dt_s, t_air, tf, t0, s0, rho_w, cap_top);
        } else {
            self.step_warm_thaw(dt_s, t_air, wind, tf, t0, rho_w, cap_top);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn step_cold_ice_growth(
        &mut self,
        dt_s: f64,
        t_air: f64,
        tf: f64,
        t0: f64,
        s0: f64,
        rho_w: f64,
        cap_top: f64,
    ) {
        let delta_t = tf - t_air;
        let r_over = ICE_CONDUCTIVITY
            * (self.state.snow_ice_m / SNOW_ICE_CONDUCTIVITY
                + self.state.snow_depth_m / self.state.snow_conductivity_w_m_k);
        let h0 = self.state.black_ice_m.max(0.0);
        let shifted = h0 + r_over;
        let rhs = shifted * shifted
            + 2.0 * ICE_CONDUCTIVITY * delta_t * dt_s / (ICE_DENSITY * LATENT_HEAT_FUSION);
        let dh_cond = (sqrt(rhs) - shifted).max(0.0);

        let q_w = ICE_WATER_TRANSFER_W_M2_K * (t0 - tf).max(0.0);
        let max_cool_energy = cap_top * (t0 - tf).max(0.0);
        let e_w = (q_w * dt_s).min(max_cool_energy);
        self.state.temp_c[0] = (t0 - e_w / cap_top).max(tf);
        let dh_melt = e_w / (ICE_DENSITY * LATENT_HEAT_FUSION);

        let dh_net = dh_cond - dh_melt;
        if dh_net > 0.0 {
            self.grow_black_ice(dh_net, dt_s, s0, rho_w);
        } else if dh_net < 0.0 {
            self.melt_ice(-dh_net, rho_w);
        }

        let r_ice = self.state.black_ice_m / ICE_CONDUCTIVITY
            + self.state.snow_ice_m / SNOW_ICE_CONDUCTIVITY;
        let r_snow = self.state.snow_depth_m / self.state.snow_conductivity_w_m_k;
        let r_tot = r_ice + r_snow;
        self.state.ice_surface_temp_c = if r_tot > 1e-9 {
            tf - delta_t * (r_ice / r_tot)
        } else {
            t_air
        };
    }

    #[allow(clippy::too_many_arguments)]
    fn step_warm_thaw(
        &mut self,
        dt_s: f64,
        t_air: f64,
        wind: f64,
        tf: f64,
        t0: f64,
        rho_w: f64,
        cap_top: f64,
    ) {
        let q_thaw = (THAW_TRANSFER_W_M2_K + 2.5 * wind) * (t_air - tf);
        let mut energy = q_thaw * dt_s;
        if self.state.snow_depth_m > 0.0 {
            let snow_melt_m = energy / (self.state.snow_density_kg_m3 * LATENT_HEAT_FUSION);
            let taken = snow_melt_m.min(self.state.snow_depth_m);
            self.state.snow_depth_m -= taken;
            energy -= taken * self.state.snow_density_kg_m3 * LATENT_HEAT_FUSION;
        }
        if energy > 0.0 && self.state.total_ice_m() > 0.0 {
            let dh_melt = energy / (ICE_DENSITY * LATENT_HEAT_FUSION);
            self.melt_ice(dh_melt, rho_w);
        }
        if self.state.total_ice_m() > 0.0 && t0 > tf {
            let q_w = ICE_WATER_TRANSFER_W_M2_K * (t0 - tf);
            let e_w = (q_w * dt_s).min(cap_top * (t0 - tf));
            self.state.temp_c[0] = (t0 - e_w / cap_top).max(tf);
            self.melt_ice(e_w / (ICE_DENSITY * LATENT_HEAT_FUSION), rho_w);
        }
        self.state.ice_surface_temp_c = if self.state.total_ice_m() > 0.0 {
            tf
        } else {
            self.state.temp_c[0]
        };
    }

    fn step_snow_flooding(&mut self, dt_s: f64, t_air: f64, tf: f64, rho_w: f64) {
        let h_tot = self.state.total_ice_m();
        if h_tot > 1e-4 && self.state.snow_depth_m > 0.0 && t_air < tf {
            let rho_i = self.state.mean_ice_density();
            let (dh_si, rem_snow) = flood_snow_to_snow_ice(
                h_tot,
                self.state.snow_depth_m,
                rho_w,
                rho_i,
                self.state.snow_density_kg_m3,
                SNOW_ICE_DENSITY,
            );
            if dh_si > 1e-7 {
                let rate_cap = (0.04 * dt_s / SECONDS_PER_DAY).max(dh_si * 0.35);
                let frozen_si = dh_si.min(rate_cap);
                self.state.snow_ice_m += frozen_si;
                self.state.snow_depth_m = (self.state.snow_depth_m - frozen_si).max(rem_snow);
                self.state.flooded = true;
            }
        }
    }

    fn step_brine_drainage(&mut self, dt_s: f64, rho_w: f64) {
        if self.state.total_ice_m() > 1e-4 && self.state.ice_salinity_psu > 0.5 {
            let vb = self.state.brine_volume_ppt();
            if is_brine_permeable(vb) {
                let excess_s = (self.state.ice_salinity_psu - 4.0).max(0.0);
                let drain_frac = (0.04 * (vb / 50.0) * (dt_s / SECONDS_PER_DAY)).min(0.2);
                let ds_ice = excess_s * drain_frac;
                if ds_ice > 0.0 {
                    let salt_g = ICE_DENSITY * self.state.total_ice_m() * ds_ice;
                    self.state.ice_salinity_psu -= ds_ice;
                    self.state.brine_rejected_g_m2 += salt_g;
                    self.state.salinity_psu[0] =
                        (self.state.salinity_psu[0] + salt_g / (rho_w * self.state.dz_m)).min(45.0);
                }
            }
        }
    }

    fn grow_black_ice(&mut self, dh: f64, dt_s: f64, s0: f64, rho_w: f64) {
        if dh <= 0.0 {
            return;
        }
        let h_old = self.state.total_ice_m();
        let growth_rate = dh / dt_s.max(1.0);
        let new_layer_s = bulk_ice_salinity_psu(s0, growth_rate);

        self.state.black_ice_m += dh;
        let h_new = self.state.total_ice_m();
        if h_new > 1e-9 {
            self.state.ice_salinity_psu =
                (self.state.ice_salinity_psu * h_old + new_layer_s * dh) / h_new;
        }

        let salt_g = rejected_salt_g_m2(dh, ICE_DENSITY, s0, new_layer_s);
        if salt_g > 0.0 {
            self.state.brine_rejected_g_m2 += salt_g;
            let ds = salt_g / (rho_w * self.state.dz_m);
            self.state.salinity_psu[0] = (self.state.salinity_psu[0] + ds).min(45.0);
        }
    }

    fn melt_ice(&mut self, dh_melt: f64, rho_w: f64) {
        let mut rem = dh_melt.max(0.0);
        let mut melted_total = 0.0;
        if self.state.snow_ice_m > 0.0 {
            let take = rem.min(self.state.snow_ice_m);
            self.state.snow_ice_m -= take;
            rem -= take;
            melted_total += take;
        }
        if rem > 0.0 && self.state.black_ice_m > 0.0 {
            let take = rem.min(self.state.black_ice_m);
            self.state.black_ice_m -= take;
            melted_total += take;
        }
        if melted_total > 0.0 && self.state.salinity_psu[0] > self.state.ice_salinity_psu {
            let ds = ICE_DENSITY
                * melted_total
                * (self.state.salinity_psu[0] - self.state.ice_salinity_psu)
                / (rho_w * self.state.dz_m);
            self.state.salinity_psu[0] = (self.state.salinity_psu[0] - ds).max(0.0);
        }
        if self.state.total_ice_m() <= 1e-9 {
            self.state.black_ice_m = 0.0;
            self.state.snow_ice_m = 0.0;
            self.state.ice_salinity_psu = 0.0;
        }
    }

    /// Deterministic 64-bit FNV-1a fingerprint over every state float.
    pub fn fingerprint(&self) -> u64 {
        let s = &self.state;
        column_fingerprint(
            &[
                s.elapsed_s,
                s.black_ice_m,
                s.snow_ice_m,
                s.snow_depth_m,
                s.ice_salinity_psu,
                s.ice_surface_temp_c,
                s.freezing_degree_days,
                s.brine_rejected_g_m2,
            ],
            &s.temp_c,
            &s.salinity_psu,
            self.rng.clone().next_u64(),
        )
    }
}

impl Simulation for IceColumn {
    type State = ColumnState;
    type Input = ColumnInput;

    fn step(&mut self, dt: Seconds) {
        let f = self.forcing;
        self.step_with_forcing(dt.0, f);
    }

    fn apply(&mut self, input: ColumnInput) {
        match input {
            ColumnInput::Forcing(f) => {
                if check_finite(f.air_temp_c, "air_temp_c").is_ok()
                    && check_non_negative(f.wind_speed_m_s, "wind_speed_m_s").is_ok()
                    && check_non_negative(f.snowfall_m_per_day, "snowfall_m_per_day").is_ok()
                {
                    self.forcing = f;
                    if f.snow_density_kg_m3.is_finite() && f.snow_density_kg_m3 > 0.0 {
                        self.state.snow_density_kg_m3 = f.snow_density_kg_m3;
                    }
                    if f.snow_conductivity_w_m_k.is_finite() && f.snow_conductivity_w_m_k > 0.0 {
                        self.state.snow_conductivity_w_m_k = f.snow_conductivity_w_m_k;
                    }
                }
            }
            ColumnInput::SetSnowDepth(depth) => {
                if depth.is_finite() && depth >= 0.0 {
                    self.state.snow_depth_m = depth;
                }
            }
            ColumnInput::SetSnowProperties {
                density_kg_m3,
                conductivity_w_m_k,
            } => {
                if density_kg_m3.is_finite() && density_kg_m3 > 0.0 {
                    self.state.snow_density_kg_m3 = density_kg_m3;
                    self.forcing.snow_density_kg_m3 = density_kg_m3;
                }
                if conductivity_w_m_k.is_finite() && conductivity_w_m_k > 0.0 {
                    self.state.snow_conductivity_w_m_k = conductivity_w_m_k;
                    self.forcing.snow_conductivity_w_m_k = conductivity_w_m_k;
                }
            }
            ColumnInput::SetBlackIceThickness(h) => {
                if h.is_finite() && h >= 0.0 {
                    self.state.black_ice_m = h;
                }
            }
        }
    }

    fn state(&self) -> &ColumnState {
        &self.state
    }
}

impl Snapshot for IceColumn {
    type Snapshot = IceColumn;

    fn snapshot(&self) -> IceColumn {
        self.clone()
    }

    fn restore(&mut self, snapshot: &IceColumn) {
        *self = snapshot.clone();
    }
}
