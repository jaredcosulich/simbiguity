//! Scanned CC0 `.sbmesh` room-slot replacement and procedural fallback meshes
//! for [`crate::furnishing`].

use std::vec::Vec;

use simbiguity_geometry::{Transform, TriMesh};
use simbiguity_math::{Quat, Vec3};
use simbiguity_props::{Prop, PropPart};
use simbiguity_render::{Finish, LodLevel, Material, MaterialCache, MeshId, Model, NodeId, Scene};

use crate::furnishing::fixtures::{resolve_part_material, UploadedProp};
use crate::house_scene::ScannedSlot;

/// Pre-uploaded procedural stand-ins shown until CC0 `.sbmesh` models load.
pub(crate) struct FallbackProps {
    pub(crate) ceramic_vase: UploadedProp,
    pub(crate) brass_vase: UploadedProp,
    pub(crate) alarm_clock: UploadedProp,
    pub(crate) brass_lantern: UploadedProp,
}

/// Builds a compact procedural cylinder stand-in prop (resting flush on `y = 0`)
/// used for ~50 ms until the corresponding CC0 `.sbmesh` asset loads.
pub(crate) fn cylinder_fallback_prop(
    radius: f64,
    height: f64,
    material: &'static str,
    finish: Finish,
    tint: [f32; 3],
    seed: u64,
) -> Prop {
    let mut prop = Prop::new();
    let mesh = TriMesh::cylinder(radius, height, 12)
        .transformed(&Transform::from_position(Vec3::new(0.0, height * 0.5, 0.0)));
    prop.push_part(PropPart::new(mesh, material, finish, seed).with_tint(tint));
    prop
}

/// Builds a compact procedural twin-bell alarm clock stand-in (resting flush on
/// `y = 0`) used until `alarm_clock.sbmesh` loads.
pub(crate) fn clock_fallback_prop(seed: u64) -> Prop {
    let mut prop = Prop::new();
    let body = TriMesh::cylinder(0.056, 0.044, 12).transformed(&Transform {
        position: Vec3::new(0.0, 0.056, 0.0),
        rotation: Quat::from_axis_angle(Vec3::X, core::f64::consts::FRAC_PI_2),
        ..Transform::IDENTITY
    });
    prop.push_part(PropPart::new(body, "brushed-steel", Finish::Polished, seed));
    let mut bells_all = TriMesh::sphere(0.022, 6, 8)
        .transformed(&Transform::from_position(Vec3::new(-0.04, 0.114, 0.0)));
    bells_all.append(
        &TriMesh::sphere(0.022, 6, 8)
            .transformed(&Transform::from_position(Vec3::new(0.04, 0.114, 0.0))),
    );
    prop.push_part(PropPart::new(
        bells_all,
        "brass",
        Finish::Polished,
        seed + 1,
    ));
    prop
}

fn upload_cylinder_fallback(
    scene: &mut Scene,
    materials: &mut MaterialCache,
    radius: f64,
    height: f64,
    material: &'static str,
    tint: [f32; 3],
    seed: u64,
) -> UploadedProp {
    let prop = cylinder_fallback_prop(radius, height, material, Finish::Polished, tint, seed);
    let mid = TriMesh::cylinder(radius, height, 6)
        .transformed(&Transform::from_position(Vec3::new(0.0, height * 0.5, 0.0)));
    UploadedProp::upload_merged(scene, materials, &prop, false, true, Some((&mid, 18.0)))
}

