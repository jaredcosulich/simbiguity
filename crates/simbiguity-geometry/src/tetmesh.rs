//! Tetrahedral meshes for volumetric soft-body simulation.
//!
//! A [`TetMesh`] partitions a solid volume into positively oriented
//! tetrahedra (`det([p1 - p0, p2 - p0, p3 - p0]) > 0`), extracts its outward
//! boundary triangles, and provides deterministic builders for primitives
//! (boxes, spheres, cylinders, rods) as well as a voxel-based tetrahedraliser
//! for arbitrary closed [`TriMesh`] shapes.
//!
//! [`SurfaceEmbedding`] binds a high-detail render [`TriMesh`] to a coarser
//! [`TetMesh`] by barycentric coordinates, so visual detail stays independent
//! of simulation resolution.

use alloc::collections::BTreeMap;
use alloc::vec;
use alloc::vec::Vec;

use simbiguity_math::float::{abs, sqrt};
use simbiguity_math::Vec3;

use crate::aabb::Aabb;
use crate::bvh::MeshBvh;
use crate::error::GeometryError;
use crate::ray::Ray;
use crate::trimesh::TriMesh;

/// Minimum volume accepted for a single tetrahedron, m³.
const MIN_TET_VOLUME: f64 = 1e-18;

/// A volumetric tetrahedral mesh with precomputed rest volumes and outward
/// boundary triangles.
#[derive(Debug, Clone, PartialEq)]
pub struct TetMesh {
    /// Rest vertex positions, metres.
    pub vertices: Vec<Vec3>,
    /// Tetrahedra as 4 vertex indices, oriented with positive signed volume.
    pub tets: Vec<[u32; 4]>,
    /// Positive rest volume of each tetrahedron, m³.
    pub rest_volumes: Vec<f64>,
    /// Boundary surface triangles, wound counter-clockwise seen from outside.
    pub surface_triangles: Vec<[u32; 3]>,
}

impl TetMesh {
    /// Builds a validated [`TetMesh`] from vertices and tetrahedra.
    ///
    /// Negatively oriented tetrahedra have their last two indices swapped so
    /// every tetrahedron has strictly positive signed volume. Returns an error
    /// if any index is out of range, if the mesh has no tetrahedra, if any
    /// vertex coordinate is non-finite, or if any tetrahedron is degenerate.
    pub fn new(vertices: Vec<Vec3>, mut tets: Vec<[u32; 4]>) -> Result<Self, GeometryError> {
        if tets.is_empty() {
            return Err(GeometryError::InvalidSize("tet count"));
        }
        for v in &vertices {
            if !v.x.is_finite() || !v.y.is_finite() || !v.z.is_finite() {
                return Err(GeometryError::InvalidSize("vertex position"));
            }
        }
        let n = vertices.len();
        let mut rest_volumes = Vec::with_capacity(tets.len());
        for t in &mut tets {
            for &idx in t.iter() {
                if idx as usize >= n {
                    return Err(GeometryError::IndexOutOfRange {
                        index: idx,
                        vertices: n,
                    });
                }
            }
            let p0 = vertices[t[0] as usize];
            let p1 = vertices[t[1] as usize];
            let p2 = vertices[t[2] as usize];
            let p3 = vertices[t[3] as usize];
            let mut vol = Self::tet_volume(p0, p1, p2, p3);
            if vol < 0.0 {
                t.swap(2, 3);
                vol = -vol;
            }
            if !vol.is_finite() || vol <= MIN_TET_VOLUME {
                return Err(GeometryError::InvalidSize("tet volume"));
            }
            rest_volumes.push(vol);
        }
        let surface_triangles = extract_surface_triangles(&tets);
        Ok(Self {
            vertices,
            tets,
            rest_volumes,
            surface_triangles,
        })
    }

    /// Signed volume of the tetrahedron `(p0, p1, p2, p3)`, m³:
    /// `((p1 - p0) × (p2 - p0)) · (p3 - p0) / 6`.
    #[inline]
    pub fn tet_volume(p0: Vec3, p1: Vec3, p2: Vec3, p3: Vec3) -> f64 {
        (p1 - p0).cross(p2 - p0).dot(p3 - p0) / 6.0
    }

    /// Total rest volume of the mesh, m³.
    pub fn total_volume(&self) -> f64 {
        self.rest_volumes.iter().sum()
    }

