//! Iterative QEM edge-collapse decimation loop for [`simplify_mesh`].

use alloc::collections::{BTreeMap, BinaryHeap};
use alloc::vec::Vec;

use simbiguity_math::Vec3;

use crate::trimesh::TriMesh;

use super::emit::{emit_simplified_trimesh, measure_geometric_error};
use super::quadric::{
    canonical_edge, evaluate_edge, find_shared_uv_pair, would_flip_or_degenerate, Cluster,
    EdgeCandidate, Face, Quadric, NONE_IDX,
};
use super::{SimplifiedMesh, SimplifyOptions};

/// Welds coincident vertex positions into spatial clusters so UV seams and
/// flat-shaded edges stay watertight during collapse.
fn weld_vertex_clusters(mesh: &TriMesh) -> (Vec<u32>, Vec<Cluster>, Vec<Vec3>, Vec<u32>) {
    let bounds = mesh.bounds();
    let diag = (bounds.max - bounds.min).length().max(1e-6);
    let snap_inv = 1.0 / (diag * 1e-5);

    let mut pos_map: BTreeMap<(i64, i64, i64), u32> = BTreeMap::new();
    let mut vert_to_cluster = Vec::with_capacity(mesh.vertex_count());
    let mut clusters: Vec<Cluster> = Vec::new();
    let mut orig_positions: Vec<Vec3> = Vec::new();
    let mut orig_next: Vec<u32> = Vec::new();

    for &p in &mesh.positions {
        let key = (
            simbiguity_math::float::round(p.x * snap_inv) as i64,
            simbiguity_math::float::round(p.y * snap_inv) as i64,
            simbiguity_math::float::round(p.z * snap_inv) as i64,
        );
        let cid = match pos_map.get(&key) {
            Some(&id) => id,
            None => {
                let id = clusters.len() as u32;
                pos_map.insert(key, id);
                orig_positions.push(p);
                orig_next.push(NONE_IDX);
                clusters.push(Cluster {
                    pos: p,
                    quadric: Quadric::default(),
                    faces: Vec::new(),
                    gen: 0,
                    alive: true,
                    orig_head: id,
                    orig_tail: id,
                });
                id
            }
        };
        vert_to_cluster.push(cid);
    }
    (vert_to_cluster, clusters, orig_positions, orig_next)
}

/// Builds cluster-space faces, accumulates area-weighted plane quadrics, and
/// counts edge incidence for boundary detection.
fn build_faces_and_quadrics(
    mesh: &TriMesh,
    vert_to_cluster: &[u32],
    clusters: &mut [Cluster],
    has_uv: bool,
) -> (Vec<Face>, BTreeMap<(u32, u32), u32>) {
    let tri_count = mesh.triangle_count();
    let mut faces: Vec<Face> = Vec::with_capacity(tri_count);
    let mut edge_use_count: BTreeMap<(u32, u32), u32> = BTreeMap::new();

    for fi in 0..tri_count {
        let i0 = mesh.indices[fi * 3] as usize;
        let i1 = mesh.indices[fi * 3 + 1] as usize;
        let i2 = mesh.indices[fi * 3 + 2] as usize;
        let (c0, c1, c2) = (
            vert_to_cluster[i0],
            vert_to_cluster[i1],
            vert_to_cluster[i2],
        );
        if c0 == c1 || c1 == c2 || c2 == c0 {
            continue;
        }
        let uv = if has_uv {
            [mesh.uvs[i0], mesh.uvs[i1], mesh.uvs[i2]]
        } else {
            [[0.0, 0.0]; 3]
        };
        let material = mesh.materials.get(fi).copied().unwrap_or(0);
        let fidx = faces.len() as u32;
        faces.push(Face {
            v: [c0, c1, c2],
            uv,
            material,
            alive: true,
        });
        clusters[c0 as usize].faces.push(fidx);
        clusters[c1 as usize].faces.push(fidx);
        clusters[c2 as usize].faces.push(fidx);

        let (p0, p1, p2) = (
            clusters[c0 as usize].pos,
            clusters[c1 as usize].pos,
            clusters[c2 as usize].pos,
        );
        let cross = (p1 - p0).cross(p2 - p0);
        let area2 = cross.length();
        if area2 > 1e-18 {
            let n = cross * (1.0 / area2);
            let d = -n.dot(p0);
            let q = Quadric::from_plane(n, d, 0.5 * area2);
            for c in [c0, c1, c2] {
                clusters[c as usize].quadric = clusters[c as usize].quadric.add(&q);
            }
        }
        for (a, b) in [(c0, c1), (c1, c2), (c2, c0)] {
            *edge_use_count.entry(canonical_edge(a, b)).or_insert(0) += 1;
        }
    }
    (faces, edge_use_count)
}

