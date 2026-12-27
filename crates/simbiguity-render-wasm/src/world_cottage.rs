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

use crate::flagship_scene::layout::{resolve_part, resolve_prop_material};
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
        let mat = resolve_part(materials, scene, part, triplanar, is_floor);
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

struct CottagePlacer<'a> {
    scene: &'a mut Scene,
    materials: &'a mut MaterialCache,
    level: &'a mut Level,
    cell: CellId,
    pad_y: f64,
    interior_nodes: &'a mut Vec<NodeId>,
}

impl CottagePlacer<'_> {
    #[inline(never)]
    fn place_at(
        &mut self,
        prop: &Prop,
        pos: [f32; 3],
        yaw: f32,
        triplanar: bool,
        colliders: Option<&mut Vec<MeshCollider>>,
    ) {
        let position = Vec3::new(
            f64::from(pos[0]),
            self.pad_y + f64::from(pos[1]),
            f64::from(pos[2]),
        );
        let tf = if yaw == 0.0 {
            Transform::from_position(position)
        } else {
            Transform {
                position,
                rotation: Quat::from_axis_angle(Vec3::Y, f64::from(yaw)),
                ..Transform::IDENTITY
            }
        };
        add_prop_to_cell(
            self.scene,
            self.materials,
            self.level,
            Some(self.cell),
            prop,
            &tf,
            self.pad_y,
            triplanar,
            colliders,
            self.interior_nodes,
        );
    }

    #[inline(never)]
    fn place_res(
        &mut self,
        res: Result<Prop, simbiguity_props::PropError>,
        pos: [f32; 3],
        yaw: f32,
        triplanar: bool,
        colliders: Option<&mut Vec<MeshCollider>>,
    ) {
        if let Ok(prop) = res {
            self.place_at(&prop, pos, yaw, triplanar, colliders);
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
    let hx = (COTTAGE_SIZE.x * 0.5) as f32;
    let mut p = CottagePlacer {
        scene,
        materials,
        level,
        cell,
        pad_y,
        interior_nodes,
    };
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
    p.place_res(
        room::room_shell(&room_spec, seed),
        [0.0; 3],
        0.0,
        true,
        Some(colliders),
    );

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
        let half_pi = core::f32::consts::FRAC_PI_2;
        for (x, yaw) in [(-hx, half_pi), (hx, -half_pi)] {
            p.place_at(&win_prop, [x, 1.55, 0.85], yaw, true, Some(colliders));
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
    let (table_x, table_z) = (-1.72, 0.85);
    let (shelf_x, shelf_z) = (hx - 0.20, -0.85);
    let half_pi = core::f32::consts::FRAC_PI_2;
    let mut p = CottagePlacer {
        scene,
        materials,
        level,
        cell,
        pad_y,
        interior_nodes,
    };
    p.place_res(
        clutter::rug(2.20, 1.70, seed + 11),
        [0.0, 0.0, 0.25],
        0.0,
        false,
        None,
    );
    p.place_res(
        furniture::table(1.26, 0.68, TABLE_HEIGHT, seed + 17),
        [table_x as f32, 0.0, table_z as f32],
        half_pi,
        true,
        Some(colliders),
    );
    let ch = furniture::chair(seed + 23);
    p.place_at(
        &ch,
        [-1.12, 0.0, 0.85],
        -half_pi + 0.15,
        true,
        Some(colliders),
    );
    p.place_res(
        furniture::shelf(1.15, 0.32, 1.98, 4, true, seed + 29),
        [shelf_x as f32, 0.0, shelf_z as f32],
        -half_pi,
        true,
        Some(colliders),
    );
    p.place_res(
        furniture::chest_of_drawers(seed + 37).map(|c| c.to_prop()),
        [1.50, 0.0, (hz - 0.32) as f32],
        core::f32::consts::PI,
        true,
        Some(colliders),
    );
    build_cottage_lamp_and_clutter(
        p.scene,
        p.materials,
        p.level,
        cell,
        pad_y,
        seed,
        (table_x, table_z),
        (shelf_x, shelf_z),
        p.interior_nodes,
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
    let lamp_cord_id = scene.add_mesh(Mesh::from_trimesh(&TriMesh::cylinder(0.012, 0.35, 8)));
    let lamp_globe_id = scene.add_mesh(Mesh::from_trimesh(&TriMesh::cuboid(Vec3::new(
        0.24, 0.16, 0.24,
    ))));
    for (mesh_id, y, mat_id, tint, seed_off, em) in [
        (lamp_cord_id, 2.82, "brass", [1.0; 3], 51u64, 0.0f32),
        (
            lamp_globe_id,
            2.62,
            "porcelain",
            [1.0, 0.88, 0.64],
            53,
            14.0,
        ),
    ] {
        let mat = resolve_prop_material(
            materials,
            scene,
            mat_id,
            Finish::Polished,
            tint,
            seed + seed_off,
            em,
            false,
            false,
        );
        let nid = scene.add_node(
            mesh_id,
            Mat4::translation(Vec3::new(0.0, pad_y + y, 0.25)),
            mat,
        );
        level.place(cell, nid);
        interior_nodes.push(nid);
    }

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
            let mat = resolve_part(materials, scene, part, true, false);
            let is_leaf = i >= leaf_start;
            let mesh_id = scene.add_mesh(Mesh::from_trimesh(&part.mesh));
            let nid = scene.add_node(mesh_id, if is_leaf { open_tf } else { closed_tf }, mat);
            level.place(cell, nid);
            level.place_outside(nid);
            if is_leaf {
                leaf_nodes.push(nid);
            } else {
                interior_nodes.push(nid);
                exterior_nodes.push(nid);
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
