//! Scenario presets, camera modes, and `simbiguity-weather` thermodynamic
//! coupling for the 3D Hurricanes showcase.

use simbiguity_hurricanes::{StormConfig, StormEnvironment};
use simbiguity_math::Vec2;
use simbiguity_weather::{
    latent_heat_vapourisation, saturation_mixing_ratio, saturation_vapour_pressure, Sounding,
};

/// Coastline x-coordinate in physical metres (land lies at `x >= COAST_X_PHYS_M`).
pub const COAST_X_PHYS_M: f64 = 160_000.0;

/// Coastal town / storm-surge gauge location in physical metres (placed on the
/// right-front quadrant of an eastward-approaching Northern Hemisphere storm).
pub const TOWN_POS_PHYS_M: Vec2 = Vec2::new(COAST_X_PHYS_M, 42_000.0);

/// Default sea-surface temperature (`°C`) for the Caribbean Category 4 storm.
pub const DEFAULT_SST_C: f64 = 29.0;

/// Specific heat capacity of dry air at constant pressure `c_p` (`J / (kg·K)`).
const CP_DRY_AIR: f64 = 1004.0;

/// Preset scenarios matching the Hurricanes showcase.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum PresetKind {
    /// Category 4 hurricane over a 29 °C Caribbean sea seen from orbit.
    Orbit = 0,
    /// Camera inside the calm eye looking up at the sunlit stadium eyewall.
    Eye = 1,
    /// Warm 31 °C sea-surface temperature deepening toward potential intensity.
    SstWarm = 2,
    /// Storm steered ashore across the eastern coastline with coastal surge.
    Landfall = 3,
    /// Southern Hemisphere (`-20°`) storm spinning clockwise.
    Southern = 4,
    /// Equator (`0°`) where `f = 0` prevents cyclonic spin-up.
    Equator = 5,
}

impl PresetKind {
    /// Decodes a numeric preset code from the C-ABI.
    pub fn from_code(code: u32) -> Option<Self> {
        match code {
            0 => Some(Self::Orbit),
            1 => Some(Self::Eye),
            2 => Some(Self::SstWarm),
            3 => Some(Self::Landfall),
            4 => Some(Self::Southern),
            5 => Some(Self::Equator),
            _ => None,
        }
    }

    /// URL slug identifier for this preset.
    pub const fn slug(self) -> &'static str {
        match self {
            Self::Orbit => "orbit",
            Self::Eye => "eye",
            Self::SstWarm => "sst-warm",
            Self::Landfall => "landfall",
            Self::Southern => "southern",
            Self::Equator => "equator",
        }
    }

    /// Default camera mode associated with this preset.
    pub const fn default_camera_mode(self) -> CameraMode {
        match self {
            Self::Eye => CameraMode::Eye,
            _ => CameraMode::Orbit,
        }
    }
}

/// Active camera viewpoint in the 3D hurricane showcase.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum CameraMode {
    /// Orbital view overlooking the spiral rainbands, eye, sunlit ocean, and coast.
    Orbit = 0,
    /// Inside the calm eye (~3 km equivalent altitude) looking up the eyewall stadium.
    Eye = 1,
}

impl CameraMode {
    /// Decodes a numeric camera mode code from the C-ABI.
    pub fn from_code(code: u32) -> Option<Self> {
        match code {
            0 => Some(Self::Orbit),
            1 => Some(Self::Eye),
            _ => None,
        }
    }

    /// Plain string name for JSON readouts.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Orbit => "orbit",
            Self::Eye => "eye",
        }
    }
}

/// Tropopause outflow temperature (`°C`) queried from
/// `simbiguity_weather::Sounding::hot_humid_thunderhead()` at `14 km`.
pub fn default_tropopause_outflow_c() -> f64 {
    let sounding = Sounding::hot_humid_thunderhead();
    sounding.temperature_at(14_000.0)
}

