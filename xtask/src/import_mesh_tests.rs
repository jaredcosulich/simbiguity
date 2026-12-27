use super::*;
use crate::glb_write::{self, Doc, Mat, Node, Prim};
use simbiguity_render::sbmesh::{Model, PartMaterial};

fn import(doc: &Doc) -> Imported {
    import_glb(&doc.to_glb()).unwrap()
}

pub(super) fn blender_fixture_dir() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("xtask crate lives directly under workspace root")
        .join("assets/models/blender")
}

/// `Prim::from_mesh` copies a mesh into glTF's shape: one position, normal
/// and UV per vertex, the same indices, and `v` flipped to `1 − v` because
/// glTF measures `v` from the top of an image. A mesh without UVs gets none.
#[test]
fn prim_from_mesh_flips_v_for_gltf() {
    let cube = Mesh::cuboid(simbiguity_math::Vec3::new(2.0, 1.0, 1.0));
    let p = Prim::from_mesh(&cube, Some(4));
    assert_eq!(
        (p.positions.len(), p.normals.len(), p.uvs.len()),
        (24, 24, 24)
    );
    assert_eq!(p.indices, cube.indices);
    assert_eq!(p.material, Some(4));
    let [u, v] = cube.uv(0);
    assert_eq!(p.uvs[0], [u as f32, (1.0 - v) as f32]);
    let mut bare = cube.clone();
    bare.surface.clear();
    assert!(Prim::from_mesh(&bare, None).uvs.is_empty());
}

/// A triangle facing +z with normals, as one primitive.
fn tri_prim(material: Option<usize>) -> Prim {
    Prim {
        positions: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
        normals: vec![[0.0, 0.0, 1.0]; 3],
        indices: vec![0, 1, 2],
        material,
        ..Prim::default()
    }
}

/// One node holding the triangle mesh, with `node` customising it.
fn tri_doc(node: Node) -> Doc {
    Doc {
        meshes: vec![("Tri".into(), vec![tri_prim(None)])],
        nodes: vec![Node {
            mesh: Some(0),
            ..node
        }],
        roots: vec![0],
        ..Doc::default()
    }
}

fn position(m: &Model, part: usize, i: usize) -> [f64; 3] {
    let p = m.parts[part].mesh.position(i);
    [p.x, p.y, p.z].map(|x| (x * 1e6).round() / 1e6)
}

/// A flat-shaded cube has 6 faces × 4 corners = 24 vertices (corners are not
/// shared, so each face keeps its own normal) and 6 faces × 2 = 12
/// triangles. (Acceptance row: cube_glb_imports_24_vertices_12_triangles = 12.)
#[test]
fn cube_glb_imports_24_vertices_12_triangles() {
    let out = import(&glb_write::cube());
    assert_eq!(out.model.parts.len(), 1);
    assert_eq!(out.model.vertex_count(), 24);
    assert_eq!(out.model.triangle_count(), 12);
    assert!(out.warnings.is_empty(), "{:?}", out.warnings);
}

/// Importing the cube restores its UVs: glTF stores `v` flipped, and the
/// importer flips it back, so the original mesh comes through unchanged.
#[test]
fn cube_round_trips_through_gltf() {
    let cube = Mesh::cuboid(simbiguity_math::Vec3::new(1.0, 1.0, 1.0));
    let m = &import(&glb_write::cube()).model.parts[0].mesh;
    for i in 0..24 {
        let (a, b) = (m.uv(i), cube.uv(i));
        assert!(
            (a[0] - b[0]).abs() < 1e-6 && (a[1] - b[1]).abs() < 1e-6,
            "uv {i}"
        );
    }
    assert_eq!(m.indices, cube.indices);
}

/// A typical furniture piece stays small: the sample chair encodes to well
/// under the 200 KB budget. (Advisory row: chair_sbmesh_size ≤ 200 KB.)
#[test]
fn chair_sbmesh_size() {
    let bytes = import(&glb_write::chair()).model.encode();
    assert!(bytes.len() <= 200 * 1024, "{} bytes", bytes.len());
}