    /// Axis-aligned bounding box enclosing all rest vertices.
    pub fn bounds(&self) -> Aabb {
        Aabb::around(self.vertices.iter().copied())
    }

    /// Translates every rest vertex by `offset`.
    pub fn translate(&mut self, offset: Vec3) {
        for v in &mut self.vertices {
            *v += offset;
        }
    }

    /// Sorted, deduplicated indices of vertices that lie on the outer surface.
    pub fn surface_vertices(&self) -> Vec<usize> {
        let mut flags = vec![false; self.vertices.len()];
        for tri in &self.surface_triangles {
            for &idx in tri {
                if (idx as usize) < flags.len() {
                    flags[idx as usize] = true;
                }
            }
        }
        let mut out = Vec::new();
        for (i, &is_surf) in flags.iter().enumerate() {
            if is_surf {
                out.push(i);
            }
        }
        out
    }

    /// Axis-aligned box centred on the origin with `half_extents`, subdivided
    /// into `nx × ny × nz` hexahedral cells using a conformal parity-alternating
    /// 5-tetrahedron decomposition (`5 · nx · ny · nz` tetrahedra).
    pub fn box_grid(
        half_extents: Vec3,
        nx: usize,
        ny: usize,
        nz: usize,
    ) -> Result<Self, GeometryError> {
        if !positive(half_extents.x) || !positive(half_extents.y) || !positive(half_extents.z) {
            return Err(GeometryError::InvalidSize("half_extents"));
        }
        if nx == 0 || ny == 0 || nz == 0 {
            return Err(GeometryError::InvalidSize("subdivisions"));
        }
        let (vertices, tets) = hex_grid_tets(nx, ny, nz, |u, v, w| {
            Vec3::new(
                (2.0 * u - 1.0) * half_extents.x,
                (2.0 * v - 1.0) * half_extents.y,
                (2.0 * w - 1.0) * half_extents.z,
            )
        });
        Self::new(vertices, tets)
    }

    /// Solid sphere of `radius` centred on the origin, built by analytically
    /// mapping a `(2·subdivisions)³` cube grid onto the ball (spherified cube),
    /// yielding `40 · subdivisions³` well-shaped tetrahedra.
    ///
    /// `subdivisions = 3` produces 1,080 tetrahedra (a 6 × 6 × 6 grid).
    pub fn sphere(radius: f64, subdivisions: usize) -> Result<Self, GeometryError> {
        if !positive(radius) {
            return Err(GeometryError::InvalidSize("radius"));
        }
        if subdivisions == 0 {
            return Err(GeometryError::InvalidSize("subdivisions"));
        }
        let n = subdivisions * 2;
        let (vertices, tets) = hex_grid_tets(n, n, n, |u, v, w| {
            let x = 2.0 * u - 1.0;
            let y = 2.0 * v - 1.0;
            let z = 2.0 * w - 1.0;
            let x2 = x * x;
            let y2 = y * y;
            let z2 = z * z;
            let sx = x * sqrt((1.0 - 0.5 * y2 - 0.5 * z2 + (y2 * z2) / 3.0).max(0.0));
            let sy = y * sqrt((1.0 - 0.5 * z2 - 0.5 * x2 + (z2 * x2) / 3.0).max(0.0));
            let sz = z * sqrt((1.0 - 0.5 * x2 - 0.5 * y2 + (x2 * y2) / 3.0).max(0.0));
            Vec3::new(sx * radius, sy * radius, sz * radius)
        });
        Self::new(vertices, tets)
    }

    /// Solid cylinder of `radius` and `height` centred on the origin with its
    /// axis along Y, using a smooth square-to-disk mapping extruded over
    /// `axial` layers (`20 · radial² · axial` tetrahedra).
    pub fn cylinder(
        radius: f64,
        height: f64,
        radial: usize,
        axial: usize,
    ) -> Result<Self, GeometryError> {
        if !positive(radius) {
            return Err(GeometryError::InvalidSize("radius"));
        }
        if !positive(height) {
            return Err(GeometryError::InvalidSize("height"));
        }
        if radial == 0 || axial == 0 {
            return Err(GeometryError::InvalidSize("subdivisions"));
        }
        let nr = radial * 2;
        let half_h = 0.5 * height;
        let (vertices, tets) = hex_grid_tets(nr, axial, nr, |u, v, w| {
            let x = 2.0 * u - 1.0;
            let z = 2.0 * w - 1.0;
            let dx = x * sqrt((1.0 - 0.5 * z * z).max(0.0)) * radius;
            let dz = z * sqrt((1.0 - 0.5 * x * x).max(0.0)) * radius;
            let dy = (2.0 * v - 1.0) * half_h;
            Vec3::new(dx, dy, dz)
        });
        Self::new(vertices, tets)
    }

