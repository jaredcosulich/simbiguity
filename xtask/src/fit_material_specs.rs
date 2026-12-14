//! Target specifications, parameter search bounds, starting points and
//! generator parameter builders for `xtask fit-material`.

use simbiguity_texture::cloth::{cloth_with, ClothParams};
use simbiguity_texture::metal::{brass_with, BrassParams, BRASS, OXIDE, VERDIGRIS};
use simbiguity_texture::plaster::{plaster_with, PlasterParams, LIME};
use simbiguity_texture::wallpaper::{damask_with, WallpaperParams, PRINT};
use simbiguity_texture::wood::{
    floorboards_with, wood_with, FloorboardParams, Species, WoodParams,
};
use simbiguity_texture::MaterialMaps;

#[derive(Clone, Copy)]
pub(crate) enum Family {
    Wood(Species),
    Plaster,
    Wallpaper,
    Cloth {
        tile_metres: f64,
        base_roughness: f64,
        threads_lo: u32,
        threads_hi: u32,
        gap_lo: f64,
        gap_hi: f64,
    },
    AgedBrass,
    PineFloorboards,
}

pub(crate) struct TargetSpec {
    pub(crate) id: &'static str,
    pub(crate) preset_expr: &'static str,
    pub(crate) const_name: &'static str,
    pub(crate) catalog_material: Option<&'static str>,
    pub(crate) fallback_albedo: [f64; 3],
    pub(crate) enforce_mean_albedo: bool,
    pub(crate) asset_id: &'static str,
    pub(crate) licence: &'static str,
    pub(crate) fit_seed: u64,
    pub(crate) family: Family,
}

pub(crate) const TARGETS: &[TargetSpec] = &[
    TargetSpec {
        id: "walnut",
        preset_expr: "Preset::Walnut",
        const_name: "WALNUT_PARAMS",
        catalog_material: Some("walnut"),
        fallback_albedo: [0.16, 0.09, 0.05],
        enforce_mean_albedo: true,
        asset_id: "black_walnut_veneer_01",
        licence: "CC0-1.0",
        fit_seed: 1,
        family: Family::Wood(Species::WALNUT),
    },
    TargetSpec {
        id: "oak",
        preset_expr: "Preset::Oak",
        const_name: "OAK_PARAMS",
        catalog_material: Some("oak"),
        fallback_albedo: [0.42, 0.26, 0.13],
        enforce_mean_albedo: true,
        asset_id: "oak_veneer_01",
        licence: "CC0-1.0",
        fit_seed: 1,
        family: Family::Wood(Species::OAK),
    },
    TargetSpec {
        id: "lime-plaster",
        preset_expr: "Preset::Plaster",
        const_name: "PLASTER_PARAMS",
        catalog_material: Some("lime-plaster"),
        fallback_albedo: LIME,
        enforce_mean_albedo: true,
        asset_id: "plastered_wall_02",
        licence: "CC0-1.0",
        fit_seed: 1,
        family: Family::Plaster,
    },
    TargetSpec {
        id: "damask-wallpaper",
        preset_expr: "Preset::Damask",
        const_name: "DAMASK_PARAMS",
        catalog_material: None,
        fallback_albedo: [0.145, 0.150, 0.070],
        enforce_mean_albedo: false,
        asset_id: "floral_jacquard",
        licence: "CC0-1.0",
        fit_seed: 1,
        family: Family::Wallpaper,
    },
    TargetSpec {
        id: "linen",
        preset_expr: "Preset::Linen",
        const_name: "LINEN_PARAMS",
        catalog_material: Some("linen"),
        fallback_albedo: [0.72, 0.68, 0.58],
        enforce_mean_albedo: true,
        asset_id: "rough_linen",
        licence: "CC0-1.0",
        fit_seed: 1,
        family: Family::Cloth {
            tile_metres: 0.08,
            base_roughness: 0.90,
            threads_lo: 16,
            threads_hi: 40,
            gap_lo: 0.25,
            gap_hi: 0.80,
        },
    },
    TargetSpec {
        id: "wool",
        preset_expr: "Preset::Wool",
        const_name: "WOOL_PARAMS",
        catalog_material: Some("wool-carpet"),
        fallback_albedo: [0.30, 0.10, 0.08],
        enforce_mean_albedo: true,
        asset_id: "caban",
        licence: "CC0-1.0",
        fit_seed: 1,
        family: Family::Cloth {
            tile_metres: 0.10,
            base_roughness: 0.96,
            threads_lo: 12,
            threads_hi: 36,
            gap_lo: 0.10,
            gap_hi: 0.55,
        },
    },
    TargetSpec {
        id: "aged-brass",
        preset_expr: "Preset::TarnishedBrass",
        const_name: "AGED_BRASS_PARAMS",
        catalog_material: Some("brass"),
        fallback_albedo: BRASS,
        enforce_mean_albedo: false,
        asset_id: "metal_plate_02",
        licence: "CC0-1.0",
        fit_seed: 1,
        family: Family::AgedBrass,
    },
    TargetSpec {
        id: "pine-floorboards",
        preset_expr: "Preset::PineFloorboards",
        const_name: "PINE_FLOORBOARDS_PARAMS",
        catalog_material: Some("pine"),
        fallback_albedo: [0.60, 0.42, 0.22],
        enforce_mean_albedo: true,
        asset_id: "wood_floor_worn",
        licence: "CC0-1.0",
        fit_seed: 1,
        family: Family::PineFloorboards,
    },
    TargetSpec {
        id: "canvas",
        preset_expr: "Preset::Canvas",
        const_name: "CANVAS_PARAMS",
        catalog_material: Some("primed-canvas"),
        fallback_albedo: [0.88, 0.85, 0.80],
        enforce_mean_albedo: true,
        asset_id: "hessian_380",
        licence: "CC0-1.0",
        fit_seed: 1,
        family: Family::Cloth {
            tile_metres: 0.06,
            base_roughness: 0.85,
            threads_lo: 20,
            threads_hi: 44,
            gap_lo: 0.08,
            gap_hi: 0.50,
        },
    },
];

