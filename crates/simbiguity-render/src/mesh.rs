//! Triangle meshes and the primitives every scene is built from.
//!
//! Vertices are interleaved `[px, py, pz, nx, ny, nz]` (`f32`, stride 24
//! bytes); indices are `u32` triangles wound **counter-clockwise** when seen
//! from outside, the WebGL default front face.
//!
//! ## Texture coordinates and tangents
//!
//! To wrap a picture around a shape, every vertex also gets a **UV**: the
//! point of the texture (`u` across, `v` up, `0..1` per repeat) pinned to
//! it. A normal map stores bumps in **tangent space**, relative to the
//! directions in which `u` and `v` grow across the surface, so each vertex
//! also needs a **tangent**: the unit direction of increasing `u`, plus a
//! sign `w` such that `w · (normal × tangent)` points the way `v` grows
//! (the *bitangent*). This is the `vec4` tangent of glTF and MikkTSpace.
//!
//! Those six floats per vertex (`[u, v, tx, ty, tz, tw]`) live in
//! [`Mesh::surface`], beside the vertices rather than inside them, so
//! meshes built by hand without textures (cloth, plot lines) keep their
//! six-float layout. The built-in primitives fill both.
//!
//! ## Built from the shared mesh
//!
//! The shapes themselves come from `simbiguity-geometry`'s [`TriMesh`], the
//! `f64` mesh every engine accepts: [`Mesh::from_trimesh`] only narrows it
//! to `f32` and interleaves it for the GPU. So a room built once can be
//! drawn here and collided with by physics, with no second copy of the
//! shape code.

use alloc::vec::Vec;

use simbiguity_geometry::TriMesh;
use simbiguity_math::Vec3;

use crate::pick::Aabb;

/// `f32`s per vertex: position then normal.
pub const VERTEX_STRIDE: usize = 6;

/// `f32`s per vertex in [`Mesh::surface`]: UV then tangent (`xyz`, sign).
pub const SURFACE_STRIDE: usize = 6;

/// An indexed triangle mesh.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Mesh {
    /// Interleaved positions and normals, [`VERTEX_STRIDE`] floats each.
    pub vertices: Vec<f32>,
    /// Triangle corners, three per triangle.
    pub indices: Vec<u32>,
    /// Interleaved texture coordinates and tangents, [`SURFACE_STRIDE`]
    /// floats per vertex, or empty for a mesh that is never textured.
    pub surface: Vec<f32>,
}

impl Mesh {
    /// Number of vertices.
    pub fn vertex_count(&self) -> usize {
        self.vertices.len() / VERTEX_STRIDE
    }

    /// Number of triangles.
    pub fn triangle_count(&self) -> usize {
        self.indices.len() / 3
    }

    /// Position of vertex `i`.
    pub fn position(&self, i: usize) -> Vec3 {
        let v = &self.vertices[i * VERTEX_STRIDE..];
        Vec3::new(f64::from(v[0]), f64::from(v[1]), f64::from(v[2]))
    }

    /// Normal of vertex `i`.
    pub fn normal(&self, i: usize) -> Vec3 {
        let v = &self.vertices[i * VERTEX_STRIDE + 3..];
        Vec3::new(f64::from(v[0]), f64::from(v[1]), f64::from(v[2]))
    }

    /// `true` when every vertex has a UV and tangent in [`Mesh::surface`].
    pub fn has_surface(&self) -> bool {
        self.surface.len() == self.vertex_count() * SURFACE_STRIDE && !self.surface.is_empty()
    }

    /// Texture coordinate `(u, v)` of vertex `i` (needs [`Mesh::has_surface`]).
    pub fn uv(&self, i: usize) -> [f64; 2] {
        let s = &self.surface[i * SURFACE_STRIDE..];
        [f64::from(s[0]), f64::from(s[1])]
    }

    /// Tangent of vertex `i` and its bitangent sign `w` (needs [`Mesh::has_surface`]).
    pub fn tangent(&self, i: usize) -> (Vec3, f64) {
        let s = &self.surface[i * SURFACE_STRIDE + 2..];
        (
            Vec3::new(f64::from(s[0]), f64::from(s[1]), f64::from(s[2])),
            f64::from(s[3]),
        )
    }

