//! Curated geomorphological landscape presets (`Plateau`, `Mesa`, `LakeBasin`,
//! `StormSlope`).

use alloc::vec;

use simbiguity_core::Rng;
use simbiguity_math::float;

use crate::error::TerrainError;
use crate::layers::{Layers, RockKind, RockLayer};
use crate::noise;
use crate::pipe::StormParams;
use crate::state::{EvolutionMode, LandscapeParams, LandscapePreset};
use crate::LandscapeSim;

/// Builds one of the four curated [`LandscapePreset`] scenarios on a square
/// `size × size` grid.
pub(crate) fn build_preset(
    preset: LandscapePreset,
    size: usize,
    seed: u64,
) -> Result<LandscapeSim, TerrainError> {
    match preset {
        LandscapePreset::Plateau => build_plateau(size, seed),
        LandscapePreset::Mesa => build_mesa(size, seed),
        LandscapePreset::LakeBasin => build_lake_basin(size, seed),
        LandscapePreset::StormSlope => build_storm_slope(size, seed),
    }
}

fn build_plateau(size: usize, seed: u64) -> Result<LandscapeSim, TerrainError> {
    // 4 km × 4 km plateau (`cell_size = 4000 / (size - 1)`).
    let cell_size = 4_000.0 / (size.saturating_sub(1).max(2) as f64);
    let mut params = LandscapeParams::default();
    params.stream_power.uplift_rate = 1.4e-4;
    params.stream_power.erodibility_scale = 3.2;
    params.diffusivity = 0.03;

    let mut heights = vec![0.0; size * size];
    let wf = (size - 1) as f64;
    let mut rng = Rng::new(seed ^ 0x51A7_E001);
    for y in 0..size {
        for x in 0..size {
            let i = y * size + x;
            if x == 0 || y == 0 || x + 1 == size || y + 1 == size {
                heights[i] = 0.0;
            } else {
                let u = x as f64 / wf;
                let v = y as f64 / wf;
                // Gentle dome tilt toward the southern/outer edges so rivers
                // immediately drain across the whole plateau and carve deep
                // dendritic branching valleys over 1 Myr.
                let dx = (u - 0.5) * 2.0;
                let dy = (v - 0.45) * 2.0;
                let dome = (1.0 - 0.35 * (dx * dx + dy * dy)).clamp(0.2, 1.0);
                let edge = u.min(1.0 - u).min(v).min(1.0 - v);
                let ramp = (edge * 8.0).min(1.0);
                let n = noise::fbm_2d(u * 6.0, v * 6.0, 4, seed);
                let jitter = rng.range(-1.2, 1.2);
                heights[i] = (185.0 * dome + 34.0 * n + jitter) * ramp;
            }
        }
    }
    LandscapeSim::from_heights(
        size,
        size,
        cell_size,
        heights,
        Layers::sedimentary_stack(),
        params,
        seed,
    )
}

fn build_mesa(size: usize, seed: u64) -> Result<LandscapeSim, TerrainError> {
    // Hard granite caprock (> 155 m, K = 1.5e-6) over very soft soil/shale
    // (110..155 m) and sandstone (45..110 m). Breached fracture corridors carve
    // deep wide canyons while flat granite mesa tables stand tall between them.
    let cell_size = 4_000.0 / (size.saturating_sub(1).max(2) as f64);
    let mut params = LandscapeParams::default();
    params.stream_power.uplift_rate = 0.0;
    params.stream_power.erodibility_scale = 0.45;
    params.diffusivity = 0.01;
    params.talus_iterations = 2;

    let strata = vec![
        RockLayer::from_catalog(RockKind::Slate, 35.0),
        RockLayer::from_catalog(RockKind::Sandstone, 115.0),
        RockLayer::from_catalog(RockKind::Soil, 160.0),
        RockLayer::from_catalog(RockKind::Granite, f64::INFINITY),
    ];
    let layers = Layers::new(strata)?;

    let mut heights = vec![0.0; size * size];
    let wf = (size - 1) as f64;
    let mut rng = Rng::new(seed ^ 0x4E5A_C0DE);
    for y in 0..size {
        for x in 0..size {
            let i = y * size + x;
            if x == 0 || y == 0 || x + 1 == size || y + 1 == size {
                heights[i] = 0.0;
            } else {
                let u = x as f64 / wf;
                let v = y as f64 / wf;
                let edge = u.min(1.0 - u).min(v).min(1.0 - v);
                let ramp = (edge * 9.0).min(1.0);
                // Two crossing fault valleys dipping just below the 160 m
                // granite cap so water undercuts the soft soil/sandstone and
                // isolates flat-topped granite mesas.
                let d_main = (u - 0.50) + 0.16 * float::sin(v * 5.0);
                let d_branch = (v - 0.48) - 0.14 * float::sin(u * 4.5);
                let main_cut = float::exp(-(d_main * d_main) / 0.012);
                let branch_cut = float::exp(-(d_branch * d_branch) / 0.010);
                let breach = (main_cut + 0.85 * branch_cut).min(1.0);
                let n = noise::fbm_2d(u * 4.5, v * 4.5, 3, seed);
                let plateau_h = 225.0 + 10.0 * (n - 0.5) + rng.range(-0.3, 0.3);
                let h = (plateau_h - 82.0 * breach) * ramp;
                heights[i] = h.max(0.0);
            }
        }
    }
    LandscapeSim::from_heights(size, size, cell_size, heights, layers, params, seed)
}

