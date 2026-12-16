//! Time-evolving tropical cyclone simulation (`Storm`) on a 2D world grid.
//!
//! Couples the Holland (1980) vortex, Emanuel potential intensity relaxation
//! over warm ocean, Kaplan & DeMaria (1995) landfall decay over land,
//! logarithmic-spiral rainbands around a clear eye, and first-order coastal
//! storm surge.
//!
//! Implements [`simbiguity_core::Simulation`] and [`simbiguity_core::Snapshot`]
//! with fixed-timestep, bit-exact seeded determinism.

use alloc::vec;
use alloc::vec::Vec;
use core::f64::consts::TAU;

use simbiguity_core::{Rng, Seconds, Simulation, Snapshot};
use simbiguity_math::{float, Vec2};

use crate::balance::{coriolis_parameter, DEFAULT_AIR_DENSITY};
use crate::error::HurricaneError;
use crate::intensity::{kaplan_demaria_decay, SaffirSimpson, KNOTS_TO_M_S, M_S_TO_KNOTS};
use crate::rainbands::{
    build_radial_lut, eval_cloud_and_rain_at, fill_storm_grids, RainbandParams, StormGridBuffers,
    RADIAL_LUT_LEN,
};
use crate::storm_types::{
    center_cell_index, central_pressure_for_vmax, compute_pi, compute_storm_fingerprint,
    normalize_or_east, validate_environment, EQUATOR_CORIOLIS_FLOOR,
};
use crate::surge::{surge_estimate, SurgeBreakdown};
use crate::vortex::{
    HollandVortex, DEFAULT_INFLOW_ANGLE_DEG, DEFAULT_SURFACE_REDUCTION, DEFAULT_TRANSLATION_FACTOR,
};

pub use crate::storm_types::{
    StormConfig, StormEnvironment, StormInput, StormSnapshot, StormState, DEFAULT_BAND_PITCH_DEG,
    DEFAULT_DOMAIN_SIZE_M, DEFAULT_SHELF_DEPTH_M, DEFAULT_SHELF_WIDTH_M,
};

/// Parametric tropical-cyclone simulation on a 2D world grid.
#[derive(Debug, Clone, PartialEq)]
pub struct Storm {
    config: StormConfig,
    env: StormEnvironment,
    state: StormState,
    rng: Rng,
    band_phases: [f64; 4],
    wind_u: Vec<f64>,
    wind_v: Vec<f64>,
    wind_speed: Vec<f64>,
    pressure_hpa: Vec<f64>,
    rain_rate_mm_h: Vec<f64>,
    cloud_coverage: Vec<f64>,
}

impl Storm {
    /// Creates a new [`Storm`] with validated `config`, initial `env`, and
    /// deterministic `seed`.
    pub fn new(
        config: StormConfig,
        env: StormEnvironment,
        seed: u64,
    ) -> Result<Self, HurricaneError> {
        config.validate()?;
        validate_environment(&env)?;

        let mut rng = Rng::new(seed);
        let band_phases = [
            rng.next_f64() * TAU,
            rng.next_f64() * TAU,
            rng.next_f64() * TAU,
            rng.next_f64() * TAU,
        ];

        let pi = compute_pi(config.ck_over_cd, &env, config.lat_deg);
        let vmax = if float::abs(coriolis_parameter(config.lat_deg)) < EQUATOR_CORIOLIS_FLOOR {
            config.initial_vmax_m_s.min(12.0)
        } else {
            config.initial_vmax_m_s
        };
        let pc = central_pressure_for_vmax(
            vmax,
            config.ambient_pressure_hpa,
            config.holland_b,
            DEFAULT_AIR_DENSITY,
        );

        let state = StormState {
            center_m: config.center_m,
            lat_deg: config.lat_deg,
            vmax_m_s: vmax,
            central_pressure_hpa: pc,
            potential_intensity_m_s: pi,
            rmax_m: config.rmax_m,
            holland_b: config.holland_b,
            over_land: env.over_land,
            hours_over_land: 0.0,
            landfall_v0_kt: vmax * M_S_TO_KNOTS,
            translation_m_s: env.steering_m_s,
            spiral_phase_rad: 0.0,
            time_s: 0.0,
            steps: 0,
        };

        let n = config.grid_width * config.grid_height;
        let mut storm = Self {
            config,
            env,
            state,
            rng,
            band_phases,
            wind_u: vec![0.0; n],
            wind_v: vec![0.0; n],
            wind_speed: vec![0.0; n],
            pressure_hpa: vec![config.ambient_pressure_hpa; n],
            rain_rate_mm_h: vec![0.0; n],
            cloud_coverage: vec![0.0; n],
        };
        storm.refresh_grids();
        Ok(storm)
    }

