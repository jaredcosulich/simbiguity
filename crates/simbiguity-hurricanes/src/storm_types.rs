//! Configuration, environmental forcing, observable state, input events, and
//! snapshot types for [`crate::Storm`].

use core::f64::consts::E;

use simbiguity_core::Rng;
use simbiguity_math::{float, Vec2};

use crate::balance::coriolis_parameter;
use crate::error::HurricaneError;
use crate::intensity::{
    atkinson_holliday_central_pressure_hpa, potential_intensity, DEFAULT_INTENSIFICATION_TAU_H,
    M_S_TO_KNOTS,
};
use crate::vortex::{DEFAULT_AMBIENT_PRESSURE_HPA, DEFAULT_HOLLAND_B, DEFAULT_SURFACE_REDUCTION};

/// Default square domain span in metres (`800 km × 800 km`).
pub const DEFAULT_DOMAIN_SIZE_M: f64 = 800_000.0;

/// Default logarithmic-spiral rainband pitch angle, degrees (`18°`).
pub const DEFAULT_BAND_PITCH_DEG: f64 = 18.0;

/// Default continental shelf width for first-order storm surge, metres (`100 km`).
pub const DEFAULT_SHELF_WIDTH_M: f64 = 100_000.0;

/// Default mean continental shelf depth for first-order storm surge, metres (`20 m`).
pub const DEFAULT_SHELF_DEPTH_M: f64 = 20.0;

/// Minimum `|f|` (`s⁻¹`) required for sustained cyclonic spin-up (roughly `|φ| ≈ 2°`).
pub(crate) const EQUATOR_CORIOLIS_FLOOR: f64 = 5.0e-6;

/// Static configuration for constructing a [`crate::Storm`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StormConfig {
    /// Grid width (columns, East–West).
    pub grid_width: usize,
    /// Grid height (rows, South–North).
    pub grid_height: usize,
    /// Physical span of the square domain, metres (centred at `(0, 0)`).
    pub domain_size_m: f64,
    /// Initial storm center `(x, y)` in metres.
    pub center_m: Vec2,
    /// Storm latitude in degrees (`+` Northern Hemisphere, `−` Southern Hemisphere).
    pub lat_deg: f64,
    /// Initial maximum sustained surface wind speed `V_max` (`m/s`).
    pub initial_vmax_m_s: f64,
    /// Radius of maximum wind `R_m`, metres.
    pub rmax_m: f64,
    /// Holland peakedness parameter `B`.
    pub holland_b: f64,
    /// Ambient environmental sea-level pressure (`hPa`).
    pub ambient_pressure_hpa: f64,
    /// Enthalpy-to-drag exchange ratio `C_k / C_d` for Emanuel PI (default `0.9`).
    pub ck_over_cd: f64,
    /// Over-ocean intensity relaxation e-folding timescale, hours (default `24 h`).
    pub intensification_tau_h: f64,
    /// Logarithmic-spiral rainband pitch angle, degrees (default `18°`).
    pub band_pitch_deg: f64,
    /// Continental shelf width `L` for storm surge estimation, metres.
    pub shelf_width_m: f64,
    /// Continental shelf depth `h` for storm surge estimation, metres.
    pub shelf_depth_m: f64,
    /// Unit onshore normal vector pointing from sea toward land at the coast.
    pub coast_inward_normal: Vec2,
}

impl Default for StormConfig {
    fn default() -> Self {
        Self {
            grid_width: 96,
            grid_height: 96,
            domain_size_m: DEFAULT_DOMAIN_SIZE_M,
            center_m: Vec2::ZERO,
            lat_deg: 20.0,
            initial_vmax_m_s: 62.0, // Category 4 (~120 kt)
            rmax_m: 40_000.0,
            holland_b: DEFAULT_HOLLAND_B,
            ambient_pressure_hpa: DEFAULT_AMBIENT_PRESSURE_HPA,
            ck_over_cd: 0.9,
            intensification_tau_h: DEFAULT_INTENSIFICATION_TAU_H,
            band_pitch_deg: DEFAULT_BAND_PITCH_DEG,
            shelf_width_m: DEFAULT_SHELF_WIDTH_M,
            shelf_depth_m: DEFAULT_SHELF_DEPTH_M,
            coast_inward_normal: Vec2::new(1.0, 0.0),
        }
    }
}

