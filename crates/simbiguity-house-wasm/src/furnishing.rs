//! Procedural room furnishings and portal doorway assembly for [`crate::house_scene`].

use std::vec;
use std::vec::Vec;

use simbiguity_geometry::{Transform, TriMesh};
use simbiguity_math::{Mat4, Quat, Vec3};
use simbiguity_props::dimensions::TABLE_HEIGHT;
use simbiguity_props::{clutter, furniture, mouldings, Imperfection, Prop};
use simbiguity_render::{
    Aabb, CellId, Finish, IesId, LightSource, LodLevel, Material, MaterialCache, Mesh, MeshId,
    NodeId, Scene,
};

use crate::house_scene::{
    room, room_centre, Builder, Door, COLUMNS, CROSS_DOORS, DOOR_HEIGHT, DOOR_WIDTH, HEIGHT,
    LAMP_LUMENS, LAMP_RANGE, ROOM, ROWS, WALL,
};

/// A pre-uploaded procedural prop: `(mesh, material)` pairs ready for instancing
/// via `Mat4` transforms across every room in the house.
pub(crate) struct UploadedProp(Vec<(MeshId, Material)>);

impl UploadedProp {
    fn upload(
        scene: &mut Scene,
        materials: &mut MaterialCache,
        prop: &Prop,
        triplanar: bool,
        merge_parts: bool,
    ) -> UploadedProp {
        if merge_parts {
            let mut merged = TriMesh::default();
            let mut first_mat = None;
            for part in &prop.parts {
                if part.mesh.triangle_count() == 0 {
                    continue;
                }
                if first_mat.is_none() {
                    first_mat = Some(resolve_part_material(
                        scene,
                        materials,
                        part.material,
                        part.finish,
                        part.tint,
                        part.seed,
                        part.emissive,
                        triplanar,
                    ));
                }
                merged.append(&part.mesh);
            }
            if let Some(mat) = first_mat {
                let id = scene.add_mesh(Mesh::from_trimesh(&merged));
                return UploadedProp(vec![(id, mat)]);
            }
            return UploadedProp(Vec::new());
        }

        let mut items = Vec::with_capacity(prop.parts.len());
        for part in &prop.parts {
            if part.mesh.triangle_count() == 0 {
                continue;
            }
            let id = scene.add_mesh(Mesh::from_trimesh(&part.mesh));
            let mat = resolve_part_material(
                scene,
                materials,
                part.material,
                part.finish,
                part.tint,
                part.seed,
                part.emissive,
                triplanar,
            );
            items.push((id, mat));
        }
        UploadedProp(items)
    }

