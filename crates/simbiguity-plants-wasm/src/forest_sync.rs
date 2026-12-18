//! Per-tree seasonal foliage tint mosaic, stand instance population, and
//! flat/hillside floor ray picking for [`crate::forest_scene::ForestScene`].

use std::vec;
use std::vec::Vec;

use simbiguity_math::{float, Mat4, Quat, Vec3};
use simbiguity_plants::{
    forest::SPECIES_COUNT, Forest, SeasonState, SpeciesKind, FOREST_INSTANCE_STRIDE,
};
use simbiguity_render::{
    shadow::SUN_ANGULAR_RADIUS, InstanceTransform, Look, Medium, NodeId, OrbitCamera, Scene, Sh9,
    Shadow, SkyIbl,
};

use crate::forest_assets::{bark_tint_for, sync_fallen_logs};
use crate::forest_scene::BARE_BRANCH_THRESHOLD;
use crate::forest_terrain::hillside_height;
use crate::forest_textures::hash_unit;
use crate::presets::compute_sun;
use crate::scene_build::apply_lighting_and_sky;

/// Builds a lightweight SH-only outdoor sky IBL matching `ambient_lux`
/// without allocating a uniform specular mip pyramid.
pub(crate) fn forest_outdoor_sky_ibl(ambient_lux: f64) -> SkyIbl {
    let sky_rad = ambient_lux.max(0.0) / core::f64::consts::PI;
    let c00 = sky_rad * 2.0 * float::sqrt(core::f64::consts::PI);
    let mut sh = Sh9::default();
    sh.coeffs[0] = [c00, c00, c00];
    SkyIbl {
        sh,
        mip_count: 0,
        tile_inner: 0,
        tile_size: 0,
        atlas_width: 0,
        atlas_height: 0,
        texels: Vec::new(),
        outdoor: true,
        version: (sky_rad as u64).max(1),
    }
}

/// Configures sun direction, sky IBL, cascaded sun shadows, froxel haze,
/// and [`Look::realistic`] on the forest scene.
pub(crate) fn apply_forest_sun(
    scene: &mut Scene,
    sun_node: NodeId,
    extent: [f64; 2],
    hillside: bool,
    day_of_year: f64,
    sun_hour: f64,
) {
    let (raw_dir, raw_elev, _) = compute_sun(day_of_year, sun_hour);
    let elev_deg = raw_elev.clamp(5.5, 65.0);
    let elev_rad = elev_deg.to_radians();
    let horiz = Vec3::new(raw_dir.x, 0.0, raw_dir.z)
        .normalize()
        .unwrap_or(Vec3::new(-0.75, 0.0, 0.66));
    let (se, ce) = float::sin_cos(elev_rad);
    let sun_dir = Vec3::new(horiz.x * ce, se, horiz.z * ce)
        .normalize()
        .unwrap_or(Vec3::new(-0.6, 0.5, 0.6));

    apply_lighting_and_sky(scene, sun_dir, elev_deg, 3.0);
    // Keep only the primary shadowed sun; Look::realistic() provides full
    // outdoor Sky IBL so an unshadowed secondary fill sun is unnecessary and
    // would flood shadowed canopy interiors.
    scene.lights.truncate(1);

    if day_of_year >= 330.0 || day_of_year <= 75.0 {
        scene.clear = [0.66, 0.73, 0.80, 1.0];
    }

    let low_sun = ((24.0 - elev_deg) / 18.5).clamp(0.0, 1.0);
    let mut fog = Medium::fog(0.005 + 0.004 * low_sun);
    fog.density = 0.042 + 0.035 * low_sun;
    fog.g = 0.62 + 0.08 * low_sun;
    fog.far = 140.0;
    fog.volumes.push(simbiguity_render::media::DensityVolume {
        min: Vec3::new(0.0, 0.0, 0.0),
        max: Vec3::new(extent[0], 34.0, extent[1]),
        density: 0.42,
    });
    scene.medium = fog;

    scene.sky_ibl = Some(forest_outdoor_sky_ibl(scene.ambient_lux));
    scene.probes = None;

    Look::realistic().apply_to_scene(scene);
    // Forest canopies span 4–9 m crowns; scale GTAO reach from indoor tabletop
    // default (0.6 m) to canopy scale so crevices and understory receive real AO.
    scene.screen_gi.ao_radius = 6.0;
    scene.shadows = vec![Shadow {
        light: 0,
        size: SUN_ANGULAR_RADIUS,
    }];
    scene.ev100 = 13.55 - 1.15 * low_sun;

    let cx = extent[0] * 0.5;
    let cz = extent[1] * 0.5;
    let ground_y = if hillside {
        hillside_height(cx, cz, extent)
    } else {
        0.0
    };
    let sun_pos = Vec3::new(cx, ground_y, cz) + sun_dir * 145.0;
    scene.node_mut(sun_node).transform = Mat4::translation(sun_pos);
}

