//! Exact 3D convex polyhedron geometry for Voronoi half-space clipping,
//! incremental convex hulls, exact tetrahedral volume/centroid computation,
//! and faceted shard triangulation.

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_math::float::{atan2, powf, sin_cos, sqrt};
use simbiguity_math::Vec3;

use crate::contacts::tangent_basis;
use crate::rigid::Shape;

const PI: f64 = core::f64::consts::PI;

/// A closed convex 3D polyhedron with outward counter-clockwise polygonal
/// faces, used for exact half-space Voronoi clipping, exact volume/centroid
/// calculation, and crisp faceted fragment rendering.
#[derive(Debug, Clone, PartialEq)]
pub struct ConvexPolyhedron {
    /// Corner positions in the polyhedron's local frame (m).
    pub vertices: Vec<Vec3>,
    /// Outward counter-clockwise vertex-index loops (each `>= 3` vertices).
    pub faces: Vec<Vec<usize>>,
}

impl ConvexPolyhedron {
    /// Axis-aligned box centred on the origin reaching `±half_extents` along
    /// each axis.
    pub fn from_box(h: Vec3) -> Self {
        let vertices = vec![
            Vec3::new(-h.x, -h.y, -h.z), // 0
            Vec3::new(h.x, -h.y, -h.z),  // 1
            Vec3::new(h.x, h.y, -h.z),   // 2
            Vec3::new(-h.x, h.y, -h.z),  // 3
            Vec3::new(-h.x, -h.y, h.z),  // 4
            Vec3::new(h.x, -h.y, h.z),   // 5
            Vec3::new(h.x, h.y, h.z),    // 6
            Vec3::new(-h.x, h.y, h.z),   // 7
        ];
        let faces = vec![
            vec![4, 5, 6, 7], // +Z
            vec![1, 0, 3, 2], // -Z
            vec![5, 1, 2, 6], // +X
            vec![0, 4, 7, 3], // -X
            vec![3, 7, 6, 2], // +Y
            vec![0, 1, 5, 4], // -Y
        ];
        Self { vertices, faces }
    }

    /// Builds a closed convex polyhedron approximating `shape` in its local
    /// frame (exact for `Shape::Box` and `Shape::Hull`).
    pub fn from_shape(shape: &Shape) -> Self {
        match shape {
            Shape::Box { half_extents } => Self::from_box(*half_extents),
            Shape::Hull { points } => {
                if let Some(poly) = Self::from_points(points) {
                    poly
                } else {
                    Self::from_box(shape.half_extents().max_component_floor(1e-4))
                }
            }
            Shape::Sphere { r } => Self::from_icosahedron(*r),
            Shape::Capsule { half_height, r } => {
                let mut pts = Vec::with_capacity(26);
                let n = 8usize;
                for k in 0..n {
                    let a = 2.0 * PI * (k as f64) / (n as f64);
                    let (sa, ca) = sin_cos(a);
                    pts.push(Vec3::new(r * ca, *half_height, r * sa));
                    pts.push(Vec3::new(r * ca, -*half_height, r * sa));
                }
                pts.push(Vec3::new(0.0, half_height + r, 0.0));
                pts.push(Vec3::new(0.0, -(half_height + r), 0.0));
                Self::from_points(&pts)
                    .unwrap_or_else(|| Self::from_box(Vec3::new(*r, half_height + r, *r)))
            }
        }
    }

    /// Builds a regular icosahedron inscribed in a sphere of radius `r`,
    /// scaled slightly so its enclosed volume matches `(4/3)·π·r³`.
    fn from_icosahedron(r: f64) -> Self {
        let phi = 0.5 * (1.0 + sqrt(5.0));
        let raw = [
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
        ];
        // Scale so icosahedron volume matches sphere volume 4/3 pi r^3.
        let unit_pts: Vec<Vec3> = raw
            .iter()
            .map(|p| p.normalize().unwrap_or(Vec3::Y))
            .collect();
        let unit_poly =
            Self::from_points(&unit_pts).unwrap_or_else(|| Self::from_box(Vec3::new(r, r, r)));
        let (v_unit, _) = unit_poly.volume_and_centroid();
        let target_v = (4.0 / 3.0) * PI * r * r * r;
        let scale = if v_unit > 0.0 {
            powf(target_v / v_unit, 1.0 / 3.0)
        } else {
            r
        };
        Self {
            vertices: unit_poly.vertices.into_iter().map(|p| p * scale).collect(),
            faces: unit_poly.faces,
        }
    }

