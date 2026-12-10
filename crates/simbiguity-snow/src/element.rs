//! Surface snow elements and plain-number weather forcing inputs.

use simbiguity_math::float::sqrt;
use simbiguity_math::Vec3;

use crate::error::{check_range, SnowError};
use crate::pack::{snow_albedo, swe_mm, MAX_COMPACTED_DENSITY, MIN_SNOW_DENSITY};

/// Plain-number weather and sky forcing for one time step of [`crate::SnowCover`].
///
/// Bridges copy these numbers from `simbiguity-weather` (`WeatherSim`) and
/// `simbiguity-sky` (`solar_position`, `sunlight`), keeping engines decoupled.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WeatherInputs {
    /// Shade air temperature, °C.
    pub air_temp_c: f64,
    /// Precipitation rate (liquid water equivalent), mm/h (`≥ 0`).
    pub precip_mm_per_h: f64,
    /// Horizontal wind velocity vector in world space (m/s, direction air moves).
    pub wind: Vec3,
    /// Cloud cover fraction, `0..=1`.
    pub cloud_cover: f64,
    /// Relative humidity fraction, `0..=1`.
    pub relative_humidity: f64,
    /// Direct beam solar irradiance normal to the sun's rays, W/m² (`≥ 0`).
    pub direct_solar_w_m2: f64,
    /// Diffuse sky solar irradiance on a horizontal surface, W/m² (`≥ 0`).
    pub diffuse_solar_w_m2: f64,
    /// Unit vector pointing toward the sun (`y > 0` above horizon).
    pub sun_direction: Vec3,
}

impl Default for WeatherInputs {
    fn default() -> Self {
        Self {
            air_temp_c: -2.0,
            precip_mm_per_h: 0.0,
            wind: Vec3::ZERO,
            cloud_cover: 0.5,
            relative_humidity: 0.65,
            direct_solar_w_m2: 0.0,
            diffuse_solar_w_m2: 0.0,
            sun_direction: Vec3::new(0.0, 1.0, 0.0),
        }
    }
}

/// Snowpack state on one surface element (a roof tile, fence top, wall panel,
/// garden patch, or triangle face).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SnowElement {
    /// Outward surface normal (unit length).
    pub normal: Vec3,
    /// Exposed sky fraction (`0` = fully sheltered under eaves, `1` = open sky).
    pub sky_visibility: f64,
    /// Element surface area, m² (used to conserve mass during wind drift).
    pub area_m2: f64,
    /// Broadband solar albedo of the bare substrate beneath the snow (`0.02..=0.95`).
    pub substrate_albedo: f64,
    /// Current snowpack depth, metres (`≥ 0`).
    pub depth_m: f64,
    /// Bulk snowpack density, kg/m³.
    pub density_kg_m3: f64,
    /// Mean snow age, seconds (`≥ 0`), driving albedo decay from 0.85 to 0.50.
    pub age_s: f64,
    /// Bulk snowpack temperature, °C (`≤ 0`).
    pub temperature_c: f64,
    /// Retained capillary liquid water inside the snowpack, kg/m².
    pub liquid_water_kg_m2: f64,
    /// Cumulative hoarfrost deposited on this element, kg/m².
    pub frost_kg_m2: f64,
}

impl SnowElement {
    /// Creates a bare surface element with unit normal `normal` and
    /// `sky_visibility` (`0..=1`).
    pub fn new(normal: Vec3, sky_visibility: f64) -> Result<Self, SnowError> {
        let len_sq = normal.x * normal.x + normal.y * normal.y + normal.z * normal.z;
        if !len_sq.is_finite() || len_sq <= 0.0 {
            return Err(SnowError::InvalidParameter("normal"));
        }
        let len = sqrt(len_sq);
        let sky = check_range(sky_visibility, 0.0, 1.0, "sky_visibility")?;
        Ok(Self {
            normal: Vec3::new(normal.x / len, normal.y / len, normal.z / len),
            sky_visibility: sky,
            area_m2: 1.0,
            substrate_albedo: 0.18,
            depth_m: 0.0,
            density_kg_m3: 100.0,
            age_s: 0.0,
            temperature_c: 0.0,
            liquid_water_kg_m2: 0.0,
            frost_kg_m2: 0.0,
        })
    }

    /// Builder: sets element surface area (m²).
    pub fn with_area(mut self, area_m2: f64) -> Result<Self, SnowError> {
        if !area_m2.is_finite() || area_m2 <= 0.0 {
            return Err(SnowError::InvalidParameter("area_m2"));
        }
        self.area_m2 = area_m2;
        Ok(self)
    }

    /// Builder: sets bare substrate albedo (`0.02..=0.95`).
    pub fn with_substrate_albedo(mut self, albedo: f64) -> Result<Self, SnowError> {
        self.substrate_albedo = check_range(albedo, 0.02, 0.95, "substrate_albedo")?;
        Ok(self)
    }

    /// Builder: seeds an initial snowpack layer (`depth_m` metres at
    /// `density_kg_m3` kg/m³).
    pub fn with_snow(mut self, depth_m: f64, density_kg_m3: f64) -> Result<Self, SnowError> {
        if !depth_m.is_finite() || depth_m < 0.0 {
            return Err(SnowError::InvalidParameter("depth_m"));
        }
        let rho = check_range(
            density_kg_m3,
            MIN_SNOW_DENSITY,
            MAX_COMPACTED_DENSITY,
            "density_kg_m3",
        )?;
        self.depth_m = depth_m;
        self.density_kg_m3 = rho;
        self.age_s = 0.0;
        self.temperature_c = 0.0;
        self.liquid_water_kg_m2 = 0.0;
        Ok(self)
    }

    /// Solid snow water equivalent (kg/m², numerically equal to mm of liquid
    /// water).
    #[inline]
    pub fn swe_kg_m2(&self) -> f64 {
        swe_mm(self.depth_m, self.density_kg_m3)
    }

    /// Visual coverage mask `0..=1` for shading snow blended onto the
    /// underlying material (reaches `1.0` at ~3 cm of snow depth).
    #[inline]
    pub fn coverage(&self) -> f64 {
        if self.depth_m <= 0.0 {
            0.0
        } else {
            (self.depth_m / 0.03).clamp(0.0, 1.0)
        }
    }

    /// Current broadband solar albedo of the snow on this element (`0.50..=0.85`).
    #[inline]
    pub fn albedo(&self) -> f64 {
        snow_albedo(self.age_s, self.liquid_water_kg_m2 > 0.0)
    }

    /// Clears all snow, frost and liquid water from this element.
    pub fn clear_snow(&mut self) {
        self.depth_m = 0.0;
        self.age_s = 0.0;
        self.temperature_c = 0.0;
        self.liquid_water_kg_m2 = 0.0;
        self.frost_kg_m2 = 0.0;
    }
}
