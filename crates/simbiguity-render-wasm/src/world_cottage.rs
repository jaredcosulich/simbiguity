//! Cottage architecture, interior prop-kit furnishings, hinged front door,
//! exterior walls/roof and perimeter colliders for [`crate::world_scene`].

use std::vec;
use std::vec::Vec;

use simbiguity_geometry::{Aabb as GeoAabb, Opening, Transform, TriMesh, Wall};
use simbiguity_materials::Finish;
use simbiguity_math::{Mat4, Quat, Vec3};
use simbiguity_physics::MeshCollider;
use simbiguity_props::dimensions::TABLE_HEIGHT;
use simbiguity_props::dress::{dress_room, PlacementSurface, RoomDressingSpec, RoomUse};
use simbiguity_props::room::{DoorSpec, RoomSpec, WindowSpec};
use simbiguity_props::{clutter, furniture, room, Prop};
use simbiguity_render::{CellId, Level, MaterialCache, Mesh, NodeId, Scene};

use crate::flagship_scene::layout::resolve_prop_material;
use crate::world_pad::{COTTAGE_SIZE, DOOR_HEIGHT, DOOR_WIDTH};

#[allow(clippy::too_many_arguments)]
#[inline(never)]
fn add_prop_to_cell(
    scene: &mut Scene,
    materials: &mut MaterialCache,
    level: &mut Level,
    cell: Option<CellId>,
    prop: &Prop,
    tf: &Transform,
    floor_y: f64,
    triplanar: bool,
    colliders: Option<&mut Vec<MeshCollider>>,
    node_log: &mut Vec<NodeId>,
) {
    let placed = prop.transformed(tf);
    for part in &placed.parts {
        if part.mesh.triangle_count() == 0 {
            continue;
        }
        let mesh_id = scene.add_mesh(Mesh::from_trimesh(&part.mesh));
        let is_floor = part.material == "oak" && part.mesh.bounds().max.y <= floor_y + 0.02;
        let mat = resolve_prop_material(
            materials,
            scene,
            part.material,
            part.finish,
            part.tint,
            part.seed,
            part.emissive,
            triplanar,
            is_floor,
        );
        let nid = scene.add_node(mesh_id, Mat4::IDENTITY, mat);
        match cell {
            Some(c) => level.place(c, nid),
            None => level.place_outside(nid),
        }
        node_log.push(nid);
    }
    if let Some(cols) = colliders {
        for c in &placed.colliders {
            if let Ok(mc) = MeshCollider::new(c.to_trimesh()) {
                cols.push(mc);
            }
        }
    }
}

/// Builds the cottage room shell and two unglazed side sash windows.
#[allow(clippy::too_many_arguments)]
#[inline(never)]
pub(crate) fn build_cottage_shell(
    scene: &mut Scene,
    materials: &mut MaterialCache,
    level: &mut Level,
    cell: CellId,
    pad_y: f64,
    seed: u64,
    colliders: &mut Vec<MeshCollider>,
    interior_nodes: &mut Vec<NodeId>,
) {
    let hx = COTTAGE_SIZE.x * 0.5;
    let floor_tf = Transform::from_position(Vec3::new(0.0, pad_y, 0.0));
    let room_spec = RoomSpec {
        size: COTTAGE_SIZE,
        openings: vec![
            Opening {
                wall: Wall::MinusZ,
                centre: 0.0,
                bottom: 0.0,
                width: DOOR_WIDTH,
                height: DOOR_HEIGHT,
            },
            Opening {
                wall: Wall::MinusX,
                centre: 0.85,
                bottom: 0.85,
                width: 1.30,
                height: 1.40,
            },
            Opening {
                wall: Wall::PlusX,
                centre: 0.85,
                bottom: 0.85,
                width: 1.30,
                height: 1.40,
            },
        ],
        floor_material: "oak",
        wall_material: "lime-plaster",
        ceiling_material: "lime-plaster",
        trim_material: "pine",
        skirting: true,
        picture_rail: true,
        cornice: true,
        wear_cells: None,
    };
    if let Ok(shell) = room::room_shell(&room_spec, seed) {
        add_prop_to_cell(
            scene,
            materials,
            level,
            Some(cell),
            &shell,
            &floor_tf,
            pad_y,
            true,
            Some(colliders),
            interior_nodes,
        );
    }

    let win_spec = WindowSpec {
        width: 1.30,
        height: 1.40,
        depth: 0.16,
        panes_x: 2,
        panes_y: 2,
        glazed: false,
        shutters: false,
    };
    if let Ok(win_asm) = room::window_assembly(win_spec, seed + 3) {
        let win_prop = win_asm.to_prop();
        let west_tf = Transform {
            position: Vec3::new(-hx, pad_y + 1.55, 0.85),
            rotation: Quat::from_axis_angle(Vec3::Y, core::f64::consts::FRAC_PI_2),
            ..Transform::IDENTITY
        };
        let east_tf = Transform {
            position: Vec3::new(hx, pad_y + 1.55, 0.85),
            rotation: Quat::from_axis_angle(Vec3::Y, -core::f64::consts::FRAC_PI_2),
            ..Transform::IDENTITY
        };
        for tf in [west_tf, east_tf] {
            add_prop_to_cell(
                scene,
                materials,
                level,
                Some(cell),
                &win_prop,
                &tf,
                pad_y,
                true,
                Some(colliders),
                interior_nodes,
            );
        }
    }
}