#[derive(Clone)]
pub(crate) enum FittedParams {
    Wood(WoodParams),
    Plaster(PlasterParams),
    Wallpaper(WallpaperParams),
    Cloth(ClothParams),
    Brass(BrassParams),
    Floorboards(FloorboardParams),
}

pub(crate) struct Bounds {
    pub(crate) lo: f64,
    pub(crate) hi: f64,
}

pub(crate) fn resolve_target_albedo(spec: &TargetSpec) -> [f64; 3] {
    if let Some(id) = spec.catalog_material {
        if let Ok(mat) = simbiguity_materials::find(id) {
            if let Some(look) = mat.look {
                return look.albedo.value;
            }
        }
    }
    spec.fallback_albedo
}

pub(crate) fn family_bounds(family: Family) -> Vec<Bounds> {
    match family {
        Family::Wood(_) => vec![
            Bounds { lo: 0.25, hi: 0.95 }, // latewood_ratio (contrast)
            Bounds { lo: 4.0, hi: 30.0 },  // rings
            Bounds { lo: 0.1, hi: 2.4 },   // wander
            Bounds { lo: 0.0, hi: 1.0 },   // pores
            Bounds { lo: 0.0, hi: 0.85 },  // ray_flecks
            Bounds { lo: 0.02, hi: 0.50 }, // streak_amp
            Bounds { lo: 0.0, hi: 0.55 },  // mid_grain
            Bounds { lo: 0.0, hi: 0.65 },  // fine_grain
            Bounds { lo: 0.0, hi: 0.65 },  // broad_tone
            Bounds { lo: 0.1, hi: 2.2 },   // roughness_spread
            Bounds { lo: 0.2, hi: 6.0 },   // height_scale
        ],
        Family::Plaster => vec![
            Bounds { lo: 2.0, hi: 10.0 }, // trowel_freq
            Bounds { lo: 0.1, hi: 0.9 },  // trowel_warp
            Bounds { lo: 0.0, hi: 0.35 }, // trowel_color
            Bounds {
                lo: 0.0005,
                hi: 0.02,
            }, // trowel_height
            Bounds { lo: 6.0, hi: 28.0 }, // mid_freq
            Bounds { lo: 0.0, hi: 0.35 }, // mid_color
            Bounds { lo: 24.0, hi: 96.0 }, // sand_freq
            Bounds { lo: 0.0, hi: 0.35 }, // sand_color
            Bounds {
                lo: 0.0001,
                hi: 0.005,
            }, // sand_height
            Bounds { lo: 0.0, hi: 0.30 }, // tone_amp
            Bounds { lo: 0.0, hi: 0.50 }, // crack_amp
            Bounds { lo: 0.01, hi: 0.22 }, // roughness_spread
        ],
        Family::Wallpaper => vec![
            Bounds { lo: 0.01, hi: 0.55 }, // fibre_amp
            Bounds { lo: 0.0, hi: 0.50 },  // age_amp
            Bounds { lo: 0.0, hi: 0.60 },  // mottle_amp
            Bounds { lo: 0.01, hi: 0.25 }, // roughness_spread
            Bounds {
                lo: 0.0001,
                hi: 0.003,
            }, // relief_height
            Bounds {
                lo: 0.00001,
                hi: 0.001,
            }, // paper_height
            Bounds { lo: 0.15, hi: 1.0 },  // print_contrast
            Bounds { lo: 0.0, hi: 2.0 },   // motif_repeat index (0->1, 1->3, 2->5)
        ],
        Family::Cloth {
            threads_lo,
            threads_hi,
            gap_lo,
            gap_hi,
            ..
        } => vec![
            Bounds {
                lo: f64::from(threads_lo),
                hi: f64::from(threads_hi),
            }, // threads
            Bounds { lo: 0.01, hi: 0.45 }, // slub
            Bounds { lo: 0.0, hi: 0.65 },  // hairiness
            Bounds { lo: 0.0, hi: 0.95 },  // warp_bias
            Bounds { lo: 0.01, hi: 0.45 }, // weave_contrast
            Bounds {
                lo: gap_lo,
                hi: gap_hi,
            }, // gap_depth
            Bounds { lo: 0.0, hi: 0.35 },  // broad_mottle
            Bounds { lo: 0.02, hi: 0.45 }, // twist_amp
            Bounds { lo: 0.01, hi: 0.22 }, // roughness_spread
            Bounds { lo: 0.55, hi: 3.5 },  // height_scale
        ],
        Family::AgedBrass => vec![
            Bounds { lo: 0.12, hi: 0.85 }, // patina_spread
            Bounds { lo: 2.0, hi: 14.0 },  // patina_freq
            Bounds { lo: 0.01, hi: 0.25 }, // brushed_amp
            Bounds { lo: 0.0, hi: 0.45 },  // fine_pitting
            Bounds { lo: 0.02, hi: 0.25 }, // roughness_spread
            Bounds { lo: 0.2, hi: 5.0 },   // height_scale
            Bounds { lo: 0.15, hi: 0.60 }, // oxide_roughness
            Bounds { lo: 0.20, hi: 1.0 },  // oxide_strength
        ],
        Family::PineFloorboards => vec![
            Bounds { lo: 0.35, hi: 0.92 }, // latewood_ratio
            Bounds { lo: 4.0, hi: 14.0 },  // rings
            Bounds { lo: 0.2, hi: 1.8 },   // wander
            Bounds { lo: 0.02, hi: 0.40 }, // streak_amp
            Bounds { lo: 0.0, hi: 0.50 },  // mid_grain
            Bounds { lo: 0.0, hi: 0.50 },  // fine_grain
            Bounds { lo: 0.0, hi: 0.45 },  // broad_tone
            Bounds { lo: 0.04, hi: 0.40 }, // board_tint_spread
            Bounds { lo: 0.05, hi: 0.70 }, // wear_amp
            Bounds { lo: 0.0, hi: 0.40 },  // scuff_amp
            Bounds { lo: 0.2, hi: 2.2 },   // roughness_spread
            Bounds { lo: 0.2, hi: 5.0 },   // height_scale
            Bounds { lo: 4.0, hi: 10.0 },  // board_rows
        ],
    }
}