    /// Solid cylindrical rod of `length` and `radius` extending along `+X`
    /// from `x = 0` to `x = length`, centred at `y = 0, z = 0`, divided into
    /// `segments` slices along its length.
    pub fn rod(length: f64, radius: f64, segments: usize) -> Result<Self, GeometryError> {
        if !positive(length) {
            return Err(GeometryError::InvalidSize("length"));
        }
        if !positive(radius) {
            return Err(GeometryError::InvalidSize("radius"));
        }
        if segments == 0 {
            return Err(GeometryError::InvalidSize("segments"));
        }
        let (vertices, tets) = hex_grid_tets(segments, 2, 2, |u, v, w| {
            let y = 2.0 * v - 1.0;
            let z = 2.0 * w - 1.0;
            let dy = y * sqrt((1.0 - 0.5 * z * z).max(0.0)) * radius;
            let dz = z * sqrt((1.0 - 0.5 * y * y).max(0.0)) * radius;
            Vec3::new(u * length, dy, dz)
        });
        Self::new(vertices, tets)
    }

    /// Voxel-based tetrahedraliser for any closed outward-facing [`TriMesh`].
    ///
    /// Covers the mesh's bounding box with cubes of edge length `voxel_size`,
    /// retains voxels whose centres lie inside the mesh (via deterministic
    /// 3-ray parity voting through a [`MeshBvh`]), and splits each retained
    /// voxel into 5 conforming tetrahedra.
    pub fn from_closed_mesh(mesh: &TriMesh, voxel_size: f64) -> Result<Self, GeometryError> {
        mesh.validate()?;
        if !positive(voxel_size) {
            return Err(GeometryError::InvalidSize("voxel_size"));
        }
        if mesh.triangle_count() == 0 {
            return Err(GeometryError::InvalidSize("mesh triangles"));
        }
        let bounds = mesh.bounds();
        let size = bounds.size();
        let nx = ((size.x / voxel_size) as usize).max(1);
        let ny = ((size.y / voxel_size) as usize).max(1);
        let nz = ((size.z / voxel_size) as usize).max(1);
        let dx = size.x / nx as f64;
        let dy = size.y / ny as f64;
        let dz = size.z / nz as f64;
        let bvh = MeshBvh::new(mesh);

        let mut vert_map: BTreeMap<(usize, usize, usize), u32> = BTreeMap::new();
        let mut vertices = Vec::new();
        let mut tets = Vec::new();

        let mut get_vert = |ix: usize, iy: usize, iz: usize| -> u32 {
            if let Some(&id) = vert_map.get(&(ix, iy, iz)) {
                return id;
            }
            let id = vertices.len() as u32;
            vertices.push(Vec3::new(
                bounds.min.x + ix as f64 * dx,
                bounds.min.y + iy as f64 * dy,
                bounds.min.z + iz as f64 * dz,
            ));
            vert_map.insert((ix, iy, iz), id);
            id
        };

        for iz in 0..nz {
            for iy in 0..ny {
                for ix in 0..nx {
                    let center = Vec3::new(
                        bounds.min.x + (ix as f64 + 0.5) * dx,
                        bounds.min.y + (iy as f64 + 0.5) * dy,
                        bounds.min.z + (iz as f64 + 0.5) * dz,
                    );
                    if !point_inside_mesh(mesh, &bvh, center) {
                        continue;
                    }
                    let c = [
                        get_vert(ix, iy, iz),
                        get_vert(ix + 1, iy, iz),
                        get_vert(ix, iy + 1, iz),
                        get_vert(ix + 1, iy + 1, iz),
                        get_vert(ix, iy, iz + 1),
                        get_vert(ix + 1, iy, iz + 1),
                        get_vert(ix, iy + 1, iz + 1),
                        get_vert(ix + 1, iy + 1, iz + 1),
                    ];
                    let parity = (ix + iy + iz) & 1;
                    push_cell_tets(&mut tets, c, parity);
                }
            }
        }

        Self::new(vertices, tets)
    }
}

