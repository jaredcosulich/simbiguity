//! Unified surface weather layer driven by simulation state: porosity-dependent
//! wetness, standing water puddles in height-map hollows with rain ripple
//! normals, snow settling on upward-facing slopes only, dust and grime by
//! exposure and ambient occlusion, and rain droplets/streaks on glass.
//!
//! Every formula here is mirrored line-for-line in `site/js/shaders/pbr.frag`,
//! `site/js/shaders/wgsl/pbr.wgsl`, `site/js/shaders/transmission.frag`, and
//! `site/js/shaders/wgsl/transmission.wgsl`. Like [`crate::rain`], the renderer
//! consumes plain SI simulation numbers from `simbiguity-weather` (rain rate,
//! time since rain, wind), `simbiguity-moisture` (porosity, capillary soak),
//! and `simbiguity-snow` (snow depth, albedo, crystal glint) without depending
//! on any simulation crate.

mod glass;
mod layer;
mod material;
mod puddle;
mod state;
#[cfg(test)]
mod tests;

use simbiguity_math::float::sqrt;
use simbiguity_math::Vec3;

pub use glass::glass_rain_normal;
pub(crate) use layer::apply_node_surface_weather;
pub use layer::{apply_surface_weather_to_material, evaluate_surface_weather, WeatheredSurface};
pub use material::{catalog_porosity, MaterialWeather};
pub use puddle::{puddle_coverage, puddle_hollow_height, puddle_ripple_normal, smoothstep};
pub use state::SurfaceWeather;

/// Refractive index of liquid water at 589 nm (used for standing puddles and
/// wet dielectric films).
pub const WATER_IOR: f64 = 1.333;

/// Normal-incidence Fresnel reflectance `((n - 1) / (n + 1))²` of liquid water.
pub const WATER_F0: f64 = 0.020_373_187_8;

/// Cosine of the 50° snow shedding angle (`cos(50°)`), matching
/// `simbiguity_snow::accumulate::CRITICAL_SLOPE_COS`. Slopes steeper than 50°
/// — including vertical walls (`n·up = 0`) and overhangs (`n·up < 0`) — retain
/// strictly zero snow.
pub const SNOW_CRITICAL_SLOPE_COS: f64 = 0.642_787_609_686_539_4;

/// Cosine of the 35° flat-retention angle (`cos(35°)`), above which slopes
/// retain 100% of falling snow.
pub const SNOW_FLAT_SLOPE_COS: f64 = 0.819_152_044_288_991_8;

/// Minimum `n·up` below which standing water runs off instead of pooling.
pub const PUDDLE_MIN_UP: f64 = 0.82;

/// `n·up` threshold above which horizontal surfaces hold full puddle depth.
pub const PUDDLE_FULL_UP: f64 = 0.96;

/// Perceptual roughness of calm standing puddle water (mirror-smooth).
pub const PUDDLE_ROUGHNESS: f64 = 0.015;

/// Characteristic drying time (seconds) of a surface water film on a sealed
/// non-porous surface after rainfall stops (~20 minutes).
pub const FILM_DRY_TAU_S: f64 = 1_200.0;

/// Characteristic drying time (seconds) of soaked internal pore moisture on a
/// porous surface after rainfall stops (~1.5 hours).
pub const PORE_DRY_TAU_S: f64 = 5_400.0;

/// Characteristic drainage and evaporation time (seconds) of standing street
/// puddles after rainfall stops (~1.5 hours).
pub const PUDDLE_DRY_TAU_S: f64 = 5_400.0;

/// Wet linear RGB albedo for a dry surface albedo `dry`, `wetness` (`0..=1`),
/// optical `porosity` (`0..=1`), and `metallic` (`0..=1`).
///
/// Water filling open pores traps light by internal reflection (Lekner & Dorf
/// 1988; Lagarde 2013):
/// - Sealed (`porosity = 0`) and metallic (`metallic = 1`) surfaces do not
///   darken.
/// - For any positive dry albedo and `wetness > 0`, higher porosity always
///   produces strictly darker albedo with slight chroma deepening.
pub fn wet_albedo(dry: [f64; 3], wetness: f64, porosity: f64, metallic: f64) -> [f64; 3] {
    let w = SurfaceWeather::clamp_unit(wetness);
    let p = SurfaceWeather::clamp_unit(porosity);
    let m = SurfaceWeather::clamp_unit(metallic);
    let wp = w * p * (1.0 - m);
    if wp <= 0.0 {
        return dry;
    }
    let scale = 1.0 - 0.65 * wp;
    let mut out = [0.0; 3];
    for i in 0..3 {
        let c = SurfaceWeather::clamp_unit(dry[i]);
        let sat = 1.0 + (SurfaceWeather::clamp_unit(c * 0.4 + 0.6) - 1.0) * (0.35 * wp);
        out[i] = SurfaceWeather::clamp_unit(c * scale * sat);
    }
    out
}

/// Fraction (`0..=1`) of snow retained on a surface with world-space `normal`.
///
/// Matches `simbiguity_snow::accumulate::slope_retention` exactly:
/// - Vertical walls (`n.y = 0`), overhangs (`n.y < 0`), and slopes steeper than
///   `50°` (`n.y <= cos(50°)`) return strictly `0.0`.
/// - Flat and gentle slopes (`≤ 35°`, `n.y >= cos(35°)`) return `1.0`.
pub fn snow_slope_retention(normal: Vec3) -> f64 {
    let len_sq = normal.x * normal.x + normal.y * normal.y + normal.z * normal.z;
    if len_sq <= 0.0 || !len_sq.is_finite() {
        return 0.0;
    }
    let ny = normal.y / sqrt(len_sq);
    if ny <= SNOW_CRITICAL_SLOPE_COS {
        return 0.0;
    }
    if ny >= SNOW_FLAT_SLOPE_COS {
        return 1.0;
    }
    SurfaceWeather::clamp_unit(
        (ny - SNOW_CRITICAL_SLOPE_COS) / (SNOW_FLAT_SLOPE_COS - SNOW_CRITICAL_SLOPE_COS),
    )
}
