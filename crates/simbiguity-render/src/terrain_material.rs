//! Layered terrain materials driven by physical simulation fields (slope,
//! elevation, soil moisture, snow cover, flow accumulation and sediment).
//!
//! Packs eight natural ground materials into a `4 × 2` seamless texture atlas
//! (albedo + height, packed `Nxy + Roughness + AO`, and a tiled high-frequency
//! detail map) and computes per-texel splat weights and far-ground
//! colour/roughness summaries for toroidal clipmap streaming.

use simbiguity_math::float;

pub use crate::ground_layers::{
    eval_ground_layers, GroundFieldSample, GroundLayerWeights, TERRAIN_OVERLAY_BASALT,
    TERRAIN_OVERLAY_CHAR, TERRAIN_OVERLAY_ICE, TERRAIN_OVERLAY_NONE, TERRAIN_OVERLAY_TINT,
};
pub use crate::outdoor_ground::{
    apply_outdoor_atmosphere, attach_layered_ground, build_outdoor_sky_ibl, GroundField,
    GroundLayers,
};
pub use crate::terrain_atlas::bake_terrain_material_atlas;

/// Number of terrain material layers packed into the `4 × 2` atlas.
pub const TERRAIN_LAYER_COUNT: usize = 8;

/// Layer 0: meadow and valley grass.
pub const TERRAIN_LAYER_GRASS: usize = 0;
/// Layer 1: loamy earth and bare footpath soil.
pub const TERRAIN_LAYER_SOIL: usize = 1;
/// Layer 2: fractured cliff bedrock (granite / slate).
pub const TERRAIN_LAYER_ROCK: usize = 2;
/// Layer 3: angular talus scree and path gravel.
pub const TERRAIN_LAYER_SCREE: usize = 3;
/// Layer 4: alluvial riverbank sand and silt.
pub const TERRAIN_LAYER_SAND: usize = 4;
/// Layer 5: wind-packed alpine snow.
pub const TERRAIN_LAYER_SNOW: usize = 5;
/// Layer 6: rain-soaked wet valley mud and dark moss.
pub const TERRAIN_LAYER_WET_SOIL: usize = 6;
/// Layer 7: sun-baked dry alpine ridge crust and lichen.
pub const TERRAIN_LAYER_DRY_RIDGE: usize = 7;

/// Mean linear RGB base colour and perceptual roughness for each of the eight
/// terrain layers (used for far-distance colour/roughness maps and CPU path
/// tracing).
pub const TERRAIN_LAYER_LINEAR_COLOR: [[f32; 3]; TERRAIN_LAYER_COUNT] = [
    [0.066, 0.135, 0.036], // 0: grass (rich alpine meadow green)
    [0.132, 0.084, 0.044], // 1: soil (warm loamy earth)
    [0.155, 0.152, 0.146], // 2: rock (cool cliff granite / slate)
    [0.205, 0.194, 0.175], // 3: scree / gravel (natural grey-tan stone)
    [0.355, 0.278, 0.172], // 4: sand / alluvial silt
    [0.750, 0.805, 0.875], // 5: alpine snow
    [0.056, 0.058, 0.036], // 6: wet valley mud / dark moss
    [0.295, 0.242, 0.155], // 7: sun-baked dry ridge
];

/// Mean perceptual roughness for each terrain layer (`0` = glossy, `1` = matte).
pub const TERRAIN_LAYER_ROUGHNESS: [f32; TERRAIN_LAYER_COUNT] = [
    0.82, // 0: grass
    0.88, // 1: soil
    0.74, // 2: rock
    0.76, // 3: scree / gravel
    0.80, // 4: sand
    0.46, // 5: snow
    0.36, // 6: wet soil (damp rain-soaked loam; puddles drop to 0.12 in shader)
    0.89, // 7: dry ridge
];

