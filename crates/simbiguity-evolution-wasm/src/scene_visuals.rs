//! 3D woodland scene-graph construction, procedural bark texture baking, and
//! moth instance-buffer refreshes for [`crate::scene::EvolutionView`].

use std::vec::Vec;

use simbiguity_evolution::{
    bark_lightness_from_soot, Cline, PepperedMoth, Population, PredatorModel,
};
use simbiguity_math::{Mat4, Quat, Vec3};
use simbiguity_plants::SpeciesKind;
use simbiguity_render::{
    BonePaletteId, InstanceSet, Look, LookFlags, Maps, Material, Mesh, Scene, TextureId,
};

use crate::moths::{
    build_moth_instances, build_moth_mesh, build_skinned_moth_mesh, generate_moth_slots,
    moth_wing_palette, MothSlot,
};
use crate::presets::{apply_woodland_lighting, PresetKind};
use crate::textures::{
    bake_bark_texture, bake_floor_texture, create_foliage_texture,
    create_peppered_moth_wing_texture, create_solid_srgb_texture, create_srgb_texture,
    BARK_TEX_SIZE, FLOOR_TEX_SIZE,
};
use crate::woodland::{build_ground_mesh, build_tree_mesh, woodland_placements, TrunkPlacement};

/// Built 3D woodland scene and asset handles owned by [`crate::scene::EvolutionView`].
pub(crate) struct WoodlandSceneAssets {
    pub scene: Scene,
    pub bark_textures: Vec<(TextureId, SpeciesKind, u64)>,
    pub floor_tex: TextureId,
    pub moth_set_idx: usize,
    pub eaten_set_idx: usize,
    pub hero_moth_palette: BonePaletteId,
    pub slots: Vec<MothSlot>,
    pub placements: Vec<TrunkPlacement>,
}