    /// Returns the storm's configuration.
    pub fn config(&self) -> &StormConfig {
        &self.config
    }

    /// Returns the current environmental forcing.
    pub fn environment(&self) -> &StormEnvironment {
        &self.env
    }

    /// Returns grid dimensions `(width, height)`.
    pub fn grid_dims(&self) -> (usize, usize) {
        (self.config.grid_width, self.config.grid_height)
    }

    /// Returns the current instantaneous [`HollandVortex`] derived from storm state.
    pub fn vortex(&self) -> HollandVortex {
        HollandVortex {
            central_pressure_hpa: self.state.central_pressure_hpa,
            ambient_pressure_hpa: self.config.ambient_pressure_hpa,
            rmax_m: self.state.rmax_m,
            b: self.state.holland_b,
            lat_deg: self.state.lat_deg,
            air_density: DEFAULT_AIR_DENSITY,
            surface_reduction: DEFAULT_SURFACE_REDUCTION,
            inflow_angle_deg: DEFAULT_INFLOW_ANGLE_DEG,
            translation_factor: DEFAULT_TRANSLATION_FACTOR,
        }
    }

    /// Current Saffir–Simpson wind-scale classification.
    pub fn category(&self) -> SaffirSimpson {
        SaffirSimpson::from_wind_m_s(self.state.vmax_m_s)
    }

    /// Eastward (`+x`) 10 m surface wind component grid (`m/s`), row-major.
    pub fn wind_u(&self) -> &[f64] {
        &self.wind_u
    }

    /// Northward (`+y`) 10 m surface wind component grid (`m/s`), row-major.
    pub fn wind_v(&self) -> &[f64] {
        &self.wind_v
    }

    /// 10 m surface wind speed magnitude grid (`m/s`), row-major.
    pub fn wind_speed(&self) -> &[f64] {
        &self.wind_speed
    }

    /// Sea-level pressure grid (`hPa`), row-major.
    pub fn pressure_hpa(&self) -> &[f64] {
        &self.pressure_hpa
    }

    /// Precipitation rate grid (`mm/h`), row-major.
    pub fn rain_rate_mm_h(&self) -> &[f64] {
        &self.rain_rate_mm_h
    }

    /// Normalised cloud coverage grid (`0..=1`) for volumetric cloud rendering,
    /// row-major.
    pub fn cloud_coverage(&self) -> &[f64] {
        &self.cloud_coverage
    }

    /// Maps grid indices `(ix, iy)` to world coordinates `(x_m, y_m)` centred at `(0, 0)`.
    pub fn cell_center(&self, ix: usize, iy: usize) -> Vec2 {
        let half = 0.5 * self.config.domain_size_m;
        let dx = self.config.domain_size_m / self.config.grid_width as f64;
        let dy = self.config.domain_size_m / self.config.grid_height as f64;
        Vec2::new(
            -half + (ix as f64 + 0.5) * dx,
            -half + (iy as f64 + 0.5) * dy,
        )
    }

    /// Exact point query for 10 m surface wind `(u, v)` (`m/s`) at world position `pos_m`.
    pub fn wind_at(&self, pos_m: Vec2) -> Vec2 {
        let rel = pos_m - self.state.center_m;
        self.vortex()
            .surface_wind_at(rel.x, rel.y, self.state.translation_m_s)
    }