pub(crate) fn family_starts(family: Family) -> Vec<Vec<f64>> {
    match family {
        Family::Wood(sp) => {
            let ratio = (sp.latewood[0] / sp.earlywood[0].max(1e-6)).clamp(0.3, 0.9);
            vec![
                vec![
                    ratio,
                    f64::from(sp.rings),
                    sp.wander,
                    sp.pores,
                    0.2,
                    0.14,
                    0.16,
                    0.14,
                    0.10,
                    1.0,
                    1.2,
                ],
                vec![0.75, 10.0, 0.8, 0.2, 0.35, 0.22, 0.28, 0.30, 0.32, 0.7, 2.0],
                vec![0.50, 16.0, 1.4, 0.5, 0.1, 0.10, 0.08, 0.08, 0.06, 1.4, 0.6],
                vec![
                    0.78, 25.0, 0.35, 0.2, 0.15, 0.24, 0.12, 0.32, 0.08, 0.4, 0.8,
                ],
            ]
        }
        Family::Plaster => vec![
            vec![
                3.0, 0.35, 0.04, 0.004, 14.0, 0.04, 64.0, 0.05, 0.0005, 0.06, 0.05, 0.06,
            ],
            vec![
                5.0, 0.55, 0.10, 0.008, 18.0, 0.12, 48.0, 0.14, 0.0015, 0.12, 0.15, 0.10,
            ],
            vec![
                2.0, 0.25, 0.02, 0.002, 10.0, 0.03, 80.0, 0.03, 0.0002, 0.03, 0.0, 0.04,
            ],
        ],
        Family::Wallpaper => vec![
            vec![0.12, 0.10, 0.18, 0.05, 0.0004, 0.00005, 0.55, 1.0],
            vec![0.24, 0.16, 0.32, 0.10, 0.0008, 0.00018, 0.35, 1.0],
            vec![0.18, 0.06, 0.24, 0.04, 0.0003, 0.00008, 0.45, 2.0],
        ],
        Family::Cloth {
            threads_lo,
            threads_hi,
            gap_lo,
            gap_hi,
            ..
        } => {
            let tmid = 0.5 * (f64::from(threads_lo) + f64::from(threads_hi));
            let gmid = 0.5 * (gap_lo + gap_hi);
            vec![
                vec![tmid, 0.10, 0.14, 0.0, 0.10, gmid, 0.05, 0.15, 0.08, 1.0],
                vec![
                    22.0f64.clamp(f64::from(threads_lo), f64::from(threads_hi)),
                    0.14,
                    0.25,
                    0.78,
                    0.14,
                    gap_lo + 0.08,
                    0.06,
                    0.12,
                    0.10,
                    1.2,
                ],
                vec![
                    f64::from(threads_hi) - 4.0,
                    0.05,
                    0.06,
                    0.0,
                    0.06,
                    gap_hi - 0.05,
                    0.03,
                    0.08,
                    0.05,
                    0.6,
                ],
            ]
        }
        Family::AgedBrass => vec![
            vec![0.40, 4.0, 0.06, 0.10, 0.08, 1.0, 0.30, 0.55],
            vec![0.65, 7.0, 0.14, 0.20, 0.14, 2.2, 0.25, 0.35],
            vec![0.25, 10.0, 0.03, 0.05, 0.05, 0.5, 0.35, 0.80],
        ],
        Family::PineFloorboards => vec![
            vec![
                0.65, 8.0, 0.9, 0.14, 0.14, 0.12, 0.12, 0.16, 0.30, 0.12, 1.0, 1.2, 6.0,
            ],
            vec![
                0.52, 6.0, 0.5, 0.22, 0.26, 0.22, 0.22, 0.24, 0.45, 0.22, 0.7, 2.2, 8.0,
            ],
            vec![
                0.78, 10.0, 1.2, 0.08, 0.06, 0.06, 0.06, 0.10, 0.18, 0.05, 1.4, 0.6, 5.0,
            ],
        ],
    }
}

