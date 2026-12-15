//! 2D wind-driven sea-ice pack dynamics: free drift, conservative upwind
//! transport, pressure ridging (Thorndike et al. 1975 / Hibler 1980), and
//! open leads that refreeze in cold air.
//!
//! Implements [`Simulation`] and [`Snapshot`] for deterministic stepping and
//! bit-exact replay.

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_core::{Rng, Seconds, Simulation, Snapshot};
use simbiguity_math::float::{abs, sin_cos, sqrt};
use simbiguity_math::Vec2;

use crate::error::{check_finite, check_non_negative, check_positive, check_range, IceError};
use crate::growth::{ICE_CONDUCTIVITY, ICE_DENSITY, LATENT_HEAT_FUSION};
use crate::water::freezing_point;

pub use crate::pack_state::{
    PackForcing, PackInput, PackParams, PackState, DEFAULT_AIR_DENSITY, DEFAULT_AIR_DRAG,
    DEFAULT_EKMAN_ANGLE_DEG, DEFAULT_RIDGE_FACTOR, DEFAULT_WATER_DRAG,
};

/// Free-drift wind-speed ratio `U_i / U_a = √(ρ_a · C_a / (ρ_w · C_w))` from
/// balancing quadratic air and water drag stresses (Nansen's ~2% rule).
///
/// With `ρ_a = 1.3`, `C_a = 1.2e-3`, `ρ_w = 1026`, `C_w = 5.5e-3`, returns
/// `0.016627` (`≈ 0.01663`).
pub fn free_drift_wind_factor(rho_air: f64, c_air: f64, rho_water: f64, c_water: f64) -> f64 {
    if rho_air <= 0.0 || c_air <= 0.0 || rho_water <= 0.0 || c_water <= 0.0 {
        return 0.0;
    }
    sqrt((rho_air * c_air) / (rho_water * c_water))
}

/// Free-drift ice velocity vector (`m/s`) given 10 m wind `(wind_u, wind_v)`
/// (`m/s`), drag ratio `wind_factor`, and Ekman turning angle
/// `ekman_angle_deg` (positive = clockwise / right of wind in Northern
/// Hemisphere).
pub fn free_drift_velocity(
    wind_u: f64,
    wind_v: f64,
    wind_factor: f64,
    ekman_angle_deg: f64,
) -> Vec2 {
    let rad = ekman_angle_deg * (core::f64::consts::PI / 180.0);
    let (s, c) = sin_cos(rad);
    Vec2::new(
        wind_factor * (wind_u * c + wind_v * s),
        wind_factor * (-wind_u * s + wind_v * c),
    )
}

/// 2D wind-driven sea-ice field supporting free drift, volume-conserving
/// pressure ridging, and lead opening/refreezing.
#[derive(Debug, Clone, PartialEq)]
pub struct IcePack {
    state: PackState,
    params: PackParams,
    forcing: PackForcing,
    rng: Rng,
    // Pre-allocated scratch buffers so step() performs zero allocations.
    next_vol: Vec<f64>,
    next_area: Vec<f64>,
    vel_u: Vec<f64>,
    vel_v: Vec<f64>,
}

impl IcePack {
    /// Creates a `width × height` ice pack initialized with uniform
    /// `initial_concentration` (`0..=1`) and `initial_thickness_m` (`>= 0`).
    pub fn new(
        width: usize,
        height: usize,
        initial_concentration: f64,
        initial_thickness_m: f64,
        params: PackParams,
    ) -> Result<Self, IceError> {
        let Some(len) = width.checked_mul(height) else {
            return Err(IceError::InvalidGrid { width, height });
        };
        if width < 2 || height < 2 {
            return Err(IceError::InvalidGrid { width, height });
        }
        let a0 = check_range(initial_concentration, 0.0, 1.0, "initial_concentration")?;
        let h0 = check_non_negative(initial_thickness_m, "initial_thickness_m")?;
        check_positive(params.cell_size_m, "cell_size_m")?;
        check_positive(params.rho_air, "rho_air")?;
        check_positive(params.c_air, "c_air")?;
        check_positive(params.rho_water, "rho_water")?;
        check_positive(params.c_water, "c_water")?;
        check_range(params.ekman_angle_deg, -90.0, 90.0, "ekman_angle_deg")?;
        if !params.ridge_factor.is_finite() || params.ridge_factor <= 1.0 {
            return Err(IceError::InvalidParameter {
                name: "ridge_factor",
                value: params.ridge_factor,
            });
        }
        check_non_negative(params.salinity_psu, "salinity_psu")?;

        let v0 = a0 * h0;
        Ok(Self {
            state: PackState {
                width,
                height,
                elapsed_s: 0.0,
                concentration: vec![a0; len],
                thickness: vec![h0; len],
                ridge_thickness: vec![0.0; len],
                volume: vec![v0; len],
                land: vec![false; len],
            },
            params,
            forcing: PackForcing::default(),
            rng: Rng::new(params.seed),
            next_vol: vec![0.0; len],
            next_area: vec![0.0; len],
            vel_u: vec![0.0; len],
            vel_v: vec![0.0; len],
        })
    }

