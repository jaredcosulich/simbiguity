//! Understory meadow and forest-floor grass wind-bend setup and instanced tuft
//! placement for [`crate::forest_scene::ForestScene`].

use std::vec::Vec;

use simbiguity_math::{float, Quat, Vec2, Vec3};
use simbiguity_plants::{Forest, GrassConfig, GrassField, WindField};
use simbiguity_render::{GrassLayer, InstanceTransform, Maps, Material, MeshId};

use crate::forest_terrain::hillside_height;
use crate::forest_textures::hash_unit;

/// Initializes a gently swaying wind-bend texel grid covering `extent`.
#[inline(never)]
pub(crate) fn init_grass_wind_bend(extent: [f64; 2], grid: (u32, u32)) -> Vec<u32> {
    let gcfg = GrassConfig {
        origin_xz: Vec2::new(0.0, 0.0),
        span_xz: Vec2::new(extent[0], extent[1]),
        cols: grid.0 as usize,
        rows: grid.1 as usize,
        ..GrassConfig::default()
    };
    let mut bend_texels: Vec<u32> = Vec::new();
    if let Ok(mut grass_field) = GrassField::new(gcfg) {
        let mut wind = WindField::new(0x62A5_5101);
        wind.set_wind(Vec2::new(3.2, 1.4), 1.6);
        for _ in 0..8 {
            wind.step(0.15);
            grass_field.step(0.15, &wind);
        }
        grass_field.pack_bend_rgba8(&mut bend_texels);
    } else {
        bend_texels.resize((grid.0 * grid.1) as usize, 0xFF00_8080);
    }
    bend_texels
}

/// Computes seasonal grass blade tint from day-of-year regime, local Beer–Lambert
/// `floor_light`, and per-tuft hue jitter `c_var`.
#[inline(never)]
fn grass_tuft_tint(is_autumn: bool, is_winter: bool, sun_f: f32, c_var: f32) -> [f32; 4] {
    const LUT: [[[f32; 5]; 3]; 3] = [
        // Winter
        [
            [0.36, 0.0, 0.08, 0.18, 0.55],
            [0.31, 0.0, 0.06, 0.16, 0.48],
            [0.18, 0.0, 0.04, 0.08, 0.30],
        ],
        // Autumn
        [
            [0.36, 0.14, 0.10, 0.18, 0.64],
            [0.32, 0.08, 0.06, 0.16, 0.52],
            [0.10, 0.0, 0.03, 0.04, 0.20],
        ],
        // Summer / Spring
        [
            [0.14, 0.11, 0.07, 0.06, 0.38],
            [0.30, 0.16, 0.08, 0.15, 0.60],
            [0.07, 0.04, 0.03, 0.03, 0.18],
        ],
    ];
    let row = if is_winter {
        &LUT[0]
    } else if is_autumn {
        &LUT[1]
    } else {
        &LUT[2]
    };
    let mut out = [1.0f32; 4];
    for c in 0..3 {
        let [b, ss, cs, lo, hi] = row[c];
        out[c] = (b + ss * sun_f + cs * c_var).max(lo).min(hi);
    }
    out
}