    /// Appends `other`'s triangles. The result keeps UVs and tangents only
    /// if both meshes had them, so [`Mesh::surface`] never goes out of step
    /// with the vertices.
    pub fn append(&mut self, other: &Mesh) {
        let keep = (self.has_surface() || self.vertices.is_empty()) && other.has_surface();
        let base = self.vertex_count() as u32;
        self.vertices.extend_from_slice(&other.vertices);
        self.indices.extend(other.indices.iter().map(|i| i + base));
        if keep {
            self.surface.extend_from_slice(&other.surface);
        } else {
            self.surface.clear();
        }
    }

    /// The smallest box holding every vertex (empty mesh → a point at 0).
    pub fn bounds(&self) -> Aabb {
        let mut any = false;
        let mut min = [f32::INFINITY; 3];
        let mut max = [f32::NEG_INFINITY; 3];
        for v in self.vertices.chunks_exact(VERTEX_STRIDE) {
            min[0] = min[0].min(v[0]);
            min[1] = min[1].min(v[1]);
            min[2] = min[2].min(v[2]);
            max[0] = max[0].max(v[0]);
            max[1] = max[1].max(v[1]);
            max[2] = max[2].max(v[2]);
            any = true;
        }
        if !any {
            Aabb::point(Vec3::ZERO)
        } else {
            Aabb {
                min: Vec3::new(f64::from(min[0]), f64::from(min[1]), f64::from(min[2])),
                max: Vec3::new(f64::from(max[0]), f64::from(max[1]), f64::from(max[2])),
            }
        }
    }

    /// The draw mesh for a shared [`TriMesh`]: each `f64` position, normal,
    /// UV and tangent narrowed to the GPU's `f32` and interleaved. Material
    /// slots are dropped (the renderer draws one material per node).
    #[inline(never)]
    pub fn from_trimesh(t: &TriMesh) -> Mesh {
        let mut m = Mesh {
            vertices: Vec::with_capacity(t.vertex_count() * VERTEX_STRIDE),
            indices: t.indices.clone(),
            surface: Vec::new(),
        };
        for (p, n) in t.positions.iter().zip(&t.normals) {
            m.vertices.extend_from_slice(&[
                p.x as f32, p.y as f32, p.z as f32, n.x as f32, n.y as f32, n.z as f32,
            ]);
        }
        if t.has_surface() {
            m.surface.reserve(t.vertex_count() * SURFACE_STRIDE);
            for (uv, tg) in t.uvs.iter().zip(&t.tangents) {
                m.surface.extend_from_slice(&[
                    uv[0] as f32,
                    uv[1] as f32,
                    tg[0] as f32,
                    tg[1] as f32,
                    tg[2] as f32,
                    tg[3] as f32,
                ]);
            }
        }
        m
    }

    /// The shared [`TriMesh`] for this draw mesh (every `f32` widened
    /// exactly to `f64`; all triangles in material slot 0), so physics or
    /// acoustics can use a mesh that was built for drawing.
    pub fn to_trimesh(&self) -> TriMesh {
        let n = self.vertex_count();
        let mut t = TriMesh {
            positions: (0..n).map(|i| self.position(i)).collect(),
            normals: (0..n).map(|i| self.normal(i)).collect(),
            indices: self.indices.clone(),
            materials: alloc::vec![0; self.triangle_count()],
            ..TriMesh::default()
        };
        if self.has_surface() {
            t.uvs = (0..n).map(|i| self.uv(i)).collect();
            t.tangents = (0..n)
                .map(|i| {
                    let (v, w) = self.tangent(i);
                    [v.x, v.y, v.z, w]
                })
                .collect();
        }
        t
    }

    /// An axis-aligned box of `size`, centred on the origin (see
    /// [`TriMesh::cuboid`]).
    #[inline(never)]
    pub fn cuboid(size: Vec3) -> Mesh {
        Mesh::from_trimesh(&TriMesh::cuboid(size))
    }

    /// An axis-aligned box of `size` with every edge and corner rounded to
    /// `radius`, centred on the origin (see [`TriMesh::rounded_cuboid`]).
    pub fn rounded_cuboid(size: Vec3, radius: f64, segments: u32) -> Mesh {
        Mesh::from_trimesh(&TriMesh::rounded_cuboid(size, radius, segments))
    }

    /// A closed cylinder along +Y, centred on the origin (see
    /// [`TriMesh::cylinder`]).
    #[inline(never)]
    pub fn cylinder(radius: f64, height: f64, segments: u32) -> Mesh {
        Mesh::from_trimesh(&TriMesh::cylinder(radius, height, segments))
    }