impl StormConfig {
    /// Validates all configuration parameters.
    pub fn validate(&self) -> Result<(), HurricaneError> {
        if self.grid_width == 0 || self.grid_height == 0 {
            return Err(HurricaneError::InvalidGrid {
                width: self.grid_width,
                height: self.grid_height,
            });
        }
        check_positive("domain_size_m", self.domain_size_m)?;
        check_vec2_finite("center_m", self.center_m)?;
        if !self.lat_deg.is_finite() || self.lat_deg < -90.0 || self.lat_deg > 90.0 {
            return Err(HurricaneError::InvalidParameter {
                name: "lat_deg",
                value: self.lat_deg,
            });
        }
        if !self.initial_vmax_m_s.is_finite() || self.initial_vmax_m_s < 0.0 {
            return Err(HurricaneError::InvalidParameter {
                name: "initial_vmax_m_s",
                value: self.initial_vmax_m_s,
            });
        }
        check_positive("rmax_m", self.rmax_m)?;
        check_positive("holland_b", self.holland_b)?;
        if !self.ambient_pressure_hpa.is_finite() || self.ambient_pressure_hpa <= 850.0 {
            return Err(HurricaneError::InvalidParameter {
                name: "ambient_pressure_hpa",
                value: self.ambient_pressure_hpa,
            });
        }
        if !self.ck_over_cd.is_finite() || self.ck_over_cd < 0.0 {
            return Err(HurricaneError::InvalidParameter {
                name: "ck_over_cd",
                value: self.ck_over_cd,
            });
        }
        check_positive("intensification_tau_h", self.intensification_tau_h)?;
        if !self.band_pitch_deg.is_finite()
            || self.band_pitch_deg <= 1.0
            || self.band_pitch_deg >= 85.0
        {
            return Err(HurricaneError::InvalidParameter {
                name: "band_pitch_deg",
                value: self.band_pitch_deg,
            });
        }
        check_positive("shelf_width_m", self.shelf_width_m)?;
        check_positive("shelf_depth_m", self.shelf_depth_m)?;
        check_vec2_finite("coast_inward_normal", self.coast_inward_normal)?;
        Ok(())
    }
}

/// Caller-supplied environmental forcing for a [`crate::Storm`].
///
/// Moist thermodynamics stays outside this crate (e.g. coupled from
/// `simbiguity-weather` in the bridge): the caller provides sea-surface
/// temperature, tropopause outflow temperature, and air–sea enthalpy
/// disequilibrium as plain scalars.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StormEnvironment {
    /// Local sea-surface temperature `T_s`, in Kelvin (`K`).
    pub sst_k: f64,
    /// Tropopause outflow temperature `T_o`, in Kelvin (`K`).
    pub outflow_k: f64,
    /// Air–sea enthalpy disequilibrium `k*_s − k`, in `J/kg`.
    pub enthalpy_disequilibrium_j_kg: f64,
    /// Environmental steering velocity `(u_steer, v_steer)` in `m/s`.
    pub steering_m_s: Vec2,
    /// Whether the storm center is currently over land.
    pub over_land: bool,
}

impl Default for StormEnvironment {
    fn default() -> Self {
        Self {
            sst_k: 302.15, // 29 °C Caribbean warm sea
            outflow_k: 200.0,
            enthalpy_disequilibrium_j_kg: 10_500.0,
            steering_m_s: Vec2::new(5.5, 1.0),
            over_land: false,
        }
    }
}

/// Observable scalar state of a [`crate::Storm`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StormState {
    /// Current storm center `(x, y)` in metres.
    pub center_m: Vec2,
    /// Current latitude `φ`, degrees.
    pub lat_deg: f64,
    /// Current maximum sustained 10 m wind speed `V_max` (`m/s`).
    pub vmax_m_s: f64,
    /// Current central sea-level pressure `p_c` (`hPa`).
    pub central_pressure_hpa: f64,
    /// Local Emanuel thermodynamic potential intensity `V_PI` (`m/s`).
    pub potential_intensity_m_s: f64,
    /// Radius of maximum wind `R_m`, metres.
    pub rmax_m: f64,
    /// Holland shape parameter `B`.
    pub holland_b: f64,
    /// Whether the storm center is currently over land.
    pub over_land: bool,
    /// Elapsed hours spent continuously over land since landfall.
    pub hours_over_land: f64,
    /// Maximum wind speed (`kt`) recorded at landfall onset for Kaplan–DeMaria decay.
    pub landfall_v0_kt: f64,
    /// Current storm translation velocity `(u, v)` (`m/s`).
    pub translation_m_s: Vec2,
    /// Accumulated rainband rotation angle (`rad`).
    pub spiral_phase_rad: f64,
    /// Elapsed simulation time (`s`).
    pub time_s: f64,
    /// Completed fixed steps.
    pub steps: u64,
}

/// External control inputs applied via [`simbiguity_core::Simulation::apply`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum StormInput {
    /// Replaces the current environmental forcing.
    SetEnvironment(StormEnvironment),
    /// Updates storm latitude in degrees (`-90..=90`).
    SetLatitude(f64),
    /// Updates steering velocity (`m/s`).
    SetSteering(Vec2),
    /// Forces landfall (`true`) or open-ocean (`false`) status.
    SetOverLand(bool),
    /// Moves the storm center directly (`m`).
    SetCenter(Vec2),
    /// Updates radius of maximum wind `R_m` (`m`).
    SetRmax(f64),
    /// Updates Holland peakedness parameter `B`.
    SetHollandB(f64),
    /// Updates the unit onshore normal used for storm surge queries.
    SetCoastNormal(Vec2),
}

/// Complete serialisable snapshot of a [`crate::Storm`], including RNG state and
/// seeded rainband phases for bit-exact replay.
#[derive(Debug, Clone, PartialEq)]
pub struct StormSnapshot {
    pub(crate) config: StormConfig,
    pub(crate) env: StormEnvironment,
    pub(crate) state: StormState,
    pub(crate) rng: Rng,
    pub(crate) band_phases: [f64; 4],
}

