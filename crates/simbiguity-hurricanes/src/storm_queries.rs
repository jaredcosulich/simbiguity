//! Accessors, analytical point queries, surge estimation, and fingerprinting
//! for [`crate::Storm`].

use simbiguity_math::{float, Vec2};

use crate::balance::DEFAULT_AIR_DENSITY;
use crate::intensity::SaffirSimpson;
use crate::rainbands::eval_cloud_and_rain_at;
use crate::storm::Storm;
use crate::storm_types::{
    compute_storm_fingerprint, normalize_or_east, StormConfig, StormEnvironment,
};
use crate::surge::{surge_estimate, SurgeBreakdown};
use crate::vortex::{
    HollandVortex, DEFAULT_INFLOW_ANGLE_DEG, DEFAULT_SURFACE_REDUCTION, DEFAULT_TRANSLATION_FACTOR,
};

impl Storm {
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
}