/// The chair's three materials (oak, fabric, brass) become three parts:
/// every primitive sharing a material is merged into one part.
#[test]
fn chair_merges_primitives_by_material() {
    let out = import(&glb_write::chair());
    assert_eq!(out.model.parts.len(), 3);
    assert!(out.warnings.is_empty(), "{:?}", out.warnings);
}

/// A rigged cube imports in its rest pose with a warning for the skin and
/// for each skinning attribute, so the artist knows why it does not move.
#[test]
fn skinned_cube_warns_and_imports_at_rest() {
    let out = import(&glb_write::skinned_cube());
    assert_eq!(out.model.vertex_count(), 24);
    let joined = out.warnings.join("\n");
    assert!(
        joined.contains("skinning is not supported: 1 skin(s) ignored"),
        "{joined}"
    );
    assert!(joined.contains("attribute JOINTS_0 ignored (skinning is not supported)"));
    assert!(joined.contains("attribute WEIGHTS_0 ignored (skinning is not supported)"));
}

/// A node's translation is baked into its vertices: the triangle moved by
/// (2, 0, −1) has its first corner at (2, 0, −1).
#[test]
fn translation_is_baked_in() {
    let m = import(&tri_doc(Node {
        translation: Some([2.0, 0.0, -1.0]),
        ..Node::default()
    }))
    .model;
    assert_eq!(position(&m, 0, 0), [2.0, 0.0, -1.0]);
    assert_eq!(position(&m, 0, 1), [3.0, 0.0, -1.0]);
}

/// A child's world transform is its parent's times its own: a parent
/// scaled ×2 holding a child moved by (1, 0, 0) puts the child's corner at
/// x = 2, not 1.
#[test]
fn parent_transforms_multiply_into_children() {
    let doc = Doc {
        meshes: vec![("Tri".into(), vec![tri_prim(None)])],
        nodes: vec![
            Node {
                scale: Some([2.0, 2.0, 2.0]),
                children: vec![1],
                ..Node::default()
            },
            Node {
                mesh: Some(0),
                translation: Some([1.0, 0.0, 0.0]),
                ..Node::default()
            },
        ],
        roots: vec![0],
        ..Doc::default()
    };
    let m = import(&doc).model;
    assert_eq!(position(&m, 0, 0), [2.0, 0.0, 0.0]);
    assert_eq!(position(&m, 0, 1), [4.0, 0.0, 0.0]);
}

/// A quarter turn about y (quaternion (0, sin 45°, 0, cos 45°)) carries +x
/// to −z, and the normal turns with it: +z becomes +x.
#[test]
fn rotation_turns_positions_and_normals() {
    let s = std::f64::consts::FRAC_1_SQRT_2;
    let m = import(&tri_doc(Node {
        rotation: Some([0.0, s, 0.0, s]),
        ..Node::default()
    }))
    .model;
    assert_eq!(position(&m, 0, 1), [0.0, 0.0, -1.0]);
    let n = m.parts[0].mesh.normal(0);
    assert!((n.x - 1.0).abs() < 1e-6 && n.z.abs() < 1e-6, "{n:?}");
}

/// Under a non-uniform scale normals move by the inverse transpose, not the
/// matrix: a 45° slope stretched ×2 along x gets flatter, so its normal
/// must tilt *toward* y, staying perpendicular to the surface.
#[test]
fn normals_use_the_inverse_transpose() {
    let s = std::f64::consts::FRAC_1_SQRT_2 as f32;
    let doc = Doc {
        meshes: vec![(
            "Slope".into(),
            vec![Prim {
                positions: vec![[0.0, 0.0, 0.0], [1.0, -1.0, 0.0], [0.0, 0.0, 1.0]],
                normals: vec![[s, s, 0.0]; 3],
                indices: vec![0, 2, 1],
                ..Prim::default()
            }],
        )],
        nodes: vec![Node {
            mesh: Some(0),
            scale: Some([2.0, 1.0, 1.0]),
            ..Node::default()
        }],
        roots: vec![0],
        ..Doc::default()
    };
    let mesh = &import(&doc).model.parts[0].mesh;
    let n = mesh.normal(0);
    let edge = mesh.position(1) - mesh.position(0);
    assert!(n.dot(edge).abs() < 1e-6, "normal stays perpendicular");
    // Hand-computed: (M⁻¹)ᵀ·(1, 1, 0) = (0.5, 1, 0), normalised = (1, 2, 0)/√5.
    assert!((n.x - 1.0 / 5f64.sqrt()).abs() < 1e-6 && (n.y - 2.0 / 5f64.sqrt()).abs() < 1e-6);
}