    /// Reconstructs the closed outward-facing convex hull of `points` using an
    /// incremental 3D hull algorithm. Returns `None` if `points` are
    /// coplanar or fewer than 4 distinct vertices.
    pub fn from_points(points: &[Vec3]) -> Option<Self> {
        // Deduplicate nearly identical vertices.
        let mut pts: Vec<Vec3> = Vec::with_capacity(points.len());
        for &p in points {
            if !pts.iter().any(|&q| (p - q).length_squared() < 1e-20) {
                pts.push(p);
            }
        }
        if pts.len() < 4 {
            return None;
        }

        // 1. Seed simplex: 4 non-coplanar vertices.
        let mut i0 = 0usize;
        for (i, p) in pts.iter().enumerate().skip(1) {
            if p.x < pts[i0].x
                || (p.x == pts[i0].x && (p.y < pts[i0].y || (p.y == pts[i0].y && p.z < pts[i0].z)))
            {
                i0 = i;
            }
        }
        let mut i1 = i0;
        let mut best_d2 = -1.0;
        for (i, &p) in pts.iter().enumerate() {
            let d2 = (p - pts[i0]).length_squared();
            if d2 > best_d2 {
                best_d2 = d2;
                i1 = i;
            }
        }
        if best_d2 < 1e-18 {
            return None;
        }

        let e01 = pts[i1] - pts[i0];
        let mut i2 = i0;
        let mut best_area2 = -1.0;
        for (i, &p) in pts.iter().enumerate() {
            if i == i0 || i == i1 {
                continue;
            }
            let area2 = e01.cross(p - pts[i0]).length_squared();
            if area2 > best_area2 {
                best_area2 = area2;
                i2 = i;
            }
        }
        if best_area2 < 1e-20 {
            return None;
        }

        let plane_n = e01.cross(pts[i2] - pts[i0]).normalize()?;
        let mut i3 = i0;
        let mut best_dist = -1.0;
        for (i, &p) in pts.iter().enumerate() {
            if i == i0 || i == i1 || i == i2 {
                continue;
            }
            let d = (p - pts[i0]).dot(plane_n).abs();
            if d > best_dist {
                best_dist = d;
                i3 = i;
            }
        }
        if best_dist < 1e-10 {
            return None;
        }

        let center = (pts[i0] + pts[i1] + pts[i2] + pts[i3]) * 0.25;
        let mut tris: Vec<[usize; 3]> =
            vec![[i0, i1, i2], [i0, i1, i3], [i1, i2, i3], [i2, i0, i3]];
        for t in &mut tris {
            let n = (pts[t[1]] - pts[t[0]]).cross(pts[t[2]] - pts[t[0]]);
            if n.dot(pts[t[0]] - center) < 0.0 {
                t.swap(1, 2);
            }
        }

        // 2. Incrementally insert remaining points.
        for idx in 0..pts.len() {
            if idx == i0 || idx == i1 || idx == i2 || idx == i3 {
                continue;
            }
            let p = pts[idx];
            let mut visible = vec![false; tris.len()];
            let mut any_visible = false;
            for (fi, t) in tris.iter().enumerate() {
                let Some(n) = (pts[t[1]] - pts[t[0]])
                    .cross(pts[t[2]] - pts[t[0]])
                    .normalize()
                else {
                    continue;
                };
                if (p - pts[t[0]]).dot(n) > 1e-11 {
                    visible[fi] = true;
                    any_visible = true;
                }
            }
            if !any_visible {
                continue;
            }

            // Collect directed edges of visible faces; any edge whose reverse
            // is also on a visible face is interior and cancels out.
            let mut vis_edges: Vec<(usize, usize)> = Vec::new();
            for (fi, t) in tris.iter().enumerate() {
                if visible[fi] {
                    vis_edges.push((t[0], t[1]));
                    vis_edges.push((t[1], t[2]));
                    vis_edges.push((t[2], t[0]));
                }
            }
            let mut horizon: Vec<(usize, usize)> = Vec::new();
            for &(u, v) in &vis_edges {
                if !vis_edges.contains(&(v, u)) {
                    horizon.push((u, v));
                }
            }

            let mut next_tris = Vec::with_capacity(tris.len() + horizon.len());
            for (fi, t) in tris.into_iter().enumerate() {
                if !visible[fi] {
                    next_tris.push(t);
                }
            }
            for (u, v) in horizon {
                next_tris.push([u, v, idx]);
            }
            tris = next_tris;
        }

        // 3. Compact referenced vertices.
        let mut remap: Vec<Option<usize>> = vec![None; pts.len()];
        let mut vertices = Vec::new();
        let mut faces = Vec::with_capacity(tris.len());
        for t in tris {
            let mut face = Vec::with_capacity(3);
            for old in t {
                let new_idx = match remap[old] {
                    Some(i) => i,
                    None => {
                        let i = vertices.len();
                        vertices.push(pts[old]);
                        remap[old] = Some(i);
                        i
                    }
                };
                face.push(new_idx);
            }
            faces.push(face);
        }
        let poly = Self { vertices, faces };
        let (vol, _) = poly.volume_and_centroid();
        if vol > 1e-16 {
            Some(poly)
        } else {
            None
        }
    }

