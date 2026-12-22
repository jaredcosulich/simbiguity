//! Simulation-field material evaluation for layered outdoor terrain.
//!
//! Maps physical simulation fields (snow depth, burned fraction, wetness,
//! lava temperature/thickness, glacier ice thickness/firn, sand cover) onto
//! 8-layer clipmap splat weights, far-ground albedo/roughness, black-body
//! emission, and Band 0 shader overlay codes (`251..=254`).

use simbiguity_colour::blackbody_rgb;
use simbiguity_math::float;

use crate::terrain_material::{
    compute_terrain_splat_weights, smoothstep, TerrainCellSample, TERRAIN_LAYER_COUNT,
    TERRAIN_LAYER_GRASS, TERRAIN_LAYER_LINEAR_COLOR, TERRAIN_LAYER_ROCK, TERRAIN_LAYER_ROUGHNESS,
    TERRAIN_LAYER_SAND, TERRAIN_LAYER_SCREE, TERRAIN_LAYER_SNOW, TERRAIN_LAYER_SOIL,
    TERRAIN_LAYER_WET_SOIL,
};

/// Default terrain surface overlay code (`layer_code = 255`): standard 8-layer
/// landscape materials with no simulation-field tint override.
pub const TERRAIN_OVERLAY_NONE: u8 = 255;
/// Char and ash surface overlay (`layer_code = 254`): Band 0 `B` encodes
/// `char_weight` (`0..=255` → `0..=1`), darkening vegetation and soil into
/// matte charcoal and mottled ash while preserving triplanar relief.
pub const TERRAIN_OVERLAY_CHAR: u8 = 254;
/// Glacial blue-ice surface overlay (`layer_code = 253`): Band 0 `B` encodes
/// `blue_ice_weight` (`0..=255` → `0..=1`), shifting ablation zones from snow
/// and rock into glossy crevassed alpine ice.
pub const TERRAIN_OVERLAY_ICE: u8 = 253;
/// Cooled volcanic basalt / scoria overlay (`layer_code = 252`): Band 0 `B`
/// encodes `basalt_weight` (`0..=255` → `0..=1`), darkening rock and scree
/// into craggy black volcanic basalt.
pub const TERRAIN_OVERLAY_BASALT: u8 = 252;
/// General far-colour albedo/roughness blend (`layer_code = 251`): Band 0 `B`
/// encodes blend strength (`0..=255` → `0..=1`), tinting the layered PBR
/// surface toward Band 3's colour and roughness while keeping full triplanar
/// normals, parallax, geological strata, and micro-detail relief.
pub const TERRAIN_OVERLAY_TINT: u8 = 251;

#[inline]
fn quantize_overlay(v: f32) -> u8 {
    (float::floor(f64::from(v.clamp(0.0, 1.0)) * 255.0 + 0.5) as u32).min(255) as u8
}

/// Physical simulation fields at a single terrain cell consumed by
/// [`eval_ground_layers`] and [`crate::GroundLayers`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GroundFieldSample {
    /// Physical elevation in metres (drives treeline and alpine ridge rules).
    pub elevation: f32,
    /// Surface slope `sin(tilt) = sqrt(1 - ny²)` in `0..=1`.
    pub slope: f32,
    /// Ambient soil moisture in `0..=1`.
    pub moisture: f32,
    /// Snowpack depth in metres (`>= 0`); drives snow weight monotonically.
    pub snow_depth_m: f32,
    /// Burned fraction in `0..=1`; drives char and ash weight monotonically.
    pub burned_fraction: f32,
    /// Surface wetness in `0..=1`; darkens soil and lowers roughness.
    pub wetness: f32,
    /// Lava temperature in Kelvin (`> 750 K` emits black-body radiation over basalt).
    pub lava_temperature_k: f32,
    /// Lava thickness in metres (`> 0` coats ground in dark cooled basalt).
    pub lava_thickness_m: f32,
    /// Ambient volcanic basalt fraction in `0..=1` (dark scoria flanks).
    pub basalt_cover: f32,
    /// Glacier ice thickness in metres (`>= 0`); splits into blue ice vs firn.
    pub ice_thickness_m: f32,
    /// Firn / accumulation snow fraction on glacier ice (`0` = blue ice, `1` = firn).
    pub firn_fraction: f32,
    /// Aeolian or coastal sand cover fraction (`0..=1`).
    pub sand_cover: f32,
    /// Hydrological flow accumulation (`0..=1`).
    pub flow: f32,
    /// Alluvial sediment / gravel cover (`0..=1`).
    pub sediment: f32,
    /// Footpath / cleared mineral-earth firebreak mask (`0..=1`).
    pub path: f32,
    /// Optional linear RGB albedo tint override `(rgb, blend_strength)` for
    /// specialised biomes (such as orbital Earth land or glacier moraines).
    pub custom_tint: Option<([f32; 3], f32)>,
    /// Optional perceptual roughness paired with `custom_tint`.
    pub custom_roughness: Option<f32>,
    /// Geological bedrock strata hint (`0..=5`, or `TERRAIN_OVERLAY_NONE`).
    pub strata: u8,
}

