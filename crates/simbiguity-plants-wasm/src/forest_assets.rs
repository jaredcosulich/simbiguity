//! Crown, branch-skeleton, bark/foliage texture, scanned `.sbtex` binding,
//! octahedral impostor, fallen-log, and camera asset setup for
//! [`crate::forest_scene::ForestScene`].

use std::vec;
use std::vec::Vec;

use simbiguity_math::{Quat, Vec3};
use simbiguity_plants::{
    forest::{species_index, SPECIES_COUNT},
    Forest, LeafOptics, SpeciesKind,
};
use simbiguity_render::{
    catalog_material::{MaterialSource, TextureBinding, TextureRecipe},
    Impostor, InstanceSet, InstanceTransform, LodLevel, Maps, Material, MeshId, OrbitCamera, Scene,
};

use crate::forest::ForestPreset;
use crate::forest_foliage_tex::build_foliage_packed_textures;
use crate::forest_meshes::build_crown_meshes;
use crate::forest_terrain::hillside_height;
use crate::forest_textures::build_bark_packed_textures;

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

/// Registered mesh, impostor, and packed CC0 material map IDs shared across species sets.
pub(crate) struct CrownAssets {
    pub(crate) species_lod0: [MeshId; SPECIES_COUNT],
    pub(crate) species_lod1: [MeshId; SPECIES_COUNT],
    pub(crate) species_wood_lod0: [MeshId; SPECIES_COUNT],
    pub(crate) species_wood_lod1: [MeshId; SPECIES_COUNT],
    pub(crate) species_impostors: [Option<Impostor>; SPECIES_COUNT],
    pub(crate) bare_branch_lod0: MeshId,
    pub(crate) bare_branch_lod1: MeshId,
    pub(crate) trunk0: MeshId,
    pub(crate) trunk1: MeshId,
    pub(crate) fallen_mesh: MeshId,
    pub(crate) broadleaf_maps: Maps,
    pub(crate) conifer_maps: Maps,
    pub(crate) bark_maps: Maps,
}

/// Builds a physically based two-sided alpha-cutout foliage material with thin-leaf
/// transmission, microfibre sheen, and packed scanned detail maps.
pub(crate) fn foliage_material(maps: Maps, optics: LeafOptics, conifer: bool) -> Material {
    let sheen = if conifer {
        [0.05, 0.09, 0.04]
    } else {
        [0.08, 0.11, 0.04]
    };
    Material::textured(maps, 1.0, 0.0)
        .with_tint(optics.reflectance_rgb)
        .with_alpha_cutoff(0.45)
        .with_double_sided(true)
        .with_transmission_diffuse(optics.transmission_diffuse.clamp(0.28, 0.72))
        .with_sheen(sheen, 0.80)
}

/// Builds a furrowed bark material using the packed CC0 bark texture set.
pub(crate) fn bark_material(maps: Maps) -> Material {
    Material::textured(maps, 1.0, 0.0)
}

/// Registers packed 3-texture fallback sets + progressive CC0 `.sbtex` streaming
/// bindings for broadleaf foliage, conifer boughs, and furrowed bark.
#[inline(never)]
fn register_foliage_and_bark_textures(
    scene: &mut Scene,
) -> (
    simbiguity_render::Texture,
    simbiguity_render::Texture,
    Maps,
    Maps,
    Maps,
) {
    let (broad_alb_tex, broad_surf_tex, broad_det_tex) = build_foliage_packed_textures(64, false);
    let (conif_alb_tex, conif_surf_tex, conif_det_tex) = build_foliage_packed_textures(64, true);
    let (bark_alb_tex, bark_surf_tex, bark_det_tex) = build_bark_packed_textures(64);

    let broad_alb_id = scene.add_texture(broad_alb_tex.clone());
    let broad_surf_id = scene.add_texture(broad_surf_tex);
    let broad_det_id = scene.add_texture(broad_det_tex);

    let conif_alb_id = scene.add_texture(conif_alb_tex.clone());
    let conif_surf_id = scene.add_texture(conif_surf_tex);
    let conif_det_id = scene.add_texture(conif_det_tex);

    let bark_alb_id = scene.add_texture(bark_alb_tex);
    let bark_surf_id = scene.add_texture(bark_surf_tex);
    let bark_det_id = scene.add_texture(bark_det_tex);

    let specs = [
        (
            broad_alb_id,
            broad_surf_id,
            broad_det_id,
            "foliage",
            TextureRecipe::Linen,
            0xF011_A6E0u64,
            0.45,
        ),
        (
            conif_alb_id,
            conif_surf_id,
            conif_det_id,
            "conifer",
            TextureRecipe::Linen,
            0xC041_FE20u64,
            0.45,
        ),
        (
            bark_alb_id,
            bark_surf_id,
            bark_det_id,
            "bark",
            TextureRecipe::Oak,
            0xBA2C_0001u64,
            0.80,
        ),
    ];
    for (albedo, surface, detail, name, recipe, seed, tile_metres) in specs {
        scene.texture_bindings.push(TextureBinding {
            albedo,
            surface,
            detail,
            source: MaterialSource::Scanned(name),
            recipe,
            seed,
            initial_size: 64,
            target_size: 512,
            tile_metres,
            max_tier: 512,
        });
    }

    let make_leaf_maps = |alb, surf, det| Maps {
        albedo: Some(alb),
        metal_rough: Some(surf),
        normal: Some(det),
        uv_scale: [1.0, 1.0],
        normal_strength: 0.85,
        packed_surface: true,
        detail_scale: 4.0,
        detail_strength: 0.35,
        ..Maps::NONE
    };
    let broadleaf_maps = make_leaf_maps(broad_alb_id, broad_surf_id, broad_det_id);
    let conifer_maps = make_leaf_maps(conif_alb_id, conif_surf_id, conif_det_id);
    let bark_maps = Maps {
        albedo: Some(bark_alb_id),
        metal_rough: Some(bark_surf_id),
        normal: Some(bark_det_id),
        uv_scale: [1.0, 1.0],
        normal_strength: 0.90,
        packed_surface: true,
        detail_scale: 5.0,
        detail_strength: 0.50,
        macro_variation: 0.10,
        ..Maps::NONE
    };
    (
        broad_alb_tex,
        conif_alb_tex,
        broadleaf_maps,
        conifer_maps,
        bark_maps,
    )
}