    /// Returns the pack parameters.
    #[inline]
    pub fn params(&self) -> PackParams {
        self.params
    }

    /// Returns the active forcing.
    #[inline]
    pub fn forcing(&self) -> PackForcing {
        self.forcing
    }

    /// Marks cell `(x, y)` as land (coastal barrier) or ocean.
    pub fn set_land(&mut self, x: usize, y: usize, is_land: bool) {
        if x < self.state.width && y < self.state.height {
            let idx = y * self.state.width + x;
            self.state.land[idx] = is_land;
            if is_land {
                self.state.concentration[idx] = 0.0;
                self.state.thickness[idx] = 0.0;
                self.state.volume[idx] = 0.0;
                self.state.ridge_thickness[idx] = 0.0;
            }
        }
    }

    /// Adds deterministic seeded heterogeneity to initial thickness and
    /// concentration so floes and fracture lines look natural.
    pub fn perturb_floes(&mut self, thickness_jitter: f64) {
        let jitter = thickness_jitter.clamp(0.0, 0.5);
        for i in 0..self.state.volume.len() {
            if self.state.land[i] {
                continue;
            }
            let r = (self.rng.next_f64() - 0.5) * 2.0;
            let h = (self.state.thickness[i] * (1.0 + jitter * r)).max(0.0);
            self.state.thickness[i] = h;
            self.state.volume[i] = self.state.concentration[i] * h;
        }
    }

    /// Returns the free-drift ratio `U_i / U_a` for this pack's parameters.
    #[inline]
    pub fn wind_factor(&self) -> f64 {
        free_drift_wind_factor(
            self.params.rho_air,
            self.params.c_air,
            self.params.rho_water,
            self.params.c_water,
        )
    }

    /// Advances the pack by `dt_s` seconds under `forcing`.
    pub fn step_with_forcing(&mut self, dt_s: f64, forcing: PackForcing) {
        self.forcing = forcing;
        if !dt_s.is_finite() || dt_s <= 0.0 {
            return;
        }

        let max_speed = self.compute_drift_velocities(forcing);
        let dx = self.params.cell_size_m;
        let cfl_total = max_speed * dt_s / dx;
        let n_sub = if cfl_total > 0.45 {
            ((cfl_total / 0.45) as usize + 1).min(32)
        } else {
            1
        };
        let dt_sub = dt_s / (n_sub as f64);
        let inv_dx = dt_sub / dx;
        let ridge_k = self.params.ridge_factor;
        let ridge_vol_scale = ridge_k / (ridge_k - 1.0);

        for _ in 0..n_sub {
            self.advect_and_ridge_substep(inv_dx, ridge_vol_scale);
        }

        if forcing.refreeze_leads {
            self.refreeze_open_leads(dt_s, forcing.air_temp_c);
        }

        self.state.elapsed_s += dt_s;
    }

    fn compute_drift_velocities(&mut self, forcing: PackForcing) -> f64 {
        let w = self.state.width;
        let h = self.state.height;
        let wf = self.wind_factor();
        let rad = self.params.ekman_angle_deg * (core::f64::consts::PI / 180.0);
        let (sin_e, cos_e) = sin_cos(rad);
        let half_w = 0.5 * ((w.saturating_sub(1)).max(1) as f64);

        let mut max_speed = 0.0_f64;
        for y in 0..h {
            let row = y * w;
            for x in 0..w {
                let idx = row + x;
                if self.state.land[idx] {
                    self.vel_u[idx] = 0.0;
                    self.vel_v[idx] = 0.0;
                    continue;
                }
                let xn = ((x as f64) - half_w) / half_w;
                let wu = forcing.wind_u + forcing.wind_divergence_x * xn;
                let wv = forcing.wind_v;
                let ui = wf * (wu * cos_e + wv * sin_e);
                let vi = wf * (-wu * sin_e + wv * cos_e);
                self.vel_u[idx] = ui;
                self.vel_v[idx] = vi;
                let spd = abs(ui) + abs(vi);
                if spd > max_speed {
                    max_speed = spd;
                }
            }
        }
        max_speed
    }

