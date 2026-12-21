//! Mesh-triangle BVH wrapper, brute-force ray-cast reference, and face normal
//! helper.

use alloc::vec::Vec;

use simbiguity_math::Vec3;

use crate::aabb::Aabb;
use crate::ray::Ray;
use crate::trimesh::TriMesh;

use super::query::is_closer;
use super::Bvh;

/// Where a ray hit a mesh.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MeshHit {
    /// The triangle hit.
    pub triangle: usize,
    /// Distance along the ray.
    pub distance: f64,
    /// The point hit.
    pub point: Vec3,
    /// The triangle's own (flat, unit) normal, from its winding.
    pub normal: Vec3,
}

/// A [`Bvh`] over one mesh's triangles: a static collider, an occluder, or
/// a pick target, built once and queried many times.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct MeshBvh {
    bvh: Bvh,
    boxes: Vec<Aabb>,
}

impl MeshBvh {
    /// Builds the tree over every triangle of `mesh`.
    pub fn new(mesh: &TriMesh) -> MeshBvh {
        let boxes: Vec<Aabb> = (0..mesh.triangle_count())
            .map(|i| Aabb::around(mesh.triangle(i)))
            .collect();
        MeshBvh {
            bvh: Bvh::build(&boxes),
            boxes,
        }
    }

    /// The tree itself.
    pub fn bvh(&self) -> &Bvh {
        &self.bvh
    }

    /// The first triangle of `mesh` (the one this was built from) along `ray`.
    pub fn ray_cast(&self, mesh: &TriMesh, ray: &Ray) -> Option<MeshHit> {
        let (triangle, distance) = self.bvh.nearest(ray, |i| {
            let [a, b, c] = mesh.triangle(i);
            ray.intersect_triangle(a, b, c).map(|h| h.t)
        })?;
        let [a, b, c] = mesh.triangle(triangle);
        Some(MeshHit {
            triangle,
            distance,
            point: ray.at(distance),
            normal: face_normal(a, b, c),
        })
    }

    /// Triangles whose bounding boxes overlap `query` (candidates for an
    /// exact collision test), in increasing order.
    pub fn triangles_near(&self, query: &Aabb) -> Vec<usize> {
        self.bvh.overlapping(query, &self.boxes)
    }
}

/// The nearest triangle along `ray` found by testing every one: the slow,
/// obviously-correct answer a [`MeshBvh`] must agree with.
pub fn ray_cast_brute_force(mesh: &TriMesh, ray: &Ray) -> Option<(usize, f64)> {
    let mut best: Option<(usize, f64)> = None;
    for i in 0..mesh.triangle_count() {
        let [a, b, c] = mesh.triangle(i);
        if let Some(h) = ray.intersect_triangle(a, b, c) {
            if is_closer(best, i, h.t) {
                best = Some((i, h.t));
            }
        }
    }
    best
}

/// The unit normal of triangle `a b c` from its winding: `(b − a) × (c − a)`
/// normalised, pointing the way the counter-clockwise side faces. A
/// degenerate (zero-area) triangle gives the zero vector.
pub fn face_normal(a: Vec3, b: Vec3, c: Vec3) -> Vec3 {
    let face = (b - a).cross(c - a);
    face.normalize().unwrap_or(face)
}
