//! Shared procedural prop uploads, coarse distance stand-ins, and material
//! resolution for [`crate::furnishing`].

use std::vec;
use std::vec::Vec;

use simbiguity_geometry::{Transform, TriMesh};
use simbiguity_math::{Mat4, Vec3};
use simbiguity_props::dimensions::{SKIRTING_HEIGHT, SKIRTING_THICKNESS, TABLE_HEIGHT};
use simbiguity_props::{clutter, furniture, Prop};
use simbiguity_render::{
    CellId, Finish, IesId, LodLevel, Luminaire, Material, MaterialCache, Mesh, MeshId, NodeId,
    Scene,
};

use crate::furnishing::compact::{
    compact_box_prop, compact_cylinder_prop, BED_PARTS, BOTTLE_PARTS, CANDLESTICK_PARTS,
    CHEST_PARTS, CUP_PARTS, EASEL_PARTS, SOFA_PARTS, WATCH_PARTS, WRITING_BOX_PARTS,
};
use crate::furnishing::scanned::build_fallback_scanned_props;
use crate::house_scene::{Builder, EV100, ROOM, WALL};

pub(crate) const BOOK_ROW_WIDE_W: f64 = 0.72;
pub(crate) const BOOK_ROW_NARROW_W: f64 = 0.44;
pub(crate) const PICTURE_BASE_W: f64 = 0.62;
pub(crate) const PICTURE_BASE_H: f64 = 0.48;
pub(crate) const SHELF_W: f64 = 1.12;
pub(crate) const SHELF_D: f64 = 0.30;
pub(crate) const SHELF_H: f64 = 1.88;

/// One uploaded visual part with its optional coarse distance LOD chain.
pub(crate) struct UploadedPart {
    mesh: MeshId,
    lod: Vec<LodLevel>,
    material: Material,
}

/// A pre-uploaded procedural prop: `(mesh, lods, material)` entries ready for
/// instancing via `Mat4` transforms across every room in the house.
pub(crate) struct UploadedProp(Vec<UploadedPart>);

/// Builds a lightweight coarse bounding-cuboid stand-in mesh for procedural
/// furniture parts at far viewing distances without linking the offline QEM
/// simplifier into the house WASM bundle. Scanned CC0 `.sbmesh` models supply
/// full offline QEM LOD chains directly from their embedded `.sbmesh` records.
#[inline(never)]
fn upload_trimesh_with_lods(
    scene: &mut Scene,
    mesh: &TriMesh,
    build_lods: bool,
    extra_coarse: Option<(&TriMesh, f64)>,
) -> (MeshId, Vec<LodLevel>) {
    let base_id = scene.add_mesh(Mesh::from_trimesh(mesh));
    if !build_lods || mesh.triangle_count() < 20 {
        return (base_id, Vec::new());
    }
    let mut lods = Vec::new();
    let mut prev_tris = mesh.triangle_count();
    if let Some((mid_mesh, below_px)) = extra_coarse {
        let tris = mid_mesh.triangle_count();
        if tris > 0 && tris < prev_tris && below_px > 0.0 {
            prev_tris = tris;
            let mid_id = scene.add_mesh(Mesh::from_trimesh(mid_mesh));
            lods.push(LodLevel {
                mesh: mid_id,
                below_pixels: below_px,
            });
        }
    }
    let bb = mesh.bounds();
    let size = bb.size();
    if prev_tris > 12 && size.x > 1e-4 && size.y > 1e-4 && size.z > 1e-4 {
        let proxy = TriMesh::cuboid(size).transformed(&Transform::from_position(bb.centre()));
        let proxy_id = scene.add_mesh(Mesh::from_trimesh(&proxy));
        let below_pixels = if lods.is_empty() { 14.0 } else { 8.0 };
        lods.push(LodLevel {
            mesh: proxy_id,
            below_pixels,
        });
    }
    (base_id, lods)
}

