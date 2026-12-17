//! 2D wind-driven sea-ice pack dynamics: free drift, conservative upwind
//! transport, pressure ridging (Thorndike et al. 1975 / Hibler 1980), and
//! open leads that refreeze in cold air.
//!
//! Implements [`Simulation`] and [`Snapshot`] for deterministic stepping and
//! bit-exact replay.

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_core::{Rng, Seconds, Simulation, Snapshot};
use simbiguity_math::float::{sin_cos, sqrt};
use simbiguity_math::Vec2;

use crate::error::{check_finite, check_non_negative, check_positive, check_range, IceError};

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
    pub(crate) state: PackState,
    pub(crate) params: PackParams,
    pub(crate) forcing: PackForcing,
    pub(crate) rng: Rng,
    pub(crate) has_land: bool,
    // Pre-allocated scratch buffers so step() performs zero allocations.
    pub(crate) next_vol: Vec<f64>,
    pub(crate) next_area: Vec<f64>,
    pub(crate) vel_u: Vec<f64>,
    pub(crate) vel_v: Vec<f64>,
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
            has_land: false,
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
                self.has_land = true;
                self.state.concentration[idx] = 0.0;
                self.state.thickness[idx] = 0.0;
                self.state.volume[idx] = 0.0;
                self.state.ridge_thickness[idx] = 0.0;
            } else {
                self.has_land = self.state.land.iter().any(|&b| b);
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
        self.step_with_forcing_impl::<{ simbiguity_math::stencil::HAS_HW_SIMD }>(dt_s, forcing);
    }

    /// Scalar reference twin of [`IcePack::step_with_forcing`] that produces
    /// bit-identical fields without SIMD stencil paths.
    pub fn step_with_forcing_scalar(&mut self, dt_s: f64, forcing: PackForcing) {
        self.step_with_forcing_impl::<false>(dt_s, forcing);
    }

    fn step_with_forcing_impl<const USE_SIMD: bool>(&mut self, dt_s: f64, forcing: PackForcing) {
        self.forcing = forcing;
        if !dt_s.is_finite() || dt_s <= 0.0 {
            return;
        }

        let max_speed = if USE_SIMD {
            self.compute_drift_velocities(forcing)
        } else {
            self.compute_drift_velocities_scalar(forcing)
        };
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
            if USE_SIMD {
                self.advect_and_ridge_substep(inv_dx, ridge_vol_scale);
            } else {
                self.advect_and_ridge_substep_scalar(inv_dx, ridge_vol_scale);
            }
        }

        if forcing.refreeze_leads {
            if USE_SIMD {
                self.refreeze_open_leads(dt_s, forcing.air_temp_c);
            } else {
                self.refreeze_open_leads_scalar(dt_s, forcing.air_temp_c);
            }
        }

        self.state.elapsed_s += dt_s;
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

#[cfg(test)]
mod tests {
    use super::*;

    /// Verifies `IcePack::step_with_forcing_scalar` matches the SIMD path
    /// bit-for-bit on both open-ocean (`!has_land`) and coastal-barrier grids.
    #[test]
    fn step_with_forcing_scalar_matches_simd_bit_for_bit() {
        let forcing = PackForcing {
            wind_u: 10.0,
            wind_v: 3.0,
            wind_divergence_x: 2.0,
            air_temp_c: -18.0,
            refreeze_leads: true,
        };
        for with_land in [false, true] {
            let mut simd =
                IcePack::new(19, 15, 0.88, 1.1, PackParams::default()).expect("valid pack");
            simd.perturb_floes(0.2);
            if with_land {
                for y in 4..10 {
                    simd.set_land(12, y, true);
                }
            }
            let mut scalar = simd.clone();
            for _ in 0..4 {
                simd.step_with_forcing(1_800.0, forcing);
                scalar.step_with_forcing_scalar(1_800.0, forcing);
            }
            assert_eq!(simd.fingerprint(), scalar.fingerprint());
            assert_eq!(simd.state(), scalar.state());
        }
    }
}
