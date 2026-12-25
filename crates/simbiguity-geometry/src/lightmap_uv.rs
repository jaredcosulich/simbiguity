//! Deterministic lightmap UV unwrapping and atlas packing.
//!
//! Every surface that receives baked indirect light needs a **second UV set**
//! ([`TriMesh::lightmap_uvs`]) where:
//! - no two triangles overlap in UV space,
//! - no texel of the lightmap atlas is shared by two charts (enforced by an
//!   integer-texel gutter around every chart),
//! - every chart is projected in world metres at the **same** uniform texels-per-
//!   metre scale so texel density stays consistent across walls, floors and
//!   props, and
//! - the result is bit-for-bit deterministic for a given mesh and configuration.
//!
//! ## Algorithm
//!
//! 1. **Chart segmentation**: each triangle is binned by its geometric face
//!    normal onto the six cardinal projection planes (`±X`, `±Y`, `±Z`), then
//!    grouped into connected charts by shared vertices while rejecting any
//!    candidate triangle whose 2D projection would strictly overlap a triangle
//!    already in the chart (2D separating-axis test).
//! 2. **Uniform world-scale projection**: each chart projects its vertices in
//!    metres onto an orthonormal 2D basis (using its area-weighted mean normal
//!    when that keeps all triangles front-facing and non-overlapping, otherwise
//!    its cardinal plane), shifted to `(0, 0)`.
//! 3. **Skyline shelf packing with padding**: binary search finds the highest
//!    uniform `texels_per_metre` at which every chart fits into
//!    `resolution × resolution` with at least `padding` empty gutter texels
//!    between every pair of charts and around the outer border. Each chart's
//!    vertices are mapped onto `[x + 0.5, x + inner_w - 0.5] / resolution` so
//!    hardware bilinear filtering stays strictly inside the chart's own texels.

mod metrics;
mod pack;
#[cfg(test)]
mod tests;

pub use metrics::{count_overlapping_texels, texel_density_bounds};

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_math::{float, Vec3};

use crate::transform::Transform;
use crate::trimesh::TriMesh;

use pack::{apply_packed_charts, pack_charts, sort_pos_keys, try_extract_planar_chart};

/// Configuration for deterministic lightmap UV generation and atlas packing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LightmapAtlasConfig {
    /// Target square lightmap atlas size in texels (minimum 16).
    pub resolution: u32,
    /// Empty gutter texels kept between every pair of charts and at the outer
    /// border (minimum 1; recommended `>= 2` for bilinear filtering + dilation).
    pub padding: u32,
    /// Maximum triangles grouped into a single chart before splitting.
    pub max_chart_triangles: usize,
}

impl Default for LightmapAtlasConfig {
    fn default() -> LightmapAtlasConfig {
        LightmapAtlasConfig {
            resolution: 256,
            padding: 2,
            max_chart_triangles: 128,
        }
    }
}

/// Quality and layout summary returned after packing a lightmap atlas.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LightmapAtlasStats {
    /// Number of disjoint UV charts packed into the atlas.
    pub chart_count: usize,
    /// Uniform world-to-atlas scale achieved, in texels per metre.
    pub texels_per_metre: f64,
    /// Fraction of atlas texels occupied by chart rectangles (`0..=1`).
    pub occupancy: f64,
    /// Atlas width/height in texels.
    pub resolution: u32,
    /// Gutter padding in texels between adjacent charts.
    pub padding: u32,
}

/// Cardinal projection planes (`+X`, `-X`, `+Y`, `-Y`, `+Z`, `-Z`) with
/// right-handed orthonormal 2D bases `(u_axis, v_axis)` satisfying
/// `u_axis × v_axis = normal`.
const CARDINAL_BASES: [(Vec3, Vec3, Vec3); 6] = [
    (Vec3::X, Vec3::new(0.0, 0.0, -1.0), Vec3::Y),
    (Vec3::new(-1.0, 0.0, 0.0), Vec3::Z, Vec3::Y),
    (Vec3::Y, Vec3::X, Vec3::new(0.0, 0.0, -1.0)),
    (Vec3::new(0.0, -1.0, 0.0), Vec3::X, Vec3::Z),
    (Vec3::Z, Vec3::X, Vec3::Y),
    (
        Vec3::new(0.0, 0.0, -1.0),
        Vec3::new(-1.0, 0.0, 0.0),
        Vec3::Y,
    ),
];

