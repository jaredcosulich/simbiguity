//! Hausdorff geometric-error measurement and compact [`TriMesh`] emission
//! (normals, UVs, and Lengyel tangents) after QEM edge collapse.

use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use simbiguity_math::float::sqrt;
use simbiguity_math::Vec3;

use crate::trimesh::TriMesh;

use super::quadric::{Cluster, Face, NONE_IDX};

pub(super) fn measure_geometric_error(
    clusters: &[Cluster],
    faces: &[Face],
    orig_positions: &[Vec3],
    orig_next: &[u32],
) -> f64 {
    let mut max_err_sq = 0.0_f64;
    for c in clusters {
        if !c.alive || c.faces.is_empty() {
            continue;
        }
        let mut cur = c.orig_head;
        while cur != NONE_IDX {
            let p = orig_positions[cur as usize];
            let mut min_d_sq = f64::INFINITY;
            for &fi in &c.faces {
                let f = &faces[fi as usize];
                if !f.alive {
                    continue;
                }
                let d_sq = point_triangle_distance_sq(
                    p,
                    clusters[f.v[0] as usize].pos,
                    clusters[f.v[1] as usize].pos,
                    clusters[f.v[2] as usize].pos,
                );
                if d_sq < min_d_sq {
                    min_d_sq = d_sq;
                }
            }
            if min_d_sq.is_finite() && min_d_sq > max_err_sq {
                max_err_sq = min_d_sq;
            }
            cur = orig_next[cur as usize];
        }
    }
    sqrt(max_err_sq)
}

/// Exact squared Euclidean distance from point `p` to triangle `(a, b, c)`
/// (Ericson, *Real-Time Collision Detection*, §5.1.5).
pub(super) fn point_triangle_distance_sq(p: Vec3, a: Vec3, b: Vec3, c: Vec3) -> f64 {
    let ab = b - a;
    let ac = c - a;
    let ap = p - a;
    let d1 = ab.dot(ap);
    let d2 = ac.dot(ap);
    if d1 <= 0.0 && d2 <= 0.0 {
        return (p - a).length_squared();
    }

    let bp = p - b;
    let d3 = ab.dot(bp);
    let d4 = ac.dot(bp);
    if d3 >= 0.0 && d4 <= d3 {
        return (p - b).length_squared();
    }

    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        let v = d1 / (d1 - d3);
        let q = a + ab * v;
        return (p - q).length_squared();
    }

    let cp = p - c;
    let d5 = ab.dot(cp);
    let d6 = ac.dot(cp);
    if d6 >= 0.0 && d5 <= d6 {
        return (p - c).length_squared();
    }

    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        let w = d2 / (d2 - d6);
        let q = a + ac * w;
        return (p - q).length_squared();
    }

    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        let w = (d4 - d3) / ((d4 - d3) + (d5 - d6));
        let q = b + (c - b) * w;
        return (p - q).length_squared();
    }

    let denom = 1.0 / (va + vb + vc);
    let v = vb * denom;
    let w = vc * denom;
    let q = a + ab * v + ac * w;
    (p - q).length_squared()
}

pub(super) fn emit_simplified_trimesh(
    clusters: &[Cluster],
    faces: &[Face],
    palette: &[String],
    has_uv: bool,
) -> TriMesh {
    let mut cluster_normals = vec![Vec3::ZERO; clusters.len()];
    for f in faces {
        if !f.alive {
            continue;
        }
        let p0 = clusters[f.v[0] as usize].pos;
        let p1 = clusters[f.v[1] as usize].pos;
        let p2 = clusters[f.v[2] as usize].pos;
        let cross = (p1 - p0).cross(p2 - p0);
        for &cid in &f.v {
            cluster_normals[cid as usize] += cross;
        }
    }
    for n in &mut cluster_normals {
        *n = n.normalize().unwrap_or(Vec3::Y);
    }

    let mut vert_map: BTreeMap<(u32, i64, i64), u32> = BTreeMap::new();
    let mut positions = Vec::new();
    let mut normals = Vec::new();
    let mut uvs = Vec::new();
    let mut indices = Vec::new();
    let mut materials = Vec::new();

    for f in faces {
        if !f.alive {
            continue;
        }
        let mut tri_idx = [0u32; 3];
        for (k, slot) in tri_idx.iter_mut().enumerate() {
            let cid = f.v[k];
            let (qu, qv) = if has_uv {
                (
                    simbiguity_math::float::round(f.uv[k][0] * 10_000.0) as i64,
                    simbiguity_math::float::round(f.uv[k][1] * 10_000.0) as i64,
                )
            } else {
                (0, 0)
            };
            let vid = match vert_map.get(&(cid, qu, qv)) {
                Some(&id) => id,
                None => {
                    let id = positions.len() as u32;
                    vert_map.insert((cid, qu, qv), id);
                    positions.push(clusters[cid as usize].pos);
                    normals.push(cluster_normals[cid as usize]);
                    if has_uv {
                        uvs.push(f.uv[k]);
                    }
                    id
                }
            };
            *slot = vid;
        }
        if tri_idx[0] == tri_idx[1] || tri_idx[1] == tri_idx[2] || tri_idx[2] == tri_idx[0] {
            continue;
        }
        indices.extend_from_slice(&tri_idx);
        materials.push(f.material);
    }

    let tangents = if has_uv {
        compute_vertex_tangents(&positions, &normals, &uvs, &indices)
    } else {
        Vec::new()
    };

    TriMesh {
        positions,
        normals,
        uvs,
        tangents,
        lightmap_uvs: Vec::new(),
        indices,
        materials,
        palette: palette.to_vec(),
    }
}

/// Computes orthonormal per-vertex tangents `[tx, ty, tz, w]` from UVs using
/// Lengyel's method (same convention as `xtask::import_prim::compute_tangents`).
fn compute_vertex_tangents(
    positions: &[Vec3],
    normals: &[Vec3],
    uvs: &[[f64; 2]],
    indices: &[u32],
) -> Vec<[f64; 4]> {
    let n = positions.len();
    let mut tan = vec![Vec3::ZERO; n];
    let mut bit = vec![Vec3::ZERO; n];
    for t in indices.chunks_exact(3) {
        let (i0, i1, i2) = (t[0] as usize, t[1] as usize, t[2] as usize);
        let (p0, p1, p2) = (positions[i0], positions[i1], positions[i2]);
        let (e1, e2) = (p1 - p0, p2 - p0);
        let (du1, dv1) = (uvs[i1][0] - uvs[i0][0], uvs[i1][1] - uvs[i0][1]);
        let (du2, dv2) = (uvs[i2][0] - uvs[i0][0], uvs[i2][1] - uvs[i0][1]);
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
            let nn = normals[i];
            let t = tan[i] - nn * nn.dot(tan[i]);
            let fallback = if nn.x.abs() < 0.9 { Vec3::X } else { Vec3::Y };
            let fb = (fallback - nn * nn.dot(fallback))
                .normalize()
                .unwrap_or(Vec3::Z);
            let t = t.normalize().unwrap_or(fb);
            let w = if nn.cross(t).dot(bit[i]) < 0.0 {
                -1.0
            } else {
                1.0
            };
            [t.x, t.y, t.z, w]
        })
        .collect()
}
