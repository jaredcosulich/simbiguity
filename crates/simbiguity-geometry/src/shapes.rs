//! The primitive shapes: box, plane, cylinder, sphere, capsule and tube.
//!
//! Every builder here makes a **closed, outward-facing** surface (except
//! the plane and the open-ended tube): its triangles wind
//! counter-clockwise seen from outside and its normals point away from the
//! inside, so a solid's signed volume is positive (see
//! [`TriMesh::signed_volume`]). `CONVENTIONS.md` names the test that checks
//! it, `every_builder_faces_outward`.
//!
//! Curved shapes are built from rings of vertices: a ring is one circle of
//! `segments + 1` points (the first repeated at the end, so the texture's
//! `u` can run from 0 to 1 without wrapping), and two neighbouring rings
//! are stitched into a strip of quads.

use alloc::vec::Vec;

use simbiguity_math::{float, Vec3};

use crate::component_mul;
use crate::trimesh::TriMesh;

const TAU: f64 = core::f64::consts::TAU;
const PI: f64 = core::f64::consts::PI;

impl TriMesh {
    /// A grid of `rows × cols` vertices (already pushed from `base`, row by
    /// row) stitched into quads. `flip` reverses the winding.
    pub(crate) fn stitch(&mut self, base: u32, rows: u32, cols: u32, flip: bool) {
        for r in 0..rows - 1 {
            for c in 0..cols - 1 {
                let a = base + r * cols + c;
                let b = a + cols;
                if flip {
                    self.quad(a, a + 1, b + 1, b);
                } else {
                    self.quad(a, b, b + 1, a + 1);
                }
            }
        }
    }

    /// An axis-aligned box of `size`, centred on the origin. Each face has
    /// its own four vertices so its normal is flat, and its own `0..1` UV
    /// square (one texture repeat per face).
    #[inline(never)]
    pub fn cuboid(size: Vec3) -> TriMesh {
        let h = size * 0.5;
        let mut m = TriMesh::default();
        // (normal, u axis, v axis) with u × v = normal, so the quad is CCW
        // and the tangent (u) and bitangent (v) are right-handed: w = +1.
        let faces = [
            (Vec3::X, Vec3::new(0.0, 0.0, -1.0), Vec3::Y),
            (-Vec3::X, Vec3::Z, Vec3::Y),
            (Vec3::Y, Vec3::X, Vec3::new(0.0, 0.0, -1.0)),
            (-Vec3::Y, Vec3::X, Vec3::Z),
            (Vec3::Z, Vec3::X, Vec3::Y),
            (-Vec3::Z, -Vec3::X, Vec3::Y),
        ];
        for (n, u, v) in faces {
            let c = component_mul(n, h);
            let t = u;
            let (u, v) = (component_mul(u, h), component_mul(v, h));
            let a = m.push(c - u - v, n, [0.0, 0.0], t, 1.0);
            let b = m.push(c + u - v, n, [1.0, 0.0], t, 1.0);
            let cc = m.push(c + u + v, n, [1.0, 1.0], t, 1.0);
            let d = m.push(c - u + v, n, [0.0, 1.0], t, 1.0);
            m.quad(a, b, cc, d);
        }
        m
    }

    /// A flat `width × depth` rectangle in the `y = 0` plane, centred on the
    /// origin and facing +Y (a floor), with one `0..1` texture repeat.
    pub fn plane(width: f64, depth: f64) -> TriMesh {
        let (hx, hz) = (width * 0.5, depth * 0.5);
        let mut m = TriMesh::default();
        let n = Vec3::Y;
        // u along +X, v along −Z: X × (−Z) = +Y, so w = +1.
        let a = m.push(Vec3::new(-hx, 0.0, hz), n, [0.0, 0.0], Vec3::X, 1.0);
        let b = m.push(Vec3::new(hx, 0.0, hz), n, [1.0, 0.0], Vec3::X, 1.0);
        let c = m.push(Vec3::new(hx, 0.0, -hz), n, [1.0, 1.0], Vec3::X, 1.0);
        let d = m.push(Vec3::new(-hx, 0.0, -hz), n, [0.0, 1.0], Vec3::X, 1.0);
        m.quad(a, b, c, d);
        m
    }

