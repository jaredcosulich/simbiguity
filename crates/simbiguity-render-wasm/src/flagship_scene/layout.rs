//! Prop material resolution, architectural shell, furnishings, and live cloth
//! curtain placement for the flagship period room.

use std::vec;
use std::vec::Vec;

use simbiguity_geometry::{Opening, Transform, TriMesh, Wall};
use simbiguity_materials::Finish;
use simbiguity_math::{Mat4, Quat, Vec3};
use simbiguity_physics::{Cloth, ClothMaterial, Collider, MeshCollider};
use simbiguity_props::dimensions::{
    FIREPLACE_DEPTH, STANDARD_DOOR_HEIGHT, STANDARD_DOOR_WIDTH, TABLE_HEIGHT,
};
use simbiguity_props::room::{DoorSpec, RoomSpec, WindowSpec};
use simbiguity_props::{clutter, furniture, room, Imperfection, Prop};
use simbiguity_render::{catalog_material, Material, MaterialCache, Mesh, MeshId, Scene};

use super::{CLOTH_DT, ROOM_SIZE};

/// Resolves a catalog material from `MaterialCache` with fallback and optional
/// emissive override. Uses triplanar projection for architecture and wooden
/// furniture so world-space planks and grain never stretch.
#[allow(clippy::too_many_arguments)]
#[inline(never)]
pub(crate) fn resolve_prop_material(
    cache: &mut MaterialCache,
    scene: &mut Scene,
    material_id: &str,
    finish: Finish,
    tint: [f32; 3],
    seed: u64,
    emissive: f32,
    triplanar: bool,
    is_floor: bool,
) -> Material {
    let base = if is_floor {
        if material_id == "pine" {
            cache.pine_floorboards(scene, finish, 0.0, seed, true)
        } else {
            cache.floorboards(scene, finish, 0.0, seed, true)
        }
    } else if triplanar {
        cache.material_triplanar(scene, material_id, finish, 0.0, seed)
    } else {
        cache.material(scene, material_id, finish, 0.0, seed)
    };
    let mut mat = base.unwrap_or_else(|_| catalog_material(material_id, finish, 0.0, seed));
    if mat.maps.albedo.is_none()
        && emissive <= 0.0
        && material_id != "glass"
        && material_id != "bottle-glass"
    {
        let fallback_recipe = match material_id {
            "cast-iron" => "slate",
            "porcelain" => "lime-plaster",
            _ => "lime-plaster",
        };
        if let Ok(tex_mat) = cache.material(scene, fallback_recipe, Finish::Raw, 0.0, seed) {
            mat.maps = tex_mat.maps;
        }
    }
    mat = mat.with_tint(tint);
    if mat.is_transmissive() && tint != [1.0, 1.0, 1.0] {
        mat = mat.with_attenuation(tint, 0.03);
    }
    if emissive > 0.0 {
        mat = mat.with_emissive(emissive);
    }
    mat
}

/// Uploads every visual part of `prop` (placed by `tf`) into `scene` and
/// optionally appends its convex colliders into `colliders`.
#[allow(clippy::too_many_arguments)]
#[inline(never)]
pub(super) fn place_prop(
    scene: &mut Scene,
    cache: &mut MaterialCache,
    colliders: &mut Vec<MeshCollider>,
    prop: &Prop,
    tf: &Transform,
    triplanar: bool,
    add_colliders: bool,
) {
    let placed = prop.transformed(tf);
    for (idx, part) in placed.parts.iter().enumerate() {
        if part.mesh.triangle_count() == 0 {
            continue;
        }
        let mesh_id = scene.add_mesh(Mesh::from_trimesh(&part.mesh));
        let is_floor = part.material == "oak" && idx == 0 && part.mesh.bounds().max.y < 0.02;
        let mut tint = part.tint;
        if triplanar && part.material == "lime-plaster" {
            let b = part.mesh.bounds();
            if (b.max.y - b.min.y) > 0.35 {
                tint = [0.42, 0.44, 0.40];
            }
        }
        let mat = resolve_prop_material(
            cache,
            scene,
            part.material,
            part.finish,
            tint,
            part.seed,
            part.emissive,
            triplanar,
            is_floor,
        );
        scene.add_node(mesh_id, Mat4::IDENTITY, mat);
    }
    if add_colliders {
        for c in &placed.colliders {
            if let Ok(mc) = MeshCollider::new(c.to_trimesh()) {
                colliders.push(mc);
            }
        }
    }
}