/// Builds the PBR woodland scene graph (ground, Birch/Oak trunks, overhead
/// canopy crowns, bark/floor textures, moth resting slots, and instanced moth
/// sets).
pub(crate) fn build_woodland_scene(is_cline: bool) -> WoodlandSceneAssets {
    let mut scene = Scene::new();
    Look::teaching(LookFlags::ALL.without_probes()).apply_to_scene(&mut scene);

    let placements = woodland_placements(is_cline);
    let (birch_mesh, birch_segs) = build_tree_mesh(SpeciesKind::Birch, 101);
    let (oak_mesh, oak_segs) = build_tree_mesh(SpeciesKind::Oak, 202);
    let birch_mesh_id = scene.add_mesh(birch_mesh);
    let oak_mesh_id = scene.add_mesh(oak_mesh);
    let ground_mesh_id = scene.add_mesh(build_ground_mesh());
    let canopy_mesh_id = scene.add_mesh(Mesh::sphere(1.0, 10, 12));
    let moth_mesh_id = scene.add_mesh(build_moth_mesh());
    let (skinned_moth_m, skinned_moth_s) = build_skinned_moth_mesh();
    let skinned_moth_id = scene.add_skinned_mesh(skinned_moth_m, skinned_moth_s);
    let hero_moth_palette = scene.add_bone_palette(moth_wing_palette(0.08));

    let mut bark_textures = Vec::new();
    if is_cline {
        for band in 0..6 {
            let tid = create_srgb_texture(&mut scene, BARK_TEX_SIZE);
            let sp = if band % 2 == 0 {
                SpeciesKind::Birch
            } else {
                SpeciesKind::Oak
            };
            bark_textures.push((tid, sp, 700 + band as u64 * 37));
        }
    } else {
        let birch_tex = create_srgb_texture(&mut scene, BARK_TEX_SIZE);
        let oak_tex = create_srgb_texture(&mut scene, BARK_TEX_SIZE);
        bark_textures.push((birch_tex, SpeciesKind::Birch, 701));
        bark_textures.push((oak_tex, SpeciesKind::Oak, 809));
    }
    let floor_tex = create_srgb_texture(&mut scene, FLOOR_TEX_SIZE);
    let birch_foliage_tex = create_foliage_texture(&mut scene, SpeciesKind::Birch, 1201);
    let oak_foliage_tex = create_foliage_texture(&mut scene, SpeciesKind::Oak, 1307);
    let moth_wing_tex = create_peppered_moth_wing_texture(&mut scene, 4249);
    let eaten_wing_tex = create_solid_srgb_texture(&mut scene, [1.0, 0.94, 0.80]);

    let floor_mat = Material::textured(
        Maps {
            albedo: Some(floor_tex),
            ..Maps::NONE
        },
        0.94,
        0.0,
    );
    scene.add_node(ground_mesh_id, Mat4::IDENTITY, floor_mat);

    for tr in &placements {
        let mesh_id = if tr.species == SpeciesKind::Birch {
            birch_mesh_id
        } else {
            oak_mesh_id
        };
        let tex_id = bark_textures[tr.band.min(bark_textures.len() - 1)].0;
        let mat = Material::textured(
            Maps {
                albedo: Some(tex_id),
                ..Maps::NONE
            },
            0.88,
            0.0,
        );
        let xf = Mat4::translation(tr.position)
            * Mat4::rotation(Quat::from_axis_angle(Vec3::Y, tr.yaw))
            * Mat4::scale(Vec3::new(tr.scale, tr.scale, tr.scale));
        scene.add_node(mesh_id, xf, mat);

        let crown_tex = if tr.species == SpeciesKind::Birch {
            birch_foliage_tex
        } else {
            oak_foliage_tex
        };
        let crown_mat = Material::textured(
            Maps {
                albedo: Some(crown_tex),
                ..Maps::NONE
            },
            0.90,
            0.0,
        );
        let crown_xf = Mat4::translation(tr.position + Vec3::new(0.0, 5.25 * tr.scale, 0.0))
            * Mat4::scale(Vec3::new(1.35 * tr.scale, 0.82 * tr.scale, 1.25 * tr.scale));
        scene.add_node(canopy_mesh_id, crown_xf, crown_mat);
    }

    let slots = generate_moth_slots(&placements, &birch_segs, &oak_segs, 4242);

    let moth_mat = Material::textured(
        Maps {
            albedo: Some(moth_wing_tex),
            ..Maps::NONE
        },
        0.78,
        0.0,
    );
    let moth_set_idx = scene.add_instance_set(InstanceSet {
        mesh: moth_mesh_id,
        material: moth_mat,
        transforms: Vec::new(),
        lods: Vec::new(),
        impostor: None,
        casts_shadow: false,
    });
    let eaten_mat = Material::textured(
        Maps {
            albedo: Some(eaten_wing_tex),
            ..Maps::NONE
        },
        0.55,
        0.0,
    );
    let eaten_set_idx = scene.add_instance_set(InstanceSet {
        mesh: moth_mesh_id,
        material: eaten_mat,
        transforms: Vec::new(),
        lods: Vec::new(),
        impostor: None,
        casts_shadow: false,
    });

    add_hero_skinned_moths(
        &mut scene,
        skinned_moth_id,
        moth_wing_tex,
        hero_moth_palette,
        slots.first(),
    );

    WoodlandSceneAssets {
        scene,
        bark_textures,
        floor_tex,
        moth_set_idx,
        eaten_set_idx,
        hero_moth_palette,
        slots,
        placements,
    }
}