    /// A closed cylinder along +Y, centred on the origin. The side's `u`
    /// runs once around, `v` from bottom to top; each cap is mapped flat
    /// from above (top) or below (bottom).
    #[inline(never)]
    pub fn cylinder(radius: f64, height: f64, segments: u32) -> TriMesh {
        let segments = segments.max(3);
        let mut m = TriMesh::default();
        let hy = height * 0.5;
        // Side: two rows of segments + 1 (the seam is duplicated for normals
        // and so u can run from 0 to 1).
        for (y, v) in [(-hy, 0.0), (hy, 1.0)] {
            for i in 0..=segments {
                let u = f64::from(i) / f64::from(segments);
                let (s, c) = float::sin_cos(TAU * u);
                m.push(
                    Vec3::new(radius * s, y, radius * c),
                    Vec3::new(s, 0.0, c),
                    [u, v],
                    Vec3::new(c, 0.0, -s),
                    1.0,
                );
            }
        }
        m.stitch(0, 2, segments + 1, true);
        // Caps: u follows +X; v follows -Z on top and +Z underneath, so
        // both are right-handed.
        m.cap(hy, true, radius, segments);
        m.cap(-hy, false, radius, segments);
        m
    }

    /// A flat disc of `radius` at height `y`, facing +Y (`up`) or −Y: a
    /// centre vertex and a ring of `segments`, fanned into triangles.
    pub(crate) fn cap(&mut self, y: f64, up: bool, radius: f64, segments: u32) {
        let (n, vz) = if up { (Vec3::Y, -1.0) } else { (-Vec3::Y, 1.0) };
        let cap_uv = |x: f64, z: f64| [0.5 + 0.5 * x, 0.5 + 0.5 * vz * z];
        let centre = self.push(Vec3::new(0.0, y, 0.0), n, [0.5, 0.5], Vec3::X, 1.0);
        for i in 0..segments {
            let (s, c) = float::sin_cos(TAU * f64::from(i) / f64::from(segments));
            self.push(
                Vec3::new(radius * s, y, radius * c),
                n,
                cap_uv(s, c),
                Vec3::X,
                1.0,
            );
        }
        for i in 0..segments {
            let a = centre + 1 + i;
            let b = centre + 1 + (i + 1) % segments;
            if up {
                self.tri(centre, a, b);
            } else {
                self.tri(centre, b, a);
            }
        }
    }

    /// A UV sphere centred on the origin.
    #[inline(never)]
    pub fn sphere(radius: f64, rings: u32, segments: u32) -> TriMesh {
        let mut m = TriMesh::default();
        let (rings, segments) = (rings.max(2), segments.max(3));
        for r in 0..=rings {
            let phi = PI * f64::from(r) / f64::from(rings);
            m.ring(phi, radius, 0.0, segments, 1.0 - phi / PI);
        }
        m.stitch(0, rings + 1, segments + 1, false);
        m
    }

    /// A capsule along +Y: a cylinder of `length` with hemispherical ends,
    /// centred on the origin (total height `length + 2·radius`).
    pub fn capsule(radius: f64, length: f64, rings: u32, segments: u32) -> TriMesh {
        let mut m = TriMesh::default();
        let half = rings.max(1);
        let segments = segments.max(3);
        let hy = length * 0.5;
        // v is height over the whole capsule, bottom pole 0 to top pole 1.
        let total = length + 2.0 * radius;
        let v_at = |phi: f64, dy: f64| {
            if total > 0.0 {
                (radius * float::cos(phi) + dy + 0.5 * total) / total
            } else {
                0.5
            }
        };
        // Top hemisphere down to the equator, then the equator again (shifted
        // down) to the bottom pole: the stitch between the two equators is
        // the cylinder.
        for r in 0..=half {
            let phi = 0.5 * PI * f64::from(r) / f64::from(half);
            m.ring(phi, radius, hy, segments, v_at(phi, hy));
        }
        for r in 0..=half {
            let phi = 0.5 * PI * (1.0 + f64::from(r) / f64::from(half));
            m.ring(phi, radius, -hy, segments, v_at(phi, -hy));
        }
        m.stitch(0, 2 * (half + 1), segments + 1, false);
        m
    }