/// Physical simulation fields sampled at one world-space terrain texel.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TerrainCellSample {
    /// Surface elevation above the valley datum, metres.
    pub elevation: f32,
    /// Surface slope `sin(tilt) = sqrt(1 - ny²)` (`0` = flat, `1` = vertical cliff).
    pub slope: f32,
    /// Soil surface moisture from `simbiguity-moisture`, `0..=1` (`0` = bone dry, `1` = saturated).
    pub moisture: f32,
    /// Snow cover fraction from `simbiguity-snow`, `0..=1`.
    pub snow: f32,
    /// Normalised hydrological flow accumulation from `simbiguity-terrain`, `0..=1`.
    pub flow: f32,
    /// Alluvial sediment / talus cover fraction from `simbiguity-terrain`, `0..=1`.
    pub sediment: f32,
    /// Compacted gravel/earth footpath mask, `0..=1`.
    pub path: f32,
    /// Optional geological bedrock strata hint (`0..=5`, or `255` for default).
    pub strata: u8,
}

impl Default for TerrainCellSample {
    fn default() -> TerrainCellSample {
        TerrainCellSample {
            elevation: 40.0,
            slope: 0.0,
            moisture: 0.45,
            snow: 0.0,
            flow: 0.0,
            sediment: 0.0,
            path: 0.0,
            strata: 255,
        }
    }
}

pub(crate) fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Computes normalised `[f32; 8]` material splat weights from physical terrain
/// simulation fields (`sum == 1.0`).
pub fn compute_terrain_splat_weights(sample: &TerrainCellSample) -> [f32; TERRAIN_LAYER_COUNT] {
    let slope = sample.slope.clamp(0.0, 1.0);
    let moisture = sample.moisture.clamp(0.0, 1.0);
    let snow = sample.snow.clamp(0.0, 1.0);
    let flow = sample.flow.clamp(0.0, 1.0);
    let sediment = sample.sediment.clamp(0.0, 1.0);
    let path = sample.path.clamp(0.0, 1.0);
    let elev = sample.elevation;

    let bedrock_boost = if sample.strata <= 3 { 0.35 } else { 0.0 };
    let rock = (smoothstep(0.42, 0.68, slope) + bedrock_boost * smoothstep(0.18, 0.48, slope))
        .clamp(0.0, 1.5);

    let scree_slope = smoothstep(0.24, 0.44, slope) * (1.0 - smoothstep(0.54, 0.74, slope));
    let scree_strata = if sample.strata == 5 { 0.40 } else { 0.0 };
    let scree = scree_slope * (0.48 + 0.52 * sediment) + path * 0.72 + scree_strata;

    let flat_bank = 1.0 - smoothstep(0.28, 0.54, slope);
    // Riverbank sand hugs genuine concentrated drainage channels rather than flooding whole valleys.
    let sand = smoothstep(0.42, 0.82, flow) * (0.60 + 0.40 * sediment) * flat_bank;

    let wet_soil =
        smoothstep(0.55, 0.82, moisture) * flat_bank * (1.0 - 0.70 * sand) * (1.0 - 0.55 * path);

    let dryness = 1.0 - smoothstep(0.14, 0.38, moisture);
    let ridge_elev = 0.50 + 0.50 * smoothstep(105.0, 175.0, elev);
    let dry_ridge =
        dryness * ridge_elev * (1.0 - smoothstep(0.44, 0.70, slope)) * (1.0 - 0.78 * path);

    let grass_moist = smoothstep(0.18, 0.38, moisture) * (1.0 - smoothstep(0.66, 0.88, moisture));
    let grass_slope = 1.0 - smoothstep(0.24, 0.48, slope);
    let grass_elev = 1.0 - smoothstep(168.0, 238.0, elev);
    let grass = grass_moist * grass_slope * grass_elev * (1.0 - 0.82 * path) * (1.0 - 0.78 * sand);

    let soil_mid = smoothstep(0.14, 0.34, slope) * (1.0 - smoothstep(0.44, 0.66, slope));
    let soil_strata = if sample.strata == 4 { 0.50 } else { 0.0 };
    let soil = (0.06 + 0.26 * soil_mid + 0.48 * path + soil_strata)
        * (1.0 - 0.74 * rock.min(1.0))
        * (1.0 - 0.55 * wet_soil);

    // Steep rock faces shed snow even in alpine temperatures.
    let snow_eff = snow * (1.0 - smoothstep(0.64, 0.88, slope));

    let mut w = [grass, soil, rock, scree, sand, 0.0, wet_soil, dry_ridge];
    let base_sum: f32 = w.iter().copied().sum();
    let keep = 1.0 - snow_eff;
    if base_sum > 1e-5 {
        let inv = keep / base_sum;
        for slot in &mut w {
            *slot *= inv;
        }
    } else {
        w[TERRAIN_LAYER_SOIL] = keep;
    }
    w[TERRAIN_LAYER_SNOW] = snow_eff;
    w
}

