//! Deterministic room dressing and CC0 `.sbmesh` slot upgrades for the flagship
//! period room.

use std::vec;
use std::vec::Vec;

use simbiguity_geometry::{Aabb as GeoAabb, Absorber, Transform, TriMesh};
use simbiguity_materials::Finish;
use simbiguity_math::{Quat, Vec3};
use simbiguity_physics::MeshCollider;
use simbiguity_props::dimensions::{
    CHEST_HEIGHT, FIREPLACE_DEPTH, FIREPLACE_HEIGHT, FIREPLACE_WIDTH, TABLE_HEIGHT,
};
use simbiguity_props::dress::{
    dress_room, PlacedItemKind, PlacementSurface, RoomDressing, RoomDressingSpec, RoomUse,
};
use simbiguity_props::{Prop, PropPart};
use simbiguity_render::{MaterialCache, Model, NodeId, Scene};

use super::acoustic::accumulate_prop_absorbers;
use super::layout::place_prop;
use super::ROOM_SIZE;

/// Placement slot in the flagship room eligible for a real CC0 `.sbmesh` asset
/// with its embedded QEM LOD chain, catalog material, and lowest-LOD collider.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct FlagshipScannedSlot {
    pub(super) id: &'static str,
    pub(super) transform: Transform,
    pub(super) fallback_nodes: Vec<NodeId>,
    pub(super) seed: u64,
}

#[inline(never)]
fn fallback_scanned_prop(id: &str, seed: u64) -> Prop {
    const BRASS_VASE: &[[f32; 2]] = &[
        [0.0, 0.0],
        [0.032, 0.0],
        [0.041, 0.07],
        [0.036, 0.15],
        [0.022, 0.21],
        [0.030, 0.25],
        [0.0, 0.25],
    ];
    const BRASS_LANTERN: &[[f32; 2]] = &[
        [0.0, 0.0],
        [0.056, 0.0],
        [0.052, 0.04],
        [0.046, 0.19],
        [0.058, 0.22],
        [0.024, 0.28],
        [0.0, 0.28],
    ];
    const CERAMIC_VASE: &[[f32; 2]] = &[
        [0.0, 0.0],
        [0.042, 0.0],
        [0.062, 0.08],
        [0.058, 0.16],
        [0.032, 0.22],
        [0.038, 0.26],
        [0.0, 0.26],
    ];

    const CLOCK_PROF: &[[f32; 2]] = &[
        [0.0, -0.022],
        [0.052, -0.022],
        [0.056, -0.018],
        [0.056, 0.018],
        [0.052, 0.022],
        [0.0, 0.022],
    ];
    let (profile, mat, tint) = match id {
        "alarm_clock" => (CLOCK_PROF, "brushed-steel", [1.0, 1.0, 1.0]),
        "brass_vase" => (BRASS_VASE, "brass", [1.0, 0.96, 0.88]),
        "brass_lantern" => (BRASS_LANTERN, "brass", [1.0, 0.94, 0.82]),
        _ => (CERAMIC_VASE, "porcelain", [0.92, 0.90, 0.85]),
    };
    let mut pts = Vec::with_capacity(profile.len());
    for &[r, y] in profile {
        pts.push([f64::from(r), f64::from(y)]);
    }
    let mut mesh = TriMesh::lathe(&pts, 14);
    if id == "alarm_clock" {
        mesh = mesh.transformed(&Transform {
            position: Vec3::new(0.0, 0.056, 0.0),
            rotation: Quat::from_axis_angle(Vec3::X, core::f64::consts::FRAC_PI_2),
            ..Transform::IDENTITY
        });
    }
    let mut prop = Prop::new();
    let mut part = PropPart::new(mesh, mat, Finish::Polished, seed);
    part.tint = tint;
    prop.push_part(part);
    prop
}

