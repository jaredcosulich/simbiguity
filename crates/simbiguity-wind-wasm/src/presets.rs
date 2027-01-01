//! Landscape presets, terrain heightfields, roughness maps, and camera poses
//! for the 3D wind field showcase.

use std::vec;
use std::vec::Vec;

use simbiguity_math::float::{cos, exp, sin};
use simbiguity_math::Vec3;
use simbiguity_render::OrbitCamera;
use simbiguity_wind::{SurfaceCover, WindError, WindField};

/// Horizontal grid width and depth (cells) for the interactive showcase.
pub const GRID_N: usize = 24;

/// Physical metres per simulation cell.
pub const CELL_SIZE_M: f64 = 20.0;

/// Physical horizontal span of the landscape (`GRID_N * CELL_SIZE_M = 480 m`).
pub const WORLD_SPAN_M: f64 = GRID_N as f64 * CELL_SIZE_M;

/// Render scale: metres per 3D scene unit (`1 render unit = 12 m`, so the 480 m
/// landscape spans `40 × 40` scene units centered at the origin).
pub const METRES_PER_UNIT: f64 = 12.0;

/// Vertical exaggeration factor applied when drawing the terrain and
/// streamlines so gentle hills and boundary-layer curvature read clearly.
pub const VERTICAL_EXAGGERATION: f64 = 1.65;

/// The four demonstration scenarios matching the feature plan.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SceneKind {
    /// Light wind, grass barely moving, smooth streamlines across a valley.
    CalmMorning,
    /// Gusty afternoon with visible Kaimal gust patches rolling across the meadow.
    GustyAfternoon,
    /// Strong wind over a ridge: accelerated at the crest, sheltered in the lee.
    WindOverRidge,
    /// Sharp meadow-to-forest roughness transition slowing near-surface wind.
    ForestEdge,
}

impl SceneKind {
    /// Converts a JS numeric scene code (`0..=3`) to [`SceneKind`].
    pub fn from_code(code: u32) -> Option<Self> {
        match code {
            0 => Some(SceneKind::CalmMorning),
            1 => Some(SceneKind::GustyAfternoon),
            2 => Some(SceneKind::WindOverRidge),
            3 => Some(SceneKind::ForestEdge),
            _ => None,
        }
    }

    /// URL slug matching `site/demos/wind/state.js`.
    pub const fn slug(self) -> &'static str {
        match self {
            SceneKind::CalmMorning => "calm",
            SceneKind::GustyAfternoon => "gusty",
            SceneKind::WindOverRidge => "ridge",
            SceneKind::ForestEdge => "forest",
        }
    }

    /// Default regional mean wind speed at 10 m above open ground (m/s).
    pub const fn default_speed_m_s(self) -> f64 {
        match self {
            SceneKind::CalmMorning => 3.0,
            SceneKind::GustyAfternoon => 10.5,
            SceneKind::WindOverRidge => 11.0,
            SceneKind::ForestEdge => 10.0,
        }
    }

    /// Default meteorological wind-from direction (degrees clockwise from North).
    pub const fn default_from_deg(self) -> f64 {
        match self {
            SceneKind::CalmMorning => 265.0,
            SceneKind::GustyAfternoon => 260.0,
            SceneKind::WindOverRidge => 270.0,
            SceneKind::ForestEdge => 270.0,
        }
    }

    /// Default open-terrain roughness length `z₀` (m).
    pub const fn default_roughness_m(self) -> f64 {
        match self {
            SceneKind::CalmMorning => SurfaceCover::ShortGrass.roughness_length_m(),
            SceneKind::GustyAfternoon => SurfaceCover::ShortGrass.roughness_length_m(),
            SceneKind::WindOverRidge => SurfaceCover::ShortGrass.roughness_length_m(),
            SceneKind::ForestEdge => SurfaceCover::Forest.roughness_length_m(),
        }
    }

    /// Default synthetic turbulence scale (`1.0` = neutral standard).
    pub const fn default_turbulence_scale(self) -> f64 {
        match self {
            SceneKind::CalmMorning => 0.45,
            SceneKind::GustyAfternoon => 1.30,
            SceneKind::WindOverRidge => 0.85,
            SceneKind::ForestEdge => 0.90,
        }
    }

    /// Deterministic RNG seed for this preset.
    pub const fn seed(self) -> u64 {
        match self {
            SceneKind::CalmMorning => 101,
            SceneKind::GustyAfternoon => 202,
            SceneKind::WindOverRidge => 303,
            SceneKind::ForestEdge => 404,
        }
    }
}

/// Generated landscape terrain and roughness grids for a preset.
pub(crate) struct PresetTerrain {
    pub heights: Vec<f64>,
    pub base_z0: Vec<f64>,
    /// Mask (`true` where forest trees are placed).
    pub is_forest: Vec<bool>,
}