/// Convenience wrapper for [`place_prop`] from `(pos, yaw_rad)` avoiding
/// repeated inline `Transform` and `Quat::from_axis_angle` construction in WASM.
#[allow(clippy::too_many_arguments)]
#[inline(never)]
pub(super) fn place_prop_at(
    scene: &mut Scene,
    cache: &mut MaterialCache,
    colliders: &mut Vec<MeshCollider>,
    prop: &Prop,
    pos: [f64; 3],
    yaw: f64,
    triplanar: bool,
    add_colliders: bool,
) {
    let tf = if yaw == 0.0 {
        Transform::from_position(Vec3::new(pos[0], pos[1], pos[2]))
    } else {
        Transform {
            position: Vec3::new(pos[0], pos[1], pos[2]),
            rotation: Quat::from_axis_angle(Vec3::Y, yaw),
            ..Transform::IDENTITY
        }
    };
    place_prop(scene, cache, colliders, prop, &tf, triplanar, add_colliders);
}

/// Places room shell, solid perimeter wall colliders, sash window and standard door.
#[inline(never)]
pub(super) fn place_room_architecture(
    scene: &mut Scene,
    cache: &mut MaterialCache,
    colliders: &mut Vec<MeshCollider>,
    seed: u64,
) -> usize {
    let mut prop_count = 0usize;
    let (hx, hy, hz) = (ROOM_SIZE.x * 0.5, ROOM_SIZE.y, ROOM_SIZE.z * 0.5);

    let win_opening = Opening {
        wall: Wall::PlusX,
        centre: -0.15,
        bottom: 0.80,
        width: 1.50,
        height: 1.60,
    };
    let door_opening = Opening {
        wall: Wall::MinusZ,
        centre: -1.35,
        bottom: 0.0,
        width: STANDARD_DOOR_WIDTH + 0.06,
        height: STANDARD_DOOR_HEIGHT + 0.03,
    };
    let room_spec = RoomSpec {
        size: ROOM_SIZE,
        openings: vec![win_opening, door_opening],
        floor_material: "oak",
        wall_material: "lime-plaster",
        ceiling_material: "lime-plaster",
        trim_material: "pine",
        skirting: true,
        picture_rail: true,
        cornice: true,
    };
    if let Ok(shell) = room::room_shell(&room_spec, seed) {
        place_prop(
            scene,
            cache,
            colliders,
            &shell,
            &Transform::IDENTITY,
            true,
            true,
        );
        prop_count += 1;
    }

    for (centre, size) in [
        (
            Vec3::new(0.0, hy * 0.5, -hz - 0.08),
            Vec3::new(ROOM_SIZE.x + 0.4, hy, 0.16),
        ),
        (
            Vec3::new(0.0, hy * 0.5, hz + 0.08),
            Vec3::new(ROOM_SIZE.x + 0.4, hy, 0.16),
        ),
        (
            Vec3::new(-hx - 0.08, hy * 0.5, 0.0),
            Vec3::new(0.16, hy, ROOM_SIZE.z + 0.4),
        ),
        (
            Vec3::new(hx + 0.08, hy * 0.5, 0.0),
            Vec3::new(0.16, hy, ROOM_SIZE.z + 0.4),
        ),
    ] {
        let wall_box = TriMesh::cuboid(size).transformed(&Transform::from_position(centre));
        if let Ok(mc) = MeshCollider::new(wall_box) {
            colliders.push(mc);
        }
    }

    let win_spec = WindowSpec {
        width: 1.50,
        height: 1.60,
        depth: 0.16,
        panes_x: 2,
        panes_y: 2,
        glazed: false,
        shutters: true,
    };
    if let Ok(win) = room::window(win_spec, seed + 3) {
        place_prop_at(
            scene,
            cache,
            colliders,
            &win,
            [hx, 1.60, -0.15],
            -core::f64::consts::FRAC_PI_2,
            true,
            true,
        );
        prop_count += 1;
    }

    if let Ok(d) = room::door(DoorSpec::default(), seed + 7) {
        place_prop_at(
            scene,
            cache,
            colliders,
            &d,
            [-1.35, 0.0, -hz],
            0.0,
            true,
            true,
        );
        prop_count += 1;
    }
    prop_count
}