fn build_lake_basin(size: usize, seed: u64) -> Result<LandscapeSim, TerrainError> {
    // High granite-rimmed basin (rim ~ 220 m, bowl floor ~ 75 m) with a lower
    // southern spillway saddle (~ 162 m) so a deep turquoise alpine lake fills
    // the crater, overflows the notch, and cuts a winding outlet canyon.
    let cell_size = 4_000.0 / (size.saturating_sub(1).max(2) as f64);
    let mut params = LandscapeParams::default();
    params.stream_power.uplift_rate = 0.0;
    params.stream_power.erodibility_scale = 0.75;
    params.diffusivity = 0.025;

    let strata = vec![
        RockLayer::from_catalog(RockKind::Slate, 55.0),
        RockLayer::from_catalog(RockKind::Sandstone, 120.0),
        RockLayer::from_catalog(RockKind::Limestone, 175.0),
        RockLayer::from_catalog(RockKind::Granite, f64::INFINITY),
    ];
    let layers = Layers::new(strata)?;

    let mut heights = vec![0.0; size * size];
    let wf = (size - 1) as f64;
    for y in 0..size {
        for x in 0..size {
            let i = y * size + x;
            if x == 0 || y == 0 || x + 1 == size || y + 1 == size {
                heights[i] = 0.0;
            } else {
                let u = (x as f64 / wf) * 2.0 - 1.0;
                let v = (y as f64 / wf) * 2.0 - 1.0;
                let r = float::sqrt(u * u + v * v);
                let edge = (1.0 - float::abs(u)).min(1.0 - float::abs(v));
                let outer_ramp = (edge * 5.0).min(1.0);

                // Steep volcanic/tectonic caldera ring around a deep bowl.
                let rim = 165.0 * float::exp(-((r - 0.52) * (r - 0.52)) / 0.032);
                let bowl = 68.0 + 70.0 * (1.0 - float::exp(-(r * r) / 0.11));
                // Lower spillway saddle toward +v (south / foreground).
                let notch_x = u - 0.04;
                let notch_y = v - 0.52;
                let notch =
                    64.0 * float::exp(-(notch_x * notch_x / 0.018 + notch_y * notch_y / 0.055));
                let n = noise::fbm_2d((u + 1.0) * 4.0, (v + 1.0) * 4.0, 4, seed);
                let h = (bowl + rim - notch + 24.0 * (n - 0.5)).max(8.0) * outer_ramp;
                heights[i] = h;
            }
        }
    }
    LandscapeSim::from_heights(size, size, cell_size, heights, layers, params, seed)
}

fn build_storm_slope(size: usize, seed: u64) -> Result<LandscapeSim, TerrainError> {
    // Bare tilted hillside ridge (400 m wide) sloping down toward the
    // foreground and smoothly down to all edges so shallow-water virtual pipes
    // carve sharp branching gullies and alluvial fans without edge artifacts.
    let cell_size = 400.0 / (size.saturating_sub(1).max(2) as f64);
    let mut params = LandscapeParams {
        mode: EvolutionMode::Storm,
        storm: StormParams {
            rain_rate: 0.010,
            pipe_area: 1.2,
            sediment_capacity: 0.16,
            erosion_rate: 0.42,
            deposition_rate: 0.30,
            evaporation_rate: 0.016,
            min_slope_sin: 0.012,
        },
        ..LandscapeParams::default()
    };
    params.stream_power.uplift_rate = 0.0;

    let mut heights = vec![0.0; size * size];
    let wf = (size - 1) as f64;
    let mut rng = Rng::new(seed ^ 0x5708_4100);
    for y in 0..size {
        for x in 0..size {
            let i = y * size + x;
            let u = x as f64 / wf;
            let v = y as f64 / wf;
            let side_fade = float::sin(u * core::f64::consts::PI);
            let back_fade = float::sin(v * core::f64::consts::PI * 0.88 + 0.12);
            let ridge = 115.0 * (1.0 - 0.82 * v) * (0.20 + 0.80 * side_fade) * back_fade;
            let n = noise::fbm_2d(u * 8.0, v * 8.0, 4, seed);
            let micro = rng.range(-0.6, 0.6);
            let edge = u.min(1.0 - u).min(v).min(1.0 - v);
            let edge_ramp = (edge * 12.0).min(1.0);
            heights[i] = 4.0 + (ridge + 14.0 * (n - 0.5) + micro).max(0.0) * edge_ramp;
        }
    }
    LandscapeSim::from_heights(
        size,
        size,
        cell_size,
        heights,
        Layers::uniform(RockKind::Sandstone),
        params,
        seed,
    )
}
