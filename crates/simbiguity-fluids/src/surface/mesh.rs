//! Iso-surface triangle mesh extraction (marching tetrahedra) from a
//! [`ScalarField`] or directly from FLIP liquid particles.

use alloc::vec;
use alloc::vec::Vec;
use simbiguity_math::float;

use super::{particle_density_narrow_band, ScalarField};
use crate::flip::Particle;
use crate::grid::Grid;

/// A triangle mesh of a surface: positions, unit normals, and three
/// indices per triangle (anticlockwise seen from outside).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SurfaceMesh {
    /// Vertex positions, metres.
    pub positions: Vec<[f64; 3]>,
    /// Unit normals, pointing out of the water.
    pub normals: Vec<[f64; 3]>,
    /// Three per triangle.
    pub indices: Vec<u32>,
}

impl SurfaceMesh {
    /// Triangles in the mesh.
    pub fn triangle_count(&self) -> usize {
        self.indices.len() / 3
    }

    /// Interleaved `x y z nx ny nz` per vertex as `f32`, the layout the
    /// renderer's meshes use.
    pub fn interleaved(&self) -> Vec<f32> {
        let mut out = Vec::with_capacity(self.positions.len() * 6);
        for (p, n) in self.positions.iter().zip(&self.normals) {
            out.extend(p.iter().chain(n).map(|v| *v as f32));
        }
        out
    }

    /// Writes interleaved `x y z nx ny nz` (`f32`) vertex data and triangle
    /// indices (`u32`) into caller-owned buffers, clearing them first so a
    /// renderer can reuse its allocations across frames.
    pub fn write_into(&self, vertices: &mut Vec<f32>, indices: &mut Vec<u32>) {
        vertices.clear();
        vertices.reserve(self.positions.len() * 6);
        for (p, n) in self.positions.iter().zip(&self.normals) {
            vertices.push(p[0] as f32);
            vertices.push(p[1] as f32);
            vertices.push(p[2] as f32);
            vertices.push(n[0] as f32);
            vertices.push(n[1] as f32);
            vertices.push(n[2] as f32);
        }
        indices.clear();
        indices.extend_from_slice(&self.indices);
    }
}

/// Extracts the 3D free-surface triangle mesh (`field == iso`) directly from
/// a FLIP liquid's particles and narrow-band interior cells.
pub fn extract_surface(
    grid: &Grid,
    particles: &[Particle],
    interior: &[bool],
    particles_per_cell: usize,
    samples_per_cell: usize,
    radius: f64,
    iso: f64,
) -> SurfaceMesh {
    let field = particle_density_narrow_band(
        grid,
        particles,
        interior,
        particles_per_cell,
        samples_per_cell,
        radius,
    );
    marching_tetrahedra(&field, iso)
}

/// The six tetrahedra of a cube, all sharing the diagonal from corner 0 to
/// corner 6 (corners numbered as in [`CORNERS`]). Neighbouring cubes cut
/// their shared faces along the same diagonals, so the surface has no
/// cracks between cubes.
const TETS: [[usize; 4]; 6] = [
    [0, 5, 1, 6],
    [0, 1, 2, 6],
    [0, 2, 3, 6],
    [0, 3, 7, 6],
    [0, 7, 4, 6],
    [0, 4, 5, 6],
];

/// Cube corner offsets, marching-cubes numbering.
const CORNERS: [[usize; 3]; 8] = [
    [0, 0, 0],
    [1, 0, 0],
    [1, 1, 0],
    [0, 1, 0],
    [0, 0, 1],
    [1, 0, 1],
    [1, 1, 1],
    [0, 1, 1],
];