    /// Clips the polyhedron to the closed half-space `normal · x <= offset`,
    /// capping the cut plane with an outward counter-clockwise polygon.
    /// Returns `None` if the clipped region is empty or degenerate.
    pub fn clip_half_space(&self, normal: Vec3, offset: f64) -> Option<Self> {
        let n = normal.normalize()?;
        let eps = 1e-12;
        let dists: Vec<f64> = self.vertices.iter().map(|v| v.dot(n) - offset).collect();

        if dists.iter().all(|&d| d <= eps) {
            return Some(self.clone());
        }
        if dists.iter().all(|&d| d >= -eps) {
            return None;
        }

        let mut poly_faces: Vec<Vec<Vec3>> = Vec::with_capacity(self.faces.len() + 1);
        let mut cap_pts: Vec<Vec3> = Vec::new();

        for face in &self.faces {
            let m = face.len();
            if m < 3 {
                continue;
            }
            let mut out: Vec<Vec3> = Vec::with_capacity(m + 1);
            for k in 0..m {
                let ia = face[k];
                let ib = face[(k + 1) % m];
                let a = self.vertices[ia];
                let b = self.vertices[ib];
                let da = dists[ia];
                let db = dists[ib];
                let a_in = da <= eps;
                let b_in = db <= eps;

                if a_in && b_in {
                    if db.abs() <= 1e-10 {
                        cap_pts.push(b);
                    }
                    push_unique_seq(&mut out, b);
                } else if a_in && !b_in {
                    let denom = da - db;
                    let t = if denom.abs() > 1e-18 {
                        (da / denom).clamp(0.0, 1.0)
                    } else {
                        0.0
                    };
                    let hit = a + (b - a) * t;
                    cap_pts.push(hit);
                    push_unique_seq(&mut out, hit);
                } else if !a_in && b_in {
                    let denom = da - db;
                    let t = if denom.abs() > 1e-18 {
                        (da / denom).clamp(0.0, 1.0)
                    } else {
                        0.0
                    };
                    let hit = a + (b - a) * t;
                    cap_pts.push(hit);
                    push_unique_seq(&mut out, hit);
                    push_unique_seq(&mut out, b);
                }
            }
            if out.len() >= 2 && (out[0] - out[out.len() - 1]).length_squared() < 1e-22 {
                out.pop();
            }
            if out.len() >= 3 {
                poly_faces.push(out);
            }
        }

        // Deduplicate cap vertices and sort CCW around their centroid viewed from +n.
        let mut unique_cap: Vec<Vec3> = Vec::new();
        for p in cap_pts {
            if !unique_cap.iter().any(|&q| (p - q).length_squared() < 1e-20) {
                unique_cap.push(p);
            }
        }
        if unique_cap.len() >= 3 {
            let mut c = Vec3::ZERO;
            for &p in &unique_cap {
                c += p;
            }
            c = c * (1.0 / unique_cap.len() as f64);
            let (u, v) = tangent_basis(n);
            let mut keyed: Vec<(f64, Vec3)> = unique_cap
                .into_iter()
                .map(|p| {
                    let d = p - c;
                    (atan2(d.dot(v), d.dot(u)), p)
                })
                .collect();
            simbiguity_core::sort::insertion_sort_by(&mut keyed, |a, b| a.0.total_cmp(&b.0));
            let cap_loop: Vec<Vec3> = keyed.into_iter().map(|(_, p)| p).collect();
            poly_faces.push(cap_loop);
        }

        if poly_faces.len() < 4 {
            return None;
        }

        // Weld shared vertices into an indexed polyhedron.
        let mut vertices: Vec<Vec3> = Vec::new();
        let mut faces: Vec<Vec<usize>> = Vec::with_capacity(poly_faces.len());
        for f in poly_faces {
            let mut idxs: Vec<usize> = Vec::with_capacity(f.len());
            for p in f {
                let idx = if let Some(pos) = vertices
                    .iter()
                    .position(|&q| (p - q).length_squared() < 1e-20)
                {
                    pos
                } else {
                    let i = vertices.len();
                    vertices.push(p);
                    i
                };
                if idxs.last().copied() != Some(idx) {
                    idxs.push(idx);
                }
            }
            if idxs.len() >= 2 && idxs.first() == idxs.last() {
                idxs.pop();
            }
            if idxs.len() >= 3 {
                faces.push(idxs);
            }
        }

        let poly = Self { vertices, faces };
        let (vol, _) = poly.volume_and_centroid();
        if vol > 1e-16 {
            Some(poly)
        } else {
            None
        }
    }