    /// A closed cylinder along +Y with bevelled rims (see
    /// [`TriMesh::bevelled_cylinder`]).
    pub fn bevelled_cylinder(
        radius: f64,
        height: f64,
        bevel: f64,
        segments: u32,
        bevel_segments: u32,
    ) -> Mesh {
        Mesh::from_trimesh(&TriMesh::bevelled_cylinder(
            radius,
            height,
            bevel,
            segments,
            bevel_segments,
        ))
    }

    /// A UV sphere centred on the origin (see [`TriMesh::sphere`]).
    #[inline(never)]
    pub fn sphere(radius: f64, rings: u32, segments: u32) -> Mesh {
        Mesh::from_trimesh(&TriMesh::sphere(radius, rings, segments))
    }

    /// A capsule along +Y, centred on the origin (see [`TriMesh::capsule`]).
    pub fn capsule(radius: f64, length: f64, rings: u32, segments: u32) -> Mesh {
        Mesh::from_trimesh(&TriMesh::capsule(radius, length, rings, segments))
    }

    /// A tube of `radius` following `path`, open at the ends (see
    /// [`TriMesh::tube`]).
    pub fn tube(path: &[Vec3], radius: f64, segments: u32) -> Mesh {
        Mesh::from_trimesh(&TriMesh::tube(path, radius, segments))
    }

    /// A double-sided open cylindrical drum lampshade centred on the origin so
    /// both the outer fabric and the glowing interior are visible from below.
    #[inline(never)]
    pub fn drum_shade(radius: f64, height: f64, segments: u32) -> Mesh {
        let segs = segments.max(3);
        let half_h = (height * 0.5) as f32;
        let r_out = radius.max(0.01) as f32;
        let r_in = (radius - 0.004).max(0.01) as f32;
        let ring = segs + 1;
        let mut vertices = Vec::with_capacity((ring as usize) * 4 * 6);
        let mut indices = Vec::with_capacity((segs as usize) * 12);
        let two_pi = core::f64::consts::TAU;
        for wall in 0..2u32 {
            let (rad, nsign, flip) = if wall == 0 {
                (r_out, 1.0f32, false)
            } else {
                (r_in, -1.0f32, true)
            };
            let base = (vertices.len() / 6) as u32;
            for row in 0..2 {
                let y = if row == 0 { -half_h } else { half_h };
                for s in 0..=segs {
                    let a = two_pi * f64::from(s) / f64::from(segs);
                    let nx = simbiguity_math::float::cos(a) as f32;
                    let nz = simbiguity_math::float::sin(a) as f32;
                    vertices.extend_from_slice(&[
                        rad * nx,
                        y,
                        rad * nz,
                        nsign * nx,
                        0.0,
                        nsign * nz,
                    ]);
                }
            }
            for s in 0..segs {
                let a = base + s;
                let b = a + 1;
                let c = base + ring + s;
                let d = c + 1;
                if !flip {
                    indices.extend_from_slice(&[a, c, b, b, c, d]);
                } else {
                    indices.extend_from_slice(&[a, b, c, b, d, c]);
                }
            }
        }
        Mesh {
            vertices,
            indices,
            surface: Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    /// FNV-1a over the little-endian bytes of a mesh's vertices, surface
    /// and indices: one number that changes if any byte does.
    fn fnv1a(m: &Mesh) -> u64 {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        let mut eat = |bytes: &[u8]| {
            for &b in bytes {
                h ^= u64::from(b);
                h = h.wrapping_mul(0x0100_0000_01b3);
            }
        };
        m.vertices.iter().for_each(|v| eat(&v.to_le_bytes()));
        m.surface.iter().for_each(|v| eat(&v.to_le_bytes()));
        m.indices.iter().for_each(|v| eat(&v.to_le_bytes()));
        h
    }

    /// Moving the shape builders into `simbiguity-geometry` must not change
    /// a single byte the GPU receives. These hashes were computed from the
    /// renderer's own builders before the move (commit 911d44a); the
    /// shared builders, narrowed to `f32`, must reproduce them exactly.
    /// (Acceptance value: 0 differing bytes.)
    #[test]
    fn render_meshes_unchanged_by_the_move() {
        let golden: [(&str, u64); 5] = [
            ("cuboid", 0x11bb_5260_82d2_c725),
            ("cylinder", 0xdca3_6efd_7742_be7c),
            ("sphere", 0xa865_1236_04a1_b0ed),
            ("capsule", 0x4b4d_8350_994c_3ef4),
            ("tube", 0x50b6_901e_8281_5242),
        ];
        for ((name, mesh), (gname, hash)) in every_primitive().into_iter().zip(golden) {
            assert_eq!(name, gname);
            assert_eq!(fnv1a(&mesh), hash, "{name} changed");
        }
    }

    /// Going to the shared `f64` mesh and back is lossless: every `f32`
    /// widens exactly to `f64` and narrows back to itself, and all
    /// triangles land in material slot 0.
    #[test]
    fn trimesh_round_trip_is_lossless() {
        for (name, mesh) in every_primitive() {
            let shared = mesh.to_trimesh();
            assert_eq!(shared.validate(), Ok(()), "{name}");
            assert!(shared.materials.iter().all(|&s| s == 0));
            assert_eq!(Mesh::from_trimesh(&shared), mesh, "{name}");
        }
        let plain = Mesh::from_trimesh(&TriMesh {
            positions: vec![Vec3::ZERO, Vec3::X, Vec3::Y],
            normals: vec![Vec3::Z; 3],
            indices: vec![0, 1, 2],
            materials: vec![0],
            ..TriMesh::default()
        });
        assert!(plain.surface.is_empty());
        assert_eq!(plain.to_trimesh().uvs.len(), 0);
    }

    fn every_primitive() -> Vec<(&'static str, Mesh)> {
        let bend = [
            Vec3::ZERO,
            Vec3::new(2.0, 0.0, 0.0),
            Vec3::new(2.0, 0.0, 2.0),
            Vec3::new(2.0, 2.0, 2.0),
        ];
        vec![
            ("cuboid", Mesh::cuboid(Vec3::new(2.0, 1.0, 3.0))),
            ("cylinder", Mesh::cylinder(0.5, 2.0, 16)),
            ("sphere", Mesh::sphere(1.0, 8, 12)),
            ("capsule", Mesh::capsule(0.5, 1.0, 4, 12)),
            ("tube", Mesh::tube(&bend, 0.1, 8)),
        ]
    }

    /// Vertex and triangle counts follow from the primitive's resolution.
    #[test]
    fn counts_match_the_resolution() {
        let b = Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0));
        assert_eq!((b.vertex_count(), b.triangle_count()), (24, 12));
        let c = Mesh::cylinder(1.0, 1.0, 16);
        assert_eq!(c.vertex_count(), 2 * 17 + 2 * 17);
        assert_eq!(c.triangle_count(), 2 * 16 + 2 * 16);
        let s = Mesh::sphere(1.0, 8, 12);
        assert_eq!((s.vertex_count(), s.triangle_count()), (9 * 13, 2 * 8 * 12));
        let t = Mesh::tube(&[Vec3::ZERO, Vec3::X, Vec3::new(1.0, 1.0, 0.0)], 0.1, 6);
        assert_eq!((t.vertex_count(), t.triangle_count()), (3 * 7, 2 * 2 * 6));
    }