/// Places a foreground pair of GPU-skinned moths (pale typica + dark carbonaria)
/// on the first visible trunk slot so camouflage contrast reads clearly.
fn add_hero_skinned_moths(
    scene: &mut Scene,
    skinned_moth_id: simbiguity_render::MeshId,
    moth_wing_tex: TextureId,
    hero_moth_palette: BonePaletteId,
    first_slot: Option<&MothSlot>,
) {
    let Some(slot) = first_slot else {
        return;
    };
    let typica_mat = Material::textured(
        Maps {
            albedo: Some(moth_wing_tex),
            ..Maps::NONE
        },
        0.76,
        0.0,
    )
    .with_tint([0.86, 0.84, 0.78]);
    let carb_mat = Material::textured(
        Maps {
            albedo: Some(moth_wing_tex),
            ..Maps::NONE
        },
        0.74,
        0.0,
    )
    .with_tint([0.055, 0.055, 0.064]);
    let base_xf = Mat4::translation(slot.position)
        * Mat4::rotation(slot.rotation)
        * Mat4::scale(Vec3::new(1.55, 1.55, 1.55));
    let pair_offset = Mat4::translation(Vec3::new(0.0, 0.16, 0.0));
    scene.add_skinned_node(skinned_moth_id, base_xf, typica_mat, hero_moth_palette);
    scene.add_skinned_node(
        skinned_moth_id,
        pair_offset * base_xf,
        carb_mat,
        hero_moth_palette,
    );
}

/// Re-bakes bark and floor textures plus atmospheric lighting for `kind` and `soot`.
pub(crate) fn rebake_woodland_textures(
    scene: &mut Scene,
    bark_textures: &[(TextureId, SpeciesKind, u64)],
    floor_tex: TextureId,
    kind: PresetKind,
    soot: f64,
) {
    if kind == PresetKind::Cline {
        let bands = bark_textures.len().max(1);
        for (i, &(tid, sp, seed)) in bark_textures.iter().enumerate() {
            let frac = i as f64 / (bands.saturating_sub(1).max(1)) as f64;
            let band_soot = 0.94 * (1.0 - frac) + 0.05 * frac;
            bake_bark_texture(scene, tid, sp, band_soot, seed);
        }
        bake_floor_texture(scene, floor_tex, 0.45, 991);
        apply_woodland_lighting(scene, 0.35);
    } else {
        for &(tid, sp, seed) in bark_textures {
            bake_bark_texture(scene, tid, sp, soot, seed);
        }
        bake_floor_texture(scene, floor_tex, soot, 991);
        apply_woodland_lighting(scene, soot);
    }
}

/// Updates the resting-moth and eaten-flutter instance sets on `scene`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn refresh_moth_instances(
    scene: &mut Scene,
    moth_set_idx: usize,
    eaten_set_idx: usize,
    slots: &[MothSlot],
    kind: PresetKind,
    moth: &PepperedMoth,
    drift_pop: &Population,
    cline: &Cline,
    predation: f64,
    dominance: f64,
    drift_visible_lines: usize,
    cline_demes: usize,
) {
    let predator = PredatorModel::new(predation, 0.24).unwrap_or_default();
    let gen = match kind {
        PresetKind::DriftLab => drift_pop.generation(),
        PresetKind::Cline => cline.generation(),
        _ => moth.generation(),
    };

    let (resting, eaten) = match kind {
        PresetKind::DriftLab => build_moth_instances(
            slots,
            &|group| drift_pop.allele_frequency(group % drift_visible_lines),
            &|_| 0.28,
            1.0,
            PredatorModel {
                max_mortality: 0.0,
                discrimination: 0.24,
            },
            gen,
        ),
        PresetKind::Cline => build_moth_instances(
            slots,
            &|group| cline.cline_frequency(group.min(cline_demes - 1)),
            &|group| {
                let frac = group as f64 / (cline_demes - 1) as f64;
                bark_lightness_from_soot(0.94 * (1.0 - frac) + 0.05 * frac)
            },
            dominance,
            predator,
            gen,
        ),
        _ => build_moth_instances(
            slots,
            &|_| moth.carbonaria_allele(),
            &|_| moth.bark_lightness(),
            dominance,
            predator,
            gen,
        ),
    };

    if let Some(set) = scene.instance_sets.get_mut(moth_set_idx) {
        set.transforms = resting;
    }
    if let Some(set) = scene.instance_sets.get_mut(eaten_set_idx) {
        set.transforms = eaten;
    }
}