fn cardinal_bucket(n: Vec3) -> usize {
    let ax = n.x.abs();
    let ay = n.y.abs();
    let az = n.z.abs();
    if ax >= ay && ax >= az {
        if n.x >= 0.0 {
            0
        } else {
            1
        }
    } else if ay >= az {
        if n.y >= 0.0 {
            2
        } else {
            3
        }
    } else if n.z >= 0.0 {
        4
    } else {
        5
    }
}

fn orthonormal_basis_for(n: Vec3) -> (Vec3, Vec3) {
    let helper = if n.y.abs() < 0.9 { Vec3::Y } else { Vec3::X };
    let u = helper.cross(n).normalize().unwrap_or(Vec3::X);
    let v = n.cross(u).normalize().unwrap_or(Vec3::Y);
    (u, v)
}

#[derive(Clone, Copy)]
struct Tri2D {
    p: [[f64; 2]; 3],
    min_x: f64,
    min_y: f64,
    max_x: f64,
    max_y: f64,
}

impl Tri2D {
    fn new(a: [f64; 2], b: [f64; 2], c: [f64; 2]) -> Tri2D {
        Tri2D {
            p: [a, b, c],
            min_x: a[0].min(b[0]).min(c[0]),
            min_y: a[1].min(b[1]).min(c[1]),
            max_x: a[0].max(b[0]).max(c[0]),
            max_y: a[1].max(b[1]).max(c[1]),
        }
    }