    /// Every vertex normal is unit length and every index is in range.
    #[test]
    fn normals_are_unit_and_indices_in_range() {
        for (name, m) in every_primitive() {
            for i in 0..m.vertex_count() {
                assert!(
                    (m.normal(i).length() - 1.0).abs() < 1e-5,
                    "{name} vertex {i}"
                );
            }
            assert!(
                m.indices.iter().all(|&i| (i as usize) < m.vertex_count()),
                "{name}"
            );
            assert_eq!(m.indices.len() % 3, 0, "{name}");
        }
    }

    /// Every non-degenerate triangle is wound counter-clockwise seen from outside.
    #[test]
    fn triangles_wind_counter_clockwise_from_outside() {
        for (name, m) in every_primitive() {
            for t in m.indices.chunks(3) {
                let [a, b, c] = [t[0], t[1], t[2]].map(|i| i as usize);
                let face = (m.position(b) - m.position(a)).cross(m.position(c) - m.position(a));
                if face.length() < 1e-9 {
                    continue; // a pole's zero-area sliver
                }
                let n = m.normal(a) + m.normal(b) + m.normal(c);
                assert!(face.dot(n) > 0.0, "{name} triangle {t:?} faces inward");
            }
        }
    }

    /// Primitives are centred on the origin with the size asked for.
    #[test]
    fn bounds_match_the_requested_size() {
        let b = Mesh::cuboid(Vec3::new(2.0, 1.0, 3.0)).bounds();
        assert_eq!(
            (b.min, b.max),
            (Vec3::new(-1.0, -0.5, -1.5), Vec3::new(1.0, 0.5, 1.5))
        );
        let c = Mesh::capsule(0.5, 1.0, 4, 12).bounds();
        assert!((c.max.y - 1.0).abs() < 1e-6 && (c.min.y + 1.0).abs() < 1e-6);
        let s = Mesh::sphere(2.0, 8, 12).bounds();
        assert!((s.max.y - 2.0).abs() < 1e-6);
    }