pub(crate) fn build_params(
    spec: &TargetSpec,
    target_albedo: [f64; 3],
    x: &[f64],
    albedo_gain: [f64; 3],
) -> FittedParams {
    match spec.family {
        Family::Wood(sp) => {
            let ratio = x[0];
            let early = target_albedo;
            let late = [early[0] * ratio, early[1] * ratio, early[2] * ratio];
            FittedParams::Wood(WoodParams {
                earlywood: early,
                latewood: late,
                rings: x[1].round().clamp(4.0, 30.0) as u32,
                wander: x[2],
                pores: x[3],
                ray_flecks: x[4],
                streak_amp: x[5],
                mid_grain: x[6],
                fine_grain: x[7],
                broad_tone: x[8],
                roughness: sp.roughness,
                roughness_spread: x[9],
                height_scale: x[10],
                albedo_gain,
            })
        }
        Family::Plaster => FittedParams::Plaster(PlasterParams {
            base_albedo: target_albedo,
            base_roughness: 0.90,
            trowel_freq: x[0].round().clamp(2.0, 10.0) as u32,
            trowel_warp: x[1],
            trowel_color: x[2],
            trowel_height: x[3],
            mid_freq: x[4].round().clamp(6.0, 28.0) as u32,
            mid_color: x[5],
            sand_freq: x[6].round().clamp(24.0, 96.0) as u32,
            sand_color: x[7],
            sand_height: x[8],
            tone_amp: x[9],
            crack_amp: x[10],
            roughness_spread: x[11],
            albedo_gain,
        }),
        Family::Wallpaper => {
            let mix = x[6];
            let base_g = [0.065, 0.115, 0.075];
            let print = [
                base_g[0] + (PRINT[0] - base_g[0]) * mix,
                base_g[1] + (PRINT[1] - base_g[1]) * mix,
                base_g[2] + (PRINT[2] - base_g[2]) * mix,
            ];
            let rep_idx = x[7].round().clamp(0.0, 2.0) as u32;
            let motif_repeat = rep_idx * 2 + 1;
            FittedParams::Wallpaper(WallpaperParams {
                ground: base_g,
                print,
                motif_repeat,
                fibre_amp: x[0],
                age_amp: x[1],
                mottle_amp: x[2],
                ground_roughness: 0.74,
                print_roughness: 0.38,
                roughness_spread: x[3],
                relief_height: x[4],
                paper_height: x[5],
                albedo_gain,
            })
        }
        Family::Cloth {
            tile_metres,
            base_roughness,
            ..
        } => {
            let threads = (x[0].round() as u32).max(4).div_ceil(2) * 2;
            FittedParams::Cloth(ClothParams {
                base_albedo: target_albedo,
                base_roughness,
                tile_metres,
                threads,
                slub: x[1],
                hairiness: x[2],
                warp_bias: x[3],
                weave_contrast: x[4],
                gap_depth: x[5],
                broad_mottle: x[6],
                twist_amp: x[7],
                roughness_spread: x[8],
                height_scale: x[9],
                albedo_gain,
            })
        }
        Family::AgedBrass => FittedParams::Brass(BrassParams {
            base_albedo: BRASS,
            oxide: OXIDE,
            verdigris: VERDIGRIS,
            tarnish: 0.85,
            oxide_strength: x[7],
            patina_spread: x[0],
            patina_freq: x[1].round().clamp(2.0, 14.0) as u32,
            brushed_amp: x[2],
            fine_pitting: x[3],
            base_roughness: 0.16,
            oxide_roughness: x[6],
            roughness_spread: x[4],
            height_scale: x[5],
            albedo_gain: [1.0, 1.0, 1.0],
        }),
        Family::PineFloorboards => {
            let ratio = x[0];
            let early = target_albedo;
            let late = [early[0] * ratio, early[1] * ratio, early[2] * ratio];
            FittedParams::Floorboards(FloorboardParams {
                wood: WoodParams {
                    earlywood: early,
                    latewood: late,
                    rings: x[1].round().clamp(4.0, 14.0) as u32,
                    wander: x[2],
                    pores: 0.15,
                    ray_flecks: 0.0,
                    streak_amp: x[3],
                    mid_grain: x[4],
                    fine_grain: x[5],
                    broad_tone: x[6],
                    roughness: Species::PINE.roughness,
                    roughness_spread: x[10],
                    height_scale: x[11],
                    albedo_gain: [1.0, 1.0, 1.0],
                },
                board_rows: x[12].round().clamp(4.0, 10.0) as u32,
                boards_per_row: 2,
                board_tint_spread: x[7],
                wear_amp: x[8],
                groove_width: 0.004,
                groove_depth: 0.002,
                scuff_amp: x[9],
                roughness_spread: x[10],
                albedo_gain,
            })
        }
    }
}