/// Places rug, writing table, turned-leg chair, oak bookcase with books and sofa.
#[inline(never)]
pub(super) fn place_furniture_and_books(
    scene: &mut Scene,
    cache: &mut MaterialCache,
    colliders: &mut Vec<MeshCollider>,
    seed: u64,
) -> usize {
    let mut prop_count = 0usize;
    let (hx, hz) = (ROOM_SIZE.x * 0.5, ROOM_SIZE.z * 0.5);

    if let Ok(r) = clutter::rug(2.45, 1.85, seed + 11) {
        let imp = Imperfection::from_seed(seed + 11, 0.015, 0.012, 0.0);
        place_prop_at(
            scene,
            cache,
            colliders,
            &r,
            [0.32 + imp.offset_xz[0], 0.0, -0.08 + imp.offset_xz[1]],
            imp.yaw,
            false,
            false,
        );
        prop_count += 1;
    }

    if let Ok(tbl) = furniture::table(1.36, 0.72, TABLE_HEIGHT, seed + 17) {
        place_prop_at(
            scene,
            cache,
            colliders,
            &tbl,
            [1.22, 0.0, -0.15],
            -core::f64::consts::FRAC_PI_2,
            true,
            true,
        );
        prop_count += 1;
    }

    let chair_imp = Imperfection::from_seed(seed + 23, 0.16, 0.025, 0.0);
    let ch = furniture::chair(seed + 23);
    place_prop_at(
        scene,
        cache,
        colliders,
        &ch,
        [
            0.48 + chair_imp.offset_xz[0],
            0.0,
            -0.08 + chair_imp.offset_xz[1],
        ],
        core::f64::consts::FRAC_PI_2 + 0.18 + chair_imp.yaw,
        true,
        true,
    );
    prop_count += 1;

    let shelf_x = -hx + 0.18;
    let shelf_z = -0.35;
    if let Ok(sh) = furniture::shelf(1.20, 0.32, 2.04, 4, true, seed + 29) {
        place_prop_at(
            scene,
            cache,
            colliders,
            &sh,
            [shelf_x, 0.0, shelf_z],
            core::f64::consts::FRAC_PI_2,
            true,
            true,
        );
        prop_count += 1;
    }
    let usable_bottom = 0.085;
    let span = (2.04 - 0.042 - 0.026) - usable_bottom;
    for level in 0..4 {
        let shelf_top = if level == 0 {
            usable_bottom
        } else {
            usable_bottom + span * (level as f64) / 5.0 + 0.013
        };
        if let Ok(row) = clutter::book_row(1.10, 0.24, seed + 31 + level as u64 * 17) {
            place_prop_at(
                scene,
                cache,
                colliders,
                &row,
                [shelf_x + 0.02, shelf_top, shelf_z],
                core::f64::consts::FRAC_PI_2,
                false,
                false,
            );
            prop_count += 1;
        }
    }

    if let Ok(sf) = furniture::sofa_frame(1.52, 0.80, seed + 41) {
        place_prop_at(
            scene,
            cache,
            colliders,
            &sf,
            [0.42, 0.0, -hz + 0.44],
            0.0,
            true,
            true,
        );
        prop_count += 1;
    }

    if let Ok(es) = furniture::easel(seed + 101) {
        place_prop_at(
            scene,
            cache,
            colliders,
            &es,
            [1.66, 0.0, 1.05],
            -2.18,
            true,
            true,
        );
        prop_count += 1;
    }

    if let Ok(chest) = furniture::chest_of_drawers(seed + 102) {
        place_prop_at(
            scene,
            cache,
            colliders,
            &chest.to_prop(),
            [1.82, 0.0, -hz + 0.24],
            0.0,
            true,
            true,
        );
        prop_count += 1;
    }

    if let Ok(fp) = room::fireplace(seed + 103) {
        place_prop_at(
            scene,
            cache,
            colliders,
            &fp.to_prop(),
            [0.0, 0.0, hz - FIREPLACE_DEPTH * 0.5],
            core::f64::consts::PI,
            true,
            true,
        );
        prop_count += 1;
    }

    prop_count
}

