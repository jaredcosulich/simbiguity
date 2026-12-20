//! One glTF **primitive** → one [`Mesh`] in world space.
//!
//! A glTF mesh is a list of primitives; each primitive is a set of
//! attribute streams (`POSITION`, `NORMAL`, `TEXCOORD_0`, `TANGENT`) plus an
//! optional index list and a material. [`mesh_primitives`] reads each one in
//! four small stages, so each can be tested on its own:
//!
//! 1. [`attribute_warnings`] — say which streams are dropped (skin weights,
//!    vertex colours, morph targets).
//! 2. [`read_streams`] and [`read_indices`] — follow the accessors and check
//!    every stream has one value per vertex and every index is in range.
//! 3. [`world_vertices`] — move positions by `M` and normals by `(M⁻¹)ᵀ`; with
//!    no normals, unweld into flat triangles. Mirroring flips the winding.
//! 4. [`surface_stream`] — flip `v` to `1 − v` and carry (or compute) the
//!    tangents, for normal mapping.

use simbiguity_math::{Mat4, Vec3};
use simbiguity_render::mesh::{Mesh, SURFACE_STRIDE};

use repo_rules::json::Json;

use crate::gltf::{Accessor, Glb, GltfError};

/// The attribute streams this importer reads from one primitive.
#[derive(Debug, Clone)]
pub(crate) struct Streams {
    /// `POSITION`: always present; its count is the vertex count.
    pub pos: Accessor,
    /// `NORMAL`, if given.
    pub normals: Option<Accessor>,
    /// `TEXCOORD_0`, if given.
    pub uvs: Option<Accessor>,
    /// `TANGENT` (xyz + handedness w), if given.
    pub tangents: Option<Accessor>,
}

/// Every triangle primitive of mesh `mesh`, transformed by `world`, with
/// its material index.
pub(crate) fn mesh_primitives(
    glb: &Glb,
    mesh: usize,
    world: &Mat4,
    warnings: &mut Vec<String>,
) -> Result<Vec<(Option<usize>, Mesh)>, GltfError> {
    let m = glb.item("meshes", mesh)?;
    let name = m.get("name").and_then(Json::as_str).unwrap_or("unnamed");
    let mut out = Vec::new();
    for (p, prim) in m
        .get("primitives")
        .map(Json::items)
        .unwrap_or(&[])
        .iter()
        .enumerate()
    {
        let mode = prim.get("mode").and_then(Json::as_usize).unwrap_or(4);
        if mode != 4 {
            warnings.push(format!(
                "mesh \"{name}\" primitive {p}: mode {mode} is not triangles, skipped"
            ));
            continue;
        }
        let attrs = prim
            .get("attributes")
            .ok_or_else(|| GltfError::Invalid(format!("mesh \"{name}\" has no attributes")))?;
        attribute_warnings(prim, attrs, name, warnings);
        let streams = read_streams(glb, attrs, name, p)?;
        let indices = read_indices(glb, prim, streams.pos.count(), name)?;
        let mirrored = det3(world) < 0.0;
        let orig_indices = indices.clone();
        let (positions, normals, indices) =
            world_vertices(&streams, world, indices, name, warnings);
        let mut mesh = Mesh::default();
        for (p, n) in positions.iter().zip(&normals) {
            mesh.vertices.extend_from_slice(&[
                p.x as f32, p.y as f32, p.z as f32, n.x as f32, n.y as f32, n.z as f32,
            ]);
        }
        mesh.indices = indices;
        if mirrored {
            for t in mesh.indices.chunks_mut(3) {
                t.swap(1, 2);
            }
        }
        mesh.surface = surface_stream(&mesh, &streams, &orig_indices, world, mirrored);
        let material = prim.get("material").and_then(Json::as_usize);
        out.push((material, mesh));
    }
    Ok(out)
}

/// Warns once for each attribute stream the importer drops, and for morph
/// targets (Blender shape keys), which are imported at rest.
pub(crate) fn attribute_warnings(
    prim: &Json,
    attrs: &Json,
    name: &str,
    warnings: &mut Vec<String>,
) {
    for key in attrs.keys() {
        if !matches!(key, "POSITION" | "NORMAL" | "TEXCOORD_0" | "TANGENT") {
            let why = if key.starts_with("JOINTS") || key.starts_with("WEIGHTS") {
                " (skinning is not supported)"
            } else {
                ""
            };
            let w = format!("attribute {key} ignored{why}");
            if !warnings.contains(&w) {
                warnings.push(w);
            }
        }
    }
    if prim.get("targets").is_some() {
        warnings.push(format!(
            "mesh \"{name}\": morph targets ignored (shape keys are imported at rest)"
        ));
    }
}