/// Builds and uploads the lightweight procedural stand-ins for the four
/// tabletop scanned CC0 asset kinds.
#[inline(never)]
pub(crate) fn build_fallback_scanned_props(
    scene: &mut Scene,
    materials: &mut MaterialCache,
    seed: u64,
) -> FallbackProps {
    let ceramic_vase = upload_cylinder_fallback(
        scene,
        materials,
        0.055,
        0.26,
        "porcelain",
        [0.92, 0.90, 0.85],
        seed.wrapping_add(137),
    );
    let brass_vase = upload_cylinder_fallback(
        scene,
        materials,
        0.038,
        0.25,
        "brass",
        [1.0, 0.96, 0.88],
        seed.wrapping_add(139),
    );
    let alarm_clock = UploadedProp::upload(
        scene,
        materials,
        &clock_fallback_prop(seed.wrapping_add(149)),
        false,
        false,
        true,
    );
    let brass_lantern = upload_cylinder_fallback(
        scene,
        materials,
        0.054,
        0.28,
        "brass",
        [1.0, 0.94, 0.82],
        seed.wrapping_add(151),
    );
    FallbackProps {
        ceramic_vase,
        brass_vase,
        alarm_clock,
        brass_lantern,
    }
}

/// Uploads a decoded CC0 `.sbmesh` [`Model`] (its LOD0 parts, embedded LOD
/// chain and catalog materials) and replaces every matching [`ScannedSlot`]
/// across all rooms in the house. Returns the number of upgraded placements.
#[allow(clippy::too_many_arguments)]
#[inline(never)]
pub(crate) fn install_scanned_model(
    scene: &mut Scene,
    level: &mut simbiguity_render::portals::Level,
    materials: &mut MaterialCache,
    lod_nodes: &mut Vec<NodeId>,
    scanned_slots: &mut [ScannedSlot],
    prop_colliders: &mut Vec<TriMesh>,
    id: &str,
    model: &Model,
) -> usize {
    if model.parts.is_empty() {
        return 0;
    }
    let matching_indices: Vec<usize> = scanned_slots
        .iter()
        .enumerate()
        .filter_map(|(i, slot)| (slot.id == id).then_some(i))
        .collect();
    if matching_indices.is_empty() {
        return 0;
    }

    let part_entries = upload_model_parts(scene, materials, model);
    let base_collider = model.collider.as_ref().filter(|c| c.triangle_count() > 0);

    let mut upgraded = 0usize;
    for slot_idx in matching_indices {
        let slot = &mut scanned_slots[slot_idx];
        for &old_node in &slot.fallback_nodes {
            if let Some(n) = scene.nodes.get_mut(old_node.0) {
                n.visible = false;
            }
        }
        slot.fallback_nodes.clear();
        for (mesh_id, lods, mat) in &part_entries {
            let n = scene.add_node(*mesh_id, slot.transform, *mat);
            if !lods.is_empty() {
                scene.node_mut(n).lod = lods.clone();
                lod_nodes.push(n);
            }
            level.place(slot.room, n);
            slot.fallback_nodes.push(n);
        }
        if let Some(col) = base_collider {
            prop_colliders.push(col.clone());
        }
        upgraded += 1;
    }
    upgraded
}

#[inline(never)]
fn upload_model_parts(
    scene: &mut Scene,
    materials: &mut MaterialCache,
    model: &Model,
) -> Vec<(MeshId, Vec<LodLevel>, Material)> {
    let mut part_entries = Vec::with_capacity(model.parts.len());
    for (part_idx, part) in model.parts.iter().enumerate() {
        if part.mesh.indices.is_empty() {
            continue;
        }
        let lod0_id = scene.add_mesh(part.mesh.clone());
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
        let mat = if let Some(cat_id) = model.catalog_material(part_idx) {
            let finish = if part.material.roughness < 0.35 {
                Finish::Polished
            } else if cat_id == "oak" || cat_id == "walnut" {
                Finish::Varnished
            } else {
                Finish::Raw
            };
            let triplanar = !part.mesh.has_surface();
            let mut m = resolve_part_material(
                scene,
                materials,
                cat_id,
                finish,
                [1.0; 3],
                (part_idx as u64 + 1) * 37,
                part.material.emissive,
                triplanar,
            );
            m = m.with_alpha(part.material.alpha);
            m
        } else {
            part.material.to_material()
        };
        part_entries.push((lod0_id, lods, mat));
    }
    part_entries
}
