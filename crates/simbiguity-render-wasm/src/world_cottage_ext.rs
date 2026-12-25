//! Cottage exterior shell (plaster walls with doorway/window cutouts, pitched
//! slate gable roof, stone threshold step and chimney) and perimeter wall
//! colliders for [`crate::world_scene`].

use std::vec::Vec;

use simbiguity_geometry::{Transform, TriMesh};
use simbiguity_materials::Finish;
use simbiguity_math::float::sqrt;
use simbiguity_math::{Mat4, Quat, Vec3};
use simbiguity_physics::MeshCollider;
use simbiguity_render::{Level, MaterialCache, Mesh, NodeId, Scene};

use crate::flagship_scene::layout::resolve_prop_material;
use crate::world_pad::COTTAGE_SIZE;

#[inline(never)]
fn append_pad_boxes(dst: &mut TriMesh, pad_y: f64, specs: &[([f32; 3], [f32; 3])]) {
    for &(c, sz) in specs {
        let b = TriMesh::cuboid(Vec3::new(
            f64::from(sz[0]),
            f64::from(sz[1]),
            f64::from(sz[2]),
        ))
        .transformed(&Transform::from_position(Vec3::new(
            f64::from(c[0]),
            pad_y + f64::from(c[1]),
            f64::from(c[2]),
        )));
        dst.append(&b);
    }
}