    fn signed_area2(&self) -> f64 {
        let [a, b, c] = self.p;
        (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
    }
}

/// Returns `true` when two 2D triangles have strictly overlapping interiors
/// (touching along a shared edge or vertex returns `false`).
fn tris_strictly_overlap_2d(a: &Tri2D, b: &Tri2D) -> bool {
    const EPS: f64 = 1e-8;
    if a.max_x <= b.min_x + EPS
        || b.max_x <= a.min_x + EPS
        || a.max_y <= b.min_y + EPS
        || b.max_y <= a.min_y + EPS
    {
        return false;
    }
    !has_separating_axis(a, b, EPS) && !has_separating_axis(b, a, EPS)
}

fn has_separating_axis(tri: &Tri2D, other: &Tri2D, eps: f64) -> bool {
    for i in 0..3 {
        let p0 = tri.p[i];
        let p1 = tri.p[(i + 1) % 3];
        let ex = p1[0] - p0[0];
        let ey = p1[1] - p0[1];
        let len2 = ex * ex + ey * ey;
        if len2 <= 1e-24 {
            continue;
        }
        let inv_len = 1.0 / float::sqrt(len2);
        let nx = -ey * inv_len;
        let ny = ex * inv_len;
        let mut a_min = f64::INFINITY;
        let mut a_max = f64::NEG_INFINITY;
        for pt in tri.p {
            let d = pt[0] * nx + pt[1] * ny;
            if d < a_min {
                a_min = d;
            }
            if d > a_max {
                a_max = d;
            }
        }
        let mut b_min = f64::INFINITY;
        let mut b_max = f64::NEG_INFINITY;
        for pt in other.p {
            let d = pt[0] * nx + pt[1] * ny;
            if d < b_min {
                b_min = d;
            }
            if d > b_max {
                b_max = d;
            }
        }
        if a_max <= b_min + eps || b_max <= a_min + eps {
            return true;
        }
    }
    false
}

/// One planar-projected chart belonging to a specific source mesh.
struct Chart {
    mesh_idx: usize,
    triangles: Vec<usize>,
    local_uvs: Vec<[f64; 2]>,
    world_w: f64,
    world_h: f64,
}

fn project_mesh_tri(mesh: &TriMesh, world_pos: &[Vec3], t: usize, u_ax: Vec3, v_ax: Vec3) -> Tri2D {
    let i0 = mesh.indices[t * 3] as usize;
    let i1 = mesh.indices[t * 3 + 1] as usize;
    let i2 = mesh.indices[t * 3 + 2] as usize;
    let p0 = world_pos[i0];
    let p1 = world_pos[i1];
    let p2 = world_pos[i2];
    Tri2D::new(
        [p0.dot(u_ax), p0.dot(v_ax)],
        [p1.dot(u_ax), p1.dot(v_ax)],
        [p2.dot(u_ax), p2.dot(v_ax)],
    )
}

fn refine_chart_projection(
    mesh: &TriMesh,
    world_pos: &[Vec3],
    chart_tris: &[usize],
    tri_normals: &[Vec3],
    tri_areas: &[f64],
    fallback: Vec<Tri2D>,
) -> Vec<Tri2D> {
    let mut n_sum = Vec3::ZERO;
    for &t in chart_tris {
        n_sum += tri_normals[t] * tri_areas[t].max(1e-12);
    }
    let Some(n_mean) = n_sum.normalize() else {
        return fallback;
    };
    let all_facing = chart_tris
        .iter()
        .all(|&t| tri_areas[t] <= 1e-15 || tri_normals[t].dot(n_mean) >= 0.72);
    if !all_facing {
        return fallback;
    }
    let (u_m, v_m) = orthonormal_basis_for(n_mean);
    let mut mean_2d = Vec::with_capacity(chart_tris.len());
    for &t in chart_tris {
        let proj = project_mesh_tri(mesh, world_pos, t, u_m, v_m);
        if tri_areas[t] > 1e-15 && proj.signed_area2() <= 1e-15 {
            return fallback;
        }
        if mean_2d
            .iter()
            .any(|existing| tris_strictly_overlap_2d(&proj, existing))
        {
            return fallback;
        }
        mean_2d.push(proj);
    }
    mean_2d
}

fn finalize_chart(mesh_idx: usize, chart_tris: Vec<usize>, chosen_2d: &[Tri2D]) -> Chart {
    let mut min_x = f64::INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    for tri in chosen_2d {
        min_x = min_x.min(tri.min_x);
        min_y = min_y.min(tri.min_y);
        max_x = max_x.max(tri.max_x);
        max_y = max_y.max(tri.max_y);
    }
    if !min_x.is_finite() {
        min_x = 0.0;
        min_y = 0.0;
        max_x = 0.0;
        max_y = 0.0;
    }
    let mut local_uvs = Vec::with_capacity(chosen_2d.len() * 3);
    for tri in chosen_2d {
        for pt in tri.p {
            local_uvs.push([(pt[0] - min_x).max(0.0), (pt[1] - min_y).max(0.0)]);
        }
    }
    Chart {
        mesh_idx,
        triangles: chart_tris,
        local_uvs,
        world_w: (max_x - min_x).max(0.0),
        world_h: (max_y - min_y).max(0.0),
    }
}

/// Extracts non-overlapping 2D charts in world metres from `mesh` placed by
/// `transform`.
fn extract_charts(
    mesh_idx: usize,
    mesh: &TriMesh,
    transform: &Transform,
    max_chart_tris: usize,
    out: &mut Vec<Chart>,
) {
    let n_verts = mesh.positions.len();
    let n_tris = mesh.triangle_count();
    if n_verts == 0 || n_tris == 0 {
        return;
    }

    let world_pos: Vec<Vec3> = mesh
        .positions
        .iter()
        .map(|&p| transform.transform_point(p))
        .collect();
    let mut pos_keys: Vec<([i64; 3], usize)> = world_pos
        .iter()
        .enumerate()
        .map(|(vi, &p)| {
            (
                [
                    float::floor(p.x * 1.0e4 + 0.5) as i64,
                    float::floor(p.y * 1.0e4 + 0.5) as i64,
                    float::floor(p.z * 1.0e4 + 0.5) as i64,
                ],
                vi,
            )
        })
        .collect();
    sort_pos_keys(&mut pos_keys);
    let mut vert_group = vec![0usize; n_verts];
    let mut group_count = 0usize;
    for idx in 0..pos_keys.len() {
        if idx > 0 && pos_keys[idx].0 != pos_keys[idx - 1].0 {
            group_count += 1;
        }
        vert_group[pos_keys[idx].1] = group_count;
    }
    let mut group_to_tris: Vec<Vec<usize>> = vec![Vec::new(); group_count + 1];
    let mut tri_buckets = Vec::with_capacity(n_tris);
    let mut tri_normals = Vec::with_capacity(n_tris);
    let mut tri_areas = Vec::with_capacity(n_tris);

    for t in 0..n_tris {
        let [i0, i1, i2] = [
            mesh.indices[t * 3] as usize,
            mesh.indices[t * 3 + 1] as usize,
            mesh.indices[t * 3 + 2] as usize,
        ];
        if i0 >= n_verts || i1 >= n_verts || i2 >= n_verts {
            tri_buckets.push(0);
            tri_normals.push(Vec3::Y);
            tri_areas.push(0.0);
            continue;
        }
        let [g0, g1, g2] = [vert_group[i0], vert_group[i1], vert_group[i2]];
        group_to_tris[g0].push(t);
        if g1 != g0 {
            group_to_tris[g1].push(t);
        }
        if g2 != g0 && g2 != g1 {
            group_to_tris[g2].push(t);
        }
        let cross = (world_pos[i1] - world_pos[i0]).cross(world_pos[i2] - world_pos[i0]);
        let len = cross.length();
        let (fn_t, area) = if len > 1e-18 {
            (cross * (1.0 / len), 0.5 * len)
        } else {
            let vn = mesh
                .normals
                .get(i0)
                .copied()
                .map(|n| transform.transform_normal(n))
                .unwrap_or(Vec3::Y);
            (vn, 0.0)
        };
        tri_buckets.push(cardinal_bucket(fn_t));
        tri_normals.push(fn_t);
        tri_areas.push(area);
    }

    let max_tris = max_chart_tris.max(1);
    if n_tris > max_tris {
        if let Some(chart) = try_extract_planar_chart(
            mesh_idx,
            mesh,
            &world_pos,
            &tri_buckets,
            &tri_normals,
            &tri_areas,
        ) {
            out.push(chart);
            return;
        }
    }

    let mut visited = vec![false; n_tris];
    let mut queue = Vec::new();

    for seed in 0..n_tris {
        if visited[seed] {
            continue;
        }
        let bucket = tri_buckets[seed];
        let (_, u_card, v_card) = CARDINAL_BASES[bucket];
        visited[seed] = true;
        let mut chart_tris = vec![seed];
        let mut chart_2d = vec![project_mesh_tri(mesh, &world_pos, seed, u_card, v_card)];
        queue.clear();
        queue.push(seed);
        let mut head = 0usize;

        while head < queue.len() && chart_tris.len() < max_tris {
            let cur = queue[head];
            head += 1;
            for k in 0..3 {
                let vi = mesh.indices[cur * 3 + k] as usize;
                if vi >= n_verts {
                    continue;
                }
                for &nb in &group_to_tris[vert_group[vi]] {
                    if visited[nb] || tri_buckets[nb] != bucket || chart_tris.len() >= max_tris {
                        continue;
                    }
                    let cand = project_mesh_tri(mesh, &world_pos, nb, u_card, v_card);
                    if !chart_2d
                        .iter()
                        .any(|existing| tris_strictly_overlap_2d(&cand, existing))
                    {
                        visited[nb] = true;
                        chart_tris.push(nb);
                        chart_2d.push(cand);
                        queue.push(nb);
                    }
                }
            }
        }

        let chosen_2d = refine_chart_projection(
            mesh,
            &world_pos,
            &chart_tris,
            &tri_normals,
            &tri_areas,
            chart_2d,
        );
        out.push(finalize_chart(mesh_idx, chart_tris, &chosen_2d));
    }
}

/// Generates a deterministic, non-overlapping lightmap UV set for a single
/// [`TriMesh`] packed into `[0, 1]²` with integer-texel gutter padding.
pub fn unwrap_lightmap_uvs(
    mesh: &TriMesh,
    config: LightmapAtlasConfig,
) -> (TriMesh, LightmapAtlasStats) {
    let mut charts = Vec::new();
    extract_charts(
        0,
        mesh,
        &Transform::IDENTITY,
        config.max_chart_triangles,
        &mut charts,
    );
    let (placed, stats) = pack_charts(&charts, config);
    let mut results = apply_packed_charts(core::slice::from_ref(mesh), &charts, &placed, stats);
    let unwrapped = results.pop().unwrap_or_default();
    (unwrapped, stats)
}

/// Packs multiple placed meshes (e.g. a room shell and all static props) into
/// **one** shared, non-overlapping lightmap atlas with uniform world-space
/// texel density and integer-texel padding between every pair of charts.
pub fn pack_scene_lightmap_uvs(
    items: &[(TriMesh, Transform)],
    config: LightmapAtlasConfig,
) -> (Vec<TriMesh>, LightmapAtlasStats) {
    let mut charts = Vec::new();
    for (idx, (mesh, xform)) in items.iter().enumerate() {
        extract_charts(idx, mesh, xform, config.max_chart_triangles, &mut charts);
    }
    let (placed, stats) = pack_charts(&charts, config);
    let meshes: Vec<TriMesh> = items.iter().map(|(m, _)| m.clone()).collect();
    let packed = apply_packed_charts(&meshes, &charts, &placed, stats);
    (packed, stats)
}