    /// Exact point query for sea-level pressure (`hPa`) at world position `pos_m`.
    pub fn pressure_at(&self, pos_m: Vec2) -> f64 {
        let rel = pos_m - self.state.center_m;
        let r = float::sqrt(rel.x * rel.x + rel.y * rel.y);
        self.vortex().pressure_at(r)
    }

    /// Exact point query for rain rate (`mm/h`) at world position `pos_m`.
    pub fn rain_rate_at(&self, pos_m: Vec2) -> f64 {
        eval_cloud_and_rain_at(&self.config, &self.state, self.band_phases, pos_m).1
    }

    /// Exact point query for normalised cloud coverage (`0..=1`) at world position `pos_m`.
    pub fn cloud_coverage_at(&self, pos_m: Vec2) -> f64 {
        eval_cloud_and_rain_at(&self.config, &self.state, self.band_phases, pos_m).0
    }

    /// First-order coastal storm-surge estimate at world position `coast_point_m`.
    pub fn surge_at(&self, coast_point_m: Vec2) -> SurgeBreakdown {
        let p_local = self.pressure_at(coast_point_m);
        let dp_hpa = (self.config.ambient_pressure_hpa - p_local).max(0.0);
        let w = self.wind_at(coast_point_m);
        let normal = normalize_or_east(self.config.coast_inward_normal);
        let onshore = w.x * normal.x + w.y * normal.y;
        surge_estimate(
            dp_hpa,
            onshore,
            self.config.shelf_width_m,
            self.config.shelf_depth_m,
        )
    }

    /// Advances the storm by a strictly positive finite `dt`, using caller-supplied
    /// SST (`K`) and land-mask grids (`grid_width * grid_height`) plus a steering
    /// velocity closure `steering(center_m, time_s) -> Vec2`.
    pub fn step_with<F>(
        &mut self,
        dt: Seconds,
        sst_grid_k: &[f64],
        land_mask: &[bool],
        mut steering: F,
    ) -> Result<(), HurricaneError>
    where
        F: FnMut(Vec2, f64) -> Vec2,
    {
        let expected = self.config.grid_width * self.config.grid_height;
        if sst_grid_k.len() != expected {
            return Err(HurricaneError::SliceLengthMismatch {
                name: "sst_grid_k",
                expected,
                actual: sst_grid_k.len(),
            });
        }
        if land_mask.len() != expected {
            return Err(HurricaneError::SliceLengthMismatch {
                name: "land_mask",
                expected,
                actual: land_mask.len(),
            });
        }

        let idx = center_cell_index(&self.config, self.state.center_m);
        let local_sst = sst_grid_k[idx];
        if !local_sst.is_finite() || local_sst <= 0.0 {
            return Err(HurricaneError::InvalidParameter {
                name: "sst_grid_k",
                value: local_sst,
            });
        }
        let steer = steering(self.state.center_m, self.state.time_s);
        if !steer.x.is_finite() || !steer.y.is_finite() {
            return Err(HurricaneError::InvalidParameter {
                name: "steering",
                value: steer.x,
            });
        }

        self.env.sst_k = local_sst;
        self.env.over_land = land_mask[idx];
        self.env.steering_m_s = steer;
        self.try_step(dt)
    }