/// Builds the cottage's exterior walls (matching the front doorway and two side
/// window cutouts), stone threshold step, pitched gable roof, and chimney.
#[inline(never)]
pub(crate) fn build_cottage_exterior(
    scene: &mut Scene,
    materials: &mut MaterialCache,
    level: &mut Level,
    pad_y: f64,
    seed: u64,
    exterior_nodes: &mut Vec<NodeId>,
) {
    let hx = COTTAGE_SIZE.x * 0.5;
    let hy = COTTAGE_SIZE.y;
    let hz = COTTAGE_SIZE.z * 0.5;

    const PLASTER_BOXES: &[([f32; 3], [f32; 3])] = &[
        ([-1.475, 1.50, -2.30], [2.05, 3.0, 0.16]),
        ([1.475, 1.50, -2.30], [2.05, 3.0, 0.16]),
        ([0.0, 2.54, -2.30], [0.90, 0.92, 0.16]),
        ([0.0, 1.50, 2.30], [5.36, 3.0, 0.16]),
        ([-2.60, 1.50, -1.09], [0.16, 3.0, 2.58]),
        ([-2.60, 1.50, 1.94], [0.16, 3.0, 0.88]),
        ([-2.60, 0.425, 0.85], [0.16, 0.85, 1.30]),
        ([-2.60, 2.625, 0.85], [0.16, 0.75, 1.30]),
        ([2.60, 1.50, -1.09], [0.16, 3.0, 2.58]),
        ([2.60, 1.50, 1.94], [0.16, 3.0, 0.88]),
        ([2.60, 0.425, 0.85], [0.16, 0.85, 1.30]),
        ([2.60, 2.625, 0.85], [0.16, 0.75, 1.30]),
        ([0.0, 3.08, 0.0], [5.40, 0.16, 4.78]),
        ([0.0, 3.38, -2.30], [4.10, 0.62, 0.16]),
        ([0.0, 3.84, -2.30], [2.25, 0.42, 0.16]),
        ([0.0, 4.14, -2.30], [0.95, 0.26, 0.16]),
        ([0.0, 3.38, 2.30], [4.10, 0.62, 0.16]),
        ([0.0, 3.84, 2.30], [2.25, 0.42, 0.16]),
        ([0.0, 4.14, 2.30], [0.95, 0.26, 0.16]),
    ];
    let mut plaster = TriMesh::default();
    append_pad_boxes(&mut plaster, pad_y, PLASTER_BOXES);

    let ext_wall_mat = resolve_prop_material(
        materials,
        scene,
        "lime-plaster",
        Finish::Raw,
        [0.86, 0.82, 0.74],
        seed + 61,
        0.0,
        true,
        false,
    );
    let wall_mesh = scene.add_mesh(Mesh::from_trimesh(&plaster));
    let wall_node = scene.add_node(wall_mesh, Mat4::IDENTITY, ext_wall_mat);
    level.place_outside(wall_node);
    exterior_nodes.push(wall_node);

    let mut roof = TriMesh::default();
    let (eave_x, eave_z) = (hx + 0.48, hz + 0.45);
    let slope_len = sqrt(eave_x * eave_x + 1.35 * 1.35);
    let pitch = simbiguity_math::float::atan2(1.35, eave_x);
    for sign in [-1.0_f64, 1.0_f64] {
        let slab = TriMesh::cuboid(Vec3::new(slope_len + 0.12, 0.14, eave_z * 2.0)).transformed(
            &Transform {
                position: Vec3::new(sign * eave_x * 0.5, pad_y + hy + 0.68, 0.0),
                rotation: Quat::from_axis_angle(Vec3::Z, -sign * pitch),
                ..Transform::IDENTITY
            },
        );
        roof.append(&slab);
    }
    let roof_mat = resolve_prop_material(
        materials,
        scene,
        "slate",
        Finish::Raw,
        [0.62, 0.64, 0.68],
        seed + 67,
        0.0,
        true,
        false,
    );
    let roof_mesh = scene.add_mesh(Mesh::from_trimesh(&roof));
    let roof_node = scene.add_node(roof_mesh, Mat4::IDENTITY, roof_mat);
    level.place_outside(roof_node);
    exterior_nodes.push(roof_node);

    const STONE_BOXES: &[([f32; 3], [f32; 3])] = &[
        ([0.0, -0.02, -2.52], [1.30, 0.06, 0.52]),
        ([1.40, 4.35, 1.35], [0.58, 1.60, 0.58]),
    ];
    let mut stone = TriMesh::default();
    append_pad_boxes(&mut stone, pad_y, STONE_BOXES);
    let stone_mat = resolve_prop_material(
        materials,
        scene,
        "granite",
        Finish::Raw,
        [0.82, 0.80, 0.76],
        seed + 71,
        0.0,
        true,
        false,
    );
    let stone_mesh = scene.add_mesh(Mesh::from_trimesh(&stone));
    let stone_node = scene.add_node(stone_mesh, Mat4::IDENTITY, stone_mat);
    level.place_outside(stone_node);
    exterior_nodes.push(stone_node);
}

/// Adds perimeter wall colliders with an open front doorway so the player
/// walks cleanly through the 0.90 m doorway without clipping through walls.
#[inline(never)]
pub(crate) fn build_cottage_wall_colliders(pad_y: f64, colliders: &mut Vec<MeshCollider>) {
    const WALL_COLS: &[([f32; 3], [f32; 3])] = &[
        ([-1.475, 1.50, -2.28], [2.05, 3.0, 0.16]),
        ([1.475, 1.50, -2.28], [2.05, 3.0, 0.16]),
        ([0.0, 1.50, 2.28], [5.32, 3.0, 0.16]),
        ([-2.58, 1.50, 0.0], [0.16, 3.0, 4.72]),
        ([2.58, 1.50, 0.0], [0.16, 3.0, 4.72]),
    ];
    for &(c, sz) in WALL_COLS {
        let m = TriMesh::cuboid(Vec3::new(
            f64::from(sz[0]),
            f64::from(sz[1]),
            f64::from(sz[2]),
        ))
        .transformed(&Transform::from_position(Vec3::new(
            f64::from(c[0]),
            pad_y + f64::from(c[1]),
            f64::from(c[2]),
        )));
        if let Ok(mc) = MeshCollider::new(m) {
            colliders.push(mc);
        }
    }
}