/// The surface where `field = iso`, by marching tetrahedra. "Inside" is
/// `field ≥ iso`. Vertices on a shared edge are shared between triangles,
/// so a closed shape gives a closed (watertight) mesh. Needs at least two
/// samples along every axis; a flat field gives an empty mesh.
#[inline(never)]
pub fn marching_tetrahedra(field: &ScalarField, iso: f64) -> SurfaceMesh {
    let mut mesh = SurfaceMesh::default();
    let d = field.dims;
    if d.iter().any(|&n| n < 2) {
        return mesh;
    }
    // Every Kuhn-triangulation edge is monotone (`lo[c] <= hi[c]`) with one of
    // 7 non-zero steps in `{0, 1}³`, so a flat `7 * sample_count` table caches
    // shared edge vertices in O(1) without heap-allocating tree nodes.
    let mut made = vec![u32::MAX; d[0] * d[1] * d[2] * 7];
    for k in 0..d[2] - 1 {
        for j in 0..d[1] - 1 {
            for i in 0..d[0] - 1 {
                let corner = |c: usize| {
                    let o = CORNERS[c];
                    [i + o[0], j + o[1], k + o[2]]
                };
                for tet in TETS {
                    let v: [[usize; 3]; 4] = [
                        corner(tet[0]),
                        corner(tet[1]),
                        corner(tet[2]),
                        corner(tet[3]),
                    ];
                    let mut inside = [0usize; 4];
                    let mut outside = [0usize; 4];
                    let mut n_in = 0usize;
                    let mut n_out = 0usize;
                    for (q, cell) in v.iter().enumerate() {
                        if field.at(cell[0], cell[1], cell[2]) >= iso {
                            inside[n_in] = q;
                            n_in += 1;
                        } else {
                            outside[n_out] = q;
                            n_out += 1;
                        }
                    }
                    let mut edge = |a: usize, b: usize, mesh: &mut SurfaceMesh| {
                        vertex_on_edge(field, iso, v[a], v[b], &mut made, mesh)
                    };
                    match n_in {
                        1 | 3 => {
                            let (lone, rest) = if n_in == 1 {
                                (inside[0], &outside[..3])
                            } else {
                                (outside[0], &inside[..3])
                            };
                            let a = edge(lone, rest[0], &mut mesh);
                            let b = edge(lone, rest[1], &mut mesh);
                            let c = edge(lone, rest[2], &mut mesh);
                            push_oriented(&mut mesh, [a, b, c]);
                        }
                        2 => {
                            let (p, q) = (inside[0], inside[1]);
                            let (r, s) = (outside[0], outside[1]);
                            let a = edge(p, r, &mut mesh);
                            let b = edge(p, s, &mut mesh);
                            let c = edge(q, s, &mut mesh);
                            let e = edge(q, r, &mut mesh);
                            push_oriented(&mut mesh, [a, b, c]);
                            push_oriented(&mut mesh, [a, c, e]);
                        }
                        _ => {}
                    }
                }
            }
        }
    }
    mesh
}

/// The vertex where the surface crosses the edge between samples `a` and
/// `b`, made once and shared.
#[inline(never)]
fn vertex_on_edge(
    field: &ScalarField,
    iso: f64,
    a: [usize; 3],
    b: [usize; 3],
    made: &mut [u32],
    mesh: &mut SurfaceMesh,
) -> u32 {
    let ia = field.index(a[0], a[1], a[2]);
    let ib = field.index(b[0], b[1], b[2]);
    let (lo_idx, lo, hi) = if ia < ib { (ia, a, b) } else { (ib, b, a) };
    let dir = ((hi[0] - lo[0]) | ((hi[1] - lo[1]) << 1) | ((hi[2] - lo[2]) << 2)) - 1;
    let slot = lo_idx * 7 + dir;
    let cached = made[slot];
    if cached != u32::MAX {
        return cached;
    }
    let (fa, fb) = (field.values[ia], field.values[ib]);
    let t = if fb != fa {
        ((iso - fa) / (fb - fa)).clamp(0.0, 1.0)
    } else {
        0.5
    };
    let pa = field.position(a[0], a[1], a[2]);
    let pb = field.position(b[0], b[1], b[2]);
    let ga = field.gradient(a);
    let gb = field.gradient(b);
    let mut pos = [0.0; 3];
    let mut normal = [0.0; 3];
    for c in 0..3 {
        pos[c] = pa[c] + (pb[c] - pa[c]) * t;
        // Out of the water is down the density gradient.
        normal[c] = -(ga[c] + (gb[c] - ga[c]) * t);
    }
    let len = float::sqrt(normal.iter().map(|x| x * x).sum());
    if len > 0.0 {
        normal.iter_mut().for_each(|x| *x /= len);
    }
    let v = mesh.positions.len() as u32;
    mesh.positions.push(pos);
    mesh.normals.push(normal);
    made[slot] = v;
    v
}