fn check_positive(name: &'static str, value: f64) -> Result<(), HurricaneError> {
    if !value.is_finite() || value <= 0.0 {
        return Err(HurricaneError::InvalidParameter { name, value });
    }
    Ok(())
}

fn check_vec2_finite(name: &'static str, v: Vec2) -> Result<(), HurricaneError> {
    if !v.x.is_finite() || !v.y.is_finite() {
        return Err(HurricaneError::InvalidParameter { name, value: v.x });
    }
    Ok(())
}

pub(crate) fn validate_environment(env: &StormEnvironment) -> Result<(), HurricaneError> {
    check_positive("sst_k", env.sst_k)?;
    check_positive("outflow_k", env.outflow_k)?;
    if !env.enthalpy_disequilibrium_j_kg.is_finite() {
        return Err(HurricaneError::InvalidParameter {
            name: "enthalpy_disequilibrium_j_kg",
            value: env.enthalpy_disequilibrium_j_kg,
        });
    }
    check_vec2_finite("steering_m_s", env.steering_m_s)?;
    Ok(())
}

pub(crate) fn compute_pi(ck_over_cd: f64, env: &StormEnvironment, lat_deg: f64) -> f64 {
    if float::abs(coriolis_parameter(lat_deg)) < EQUATOR_CORIOLIS_FLOOR {
        return 0.0;
    }
    potential_intensity(
        ck_over_cd,
        env.sst_k,
        env.outflow_k,
        env.enthalpy_disequilibrium_j_kg,
    )
    .unwrap_or(0.0)
}

pub(crate) fn central_pressure_for_vmax(
    vmax_m_s: f64,
    ambient_hpa: f64,
    holland_b: f64,
    air_density: f64,
) -> f64 {
    if !vmax_m_s.is_finite() || vmax_m_s <= 0.0 {
        return ambient_hpa;
    }
    // Blend Holland cyclostrophic relation with Atkinson-Holliday pressure-wind
    // scale, ensuring a realistic sea-level pressure for any wind speed.
    let ah_pc = atkinson_holliday_central_pressure_hpa(vmax_m_s * M_S_TO_KNOTS)
        + (ambient_hpa - DEFAULT_AMBIENT_PRESSURE_HPA);
    let v_grad = vmax_m_s / DEFAULT_SURFACE_REDUCTION;
    let dp_holland_hpa = (v_grad * v_grad * air_density * E) / (holland_b.max(0.5) * 100.0);
    let holland_pc = (ambient_hpa - dp_holland_hpa).max(860.0);
    (0.5 * (ah_pc + holland_pc)).clamp(860.0, ambient_hpa)
}

pub(crate) fn normalize_or_east(v: Vec2) -> Vec2 {
    let len = float::sqrt(v.x * v.x + v.y * v.y);
    if len > 1e-9 && len.is_finite() {
        Vec2::new(v.x / len, v.y / len)
    } else {
        Vec2::new(1.0, 0.0)
    }
}

pub(crate) fn center_cell_index(config: &StormConfig, center_m: Vec2) -> usize {
    let half = 0.5 * config.domain_size_m;
    let u = ((center_m.x + half) / config.domain_size_m).clamp(0.0, 0.999_999);
    let v = ((center_m.y + half) / config.domain_size_m).clamp(0.0, 0.999_999);
    let ix = (u * config.grid_width as f64) as usize;
    let iy = (v * config.grid_height as f64) as usize;
    iy.min(config.grid_height - 1) * config.grid_width + ix.min(config.grid_width - 1)
}

pub(crate) fn compute_storm_fingerprint(
    state: &StormState,
    wind_speed: &[f64],
    pressure_hpa: &[f64],
    cloud_coverage: &[f64],
) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let mix_u64 = |acc: &mut u64, word: u64| {
        for b in word.to_le_bytes() {
            *acc ^= u64::from(b);
            *acc = acc.wrapping_mul(0x0100_0000_01b3);
        }
    };
    let mix_f64 = |acc: &mut u64, v: f64| {
        let bits = if v == 0.0 { 0u64 } else { v.to_bits() };
        mix_u64(acc, bits);
    };
    mix_f64(&mut h, state.center_m.x);
    mix_f64(&mut h, state.center_m.y);
    mix_f64(&mut h, state.lat_deg);
    mix_f64(&mut h, state.vmax_m_s);
    mix_f64(&mut h, state.central_pressure_hpa);
    mix_f64(&mut h, state.potential_intensity_m_s);
    mix_f64(&mut h, state.rmax_m);
    mix_f64(&mut h, state.hours_over_land);
    mix_f64(&mut h, state.time_s);
    mix_u64(&mut h, state.steps);
    for &v in wind_speed {
        mix_f64(&mut h, v);
    }
    for &v in pressure_hpa {
        mix_f64(&mut h, v);
    }
    for &v in cloud_coverage {
        mix_f64(&mut h, v);
    }
    h
}
