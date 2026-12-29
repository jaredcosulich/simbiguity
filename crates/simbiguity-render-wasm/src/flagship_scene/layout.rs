//! Prop material resolution, architectural shell, furnishings, and live cloth
//! curtain placement for the flagship period room.

use std::vec;
use std::vec::Vec;

use simbiguity_geometry::{Absorber, Opening, Transform, TriMesh, Wall};
use simbiguity_materials::Finish;
use simbiguity_math::{Mat4, Quat, Vec3};
use simbiguity_physics::{Cloth, MeshCollider};
use simbiguity_props::dimensions::{
    FIREPLACE_DEPTH, STANDARD_DOOR_HEIGHT, STANDARD_DOOR_WIDTH, TABLE_HEIGHT,
};
use simbiguity_props::room::{DoorSpec, RoomSpec, WindowSpec};
use simbiguity_props::{clutter, furniture, room, Imperfection, Prop};
use simbiguity_render::{catalog_material, Material, MaterialCache, Mesh, MeshId, Scene};

use super::acoustic::accumulate_prop_absorbers;
use super::ROOM_SIZE;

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
        && !mat.is_transmissive()
        && material_id != "glass"
        && material_id != "bottle-glass"
        && material_id != "water"
    {
        let fallback_recipe = if material_id == "cast-iron" {
            "slate"
        } else {
            "lime-plaster"
        };
        if let Ok(tex_mat) = cache.material(scene, fallback_recipe, Finish::Raw, 0.0, seed) {
            mat.maps = tex_mat.maps;
        }
    }
    mat.color = [
        (mat.color[0] * tint[0]).clamp(0.0, 1.0),
        (mat.color[1] * tint[1]).clamp(0.0, 1.0),
        (mat.color[2] * tint[2]).clamp(0.0, 1.0),
    ];
    if mat.is_transmissive() && tint != [1.0, 1.0, 1.0] {
        mat.attenuation_color = tint.map(|c| c.clamp(0.0, 1.0));
        mat.attenuation_distance = 0.03;
    }
    if emissive > 0.0 {
        mat.emissive = emissive;
    }
    mat
}

#[inline(never)]
pub(crate) fn resolve_part(
    cache: &mut MaterialCache,
    scene: &mut Scene,
    part: &simbiguity_props::PropPart,
    triplanar: bool,
    is_floor: bool,
) -> Material {
    resolve_prop_material(
        cache,
        scene,
        part.material,
        part.finish,
        part.tint,
        part.seed,
        part.emissive,
        triplanar,
        is_floor,
    )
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
    let owned;
    let placed = if *tf == Transform::IDENTITY {
        prop
    } else {
        owned = prop.transformed(tf);
        &owned
    };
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

#[cfg(not(target_arch = "wasm32"))]
pub(super) type Coord = f64;
#[cfg(target_arch = "wasm32")]
pub(super) type Coord = f32;

#[cfg(not(target_arch = "wasm32"))]
pub(super) const COORD_PI: Coord = core::f64::consts::PI;
#[cfg(target_arch = "wasm32")]
pub(super) const COORD_PI: Coord = core::f32::consts::PI;

#[cfg(not(target_arch = "wasm32"))]
pub(super) const COORD_FRAC_PI_2: Coord = core::f64::consts::FRAC_PI_2;
#[cfg(target_arch = "wasm32")]
pub(super) const COORD_FRAC_PI_2: Coord = core::f32::consts::FRAC_PI_2;

#[inline]
pub(super) fn coord_to_f64(v: Coord) -> f64 {
    #[cfg(target_arch = "wasm32")]
    {
        f64::from(v)
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        v
    }
}

/// Shared prop placement helper keeping WASM codegen compact across
/// flagship room and showcase scene builders.
pub(super) struct Placer<'a> {
    pub(super) scene: &'a mut Scene,
    pub(super) cache: &'a mut MaterialCache,
    pub(super) colliders: &'a mut Vec<MeshCollider>,
    pub(super) count: usize,
    pub(super) absorbers: Option<&'a mut Vec<Absorber>>,
}