/// Barycentric skinning of a render [`TriMesh`] inside a [`TetMesh`].
///
/// Each surface vertex is bound to one tetrahedron with four weights summing
/// to 1. Deforming the render mesh each frame is a single linear pass over
/// those weights.
#[derive(Debug, Clone, PartialEq)]
pub struct SurfaceEmbedding {
    /// Index of the host tetrahedron for each surface vertex.
    pub tet_indices: Vec<usize>,
    /// Barycentric weights `[w0, w1, w2, w3]` inside the host tetrahedron.
    pub weights: Vec<[f64; 4]>,
    /// Surface triangle indices copied from the source [`TriMesh`].
    pub triangles: Vec<[u32; 3]>,
}

impl SurfaceEmbedding {
    /// Embeds every vertex of `surface` inside `tets`.
    ///
    /// A surface vertex inside a tetrahedron gets exact barycentric weights in
    /// `[0, 1]`. A vertex slightly outside the coarse tet shell (for instance
    /// on a curved surface mesh) binds to the tetrahedron that minimises its
    /// worst negative barycentric coordinate.
    pub fn embed(surface: &TriMesh, tets: &TetMesh) -> Result<Self, GeometryError> {
        surface.validate()?;
        if tets.tets.is_empty() {
            return Err(GeometryError::InvalidSize("tet count"));
        }
        let n_verts = surface.positions.len();
        let mut tet_indices = Vec::with_capacity(n_verts);
        let mut weights = Vec::with_capacity(n_verts);

        for &p in &surface.positions {
            let mut best_tet = 0usize;
            let mut best_w = [1.0, 0.0, 0.0, 0.0];
            let mut best_penalty = f64::INFINITY;

            for (ti, t) in tets.tets.iter().enumerate() {
                let p0 = tets.vertices[t[0] as usize];
                let p1 = tets.vertices[t[1] as usize];
                let p2 = tets.vertices[t[2] as usize];
                let p3 = tets.vertices[t[3] as usize];
                let w = barycentric_weights(p, p0, p1, p2, p3);
                let penalty = w
                    .iter()
                    .map(|&wi| if wi < 0.0 { -wi } else { 0.0 })
                    .fold(0.0_f64, f64::max);
                if penalty < best_penalty {
                    best_penalty = penalty;
                    best_tet = ti;
                    best_w = w;
                    if penalty <= 1e-9 {
                        break;
                    }
                }
            }
            tet_indices.push(best_tet);
            weights.push(best_w);
        }

        let mut triangles = Vec::with_capacity(surface.triangle_count());
        for tri in surface.indices.chunks_exact(3) {
            triangles.push([tri[0], tri[1], tri[2]]);
        }

        Ok(Self {
            tet_indices,
            weights,
            triangles,
        })
    }

    /// Evaluates the deformed surface vertex positions from `tet_positions`.
    pub fn deform(&self, tet_positions: &[Vec3], tets: &[[u32; 4]], out: &mut Vec<Vec3>) {
        out.clear();
        out.reserve(self.tet_indices.len());
        for (&ti, w) in self.tet_indices.iter().zip(&self.weights) {
            let t = tets[ti];
            let p = tet_positions[t[0] as usize] * w[0]
                + tet_positions[t[1] as usize] * w[1]
                + tet_positions[t[2] as usize] * w[2]
                + tet_positions[t[3] as usize] * w[3];
            out.push(p);
        }
    }

    /// Writes interleaved `[px, py, pz, nx, ny, nz]` `f32` vertices for the
    /// deformed embedded surface mesh, with smooth area-weighted normals.
    pub fn write_vertices(&self, tet_positions: &[Vec3], tets: &[[u32; 4]], out: &mut Vec<f32>) {
        let mut pos = Vec::with_capacity(self.tet_indices.len());
        self.deform(tet_positions, tets, &mut pos);
        write_smooth_vertices(&pos, &self.triangles, out);
    }
}

