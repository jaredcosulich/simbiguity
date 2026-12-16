//! Crown asset registration, per-species `InstanceSet` setup, fallen-log sync,
//! and default camera presets for [`crate::forest_scene::ForestScene`].

use std::vec;
use std::vec::Vec;

use simbiguity_math::{Quat, Vec3};
use simbiguity_plants::{
    forest::{species_index, SPECIES_COUNT},
    Forest, LeafOptics, SpeciesKind,
};
use simbiguity_render::{
    Impostor, InstanceSet, InstanceTransform, LodLevel, Maps, Material, MeshId, OrbitCamera, Scene,
    TextureId,
};

use crate::forest::ForestPreset;
use crate::forest_meshes::build_crown_meshes;
use crate::forest_textures::build_foliage_textures;

/// Crown shape families used for per-species instanced canopies.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CrownShape {
    Cone,
    NarrowOvoid,
    BroadEllipsoid,
    RoundedDome,
}

fn crown_shape_for(kind: SpeciesKind) -> CrownShape {
    match kind {
        SpeciesKind::Pine => CrownShape::Cone,
        SpeciesKind::Birch => CrownShape::NarrowOvoid,
        SpeciesKind::Oak | SpeciesKind::Beech => CrownShape::BroadEllipsoid,
        SpeciesKind::Maple | SpeciesKind::Apple | SpeciesKind::Hedge => CrownShape::RoundedDome,
    }
}

/// Registered mesh and impostor IDs shared across species sets.
pub(crate) struct CrownAssets {
    pub(crate) species_lod0: [MeshId; SPECIES_COUNT],
    pub(crate) species_lod1: [MeshId; SPECIES_COUNT],
    pub(crate) species_impostors: [Option<Impostor>; SPECIES_COUNT],
    pub(crate) bare_branch_lod0: MeshId,
    pub(crate) bare_branch_lod1: MeshId,
    pub(crate) trunk0: MeshId,
    pub(crate) trunk1: MeshId,
    pub(crate) fallen_mesh: MeshId,
    pub(crate) foliage_maps: Maps,
}

/// Registers procedural crown/trunk/log meshes, leaf-cluster textures, and
/// baked octahedral impostors on `scene`.
pub(crate) fn register_crown_assets(scene: &mut Scene) -> CrownAssets {
    let meshes = build_crown_meshes();
    let (foliage_albedo, foliage_normal) = build_foliage_textures(64);
    let foliage_albedo_id = scene.add_texture(foliage_albedo);
    let foliage_normal_id = scene.add_texture(foliage_normal);
    let foliage_maps = Maps {
        albedo: Some(foliage_albedo_id),
        normal: Some(foliage_normal_id),
        uv_scale: [3.5, 3.5],
        normal_strength: 0.72,
        ..Maps::NONE
    };

    let cone0 = scene.add_mesh(meshes.cone.0);
    let cone1 = scene.add_mesh(meshes.cone.1);
    let ovoid0 = scene.add_mesh(meshes.ovoid.0);
    let ovoid1 = scene.add_mesh(meshes.ovoid.1);
    let ellip0 = scene.add_mesh(meshes.ellipsoid.0);
    let ellip1 = scene.add_mesh(meshes.ellipsoid.1);
    let dome0 = scene.add_mesh(meshes.dome.0);
    let dome1 = scene.add_mesh(meshes.dome.1);
    let bare0 = scene.add_mesh(meshes.bare.0);
    let bare1 = scene.add_mesh(meshes.bare.1);
    let trunk0 = scene.add_mesh(meshes.trunk.0);
    let trunk1 = scene.add_mesh(meshes.trunk.1);
    let fallen_mesh = scene.add_mesh(meshes.fallen_log);

    // Octahedral billboard impostors (neutral white atlas tinted per species).
    let quad_mesh = scene.add_mesh(Impostor::billboard_quad());
    let white_mat = Material::textured(Maps::NONE, 0.78, 0.0).with_tint([0.92, 0.92, 0.92]);
    let cone_atlas = scene.add_texture(Impostor::bake_atlas_texture(
        &scene.meshes[cone1.0 as usize],
        &white_mat,
        4,
        16,
    ));
    let ovoid_atlas = scene.add_texture(Impostor::bake_atlas_texture(
        &scene.meshes[ovoid1.0 as usize],
        &white_mat,
        4,
        16,
    ));
    let ellip_atlas = scene.add_texture(Impostor::bake_atlas_texture(
        &scene.meshes[ellip1.0 as usize],
        &white_mat,
        4,
        16,
    ));
    let dome_atlas = scene.add_texture(Impostor::bake_atlas_texture(
        &scene.meshes[dome1.0 as usize],
        &white_mat,
        4,
        16,
    ));

    let make_impostor = |atlas: TextureId, radius: f64| -> Option<Impostor> {
        Some(Impostor {
            atlas,
            quad_mesh,
            grid: 4,
            radius,
            below_pixels: 8.0,
        })
    };

    let mut species_lod0 = [ellip0; SPECIES_COUNT];
    let mut species_lod1 = [ellip1; SPECIES_COUNT];
    let mut species_impostors: [Option<Impostor>; SPECIES_COUNT] = [None; SPECIES_COUNT];
    for kind in SpeciesKind::ALL {
        let idx = species_index(kind);
        let (l0, l1, imp) = match crown_shape_for(kind) {
            CrownShape::Cone => (cone0, cone1, make_impostor(cone_atlas, 0.56)),
            CrownShape::NarrowOvoid => (ovoid0, ovoid1, make_impostor(ovoid_atlas, 0.54)),
            CrownShape::BroadEllipsoid => (ellip0, ellip1, make_impostor(ellip_atlas, 0.62)),
            CrownShape::RoundedDome => (dome0, dome1, make_impostor(dome_atlas, 0.60)),
        };
        species_lod0[idx] = l0;
        species_lod1[idx] = l1;
        species_impostors[idx] = imp;
    }

    CrownAssets {
        species_lod0,
        species_lod1,
        species_impostors,
        bare_branch_lod0: bare0,
        bare_branch_lod1: bare1,
        trunk0,
        trunk1,
        fallen_mesh,
        foliage_maps,
    }
}

