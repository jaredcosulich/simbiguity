//! Shared procedural prop uploads, coarse distance stand-ins, and material
//! resolution for [`crate::furnishing`].

use std::vec;
use std::vec::Vec;

use simbiguity_geometry::{Transform, TriMesh};
use simbiguity_math::{Mat4, Vec3};
use simbiguity_props::dimensions::TABLE_HEIGHT;
use simbiguity_props::{clutter, furniture, mouldings, Prop};
use simbiguity_render::{
    CellId, Finish, IesId, LodLevel, Material, MaterialCache, Mesh, MeshId, NodeId, Scene,
};

use crate::furnishing::compact::{
    compact_box_prop, compact_cylinder_prop, BED_PARTS, BOTTLE_PARTS, CANDLESTICK_PARTS,
    CHEST_PARTS, CUP_PARTS, EASEL_PARTS, SOFA_PARTS, WATCH_PARTS, WRITING_BOX_PARTS,
};
use crate::furnishing::scanned::build_fallback_scanned_props;
use crate::house_scene::{Builder, ROOM, WALL};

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
        tf: Mat4,
        room_id: CellId,
        lod_nodes: &mut Vec<NodeId>,
    ) -> Vec<NodeId> {
        let mut nodes = Vec::with_capacity(self.0.len());
        for part in &self.0 {
            let n = b.s.add_node(part.mesh, tf, part.material);
            if !part.lod.is_empty() {
                b.s.node_mut(n).lod = part.lod.clone();
                lod_nodes.push(n);
            }
            b.level.place(room_id, n);
            nodes.push(n);
        }
        nodes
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

/// Shared meshes and material handles reused across every room in the house.
pub(crate) struct RoomFixtures {
    pub(crate) bulb: MeshId,
    pub(crate) shade: MeshId,
    pub(crate) shade_ies: IesId,
    pub(crate) skirting_x: UploadedProp,
    pub(crate) rug: UploadedProp,
    pub(crate) runner_rug: UploadedProp,
    pub(crate) table: UploadedProp,
    pub(crate) console_table: UploadedProp,
    pub(crate) coffee_table: UploadedProp,
    pub(crate) chairs: [UploadedProp; 3],
    pub(crate) shelf: UploadedProp,
    pub(crate) chest: UploadedProp,
    pub(crate) sofa: UploadedProp,
    pub(crate) bed: UploadedProp,
    pub(crate) easel: UploadedProp,
    pub(crate) book_row_wide: UploadedProp,
    pub(crate) book_row_narrow: UploadedProp,
    pub(crate) book_stack_2: UploadedProp,
    pub(crate) book_stack_3: UploadedProp,
    pub(crate) book_stack_4: UploadedProp,
    pub(crate) cup: UploadedProp,
    pub(crate) bottle: UploadedProp,
    pub(crate) candlestick_unlit: UploadedProp,
    pub(crate) writing_box: UploadedProp,
    pub(crate) pocket_watch: UploadedProp,
    pub(crate) picture: UploadedProp,
    pub(crate) fallback_ceramic_vase: UploadedProp,
    pub(crate) fallback_brass_vase: UploadedProp,
    pub(crate) fallback_alarm_clock: UploadedProp,
    pub(crate) fallback_brass_lantern: UploadedProp,
}

struct MajorFurniture {
    skirting_x: UploadedProp,
    rug: UploadedProp,
    runner_rug: UploadedProp,
    table: UploadedProp,
    console_table: UploadedProp,
    coffee_table: UploadedProp,
    chairs: [UploadedProp; 3],
    shelf: UploadedProp,
    chest: UploadedProp,
    sofa: UploadedProp,
    bed: UploadedProp,
    easel: UploadedProp,
}

struct ClutterTemplates {
    book_row_wide: UploadedProp,
    book_row_narrow: UploadedProp,
    book_stack_2: UploadedProp,
    book_stack_3: UploadedProp,
    book_stack_4: UploadedProp,
    cup: UploadedProp,
    bottle: UploadedProp,
    candlestick_unlit: UploadedProp,
    writing_box: UploadedProp,
    pocket_watch: UploadedProp,
    picture: UploadedProp,
}

#[inline(never)]
fn upload_opt(
    scene: &mut Scene,
    materials: &mut MaterialCache,
    prop: Option<Prop>,
    triplanar: bool,
    merge_parts: bool,
) -> UploadedProp {
    prop.map(|p| UploadedProp::upload(scene, materials, &p, triplanar, merge_parts, false))
        .unwrap_or_else(|| UploadedProp(Vec::new()))
}

#[inline(never)]
fn upload_compact_boxes(
    scene: &mut Scene,
    materials: &mut MaterialCache,
    parts: &[crate::furnishing::compact::BoxPart],
    seed: u64,
    merge_parts: bool,
    build_lods: bool,
) -> UploadedProp {
    UploadedProp::upload(
        scene,
        materials,
        &compact_box_prop(parts, seed),
        true,
        merge_parts,
        build_lods,
    )
}

#[inline(never)]
fn upload_compact_cyls(
    scene: &mut Scene,
    materials: &mut MaterialCache,
    parts: &[crate::furnishing::compact::CylPart],
    seed: u64,
    merge_parts: bool,
    build_lods: bool,
) -> UploadedProp {
    UploadedProp::upload(
        scene,
        materials,
        &compact_cylinder_prop(parts, seed),
        false,
        merge_parts,
        build_lods,
    )
}

#[inline(never)]
fn build_major_furniture(
    scene: &mut Scene,
    materials: &mut MaterialCache,
    seed: u64,
) -> MajorFurniture {
    let half = ROOM * 0.5 - WALL * 0.5 - 0.002;
    let skirting_x = upload_opt(
        scene,
        materials,
        mouldings::skirting(
            &[Vec3::new(-half, 0.0, 0.0), Vec3::new(half, 0.0, 0.0)],
            "pine",
            seed.wrapping_add(21),
        )
        .ok()
        .map(|mut sk| {
            for p in &mut sk.parts {
                p.tint = [0.92, 0.90, 0.85];
            }
            sk
        }),
        true,
        true,
    );
    let rug = upload_opt(
        scene,
        materials,
        clutter::rug(2.1, 1.45, seed.wrapping_add(31)).ok(),
        false,
        true,
    );
    let runner_rug = upload_opt(
        scene,
        materials,
        clutter::rug(2.25, 0.86, seed.wrapping_add(37)).ok(),
        false,
        true,
    );
    let table = upload_opt(
        scene,
        materials,
        furniture::table(1.22, 0.72, TABLE_HEIGHT, seed.wrapping_add(41)).ok(),
        true,
        false,
    );
    let console_table = upload_opt(
        scene,
        materials,
        furniture::table(1.12, 0.40, TABLE_HEIGHT, seed.wrapping_add(43)).ok(),
        true,
        false,
    );
    let coffee_table = upload_opt(
        scene,
        materials,
        furniture::table(0.88, 0.54, 0.45, seed.wrapping_add(47)).ok(),
        true,
        false,
    );
    let chairs = [0u64, 101, 202].map(|d| {
        UploadedProp::upload(
            scene,
            materials,
            &furniture::chair(seed.wrapping_add(d)),
            true,
            false,
            false,
        )
    });
    let shelf = upload_opt(
        scene,
        materials,
        furniture::shelf(SHELF_W, SHELF_D, SHELF_H, 4, true, seed.wrapping_add(53)).ok(),
        true,
        true,
    );
    let chest = upload_compact_boxes(
        scene,
        materials,
        CHEST_PARTS,
        seed.wrapping_add(59),
        false,
        false,
    );
    let sofa = upload_compact_boxes(
        scene,
        materials,
        SOFA_PARTS,
        seed.wrapping_add(61),
        false,
        false,
    );
    let bed = upload_compact_boxes(
        scene,
        materials,
        BED_PARTS,
        seed.wrapping_add(67),
        false,
        false,
    );
    let easel = upload_compact_boxes(
        scene,
        materials,
        EASEL_PARTS,
        seed.wrapping_add(71),
        false,
        false,
    );

    MajorFurniture {
        skirting_x,
        rug,
        runner_rug,
        table,
        console_table,
        coffee_table,
        chairs,
        shelf,
        chest,
        sofa,
        bed,
        easel,
    }
}

#[inline(never)]
fn build_clutter_templates(
    scene: &mut Scene,
    materials: &mut MaterialCache,
    seed: u64,
) -> ClutterTemplates {
    let book_row_wide = upload_opt(
        scene,
        materials,
        clutter::book_row(BOOK_ROW_WIDE_W, 0.22, seed.wrapping_add(73)).ok(),
        false,
        false,
    );
    let book_row_narrow = upload_opt(
        scene,
        materials,
        clutter::book_row(BOOK_ROW_NARROW_W, 0.22, seed.wrapping_add(79)).ok(),
        false,
        false,
    );
    let book_stack_2 = upload_opt(
        scene,
        materials,
        clutter::book_stack(2, seed.wrapping_add(83)).ok(),
        false,
        false,
    );
    let book_stack_3 = upload_opt(
        scene,
        materials,
        clutter::book_stack(3, seed.wrapping_add(89)).ok(),
        false,
        false,
    );
    let book_stack_4 = upload_opt(
        scene,
        materials,
        clutter::book_stack(4, seed.wrapping_add(97)).ok(),
        false,
        false,
    );
    let cup = upload_compact_cyls(
        scene,
        materials,
        CUP_PARTS,
        seed.wrapping_add(103),
        true,
        true,
    );
    let bottle = upload_compact_cyls(
        scene,
        materials,
        BOTTLE_PARTS,
        seed.wrapping_add(107),
        true,
        true,
    );
    let candlestick_unlit = upload_compact_cyls(
        scene,
        materials,
        CANDLESTICK_PARTS,
        seed.wrapping_add(109),
        false,
        true,
    );
    let writing_box = upload_compact_boxes(
        scene,
        materials,
        WRITING_BOX_PARTS,
        seed.wrapping_add(113),
        true,
        true,
    );
    let pocket_watch = upload_compact_cyls(
        scene,
        materials,
        WATCH_PARTS,
        seed.wrapping_add(127),
        true,
        false,
    );
    let picture = upload_opt(
        scene,
        materials,
        clutter::picture_frame(PICTURE_BASE_W, PICTURE_BASE_H, seed.wrapping_add(131)).ok(),
        false,
        false,
    );

    ClutterTemplates {
        book_row_wide,
        book_row_narrow,
        book_stack_2,
        book_stack_3,
        book_stack_4,
        cup,
        bottle,
        candlestick_unlit,
        writing_box,
        pocket_watch,
        picture,
    }
}

impl RoomFixtures {
    /// Builds and uploads the shared procedural prop library once for all rooms,
    /// attaching lightweight coarse distance stand-ins to shared furniture and clutter.
    pub(crate) fn build(
        scene: &mut Scene,
        materials: &mut MaterialCache,
        bulb: MeshId,
        shade: MeshId,
        shade_ies: IesId,
        seed: u64,
    ) -> RoomFixtures {
        let major = build_major_furniture(scene, materials, seed);
        let cl = build_clutter_templates(scene, materials, seed);
        let fb = build_fallback_scanned_props(scene, materials, seed);

        RoomFixtures {
            bulb,
            shade,
            shade_ies,
            skirting_x: major.skirting_x,
            rug: major.rug,
            runner_rug: major.runner_rug,
            table: major.table,
            console_table: major.console_table,
            coffee_table: major.coffee_table,
            chairs: major.chairs,
            shelf: major.shelf,
            chest: major.chest,
            sofa: major.sofa,
            bed: major.bed,
            easel: major.easel,
            book_row_wide: cl.book_row_wide,
            book_row_narrow: cl.book_row_narrow,
            book_stack_2: cl.book_stack_2,
            book_stack_3: cl.book_stack_3,
            book_stack_4: cl.book_stack_4,
            cup: cl.cup,
            bottle: cl.bottle,
            candlestick_unlit: cl.candlestick_unlit,
            writing_box: cl.writing_box,
            pocket_watch: cl.pocket_watch,
            picture: cl.picture,
            fallback_ceramic_vase: fb.ceramic_vase,
            fallback_brass_vase: fb.brass_vase,
            fallback_alarm_clock: fb.alarm_clock,
            fallback_brass_lantern: fb.brass_lantern,
        }
    }
}