    /// Advances the storm by a strictly positive finite `dt` under the current
    /// [`StormEnvironment`].
    pub fn try_step(&mut self, dt: Seconds) -> Result<(), HurricaneError> {
        let dt_s = dt.get();
        if !dt_s.is_finite() || dt_s <= 0.0 {
            return Err(HurricaneError::InvalidParameter {
                name: "dt",
                value: dt_s,
            });
        }

        let dt_h = dt_s / 3600.0;
        let steer = self.env.steering_m_s;
        self.state.translation_m_s = steer;
        self.state.center_m = Vec2::new(
            self.state.center_m.x + steer.x * dt_s,
            self.state.center_m.y + steer.y * dt_s,
        );

        let f = coriolis_parameter(self.state.lat_deg);
        let has_coriolis = float::abs(f) >= EQUATOR_CORIOLIS_FLOOR;
        let pi = compute_pi(self.config.ck_over_cd, &self.env, self.state.lat_deg);
        self.state.potential_intensity_m_s = pi;

        if self.env.over_land {
            if !self.state.over_land {
                self.state.over_land = true;
                self.state.hours_over_land = 0.0;
                self.state.landfall_v0_kt = self.state.vmax_m_s * M_S_TO_KNOTS;
            }
            self.state.hours_over_land += dt_h;
            let decayed_kt =
                kaplan_demaria_decay(self.state.landfall_v0_kt, self.state.hours_over_land);
            self.state.vmax_m_s = decayed_kt * KNOTS_TO_M_S;
        } else {
            self.state.over_land = false;
            self.state.hours_over_land = 0.0;
            let target_vmax = if has_coriolis { pi } else { 0.0 };
            let alpha = 1.0 - float::exp(-dt_h / self.config.intensification_tau_h);
            self.state.vmax_m_s += (target_vmax - self.state.vmax_m_s) * alpha;
            self.state.vmax_m_s = self.state.vmax_m_s.max(0.0);
        }

        let land_expand = if self.state.over_land {
            1.0 + 0.35 * (1.0 - float::exp(-self.state.hours_over_land / 24.0))
        } else {
            1.0
        };
        self.state.rmax_m = self.config.rmax_m * land_expand;

        self.state.central_pressure_hpa = central_pressure_for_vmax(
            self.state.vmax_m_s,
            self.config.ambient_pressure_hpa,
            self.state.holland_b,
            DEFAULT_AIR_DENSITY,
        );

        let omega_band = if has_coriolis {
            (self.state.vmax_m_s / self.state.rmax_m.max(10_000.0)) * 0.45
        } else {
            0.0
        };
        self.state.spiral_phase_rad = (self.state.spiral_phase_rad + omega_band * dt_s) % TAU;

        let phase_jitter = (self.rng.next_f64() - 0.5) * 0.015 * dt_h.min(1.0);
        self.band_phases[3] = (self.band_phases[3] + phase_jitter).rem_euclid(TAU);

        self.state.time_s += dt_s;
        self.state.steps += 1;

        self.refresh_grids();
        Ok(())
    }

    /// Recomputes all 2D output grids (`wind_u`, `wind_v`, `wind_speed`,
    /// `pressure_hpa`, `rain_rate_mm_h`, `cloud_coverage`) from current state.
    pub fn refresh_grids(&mut self) {
        let half = 0.5 * self.config.domain_size_m;
        let max_dx =
            float::abs(half - self.state.center_m.x).max(float::abs(-half - self.state.center_m.x));
        let max_dy =
            float::abs(half - self.state.center_m.y).max(float::abs(-half - self.state.center_m.y));
        let max_r = float::sqrt(max_dx * max_dx + max_dy * max_dy).max(self.state.rmax_m * 2.0);
        let inv_dr = (RADIAL_LUT_LEN - 1) as f64 / max_r;

        let vortex = self.vortex();
        let params = RainbandParams::from_storm(&self.config, &self.state, self.band_phases);
        let lut = build_radial_lut(&vortex, &self.state, &params, inv_dr);
        let mut grids = StormGridBuffers {
            wind_u: &mut self.wind_u,
            wind_v: &mut self.wind_v,
            wind_speed: &mut self.wind_speed,
            pressure_hpa: &mut self.pressure_hpa,
            rain_rate_mm_h: &mut self.rain_rate_mm_h,
            cloud_coverage: &mut self.cloud_coverage,
        };
        fill_storm_grids(
            &self.config,
            &self.state,
            &vortex,
            &params,
            &lut,
            inv_dr,
            &mut grids,
        );
    }

    /// Deterministic 64-bit FNV-1a fingerprint across storm scalar state and
    /// output fields for snapshot/replay and native-vs-WASM verification.
    pub fn fingerprint(&self) -> u64 {
        compute_storm_fingerprint(
            &self.state,
            &self.wind_speed,
            &self.pressure_hpa,
            &self.cloud_coverage,
        )
    }