    fn advect_and_ridge_substep(&mut self, inv_dx: f64, ridge_vol_scale: f64) {
        let w = self.state.width;
        let h = self.state.height;
        self.next_vol.copy_from_slice(&self.state.volume);
        self.next_area.copy_from_slice(&self.state.concentration);

        // X-direction conservative upwind fluxes.
        for y in 0..h {
            let row = y * w;
            for x in 0..(w - 1) {
                let l = row + x;
                let r = l + 1;
                if self.state.land[l] || self.state.land[r] {
                    continue;
                }
                let uf = 0.5 * (self.vel_u[l] + self.vel_u[r]);
                let cfl = (uf * inv_dx).clamp(-0.45, 0.45);
                let (fv, fa) = if cfl >= 0.0 {
                    (
                        cfl * self.state.volume[l],
                        cfl * self.state.concentration[l],
                    )
                } else {
                    (
                        cfl * self.state.volume[r],
                        cfl * self.state.concentration[r],
                    )
                };
                self.next_vol[l] -= fv;
                self.next_vol[r] += fv;
                self.next_area[l] -= fa;
                self.next_area[r] += fa;
            }
        }

        // Y-direction conservative upwind fluxes.
        for y in 0..(h - 1) {
            let row = y * w;
            let next_row = row + w;
            for x in 0..w {
                let b = row + x;
                let t = next_row + x;
                if self.state.land[b] || self.state.land[t] {
                    continue;
                }
                let vf = 0.5 * (self.vel_v[b] + self.vel_v[t]);
                let cfl = (vf * inv_dx).clamp(-0.45, 0.45);
                let (fv, fa) = if cfl >= 0.0 {
                    (
                        cfl * self.state.volume[b],
                        cfl * self.state.concentration[b],
                    )
                } else {
                    (
                        cfl * self.state.volume[t],
                        cfl * self.state.concentration[t],
                    )
                };
                self.next_vol[b] -= fv;
                self.next_vol[t] += fv;
                self.next_area[b] -= fa;
                self.next_area[t] += fa;
            }
        }

        // Update state + Thorndike/Hibler ridging redistribution (exact volume conservation).
        for i in 0..self.state.volume.len() {
            if self.state.land[i] {
                continue;
            }
            let v = self.next_vol[i].max(0.0);
            let a_raw = self.next_area[i].max(0.0);
            let prev_h = self.state.thickness[i];

            if a_raw > 1.0 {
                let excess_a = a_raw - 1.0;
                let h_new = v;
                let ridge_gain = (h_new - prev_h)
                    .max(0.0)
                    .max(excess_a * prev_h * (ridge_vol_scale - 1.0) * 0.25);
                self.state.volume[i] = v;
                self.state.concentration[i] = 1.0;
                self.state.thickness[i] = h_new;
                self.state.ridge_thickness[i] =
                    (self.state.ridge_thickness[i] + ridge_gain).min(h_new);
            } else {
                self.state.volume[i] = v;
                self.state.concentration[i] = a_raw;
                self.state.thickness[i] = if a_raw > 1e-9 { v / a_raw } else { 0.0 };
            }
        }
    }

    fn refreeze_open_leads(&mut self, dt_s: f64, air_temp_c: f64) {
        let tf = freezing_point(self.params.salinity_psu, 0.0);
        if air_temp_c >= tf {
            return;
        }
        let delta_t = tf - air_temp_c;
        let dh_lead =
            sqrt(2.0 * ICE_CONDUCTIVITY * delta_t * dt_s / (ICE_DENSITY * LATENT_HEAT_FUSION));
        let a_close = (0.12 * dt_s / 86_400.0 * (delta_t / 15.0)).clamp(0.0, 0.25);
        for i in 0..self.state.volume.len() {
            if self.state.land[i] {
                continue;
            }
            let open = 1.0 - self.state.concentration[i];
            if open > 1e-4 {
                let da = (open * a_close).min(open);
                let dv = da * dh_lead;
                let a_new = (self.state.concentration[i] + da).min(1.0);
                let v_new = self.state.volume[i] + dv;
                self.state.concentration[i] = a_new;
                self.state.volume[i] = v_new;
                self.state.thickness[i] = if a_new > 1e-9 { v_new / a_new } else { 0.0 };
            }
        }
    }

    /// Deterministic 64-bit FNV-1a fingerprint over every state float.
    pub fn fingerprint(&self) -> u64 {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        let mut mix = |v: f64| {
            let bits = if v == 0.0 { 0u64 } else { v.to_bits() };
            for b in bits.to_le_bytes() {
                h ^= u64::from(b);
                h = h.wrapping_mul(0x0000_0100_0000_01b3);
            }
        };
        mix(self.state.elapsed_s);
        for i in 0..self.state.volume.len() {
            mix(self.state.concentration[i]);
            mix(self.state.thickness[i]);
            mix(self.state.ridge_thickness[i]);
        }
        h
    }
}

impl Simulation for IcePack {
    type State = PackState;
    type Input = PackInput;

    fn step(&mut self, dt: Seconds) {
        let f = self.forcing;
        self.step_with_forcing(dt.0, f);
    }

    fn apply(&mut self, input: PackInput) {
        match input {
            PackInput::Forcing(f) => {
                if check_finite(f.wind_u, "wind_u").is_ok()
                    && check_finite(f.wind_v, "wind_v").is_ok()
                    && check_finite(f.wind_divergence_x, "wind_divergence_x").is_ok()
                    && check_finite(f.air_temp_c, "air_temp_c").is_ok()
                {
                    self.forcing = f;
                }
            }
        }
    }

    fn state(&self) -> &PackState {
        &self.state
    }
}

impl Snapshot for IcePack {
    type Snapshot = IcePack;

    fn snapshot(&self) -> IcePack {
        self.clone()
    }

    fn restore(&mut self, snapshot: &IcePack) {
        *self = snapshot.clone();
    }
}