/// Index (`0..8`) of the highest-weight material layer for `sample`.
pub fn dominant_terrain_layer(sample: &TerrainCellSample) -> usize {
    let w = compute_terrain_splat_weights(sample);
    let mut best = 0usize;
    let mut best_w = w[0];
    for (i, &val) in w.iter().enumerate().skip(1) {
        if val > best_w {
            best = i;
            best_w = val;
        }
    }
    best
}

/// Height-based layer blending (CPU twin of the terrain shader): higher micro-
/// relief features (cobbles, exposed rock ridges) poke cleanly through softer
/// layers (grass, soil) instead of linearly fading across transitions.
pub fn height_blend_weights(
    weights: &[f32; TERRAIN_LAYER_COUNT],
    heights: &[f32; TERRAIN_LAYER_COUNT],
    depth: f32,
) -> [f32; TERRAIN_LAYER_COUNT] {
    let d = depth.max(1e-3);
    let mut scores = [0.0f32; TERRAIN_LAYER_COUNT];
    let mut max_score = -1.0f32;
    for i in 0..TERRAIN_LAYER_COUNT {
        if weights[i] > 1e-4 {
            let s = heights[i].clamp(0.0, 1.0) * 0.45 + weights[i];
            scores[i] = s;
            if s > max_score {
                max_score = s;
            }
        }
    }
    if max_score < 0.0 {
        return *weights;
    }
    let mut out = [0.0f32; TERRAIN_LAYER_COUNT];
    let mut sum = 0.0f32;
    for i in 0..TERRAIN_LAYER_COUNT {
        if weights[i] > 1e-4 {
            let b = (scores[i] - (max_score - d)).max(0.0);
            out[i] = b;
            sum += b;
        }
    }
    if sum > 1e-5 {
        let inv = 1.0 / sum;
        for v in &mut out {
            *v *= inv;
        }
    } else {
        return *weights;
    }
    out
}

/// Packs four normalised `0..=1` weights into one RGBA8 `u32` word
/// (`R | (G << 8) | (B << 16) | (A << 24)`).
pub fn pack_splat_rgba(w: [f32; 4]) -> u32 {
    let b = |v: f32| (float::floor(f64::from(v.clamp(0.0, 1.0)) * 255.0 + 0.5) as u32).min(255);
    b(w[0]) | (b(w[1]) << 8) | (b(w[2]) << 16) | (b(w[3]) << 24)
}

pub(crate) fn linear_to_srgb_u8(c: f32) -> u8 {
    let x = f64::from(c.clamp(0.0, 1.0));
    let s = if x <= 0.003_130_8 {
        12.92 * x
    } else {
        1.055 * float::powf(x, 1.0 / 2.4) - 0.055
    };
    (float::floor(s.clamp(0.0, 1.0) * 255.0 + 0.5) as u32).min(255) as u8
}

/// Evaluates the far-distance ground colour (linear RGB) and perceptual
/// roughness for `sample`, matching the GPU's far-colour band and CPU path
/// tracer surface response.
pub fn terrain_far_surface(sample: &TerrainCellSample) -> ([f32; 3], f32) {
    let w = compute_terrain_splat_weights(sample);
    let mut rgb = [0.0f32; 3];
    let mut rough = 0.0f32;
    for i in 0..TERRAIN_LAYER_COUNT {
        let wi = w[i];
        rgb[0] += TERRAIN_LAYER_LINEAR_COLOR[i][0] * wi;
        rgb[1] += TERRAIN_LAYER_LINEAR_COLOR[i][1] * wi;
        rgb[2] += TERRAIN_LAYER_LINEAR_COLOR[i][2] * wi;
        rough += TERRAIN_LAYER_ROUGHNESS[i] * wi;
    }
    // Slight wetness darkening + gloss boost across non-snow layers.
    let wet = sample.moisture.clamp(0.0, 1.0) * (1.0 - w[TERRAIN_LAYER_SNOW]);
    let darken = 1.0 - 0.22 * wet * wet;
    rgb = [rgb[0] * darken, rgb[1] * darken, rgb[2] * darken];
    rough = (rough * (1.0 - 0.30 * wet * wet)).clamp(0.18, 0.96);
    (rgb, rough)
}