/// Places the brass curtain rail, wall brackets and dynamic XPBD linen curtain.
#[inline(never)]
pub(super) fn place_curtain_and_rail(
    scene: &mut Scene,
    cache: &mut MaterialCache,
    seed: u64,
) -> (Option<Cloth>, Option<MeshId>) {
    let rail_mesh = scene.add_mesh(Mesh::from_trimesh(
        &TriMesh::cylinder(0.014, 1.92, 12).transformed(&Transform {
            position: Vec3::new(2.24, 2.52, -0.15),
            rotation: Quat::from_axis_angle(Vec3::X, core::f64::consts::FRAC_PI_2),
            ..Transform::IDENTITY
        }),
    ));
    let brass_mat = resolve_prop_material(
        cache,
        scene,
        "brass",
        Finish::Polished,
        [1.0; 3],
        seed + 97,
        0.0,
        false,
        false,
    );
    scene.add_node(rail_mesh, Mat4::IDENTITY, brass_mat);
    for bz in [-1.05, 0.75] {
        let bracket = scene.add_mesh(Mesh::from_trimesh(
            &TriMesh::rounded_cuboid(Vec3::new(0.18, 0.032, 0.032), 0.004, 2)
                .transformed(&Transform::from_position(Vec3::new(2.32, 2.52, bz))),
        ));
        scene.add_node(bracket, Mat4::IDENTITY, brass_mat);
    }

    let cloth = build_curtain();
    let cloth_mesh = cloth.as_ref().map(|c| {
        let n = c.positions.len() as u32;
        let mut mesh = Mesh::default();
        for t in &c.triangles {
            mesh.indices.extend_from_slice(t);
        }
        for t in &c.triangles {
            mesh.indices
                .extend_from_slice(&[t[0] + n, t[2] + n, t[1] + n]);
        }
        let id = scene.add_mesh(mesh);
        scene.dynamic_meshes.push(id);
        let curtain_mat = resolve_prop_material(
            cache,
            scene,
            "linen",
            Finish::Raw,
            [0.84, 0.80, 0.72],
            seed + 103,
            0.0,
            true,
            false,
        );
        scene.add_node(id, Mat4::IDENTITY, curtain_mat);
        id
    });
    (cloth, cloth_mesh)
}

/// Builds the cloth curtain hanging beside the window on the east wall (`x = +2.4`).
fn build_curtain() -> Option<Cloth> {
    let (cols, rows) = (14, 22);
    let mut c = Cloth::grid(
        Vec3::new(2.24, 2.52, 0.18),
        Vec3::new(0.0, 0.0, 0.74),
        Vec3::new(0.0, -1.95, 0.0),
        cols,
        rows,
        0.85,
        ClothMaterial::default(),
    )
    .ok()?;
    for i in 0..=cols {
        let p = c.index(i, 0);
        let _ = c.pin(p);
    }
    c.drag_coefficient = 1.25;
    c.damping = 0.35;
    c.colliders.push(Collider::Plane {
        normal: Vec3::new(-1.0, 0.0, 0.0),
        offset: -2.34,
    });
    c.colliders.push(Collider::Plane {
        normal: Vec3::Y,
        offset: 0.01,
    });
    c.wind = Vec3::new(-1.2, 0.0, 0.35);
    for _ in 0..18 {
        let _ = c.step(CLOTH_DT, Vec3::new(0.0, -9.81, 0.0));
    }
    Some(c)
}