    /// Exact enclosed volume (m³) and centroid (m) by signed tetrahedral
    /// decomposition anchored at the first vertex.
    pub fn volume_and_centroid(&self) -> (f64, Vec3) {
        let Some(&origin) = self.vertices.first() else {
            return (0.0, Vec3::ZERO);
        };
        let mut vol6 = 0.0;
        let mut weighted = Vec3::ZERO;
        for face in &self.faces {
            if face.len() < 3 {
                continue;
            }
            let a = self.vertices[face[0]] - origin;
            for k in 1..face.len() - 1 {
                let b = self.vertices[face[k]] - origin;
                let c = self.vertices[face[k + 1]] - origin;
                let v6 = a.dot(b.cross(c));
                vol6 += v6;
                weighted += (a + b + c) * v6;
            }
        }
        let volume = vol6 / 6.0;
        if vol6.abs() > 1e-24 {
            (volume, origin + weighted * (1.0 / (4.0 * vol6)))
        } else {
            (0.0, origin)
        }
    }

    /// Translates all vertices so the exact centroid sits at [`Vec3::ZERO`],
    /// returning `(recentered_polyhedron, original_centroid)`.
    pub fn recentered(&self) -> (Self, Vec3) {
        let (_, c) = self.volume_and_centroid();
        let vertices = self.vertices.iter().map(|&p| p - c).collect();
        (
            Self {
                vertices,
                faces: self.faces.clone(),
            },
            c,
        )
    }

    /// Converts this polyhedron's vertices into a physics [`Shape::Hull`].
    pub fn to_shape(&self) -> Shape {
        Shape::Hull {
            points: self.vertices.clone(),
        }
    }

    /// Returns fanned outward counter-clockwise triangles for rendering or
    /// mesh export.
    pub fn triangles(&self) -> Vec<[Vec3; 3]> {
        let mut tris = Vec::new();
        for face in &self.faces {
            if face.len() < 3 {
                continue;
            }
            let a = self.vertices[face[0]];
            for k in 1..face.len() - 1 {
                tris.push([a, self.vertices[face[k]], self.vertices[face[k + 1]]]);
            }
        }
        tris
    }

    /// Axis-aligned bounding box `(min, max)` of the polyhedron's vertices.
    pub fn bounds(&self) -> (Vec3, Vec3) {
        let Some(&first) = self.vertices.first() else {
            return (Vec3::ZERO, Vec3::ZERO);
        };
        let mut lo = first;
        let mut hi = first;
        for &p in &self.vertices[1..] {
            lo = Vec3::new(lo.x.min(p.x), lo.y.min(p.y), lo.z.min(p.z));
            hi = Vec3::new(hi.x.max(p.x), hi.y.max(p.y), hi.z.max(p.z));
        }
        (lo, hi)
    }
}

fn push_unique_seq(out: &mut Vec<Vec3>, p: Vec3) {
    if out
        .last()
        .map_or(true, |&prev| (p - prev).length_squared() >= 1e-22)
    {
        out.push(p);
    }
}

pub(crate) trait Vec3FloorExt {
    fn max_component_floor(self, floor: f64) -> Vec3;
}

impl Vec3FloorExt for Vec3 {
    fn max_component_floor(self, floor: f64) -> Vec3 {
        Vec3::new(self.x.max(floor), self.y.max(floor), self.z.max(floor))
    }
}