/// Adds triangle `t`, flipping its winding if needed so that it turns
/// anticlockwise seen from outside (its face normal agrees with the vertex
/// normals). A triangle squashed to zero area is skipped.
#[inline(never)]
fn push_oriented(mesh: &mut SurfaceMesh, t: [u32; 3]) {
    if t[0] == t[1] || t[1] == t[2] || t[0] == t[2] {
        return;
    }
    let p = |i: u32| mesh.positions[i as usize];
    let (a, b, c) = (p(t[0]), p(t[1]), p(t[2]));
    let e1 = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
    let e2 = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
    let face = [
        e1[1] * e2[2] - e1[2] * e2[1],
        e1[2] * e2[0] - e1[0] * e2[2],
        e1[0] * e2[1] - e1[1] * e2[0],
    ];
    let mut avg = [0.0; 3];
    for &i in &t {
        let n = mesh.normals[i as usize];
        for c in 0..3 {
            avg[c] += n[c];
        }
    }
    let dot = face[0] * avg[0] + face[1] * avg[1] + face[2] * avg[2];
    if dot < 0.0 {
        mesh.indices.extend([t[0], t[2], t[1]]);
    } else {
        mesh.indices.extend(t);
    }
}

#[cfg(test)]
mod tests {
    use alloc::collections::BTreeMap;
    use alloc::vec;

    use super::*;
    use crate::grid::Boundaries;