impl Default for GroundFieldSample {
    fn default() -> GroundFieldSample {
        GroundFieldSample {
            elevation: 40.0,
            slope: 0.0,
            moisture: 0.45,
            snow_depth_m: 0.0,
            burned_fraction: 0.0,
            wetness: 0.0,
            lava_temperature_k: 295.0,
            lava_thickness_m: 0.0,
            basalt_cover: 0.0,
            ice_thickness_m: 0.0,
            firn_fraction: 0.0,
            sand_cover: 0.0,
            flow: 0.0,
            sediment: 0.0,
            path: 0.0,
            custom_tint: None,
            custom_roughness: None,
            strata: TERRAIN_OVERLAY_NONE,
        }
    }
}

/// Output of [`eval_ground_layers`]: 8-layer clipmap splat weights, individual
/// simulation-field material weights, black-body lava emission, far-ground
/// albedo/roughness, and Band 0 overlay encoding.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GroundLayerWeights {
    /// Normalised 8-layer clipmap atlas splat weights (`sum == 1.0`).
    pub splat: [f32; TERRAIN_LAYER_COUNT],
    /// Snow layer weight (`== splat[TERRAIN_LAYER_SNOW]`), monotonic in `snow_depth_m`.
    pub snow_weight: f32,
    /// Char and ash weight (`0..=1`), monotonic in `burned_fraction`.
    pub char_weight: f32,
    /// Effective surface wetness (`0..=1`), monotonic in `wetness`.
    pub wetness_weight: f32,
    /// Cooled dark volcanic basalt weight (`0..=1`).
    pub basalt_weight: f32,
    /// Black-body linear RGB emission from `lava_temperature_k` (`[0; 3]` below 750 K).
    pub lava_emission: [f32; 3],
    /// Blue glacial ablation ice weight (`0..=1`).
    pub blue_ice_weight: f32,
    /// Bright alpine firn / accumulation snow weight (`0..=1`).
    pub firn_weight: f32,
    /// Far-ground linear RGB albedo (incorporating char, basalt, ice, wetness, tint).
    pub far_color: [f32; 3],
    /// Far-ground perceptual roughness (`0.14..=0.96`).
    pub far_roughness: f32,
    /// Band 0 `(overlay_value, overlay_mode)` pair consumed by `pbr.frag`.
    pub overlay_surface: (u8, u8),
}