/// Deterministically dresses open surfaces in the flagship room (fireplace
/// mantel, bookcase crown, chest top and free writing-table zones) via
/// `simbiguity_props::dress::dress_room`. All dressed nodes opt out of static
/// baked lightmap UVs (`baked_lightmap = false`) so existing `.sbbake` atlases
/// remain valid and newly dressed props sample the baked irradiance volume.
#[inline(never)]
pub(super) fn place_dressed_clutter(
    scene: &mut Scene,
    cache: &mut MaterialCache,
    colliders: &mut Vec<MeshCollider>,
    absorbers: &mut Vec<Absorber>,
    seed: u64,
) -> (usize, Vec<FlagshipScannedSlot>) {
    let (hx, hz) = (ROOM_SIZE.x * 0.5, ROOM_SIZE.z * 0.5);
    let surfaces = vec![
        PlacementSurface::mantel(
            Vec3::new(0.0, FIREPLACE_HEIGHT, hz - FIREPLACE_DEPTH * 0.5),
            FIREPLACE_WIDTH - 0.06,
            FIREPLACE_DEPTH - 0.06,
            core::f64::consts::PI,
        ),
        PlacementSurface::mantel(
            Vec3::new(-hx + 0.18, 2.04, -0.35),
            1.12,
            0.28,
            core::f64::consts::FRAC_PI_2,
        ),
        PlacementSurface::mantel(Vec3::new(1.82, CHEST_HEIGHT, -hz + 0.24), 0.84, 0.38, 0.0),
        PlacementSurface::table_top(
            Vec3::new(1.22, TABLE_HEIGHT, -0.15),
            1.28,
            0.64,
            -core::f64::consts::FRAC_PI_2,
        ),
    ];

    const KEEP_OUTS: &[([f32; 3], [f32; 3], u8)] = &[
        ([1.38, 0.20, -0.58], [0.18, 0.25, 0.18], 0),
        ([1.04, 0.08, -0.44], [0.18, 0.14, 0.16], 0),
        ([1.24, 0.08, -0.10], [0.18, 0.14, 0.22], 0),
        ([1.08, 0.06, 0.16], [0.13, 0.10, 0.13], 0),
        ([1.42, 0.16, 0.28], [0.11, 0.18, 0.11], 0),
        ([1.22, 0.06, 0.40], [0.09, 0.08, 0.09], 0),
        ([1.64, 0.14, 0.26], [0.13, 0.18, 0.13], 1),
        ([1.98, 0.05, 0.30], [0.10, 0.08, 0.10], 1),
    ];
    let mut keep_out = Vec::with_capacity(KEEP_OUTS.len());
    for &(c, h, kind) in KEEP_OUTS {
        let (y_base, z_base) = if kind == 0 {
            (TABLE_HEIGHT, 0.0)
        } else {
            (CHEST_HEIGHT, -hz)
        };
        let cv = Vec3::new(
            f64::from(c[0]),
            y_base + f64::from(c[1]),
            z_base + f64::from(c[2]),
        );
        let hv = Vec3::new(f64::from(h[0]), f64::from(h[1]), f64::from(h[2]));
        keep_out.push(GeoAabb {
            min: cv - hv,
            max: cv + hv,
        });
    }

    let dressing = dress_room(&RoomDressingSpec {
        room_use: RoomUse::Study,
        density: 0.70,
        seed: seed.wrapping_add(509),
        surfaces,
        keep_out,
        allow_scanned: true,
        lit_candles: false,
    });

    let mut prop_count = 0usize;
    let mut slots = Vec::new();
    for item in &dressing.items {
        let before = scene.nodes.len();
        match item.kind {
            PlacedItemKind::ScannedAsset { id, .. } => {
                let fb = fallback_scanned_prop(id, item.seed);
                place_prop(scene, cache, colliders, &fb, &item.transform, false, false);
                let mut fallback_nodes = Vec::new();
                for idx in before..scene.nodes.len() {
                    scene.nodes[idx].baked_lightmap = false;
                    fallback_nodes.push(NodeId(idx));
                }
                slots.push(FlagshipScannedSlot {
                    id,
                    transform: item.transform,
                    fallback_nodes,
                    seed: item.seed,
                });
                prop_count += 1;
            }
            _ => {
                if let Some(prop) = RoomDressing::build_procedural_prop(item) {
                    accumulate_prop_absorbers(absorbers, &prop);
                    place_prop(
                        scene,
                        cache,
                        colliders,
                        &prop,
                        &Transform::IDENTITY,
                        false,
                        false,
                    );
                    for idx in before..scene.nodes.len() {
                        scene.nodes[idx].baked_lightmap = false;
                    }
                    prop_count += 1;
                }
            }
        }
    }
    (prop_count, slots)
}

/// Replaces every matching [`FlagshipScannedSlot`] with a decoded CC0 `.sbmesh`
/// [`Model`], attaching its embedded QEM LOD chain, catalog material and
/// lowest-LOD physics collider.
#[inline(never)]
pub(super) fn install_flagship_scanned_model(
    scene: &mut Scene,
    cache: &mut MaterialCache,
    colliders: &mut Vec<MeshCollider>,
    slots: &mut [FlagshipScannedSlot],
    id: &str,
    model: &Model,
) -> usize {
    if model.parts.is_empty() || !slots.iter().any(|s| s.id == id) {
        return 0;
    }

    let part_entries = crate::models_material::upload_model_lod_entries(scene, cache, model, true);
    let base_collider = model.collider_mesh();
    let has_collider = base_collider.triangle_count() > 0;
    let mut upgraded = 0usize;
    for slot in slots.iter_mut() {
        if slot.id != id {
            continue;
        }
        for &old_node in &slot.fallback_nodes {
            if let Some(n) = scene.nodes.get_mut(old_node.0) {
                n.visible = false;
            }
        }
        slot.fallback_nodes.clear();
        let tf_mat = slot.transform.to_mat4();
        for (mesh_id, lods, mat) in &part_entries {
            let node_id = scene.add_node(*mesh_id, tf_mat, *mat);
            let node = scene.node_mut(node_id);
            node.lod = lods.clone();
            node.baked_lightmap = false;
            slot.fallback_nodes.push(node_id);
        }
        if has_collider {
            if let Ok(mc) = MeshCollider::new(base_collider.transformed(&slot.transform)) {
                colliders.push(mc);
            }
        }
        upgraded += 1;
    }
    upgraded
}
