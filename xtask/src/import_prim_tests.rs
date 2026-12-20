use super::*;
use crate::glb_write::{Doc, Node, Prim};

/// A `.glb` holding one mesh of the given primitive.
fn glb_of(prim: Prim) -> Glb {
    let doc = Doc {
        meshes: vec![("M".into(), vec![prim])],
        nodes: vec![Node {
            mesh: Some(0),
            ..Node::default()
        }],
        roots: vec![0],
        ..Doc::default()
    };
    Glb::parse(&doc.to_glb()).unwrap()
}

/// Two triangles making a unit square in the z = 0 plane (a quad), with
/// optional normals and UVs.
fn quad(normals: bool, uvs: bool) -> Prim {
    Prim {
        positions: vec![
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [1.0, 1.0, 0.0],
            [0.0, 1.0, 0.0],
        ],
        normals: if normals {
            vec![[0.0, 0.0, 1.0]; 4]
        } else {
            Vec::new()
        },
        uvs: if uvs {
            vec![[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]]
        } else {
            Vec::new()
        },
        indices: vec![0, 1, 2, 0, 2, 3],
        ..Prim::default()
    }
}

fn prims(glb: &Glb, world: &Mat4) -> (Vec<(Option<usize>, Mesh)>, Vec<String>) {
    let mut w = Vec::new();
    (mesh_primitives(glb, 0, world, &mut w).unwrap(), w)
}

/// A quad with normals and UVs keeps its 4 shared vertices and 2 triangles,
/// and gets one UV + tangent record per vertex.
#[test]
fn a_full_quad_keeps_its_vertices() {
    let (out, w) = prims(&glb_of(quad(true, true)), &Mat4::IDENTITY);
    let mesh = &out[0].1;
    assert_eq!((mesh.vertex_count(), mesh.triangle_count()), (4, 2));
    assert_eq!(mesh.surface.len(), 4 * SURFACE_STRIDE);
    assert!(w.is_empty());
}

/// glTF puts `v = 0` at the top of an image; simbiguity at the bottom, so
/// `v` becomes `1 − v`: the corner stored at v = 1 reads back at v = 0.
#[test]
fn texture_v_is_flipped() {
    let (out, _) = prims(&glb_of(quad(true, true)), &Mat4::IDENTITY);
    assert_eq!(out[0].1.uv(0), [0.0, 0.0]);
    assert_eq!(out[0].1.uv(2), [1.0, 1.0]);
}

/// Tangents computed from UVs point where `u` grows: along +x for this
/// quad, with sign +1 because `v` grows along normal × tangent = +y.
#[test]
fn computed_tangents_follow_u() {
    let (out, _) = prims(&glb_of(quad(true, true)), &Mat4::IDENTITY);
    let s = &out[0].1.surface;
    for v in 0..4 {
        let t = &s[v * SURFACE_STRIDE + 2..v * SURFACE_STRIDE + 6];
        assert_eq!(t, [1.0, 0.0, 0.0, 1.0], "vertex {v}");
    }
}

/// Without normals glTF asks for flat shading: the two triangles are
/// unwelded into 6 vertices each carrying the face normal, a warning says
/// so, and the original UVs are unwelded alongside positions so flat-shaded
/// meshes keep valid UVs and computed tangents.
#[test]
fn missing_normals_unweld_into_flat_triangles() {
    let (out, w) = prims(&glb_of(quad(false, true)), &Mat4::IDENTITY);
    let mesh = &out[0].1;
    assert_eq!(mesh.vertex_count(), 6);
    assert_eq!(mesh.indices, vec![0, 1, 2, 3, 4, 5]);
    let n = mesh.normal(4);
    assert_eq!((n.x, n.y, n.z), (0.0, 0.0, 1.0));
    assert_eq!(mesh.surface.len(), 6 * SURFACE_STRIDE);
    assert_eq!(mesh.uv(0), [0.0, 0.0]);
    assert_eq!(w, vec!["mesh \"M\" has no normals: computed flat normals"]);
}

/// Under a mirror the flat normal is computed from the flipped face, so it
/// still points out of the front: +z stays +z after x × −1.
#[test]
fn flat_normals_survive_mirroring() {
    let (out, _) = prims(
        &glb_of(quad(false, false)),
        &Mat4::scale(Vec3::new(-1.0, 1.0, 1.0)),
    );
    let n = out[0].1.normal(0);
    assert_eq!((n.x, n.y, n.z), (0.0, 0.0, 1.0));
    assert_eq!(&out[0].1.indices[..3], &[0, 2, 1]);
}