    /// One latitude ring of a sphere at polar angle `phi`, lifted by `dy`,
    /// at texture row `v`. `u` runs once around (east), so the tangent is
    /// the ring's own direction; `v` grows toward the north pole (`w = +1`).
    fn ring(&mut self, phi: f64, radius: f64, dy: f64, segments: u32, v: f64) {
        let (sp, cp) = float::sin_cos(phi);
        for i in 0..=segments {
            let u = f64::from(i) / f64::from(segments);
            let (st, ct) = float::sin_cos(TAU * u);
            let n = Vec3::new(sp * st, cp, sp * ct);
            self.push(
                n * radius + Vec3::new(0.0, dy, 0.0),
                n,
                [u, v],
                Vec3::new(ct, 0.0, -st),
                1.0,
            );
        }
    }

    /// A tube of `radius` following `path` (open ends). Rings are oriented
    /// by parallel transport, so the tube does not twist around bends.
    /// Fewer than two distinct points give an empty mesh.
    pub fn tube(path: &[Vec3], radius: f64, segments: u32) -> TriMesh {
        let pts = dedup_path(path);
        let mut m = TriMesh::default();
        if pts.len() < 2 {
            return m;
        }
        let segments = segments.max(3);
        let n = pts.len();
        let t0 = path_tangent(&pts, 0);
        let seed = if t0.y.abs() < 0.9 { Vec3::Y } else { Vec3::X };
        let mut normal = t0.cross(seed).normalize().unwrap_or(Vec3::Z);
        let mut prev_t = t0;
        // u runs along the path in units of the tube's circumference, so a
        // texture keeps square texels; v runs once around.
        let mut along = 0.0;
        let circumference = (TAU * radius).max(1e-12);
        for (i, &p) in pts.iter().enumerate() {
            if i > 0 {
                along += pts[i - 1].distance(p) / circumference;
            }
            let t = path_tangent(&pts, i);
            // Parallel transport: rotate the frame by the change in tangent.
            normal = (normal - t * normal.dot(t))
                .normalize()
                .unwrap_or_else(|| prev_t.cross(seed).normalize().unwrap_or(Vec3::Z));
            prev_t = t;
            let binormal = t.cross(normal);
            let (bend, stretch) = mitre(&pts, i, t);
            for k in 0..=segments {
                let v = f64::from(k) / f64::from(segments);
                let (s, c) = float::sin_cos(TAU * v);
                let dir = normal * c + binormal * s;
                let off = dir + bend * (dir.dot(bend) * (stretch - 1.0));
                // Around the ring, v grows along −(dir × t): w = −1.
                m.push(p + off * radius, dir, [along, v], t, -1.0);
            }
        }
        m.stitch(0, n as u32, segments + 1, true);
        m
    }