impl UploadedProp {
    #[inline(never)]
    pub(crate) fn upload(
        scene: &mut Scene,
        materials: &mut MaterialCache,
        prop: &Prop,
        triplanar: bool,
        merge_parts: bool,
        build_lods: bool,
    ) -> UploadedProp {
        if merge_parts {
            return Self::upload_merged(scene, materials, prop, triplanar, build_lods, None);
        }
        let mut items = Vec::with_capacity(prop.parts.len());
        for part in &prop.parts {
            if part.mesh.triangle_count() == 0 {
                continue;
            }
            let (mesh, lod) = upload_trimesh_with_lods(scene, &part.mesh, build_lods, None);
            let material = resolve_part_material(
                scene,
                materials,
                part.material,
                part.finish,
                part.tint,
                part.seed,
                part.emissive,
                triplanar,
            );
            items.push(UploadedPart {
                mesh,
                lod,
                material,
            });
        }
        UploadedProp(items)
    }

    #[inline(never)]
    pub(crate) fn upload_merged(
        scene: &mut Scene,
        materials: &mut MaterialCache,
        prop: &Prop,
        triplanar: bool,
        build_lods: bool,
        extra_coarse: Option<(&TriMesh, f64)>,
    ) -> UploadedProp {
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
        if let Some(material) = first_mat {
            let (mesh, lod) = upload_trimesh_with_lods(scene, &merged, build_lods, extra_coarse);
            UploadedProp(vec![UploadedPart {
                mesh,
                lod,
                material,
            }])
        } else {
            UploadedProp(Vec::new())
        }
    }

    #[inline(never)]
    pub(crate) fn place(
        &self,
        b: &mut Builder,
        tf: &Mat4,
        room_id: CellId,
        lod_nodes: &mut Vec<NodeId>,
    ) -> Vec<NodeId> {
        let mut nodes = Vec::with_capacity(self.0.len());
        for part in &self.0 {
            let n = b.s.add_node(part.mesh, *tf, part.material);
            if !part.lod.is_empty() {
                b.s.node_mut(n).lod = part.lod.clone();
                lod_nodes.push(n);
            }
            b.level.place(room_id, n);
            nodes.push(n);
        }
        nodes
    }

    #[inline(never)]
    pub(crate) fn place_pos_yaw(
        &self,
        b: &mut Builder,
        pos: Vec3,
        yaw: f64,
        room_id: CellId,
        lod_nodes: &mut Vec<NodeId>,
    ) -> Vec<NodeId> {
        let tf = if yaw == 0.0 {
            Mat4::translation(pos)
        } else {
            Transform {
                position: pos,
                rotation: simbiguity_math::Quat::from_axis_angle(Vec3::Y, yaw),
                ..Transform::IDENTITY
            }
            .to_mat4()
        };
        self.place(b, &tf, room_id, lod_nodes)
    }
}