/// Bakes one 6×24 octahedral albedo + normal/depth impostor for `mesh_id`.
#[inline(never)]
fn bake_crown_impostor(
    scene: &mut Scene,
    quad_mesh: MeshId,
    white_foliage: &Material,
    mesh_id: MeshId,
    albedo_tex: &simbiguity_render::Texture,
) -> Option<Impostor> {
    let bounds = scene.meshes[mesh_id.0 as usize].bounds();
    let radius = ((bounds.max - bounds.min).length() * 0.5).max(0.50);
    let center_y = (bounds.min.y + bounds.max.y) * 0.5;
    let (alb_atlas, nd_atlas) = Impostor::bake_octahedral_atlases(
        &scene.meshes[mesh_id.0 as usize],
        white_foliage,
        Some(albedo_tex),
        6,
        24,
    );
    let atlas = scene.add_texture(alb_atlas);
    let normal_depth_atlas = scene.add_texture(nd_atlas);
    Some(Impostor {
        atlas,
        normal_depth_atlas: Some(normal_depth_atlas),
        quad_mesh,
        grid: 6,
        radius,
        center_y_offset: center_y,
        below_pixels: 12.0,
    })
}

/// Registers procedural branching tree meshes, leaf-card crowns, packed fallback
/// textures + CC0 `.sbtex` streaming bindings, and baked octahedral normal+depth
/// impostors on `scene`.
#[inline(never)]
pub(crate) fn register_crown_assets(scene: &mut Scene) -> CrownAssets {
    let meshes = build_crown_meshes();
    let (broad_alb_tex, conif_alb_tex, broadleaf_maps, conifer_maps, bark_maps) =
        register_foliage_and_bark_textures(scene);

    let bare0 = scene.add_mesh(meshes.bare.0);
    let bare1 = scene.add_mesh(meshes.bare.1);
    let trunk0 = scene.add_mesh(meshes.trunk.0);
    let trunk1 = scene.add_mesh(meshes.trunk.1);
    let fallen_mesh = scene.add_mesh(meshes.fallen_log);

    let quad_mesh = scene.add_mesh(Impostor::billboard_quad());
    let white_foliage = Material::textured(Maps::NONE, 0.56, 0.0)
        .with_tint([0.96, 0.96, 0.96])
        .with_alpha_cutoff(0.45)
        .with_double_sided(true);

    let groups = [
        (meshes.cone, meshes.wood_cone, true),
        (meshes.ovoid, meshes.wood_ovoid, false),
        (meshes.ellipsoid, meshes.wood_ellipsoid, false),
        (meshes.dome, meshes.wood_dome, false),
    ];
    let mut ids = [(bare0, bare0, bare0, bare0, None::<Impostor>); 4];
    for (gi, (leaf_pair, wood_pair, is_conifer)) in groups.into_iter().enumerate() {
        let l0 = scene.add_mesh(leaf_pair.0);
        let l1 = scene.add_mesh(leaf_pair.1);
        let w0 = scene.add_mesh(wood_pair.0);
        let w1 = scene.add_mesh(wood_pair.1);
        let tex = if is_conifer {
            &conif_alb_tex
        } else {
            &broad_alb_tex
        };
        let imp = bake_crown_impostor(scene, quad_mesh, &white_foliage, l1, tex);
        ids[gi] = (l0, l1, w0, w1, imp);
    }

    let mut species_lod0 = [ids[2].0; SPECIES_COUNT];
    let mut species_lod1 = [ids[2].1; SPECIES_COUNT];
    let mut species_wood_lod0 = [ids[2].2; SPECIES_COUNT];
    let mut species_wood_lod1 = [ids[2].3; SPECIES_COUNT];
    let mut species_impostors: [Option<Impostor>; SPECIES_COUNT] = [None; SPECIES_COUNT];
    for kind in SpeciesKind::ALL {
        let idx = species_index(kind);
        let gi = match crown_shape_for(kind) {
            CrownShape::Cone => 0,
            CrownShape::NarrowOvoid => 1,
            CrownShape::BroadEllipsoid => 2,
            CrownShape::RoundedDome => 3,
        };
        let (l0, l1, w0, w1, imp) = ids[gi];
        species_lod0[idx] = l0;
        species_lod1[idx] = l1;
        species_wood_lod0[idx] = w0;
        species_wood_lod1[idx] = w1;
        species_impostors[idx] = imp;
    }

    CrownAssets {
        species_lod0,
        species_lod1,
        species_wood_lod0,
        species_wood_lod1,
        species_impostors,
        bare_branch_lod0: bare0,
        bare_branch_lod1: bare1,
        trunk0,
        trunk1,
        fallen_mesh,
        broadleaf_maps,
        conifer_maps,
        bark_maps,
    }
}

