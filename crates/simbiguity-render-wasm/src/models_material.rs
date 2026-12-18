//! Catalog material inference and part/LOD upload helpers for [`crate::models`].

use std::vec::Vec;

use simbiguity_math::Mat4;
use simbiguity_render::{
    Finish, LodLevel, Material, MaterialCache, Model, Part, PartMaterial, Scene,
};

/// Picks a catalog material id matching an imported part's PBR factors so
/// UV-less models receive realistic procedural textures via triplanar mapping.
pub(crate) fn infer_catalog_id(p: &PartMaterial) -> &'static str {
    if p.metallic >= 0.5 {
        if p.color[0] > p.color[2] * 1.25 {
            "brass"
        } else {
            "brushed-steel"
        }
    } else if p.color[0] > 0.68 && p.color[1] > 0.65 && p.color[2] > 0.60 {
        if p.roughness < 0.5 {
            "marble"
        } else {
            "lime-plaster"
        }
    } else if p.color[0] > p.color[2] * 1.35 && p.color[1] >= p.color[2] {
        if p.color[0] < 0.25 {
            "walnut"
        } else if p.color[0] > 0.52 {
            "pine"
        } else {
            "oak"
        }
    } else {
        "linen"
    }
}

/// Resolves the runtime [`Material`] for part `part_idx` of `model`, honouring
/// explicit `.sbmesh` catalog material bindings first and falling back to
/// triplanar inference for UV-less opaque meshes.
pub(crate) fn resolve_model_part_material(
    scene: &mut Scene,
    materials: &mut MaterialCache,
    model: &Model,
    part_idx: usize,
    part: &Part,
) -> Material {
    if let Some(cat_id) = model.catalog_material(part_idx) {
        let finish = if part.material.roughness < 0.35 {
            Finish::Polished
        } else if cat_id == "oak" || cat_id == "walnut" {
            Finish::Varnished
        } else {
            Finish::Raw
        };
        let resolved = if !part.mesh.has_surface() {
            materials.material_triplanar(scene, cat_id, finish, 0.0, part_idx as u64 + 10)
        } else {
            materials.material(scene, cat_id, finish, 0.0, part_idx as u64 + 10)
        };
        resolved
            .map(|m| {
                m.with_alpha(part.material.alpha)
                    .with_emissive(part.material.emissive)
            })
            .unwrap_or_else(|_| part.material.to_material())
    } else if !part.mesh.has_surface() && part.material.transmission <= 0.0 {
        let cat_id = infer_catalog_id(&part.material);
        let finish = if part.material.roughness < 0.35 {
            Finish::Polished
        } else {
            Finish::Raw
        };
        materials
            .material_triplanar(scene, cat_id, finish, 0.0, part_idx as u64 + 10)
            .map(|m| {
                m.with_alpha(part.material.alpha)
                    .with_emissive(part.material.emissive)
            })
            .unwrap_or_else(|_| part.material.to_material())
    } else {
        part.material.to_material()
    }
}

/// Uploads every non-empty part of `model` together with its embedded `.sbmesh`
/// LOD levels into `scene` and returns `(lod0_mesh, lod_chain, material)` pairs.
#[inline(never)]
pub(crate) fn upload_model_lod_entries(
    scene: &mut Scene,
    materials: &mut MaterialCache,
    model: &Model,
    skip_empty: bool,
) -> Vec<(simbiguity_render::MeshId, Vec<LodLevel>, Material)> {
    let mut entries = Vec::with_capacity(model.parts.len());
    for (part_idx, part) in model.parts.iter().enumerate() {
        if skip_empty && part.mesh.indices.is_empty() {
            continue;
        }
        let id = scene.add_mesh(part.mesh.clone());
        let mut lods = Vec::with_capacity(model.lods.len());
        for level_lod in &model.lods {
            if let Some(lod_part) = level_lod.parts.get(part_idx) {
                if !lod_part.mesh.indices.is_empty() && level_lod.below_pixels > 0.0 {
                    let lod_id = scene.add_mesh(lod_part.mesh.clone());
                    lods.push(LodLevel {
                        mesh: lod_id,
                        below_pixels: f64::from(level_lod.below_pixels),
                    });
                }
            }
        }
        let mat = resolve_model_part_material(scene, materials, model, part_idx, part);
        entries.push((id, lods, mat));
    }
    entries
}

/// Uploads every part of `model` together with any embedded `.sbmesh` LOD
/// levels into `scene` at transform `place`.
pub(crate) fn upload_model_parts(
    scene: &mut Scene,
    materials: &mut MaterialCache,
    model: &Model,
    place: Mat4,
) {
    for (id, lods, mat) in upload_model_lod_entries(scene, materials, model, false) {
        let node_id = scene.add_node(id, place, mat);
        if !lods.is_empty() {
            scene.node_mut(node_id).lod = lods;
        }
    }
}