    /// A ball of radius 3 drawn by marching tetrahedra: every vertex lies
    /// within a tenth of a sample of 3 from the centre, every normal points
    /// outward, and every edge is shared by exactly two triangles, so the
    /// mesh is watertight.
    #[test]
    fn marching_tetrahedra_wraps_a_ball_watertight() {
        let n = 10;
        let c = 4.5;
        let mut values = Vec::new();
        for k in 0..n {
            for j in 0..n {
                for i in 0..n {
                    let d = [i as f64 - c, j as f64 - c, k as f64 - c];
                    values.push(3.0 - float::sqrt(d[0] * d[0] + d[1] * d[1] + d[2] * d[2]));
                }
            }
        }
        let field = ScalarField {
            dims: [n, n, n],
            spacing: 1.0,
            origin: [0.0; 3],
            values,
        };
        let mesh = marching_tetrahedra(&field, 0.0);
        assert!(mesh.triangle_count() > 100);
        for (p, nrm) in mesh.positions.iter().zip(&mesh.normals) {
            let d = [p[0] - c, p[1] - c, p[2] - c];
            let r = float::sqrt(d[0] * d[0] + d[1] * d[1] + d[2] * d[2]);
            assert!((r - 3.0).abs() < 0.1, "radius {r}");
            assert!(d[0] * nrm[0] + d[1] * nrm[1] + d[2] * nrm[2] > 0.0);
        }
        let mut edges: BTreeMap<(u32, u32), usize> = BTreeMap::new();
        for t in mesh.indices.chunks(3) {
            for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
                *edges.entry((a.min(b), a.max(b))).or_insert(0) += 1;
            }
        }
        assert!(edges.values().all(|&count| count == 2));
    }

    /// Triangles wind anticlockwise seen from outside: each face's normal
    /// (by the right-hand rule) points away from the ball's centre.
    #[test]
    fn marching_tetrahedra_winds_triangles_outward() {
        let n = 6;
        let mut values = Vec::new();
        for k in 0..n {
            for j in 0..n {
                for i in 0..n {
                    let d = [i as f64 - 2.5, j as f64 - 2.5, k as f64 - 2.5];
                    values.push(2.0 - float::sqrt(d[0] * d[0] + d[1] * d[1] + d[2] * d[2]));
                }
            }
        }
        let field = ScalarField {
            dims: [n, n, n],
            spacing: 1.0,
            origin: [0.0; 3],
            values,
        };
        let mesh = marching_tetrahedra(&field, 0.0);
        for t in mesh.indices.chunks(3) {
            let [a, b, c] = [0, 1, 2].map(|q| mesh.positions[t[q] as usize]);
            let e1 = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
            let e2 = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
            let face = [
                e1[1] * e2[2] - e1[2] * e2[1],
                e1[2] * e2[0] - e1[0] * e2[2],
                e1[0] * e2[1] - e1[1] * e2[0],
            ];
            let out = [a[0] - 2.5, a[1] - 2.5, a[2] - 2.5];
            assert!(face[0] * out[0] + face[1] * out[1] + face[2] * out[2] > 0.0);
        }
    }

    /// A flat (2D) field has no volume to wrap, so the mesh is empty; and
    /// an empty mesh has no triangles and nothing to interleave.
    #[test]
    fn marching_tetrahedra_of_a_flat_field_is_empty() {
        let flat = ScalarField {
            dims: [2, 2, 1],
            spacing: 1.0,
            origin: [0.0; 3],
            values: vec![0.0, 1.0, 2.0, 3.0],
        };
        let mesh = marching_tetrahedra(&flat, 1.5);
        assert_eq!(mesh.triangle_count(), 0);
        assert!(mesh.interleaved().is_empty());
    }

    /// The renderer's layout: six floats per vertex, position then normal.
    #[test]
    fn interleaved_puts_position_then_normal() {
        let mesh = SurfaceMesh {
            positions: vec![[1.0, 2.0, 3.0]],
            normals: vec![[0.0, 1.0, 0.0]],
            indices: Vec::new(),
        };
        assert_eq!(mesh.interleaved(), vec![1.0, 2.0, 3.0, 0.0, 1.0, 0.0]);
    }

    /// `SurfaceMesh::write_into` clears prior contents and writes interleaved
    /// position+normal f32 vertices and u32 indices while reusing caller buffers.
    #[test]
    fn write_into_overwrites_and_reuses_buffers() {
        let mesh = SurfaceMesh {
            positions: vec![[1.0, 2.0, 3.0], [4.0, 5.0, 6.0], [7.0, 8.0, 9.0]],
            normals: vec![[0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0]],
            indices: vec![0, 1, 2],
        };
        let mut verts = vec![99.0_f32; 30];
        let mut idx = vec![42_u32; 12];
        let cap_v = verts.capacity();
        let cap_i = idx.capacity();
        mesh.write_into(&mut verts, &mut idx);
        assert_eq!(verts, mesh.interleaved());
        assert_eq!(idx, vec![0, 1, 2]);
        assert_eq!(verts.capacity(), cap_v);
        assert_eq!(idx.capacity(), cap_i);
    }

    /// `extract_surface` produces a non-empty 3D surface mesh with outward
    /// unit normals for a 3D particle region, and an empty mesh for a 2D grid.
    #[test]
    fn extract_surface_builds_3d_mesh_and_empty_for_2d() {
        let g3 = Grid::new(4, 4, 4, 0.1, Boundaries::closed()).expect("valid 3d grid");
        let mut particles = Vec::new();
        for k in 0..4 {
            for j in 0..2 {
                for i in 0..4 {
                    for oz in [0.25, 0.75] {
                        for oy in [0.25, 0.75] {
                            for ox in [0.25, 0.75] {
                                particles.push(Particle {
                                    position: [
                                        (i as f64 + ox) * 0.1,
                                        (j as f64 + oy) * 0.1,
                                        (k as f64 + oz) * 0.1,
                                    ],
                                    velocity: [0.0; 3],
                                });
                            }
                        }
                    }
                }
            }
        }
        let interior = vec![false; g3.cell_count()];
        let mesh3 = extract_surface(&g3, &particles, &interior, 8, 1, 0.16, 0.5);
        assert!(mesh3.triangle_count() > 0, "expected 3D surface triangles");
        assert_eq!(mesh3.positions.len(), mesh3.normals.len());
        assert_eq!(mesh3.indices.len() % 3, 0);

        let g2 = Grid::new(4, 4, 1, 0.1, Boundaries::closed()).expect("valid 2d grid");
        let interior2 = vec![false; g2.cell_count()];
        let mesh2 = extract_surface(&g2, &particles, &interior2, 4, 1, 0.16, 0.5);
        assert_eq!(mesh2.triangle_count(), 0);
    }
}