/// Furnishes the cottage with rug, writing table, chair, bookcase, chest of
/// drawers, ceiling pendant lamp, and deterministic study clutter.
#[allow(clippy::too_many_arguments)]
#[inline(never)]
pub(crate) fn build_cottage_furniture(
    scene: &mut Scene,
    materials: &mut MaterialCache,
    level: &mut Level,
    cell: CellId,
    pad_y: f64,
    seed: u64,
    colliders: &mut Vec<MeshCollider>,
    interior_nodes: &mut Vec<NodeId>,
) {
    let hx = COTTAGE_SIZE.x * 0.5;
    let hz = COTTAGE_SIZE.z * 0.5;
    if let Ok(rug) = clutter::rug(2.20, 1.70, seed + 11) {
        let tf = Transform::from_position(Vec3::new(0.0, pad_y, 0.25));
        add_prop_to_cell(
            scene,
            materials,
            level,
            Some(cell),
            &rug,
            &tf,
            pad_y,
            false,
            None,
            interior_nodes,
        );
    }

    let (table_x, table_z) = (-1.72, 0.85);
    if let Ok(tbl) = furniture::table(1.26, 0.68, TABLE_HEIGHT, seed + 17) {
        let tf = Transform {
            position: Vec3::new(table_x, pad_y, table_z),
            rotation: Quat::from_axis_angle(Vec3::Y, core::f64::consts::FRAC_PI_2),
            ..Transform::IDENTITY
        };
        add_prop_to_cell(
            scene,
            materials,
            level,
            Some(cell),
            &tbl,
            &tf,
            pad_y,
            true,
            Some(colliders),
            interior_nodes,
        );
    }
    let ch = furniture::chair(seed + 23);
    let ch_tf = Transform {
        position: Vec3::new(-1.12, pad_y, 0.85),
        rotation: Quat::from_axis_angle(Vec3::Y, -core::f64::consts::FRAC_PI_2 + 0.15),
        ..Transform::IDENTITY
    };
    add_prop_to_cell(
        scene,
        materials,
        level,
        Some(cell),
        &ch,
        &ch_tf,
        pad_y,
        true,
        Some(colliders),
        interior_nodes,
    );

    let (shelf_x, shelf_z) = (hx - 0.20, -0.85);
    if let Ok(sh) = furniture::shelf(1.15, 0.32, 1.98, 4, true, seed + 29) {
        let tf = Transform {
            position: Vec3::new(shelf_x, pad_y, shelf_z),
            rotation: Quat::from_axis_angle(Vec3::Y, -core::f64::consts::FRAC_PI_2),
            ..Transform::IDENTITY
        };
        add_prop_to_cell(
            scene,
            materials,
            level,
            Some(cell),
            &sh,
            &tf,
            pad_y,
            true,
            Some(colliders),
            interior_nodes,
        );
    }
    if let Ok(chest) = furniture::chest_of_drawers(seed + 37) {
        let tf = Transform {
            position: Vec3::new(1.50, pad_y, hz - 0.32),
            rotation: Quat::from_axis_angle(Vec3::Y, core::f64::consts::PI),
            ..Transform::IDENTITY
        };
        add_prop_to_cell(
            scene,
            materials,
            level,
            Some(cell),
            &chest.to_prop(),
            &tf,
            pad_y,
            true,
            Some(colliders),
            interior_nodes,
        );
    }
    build_cottage_lamp_and_clutter(
        scene,
        materials,
        level,
        cell,
        pad_y,
        seed,
        (table_x, table_z),
        (shelf_x, shelf_z),
        interior_nodes,
    );
}