pub(crate) fn bake_params(
    params: &FittedParams,
    seed: u64,
    size: u32,
) -> Result<MaterialMaps, String> {
    let res = match params {
        FittedParams::Wood(p) => wood_with(p, seed, size),
        FittedParams::Plaster(p) => plaster_with(p, seed, size),
        FittedParams::Wallpaper(p) => damask_with(p, seed, size),
        FittedParams::Cloth(p) => cloth_with(p, seed, size),
        FittedParams::Brass(p) => brass_with(p, seed, size),
        FittedParams::Floorboards(p) => floorboards_with(p, seed, size),
    };
    res.map_err(|e| format!("bake failed: {e:?}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every target's starting vectors match the length and bounds of its
    /// parameter family and bake cleanly at small resolution.
    #[test]
    fn all_targets_have_consistent_bounds_starts_and_bake() {
        assert_eq!(TARGETS.len(), 9);
        for spec in TARGETS {
            assert_eq!(spec.licence, "CC0-1.0");
            let bounds = family_bounds(spec.family);
            let starts = family_starts(spec.family);
            assert!(!starts.is_empty());
            for start in &starts {
                assert_eq!(start.len(), bounds.len(), "{}", spec.id);
                for (j, (&v, b)) in start.iter().zip(&bounds).enumerate() {
                    assert!(
                        v >= b.lo && v <= b.hi,
                        "{} dim {j}: {v} outside [{}..={}]",
                        spec.id,
                        b.lo,
                        b.hi
                    );
                }
            }
            let albedo = resolve_target_albedo(spec);
            let params = build_params(spec, albedo, &starts[0], [1.0, 1.0, 1.0]);
            let maps = bake_params(&params, spec.fit_seed, 16).expect("bake target start");
            assert_eq!(maps.albedo.width, 16);
        }
    }
}
