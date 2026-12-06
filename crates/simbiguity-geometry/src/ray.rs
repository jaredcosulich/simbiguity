//! Rays, and where they cross a triangle.
//!
//! A ray is a starting point and a direction. "Which object is under the
//! mouse?", "can this lamp see that wall?" and "how far until the floor?"
//! are all the same question: the smallest `t` at which
//! `origin + dir · t` lies on some surface.

use simbiguity_math::Vec3;

/// A half-line: every point `origin + dir · t` for `t ≥ 0`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Ray {
    /// Where the ray starts (the camera's eye, for picking).
    pub origin: Vec3,
    /// Direction. Distances along the ray are measured in multiples of
    /// it, so with a unit-length `dir` they are metres.
    pub dir: Vec3,
}

/// Where a ray crosses a triangle.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TriangleHit {
    /// Distance along the ray.
    pub t: f64,
    /// Barycentric weight of corner `b` (how far toward `b`).
    pub u: f64,
    /// Barycentric weight of corner `c`. Corner `a` gets `1 − u − v`.
    pub v: f64,
}

impl Ray {
    /// A ray from `origin` along `dir`.
    pub fn new(origin: Vec3, dir: Vec3) -> Ray {
        Ray { origin, dir }
    }

    /// The point at distance `t` along the ray.
    pub fn at(&self, t: f64) -> Vec3 {
        self.origin + self.dir * t
    }

    /// Where this ray crosses triangle `a b c`, from either side, or `None`.
    ///
    /// The **Möller–Trumbore** test: write the hit point both as
    /// `origin + t·dir` and as `a + u·(b − a) + v·(c − a)`, and solve the
    /// three equations for `t`, `u`, `v` with Cramer's rule (each unknown is
    /// a ratio of triple products). The ray hits when `u ≥ 0`, `v ≥ 0`,
    /// `u + v ≤ 1` (inside the triangle) and `t ≥ 0` (in front of the ray).
    /// A ray in the triangle's plane never counts as a hit.
    pub fn intersect_triangle(&self, a: Vec3, b: Vec3, c: Vec3) -> Option<TriangleHit> {
        let e1 = b - a;
        let e2 = c - a;
        let p = self.dir.cross(e2);
        let det = e1.dot(p);
        if det == 0.0 || !det.is_finite() {
            return None;
        }
        let inv = 1.0 / det;
        let s = self.origin - a;
        let u = s.dot(p) * inv;
        if !(0.0..=1.0).contains(&u) {
            return None;
        }
        let q = s.cross(e1);
        let v = self.dir.dot(q) * inv;
        if v < 0.0 || u + v > 1.0 {
            return None;
        }
        let t = e2.dot(q) * inv;
        if t < 0.0 {
            return None;
        }
        Some(TriangleHit { t, u, v })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The right triangle with corners (0,0,0), (1,0,0), (0,1,0): flat in
    /// the z = 0 plane, facing +z.
    fn corner() -> [Vec3; 3] {
        [Vec3::ZERO, Vec3::X, Vec3::Y]
    }

    /// A point `t` metres along a unit ray is `origin + dir·t`.
    #[test]
    fn at_walks_along_the_ray() {
        let r = Ray::new(Vec3::new(1.0, 2.0, 3.0), -Vec3::Z);
        assert_eq!(r.at(0.0), Vec3::new(1.0, 2.0, 3.0));
        assert_eq!(r.at(2.5), Vec3::new(1.0, 2.0, 0.5));
    }

    /// A ray dropped from 2 m above the point (0.25, 0.5) hits the
    /// triangle 2 m away, and Möller–Trumbore's barycentric weights are
    /// exactly the point's coordinates along the two edges.
    #[test]
    fn ray_hits_triangle_with_barycentric_weights() {
        let [a, b, c] = corner();
        let r = Ray::new(Vec3::new(0.25, 0.5, 2.0), -Vec3::Z);
        let hit = r.intersect_triangle(a, b, c).unwrap();
        assert_eq!(hit.t, 2.0);
        assert_eq!((hit.u, hit.v), (0.25, 0.5));
    }

    /// The test is two-sided: a ray from behind the triangle (below z = 0,
    /// looking up) hits it too, which a room seen from outside needs.
    #[test]
    fn ray_hits_triangle_from_behind() {
        let [a, b, c] = corner();
        let r = Ray::new(Vec3::new(0.25, 0.25, -3.0), Vec3::Z);
        assert_eq!(r.intersect_triangle(a, b, c).map(|h| h.t), Some(3.0));
    }

    /// A ray through (0.75, 0.75) is past the triangle's long edge
    /// (u + v > 1), and one through (−0.1, 0.5) is beside it (u < 0):
    /// both miss.
    #[test]
    fn ray_outside_the_triangle_misses() {
        let [a, b, c] = corner();
        for (x, y) in [(0.75, 0.75), (-0.1, 0.5), (0.5, -0.1)] {
            let r = Ray::new(Vec3::new(x, y, 1.0), -Vec3::Z);
            assert_eq!(r.intersect_triangle(a, b, c), None, "({x}, {y})");
        }
    }

    /// A triangle behind the ray's start (t < 0) is not a hit: rays only
    /// look forward.
    #[test]
    fn triangle_behind_the_ray_is_not_hit() {
        let [a, b, c] = corner();
        let r = Ray::new(Vec3::new(0.25, 0.25, 1.0), Vec3::Z);
        assert_eq!(r.intersect_triangle(a, b, c), None);
    }

    /// A ray lying in the triangle's plane makes the determinant zero; it
    /// is never counted as a hit (there is no single crossing point).
    #[test]
    fn ray_in_the_plane_is_not_a_hit() {
        let [a, b, c] = corner();
        let r = Ray::new(Vec3::new(-1.0, 0.25, 0.0), Vec3::X);
        assert_eq!(r.intersect_triangle(a, b, c), None);
    }
}