/// `det3` is the determinant of the 3×3 part: 1 for the identity,
/// 2 × 3 × 4 = 24 for a scale, and negative for a mirror.
#[test]
fn det3_detects_mirroring() {
    assert_eq!(det3(&Mat4::IDENTITY), 1.0);
    assert_eq!(det3(&Mat4::scale(Vec3::new(2.0, 3.0, 4.0))), 24.0);
    assert_eq!(det3(&Mat4::scale(Vec3::new(-1.0, 1.0, 1.0))), -1.0);
    assert_eq!(det3(&Mat4::translation(Vec3::new(5.0, 0.0, 0.0))), 1.0);
}

/// `flatten` gives every triangle its own three corners and the face
/// normal from the right-hand rule: (1,0,0) × (0,1,0) = +z.
#[test]
fn flatten_unwelds_with_face_normals() {
    let p = [Vec3::ZERO, Vec3::X, Vec3::Y];
    let (pos, idx, n) = flatten(&p, &[0, 1, 2, 0, 2, 1], false);
    assert_eq!(pos.len(), 6);
    assert_eq!(idx, vec![0, 1, 2, 3, 4, 5]);
    assert_eq!((n[0].z, n[3].z), (1.0, -1.0));
    let (_, _, mirrored) = flatten(&p, &[0, 1, 2], true);
    assert_eq!(mirrored[0].z, -1.0);
}

/// Indices must be whole triangles and only name existing vertices.
#[test]
fn bad_indices_are_refused() {
    let mut p = quad(true, false);
    p.indices = vec![0, 1, 2, 3];
    let g = glb_of(p);
    let e = mesh_primitives(&g, 0, &Mat4::IDENTITY, &mut Vec::new()).unwrap_err();
    assert_eq!(
        e.to_string(),
        "invalid glTF: mesh \"M\": 4 indices is not whole triangles"
    );
    let mut p = quad(true, false);
    p.indices = vec![0, 1, 9];
    let g = glb_of(p);
    let e = mesh_primitives(&g, 0, &Mat4::IDENTITY, &mut Vec::new()).unwrap_err();
    assert_eq!(
        e.to_string(),
        "invalid glTF: mesh \"M\": index 9 but only 4 vertices"
    );
}

/// A primitive with no index list uses its vertices in order, three at a time.
#[test]
fn no_indices_means_in_order() {
    let g = glb_of(quad(true, false));
    let prim = repo_rules::json::parse(r#"{"attributes":{}}"#).unwrap();
    assert_eq!(
        read_indices(&g, &prim, 6, "M").unwrap(),
        vec![0, 1, 2, 3, 4, 5]
    );
}

/// Every stream must have one value per position; a short normal list is
/// an error naming both counts.
#[test]
fn stream_counts_must_match() {
    let mut p = quad(true, false);
    p.normals.pop();
    let g = glb_of(p);
    let e = mesh_primitives(&g, 0, &Mat4::IDENTITY, &mut Vec::new()).unwrap_err();
    assert_eq!(
        e.to_string(),
        "invalid glTF: mesh \"M\": NORMAL has 3 values but POSITION has 4"
    );
}

/// Unknown attributes warn once each (not once per primitive), skinning
/// attributes say why, and morph targets warn that shape keys are at rest.
#[test]
fn attribute_warnings_name_what_was_dropped() {
    let prim = repo_rules::json::parse(r#"{"targets":[{}]}"#).unwrap();
    let attrs = repo_rules::json::parse(r#"{"POSITION":0,"COLOR_0":1,"JOINTS_0":2}"#).unwrap();
    let mut w = Vec::new();
    attribute_warnings(&prim, &attrs, "Box", &mut w);
    attribute_warnings(&repo_rules::json::Json::Null, &attrs, "Box", &mut w);
    assert_eq!(
        w,
        vec![
            "attribute COLOR_0 ignored",
            "attribute JOINTS_0 ignored (skinning is not supported)",
            "mesh \"Box\": morph targets ignored (shape keys are imported at rest)",
        ]
    );
}

/// Points, lines and strips (modes other than 4) are skipped with a warning.
#[test]
fn non_triangle_modes_are_skipped() {
    let json = r#"{"meshes":[{"name":"Wire","primitives":[{"mode":1,"attributes":{}}]}]}"#;
    let mut bytes = Vec::new();
    let mut j = json.as_bytes().to_vec();
    while j.len() % 4 != 0 {
        j.push(b' ');
    }
    bytes.extend_from_slice(b"glTF");
    bytes.extend_from_slice(&2u32.to_le_bytes());
    bytes.extend_from_slice(&((20 + j.len()) as u32).to_le_bytes());
    bytes.extend_from_slice(&(j.len() as u32).to_le_bytes());
    bytes.extend_from_slice(b"JSON");
    bytes.extend_from_slice(&j);
    let g = Glb::parse(&bytes).unwrap();
    let mut w = Vec::new();
    assert!(mesh_primitives(&g, 0, &Mat4::IDENTITY, &mut w)
        .unwrap()
        .is_empty());
    assert_eq!(
        w,
        vec!["mesh \"Wire\" primitive 0: mode 1 is not triangles, skipped"]
    );
}