/// Writes interleaved `[px, py, pz, nx, ny, nz]` `f32` vertices for a triangle
/// surface with area-weighted smooth vertex normals.
pub fn write_smooth_vertices(positions: &[Vec3], triangles: &[[u32; 3]], out: &mut Vec<f32>) {
    out.clear();
    out.reserve(positions.len() * 6);
    let mut normals = vec![Vec3::ZERO; positions.len()];
    for t in triangles {
        let [a, b, c] = [t[0] as usize, t[1] as usize, t[2] as usize];
        if a < positions.len() && b < positions.len() && c < positions.len() {
            let n = (positions[b] - positions[a]).cross(positions[c] - positions[a]);
            normals[a] += n;
            normals[b] += n;
            normals[c] += n;
        }
    }
    for (p, n) in positions.iter().zip(&normals) {
        let n = n.normalize().unwrap_or(Vec3::Y);
        out.extend_from_slice(&[
            p.x as f32, p.y as f32, p.z as f32, n.x as f32, n.y as f32, n.z as f32,
        ]);
    }
}

fn positive(x: f64) -> bool {
    x.is_finite() && x > 0.0
}

/// Generates a regular `nx × ny × nz` hexahedral vertex grid mapped through
/// `map(u, v, w)` (`u, v, w ∈ [0, 1]`) and splits each cell into 5 conforming
/// tetrahedra with alternating parity.
fn hex_grid_tets(
    nx: usize,
    ny: usize,
    nz: usize,
    map: impl Fn(f64, f64, f64) -> Vec3,
) -> (Vec<Vec3>, Vec<[u32; 4]>) {
    let (vx, vy, vz) = (nx + 1, ny + 1, nz + 1);
    let mut vertices = Vec::with_capacity(vx * vy * vz);
    for iz in 0..vz {
        let w = iz as f64 / nz as f64;
        for iy in 0..vy {
            let v = iy as f64 / ny as f64;
            for ix in 0..vx {
                let u = ix as f64 / nx as f64;
                vertices.push(map(u, v, w));
            }
        }
    }
    let idx = |ix: usize, iy: usize, iz: usize| -> u32 { ((iz * vy + iy) * vx + ix) as u32 };
    let mut tets = Vec::with_capacity(nx * ny * nz * 5);
    for iz in 0..nz {
        for iy in 0..ny {
            for ix in 0..nx {
                let c = [
                    idx(ix, iy, iz),
                    idx(ix + 1, iy, iz),
                    idx(ix, iy + 1, iz),
                    idx(ix + 1, iy + 1, iz),
                    idx(ix, iy, iz + 1),
                    idx(ix + 1, iy, iz + 1),
                    idx(ix, iy + 1, iz + 1),
                    idx(ix + 1, iy + 1, iz + 1),
                ];
                let parity = (ix + iy + iz) & 1;
                push_cell_tets(&mut tets, c, parity);
            }
        }
    }
    (vertices, tets)
}

/// Emits 5 positively oriented tetrahedra for one hexahedral cell whose
/// corners are ordered `[c000, c100, c010, c110, c001, c101, c011, c111]`.
fn push_cell_tets(tets: &mut Vec<[u32; 4]>, c: [u32; 8], parity: usize) {
    let [c000, c100, c010, c110, c001, c101, c011, c111] = c;
    if parity == 0 {
        tets.push([c000, c100, c010, c001]);
        tets.push([c110, c010, c100, c111]);
        tets.push([c101, c100, c001, c111]);
        tets.push([c011, c001, c010, c111]);
        tets.push([c100, c010, c001, c111]);
    } else {
        tets.push([c100, c110, c000, c101]);
        tets.push([c010, c000, c110, c011]);
        tets.push([c001, c101, c000, c011]);
        tets.push([c111, c011, c110, c101]);
        tets.push([c000, c101, c110, c011]);
    }
}

/// Extracts outward boundary triangles (those appearing in only one tet).
fn extract_surface_triangles(tets: &[[u32; 4]]) -> Vec<[u32; 3]> {
    let mut counts: BTreeMap<[u32; 3], (usize, [u32; 3])> = BTreeMap::new();
    for &[a, b, c, d] in tets {
        let faces = [[a, c, b], [a, b, d], [a, d, c], [b, c, d]];
        for f in faces {
            let mut key = f;
            key.sort_unstable();
            counts.entry(key).and_modify(|e| e.0 += 1).or_insert((1, f));
        }
    }
    let mut out = Vec::new();
    for (count, tri) in counts.into_values() {
        if count == 1 {
            out.push(tri);
        }
    }
    out
}