/// Computes per-tree crown tint RGBA driven by species, season, elevation, age,
/// stress, canopy light, and deterministic tree-ID variation.
#[allow(clippy::too_many_arguments)]
pub(crate) fn compute_crown_tint(
    kind: SpeciesKind,
    is_bare: bool,
    is_autumn: bool,
    evergreen: bool,
    bark_tint: [f32; 4],
    ground_y: f64,
    age_norm: f64,
    stress: f64,
    light: f64,
    h1: f64,
    h2: f64,
) -> [f32; 4] {
    let jitter = (h1 - 0.5) * 0.22;
    let shade = (1.0 - light).clamp(0.0, 1.0);
    if is_bare {
        return bark_tint;
    }
    if is_autumn && !evergreen {
        let elev_boost = (ground_y / 14.0).clamp(0.0, 0.35);
        let phase = (h1 * 0.62 + age_norm * 0.18 + elev_boost * 0.30 + stress * 0.18 - shade * 0.14)
            .clamp(0.0, 1.0) as f32;
        let warm = ((h2 - 0.5) * 0.26) as f32;
        // Per-species `[base, phase_slope, warm_slope, lo, hi]` for R, G, B.
        const LUT: [[[f32; 5]; 3]; 4] = [
            // Maple
            [
                [1.05, 0.45, 1.0, 0.75, 1.55],
                [1.18, -0.62, 0.4, 0.36, 1.35],
                [0.85, -0.45, 0.0, 0.28, 1.05],
            ],
            // Birch
            [
                [0.96, 0.36, 0.5, 0.78, 1.42],
                [1.22, -0.18, 0.3, 0.72, 1.32],
                [0.76, -0.34, 0.0, 0.32, 0.96],
            ],
            // Beech
            [
                [0.94, 0.44, 1.0, 0.70, 1.48],
                [1.08, -0.34, 0.35, 0.48, 1.28],
                [0.78, -0.36, 0.0, 0.30, 0.98],
            ],
            // Other deciduous
            [
                [0.92, 0.40, 1.0, 0.68, 1.42],
                [1.06, -0.38, 0.3, 0.46, 1.24],
                [0.78, -0.34, 0.0, 0.30, 0.95],
            ],
        ];
        let row = match kind {
            SpeciesKind::Maple => &LUT[0],
            SpeciesKind::Birch => &LUT[1],
            SpeciesKind::Beech => &LUT[2],
            _ => &LUT[3],
        };
        let mut out = [1.0f32; 4];
        for c in 0..3 {
            let [b, ps, ws, lo, hi] = row[c];
            out[c] = (b + ps * phase + ws * warm).max(lo).min(hi);
        }
        return out;
    }
    let warm_shift = (h2 - 0.5) * 0.18 + 0.08 * light - 0.06 * age_norm;
    [
        (1.0 + jitter + warm_shift + 0.14 * stress).clamp(0.68, 1.32) as f32,
        (1.0 + jitter * 0.85 + 0.05 * light - 0.09 * stress - 0.07 * shade).clamp(0.65, 1.28)
            as f32,
        (1.0 + jitter * 0.55 - warm_shift * 0.7 - 0.16 * stress).clamp(0.58, 1.18) as f32,
        1.0,
    ]
}