/// Computes the air–sea enthalpy disequilibrium `k*_s − k` (`J/kg`) for Emanuel
/// potential intensity using `simbiguity-weather`'s Clausius–Clapeyron moist
/// thermodynamics (`saturation_vapour_pressure`, `saturation_mixing_ratio`,
/// `latent_heat_vapourisation`).
///
/// Models a tropical marine boundary layer `0.8 °C` cooler than SST at `88%`
/// relative humidity and `1000 hPa` reference sea-level pressure so `26 °C`
/// supports Category 3 (~56 m/s), `29 °C` supports Category 4 (~62 m/s), and
/// `31 °C` with a cold outflow reaches Category 5 (~70+ m/s).
pub fn enthalpy_disequilibrium(sst_c: f64, surface_pressure_hpa: f64) -> f64 {
    let p_hpa = surface_pressure_hpa.clamp(880.0, 1020.0);
    let _es_sea = saturation_vapour_pressure(sst_c);
    let q_star_sea = saturation_mixing_ratio(sst_c, p_hpa);
    let t_air_c = sst_c - 0.8;
    let q_air = 0.88 * saturation_mixing_ratio(t_air_c, p_hpa);
    let lv = latent_heat_vapourisation(sst_c);
    let sensible = CP_DRY_AIR * (sst_c - t_air_c);
    let latent = lv * (q_star_sea - q_air).max(0.0);
    (sensible + latent).max(0.0)
}

/// Builds initial `(StormConfig, StormEnvironment, sst_c, outflow_c, seed)`
/// for a given [`PresetKind`].
pub fn build_preset_params(kind: PresetKind) -> (StormConfig, StormEnvironment, f64, f64, u64) {
    let outflow_c = default_tropopause_outflow_c();
    let (sst_c, lat_deg, initial_vmax, center_m, steering, over_land) = match kind {
        PresetKind::Orbit => (
            DEFAULT_SST_C,
            20.0,
            63.0, // Category 4
            Vec2::new(-55_000.0, 0.0),
            Vec2::new(4.5, 0.5),
            false,
        ),
        PresetKind::Eye => (
            DEFAULT_SST_C,
            20.0,
            64.0,
            Vec2::new(-55_000.0, 0.0),
            Vec2::new(4.5, 0.5),
            false,
        ),
        PresetKind::SstWarm => (
            31.0,
            20.0,
            52.0, // Starts Cat 3 and intensifies toward higher 31 °C PI
            Vec2::new(-75_000.0, 0.0),
            Vec2::new(4.0, 0.0),
            false,
        ),
        PresetKind::Landfall => (
            DEFAULT_SST_C,
            20.0,
            63.0,
            Vec2::new(72_000.0, 2_000.0), // Approaches coast at x = 160 km so right-front hits town
            Vec2::new(7.0, 0.2),
            false,
        ),
        PresetKind::Southern => (
            DEFAULT_SST_C,
            -20.0,
            62.0,
            Vec2::new(-55_000.0, 0.0),
            Vec2::new(4.5, -0.5),
            false,
        ),
        PresetKind::Equator => (
            DEFAULT_SST_C,
            0.0,
            10.0, // Weak disturbance that refuses to spin up at f = 0
            Vec2::new(-40_000.0, 0.0),
            Vec2::new(4.0, 0.0),
            false,
        ),
    };

    let config = StormConfig {
        grid_width: 96,
        grid_height: 96,
        domain_size_m: 800_000.0,
        center_m,
        lat_deg,
        initial_vmax_m_s: initial_vmax,
        rmax_m: 42_000.0,
        holland_b: 1.5,
        ambient_pressure_hpa: 1010.0,
        ck_over_cd: 0.9,
        intensification_tau_h: 24.0,
        band_pitch_deg: 18.0,
        shelf_width_m: 100_000.0,
        shelf_depth_m: 20.0,
        coast_inward_normal: Vec2::new(1.0, 0.0),
    };

    let dk = enthalpy_disequilibrium(sst_c, 1000.0);
    let env = StormEnvironment {
        sst_k: sst_c + 273.15,
        outflow_k: outflow_c + 273.15,
        enthalpy_disequilibrium_j_kg: dk,
        steering_m_s: steering,
        over_land,
    };

    (config, env, sst_c, outflow_c, 2026_0829)
}