    fn set_over_land_flag(&mut self, over_land: bool) {
        if over_land && !self.state.over_land {
            self.state.over_land = true;
            self.state.hours_over_land = 0.0;
            self.state.landfall_v0_kt = self.state.vmax_m_s * M_S_TO_KNOTS;
        } else if !over_land {
            self.state.over_land = false;
            self.state.hours_over_land = 0.0;
        }
    }
}

impl Simulation for Storm {
    type State = StormState;
    type Input = StormInput;

    fn step(&mut self, dt: Seconds) {
        let _ = self.try_step(dt);
    }

    fn apply(&mut self, input: Self::Input) {
        match input {
            StormInput::SetEnvironment(env) if validate_environment(&env).is_ok() => {
                self.env = env;
                self.state.potential_intensity_m_s =
                    compute_pi(self.config.ck_over_cd, &self.env, self.state.lat_deg);
                self.state.translation_m_s = env.steering_m_s;
                self.set_over_land_flag(env.over_land);
                self.refresh_grids();
            }
            StormInput::SetLatitude(lat) if lat.is_finite() && (-90.0..=90.0).contains(&lat) => {
                self.state.lat_deg = lat;
                self.config.lat_deg = lat;
                self.state.potential_intensity_m_s =
                    compute_pi(self.config.ck_over_cd, &self.env, self.state.lat_deg);
                self.refresh_grids();
            }
            StormInput::SetSteering(steer) if steer.x.is_finite() && steer.y.is_finite() => {
                self.env.steering_m_s = steer;
                self.state.translation_m_s = steer;
                self.refresh_grids();
            }
            StormInput::SetOverLand(over_land) => {
                self.env.over_land = over_land;
                self.set_over_land_flag(over_land);
                self.refresh_grids();
            }
            StormInput::SetCenter(center) if center.x.is_finite() && center.y.is_finite() => {
                self.state.center_m = center;
                self.refresh_grids();
            }
            StormInput::SetRmax(rmax) if rmax.is_finite() && rmax > 0.0 => {
                self.config.rmax_m = rmax;
                self.state.rmax_m = rmax;
                self.refresh_grids();
            }
            StormInput::SetHollandB(b) if b.is_finite() && b > 0.0 => {
                self.config.holland_b = b;
                self.state.holland_b = b;
                self.state.central_pressure_hpa = central_pressure_for_vmax(
                    self.state.vmax_m_s,
                    self.config.ambient_pressure_hpa,
                    self.state.holland_b,
                    DEFAULT_AIR_DENSITY,
                );
                self.refresh_grids();
            }
            StormInput::SetCoastNormal(n) if n.x.is_finite() && n.y.is_finite() => {
                self.config.coast_inward_normal = normalize_or_east(n);
            }
            _ => {}
        }
    }

    fn state(&self) -> &Self::State {
        &self.state
    }
}

impl Snapshot for Storm {
    type Snapshot = StormSnapshot;

    fn snapshot(&self) -> Self::Snapshot {
        StormSnapshot {
            config: self.config,
            env: self.env,
            state: self.state,
            rng: self.rng.clone(),
            band_phases: self.band_phases,
        }
    }

    fn restore(&mut self, snapshot: &Self::Snapshot) {
        self.config = snapshot.config;
        self.env = snapshot.env;
        self.state = snapshot.state;
        self.rng = snapshot.rng.clone();
        self.band_phases = snapshot.band_phases;
        let n = self.config.grid_width * self.config.grid_height;
        if self.wind_u.len() != n {
            self.wind_u.resize(n, 0.0);
            self.wind_v.resize(n, 0.0);
            self.wind_speed.resize(n, 0.0);
            self.pressure_hpa
                .resize(n, self.config.ambient_pressure_hpa);
            self.rain_rate_mm_h.resize(n, 0.0);
            self.cloud_coverage.resize(n, 0.0);
        }
        self.refresh_grids();
    }
}
