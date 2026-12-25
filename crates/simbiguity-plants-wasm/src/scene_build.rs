//! 3D render-scene construction, foliage/grass instance collection, and
//! sky/sun lighting helpers for [`crate::view::GardenView`].

use std::vec::Vec;

use simbiguity_math::{Mat4, Quat, Vec3};
use simbiguity_plants::{BranchModes, Plant};
use simbiguity_render::meadow::build_blade_clump_mesh;
use simbiguity_render::{
    Daylight, GrassLayer, InstanceSet, InstanceTransform, LightSource, Look, LookFlags, Material,
    MeshId, Scene,
};

use crate::fall::FallSubsystem;
use crate::meshes::{
    build_ground_mesh, build_leaf_blade_mesh, build_samara_mesh, build_single_leaf_mesh,
    build_sun_marker_mesh, build_tree_wood_mesh, build_tree_wood_rig, WoodRig,
};
use crate::presets::SceneKind;
use crate::wind::{SaplingState, WindSubsystem, GARDEN_BLADES_PER_CLUMP};

pub(crate) struct SceneBuildOutput {
    pub scene: Scene,
    pub focal_rig: WoodRig,
    pub focal_wood_mesh: MeshId,
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn build_full_scene(
    kind: SceneKind,
    day_of_year: f64,
    sun_dir: Vec3,
    focal_offset: Vec3,
    plant: &Plant,
    focal_sway: &BranchModes,
    sapling: Option<&mut SaplingState>,
    competitors: &[(Vec3, Plant)],
    wind: &mut WindSubsystem,
    fall: &FallSubsystem,
    wilting_fraction: f64,
) -> SceneBuildOutput {
    let mut scene = Scene::new();
    scene.ev100 = 13.6;
    Look::teaching(LookFlags::ALL.without_probes()).apply_to_scene(&mut scene);

    let ground_mesh = scene.add_mesh(build_ground_mesh(70.0));
    let leaf_mesh = scene.add_mesh(build_leaf_blade_mesh());
    let sun_mesh = scene.add_mesh(build_sun_marker_mesh());
    let grass_mesh = scene.add_mesh(build_blade_clump_mesh(GARDEN_BLADES_PER_CLUMP, 3));
    let (wood_mesh, focal_rig) = build_tree_wood_rig(plant.branches());
    let focal_wood = scene.add_mesh(wood_mesh);
    scene.dynamic_meshes.push(focal_wood);

    // Node 0: Meadow ground.
    scene.add_node(ground_mesh, Mat4::IDENTITY, ground_material(day_of_year));
    // Node 1: Focal tree woody skeleton.
    let bark = simbiguity_render::catalog_material("oak", simbiguity_render::Finish::Raw, 0.0, 1)
        .with_tint(plant.species().bark_color)
        .with_roughness(0.88);
    scene.add_node(focal_wood, Mat4::translation(focal_offset), bark);
    // Node 2: Sun disc marker in the sky for clear lighting orientation.
    scene.add_node(
        sun_mesh,
        Mat4::translation(sun_dir * 34.0),
        Material::unlit([1.0, 0.94, 0.78]).with_emissive(3.0),
    );

    // Optional side-by-side sapling (dynamic wood mesh for storm deflection).
    let sap_ref: Option<&SaplingState> = if let Some(sap) = sapling {
        let (sap_mesh, sap_rig) = build_tree_wood_rig(sap.plant.branches());
        sap.rig = sap_rig;
        let sap_id = scene.add_mesh(sap_mesh);
        sap.wood_mesh = sap_id;
        scene.dynamic_meshes.push(sap_id);
        let sap_bark =
            simbiguity_render::catalog_material("oak", simbiguity_render::Finish::Raw, 0.0, 2)
                .with_tint(
                    sap.plant
                        .species()
                        .bark_color
                        .map(|c| (c * 1.25).clamp(0.0, 1.0)),
                )
                .with_roughness(0.85);
        scene.add_node(sap_id, Mat4::translation(sap.offset), sap_bark);
        Some(sap)
    } else {
        None
    };

    // Competitor woody trunks/branches (reuse one mesh rotated per stand slot).
    if let Some((_, first_comp)) = competitors.first() {
        let comp_bark =
            simbiguity_render::catalog_material("oak", simbiguity_render::Finish::Raw, 0.0, 3)
                .with_tint(
                    plant
                        .species()
                        .bark_color
                        .map(|c| (c * 0.82).clamp(0.0, 1.0)),
                )
                .with_roughness(0.90);
        let comp_mesh = scene.add_mesh(build_tree_wood_mesh(first_comp.branches()));
        for (idx, (pos, _)) in competitors.iter().enumerate() {
            let yaw = (idx as f64) * core::f64::consts::FRAC_PI_2;
            let q_yaw = Quat::from_axis_angle(Vec3::Y, yaw);
            let xform = Mat4::translation(*pos) * Mat4::rotation(q_yaw);
            scene.add_node(comp_mesh, xform, comp_bark);
        }
    }

    // Instanced leaf set for focal + sapling + competitor canopies.
    scene.add_instance_set(InstanceSet {
        mesh: leaf_mesh,
        material: leaf_material(plant),
        transforms: collect_leaf_instances(
            plant,
            focal_sway,
            focal_offset,
            sap_ref,
            competitors,
            wind.wind_time_s,
            wilting_fraction,
        ),
        lods: Vec::new(),
        impostor: None,
        casts_shadow: false,
    });

    // Optional falling leaves & autorotating maple samaras instance sets.
    if fall.active {
        let falling_leaf_mesh = scene.add_mesh(build_single_leaf_mesh());
        let samara_mesh = scene.add_mesh(build_samara_mesh());
        scene.add_instance_set(InstanceSet {
            mesh: falling_leaf_mesh,
            material: leaf_material(plant),
            transforms: fall.collect_leaf_instances(),
            lods: Vec::new(),
            impostor: None,
            casts_shadow: false,
        });
        scene.add_instance_set(InstanceSet {
            mesh: samara_mesh,
            material: Material::textured(simbiguity_render::Maps::NONE, 0.58, 0.0)
                .with_transmission_diffuse(0.24),
            transforms: fall.collect_samara_instances(),
            lods: Vec::new(),
            impostor: None,
            casts_shadow: false,
        });
    }

    // GPU instanced grass meadow driven by Rust per-tile bend texture.
    wind.pack_bend_texels();
    let cfg = wind.grass_field.config();
    scene.grass = Some(GrassLayer {
        mesh: grass_mesh,
        material: Material::textured(simbiguity_render::Maps::NONE, 0.72, 0.0)
            .with_transmission_diffuse(0.40)
            .with_sheen([0.09, 0.14, 0.06], 0.76),
        origin_xz: [cfg.origin_xz.x, cfg.origin_xz.y],
        span_xz: [cfg.span_xz.x, cfg.span_xz.y],
        max_bend: 0.92,
        thin_start: 34.0,
        grid_width: cfg.cols as u32,
        grid_height: cfg.rows as u32,
        bend_texels: wind.grass_bend_texels.clone(),
        transforms: wind.collect_grass_instances(kind),
    });

    SceneBuildOutput {
        scene,
        focal_rig,
        focal_wood_mesh: focal_wood,
    }
}

pub(crate) fn ground_material(day_of_year: f64) -> Material {
    let grass = if day_of_year > 265.0 && day_of_year < 335.0 {
        [0.18, 0.16, 0.07]
    } else if day_of_year >= 335.0 || day_of_year < 80.0 {
        [0.16, 0.15, 0.11]
    } else {
        [0.09, 0.19, 0.05]
    };
    Material::textured(simbiguity_render::Maps::NONE, 0.96, 0.0).with_tint(grass)
}

pub(crate) fn leaf_material(plant: &Plant) -> Material {
    let td = plant.leaf_optics().transmission_diffuse.clamp(0.28, 0.68);
    Material::textured(simbiguity_render::Maps::NONE, 0.56, 0.0)
        .with_double_sided(true)
        .with_transmission_diffuse(td)
        .with_sheen([0.24, 0.32, 0.16], 0.55)
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn collect_leaf_instances(
    plant: &Plant,
    focal_sway: &BranchModes,
    focal_offset: Vec3,
    sapling: Option<&SaplingState>,
    competitors: &[(Vec3, Plant)],
    wind_time_s: f64,
    wilting_fraction: f64,
) -> Vec<InstanceTransform> {
    let wilt = if wilting_fraction > 0.0 {
        wilting_fraction.min(1.0)
    } else {
        0.0
    };
    let wilt_f32 = wilt as f32;
    let wilt_droop = if wilt > 1.0e-4 {
        Quat::from_axis_angle(Vec3::X, wilt * 0.92)
    } else {
        Quat::IDENTITY
    };
    let wilt_color = |rgb: [f32; 3]| -> [f32; 4] {
        if wilt_f32 <= 1.0e-4 {
            [rgb[0], rgb[1], rgb[2], 1.0]
        } else {
            // Drought stress dulls green chlorophyll toward parched olive-ochre.
            let target = [0.46f32, 0.36, 0.14];
            let k = wilt_f32 * 0.72;
            [
                rgb[0] + (target[0] - rgb[0]) * k,
                rgb[1] + (target[1] - rgb[1]) * k,
                rgb[2] + (target[2] - rgb[2]) * k,
                1.0,
            ]
        }
    };
    let sap_leaves = sapling.map_or(0, |s| s.plant.leaves().len());
    let total = plant.leaves().len()
        + sap_leaves
        + competitors
            .iter()
            .map(|(_, c)| c.leaves().len())
            .sum::<usize>();
    let mut out = Vec::with_capacity(total);
    for leaf in plant.leaves() {
        let (pos, rot) = focal_sway.deformed_leaf_transform(leaf, wind_time_s);
        let final_rot = if wilt > 1.0e-4 {
            (rot * wilt_droop).normalize()
        } else {
            rot
        };
        out.push(InstanceTransform {
            translation: pos + focal_offset + Vec3::new(0.0, -0.10 * wilt * leaf.scale, 0.0),
            rotation: final_rot,
            scale: leaf.scale * (1.0 - 0.18 * wilt),
            tint: wilt_color(leaf.color),
        });
    }
    if let Some(sap) = sapling {
        for leaf in sap.plant.leaves() {
            let (pos, rot) = sap.sway.deformed_leaf_transform(leaf, wind_time_s);
            out.push(InstanceTransform {
                translation: pos + sap.offset,
                rotation: rot,
                scale: leaf.scale,
                tint: [
                    (leaf.color[0] * 1.12).clamp(0.0, 1.0),
                    (leaf.color[1] * 1.15).clamp(0.0, 1.0),
                    leaf.color[2],
                    1.0,
                ],
            });
        }
    }
    for (idx, (offset, comp)) in competitors.iter().enumerate() {
        let yaw = (idx as f64) * core::f64::consts::FRAC_PI_2;
        let q_yaw = Quat::from_axis_angle(Vec3::Y, yaw);
        for leaf in comp.leaves() {
            let base_rot = (q_yaw * leaf.rotation).normalize();
            let final_rot = if wilt > 1.0e-4 {
                (base_rot * wilt_droop).normalize()
            } else {
                base_rot
            };
            let wc = wilt_color([
                leaf.color[0] * 0.85,
                leaf.color[1] * 0.85,
                leaf.color[2] * 0.85,
            ]);
            out.push(InstanceTransform {
                translation: q_yaw.rotate(leaf.position)
                    + *offset
                    + Vec3::new(0.0, -0.10 * wilt * leaf.scale, 0.0),
                rotation: final_rot,
                scale: leaf.scale * (1.0 - 0.18 * wilt),
                tint: wc,
            });
        }
    }
    out
}

pub(crate) fn apply_lighting_and_sky(
    scene: &mut Scene,
    sun_dir: Vec3,
    sun_elevation_deg: f64,
    wind_speed_m_s: f64,
) {
    let elev = sun_elevation_deg.clamp(5.0, 85.0);
    let low = ((28.0 - elev) / 22.0).clamp(0.0, 1.0) as f32;
    let stormy = ((wind_speed_m_s - 14.0) / 14.0).clamp(0.0, 1.0) as f32;
    let sun_color = [1.0, 0.96 - 0.36 * low, 0.90 - 0.64 * low];
    let sun_lux = (52_000.0 + 38_000.0 * ((elev - 8.0) / 55.0).clamp(0.0, 1.0))
        * (1.0 - 0.28 * f64::from(stormy));
    let clear_sky = [0.44 + 0.44 * low, 0.66 - 0.14 * low, 0.92 - 0.58 * low];
    let storm_sky = [0.34, 0.40, 0.48];
    let sky_rgb = [
        clear_sky[0] + (storm_sky[0] - clear_sky[0]) * stormy,
        clear_sky[1] + (storm_sky[1] - clear_sky[1]) * stormy,
        clear_sky[2] + (storm_sky[2] - clear_sky[2]) * stormy,
    ];
    let ambient_lux = 12_500.0 - 3_500.0 * f64::from(low);

    scene.clear = [sky_rgb[0], sky_rgb[1], sky_rgb[2], 1.0];
    scene.lights.clear();
    scene.set_daylight(&Daylight {
        sun_toward: sun_dir,
        sun_lux,
        sun_color,
        ambient_lux,
    });
    scene.sky_ibl = Some(crate::forest_sync::forest_outdoor_sky_ibl(ambient_lux));
    let fill_dir = Vec3::new(-sun_dir.x, 0.75, -sun_dir.z)
        .normalize()
        .unwrap_or(Vec3::Y);
    scene.lights.push(LightSource::Sun {
        direction: fill_dir,
        lux: 7_500.0,
        color: [0.68, 0.80, 1.0],
    });
}