/// Builds the instanced wind-bent forest-floor & sunlit-meadow [`GrassLayer`],
/// denser in sunlit gaps while extending under tree margins for dappled shadows.
#[inline(never)]
#[allow(clippy::too_many_arguments)]
pub(crate) fn build_forest_grass_layer(
    forest: &Forest,
    grass_mesh: MeshId,
    extent: [f64; 2],
    hillside: bool,
    day_of_year: f64,
    grass_grid: (u32, u32),
    bend_texels: &[u32],
) -> GrassLayer {
    let (nx, nz) = forest.grid_dims();
    let grid = forest.floor_light_grid();
    let trees = forest.trees();
    let ex = extent[0];
    let ez = extent[1];
    let is_autumn = (250.0..=330.0).contains(&day_of_year);
    let is_winter = !(75.0..=330.0).contains(&day_of_year);
    let terrain_y = |x: f64, z: f64| {
        if hillside {
            hillside_height(x, z, extent)
        } else {
            0.0
        }
    };

    let cols = 72usize;
    let rows = 72usize;
    let mut transforms = Vec::with_capacity(cols * rows);
    let dx = (ex - 1.2).max(1.0) / cols as f64;
    let dz = (ez - 1.2).max(1.0) / rows as f64;

    for r in 0..rows {
        for c in 0..cols {
            let h = ((r as u32).wrapping_mul(73_856_093))
                ^ ((c as u32).wrapping_mul(19_349_663))
                ^ 0x62A5_7711;
            let x = (0.6 + (c as f64 + hash_unit(h)) * dx)
                .max(0.4)
                .min(ex - 0.4);
            let z = (0.6 + (r as f64 + hash_unit(h ^ 0xA5A5_1357)) * dz)
                .max(0.4)
                .min(ez - 0.4);

            let gx = ((x / ex.max(1.0)) * nx as f64).floor() as usize;
            let gz = ((z / ez.max(1.0)) * nz as f64).floor() as usize;
            let cell = gz.min(nz.saturating_sub(1)) * nx.max(1) + gx.min(nx.saturating_sub(1));
            let floor_light = grid.get(cell).copied().unwrap_or(1.0).clamp(0.0, 1.0);

            let keep_prob = (0.38 + 0.62 * float::sqrt(floor_light)).clamp(0.35, 1.0);
            if hash_unit(h ^ 0x3C6E_F372) > keep_prob {
                continue;
            }
            if trees.iter().any(|t| {
                let tx = t.position.x - x;
                let tz = t.position.z - z;
                let r_clear = (t.diameter_cm * 0.008 + 0.30).min(0.65);
                tx * tx + tz * tz < r_clear * r_clear
            }) {
                continue;
            }

            let gy = terrain_y(x, z);
            let copies = if floor_light > 0.42 { 2u32 } else { 1u32 };
            for copy in 0..copies {
                let hc = h ^ copy.wrapping_mul(0x9E37_79B9);
                let (px, pz, py) = if copy == 0 {
                    (x, z, gy)
                } else {
                    let px = (x + (hash_unit(hc ^ 0x1234_5678) - 0.5) * dx * 0.85)
                        .max(0.4)
                        .min(ex - 0.4);
                    let pz = (z + (hash_unit(hc ^ 0x8765_4321) - 0.5) * dz * 0.85)
                        .max(0.4)
                        .min(ez - 0.4);
                    (px, pz, terrain_y(px, pz))
                };
                let h_var = hash_unit(hc ^ 0x517C_C1B7);
                let season_h = if is_winter { 0.56 } else { 1.0 };
                let scale = (0.42 + 0.46 * floor_light + 0.28 * h_var) * season_h;
                let yaw = hash_unit(hc ^ 0x9E37_79B9) * core::f64::consts::TAU;
                let c_var = (hash_unit(hc ^ 0x243F_6A88) - 0.5) as f32;
                let tint = grass_tuft_tint(is_autumn, is_winter, floor_light as f32, c_var);
                transforms.push(InstanceTransform {
                    translation: Vec3::new(px, py, pz),
                    rotation: Quat::from_axis_angle(Vec3::Y, yaw),
                    scale,
                    tint,
                });
            }
        }
    }

    let sheen = if is_autumn || is_winter {
        [0.14, 0.11, 0.05]
    } else {
        [0.09, 0.14, 0.06]
    };
    GrassLayer {
        mesh: grass_mesh,
        material: Material::textured(Maps::NONE, 0.72, 0.0)
            .with_transmission_diffuse(0.42)
            .with_sheen(sheen, 0.76),
        origin_xz: [0.0, 0.0],
        span_xz: extent,
        max_bend: 0.72,
        thin_start: 28.0,
        grid_width: grass_grid.0,
        grid_height: grass_grid.1,
        bend_texels: bend_texels.to_vec(),
        transforms,
    }
}