/// Generates the heightfield and land-cover roughness map for `kind`.
pub(crate) fn build_preset_terrain(kind: SceneKind, roughness_override: f64) -> PresetTerrain {
    let n = GRID_N;
    let mut heights = vec![0.0; n * n];
    let mut base_z0 = vec![roughness_override.clamp(0.0002, 2.0); n * n];
    let mut is_forest = vec![false; n * n];
    let half = WORLD_SPAN_M * 0.5;

    for iz in 0..n {
        let z = (iz as f64 + 0.5) * CELL_SIZE_M - half;
        for ix in 0..n {
            let x = (ix as f64 + 0.5) * CELL_SIZE_M - half;
            let idx = iz * n + ix;
            match kind {
                SceneKind::CalmMorning | SceneKind::GustyAfternoon => {
                    // Broad meadow valley framed by gentle flanking slopes along ±Z.
                    let rim_z = (z / 170.0) * (z / 170.0);
                    let undulation = 3.5 * sin(x * 0.014) * cos(z * 0.015);
                    let knoll =
                        14.0 * exp(-((x - 75.0) * (x - 75.0) + (z + 65.0) * (z + 65.0)) / 9500.0);
                    heights[idx] = (14.0 * rim_z + undulation + knoll).max(0.0);
                    base_z0[idx] = roughness_override.clamp(0.0002, 2.0);
                }
                SceneKind::WindOverRidge => {
                    // Prominent N-S ridge (H = 52 m, L = 95 m) with subtle saddle variation.
                    let rx = x / 95.0;
                    let crest_profile = 52.0 / (1.0 + rx * rx);
                    let along = 0.85 + 0.15 * cos(z * 0.014);
                    heights[idx] = crest_profile * along;
                    base_z0[idx] = roughness_override.clamp(0.0002, 2.0);
                }
                SceneKind::ForestEdge => {
                    // Gentle rolling meadow on the upwind west half (x < 10 m) transitioning
                    // sharply into a dense forest stand on the downwind east half (x >= 10 m).
                    let gentle = 4.0 + 3.0 * sin(x * 0.012 + 0.4) * cos(z * 0.013);
                    let east_rise = if x > 10.0 {
                        7.0 * (1.0 - exp(-(x - 10.0) / 140.0))
                    } else {
                        0.0
                    };
                    heights[idx] = (gentle + east_rise).max(0.0);
                    if x >= 10.0 && z.abs() < 185.0 {
                        is_forest[idx] = true;
                        base_z0[idx] = roughness_override.clamp(0.05, 2.0);
                    } else {
                        base_z0[idx] = SurfaceCover::ShortGrass.roughness_length_m();
                    }
                }
            }
        }
    }

    PresetTerrain {
        heights,
        base_z0,
        is_forest,
    }
}

/// Constructs and solves the [`WindField`] for `kind` in a single
/// mass-consistent solve.
pub(crate) fn build_wind_field(
    kind: SceneKind,
    terrain: &PresetTerrain,
    speed_m_s: f64,
    from_deg: f64,
) -> Result<WindField, WindError> {
    let mut wf = WindField::with_layers_and_wind(
        GRID_N,
        GRID_N,
        12,
        240.0,
        &terrain.heights,
        CELL_SIZE_M,
        &terrain.base_z0,
        None,
        speed_m_s,
        from_deg,
        10.0,
        kind.seed(),
    )?;
    wf.set_turbulence_scale(kind.default_turbulence_scale())?;
    Ok(wf)
}

/// Default orbit camera framing for each preset.
pub(crate) fn preset_camera(kind: SceneKind) -> OrbitCamera {
    let (target, yaw, pitch, distance) = match kind {
        SceneKind::CalmMorning => (Vec3::new(0.0, 2.0, 0.0), 0.58, 0.44, 34.0),
        SceneKind::GustyAfternoon => (Vec3::new(0.0, 1.8, 0.5), 0.48, 0.48, 32.0),
        SceneKind::WindOverRidge => (Vec3::new(0.0, 4.2, 0.0), 0.35, 0.38, 36.0),
        SceneKind::ForestEdge => (Vec3::new(0.5, 2.4, 0.0), 0.52, 0.42, 34.0),
    };
    OrbitCamera {
        target,
        distance,
        yaw,
        pitch,
        ..OrbitCamera::default()
    }
}

/// Converts simulation world `(x, y, z)` metres into centered render-space units.
#[inline]
pub(crate) fn world_to_render(pos_m: Vec3) -> Vec3 {
    let half = WORLD_SPAN_M * 0.5;
    Vec3::new(
        (pos_m.x - half) / METRES_PER_UNIT,
        (pos_m.y * VERTICAL_EXAGGERATION) / METRES_PER_UNIT,
        (pos_m.z - half) / METRES_PER_UNIT,
    )
}

/// Converts centered render-space `(rx, rz)` back to simulation world `(x, z)` metres.
#[inline]
pub(crate) fn render_xz_to_world(rx: f64, rz: f64) -> (f64, f64) {
    let half = WORLD_SPAN_M * 0.5;
    (rx * METRES_PER_UNIT + half, rz * METRES_PER_UNIT + half)
}