/// Reads the four streams; `POSITION` is required and every other stream
/// must have exactly one value per position.
pub(crate) fn read_streams(
    glb: &Glb,
    attrs: &Json,
    name: &str,
    p: usize,
) -> Result<Streams, GltfError> {
    let get = |k: &str| -> Result<Option<Accessor>, GltfError> {
        attrs
            .get(k)
            .and_then(Json::as_usize)
            .map(|i| glb.accessor(i))
            .transpose()
    };
    let pos = get("POSITION")?.ok_or_else(|| {
        GltfError::Invalid(format!("mesh \"{name}\" primitive {p} has no POSITION"))
    })?;
    let streams = Streams {
        normals: get("NORMAL")?,
        uvs: get("TEXCOORD_0")?,
        tangents: get("TANGENT")?,
        pos,
    };
    let n = streams.pos.count();
    for (k, a) in [
        ("NORMAL", &streams.normals),
        ("TEXCOORD_0", &streams.uvs),
        ("TANGENT", &streams.tangents),
    ] {
        if let Some(a) = a {
            if a.count() != n {
                return Err(GltfError::Invalid(format!(
                    "mesh \"{name}\": {k} has {} values but POSITION has {n}",
                    a.count()
                )));
            }
        }
    }
    Ok(streams)
}

/// The primitive's index list (or `0..n` when it has none), checked to be
/// whole triangles that only name existing vertices.
pub(crate) fn read_indices(
    glb: &Glb,
    prim: &Json,
    n: usize,
    name: &str,
) -> Result<Vec<u32>, GltfError> {
    let indices: Vec<u32> = match prim.get("indices").and_then(Json::as_usize) {
        Some(i) => glb.accessor(i)?.values.iter().map(|&x| x as u32).collect(),
        None => (0..n as u32).collect(),
    };
    if indices.len() % 3 != 0 {
        return Err(GltfError::Invalid(format!(
            "mesh \"{name}\": {} indices is not whole triangles",
            indices.len()
        )));
    }
    if let Some(bad) = indices.iter().find(|&&i| i as usize >= n) {
        return Err(GltfError::Invalid(format!(
            "mesh \"{name}\": index {bad} but only {n} vertices"
        )));
    }
    Ok(indices)
}

/// World-space positions and unit normals, one per vertex, and the index
/// list that goes with them. Positions move by `world`; normals by its
/// inverse transpose. Without normals glTF asks for flat shading, so every
/// triangle gets its own three vertices carrying the face normal (and a
/// warning says so). The winding is *not* flipped here.
pub(crate) fn world_vertices(
    s: &Streams,
    world: &Mat4,
    indices: Vec<u32>,
    name: &str,
    warnings: &mut Vec<String>,
) -> (Vec<Vec3>, Vec<Vec3>, Vec<u32>) {
    let n = s.pos.count();
    let positions: Vec<Vec3> = (0..n)
        .map(|i| {
            let [x, y, z] = s.pos.get::<3>(i);
            world.transform_point(Vec3::new(x, y, z))
        })
        .collect();
    match &s.normals {
        Some(nm) => {
            let normal_matrix = world.inverse().map(|i| i.transpose()).unwrap_or(*world);
            let norms = (0..n)
                .map(|i| {
                    let [x, y, z] = nm.get::<3>(i);
                    unit(normal_matrix.transform_vector(Vec3::new(x, y, z)), Vec3::Y)
                })
                .collect();
            (positions, norms, indices)
        }
        None => {
            warnings.push(format!(
                "mesh \"{name}\" has no normals: computed flat normals"
            ));
            let (p, idx, norms) = flatten(&positions, &indices, det3(world) < 0.0);
            (p, norms, idx)
        }
    }
}

/// The mesh's UV + tangent floats ([`SURFACE_STRIDE`] per vertex), or none
/// when the primitive has no UVs. `v` becomes `1 − v`; a given tangent is
/// moved by `world`, and its sign `w` negated (flipping `v` reverses the
/// bitangent) and negated again if `world` mirrors. Without given tangents
/// (or when flat normals unwelded the vertices) UVs are unwelded to match and
/// tangents are computed from the UVs via Lengyel's method.
pub(crate) fn surface_stream(
    mesh: &Mesh,
    s: &Streams,
    orig_indices: &[u32],
    world: &Mat4,
    mirrored: bool,
) -> Vec<f32> {
    let Some(uv) = &s.uvs else {
        return Vec::new();
    };
    let count = mesh.vertex_count();
    let flip = if mirrored { -1.0 } else { 1.0 };
    let uv_flipped: Vec<[f64; 2]> = if s.normals.is_some() {
        (0..count)
            .map(|i| {
                let [u, v] = uv.get::<2>(i);
                [u, 1.0 - v]
            })
            .collect()
    } else {
        // Flat-shaded mesh was unwelded in `orig_indices` order; follow the
        // same corners so textured UV-bearing meshes keep UVs and tangents.
        if orig_indices.len() != count {
            return Vec::new();
        }
        orig_indices
            .iter()
            .map(|&idx| {
                let [u, v] = uv.get::<2>(idx as usize);
                [u, 1.0 - v]
            })
            .collect()
    };
    let given: Option<Vec<(Vec3, f64)>> = if s.normals.is_some() {
        s.tangents.as_ref().map(|t| {
            (0..count)
                .map(|i| {
                    let [x, y, z, w] = t.get::<4>(i);
                    let v = unit(world.transform_vector(Vec3::new(x, y, z)), Vec3::X);
                    (v, -w * flip)
                })
                .collect()
        })
    } else {
        None
    };
    let tan = given.unwrap_or_else(|| compute_tangents(mesh, &uv_flipped));
    let mut out = Vec::with_capacity(count * SURFACE_STRIDE);
    for i in 0..count {
        let (t, w) = tan[i];
        let [u, v] = uv_flipped[i];
        out.extend_from_slice(&[
            u as f32, v as f32, t.x as f32, t.y as f32, t.z as f32, w as f32,
        ]);
    }
    out
}