    fn place(&self, b: &mut Builder, tf: Mat4, room_id: CellId) {
        for &(mesh, mat) in &self.0 {
            let n = b.s.add_node(mesh, tf, mat);
            b.level.place(room_id, n);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn resolve_part_material(
    scene: &mut Scene,
    materials: &mut MaterialCache,
    material_id: &str,
    finish: Finish,
    tint: [f32; 3],
    seed: u64,
    emissive: f32,
    triplanar: bool,
) -> Material {
    let base = if triplanar {
        materials.material_triplanar(scene, material_id, finish, 0.0, seed)
    } else {
        materials.material(scene, material_id, finish, 0.0, seed)
    };
    let mut mat = base
        .unwrap_or_else(|_| simbiguity_render::catalog_material(material_id, finish, 0.0, seed));
    if mat.maps.albedo.is_none() && emissive <= 0.0 {
        if let Ok(tex) = materials.material(scene, "lime-plaster", Finish::Raw, 0.0, seed) {
            mat.maps = tex.maps;
        }
    }
    mat = mat.with_tint(tint);
    if emissive > 0.0 {
        mat = mat.with_emissive(emissive);
    }
    mat
}

/// Shared meshes and material handles reused across every room in the house.
pub(crate) struct RoomFixtures {
    pub(crate) ball_full: MeshId,
    pub(crate) ball_mid: MeshId,
    pub(crate) ball_low: MeshId,
    pub(crate) bulb: MeshId,
    pub(crate) shade: MeshId,
    pub(crate) shade_ies: IesId,
    pub(crate) brass: Material,
    pub(crate) skirting_x: UploadedProp,
    pub(crate) rug: UploadedProp,
    pub(crate) table: UploadedProp,
    pub(crate) chairs: [UploadedProp; 3],
    pub(crate) picture: UploadedProp,
}

impl RoomFixtures {
    /// Builds and uploads the shared procedural prop library once for all rooms.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn build(
        scene: &mut Scene,
        materials: &mut MaterialCache,
        ball_full: MeshId,
        ball_mid: MeshId,
        ball_low: MeshId,
        bulb: MeshId,
        shade: MeshId,
        shade_ies: IesId,
        brass: Material,
    ) -> RoomFixtures {
        let half = ROOM * 0.5 - WALL * 0.5 - 0.002;
        let skirting_x = mouldings::skirting(
            &[Vec3::new(-half, 0.0, 0.0), Vec3::new(half, 0.0, 0.0)],
            "pine",
            21,
        )
        .map(|mut sk| {
            for p in &mut sk.parts {
                p.tint = [0.92, 0.90, 0.85];
            }
            UploadedProp::upload(scene, materials, &sk, true, true)
        })
        .unwrap_or_else(|_| UploadedProp(Vec::new()));

        let rug = clutter::rug(2.1, 1.5, 31)
            .map(|r| UploadedProp::upload(scene, materials, &r, false, true))
            .unwrap_or_else(|_| UploadedProp(Vec::new()));
        let table = furniture::table(1.20, 0.80, TABLE_HEIGHT, 41)
            .map(|t| UploadedProp::upload(scene, materials, &t, true, false))
            .unwrap_or_else(|_| UploadedProp(Vec::new()));
        let chairs = [
            UploadedProp::upload(scene, materials, &furniture::chair(101), true, false),
            UploadedProp::upload(scene, materials, &furniture::chair(202), true, false),
            UploadedProp::upload(scene, materials, &furniture::chair(303), true, false),
        ];
        let picture = clutter::picture_frame(0.62, 0.46, 51)
            .map(|p| UploadedProp::upload(scene, materials, &p, false, false))
            .unwrap_or_else(|_| UploadedProp(Vec::new()));

        RoomFixtures {
            ball_full,
            ball_mid,
            ball_low,
            bulb,
            shade,
            shade_ies,
            brass,
            skirting_x,
            rug,
            table,
            chairs,
            picture,
        }
    }
}

/// Furnishes one house room using shared procedural props, seeded chair
/// variation, three LOD brass balls and the shaded ceiling pendant.
pub(crate) fn furnish_room(
    b: &mut Builder,
    fixtures: &RoomFixtures,
    here: CellId,
    bb: Aabb,
    ctr: Vec3,
    room_seed: u64,
    lod_nodes: &mut Vec<NodeId>,
) {
    let inset = WALL * 0.5 + 0.002;
    let sz1 = bb.max.z - inset;
    // Swept skirting along the solid north (+Z) back wall of each room.
    fixtures
        .skirting_x
        .place(b, Mat4::translation(Vec3::new(ctr.x, 0.0, sz1)), here);

    let t = ctr + Vec3::new(0.6, 0.0, 0.9);
    fixtures.rug.place(b, Mat4::translation(t), here);
    fixtures.table.place(b, Mat4::translation(t), here);

    // Two chairs drawn from three seeded variants with deterministic yaw/offset.
    for (chair_i, (dx, face_yaw)) in [
        (-0.88, core::f64::consts::FRAC_PI_2),
        (0.88, -core::f64::consts::FRAC_PI_2),
    ]
    .into_iter()
    .enumerate()
    {
        let chair_seed = room_seed + 8 + chair_i as u64;
        let imp = Imperfection::from_seed(chair_seed, 0.14, 0.02, 0.0);
        let variant = &fixtures.chairs[(here.0 + chair_i) % fixtures.chairs.len()];
        let tf = Transform {
            position: t + Vec3::new(dx + imp.offset_xz[0], 0.0, imp.offset_xz[1]),
            rotation: Quat::from_axis_angle(Vec3::Y, face_yaw + imp.yaw),
            ..Transform::IDENTITY
        };
        variant.place(b, tf.to_mat4(), here);
    }

    let pic_tf = Transform {
        position: Vec3::new(ctr.x, 1.55, sz1 - 0.002),
        rotation: Quat::from_axis_angle(Vec3::Y, core::f64::consts::PI),
        ..Transform::IDENTITY
    };
    fixtures.picture.place(b, pic_tf.to_mat4(), here);

    for (i, dx) in [-0.35, 0.0, 0.35].into_iter().enumerate() {
        let p = t + Vec3::new(dx, TABLE_HEIGHT + 0.18, 0.1 * i as f64 - 0.1);
        let n =
            b.s.add_node(fixtures.ball_full, Mat4::translation(p), fixtures.brass);
        b.s.node_mut(n).lod = vec![
            LodLevel {
                mesh: fixtures.ball_mid,
                below_pixels: 120.0,
            },
            LodLevel {
                mesh: fixtures.ball_low,
                below_pixels: 40.0,
            },
        ];
        b.level.place(here, n);
        lod_nodes.push(n);
    }

    let lamp = Vec3::new(ctr.x, HEIGHT - 0.42, ctr.z);
    let n = b.s.add_node(
        fixtures.bulb,
        Mat4::translation(lamp),
        Material::unlit([1.0, 0.88, 0.68]).with_emissive(1.0),
    );
    b.level.place(here, n);
    // Unlit emissive shade: the IES profile on the pendant light already models
    // the shade's directional transmission and internal bounce, so keeping the
    // drum shade unlit prevents double-counting bounce light inside the shade.
    let shade_mat = Material::unlit([0.96, 0.86, 0.68]).with_emissive(1.0);
    let shade_node =
        b.s.add_node(fixtures.shade, Mat4::translation(lamp), shade_mat);
    b.level.place(here, shade_node);
    b.slab(
        lamp + Vec3::new(-0.005, 0.0, -0.005),
        Vec3::new(lamp.x + 0.005, HEIGHT, lamp.z + 0.005),
        Material::unlit([0.1, 0.1, 0.1]).with_emissive(0.01),
        &[here],
    );
    b.s.lights.push(
        LightSource::sphere(lamp, 0.06, LAMP_LUMENS, LAMP_RANGE, [1.0, 0.84, 0.62])
            .with_ies(fixtures.shade_ies, -Vec3::Y),
    );
}

/// Adds the eleven doorway portals, leaves and map markers in canonical order
/// (along each row, then across the cross doors).
pub(crate) fn build_house_doors(b: &mut Builder, leaf_mat: Material) -> Vec<Door> {
    let mut doors = Vec::new();
    let mut add_door =
        |b: &mut Builder, a: CellId, bb: CellId, poly: Vec<Vec3>, lo: Vec3, hi: Vec3| {
            let portal = b.level.add_portal(a, bb, poly);
            let leaf = b.bevel_slab(lo, hi, leaf_mat, &[a, bb]);
            b.s.node_mut(leaf).visible = false;
            let marker = b.slab(
                lo - Vec3::new(0.06, 0.0, 0.06),
                Vec3::new(hi.x + 0.06, 0.05, hi.z + 0.06),
                Material::unlit([1.0, 0.85, 0.2]),
                &[],
            );
            b.s.node_mut(marker).visible = false;
            doors.push(Door {
                portal,
                leaf,
                marker,
            });
        };

    for r in 0..ROWS {
        for c in 0..COLUMNS - 1 {
            let x = (c + 1) as f64 * ROOM;
            let z = room_centre(c, r).z;
            let (z0, z1) = (z - DOOR_WIDTH * 0.5, z + DOOR_WIDTH * 0.5);
            let poly = vec![
                Vec3::new(x, 0.0, z0),
                Vec3::new(x, 0.0, z1),
                Vec3::new(x, DOOR_HEIGHT, z1),
                Vec3::new(x, DOOR_HEIGHT, z0),
            ];
            let h = WALL * 0.3;
            add_door(
                b,
                room(c, r),
                room(c + 1, r),
                poly,
                Vec3::new(x - h, 0.0, z0),
                Vec3::new(x + h, DOOR_HEIGHT, z1),
            );
        }
    }
    for c in CROSS_DOORS {
        let z = -ROOM;
        let x = room_centre(c, 0).x;
        let (x0, x1) = (x - DOOR_WIDTH * 0.5, x + DOOR_WIDTH * 0.5);
        let poly = vec![
            Vec3::new(x0, 0.0, z),
            Vec3::new(x1, 0.0, z),
            Vec3::new(x1, DOOR_HEIGHT, z),
            Vec3::new(x0, DOOR_HEIGHT, z),
        ];
        let h = WALL * 0.3;
        add_door(
            b,
            room(c, 0),
            room(c, 1),
            poly,
            Vec3::new(x0, 0.0, z - h),
            Vec3::new(x1, DOOR_HEIGHT, z + h),
        );
    }
    doors
}