/// Registers per-species crown sets, shared trunk set, and fallen-log set on `scene`.
pub(crate) fn register_instance_sets(
    scene: &mut Scene,
    assets: &CrownAssets,
    default_optics: LeafOptics,
) -> ([usize; SPECIES_COUNT], usize, usize) {
    let mut crown_sets = [0usize; SPECIES_COUNT];
    for kind in SpeciesKind::ALL {
        let idx = species_index(kind);
        crown_sets[idx] = scene.add_instance_set(InstanceSet {
            mesh: assets.species_lod0[idx],
            material: Material::textured(assets.foliage_maps, 0.86, 0.0)
                .with_tint(default_optics.reflectance_rgb)
                .with_transmission_diffuse(0.32),
            transforms: Vec::new(),
            lods: vec![LodLevel {
                mesh: assets.species_lod1[idx],
                below_pixels: 34.0,
            }],
            impostor: assets.species_impostors[idx],
            casts_shadow: true,
        });
    }

    let trunk_set = scene.add_instance_set(InstanceSet {
        mesh: assets.trunk0,
        material: Material::textured(Maps::NONE, 0.90, 0.0),
        transforms: Vec::new(),
        lods: vec![LodLevel {
            mesh: assets.trunk1,
            below_pixels: 24.0,
        }],
        impostor: None,
        casts_shadow: true,
    });

    let fallen_set = scene.add_instance_set(InstanceSet {
        mesh: assets.fallen_mesh,
        material: Material::textured(Maps::NONE, 0.92, 0.0),
        transforms: Vec::new(),
        lods: Vec::new(),
        impostor: None,
        casts_shadow: false,
    });

    (crown_sets, trunk_set, fallen_set)
}

/// Populates the fallen-log `InstanceSet` resting cleanly on `y = 0`, gradually
/// mossing over as each log ages since `fell_year`.
pub(crate) fn sync_fallen_logs(scene: &mut Scene, fallen_set: usize, forest: &Forest) {
    let transforms = &mut scene.instance_sets[fallen_set].transforms;
    transforms.clear();
    let cur_year = forest.year();
    let fallen = forest.fallen_trees();
    transforms.reserve(fallen.len());
    for f in fallen {
        let age_down = cur_year.saturating_sub(f.fell_year);
        let decay = (1.0 - f64::from(age_down) / 55.0).clamp(0.0, 1.0);
        if decay <= 0.04 {
            continue;
        }
        let log_len = (f.height_m * 0.62).clamp(1.6, 13.5);
        let rot = Quat::from_axis_angle(Vec3::Y, -f.fall_angle_rad);
        let bark = f.species.species().bark_color;
        let moss = ((1.0 - decay) * 0.65) as f32;
        let moss_rgb = [0.16_f32, 0.27, 0.10];
        let tint = [
            bark[0] + (moss_rgb[0] - bark[0]) * moss,
            bark[1] + (moss_rgb[1] - bark[1]) * moss,
            bark[2] + (moss_rgb[2] - bark[2]) * moss,
            1.0,
        ];
        transforms.push(InstanceTransform {
            translation: Vec3::new(f.position.x, 0.0, f.position.z),
            rotation: rot,
            scale: log_len,
            tint,
        });
    }
}

/// Default orbit camera framing the stand for `preset`.
pub(crate) fn default_forest_camera(extent: [f64; 2], preset: ForestPreset) -> OrbitCamera {
    let cx = extent[0] * 0.5;
    let cz = extent[1] * 0.5;
    let (target_y, yaw, pitch, distance) = match preset {
        ForestPreset::Succession => (14.0, 0.66, 0.44, 74.0),
        ForestPreset::StormGap => (6.0, 0.72, 0.70, 64.0),
        ForestPreset::Plantation => (8.0, 0.58, 0.42, 48.0),
    };
    OrbitCamera {
        target: Vec3::new(cx, target_y, cz),
        yaw,
        pitch,
        distance,
        fov_y: 46f64.to_radians(),
        near: 0.25,
        far: 340.0,
        min_pitch: -0.45,
        max_pitch: 1.48,
        min_distance: 4.0,
        max_distance: 150.0,
    }
}