fn apply_field_splat_adjustments(
    splat: &mut [f32; TERRAIN_LAYER_COUNT],
    slope: f32,
    sand_cover: f32,
    basalt_weight: f32,
    char_weight: f32,
    wetness_weight: f32,
) {
    let sand_c = sand_cover.clamp(0.0, 1.0);
    if sand_c > 1e-4 {
        let non_snow = (1.0 - splat[TERRAIN_LAYER_SNOW]).max(0.0);
        let keep = 1.0 - sand_c;
        for (i, slot) in splat.iter_mut().enumerate() {
            if i != TERRAIN_LAYER_SNOW {
                *slot *= keep;
            }
        }
        splat[TERRAIN_LAYER_SAND] += non_snow * sand_c;
    }

    if basalt_weight > 1e-4 {
        let non_snow = (1.0 - splat[TERRAIN_LAYER_SNOW]).max(0.0);
        let shift = basalt_weight * 0.78;
        let keep = 1.0 - shift;
        for (i, slot) in splat.iter_mut().enumerate() {
            if i != TERRAIN_LAYER_SNOW {
                *slot *= keep;
            }
        }
        splat[TERRAIN_LAYER_ROCK] += non_snow * shift * 0.65;
        splat[TERRAIN_LAYER_SCREE] += non_snow * shift * 0.35;
    }

    if char_weight > 1e-4 {
        let moved = splat[TERRAIN_LAYER_GRASS] * char_weight;
        splat[TERRAIN_LAYER_GRASS] -= moved;
        splat[TERRAIN_LAYER_SOIL] += moved * 0.65;
        splat[TERRAIN_LAYER_SCREE] += moved * 0.35;
    }

    if wetness_weight > 0.05 {
        let flat = 1.0 - smoothstep(0.35, 0.72, slope);
        let boost = wetness_weight * flat * 0.65;
        let non_snow = (1.0 - splat[TERRAIN_LAYER_SNOW]).max(0.0);
        let keep = 1.0 - boost;
        for (i, slot) in splat.iter_mut().enumerate() {
            if i != TERRAIN_LAYER_SNOW {
                *slot *= keep;
            }
        }
        splat[TERRAIN_LAYER_WET_SOIL] += non_snow * boost;
    }
}

#[allow(clippy::too_many_arguments)]
fn eval_far_surface_and_overlay(
    splat: &[f32; TERRAIN_LAYER_COUNT],
    sample: &GroundFieldSample,
    strata: u8,
    eff_moisture: f32,
    wetness_weight: f32,
    basalt_weight: f32,
    blue_ice_weight: f32,
    char_weight: f32,
) -> ([f32; 3], f32, (u8, u8)) {
    let snow_weight = splat[TERRAIN_LAYER_SNOW];
    let mut rgb = [0.0f32; 3];
    let mut rough = 0.0f32;
    for i in 0..TERRAIN_LAYER_COUNT {
        let wi = splat[i];
        rgb[0] += TERRAIN_LAYER_LINEAR_COLOR[i][0] * wi;
        rgb[1] += TERRAIN_LAYER_LINEAR_COLOR[i][1] * wi;
        rgb[2] += TERRAIN_LAYER_LINEAR_COLOR[i][2] * wi;
        rough += TERRAIN_LAYER_ROUGHNESS[i] * wi;
    }

    let wet = eff_moisture * (1.0 - snow_weight);
    let darken = 1.0 - (0.22 * wet * wet + 0.20 * wetness_weight * (1.0 - snow_weight));
    rgb = [rgb[0] * darken, rgb[1] * darken, rgb[2] * darken];
    rough = (rough * (1.0 - 0.30 * wet * wet - 0.35 * wetness_weight * (1.0 - snow_weight)))
        .clamp(0.14, 0.96);

    if basalt_weight > 1e-4 {
        let bas = [0.030f32, 0.030, 0.034];
        for c in 0..3 {
            rgb[c] = rgb[c] * (1.0 - basalt_weight) + bas[c] * basalt_weight;
        }
        rough = rough * (1.0 - basalt_weight * 0.75) + 0.84 * (basalt_weight * 0.75);
    }

    if blue_ice_weight > 1e-4 {
        let ice = [0.12f32, 0.36, 0.62];
        for c in 0..3 {
            rgb[c] = rgb[c] * (1.0 - blue_ice_weight) + ice[c] * blue_ice_weight;
        }
        rough = rough * (1.0 - blue_ice_weight * 0.82) + 0.26 * (blue_ice_weight * 0.82);
    }

    if char_weight > 1e-4 {
        let char_col = [0.026f32, 0.024, 0.023];
        for c in 0..3 {
            rgb[c] = rgb[c] * (1.0 - char_weight) + char_col[c] * char_weight;
        }
        rough = rough * (1.0 - char_weight * 0.85) + 0.94 * (char_weight * 0.85);
    }

    let mut overlay_surface = (0u8, strata);
    if char_weight > 0.02 {
        overlay_surface = (quantize_overlay(char_weight), TERRAIN_OVERLAY_CHAR);
    } else if blue_ice_weight > 0.04 {
        overlay_surface = (quantize_overlay(blue_ice_weight), TERRAIN_OVERLAY_ICE);
    } else if basalt_weight > 0.04 {
        overlay_surface = (quantize_overlay(basalt_weight), TERRAIN_OVERLAY_BASALT);
    } else if let Some((tint_rgb, strength)) = sample.custom_tint {
        let k = strength.clamp(0.0, 1.0);
        if k > 0.02 {
            for c in 0..3 {
                rgb[c] = rgb[c] * (1.0 - k) + tint_rgb[c].clamp(0.0, 1.0) * k;
            }
            if let Some(tr) = sample.custom_roughness {
                rough = rough * (1.0 - k * 0.75) + tr.clamp(0.14, 0.96) * (k * 0.75);
            }
            overlay_surface = (quantize_overlay(k), TERRAIN_OVERLAY_TINT);
        }
    }

    (rgb, rough.clamp(0.14, 0.96), overlay_surface)
}