impl Placer<'_> {
    /// Places `prop` at `pos` rotated by `yaw` (rad); `flags`: bit 0 = triplanar, bit 1 = colliders.
    #[inline(never)]
    pub(super) fn add(&mut self, prop: Prop, pos: [Coord; 3], yaw: Coord, flags: u8) {
        if let Some(abs) = self.absorbers.as_deref_mut() {
            accumulate_prop_absorbers(abs, &prop);
        }
        let p = Vec3::new(
            coord_to_f64(pos[0]),
            coord_to_f64(pos[1]),
            coord_to_f64(pos[2]),
        );
        let tf = if yaw == 0.0 {
            Transform::from_position(p)
        } else {
            Transform {
                position: p,
                rotation: Quat::from_axis_angle(Vec3::Y, coord_to_f64(yaw)),
                ..Transform::IDENTITY
            }
        };
        place_prop(
            self.scene,
            self.cache,
            self.colliders,
            &prop,
            &tf,
            (flags & 1) != 0,
            (flags & 2) != 0,
        );
        self.count += 1;
    }

    /// Places `res` if `Ok`, incrementing `count`.
    #[inline(never)]
    pub(super) fn add_res(
        &mut self,
        res: Result<Prop, simbiguity_props::PropError>,
        pos: [Coord; 3],
        yaw: Coord,
        flags: u8,
    ) {
        if let Ok(p) = res {
            self.add(p, pos, yaw, flags);
        }
    }

    #[inline(never)]
    pub(super) fn add0(&mut self, prop: Prop, pos: [Coord; 3]) {
        self.add(prop, pos, 0.0, 0);
    }

    #[inline(never)]
    pub(super) fn add_res0(
        &mut self,
        res: Result<Prop, simbiguity_props::PropError>,
        pos: [Coord; 3],
    ) {
        self.add_res(res, pos, 0.0, 0);
    }
}

/// Writes double-sided vertices for `cloth` into `mesh_id` on `scene`.
#[inline(never)]
pub(crate) fn write_double_sided_cloth(
    scene: &mut Scene,
    cloth: &Cloth,
    mesh_id: MeshId,
    vertex_buf: &mut Vec<f32>,
) {
    cloth.write_vertices(vertex_buf);
    if let Some(m) = scene.meshes.get_mut(mesh_id.0 as usize) {
        m.vertices.clear();
        m.vertices.extend_from_slice(vertex_buf);
        for v in vertex_buf.chunks_exact(6) {
            m.vertices
                .extend_from_slice(&[v[0], v[1], v[2], -v[3], -v[4], -v[5]]);
        }
        scene.bump_mesh_version(mesh_id);
    }
}

/// Registers a double-sided dynamic cloth mesh on `scene` with `mat` and returns its [`MeshId`].
#[inline(never)]
pub(crate) fn add_cloth_mesh(scene: &mut Scene, cloth: &Cloth, mat: Material) -> MeshId {
    let n = cloth.positions.len() as u32;
    let mut mesh = Mesh::default();
    for t in &cloth.triangles {
        mesh.indices.extend_from_slice(t);
    }
    for t in &cloth.triangles {
        mesh.indices
            .extend_from_slice(&[t[0] + n, t[2] + n, t[1] + n]);
    }
    let id = scene.add_mesh(mesh);
    scene.dynamic_meshes.push(id);
    scene.add_node(id, Mat4::IDENTITY, mat);
    id
}

/// Primary east-wall sash window opening for the flagship period room.
pub(super) const FLAGSHIP_WINDOW: Opening = Opening {
    wall: Wall::PlusX,
    centre: -0.15,
    bottom: 0.80,
    width: 1.50,
    height: 1.60,
};

/// North-wall doorway opening for the flagship period room.
pub(super) const FLAGSHIP_DOOR: Opening = Opening {
    wall: Wall::MinusZ,
    centre: -1.35,
    bottom: 0.0,
    width: STANDARD_DOOR_WIDTH + 0.06,
    height: STANDARD_DOOR_HEIGHT + 0.03,
};