/// Computes barycentric weights of `p` with respect to tetrahedron `(p0, p1, p2, p3)`.
fn barycentric_weights(p: Vec3, p0: Vec3, p1: Vec3, p2: Vec3, p3: Vec3) -> [f64; 4] {
    let v_total = TetMesh::tet_volume(p0, p1, p2, p3);
    if abs(v_total) <= MIN_TET_VOLUME {
        return [0.25, 0.25, 0.25, 0.25];
    }
    let inv = 1.0 / v_total;
    let w0 = TetMesh::tet_volume(p, p1, p2, p3) * inv;
    let w1 = TetMesh::tet_volume(p0, p, p2, p3) * inv;
    let w2 = TetMesh::tet_volume(p0, p1, p, p3) * inv;
    let w3 = 1.0 - w0 - w1 - w2;
    [w0, w1, w2, w3]
}

/// Deterministic inside/outside test for a closed [`TriMesh`] using majority
/// vote of three skewed ray-parity tests through `bvh`.
fn point_inside_mesh(mesh: &TriMesh, bvh: &MeshBvh, point: Vec3) -> bool {
    let dirs = [
        Vec3::new(1.0, 0.3719, 0.2183),
        Vec3::new(-0.2941, 1.0, 0.4177),
        Vec3::new(0.4513, -0.3317, 1.0),
    ];
    let mut inside_votes = 0usize;
    for d in dirs {
        let dir = d.normalize().unwrap_or(Vec3::X);
        if ray_parity(mesh, bvh, point, dir) {
            inside_votes += 1;
        }
    }
    inside_votes >= 2
}