/// Evaluates layered outdoor ground material weights and surface overlays from
/// physical simulation fields.
///
/// Documented layer mapping rules:
/// - **Snow depth** (`snow_depth_m`, metres): maps strictly monotonically to
///   `snow_weight = (d / (d + 0.35)) * cliff_retention` on `TERRAIN_LAYER_SNOW`.
/// - **Burned fraction** (`burned_fraction`, `0..=1`): maps strictly monotonically
///   to `char_weight`, shifting vegetation toward mineral soil/scree and encoding
///   `TERRAIN_OVERLAY_CHAR` so the shader renders matte charcoal and ash.
/// - **Wetness** (`wetness`, `0..=1`): raises `TERRAIN_LAYER_WET_SOIL`, darkens
///   porous soil/rock albedo, and drops roughness toward glossy wet soil.
/// - **Lava temperature & thickness**: coats terrain in cooled dark basalt
///   (`TERRAIN_OVERLAY_BASALT`) and computes `simbiguity-colour` black-body
///   emission above `750 K`.
/// - **Ice thickness & firn fraction**: splits glacier cover into bright alpine
///   firn (`TERRAIN_LAYER_SNOW`) above the ELA and glossy crevassed blue ice
///   (`TERRAIN_OVERLAY_ICE`) in the ablation zone.
pub fn eval_ground_layers(sample: &GroundFieldSample) -> GroundLayerWeights {
    let slope = sample.slope.clamp(0.0, 1.0);
    let wetness_weight = sample.wetness.clamp(0.0, 1.0);
    let char_weight = sample.burned_fraction.clamp(0.0, 1.0);
    let snow_d = sample.snow_depth_m.max(0.0);
    let snow_from_depth = if snow_d > 0.0 {
        snow_d / (snow_d + 0.35)
    } else {
        0.0
    };

    let ice_d = sample.ice_thickness_m.max(0.0);
    let ice_cover = if ice_d > 0.2 {
        ((ice_d - 0.2) / (ice_d + 11.8)).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let firn_f = sample.firn_fraction.clamp(0.0, 1.0);
    let firn_weight = ice_cover * firn_f;
    let blue_ice_weight = ice_cover * (1.0 - firn_f);

    let lava_h = sample.lava_thickness_m.max(0.0);
    let lava_basalt = if lava_h > 0.005 {
        (lava_h / (lava_h + 0.12)).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let basalt_weight = sample.basalt_cover.clamp(0.0, 1.0).max(lava_basalt);

    let lava_emission = if sample.lava_temperature_k > 750.0 {
        let t = f64::from(sample.lava_temperature_k.min(1800.0));
        let bb = blackbody_rgb(t);
        let norm = ((t - 750.0) / 800.0).clamp(0.0, 1.0);
        let lum = float::powf(norm, 1.35);
        [
            (bb[0] * lum) as f32,
            (bb[1] * lum) as f32,
            (bb[2] * lum) as f32,
        ]
    } else {
        [0.0; 3]
    };

    let eff_moisture = sample.moisture.clamp(0.0, 1.0).max(wetness_weight);
    let strata = if sample.strata <= 5 {
        sample.strata
    } else {
        TERRAIN_OVERLAY_NONE
    };
    let base_sample = TerrainCellSample {
        elevation: sample.elevation,
        slope,
        moisture: eff_moisture,
        snow: snow_from_depth.max(firn_weight),
        flow: sample.flow.clamp(0.0, 1.0),
        sediment: sample.sediment.clamp(0.0, 1.0),
        path: sample.path.clamp(0.0, 1.0),
        strata,
    };
    let mut splat = compute_terrain_splat_weights(&base_sample);
    apply_field_splat_adjustments(
        &mut splat,
        slope,
        sample.sand_cover,
        basalt_weight,
        char_weight,
        wetness_weight,
    );

    let snow_weight = splat[TERRAIN_LAYER_SNOW];
    let (far_color, far_roughness, overlay_surface) = eval_far_surface_and_overlay(
        &splat,
        sample,
        strata,
        eff_moisture,
        wetness_weight,
        basalt_weight,
        blue_ice_weight,
        char_weight,
    );

    GroundLayerWeights {
        splat,
        snow_weight,
        char_weight,
        wetness_weight,
        basalt_weight,
        lava_emission,
        blue_ice_weight,
        firn_weight,
        far_color,
        far_roughness,
        overlay_surface,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Required acceptance test (`ground_layers_snow_weight_follows_depth == 0`):
    /// verifies zero monotonicity violations as snow depth increases from bare
    /// ground to deep alpine snowpack across gentle and moderate slopes, and
    /// confirms steep cliffs still shed snow.
    #[test]
    fn ground_layers_snow_weight_follows_depth() {
        let depths = [0.0f32, 0.05, 0.15, 0.35, 0.75, 1.5, 3.0, 6.0];
        let mut violations = 0usize;
        for slope in [0.05f32, 0.25, 0.50] {
            let mut prev = -1.0f32;
            for &d in &depths {
                let res = eval_ground_layers(&GroundFieldSample {
                    elevation: 180.0,
                    slope,
                    snow_depth_m: d,
                    ..GroundFieldSample::default()
                });
                let sum: f32 = res.splat.iter().copied().sum();
                if (sum - 1.0).abs() > 1e-4 {
                    violations += 1;
                }
                if (res.snow_weight - res.splat[TERRAIN_LAYER_SNOW]).abs() > 1e-6 {
                    violations += 1;
                }
                if d == 0.0 && res.snow_weight != 0.0 {
                    violations += 1;
                }
                if res.snow_weight <= prev && d > 0.0 {
                    violations += 1;
                }
                prev = res.snow_weight;
            }
            if prev < 0.85 {
                violations += 1;
            }
        }
        // Vertical cliff sheds deep snowpack.
        let cliff = eval_ground_layers(&GroundFieldSample {
            elevation: 260.0,
            slope: 0.95,
            snow_depth_m: 3.0,
            ..GroundFieldSample::default()
        });
        if cliff.snow_weight > 0.05 {
            violations += 1;
        }
        assert_eq!(violations, 0);
    }

    /// Required acceptance test (`ground_layers_char_weight_follows_burn == 0`):
    /// verifies zero monotonicity violations as burned fraction sweeps from 0
    /// to 1, confirming char weight increases, grass shifts to mineral soil,
    /// far albedo darkens, and `TERRAIN_OVERLAY_CHAR` is encoded.
    #[test]
    fn ground_layers_char_weight_follows_burn() {
        let burns = [0.0f32, 0.1, 0.25, 0.5, 0.75, 1.0];
        let mut violations = 0usize;
        let mut prev_char = -1.0f32;
        let mut prev_luma = f32::INFINITY;
        for &b in &burns {
            let res = eval_ground_layers(&GroundFieldSample {
                elevation: 55.0,
                slope: 0.08,
                moisture: 0.45,
                burned_fraction: b,
                ..GroundFieldSample::default()
            });
            let sum: f32 = res.splat.iter().copied().sum();
            if (sum - 1.0).abs() > 1e-4 {
                violations += 1;
            }
            if b == 0.0 && res.char_weight != 0.0 {
                violations += 1;
            }
            if b > 0.0 && res.char_weight <= prev_char {
                violations += 1;
            }
            if b > 0.05 && res.overlay_surface.1 != TERRAIN_OVERLAY_CHAR {
                violations += 1;
            }
            let luma =
                0.2126 * res.far_color[0] + 0.7152 * res.far_color[1] + 0.0722 * res.far_color[2];
            if b > 0.0 && luma > prev_luma + 1e-5 {
                violations += 1;
            }
            prev_char = res.char_weight;
            prev_luma = luma;
        }
        assert_eq!(violations, 0);
    }

    /// Verifies wetness, volcanic lava emission + basalt crust, glacier blue
    /// ice vs firn split, aeolian sand cover, and custom orbital biome tint.
    #[test]
    fn eval_ground_layers_maps_wetness_lava_glacier_sand_and_tint() {
        let dry = eval_ground_layers(&GroundFieldSample {
            moisture: 0.2,
            wetness: 0.0,
            ..GroundFieldSample::default()
        });
        let wet = eval_ground_layers(&GroundFieldSample {
            moisture: 0.2,
            wetness: 0.9,
            ..GroundFieldSample::default()
        });
        assert!(wet.far_roughness < dry.far_roughness - 0.25);
        assert!(wet.splat[TERRAIN_LAYER_WET_SOIL] > dry.splat[TERRAIN_LAYER_WET_SOIL]);

        let hot_lava = eval_ground_layers(&GroundFieldSample {
            lava_temperature_k: 1350.0,
            lava_thickness_m: 1.2,
            ..GroundFieldSample::default()
        });
        assert!(hot_lava.basalt_weight > 0.8);
        assert!(hot_lava.lava_emission[0] > 0.1);
        assert_eq!(hot_lava.overlay_surface.1, TERRAIN_OVERLAY_BASALT);

        let blue_ice = eval_ground_layers(&GroundFieldSample {
            ice_thickness_m: 120.0,
            firn_fraction: 0.05,
            ..GroundFieldSample::default()
        });
        assert!(blue_ice.blue_ice_weight > 0.8);
        assert_eq!(blue_ice.overlay_surface.1, TERRAIN_OVERLAY_ICE);
        assert!(blue_ice.far_roughness < 0.45);

        let firn = eval_ground_layers(&GroundFieldSample {
            ice_thickness_m: 40.0,
            firn_fraction: 0.95,
            ..GroundFieldSample::default()
        });
        assert!(firn.firn_weight > 0.7);
        assert!(firn.snow_weight > 0.7);

        let sand = eval_ground_layers(&GroundFieldSample {
            sand_cover: 0.95,
            ..GroundFieldSample::default()
        });
        assert!(sand.splat[TERRAIN_LAYER_SAND] > 0.9);

        let tinted = eval_ground_layers(&GroundFieldSample {
            custom_tint: Some(([0.08, 0.24, 0.10], 0.85)),
            custom_roughness: Some(0.72),
            ..GroundFieldSample::default()
        });
        assert_eq!(tinted.overlay_surface.1, TERRAIN_OVERLAY_TINT);
        assert!(tinted.far_color[1] > tinted.far_color[0]);
    }
}