/// Adds high-weight perpendicular penalty planes along open boundary edges so
/// open rims preserve their silhouette.
fn add_boundary_penalty_planes(
    clusters: &mut [Cluster],
    faces: &[Face],
    edge_use_count: &BTreeMap<(u32, u32), u32>,
) {
    for f in faces {
        let (p0, p1, p2) = (
            clusters[f.v[0] as usize].pos,
            clusters[f.v[1] as usize].pos,
            clusters[f.v[2] as usize].pos,
        );
        let Some(fnorm) = (p1 - p0).cross(p2 - p0).normalize() else {
            continue;
        };
        for (a, b) in [(f.v[0], f.v[1]), (f.v[1], f.v[2]), (f.v[2], f.v[0])] {
            if edge_use_count.get(&canonical_edge(a, b)).copied() == Some(1) {
                let pa = clusters[a as usize].pos;
                let pb = clusters[b as usize].pos;
                let edge = pb - pa;
                let len = edge.length();
                if let Some(bn) = edge.cross(fnorm).normalize() {
                    let d = -bn.dot(pa);
                    let q = Quadric::from_plane(bn, d, len * len * 16.0);
                    clusters[a as usize].quadric = clusters[a as usize].quadric.add(&q);
                    clusters[b as usize].quadric = clusters[b as usize].quadric.add(&q);
                }
            }
        }
    }
}

/// Merges cluster `cand.v1` into `cand.v0`, rewires incident faces, updates
/// continuous UVs, and enqueues updated incident edges onto `heap`.
#[allow(clippy::too_many_arguments)]
fn apply_collapse(
    cand: &EdgeCandidate,
    has_uv: bool,
    clusters: &mut [Cluster],
    faces: &mut [Face],
    orig_next: &mut [u32],
    live_tris: &mut usize,
    scratch_neighbors: &mut Vec<u32>,
    heap: &mut BinaryHeap<EdgeCandidate>,
) {
    let (a, b) = (cand.v0, cand.v1);
    let shared_uv = if has_uv {
        find_shared_uv_pair(faces, &clusters[a as usize].faces, a, b)
    } else {
        None
    };

    let new_quadric = clusters[a as usize]
        .quadric
        .add(&clusters[b as usize].quadric);
    clusters[a as usize].pos = cand.pos;
    clusters[a as usize].quadric = new_quadric;
    clusters[a as usize].gen = clusters[a as usize].gen.wrapping_add(1);
    clusters[b as usize].alive = false;

    let b_head = clusters[b as usize].orig_head;
    let b_tail = clusters[b as usize].orig_tail;
    let a_tail = clusters[a as usize].orig_tail;
    orig_next[a_tail as usize] = b_head;
    clusters[a as usize].orig_tail = b_tail;

    let b_faces = core::mem::take(&mut clusters[b as usize].faces);
    for fi in b_faces {
        let f = &mut faces[fi as usize];
        if !f.alive {
            continue;
        }
        if f.v[0] == a || f.v[1] == a || f.v[2] == a {
            f.alive = false;
            *live_tris = live_tris.saturating_sub(1);
            continue;
        }
        for k in 0..3 {
            if f.v[k] == b {
                f.v[k] = a;
                if let Some((uv_a, uv_b)) = shared_uv {
                    let du = f.uv[k][0] - uv_b[0];
                    let dv = f.uv[k][1] - uv_b[1];
                    if du * du + dv * dv < 1e-4 {
                        f.uv[k] = [
                            uv_a[0] + (uv_b[0] - uv_a[0]) * cand.t,
                            uv_a[1] + (uv_b[1] - uv_a[1]) * cand.t,
                        ];
                    }
                }
            }
        }
        clusters[a as usize].faces.push(fi);
    }

    let mut kept = Vec::with_capacity(clusters[a as usize].faces.len());
    scratch_neighbors.clear();
    for &fi in &clusters[a as usize].faces {
        let f = &mut faces[fi as usize];
        if !f.alive {
            continue;
        }
        if f.v[0] == f.v[1] || f.v[1] == f.v[2] || f.v[2] == f.v[0] {
            f.alive = false;
            *live_tris = live_tris.saturating_sub(1);
            continue;
        }
        if let Some((uv_a, uv_b)) = shared_uv {
            for k in 0..3 {
                if f.v[k] == a {
                    let du = f.uv[k][0] - uv_a[0];
                    let dv = f.uv[k][1] - uv_a[1];
                    if du * du + dv * dv < 1e-4 {
                        f.uv[k] = [
                            uv_a[0] + (uv_b[0] - uv_a[0]) * cand.t,
                            uv_a[1] + (uv_b[1] - uv_a[1]) * cand.t,
                        ];
                    }
                }
            }
        }
        kept.push(fi);
        for &nv in &f.v {
            if nv != a && clusters[nv as usize].alive {
                scratch_neighbors.push(nv);
            }
        }
    }
    clusters[a as usize].faces = kept;
    scratch_neighbors.sort_unstable();
    scratch_neighbors.dedup();
    for &nb in scratch_neighbors.iter() {
        let (e0, e1) = canonical_edge(a, nb);
        heap.push(evaluate_edge(clusters, e0, e1));
    }
}