/// Places room shell, solid perimeter wall colliders, sash window and standard door.
#[inline(never)]
pub(super) fn place_room_architecture(
    scene: &mut Scene,
    cache: &mut MaterialCache,
    colliders: &mut Vec<MeshCollider>,
    absorbers: &mut Vec<Absorber>,
    seed: u64,
) -> usize {
    let mut p = Placer {
        scene,
        cache,
        colliders,
        count: 0,
        absorbers: None,
    };
    let (hx, hy, hz) = (ROOM_SIZE.x * 0.5, ROOM_SIZE.y, ROOM_SIZE.z * 0.5);

    let win_opening = FLAGSHIP_WINDOW;
    let door_opening = FLAGSHIP_DOOR;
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
        wear_cells: Some((0.15, 0.25)),
    };
    p.add_res(room::room_shell(&room_spec, seed), [0.0; 3], 0.0, 3);

    const WALL_COLS: &[([Coord; 3], [Coord; 3])] = &[
        ([0.0, 1.5, -2.28], [5.2, 3.0, 0.16]),
        ([0.0, 1.5, 2.28], [5.2, 3.0, 0.16]),
        ([-2.48, 1.5, 0.0], [0.16, 3.0, 4.8]),
        ([2.48, 1.5, 0.0], [0.16, 3.0, 4.8]),
    ];
    let _ = hy;
    for &(c, sz) in WALL_COLS {
        let wall_box = TriMesh::cuboid(Vec3::new(
            coord_to_f64(sz[0]),
            coord_to_f64(sz[1]),
            coord_to_f64(sz[2]),
        ))
        .transformed(&Transform::from_position(Vec3::new(
            coord_to_f64(c[0]),
            coord_to_f64(c[1]),
            coord_to_f64(c[2]),
        )));
        if let Ok(mc) = MeshCollider::new(wall_box) {
            p.colliders.push(mc);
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
    p.absorbers = Some(absorbers);
    p.add_res(
        room::window(win_spec, seed + 3),
        [hx as Coord, 1.60, -0.15],
        -COORD_FRAC_PI_2,
        3,
    );
    p.absorbers = None;
    p.add_res(
        room::door(DoorSpec::default(), seed + 7),
        [-1.35, 0.0, -(hz as Coord)],
        0.0,
        3,
    );
    p.count
}

/// Places rug, writing table, turned-leg chair, oak bookcase with books and sofa,
/// recording non-rug furniture absorber surface areas into `absorbers`.
#[inline(never)]
pub(super) fn place_furniture_and_books(
    scene: &mut Scene,
    cache: &mut MaterialCache,
    colliders: &mut Vec<MeshCollider>,
    absorbers: &mut Vec<Absorber>,
    seed: u64,
) -> usize {
    let (hx, hz) = ((ROOM_SIZE.x * 0.5) as Coord, (ROOM_SIZE.z * 0.5) as Coord);
    let mut p = Placer {
        scene,
        cache,
        colliders,
        count: 0,
        absorbers: None,
    };
    if let Ok(r) = clutter::rug(2.45, 1.85, seed + 11) {
        let imp = Imperfection::from_seed(seed + 11, 0.015, 0.012, 0.0);
        p.add(
            r,
            [
                (0.32 + imp.offset_xz[0]) as Coord,
                0.0,
                (-0.08 + imp.offset_xz[1]) as Coord,
            ],
            imp.yaw as Coord,
            0,
        );
    }
    p.absorbers = Some(absorbers);

    p.add_res(
        furniture::table(1.36, 0.72, TABLE_HEIGHT, seed + 17),
        [1.22, 0.0, -0.15],
        -COORD_FRAC_PI_2,
        3,
    );

    let chair_imp = Imperfection::from_seed(seed + 23, 0.16, 0.025, 0.0);
    let ch = furniture::chair(seed + 23);
    p.add(
        ch,
        [
            (0.48 + chair_imp.offset_xz[0]) as Coord,
            0.0,
            (-0.08 + chair_imp.offset_xz[1]) as Coord,
        ],
        (core::f64::consts::FRAC_PI_2 + 0.18 + chair_imp.yaw) as Coord,
        3,
    );
    let shelf_x = -hx + 0.18;
    let shelf_z = -0.35;
    p.add_res(
        furniture::shelf(1.20, 0.32, 2.04, 4, true, seed + 29),
        [shelf_x, 0.0, shelf_z],
        COORD_FRAC_PI_2,
        3,
    );
    let usable_bottom: Coord = 0.085;
    let span = (2.04 - 0.042 - 0.026) - usable_bottom;
    for level in 0..4 {
        let shelf_top = if level == 0 {
            usable_bottom
        } else {
            usable_bottom + span * (level as Coord) / 5.0 + 0.013
        };
        p.add_res(
            clutter::book_row(1.10, 0.24, seed + 31 + level as u64 * 17),
            [shelf_x + 0.02, shelf_top, shelf_z],
            COORD_FRAC_PI_2,
            0,
        );
    }

    p.add_res(
        furniture::sofa_frame(1.52, 0.80, seed + 41),
        [0.42, 0.0, -hz + 0.44],
        0.0,
        3,
    );
    p.add_res(furniture::easel(seed + 101), [1.66, 0.0, 1.05], -2.18, 3);
    p.add_res(
        furniture::chest_of_drawers(seed + 102).map(|c| c.to_prop()),
        [1.82, 0.0, -hz + 0.24],
        0.0,
        3,
    );
    p.add_res(
        room::fireplace(seed + 103).map(|fp| fp.to_prop()),
        [0.0, 0.0, hz - (FIREPLACE_DEPTH as Coord) * 0.5],
        COORD_PI,
        3,
    );
    p.count
}