/// Determinant of the upper-left 3×3: negative when `m` mirrors.
pub(crate) fn det3(m: &Mat4) -> f64 {
    let a = |r: usize, c: usize| m.m[c * 4 + r];
    a(0, 0) * (a(1, 1) * a(2, 2) - a(1, 2) * a(2, 1))
        - a(0, 1) * (a(1, 0) * a(2, 2) - a(1, 2) * a(2, 0))
        + a(0, 2) * (a(1, 0) * a(2, 1) - a(1, 1) * a(2, 0))
}

/// `v` scaled to length 1, or `fallback` when `v` is (nearly) zero.
fn unit(v: Vec3, fallback: Vec3) -> Vec3 {
    v.normalize().unwrap_or(fallback)
}

/// Unwelds an indexed mesh so every triangle has its own vertices and a
/// face normal.
pub(crate) fn flatten(
    positions: &[Vec3],
    indices: &[u32],
    mirrored: bool,
) -> (Vec<Vec3>, Vec<u32>, Vec<Vec3>) {
    let mut p = Vec::with_capacity(indices.len());
    let mut n = Vec::with_capacity(indices.len());
    for t in indices.chunks(3) {
        let (a, b, c) = (
            positions[t[0] as usize],
            positions[t[1] as usize],
            positions[t[2] as usize],
        );
        let face = (b - a).cross(c - a);
        let face = unit(if mirrored { -face } else { face }, Vec3::Y);
        p.extend_from_slice(&[a, b, c]);
        n.extend_from_slice(&[face, face, face]);
    }
    let idx = (0..p.len() as u32).collect();
    (p, idx, n)
}

/// Per-vertex tangents from UVs (Lengyel's method): each triangle's
/// direction of increasing `u` is accumulated at its corners, then made
/// perpendicular to the normal (Gram–Schmidt). The sign `w` records whether
/// `v` grows along `normal × tangent` (+1) or against it (−1).
pub(crate) fn compute_tangents(mesh: &Mesh, uv: &[[f64; 2]]) -> Vec<(Vec3, f64)> {
    let n = mesh.vertex_count();
    let mut tan = vec![Vec3::ZERO; n];
    let mut bit = vec![Vec3::ZERO; n];
    for t in mesh.indices.chunks(3) {
        let (i0, i1, i2) = (t[0] as usize, t[1] as usize, t[2] as usize);
        let (p0, p1, p2) = (mesh.position(i0), mesh.position(i1), mesh.position(i2));
        let (e1, e2) = (p1 - p0, p2 - p0);
        let (du1, dv1) = (uv[i1][0] - uv[i0][0], uv[i1][1] - uv[i0][1]);
        let (du2, dv2) = (uv[i2][0] - uv[i0][0], uv[i2][1] - uv[i0][1]);
        let det = du1 * dv2 - du2 * dv1;
        if det.abs() < 1e-20 {
            continue;
        }
        let r = 1.0 / det;
        let sdir = (e1 * dv2 - e2 * dv1) * r;
        let tdir = (e2 * du1 - e1 * du2) * r;
        for i in [i0, i1, i2] {
            tan[i] += sdir;
            bit[i] += tdir;
        }
    }
    (0..n)
        .map(|i| {
            let nn = mesh.normal(i);
            let t = tan[i] - nn * nn.dot(tan[i]);
            let fallback = if nn.x.abs() < 0.9 { Vec3::X } else { Vec3::Y };
            let t = unit(t, unit(fallback - nn * nn.dot(fallback), Vec3::Z));
            let w = if nn.cross(t).dot(bit[i]) < 0.0 {
                -1.0
            } else {
                1.0
            };
            (t, w)
        })
        .collect()
}

#[cfg(test)]
#[path = "import_prim_tests.rs"]
mod tests;