#[allow(clippy::too_many_arguments)]
#[inline(never)]
pub(crate) fn resolve_part_material(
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
    if mat.maps.albedo.is_none()
        && emissive <= 0.0
        && material_id != "glass"
        && material_id != "bottle-glass"
    {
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

pub(crate) const P_SKIRTING: usize = 0;
pub(crate) const P_RUG: usize = 1;
pub(crate) const P_RUNNER_RUG: usize = 2;
pub(crate) const P_TABLE: usize = 3;
pub(crate) const P_CONSOLE_TABLE: usize = 4;
pub(crate) const P_COFFEE_TABLE: usize = 5;
pub(crate) const P_CHAIR_0: usize = 6;
pub(crate) const P_SHELF: usize = 9;
pub(crate) const P_CHEST: usize = 10;
pub(crate) const P_SOFA: usize = 11;
pub(crate) const P_BED: usize = 12;
pub(crate) const P_EASEL: usize = 13;
pub(crate) const P_BOOK_ROW_WIDE: usize = 14;
pub(crate) const P_BOOK_ROW_NARROW: usize = 15;
pub(crate) const P_BOOK_STACK_2: usize = 16;
pub(crate) const P_BOOK_STACK_3: usize = 17;
pub(crate) const P_BOOK_STACK_4: usize = 18;
pub(crate) const P_CUP: usize = 19;
pub(crate) const P_BOTTLE: usize = 20;
pub(crate) const P_CANDLESTICK: usize = 21;
pub(crate) const P_WRITING_BOX: usize = 22;
pub(crate) const P_POCKET_WATCH: usize = 23;
pub(crate) const P_PICTURE: usize = 24;
pub(crate) const P_FB_CERAMIC_VASE: usize = 25;
pub(crate) const P_FB_BRASS_VASE: usize = 26;
pub(crate) const P_FB_ALARM_CLOCK: usize = 27;
pub(crate) const P_FB_BRASS_LANTERN: usize = 28;

/// Shared meshes and material handles reused across every room in the house.
pub(crate) struct RoomFixtures {
    pub(crate) bulb: MeshId,
    pub(crate) shade: MeshId,
    pub(crate) shade_ies: IesId,
    pub(crate) bulb_mat: Material,
    pub(crate) shade_mat: Material,
    pub(crate) pendant_lumens: f64,
    props: Vec<UploadedProp>,
}

impl RoomFixtures {
    #[inline(never)]
    pub(crate) fn place(
        &self,
        idx: usize,
        b: &mut Builder,
        tf: &Mat4,
        room_id: CellId,
        lod_nodes: &mut Vec<NodeId>,
    ) -> Vec<NodeId> {
        self.props[idx].place(b, tf, room_id, lod_nodes)
    }

    #[inline(never)]
    pub(crate) fn place_pos_yaw(
        &self,
        idx: usize,
        b: &mut Builder,
        pos: Vec3,
        yaw: f64,
        room_id: CellId,
        lod_nodes: &mut Vec<NodeId>,
    ) -> Vec<NodeId> {
        self.props[idx].place_pos_yaw(b, pos, yaw, room_id, lod_nodes)
    }
}

#[inline(never)]
fn push_opt(
    out: &mut Vec<UploadedProp>,
    scene: &mut Scene,
    materials: &mut MaterialCache,
    prop: Option<Prop>,
    triplanar: bool,
    merge_parts: bool,
) {
    out.push(
        prop.map(|p| UploadedProp::upload(scene, materials, &p, triplanar, merge_parts, false))
            .unwrap_or_else(|| UploadedProp(Vec::new())),
    );
}

#[inline(never)]
fn push_compact_boxes(
    out: &mut Vec<UploadedProp>,
    scene: &mut Scene,
    materials: &mut MaterialCache,
    parts: &[crate::furnishing::compact::BoxPart],
    seed: u64,
    merge_parts: bool,
    build_lods: bool,
) {
    out.push(UploadedProp::upload(
        scene,
        materials,
        &compact_box_prop(parts, seed),
        true,
        merge_parts,
        build_lods,
    ));
}

#[inline(never)]
fn push_compact_cyls(
    out: &mut Vec<UploadedProp>,
    scene: &mut Scene,
    materials: &mut MaterialCache,
    parts: &[crate::furnishing::compact::CylPart],
    seed: u64,
    merge_parts: bool,
    build_lods: bool,
) {
    out.push(UploadedProp::upload(
        scene,
        materials,
        &compact_cylinder_prop(parts, seed),
        false,
        merge_parts,
        build_lods,
    ));
}

#[inline(never)]
fn push_major_furniture(
    out: &mut Vec<UploadedProp>,
    scene: &mut Scene,
    materials: &mut MaterialCache,
    seed: u64,
) {
    let half = ROOM * 0.5 - WALL * 0.5 - 0.002;
    let len = half * 2.0;
    let h_low = SKIRTING_HEIGHT * 0.78;
    let h_top = SKIRTING_HEIGHT - h_low;
    let t_top = SKIRTING_THICKNESS * 0.65;
    let skirting_parts = [
        (
            [len, h_low, SKIRTING_THICKNESS],
            [0.0, h_low * 0.5, SKIRTING_THICKNESS * 0.5],
            "pine",
            Finish::Raw,
            [0.92, 0.90, 0.85],
        ),
        (
            [len, h_top, t_top],
            [0.0, h_low + h_top * 0.5, t_top * 0.5],
            "pine",
            Finish::Raw,
            [0.92, 0.90, 0.85],
        ),
    ];
    push_compact_boxes(
        out,
        scene,
        materials,
        &skirting_parts,
        seed.wrapping_add(21),
        true,
        false,
    );
    for (w, d, off) in [(2.1, 1.45, 31u64), (2.25, 0.86, 37)] {
        push_opt(
            out,
            scene,
            materials,
            clutter::rug(w, d, seed.wrapping_add(off)).ok(),
            false,
            true,
        );
    }
    for (w, d, h, off) in [
        (1.22, 0.72, TABLE_HEIGHT, 41u64),
        (1.12, 0.40, TABLE_HEIGHT, 43),
        (0.88, 0.54, 0.45, 47),
    ] {
        push_opt(
            out,
            scene,
            materials,
            furniture::table(w, d, h, seed.wrapping_add(off)).ok(),
            true,
            false,
        );
    }
    for d in [0u64, 101, 202] {
        out.push(UploadedProp::upload(
            scene,
            materials,
            &furniture::chair(seed.wrapping_add(d)),
            true,
            false,
            false,
        ));
    }
    push_opt(
        out,
        scene,
        materials,
        furniture::shelf(SHELF_W, SHELF_D, SHELF_H, 4, true, seed.wrapping_add(53)).ok(),
        true,
        true,
    );
    for (parts, off) in [
        (CHEST_PARTS, 59u64),
        (SOFA_PARTS, 61),
        (BED_PARTS, 67),
        (EASEL_PARTS, 71),
    ] {
        push_compact_boxes(
            out,
            scene,
            materials,
            parts,
            seed.wrapping_add(off),
            false,
            false,
        );
    }
}

#[inline(never)]
fn push_clutter_templates(
    out: &mut Vec<UploadedProp>,
    scene: &mut Scene,
    materials: &mut MaterialCache,
    seed: u64,
) {
    for (w, off) in [(BOOK_ROW_WIDE_W, 73u64), (BOOK_ROW_NARROW_W, 79)] {
        push_opt(
            out,
            scene,
            materials,
            clutter::book_row(w, 0.22, seed.wrapping_add(off)).ok(),
            false,
            false,
        );
    }
    for (n, off) in [(2usize, 83u64), (3, 89), (4, 97)] {
        push_opt(
            out,
            scene,
            materials,
            clutter::book_stack(n, seed.wrapping_add(off)).ok(),
            false,
            false,
        );
    }
    for (parts, off, merge, lod) in [
        (CUP_PARTS, 103u64, true, true),
        (BOTTLE_PARTS, 107, true, true),
        (CANDLESTICK_PARTS, 109, false, true),
    ] {
        push_compact_cyls(
            out,
            scene,
            materials,
            parts,
            seed.wrapping_add(off),
            merge,
            lod,
        );
    }
    push_compact_boxes(
        out,
        scene,
        materials,
        WRITING_BOX_PARTS,
        seed.wrapping_add(113),
        true,
        true,
    );
    push_compact_cyls(
        out,
        scene,
        materials,
        WATCH_PARTS,
        seed.wrapping_add(127),
        true,
        false,
    );
    push_opt(
        out,
        scene,
        materials,
        clutter::picture_frame(PICTURE_BASE_W, PICTURE_BASE_H, seed.wrapping_add(131)).ok(),
        false,
        false,
    );
}

impl RoomFixtures {
    /// Builds and uploads the shared procedural prop library once for all rooms,
    /// attaching lightweight coarse distance stand-ins to shared furniture and clutter.
    #[inline(never)]
    pub(crate) fn build(
        scene: &mut Scene,
        materials: &mut MaterialCache,
        bulb: MeshId,
        shade: MeshId,
        shade_ies: IesId,
        seed: u64,
    ) -> RoomFixtures {
        let mut props = Vec::with_capacity(29);
        push_major_furniture(&mut props, scene, materials, seed);
        push_clutter_templates(&mut props, scene, materials, seed);
        build_fallback_scanned_props(&mut props, scene, materials, seed);

        let pendant = Luminaire::house_linen_drum();
        let (bulb_tint, bulb_em) = pendant.bulb_emissive_pair(0.055, EV100);
        let bulb_mat = Material::unlit([
            bulb_tint[0] * bulb_em,
            bulb_tint[1] * bulb_em,
            bulb_tint[2] * bulb_em,
        ])
        .with_emissive(1.0);
        let (shade_tint, shade_em) = pendant.shade_emissive_pair(EV100);
        let shade_mat = Material::unlit([
            shade_tint[0] * shade_em,
            shade_tint[1] * shade_em,
            shade_tint[2] * shade_em,
        ])
        .with_emissive(1.0);
        let pendant_lumens = pendant.output_lumens();

        RoomFixtures {
            bulb,
            shade,
            shade_ies,
            bulb_mat,
            shade_mat,
            pendant_lumens,
            props,
        }
    }
}