/// Packs a linear RGB colour and perceptual roughness into one RGBA8 `u32`
/// word for Band 3 of the toroidal clipmap atlas.
pub fn pack_far_rgba(rgb: [f32; 3], rough: f32) -> u32 {
    let r = u32::from(linear_to_srgb_u8(rgb[0]));
    let g = u32::from(linear_to_srgb_u8(rgb[1]));
    let b = u32::from(linear_to_srgb_u8(rgb[2]));
    let a = (float::floor(f64::from(rough.clamp(0.0, 1.0)) * 255.0 + 0.5) as u32).min(255);
    r | (g << 8) | (b << 16) | (a << 24)
}

/// Packs far-distance sRGB colour (`R,G,B`) and perceptual roughness (`A`) into
/// one RGBA8 `u32` word for Band 3 of the toroidal clipmap atlas.
pub fn pack_far_ground_rgba(sample: &TerrainCellSample) -> u32 {
    let (rgb, rough) = terrain_far_surface(sample);
    pack_far_rgba(rgb, rough)
}

/// Returns the highest-weight layer index (`0..8`) from a pair of packed
/// RGBA8 splat words `(layers 0..4, layers 4..8)`.
#[cfg(any(test, feature = "trace-outdoor"))]
pub(crate) fn dominant_splat_layer(splat_a: u32, splat_b: u32) -> usize {
    let bytes = [
        (splat_a & 0xFF) as u8,
        ((splat_a >> 8) & 0xFF) as u8,
        ((splat_a >> 16) & 0xFF) as u8,
        ((splat_a >> 24) & 0xFF) as u8,
        (splat_b & 0xFF) as u8,
        ((splat_b >> 8) & 0xFF) as u8,
        ((splat_b >> 16) & 0xFF) as u8,
        ((splat_b >> 24) & 0xFF) as u8,
    ];
    let mut best = 0usize;
    let mut best_v = bytes[0];
    for (i, &v) in bytes.iter().enumerate().skip(1) {
        if v > best_v {
            best = i;
            best_v = v;
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Required acceptance test (`terrain_layers_follow_slope_and_moisture == 0`):
    /// verifies zero layer-selection mismatches across a hand-built physical
    /// fixture spanning cliff rock, wet valley soil, dry upland ridge, alpine
    /// snow, steep snow-shedding cliff, lush meadow grass, riverbank sand, and
    /// gravel footpath.
    #[test]
    fn terrain_layers_follow_slope_and_moisture() {
        let cases: [(&str, TerrainCellSample, usize); 8] = [
            (
                "steep cliff face",
                TerrainCellSample {
                    elevation: 110.0,
                    slope: 0.85,
                    moisture: 0.25,
                    ..TerrainCellSample::default()
                },
                TERRAIN_LAYER_ROCK,
            ),
            (
                "rain-soaked wet valley floor",
                TerrainCellSample {
                    elevation: 28.0,
                    slope: 0.05,
                    moisture: 0.94,
                    ..TerrainCellSample::default()
                },
                TERRAIN_LAYER_WET_SOIL,
            ),
            (
                "sun-baked dry upland ridge",
                TerrainCellSample {
                    elevation: 165.0,
                    slope: 0.12,
                    moisture: 0.08,
                    ..TerrainCellSample::default()
                },
                TERRAIN_LAYER_DRY_RIDGE,
            ),
            (
                "gentle alpine snowfield",
                TerrainCellSample {
                    elevation: 260.0,
                    slope: 0.10,
                    moisture: 0.40,
                    snow: 0.92,
                    ..TerrainCellSample::default()
                },
                TERRAIN_LAYER_SNOW,
            ),
            (
                "steep alpine cliff sheds snow to rock",
                TerrainCellSample {
                    elevation: 270.0,
                    slope: 0.90,
                    moisture: 0.30,
                    snow: 0.95,
                    ..TerrainCellSample::default()
                },
                TERRAIN_LAYER_ROCK,
            ),
            (
                "moderate moist valley meadow",
                TerrainCellSample {
                    elevation: 55.0,
                    slope: 0.08,
                    moisture: 0.50,
                    ..TerrainCellSample::default()
                },
                TERRAIN_LAYER_GRASS,
            ),
            (
                "concentrated alluvial riverbank",
                TerrainCellSample {
                    elevation: 32.0,
                    slope: 0.06,
                    moisture: 0.72,
                    flow: 0.95,
                    sediment: 0.85,
                    ..TerrainCellSample::default()
                },
                TERRAIN_LAYER_SAND,
            ),
            (
                "compacted gravel footpath",
                TerrainCellSample {
                    elevation: 58.0,
                    slope: 0.08,
                    moisture: 0.45,
                    path: 1.0,
                    ..TerrainCellSample::default()
                },
                TERRAIN_LAYER_SCREE,
            ),
        ];

        let mut mismatches = 0usize;
        for (label, sample, expected) in cases {
            let weights = compute_terrain_splat_weights(&sample);
            let sum: f32 = weights.iter().copied().sum();
            assert!(
                (sum - 1.0).abs() < 1e-4,
                "{label}: splat weights must sum to 1.0, got {sum}"
            );
            let got = dominant_terrain_layer(&sample);
            if got != expected {
                mismatches += 1;
            }
            assert_eq!(
                got, expected,
                "{label}: expected layer {expected}, got {got}"
            );
        }
        assert_eq!(mismatches, 0);
    }

    /// Height-based layer blending lets higher relief (cobbles/rock) dominate
    /// equal-weight transitions instead of washing out linearly.
    #[test]
    fn height_blend_weights_favors_higher_relief_and_normalizes() {
        let mut w = [0.0f32; TERRAIN_LAYER_COUNT];
        w[TERRAIN_LAYER_GRASS] = 0.5;
        w[TERRAIN_LAYER_SCREE] = 0.5;
        let mut h = [0.0f32; TERRAIN_LAYER_COUNT];
        h[TERRAIN_LAYER_GRASS] = 0.25;
        h[TERRAIN_LAYER_SCREE] = 0.95;

        let blended = height_blend_weights(&w, &h, 0.18);
        let sum: f32 = blended.iter().copied().sum();
        assert!((sum - 1.0).abs() < 1e-5);
        assert!(blended[TERRAIN_LAYER_SCREE] > 0.9);
        assert!(blended[TERRAIN_LAYER_GRASS] < 0.1);

        // Zero weights fall back without NaN.
        let zeros = [0.0f32; TERRAIN_LAYER_COUNT];
        assert_eq!(height_blend_weights(&zeros, &h, 0.2), zeros);
    }

    /// Packing splat words and far-ground RGBA encodes wet darkening, glossier
    /// wet soil, and round-trips dominant layer identification cleanly.
    #[test]
    fn pack_splat_and_far_surface_reflect_wetness_and_dominant_layer() {
        let dry = TerrainCellSample {
            elevation: 165.0,
            slope: 0.10,
            moisture: 0.08,
            ..TerrainCellSample::default()
        };
        let wet = TerrainCellSample {
            elevation: 28.0,
            slope: 0.04,
            moisture: 0.95,
            ..TerrainCellSample::default()
        };
        let (dry_rgb, dry_rough) = terrain_far_surface(&dry);
        let (wet_rgb, wet_rough) = terrain_far_surface(&wet);
        assert!(wet_rough < dry_rough - 0.35);
        assert!(wet_rgb[0] < dry_rgb[0]);

        let w = compute_terrain_splat_weights(&wet);
        let sa = pack_splat_rgba([w[0], w[1], w[2], w[3]]);
        let sb = pack_splat_rgba([w[4], w[5], w[6], w[7]]);
        assert_eq!(dominant_splat_layer(sa, sb), TERRAIN_LAYER_WET_SOIL);

        let far_wet = pack_far_ground_rgba(&wet);
        let far_dry = pack_far_ground_rgba(&dry);
        let alpha_wet = (far_wet >> 24) & 0xFF;
        let alpha_dry = (far_dry >> 24) & 0xFF;
        assert!(alpha_wet < alpha_dry);

        let packed_direct = pack_far_rgba([0.5, 0.25, 0.125], 0.4);
        let pr = packed_direct & 0xFF;
        let pg = (packed_direct >> 8) & 0xFF;
        let pb = (packed_direct >> 16) & 0xFF;
        let pa = (packed_direct >> 24) & 0xFF;
        assert!(pr > pg && pg > pb);
        assert!((pa as i32 - 102).abs() <= 1);
    }
}