/// Decodes [`Forest::pack_instances`] and [`Forest::fallen_trees`] into
/// per-species leaf-card crown instances, woody crown branch skeletons,
/// shared trunk instances, and fallen logs.
#[allow(clippy::too_many_arguments)]
pub(crate) fn sync_stand_instances(
    scene: &mut Scene,
    forest: &Forest,
    pack_scratch: &mut Vec<f32>,
    crown_sets: &[usize; SPECIES_COUNT],
    branch_sets: &[usize; SPECIES_COUNT],
    trunk_set: usize,
    fallen_set: usize,
    season_states: &[SeasonState; SPECIES_COUNT],
    extent: [f64; 2],
    hillside: bool,
    day_of_year: f64,
) {
    forest.pack_instances(pack_scratch);
    for &set_idx in crown_sets {
        scene.instance_sets[set_idx].transforms.clear();
    }
    for &set_idx in branch_sets {
        scene.instance_sets[set_idx].transforms.clear();
    }
    scene.instance_sets[trunk_set].transforms.clear();

    let trees = forest.trees();
    let count = (pack_scratch.len() / FOREST_INSTANCE_STRIDE).min(trees.len());
    scene.instance_sets[trunk_set].transforms.reserve(count);

    let is_autumn = (245.0..=332.0).contains(&day_of_year);
    let cur_year = forest.year();

    for (ti, tree) in trees.iter().enumerate().take(count) {
        let base = ti * FOREST_INSTANCE_STRIDE;
        let x = f64::from(pack_scratch[base]);
        let z = f64::from(pack_scratch[base + 1]);
        let height_m = f64::from(pack_scratch[base + 3]).max(0.2);
        let crown_base_m = f64::from(pack_scratch[base + 5])
            .max(0.0)
            .min(height_m - 0.05);
        let sp_idx = ((pack_scratch[base + 6] + 0.5) as usize).min(SPECIES_COUNT - 1);
        let light = f64::from(pack_scratch[base + 7]).clamp(0.0, 1.0);
        let id = (pack_scratch[base + 9] + 0.5) as u32;

        let kind = SpeciesKind::ALL[sp_idx];
        let sp = kind.species();
        let st = season_states[sp_idx];
        let is_bare = !sp.evergreen && st.leaf_fraction < BARE_BRANCH_THRESHOLD;

        let ground_y = if hillside {
            hillside_height(x, z, extent)
        } else {
            0.0
        };
        let crown_h = (height_m - crown_base_m).max(0.05);
        let seasonal_scale = if sp.evergreen || is_bare || st.leaf_fraction >= 0.99 {
            1.0
        } else {
            0.58 + 0.42 * st.leaf_fraction
        };
        let yaw = hash_unit(id.wrapping_mul(2_654_435_761)) * core::f64::consts::TAU;
        let rot = Quat::from_axis_angle(Vec3::Y, yaw);

        let age = f64::from(cur_year.saturating_sub(tree.birth_year));
        let age_norm = (age / 120.0).clamp(0.0, 1.0);
        let stress = (f64::from(tree.stress_years) / 6.0).clamp(0.0, 1.0);
        let h1 = hash_unit(id.wrapping_mul(2_246_822_519) ^ 0x517C_C1B7);
        let h2 = hash_unit(id.wrapping_mul(3_266_489_917) ^ 0x9E37_79B9);

        let bark_tint = bark_tint_for(sp.bark_color, (h1 - 0.5) * 0.22);
        let crown_tint = compute_crown_tint(
            kind,
            is_bare,
            is_autumn,
            sp.evergreen,
            bark_tint,
            ground_y,
            age_norm,
            stress,
            light,
            h1,
            h2,
        );

        let crown_pos = Vec3::new(x, ground_y + crown_base_m, z);
        let crown_scale = crown_h * seasonal_scale;
        scene.instance_sets[crown_sets[sp_idx]]
            .transforms
            .push(InstanceTransform {
                translation: crown_pos,
                rotation: rot,
                scale: crown_scale,
                tint: crown_tint,
            });
        if !is_bare {
            scene.instance_sets[branch_sets[sp_idx]]
                .transforms
                .push(InstanceTransform {
                    translation: crown_pos,
                    rotation: rot,
                    scale: crown_scale,
                    tint: bark_tint,
                });
        }
        let trunk_h = (crown_base_m + crown_h * if is_bare { 0.20 } else { 0.30 }).max(0.4);
        scene.instance_sets[trunk_set]
            .transforms
            .push(InstanceTransform {
                translation: Vec3::new(x, ground_y, z),
                rotation: rot,
                scale: trunk_h,
                tint: bark_tint,
            });
    }

    sync_fallen_logs(scene, fallen_set, forest, extent, hillside);
}

/// Ray-picks the flat (`y = 0`) or contoured hillside forest floor through
/// normalised device coordinates `(ndc_x, ndc_y) ∈ [-1, 1]²`.
pub(crate) fn pick_forest_floor(
    camera: &OrbitCamera,
    viewport: (u32, u32),
    extent: [f64; 2],
    hillside: bool,
    ndc_x: f64,
    ndc_y: f64,
) -> Option<[f64; 2]> {
    if !ndc_x.is_finite() || !ndc_y.is_finite() {
        return None;
    }
    let w = f64::from(viewport.0.max(1));
    let h = f64::from(viewport.1.max(1));
    let px = (ndc_x + 1.0) * 0.5 * w;
    let py = (1.0 - ndc_y) * 0.5 * h;
    let ray = camera.ray(px, py, w, h);

    let hit = if !hillside {
        if ray.dir.y.abs() <= 1e-6 {
            return None;
        }
        let t = -ray.origin.y / ray.dir.y;
        if t <= 0.0 || !t.is_finite() {
            return None;
        }
        ray.origin + ray.dir * t
    } else {
        let mut prev_t = 0.5_f64;
        let mut found = None;
        for step in 1..=160 {
            let t = 0.5 + f64::from(step) * 1.4;
            let p = ray.origin + ray.dir * t;
            if p.y <= hillside_height(p.x, p.z, extent) {
                let mut lo = prev_t;
                let mut hi = t;
                for _ in 0..6 {
                    let mid = 0.5 * (lo + hi);
                    let mp = ray.origin + ray.dir * mid;
                    if mp.y <= hillside_height(mp.x, mp.z, extent) {
                        hi = mid;
                    } else {
                        lo = mid;
                    }
                }
                found = Some(ray.origin + ray.dir * (0.5 * (lo + hi)));
                break;
            }
            prev_t = t;
        }
        found?
    };

    if hit.x >= -2.0 && hit.x <= extent[0] + 2.0 && hit.z >= -2.0 && hit.z <= extent[1] + 2.0 {
        Some([hit.x.max(0.0).min(extent[0]), hit.z.max(0.0).min(extent[1])])
    } else {
        None
    }
}