    /// A subdivided icosphere of `radius`, centred on the origin, with
    /// nearly uniform triangle areas and shared watertight vertices (no
    /// polar pinching). `subdivisions = 0` is a 20-triangle icosahedron;
    /// each subdivision splits every triangle into four.
    pub fn icosphere(radius: f64, subdivisions: u32) -> TriMesh {
        use alloc::vec;
        let phi = 0.5 * (1.0 + float::sqrt(5.0));
        let mut verts: Vec<Vec3> = vec![
            Vec3::new(-1.0, phi, 0.0),
            Vec3::new(1.0, phi, 0.0),
            Vec3::new(-1.0, -phi, 0.0),
            Vec3::new(1.0, -phi, 0.0),
            Vec3::new(0.0, -1.0, phi),
            Vec3::new(0.0, 1.0, phi),
            Vec3::new(0.0, -1.0, -phi),
            Vec3::new(0.0, 1.0, -phi),
            Vec3::new(phi, 0.0, -1.0),
            Vec3::new(phi, 0.0, 1.0),
            Vec3::new(-phi, 0.0, -1.0),
            Vec3::new(-phi, 0.0, 1.0),
        ]
        .into_iter()
        .map(|v| v.normalize().unwrap_or(Vec3::Y))
        .collect();
        let mut tris: Vec<[u32; 3]> = vec![
            [0, 11, 5],
            [0, 5, 1],
            [0, 1, 7],
            [0, 7, 10],
            [0, 10, 11],
            [1, 5, 9],
            [5, 11, 4],
            [11, 10, 2],
            [10, 7, 6],
            [7, 1, 8],
            [3, 9, 4],
            [3, 4, 2],
            [3, 2, 6],
            [3, 6, 8],
            [3, 8, 9],
            [4, 9, 5],
            [2, 4, 11],
            [6, 2, 10],
            [8, 6, 7],
            [9, 8, 1],
        ];
        // Cap subdivisions so a caller cannot accidentally allocate billions of vertices.
        let steps = subdivisions.min(6);
        for _ in 0..steps {
            let mut edges: Vec<((u32, u32), u32)> = Vec::with_capacity(tris.len() * 3);
            let mut next: Vec<[u32; 3]> = Vec::with_capacity(tris.len() * 4);
            let mut mid = |a: u32, b: u32| -> u32 {
                let key = if a < b { (a, b) } else { (b, a) };
                if let Some(&(_, idx)) = edges.iter().find(|&&(k, _)| k == key) {
                    return idx;
                }
                let p = (verts[a as usize] + verts[b as usize])
                    .normalize()
                    .unwrap_or(Vec3::Y);
                let idx = verts.len() as u32;
                verts.push(p);
                edges.push((key, idx));
                idx
            };
            for [a, b, c] in tris {
                let ab = mid(a, b);
                let bc = mid(b, c);
                let ca = mid(c, a);
                next.push([a, ab, ca]);
                next.push([b, bc, ab]);
                next.push([c, ca, bc]);
                next.push([ab, bc, ca]);
            }
            tris = next;
        }
        let mut m = TriMesh::default();
        for &n in &verts {
            let u = 0.5 + float::atan2(n.x, n.z) / TAU;
            let v = 0.5 + float::asin(n.y.clamp(-1.0, 1.0)) / PI;
            let t = Vec3::new(n.z, 0.0, -n.x).normalize().unwrap_or(Vec3::X);
            m.push(n * radius, n, [u, v], t, 1.0);
        }
        for [a, b, c] in tris {
            m.tri(a, b, c);
        }
        m
    }
}

/// `path` with every point closer than a nanometre to the one before it
/// dropped, so no tube segment has zero length (and so no direction).
pub(crate) fn dedup_path(path: &[Vec3]) -> Vec<Vec3> {
    let mut pts: Vec<Vec3> = Vec::with_capacity(path.len());
    for &p in path {
        if pts.last().map_or(true, |&q: &Vec3| q.distance(p) > 1e-9) {
            pts.push(p);
        }
    }
    pts
}