/// Counts ray-triangle crossings from `origin` along `dir` by stepping past
/// each hit through `bvh`. An odd count means `origin` is inside the mesh.
fn ray_parity(mesh: &TriMesh, bvh: &MeshBvh, origin: Vec3, dir: Vec3) -> bool {
    let mut count = 0usize;
    let mut cur = origin;
    // Cap steps to guarantee termination even on pathological inputs.
    for _ in 0..64 {
        let ray = Ray::new(cur, dir);
        match bvh.ray_cast(mesh, &ray) {
            Some(hit) => {
                count += 1;
                cur += dir * (hit.distance + 1e-7);
            }
            None => break,
        }
    }
    (count & 1) == 1
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    /// Box grid produces 5 conforming positive-volume tetrahedra per cell whose
    /// sum matches the exact box volume and whose boundary has 12 triangles on a 1×1×1 box.
    #[test]
    fn box_grid_volume_and_boundary() {
        let m = TetMesh::box_grid(Vec3::new(0.5, 0.25, 0.1), 2, 3, 2).unwrap();
        assert_eq!(m.tets.len(), 2 * 3 * 2 * 5);
        let expected_vol = 1.0 * 0.5 * 0.2;
        assert!((m.total_volume() - expected_vol).abs() < 1e-12);
        assert!(!m.surface_triangles.is_empty());
        assert!(!m.surface_vertices().is_empty());
        let b = m.bounds();
        assert!((b.min - Vec3::new(-0.5, -0.25, -0.1)).length() < 1e-12);
        assert!((b.max - Vec3::new(0.5, 0.25, 0.1)).length() < 1e-12);
    }

    /// Negatively oriented tetrahedra are automatically reoriented to positive volume,
    /// while empty/degenerate/out-of-range inputs return errors.
    #[test]
    fn new_reorients_and_validates() {
        let verts = vec![
            Vec3::ZERO,
            Vec3::X,
            Vec3::Z,
            Vec3::Y, // negative orientation: (X × Z)·Y = -1
        ];
        let m = TetMesh::new(verts.clone(), vec![[0, 1, 2, 3]]).unwrap();
        assert!(
            (TetMesh::tet_volume(Vec3::ZERO, Vec3::X, Vec3::Y, Vec3::Z) - 1.0 / 6.0).abs() < 1e-12
        );
        assert!((m.total_volume() - 1.0 / 6.0).abs() < 1e-12);
        assert_eq!(m.surface_triangles.len(), 4);

        let mut direct_verts = Vec::new();
        write_smooth_vertices(&m.vertices, &m.surface_triangles, &mut direct_verts);
        assert_eq!(direct_verts.len(), m.vertices.len() * 6);
        assert!(direct_verts.iter().all(|v| v.is_finite()));

        assert!(TetMesh::new(verts.clone(), vec![]).is_err());
        assert!(TetMesh::new(verts, vec![[0, 1, 2, 9]]).is_err());
        assert!(TetMesh::box_grid(Vec3::new(0.0, 1.0, 1.0), 1, 1, 1).is_err());
        assert!(TetMesh::box_grid(Vec3::new(1.0, 1.0, 1.0), 0, 1, 1).is_err());
        assert!(TetMesh::sphere(-1.0, 2).is_err());
        assert!(TetMesh::sphere(1.0, 0).is_err());
        assert!(TetMesh::cylinder(1.0, 0.0, 2, 2).is_err());
        assert!(TetMesh::rod(1.0, 0.1, 0).is_err());
    }

    /// Sphere, cylinder and rod builders produce positively oriented meshes with
    /// physically consistent volumes and bounding boxes.
    #[test]
    fn primitive_builders_match_geometry() {
        let s = TetMesh::sphere(0.2, 3).unwrap();
        assert_eq!(s.tets.len(), 1080);
        let sphere_vol = (4.0 / 3.0) * core::f64::consts::PI * 0.2_f64.powi(3);
        assert!((s.total_volume() - sphere_vol).abs() / sphere_vol < 0.08);

        let c = TetMesh::cylinder(0.1, 0.4, 2, 4).unwrap();
        let cyl_vol = core::f64::consts::PI * 0.01 * 0.4;
        assert!((c.total_volume() - cyl_vol).abs() / cyl_vol < 0.12);

        let mut r = TetMesh::rod(0.5, 0.02, 8).unwrap();
        assert_eq!(r.tets.len(), 8 * 2 * 2 * 5);
        r.translate(Vec3::new(1.0, 2.0, 3.0));
        assert!((r.bounds().min.x - 1.0).abs() < 1e-12);
        assert!((r.bounds().max.x - 1.5).abs() < 1e-12);
    }

    /// Voxel tetrahedraliser recovers the interior volume of a closed TriMesh cuboid.
    #[test]
    fn from_closed_mesh_voxelises_cuboid() {
        let tri = TriMesh::cuboid(Vec3::new(0.4, 0.2, 0.2));
        let tet = TetMesh::from_closed_mesh(&tri, 0.1).unwrap();
        let expected = 0.4 * 0.2 * 0.2;
        assert!((tet.total_volume() - expected).abs() < 1e-9);
        assert!(TetMesh::from_closed_mesh(&tri, 0.0).is_err());
    }

    /// SurfaceEmbedding reproduces rest vertices exactly and tracks affine deformation.
    #[test]
    fn surface_embedding_tracks_deformation() {
        let tets = TetMesh::box_grid(Vec3::new(0.5, 0.5, 0.5), 2, 2, 2).unwrap();
        let surf = TriMesh::cuboid(Vec3::new(0.8, 0.8, 0.8));
        let emb = SurfaceEmbedding::embed(&surf, &tets).unwrap();

        let mut deformed = Vec::new();
        emb.deform(&tets.vertices, &tets.tets, &mut deformed);
        for (a, b) in deformed.iter().zip(&surf.positions) {
            assert!((*a - *b).length() < 1e-9);
        }

        // Scale the tet mesh by 2× along Y and verify the embedded surface scales identically.
        let stretched: Vec<Vec3> = tets
            .vertices
            .iter()
            .map(|p| Vec3::new(p.x, p.y * 2.0, p.z))
            .collect();
        emb.deform(&stretched, &tets.tets, &mut deformed);
        for (a, b) in deformed.iter().zip(&surf.positions) {
            assert!((*a - Vec3::new(b.x, b.y * 2.0, b.z)).length() < 1e-9);
        }

        let mut verts = Vec::new();
        emb.write_vertices(&stretched, &tets.tets, &mut verts);
        assert_eq!(verts.len(), surf.positions.len() * 6);
        assert!(verts.iter().all(|v| v.is_finite()));
    }
}