    /// Every ring of a tube stays its radius away from the path it follows.
    #[test]
    fn tube_follows_its_path() {
        let path = [
            Vec3::ZERO,
            Vec3::new(3.0, 0.0, 0.0),
            Vec3::new(3.0, 0.0, 3.0),
        ];
        let m = Mesh::tube(&path, 0.2, 8);
        for i in 0..m.vertex_count() {
            let p = m.position(i);
            let d = path
                .windows(2)
                .map(|w| {
                    // Distance to the leg's whole line: a mitred corner's
                    // outer vertices sit past the leg's end, on its line.
                    let (a, b) = (w[0], w[1]);
                    let t = (p - a).dot(b - a) / (b - a).length_squared();
                    p.distance(a.lerp(b, t))
                })
                .fold(f64::INFINITY, f64::min);
            assert!((d - 0.2).abs() < 1e-5, "vertex {i} is {d} from the path");
        }
    }

    /// A tube needs two distinct points; duplicates are dropped and too few points give an empty mesh.
    #[test]
    fn degenerate_tubes_are_empty() {
        assert_eq!(Mesh::tube(&[], 0.1, 8), Mesh::default());
        assert_eq!(Mesh::tube(&[Vec3::X, Vec3::X], 0.1, 8), Mesh::default());
        let dup = Mesh::tube(&[Vec3::ZERO, Vec3::ZERO, Vec3::X], 0.1, 3);
        assert_eq!(dup.vertex_count(), 2 * 4);
    }

    /// An empty mesh has a point box at the origin.
    #[test]
    fn empty_mesh_bounds_are_a_point() {
        let b = Mesh::default().bounds();
        assert_eq!((b.min, b.max), (Vec3::ZERO, Vec3::ZERO));
    }

    /// Low resolutions are raised to the minimum that still makes a solid.
    #[test]
    fn resolutions_have_a_floor() {
        assert_eq!(Mesh::cylinder(1.0, 1.0, 0), Mesh::cylinder(1.0, 1.0, 3));
        assert_eq!(Mesh::sphere(1.0, 0, 0), Mesh::sphere(1.0, 2, 3));
        assert_eq!(Mesh::capsule(1.0, 1.0, 0, 0), Mesh::capsule(1.0, 1.0, 1, 3));
    }

    /// A normal map is read in the frame (tangent, bitangent, normal), so
    /// the tangent must be a unit vector lying in the surface: at right
    /// angles to the normal. The plan's acceptance value
    /// `sphere_uv_tangents_are_orthonormal` is a largest |t·n| of 0 (±1e-6);
    /// checked for the sphere and every other primitive, and the sign w is
    /// always ±1.
    #[test]
    fn sphere_uv_tangents_are_orthonormal() {
        for (name, m) in every_primitive() {
            assert!(m.has_surface(), "{name}");
            let mut worst: f64 = 0.0;
            for i in 0..m.vertex_count() {
                let (t, w) = m.tangent(i);
                worst = worst.max(t.dot(m.normal(i)).abs());
                assert!((t.length() - 1.0).abs() < 1e-6, "{name} vertex {i}");
                assert!(w == 1.0 || w == -1.0, "{name} vertex {i}");
            }
            assert!(worst <= 1e-6, "{name}: max |t·n| = {worst}");
        }
    }