/// Simplifies `mesh` via Garland–Heckbert QEM edge collapse while preserving
/// boundaries, preventing face inversions, retaining UVs/tangents, and
/// returning the exact measured maximum geometric deviation (`error_m`).
pub fn simplify_mesh(mesh: &TriMesh, opts: SimplifyOptions) -> SimplifiedMesh {
    let tri_count = mesh.triangle_count();
    if tri_count == 0 || opts.target_triangles >= tri_count {
        return SimplifiedMesh {
            mesh: mesh.clone(),
            error_m: 0.0,
            collapses: 0,
        };
    }

    let has_uv = mesh.has_surface();
    let (vert_to_cluster, mut clusters, orig_positions, mut orig_next) = weld_vertex_clusters(mesh);
    let (mut faces, edge_use_count) =
        build_faces_and_quadrics(mesh, &vert_to_cluster, &mut clusters, has_uv);
    if opts.preserve_boundaries {
        add_boundary_penalty_planes(&mut clusters, &faces, &edge_use_count);
    }

    let mut heap = BinaryHeap::with_capacity(edge_use_count.len() * 2);
    for &(a, b) in edge_use_count.keys() {
        heap.push(evaluate_edge(&clusters, a, b));
    }

    let mut live_tris = faces.len();
    let target = opts.target_triangles.max(4).min(live_tris);
    let max_err_sq = if opts.max_error_m.is_finite() {
        opts.max_error_m * opts.max_error_m
    } else {
        f64::INFINITY
    };
    let mut collapses = 0usize;
    let mut scratch_neighbors: Vec<u32> = Vec::new();

    while live_tris > target {
        let Some(cand) = heap.pop() else {
            break;
        };
        let (a, b) = (cand.v0, cand.v1);
        if a == b {
            continue;
        }
        let (ca, cb) = (&clusters[a as usize], &clusters[b as usize]);
        if !ca.alive || !cb.alive || ca.gen != cand.gen0 || cb.gen != cand.gen1 {
            continue;
        }
        if max_err_sq.is_finite() {
            let da = (cand.pos - ca.pos).length_squared();
            let db = (cand.pos - cb.pos).length_squared();
            if da.max(db) > max_err_sq {
                continue;
            }
        }
        if would_flip_or_degenerate(&clusters, &faces, a, b, cand.pos) {
            continue;
        }
        apply_collapse(
            &cand,
            has_uv,
            &mut clusters,
            &mut faces,
            &mut orig_next,
            &mut live_tris,
            &mut scratch_neighbors,
            &mut heap,
        );
        collapses += 1;
    }

    let error_m = measure_geometric_error(&clusters, &faces, &orig_positions, &orig_next);
    let out = emit_simplified_trimesh(&clusters, &faces, &mesh.palette, has_uv);
    SimplifiedMesh {
        mesh: out,
        error_m,
        collapses,
    }
}