/// The unit direction of a path at point `i` (at least two points). An
/// end uses its one segment; a corner averages the segments either side,
/// so its ring sits in the plane that bisects the bend (a mitre joint).
pub(crate) fn path_tangent(pts: &[Vec3], i: usize) -> Vec3 {
    let n = pts.len();
    let d = if i == 0 {
        pts[1] - pts[0]
    } else if i == n - 1 {
        pts[n - 1] - pts[n - 2]
    } else {
        // Average the two directions so corners are mitred.
        let a = (pts[i] - pts[i - 1]).normalize().unwrap_or(Vec3::X);
        let b = (pts[i + 1] - pts[i]).normalize().unwrap_or(Vec3::X);
        a + b
    };
    d.normalize().unwrap_or(Vec3::X)
}

/// How to stretch the ring at point `i` (tangent `t`) so the tube keeps
/// its radius on both legs of a bend: `(bend direction, stretch)`.
///
/// A mitred corner's ring lies in the bisecting plane, which cuts each leg
/// at a slant, so the ring must be longer along the bend by
/// `1 / cos(half-angle)` (capped at 2 for very sharp corners). Ends and
/// straight runs are not stretched: `(0, 1)`.
fn mitre(pts: &[Vec3], i: usize, t: Vec3) -> (Vec3, f64) {
    if i > 0 && i < pts.len() - 1 {
        let a = (pts[i] - pts[i - 1]).normalize().unwrap_or(t);
        let bend = (a - t * a.dot(t)).normalize().unwrap_or(Vec3::ZERO);
        (bend, 1.0 / a.dot(t).max(0.5))
    } else {
        (Vec3::ZERO, 1.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bvh::face_normal;
    use alloc::vec;

    fn bend() -> [Vec3; 4] {
        [
            Vec3::ZERO,
            Vec3::new(2.0, 0.0, 0.0),
            Vec3::new(2.0, 0.0, 2.0),
            Vec3::new(2.0, 2.0, 2.0),
        ]
    }

    /// The closed solids, at a modest resolution.
    fn solids() -> Vec<(&'static str, TriMesh)> {
        vec![
            ("cuboid", TriMesh::cuboid(Vec3::new(2.0, 1.0, 3.0))),
            (
                "rounded_cuboid",
                TriMesh::rounded_cuboid(Vec3::new(2.0, 1.0, 3.0), 0.05, 4),
            ),
            ("cylinder", TriMesh::cylinder(0.5, 2.0, 16)),
            (
                "bevelled_cylinder",
                TriMesh::bevelled_cylinder(0.5, 2.0, 0.04, 16, 4),
            ),
            ("sphere", TriMesh::sphere(1.0, 8, 12)),
            ("capsule", TriMesh::capsule(0.5, 1.0, 4, 12)),
        ]
    }

    /// Every builder's output, open shapes included.
    fn every_builder() -> Vec<(&'static str, TriMesh)> {
        let mut all = solids();
        all.push(("plane", TriMesh::plane(3.0, 2.0)));
        all.push(("tube", TriMesh::tube(&bend(), 0.1, 8)));
        all
    }

    /// The conventions page's promise: every builder winds its triangles
    /// counter-clockwise seen from outside. Three checks: each triangle's
    /// winding normal agrees with its vertex normals; for the closed solids
    /// every vertex normal points away from the centre of the volume; and a
    /// closed solid's signed volume (divergence theorem) is positive. (A
    /// UV sphere's rings meet at the poles in zero-area slivers, which face
    /// nowhere and are skipped.)
    #[test]
    fn every_builder_faces_outward() {
        for (name, m) in every_builder() {
            for i in 0..m.triangle_count() {
                if m.triangle_area(i) < 1e-12 {
                    continue;
                }
                let [a, b, c] = m.triangle(i);
                let face = face_normal(a, b, c);
                let t = &m.indices[i * 3..i * 3 + 3];
                let smooth = t.iter().fold(Vec3::ZERO, |s, &k| s + m.normals[k as usize]);
                assert!(
                    face.dot(smooth) > 0.0,
                    "{name}: triangle {i} winds against its normals"
                );
            }
        }
        for (name, m) in solids() {
            let centre = m.centroid().unwrap();
            for (p, n) in m.positions.iter().zip(&m.normals) {
                assert!((*p - centre).dot(*n) > 0.0, "{name}: normal points inward");
            }
            assert!(
                m.signed_volume() > 0.0,
                "{name}: signed volume not positive"
            );
        }
    }

    /// Every builder makes a mesh that passes `validate` (a material slot
    /// per triangle, a UV and tangent per vertex) with unit normals.
    #[test]
    fn every_builder_is_valid_with_unit_normals() {
        for (name, m) in every_builder() {
            assert_eq!(m.validate(), Ok(()), "{name}");
            assert!(m.has_surface(), "{name}");
            for n in &m.normals {
                assert!((n.length() - 1.0).abs() < 1e-12, "{name}");
            }
        }
    }

    /// Vertex and triangle counts follow from the resolution: a box has 6
    /// faces of 4 vertices; a 16-sided cylinder has two side rows of 17
    /// plus two caps of 1 + 16, and 16·2 side + 16·2 cap triangles.
    #[test]
    fn counts_follow_the_resolution() {
        let b = TriMesh::cuboid(Vec3::new(1.0, 1.0, 1.0));
        assert_eq!((b.vertex_count(), b.triangle_count()), (24, 12));
        let c = TriMesh::cylinder(0.5, 2.0, 16);
        assert_eq!((c.vertex_count(), c.triangle_count()), (34 + 34, 64));
        let p = TriMesh::plane(1.0, 1.0);
        assert_eq!((p.vertex_count(), p.triangle_count()), (4, 2));
    }

    /// A 1 m box: six 1 m² faces, 6 m² in all. (Acceptance value.)
    #[test]
    fn unit_cube_has_area_six() {
        let cube = TriMesh::cuboid(Vec3::new(1.0, 1.0, 1.0));
        assert!((cube.area() - 6.0).abs() < 1e-12);
    }

    /// A 1 m box encloses exactly 1 m³ by the divergence theorem, with its
    /// centre of volume at the origin. (Acceptance value.)
    #[test]
    fn unit_cube_encloses_one_cubic_metre() {
        let cube = TriMesh::cuboid(Vec3::new(1.0, 1.0, 1.0));
        assert!((cube.signed_volume() - 1.0).abs() < 1e-12);
        assert!(cube.centroid().unwrap().length() < 1e-12);
    }

    /// A 3 × 2 m plane lies flat at y = 0, faces up and has area 6 m².
    #[test]
    fn plane_is_a_flat_floor() {
        let p = TriMesh::plane(3.0, 2.0);
        assert!((p.area() - 6.0).abs() < 1e-12);
        assert!(p.positions.iter().all(|q| q.y == 0.0));
        assert!(p.normals.iter().all(|&n| n == Vec3::Y));
        assert_eq!(p.bounds().size(), Vec3::new(3.0, 0.0, 2.0));
    }

    /// Finer polygons approach the true round solids from inside: a
    /// 64-sided cylinder of r = 1, h = 2 holds within 0.2 % of πr²h = 2π,
    /// and a 32 × 64 sphere within 1 % of 4/3·π.
    #[test]
    fn round_solids_approach_their_formulas() {
        let cyl = TriMesh::cylinder(1.0, 2.0, 64).volume();
        assert!(cyl < 2.0 * PI && cyl > 0.998 * 2.0 * PI, "{cyl}");
        let ball = TriMesh::sphere(1.0, 32, 64).volume();
        let exact = 4.0 / 3.0 * PI;
        assert!(ball < exact && ball > 0.99 * exact, "{ball}");
    }

    /// The top cap faces +y and the bottom cap −y; each is a fan of
    /// triangles around its centre vertex.
    #[test]
    fn cylinder_caps_face_up_and_down() {
        let mut m = TriMesh::default();
        m.cap(1.0, true, 0.5, 8);
        m.cap(-1.0, false, 0.5, 8);
        assert_eq!(m.triangle_count(), 16);
        let top = m.triangle(0);
        let bottom = m.triangle(8);
        assert!(face_normal(top[0], top[1], top[2]).y > 0.99);
        assert!(face_normal(bottom[0], bottom[1], bottom[2]).y < -0.99);
    }

    /// A capsule is as tall as its cylinder plus both hemispheres.
    #[test]
    fn capsule_height_includes_the_ends() {
        let c = TriMesh::capsule(0.5, 1.0, 4, 12);
        assert!((c.bounds().size().y - 2.0).abs() < 1e-12);
    }

    /// Repeated points are dropped so no tube segment has zero length.
    #[test]
    fn dedup_path_drops_repeated_points() {
        let path = [Vec3::ZERO, Vec3::ZERO, Vec3::X, Vec3::X, Vec3::Y];
        assert_eq!(dedup_path(&path), [Vec3::ZERO, Vec3::X, Vec3::Y]);
        assert!(dedup_path(&[]).is_empty());
    }

    /// A path's ends point along their one segment; a right-angle corner
    /// points along the bisector of the two legs.
    #[test]
    fn path_tangent_mitres_corners() {
        let pts = [Vec3::ZERO, Vec3::X, Vec3::new(1.0, 0.0, 1.0)];
        assert_eq!(path_tangent(&pts, 0), Vec3::X);
        assert_eq!(path_tangent(&pts, 2), Vec3::Z);
        let corner = path_tangent(&pts, 1);
        let half = core::f64::consts::FRAC_1_SQRT_2;
        assert!((corner - Vec3::new(half, 0.0, half)).length() < 1e-12);
    }

    /// The ring at a right-angle corner must stretch by 1 / cos 45° = √2
    /// along the bend to keep the radius on both legs; ends do not stretch.
    #[test]
    fn mitre_stretches_a_right_angle_by_root_two() {
        let pts = [Vec3::ZERO, Vec3::X, Vec3::new(1.0, 0.0, 1.0)];
        let t = path_tangent(&pts, 1);
        let (bend, stretch) = mitre(&pts, 1, t);
        assert!((stretch - core::f64::consts::SQRT_2).abs() < 1e-12);
        assert!(bend.dot(t).abs() < 1e-12);
        assert_eq!(mitre(&pts, 0, Vec3::X), (Vec3::ZERO, 1.0));
    }

    /// A tube needs two distinct points; fewer gives an empty mesh. A
    /// straight 1 m tube of 8 segments has two rings of 9 vertices, every
    /// one exactly `radius` from the path.
    #[test]
    fn tube_follows_its_path_at_its_radius() {
        assert_eq!(
            TriMesh::tube(&[Vec3::X, Vec3::X], 0.1, 8),
            TriMesh::default()
        );
        let t = TriMesh::tube(&[Vec3::ZERO, Vec3::X], 0.25, 8);
        assert_eq!((t.vertex_count(), t.triangle_count()), (18, 16));
        for p in &t.positions {
            assert!((Vec3::new(0.0, p.y, p.z).length() - 0.25).abs() < 1e-12);
        }
    }

    /// An icosphere subdivides a regular icosahedron (`20 * 4^subdivisions`
    /// faces) with every vertex at distance `radius` from the origin and
    /// outward-facing normals.
    #[test]
    fn icosphere_places_vertices_on_sphere_and_scales_face_count() {
        let m0 = TriMesh::icosphere(0.5, 0);
        assert_eq!(m0.triangle_count(), 20);
        assert_eq!(m0.vertex_count(), 12);
        let m2 = TriMesh::icosphere(0.5, 2);
        assert_eq!(m2.triangle_count(), 320);
        for (&p, &n) in m2.positions.iter().zip(&m2.normals) {
            assert!((p.length() - 0.5).abs() < 1e-12);
            assert!((n - p.normalize().unwrap()).length() < 1e-12);
        }
        assert!(m2.signed_volume() > 0.0);
    }
}