/// A mirroring scale (x × −1) flips the triangle's winding, so the face
/// that pointed out still points out: indices 0, 1, 2 become 0, 2, 1.
#[test]
fn mirroring_flips_the_winding() {
    let m = import(&tri_doc(Node {
        scale: Some([-1.0, 1.0, 1.0]),
        ..Node::default()
    }))
    .model;
    assert_eq!(m.parts[0].mesh.indices, vec![0, 2, 1]);
    assert_eq!(position(&m, 0, 1), [-1.0, 0.0, 0.0]);
}

/// A mesh used by two nodes (the chair's four legs share one) is copied
/// once per node, each with its own transform.
#[test]
fn shared_meshes_are_instanced_per_node() {
    let doc = Doc {
        meshes: vec![("Tri".into(), vec![tri_prim(None)])],
        nodes: vec![
            Node {
                mesh: Some(0),
                ..Node::default()
            },
            Node {
                mesh: Some(0),
                translation: Some([0.0, 5.0, 0.0]),
                ..Node::default()
            },
        ],
        roots: vec![0, 1],
        ..Doc::default()
    };
    let m = import(&doc).model;
    assert_eq!(m.vertex_count(), 6);
    assert_eq!(position(&m, 0, 3), [0.0, 5.0, 0.0]);
}

/// Material factors come across: base colour, alpha, roughness and
/// metalness of a brass material land in the part's material.
#[test]
fn material_factors_are_kept() {
    let mut doc = tri_doc(Node::default());
    doc.meshes[0].1[0].material = Some(0);
    doc.materials = vec![Mat {
        name: "Brass".into(),
        color: [0.9, 0.6, 0.2, 0.5],
        metallic: 1.0,
        roughness: 0.25,
    }];
    let mat = import(&doc).model.parts[0].material;
    assert_eq!(mat.color, [0.9, 0.6, 0.2]);
    assert_eq!((mat.alpha, mat.metallic, mat.roughness), (0.5, 1.0, 0.25));
}

/// A primitive with no material gets glTF's default material.
#[test]
fn no_material_means_the_default() {
    let mat = import(&tri_doc(Node::default())).model.parts[0].material;
    assert_eq!(mat, PartMaterial::default());
}

/// A node that is its own child would loop forever; the importer stops
/// with an error instead.
#[test]
fn a_node_cycle_is_an_error() {
    let doc = tri_doc(Node {
        children: vec![0],
        ..Node::default()
    });
    let e = import_glb(&doc.to_glb()).unwrap_err();
    assert_eq!(
        e.to_string(),
        "invalid glTF: the node hierarchy has a cycle"
    );
}

/// A scene with no meshes imports as an empty model and says so.
#[test]
fn an_empty_scene_warns() {
    let doc = Doc {
        nodes: vec![Node::default()],
        roots: vec![0],
        ..Doc::default()
    };
    let out = import(&doc);
    assert!(out.model.parts.is_empty());
    assert_eq!(
        out.warnings,
        vec!["the scene has no triangle meshes: the model is empty"]
    );
}

/// Bytes that are not a `.glb` are refused with the container error.
#[test]
fn non_glb_bytes_are_refused() {
    assert_eq!(import_glb(b"SBMS....").unwrap_err(), GltfError::NotGlb);
}