#[allow(clippy::too_many_arguments)]
#[inline(never)]
fn build_cottage_lamp_and_clutter(
    scene: &mut Scene,
    materials: &mut MaterialCache,
    level: &mut Level,
    cell: CellId,
    pad_y: f64,
    seed: u64,
    table_xz: (f64, f64),
    shelf_xz: (f64, f64),
    interior_nodes: &mut Vec<NodeId>,
) {
    let hz = COTTAGE_SIZE.z * 0.5;
    let lamp_cord = TriMesh::cylinder(0.012, 0.35, 8).transformed(&Transform::from_position(
        Vec3::new(0.0, pad_y + 2.82, 0.25),
    ));
    let lamp_cord_id = scene.add_mesh(Mesh::from_trimesh(&lamp_cord));
    let brass = resolve_prop_material(
        materials,
        scene,
        "brass",
        Finish::Polished,
        [1.0; 3],
        seed + 51,
        0.0,
        false,
        false,
    );
    let cord_node = scene.add_node(lamp_cord_id, Mat4::IDENTITY, brass);
    level.place(cell, cord_node);
    interior_nodes.push(cord_node);

    let lamp_globe = TriMesh::cuboid(Vec3::new(0.24, 0.16, 0.24)).transformed(
        &Transform::from_position(Vec3::new(0.0, pad_y + 2.62, 0.25)),
    );
    let lamp_globe_id = scene.add_mesh(Mesh::from_trimesh(&lamp_globe));
    let glow_mat = resolve_prop_material(
        materials,
        scene,
        "porcelain",
        Finish::Polished,
        [1.0, 0.88, 0.64],
        seed + 53,
        14.0,
        false,
        false,
    );
    let globe_node = scene.add_node(lamp_globe_id, Mat4::IDENTITY, glow_mat);
    level.place(cell, globe_node);
    interior_nodes.push(globe_node);

    let dressing_spec = RoomDressingSpec {
        room_use: RoomUse::Study,
        density: 0.72,
        seed: seed.wrapping_add(73),
        surfaces: vec![
            PlacementSurface::table_top(
                Vec3::new(table_xz.0, pad_y + TABLE_HEIGHT, table_xz.1),
                1.10,
                0.56,
                core::f64::consts::FRAC_PI_2,
            ),
            PlacementSurface::shelf_tier(
                Vec3::new(shelf_xz.0 - 0.02, pad_y + 0.55, shelf_xz.1),
                1.02,
                0.26,
                -core::f64::consts::FRAC_PI_2,
            ),
            PlacementSurface::wall_segment(
                Vec3::new(-0.35, pad_y, hz - 0.02),
                1.80,
                COTTAGE_SIZE.y,
                core::f64::consts::PI,
            ),
        ],
        keep_out: vec![GeoAabb {
            min: Vec3::new(-0.75, pad_y, -hz),
            max: Vec3::new(0.75, pad_y + 2.2, 0.90),
        }],
        allow_scanned: false,
        lit_candles: false,
    };
    let dressing = dress_room(&dressing_spec);
    for (_, prop) in dressing.build_all_procedural_props() {
        add_prop_to_cell(
            scene,
            materials,
            level,
            Some(cell),
            &prop,
            &Transform::IDENTITY,
            pad_y,
            false,
            None,
            interior_nodes,
        );
    }
}

/// Builds the cottage front door frame, inward-swinging leaf, knob and colliders.
#[allow(clippy::too_many_arguments)]
#[inline(never)]
pub(crate) fn build_cottage_door(
    scene: &mut Scene,
    materials: &mut MaterialCache,
    level: &mut Level,
    cell: CellId,
    pad_y: f64,
    seed: u64,
    colliders: &mut Vec<MeshCollider>,
    interior_nodes: &mut Vec<NodeId>,
    exterior_nodes: &mut Vec<NodeId>,
) -> (Vec<NodeId>, Mat4, Mat4, Option<MeshCollider>) {
    let hz = COTTAGE_SIZE.z * 0.5;
    let spec = DoorSpec {
        leaf_width: DOOR_WIDTH - 0.04,
        leaf_height: DOOR_HEIGHT - 0.02,
        leaf_thickness: 0.044,
        frame_depth: 0.16,
        open_angle: 0.0,
    };
    let door_pos = Vec3::new(0.0, pad_y, -hz);
    let closed_tf = Mat4::translation(door_pos);
    let hinge_local = Vec3::new(-spec.leaf_width * 0.5, 0.0, 0.0);
    let open_rot = Quat::from_axis_angle(Vec3::Y, -1.65);
    let open_offset = hinge_local - open_rot.rotate(hinge_local);
    let open_tf = Mat4::translation(door_pos + open_offset) * Mat4::rotation(open_rot);

    let mut leaf_nodes = Vec::new();
    let mut closed_col = None;

    if let Ok(d) = room::door(spec, seed + 7) {
        let leaf_start = d.parts.len().saturating_sub(2);
        for (i, part) in d.parts.iter().enumerate() {
            if part.mesh.triangle_count() == 0 {
                continue;
            }
            let mat = resolve_prop_material(
                materials,
                scene,
                part.material,
                part.finish,
                part.tint,
                part.seed,
                part.emissive,
                true,
                false,
            );
            if i < leaf_start {
                let mesh_id = scene.add_mesh(Mesh::from_trimesh(
                    &part.mesh.transformed(&Transform::from_position(door_pos)),
                ));
                let nid = scene.add_node(mesh_id, Mat4::IDENTITY, mat);
                level.place(cell, nid);
                level.place_outside(nid);
                interior_nodes.push(nid);
                exterior_nodes.push(nid);
            } else {
                let mesh_id = scene.add_mesh(Mesh::from_trimesh(&part.mesh));
                let nid = scene.add_node(mesh_id, open_tf, mat);
                level.place(cell, nid);
                level.place_outside(nid);
                leaf_nodes.push(nid);
            }
        }
        for (i, c) in d.colliders.iter().enumerate() {
            let world_c = c.transformed(&Transform::from_position(door_pos));
            if let Ok(mc) = MeshCollider::new(world_c.to_trimesh()) {
                if i + 1 < d.colliders.len() {
                    colliders.push(mc);
                } else {
                    closed_col = Some(mc);
                }
            }
        }
    }
    (leaf_nodes, closed_tf, open_tf, closed_col)
}
