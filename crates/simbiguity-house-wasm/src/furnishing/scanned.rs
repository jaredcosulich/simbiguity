//! Scanned CC0 `.sbmesh` room-slot replacement and procedural fallback meshes
//! for [`crate::furnishing`].

use std::vec::Vec;

use simbiguity_geometry::{Transform, TriMesh};
use simbiguity_math::{Quat, Vec3};
use simbiguity_props::dimensions::{
    CHAIR_BACK_HEIGHT, CHAIR_SEAT_DEPTH, CHAIR_SEAT_HEIGHT, CHAIR_SEAT_WIDTH,
};
use simbiguity_props::{Prop, PropPart};
use simbiguity_render::{Finish, LodLevel, Material, MaterialCache, MeshId, Model, NodeId, Scene};

use crate::furnishing::compact::{compact_box_prop, BoxPart};
use crate::furnishing::fixtures::{resolve_part_material, UploadedProp};
use crate::house_scene::ScannedSlot;

/// Builds a compact wooden dining chair resting on `y = 0` with seat top at
/// [`CHAIR_SEAT_HEIGHT`] via [`compact_box_prop`], matching `furniture::chair`
/// proportions without linking lathe/sweep helpers into the house WASM bridge.
pub(crate) fn compact_chair_prop(seed: u64) -> Prop {
    let wood = if seed % 3 == 0 { "oak" } else { "walnut" };
    let pad_h = 0.026;
    let seat_h = 0.028;
    let seat_top = CHAIR_SEAT_HEIGHT - pad_h;
    let leg_h = seat_top - seat_h * 0.5;
    let lx = CHAIR_SEAT_WIDTH * 0.5 - 0.042;
    let lz = CHAIR_SEAT_DEPTH * 0.5 - 0.042;
    let back_span = CHAIR_BACK_HEIGHT - seat_top;
    let parts: [BoxPart; 10] = [
        (
            [CHAIR_SEAT_WIDTH, seat_h, CHAIR_SEAT_DEPTH],
            [0.0, seat_top - seat_h * 0.5, 0.0],
            wood,
            Finish::Varnished,
            [1.0, 1.0, 1.0],
        ),
        (
            [CHAIR_SEAT_WIDTH - 0.04, pad_h, CHAIR_SEAT_DEPTH - 0.04],
            [0.0, CHAIR_SEAT_HEIGHT - pad_h * 0.5, 0.0],
            "linen",
            Finish::Raw,
            [0.54, 0.50, 0.44],
        ),
        (
            [0.036, leg_h, 0.036],
            [-lx, leg_h * 0.5, lz],
            wood,
            Finish::Varnished,
            [1.0, 1.0, 1.0],
        ),
        (
            [0.036, leg_h, 0.036],
            [lx, leg_h * 0.5, lz],
            wood,
            Finish::Varnished,
            [1.0, 1.0, 1.0],
        ),
        (
            [0.038, leg_h, 0.038],
            [-lx, leg_h * 0.5, -lz],
            wood,
            Finish::Varnished,
            [1.0, 1.0, 1.0],
        ),
        (
            [0.038, leg_h, 0.038],
            [lx, leg_h * 0.5, -lz],
            wood,
            Finish::Varnished,
            [1.0, 1.0, 1.0],
        ),
        (
            [0.036, back_span, 0.034],
            [-lx, seat_top + back_span * 0.5, -lz],
            wood,
            Finish::Varnished,
            [1.0, 1.0, 1.0],
        ),
        (
            [0.036, back_span, 0.034],
            [lx, seat_top + back_span * 0.5, -lz],
            wood,
            Finish::Varnished,
            [1.0, 1.0, 1.0],
        ),
        (
            [CHAIR_SEAT_WIDTH - 0.04, 0.068, 0.028],
            [0.0, CHAIR_BACK_HEIGHT - 0.04, -lz],
            wood,
            Finish::Varnished,
            [1.0, 1.0, 1.0],
        ),
        (
            [CHAIR_SEAT_WIDTH - 0.12, 0.048, 0.022],
            [0.0, seat_top + back_span * 0.52, -lz],
            wood,
            Finish::Varnished,
            [1.0, 1.0, 1.0],
        ),
    ];
    compact_box_prop(&parts, seed)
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

#[inline(never)]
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
/// tabletop scanned CC0 asset kinds in canonical fixture-table order.
#[inline(never)]
pub(crate) fn build_fallback_scanned_props(
    out: &mut Vec<UploadedProp>,
    scene: &mut Scene,
    materials: &mut MaterialCache,
    seed: u64,
) {
    out.push(upload_cylinder_fallback(
        scene,
        materials,
        0.055,
        0.26,
        "porcelain",
        [0.92, 0.90, 0.85],
        seed.wrapping_add(137),
    ));
    out.push(upload_cylinder_fallback(
        scene,
        materials,
        0.038,
        0.25,
        "brass",
        [1.0, 0.96, 0.88],
        seed.wrapping_add(139),
    ));
    out.push(UploadedProp::upload(
        scene,
        materials,
        &clock_fallback_prop(seed.wrapping_add(149)),
        false,
        false,
        true,
    ));
    out.push(upload_cylinder_fallback(
        scene,
        materials,
        0.054,
        0.28,
        "brass",
        [1.0, 0.94, 0.82],
        seed.wrapping_add(151),
    ));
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