/// Registers per-species leaf-card crown sets, per-species woody branch-skeleton
/// sets, shared trunk set, and fallen-log set on `scene`.
#[inline(never)]
#[allow(clippy::type_complexity)]
pub(crate) fn register_instance_sets(
    scene: &mut Scene,
    assets: &CrownAssets,
    default_optics: LeafOptics,
) -> ([usize; SPECIES_COUNT], [usize; SPECIES_COUNT], usize, usize) {
    let mut crown_sets = [0usize; SPECIES_COUNT];
    let mut branch_sets = [0usize; SPECIES_COUNT];
    for kind in SpeciesKind::ALL {
        let idx = species_index(kind);
        let is_conifer = kind == SpeciesKind::Pine;
        let maps = if is_conifer {
            assets.conifer_maps
        } else {
            assets.broadleaf_maps
        };
        crown_sets[idx] = scene.add_instance_set(InstanceSet {
            mesh: assets.species_lod0[idx],
            material: foliage_material(maps, default_optics, is_conifer),
            transforms: Vec::new(),
            lods: vec![LodLevel {
                mesh: assets.species_lod1[idx],
                below_pixels: 36.0,
            }],
            impostor: assets.species_impostors[idx],
            casts_shadow: true,
        });
        branch_sets[idx] = scene.add_instance_set(InstanceSet {
            mesh: assets.species_wood_lod0[idx],
            material: bark_material(assets.bark_maps),
            transforms: Vec::new(),
            lods: vec![LodLevel {
                mesh: assets.species_wood_lod1[idx],
                below_pixels: 28.0,
            }],
            impostor: None,
            casts_shadow: true,
        });
    }

    let trunk_set = scene.add_instance_set(InstanceSet {
        mesh: assets.trunk0,
        material: bark_material(assets.bark_maps),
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
        material: bark_material(assets.bark_maps),
        transforms: Vec::new(),
        lods: Vec::new(),
        impostor: None,
        casts_shadow: false,
    });

    (crown_sets, branch_sets, trunk_set, fallen_set)
}

/// Lifts species bark linear RGB relative to the scanned dark-brown bark baseline
/// so silver birch reads pale and oak/beech/pine keep natural rich tone.
pub(crate) fn bark_tint_for(bark: [f32; 3], jitter: f64) -> [f32; 4] {
    let j = (1.0 + jitter * 0.35) as f32;
    [
        ((0.36 + 1.15 * bark[0]) * j).clamp(0.28, 1.45),
        ((0.34 + 1.15 * bark[1]) * j).clamp(0.26, 1.42),
        ((0.30 + 1.15 * bark[2]) * j).clamp(0.22, 1.38),
        1.0,
    ]
}

/// Populates the fallen-log `InstanceSet` resting cleanly on the ground surface
/// (`y = 0` or hillside elevation), gradually mossing over as each log ages.
pub(crate) fn sync_fallen_logs(
    scene: &mut Scene,
    fallen_set: usize,
    forest: &Forest,
    extent: [f64; 2],
    hillside: bool,
) {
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
        let moss_rgb = [0.24_f32, 0.38, 0.14];
        let base_tint = bark_tint_for(bark, 0.0);
        let tint = [
            base_tint[0] + (moss_rgb[0] - base_tint[0]) * moss,
            base_tint[1] + (moss_rgb[1] - base_tint[1]) * moss,
            base_tint[2] + (moss_rgb[2] - base_tint[2]) * moss,
            1.0,
        ];
        let gy = if hillside {
            hillside_height(f.position.x, f.position.z, extent)
        } else {
            0.0
        };
        transforms.push(InstanceTransform {
            translation: Vec3::new(f.position.x, gy, f.position.z),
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