    /// The stored tangent must agree with how the UVs actually run across
    /// each triangle (what MikkTSpace computes): the direction in which u
    /// grows points along the tangent, and the direction in which v grows
    /// along w·(n × t). Get the sign wrong and bumps light from the wrong
    /// side. Triangles squeezed to nothing (in UV, or in space like the
    /// slivers at a sphere's poles, where every pole vertex is one point)
    /// carry no direction and are skipped.
    #[test]
    fn tangents_follow_the_uvs() {
        for (name, m) in every_primitive() {
            for tri in m.indices.chunks(3) {
                let [a, b, c] = [tri[0] as usize, tri[1] as usize, tri[2] as usize];
                let (e1, e2) = (m.position(b) - m.position(a), m.position(c) - m.position(a));
                let (ua, ub, uc) = (m.uv(a), m.uv(b), m.uv(c));
                let (du1, dv1) = (ub[0] - ua[0], ub[1] - ua[1]);
                let (du2, dv2) = (uc[0] - ua[0], uc[1] - ua[1]);
                let r = du1 * dv2 - du2 * dv1;
                if r.abs() < 1e-9 || e1.cross(e2).length() < 1e-9 {
                    continue;
                }
                let tu = (e1 * dv2 - e2 * dv1) * (1.0 / r);
                let tv = (e2 * du1 - e1 * du2) * (1.0 / r);
                for i in [a, b, c] {
                    let (t, w) = m.tangent(i);
                    let bitangent = m.normal(i).cross(t) * w;
                    assert!(tu.dot(t) > 0.0, "{name}: u runs against the tangent at {i}");
                    assert!(
                        tv.dot(bitangent) > 0.0,
                        "{name}: v runs against the bitangent at {i}"
                    );
                }
            }
        }
    }

    /// Texture coordinates of the closed shapes stay inside one repeat:
    /// a sphere's u goes once around (0 at the seam, 1 back at it) and v
    /// from 0 at the south pole to 1 at the north.
    #[test]
    fn sphere_uvs_cover_one_repeat() {
        let m = Mesh::sphere(1.0, 8, 12);
        for i in 0..m.vertex_count() {
            let [u, v] = m.uv(i);
            assert!((0.0..=1.0).contains(&u) && (0.0..=1.0).contains(&v));
            let y = m.position(i).y;
            if y > 0.999 {
                assert!((v - 1.0).abs() < 1e-6);
            }
            if y < -0.999 {
                assert!(v.abs() < 1e-6);
            }
        }
        assert_eq!(m.uv(0)[0], 0.0);
        assert_eq!(m.uv(12)[0], 1.0);
    }

    /// Each face of a box gets the whole texture once: its four corners are
    /// (0,0), (1,0), (1,1), (0,1).
    #[test]
    fn cuboid_faces_get_one_repeat_each() {
        let m = Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0));
        for face in 0..6 {
            let uvs: Vec<[f64; 2]> = (0..4).map(|k| m.uv(face * 4 + k)).collect();
            assert_eq!(uvs, [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]]);
        }
    }

    /// Appending two textured meshes keeps UVs for every vertex; appending
    /// an untextured one drops them all, so `surface` never describes the
    /// wrong vertices. Indices of the appended mesh shift past the first.
    #[test]
    fn append_keeps_surface_in_step() {
        let a = Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0));
        let mut both = Mesh::default();
        both.append(&a);
        both.append(&a);
        assert!(both.has_surface());
        assert_eq!(both.vertex_count(), 48);
        assert_eq!(both.indices[36], a.indices[0] + 24);

        let plain = Mesh {
            vertices: vec![0.0; VERTEX_STRIDE * 3],
            indices: vec![0, 1, 2],
            surface: Vec::new(),
        };
        assert!(!plain.has_surface());
        both.append(&plain);
        assert!(both.surface.is_empty());
        assert!(!both.has_surface());
    }

    /// `drum_shade` builds a double-sided cylinder with outward normals on the
    /// first half of its vertices, inward normals on the second half, and valid
    /// triangle indices throughout.
    #[test]
    fn drum_shade_has_outer_and_inner_walls_with_valid_normals() {
        let m = Mesh::drum_shade(0.20, 0.22, 16);
        let half_v = m.vertex_count() / 2;
        assert!(half_v > 0 && m.vertex_count() == half_v * 2);
        assert!(m.triangle_count() > 0);
        for &idx in &m.indices {
            assert!((idx as usize) < m.vertex_count());
        }
        for i in 0..half_v {
            let p = m.position(i);
            let n = m.normal(i);
            assert!((n.length() - 1.0).abs() < 1e-5);
            assert!(
                p.x * n.x + p.z * n.z > 0.0,
                "outer normal must point radially outward"
            );
        }
        for i in half_v..m.vertex_count() {
            let p = m.position(i);
            let n = m.normal(i);
            assert!((n.length() - 1.0).abs() < 1e-5);
            assert!(
                p.x * n.x + p.z * n.z < 0.0,
                "inner normal must point radially inward"
            );
        }
    }
}