/// A required extension (Draco compression) cannot be skipped, so the file
/// is refused with a hint; a merely *used* one is skipped with a warning.
#[test]
fn required_extensions_refuse_used_ones_warn() {
    let req = repo_rules::json::parse(r#"{"extensionsRequired":["KHR_draco_mesh_compression"]}"#)
        .unwrap();
    let e = check_extensions(&req, &mut Vec::new()).unwrap_err();
    assert!(e.to_string().contains("KHR_draco_mesh_compression"));
    let used = repo_rules::json::parse(
        r#"{"extensionsUsed":["KHR_texture_transform","KHR_materials_emissive_strength"]}"#,
    )
    .unwrap();
    let mut w = Vec::new();
    check_extensions(&used, &mut w).unwrap();
    assert_eq!(w, vec!["extension KHR_texture_transform is ignored"]);
}

/// Animations, cameras and texture images are each counted in a warning.
#[test]
fn top_level_features_are_counted_in_warnings() {
    let json =
        repo_rules::json::parse(r#"{"animations":[{},{}],"cameras":[{}],"images":[{}]}"#).unwrap();
    let mut w = Vec::new();
    top_level_warnings(&json, &mut w);
    assert_eq!(w.len(), 3);
    assert_eq!(w[0], "2 animation(s) ignored");
    assert_eq!(w[1], "1 camera(s) ignored");
}

/// With no scenes, every node that is nobody's child is a root.
#[test]
fn roots_without_scenes_are_parentless_nodes() {
    let json = repo_rules::json::parse(r#"{"nodes":[{"children":[2]},{},{}]}"#).unwrap();
    assert_eq!(roots(&json).unwrap(), vec![0, 1]);
    let bad = repo_rules::json::parse(r#"{"scenes":[{"nodes":[0]}],"scene":4}"#).unwrap();
    assert!(roots(&bad).is_err());
}

/// A node's `matrix` is used as given (column-major, like glTF): a matrix
/// whose last column is (1, 2, 3) translates by (1, 2, 3).
#[test]
fn a_node_matrix_is_column_major() {
    let node =
        repo_rules::json::parse(r#"{"matrix":[1,0,0,0, 0,1,0,0, 0,0,1,0, 1,2,3,1]}"#).unwrap();
    let m = local_transform(&node, 0).unwrap();
    let p = m.transform_point(simbiguity_math::Vec3::ZERO);
    assert_eq!((p.x, p.y, p.z), (1.0, 2.0, 3.0));
    let bad = repo_rules::json::parse(r#"{"translation":[1,2]}"#).unwrap();
    assert_eq!(
        local_transform(&bad, 5).unwrap_err().to_string(),
        "invalid glTF: node 5 has a bad translation"
    );
}

/// Transmission, IOR, and volume extensions are recognised in `extensionsUsed`
/// without ignored-extension warnings, and `part_material` copies them onto
/// `PartMaterial`.
#[test]
fn transmission_khr_extensions_are_accepted_and_mapped_to_part_material() {
    let used = repo_rules::json::parse(
        r#"{"extensionsUsed":["KHR_materials_transmission","KHR_materials_ior","KHR_materials_volume"]}"#,
    )
    .unwrap();
    let mut w = Vec::new();
    check_extensions(&used, &mut w).unwrap();
    assert!(w.is_empty(), "unexpected warnings: {w:?}");

    let json = r#"{
        "materials": [{
            "name": "GreenGlass",
            "pbrMetallicRoughness": {
                "baseColorFactor": [0.9, 1.0, 0.9, 1.0],
                "metallicFactor": 0.0,
                "roughnessFactor": 0.05
            },
            "extensions": {
                "KHR_materials_transmission": { "transmissionFactor": 1.0 },
                "KHR_materials_ior": { "ior": 1.52 },
                "KHR_materials_volume": {
                    "attenuationColor": [0.18, 0.65, 0.16],
                    "attenuationDistance": 0.05
                }
            }
        }]
    }"#;
    let glb = Glb {
        json: repo_rules::json::parse(json).unwrap(),
        bin: Vec::new(),
    };
    let mat = part_material(&glb, Some(0), &mut w).unwrap();
    assert!(w.is_empty());
    assert_eq!(mat.transmission, 1.0);
    assert!((mat.ior - 1.52).abs() < 1e-6);
    assert_eq!(mat.attenuation_color, [0.18, 0.65, 0.16]);
    assert!((mat.attenuation_distance - 0.05).abs() < 1e-6);
}

/// `ImportOptions::scanned_pipeline` builds a descending QEM LOD chain,
/// lowest-LOD physics collider, and catalog material mappings on a multi-part
/// `.glb`, and respects floor-centring + target-height normalisation.
#[test]
fn scanned_pipeline_generates_lod_chain_collider_and_catalog_materials() {
    let sphere = Mesh::sphere(0.5, 16, 24);
    let doc = Doc {
        meshes: vec![("Vase".into(), vec![Prim::from_mesh(&sphere, Some(0))])],
        nodes: vec![Node {
            mesh: Some(0),
            translation: Some([2.0, 3.0, -1.0]),
            ..Node::default()
        }],
        roots: vec![0],
        materials: vec![Mat {
            name: "CeramicVase".into(),
            color: [0.9, 0.88, 0.84, 1.0],
            metallic: 0.0,
            roughness: 0.25,
        }],
        ..Doc::default()
    };
    let mut opts = ImportOptions::scanned_pipeline();
    opts.target_height_m = Some(0.26);
    opts.floor_center = true;

    let imported = import_glb_with_options(&doc.to_glb(), &opts).unwrap();
    assert_eq!(imported.model.catalog_materials, vec!["porcelain"]);
    assert!(
        !imported.model.lods.is_empty(),
        "expected >= 1 generated LOD level"
    );
    assert!(imported.collider_triangles > 0 && imported.collider_triangles <= 64);
    assert!(imported.model.collider.is_some());
    let bounds = imported.model.bounds();
    assert!(bounds.min.y.abs() < 1e-3, "min.y={}", bounds.min.y);
    assert!(((bounds.max.y - bounds.min.y) - 0.26).abs() < 1e-3);
}

/// `infer_catalog_material` maps material names, texture hints, and fallback
/// PBR parameters onto valid catalog material ids.
#[test]
fn infer_catalog_material_maps_names_hints_and_pbr_factors() {
    use simbiguity_render::sbmesh::PartMaterial;
    let d = PartMaterial::default();
    assert_eq!(infer_catalog_material("Boulder_01", None, &d), "granite");
    assert_eq!(
        infer_catalog_material("unnamed", Some("slate_diff.jpg"), &d),
        "slate"
    );
    assert_eq!(infer_catalog_material("AntiqueBrass", None, &d), "brass");
    assert_eq!(infer_catalog_material("OakWood", None, &d), "oak");
    assert_eq!(
        infer_catalog_material("PorcelainGlaze", None, &d),
        "porcelain"
    );
    let metal = PartMaterial {
        color: [0.8, 0.8, 0.82],
        metallic: 0.9,
        roughness: 0.2,
        ..d
    };
    assert_eq!(
        infer_catalog_material("unnamed", None, &metal),
        "brushed-steel"
    );
}

/// Required acceptance test (`clutter_placement_is_deterministic`, 0 differences):
/// dressing and furnishing the ten-room house twice with the same seed yields
/// zero node, transform, or LOD-selection differences across every room.
#[test]
fn clutter_placement_is_deterministic() {
    assert!(!default_lod_specs().is_empty());
    let (scene_a, _) = simbiguity_house_wasm::house_scene::house_scene_with_seed(202);
    let (scene_b, _) = simbiguity_house_wasm::house_scene::house_scene_with_seed(202);
    let mut differences = scene_a.nodes.len().abs_diff(scene_b.nodes.len());
    for (a, b) in scene_a.nodes.iter().zip(scene_b.nodes.iter()) {
        if a.mesh != b.mesh || a.transform != b.transform || a.lod != b.lod {
            differences += 1;
        }
        if !a.lod.is_empty() {
            let th: Vec<f64> = a.lod.iter().map(|l| l.below_pixels).collect();
            let ca = simbiguity_render::cull::select_lod_chain(&th, 24.0, 0.2);
            let cb = simbiguity_render::cull::select_lod_chain(&th, 24.0, 0.2);
            if ca != cb {
                differences += 1;
            }
        }
    }
    assert!(
        scene_a.nodes.len() > 200,
        "expected furnished/dressed nodes"
    );
    assert_eq!(differences, 0);
}
