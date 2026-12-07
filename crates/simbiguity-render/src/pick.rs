//! Picking: which object is under the cursor?
//!
//! The camera turns a pixel into a [`Ray`]; the ray is tested against every
//! pickable node's world-space bounding box; the nearest hit wins.
//!
//! [`Ray`] and [`Aabb`] are the shared types from `simbiguity-geometry`
//! (re-exported here), so a box the renderer picks with is the same box
//! physics and acoustics use. [`Scene::pick`](crate::Scene::pick) puts the
//! node boxes in a shared [`Bvh`](simbiguity_geometry::Bvh).

pub use simbiguity_geometry::{Aabb, Ray};

/// What a pick ray hit.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Hit {
    /// The node's pick tag (see [`crate::Node::pick`]).
    pub tag: u32,
    /// Distance from the ray origin.
    pub distance: f64,
}

#[cfg(test)]
mod tests {
    use super::*;
    use simbiguity_math::{Mat4, Vec3};

    fn unit() -> Aabb {
        Aabb {
            min: Vec3::new(-1.0, -1.0, -1.0),
            max: Vec3::new(1.0, 1.0, 1.0),
        }
    }

    fn ray(origin: Vec3, dir: Vec3) -> Ray {
        Ray {
            origin,
            dir: dir.normalize().unwrap(),
        }
    }

    /// A ray aimed at a box enters it at the near face.
    #[test]
    fn ray_hits_the_near_face() {
        let r = ray(Vec3::new(0.0, 0.0, 5.0), -Vec3::Z);
        assert_eq!(unit().intersect(&r), Some(4.0));
        assert_eq!(r.at(4.0), Vec3::new(0.0, 0.0, 1.0));
    }

    /// A ray that passes beside or points away from the box misses.
    #[test]
    fn ray_misses() {
        assert_eq!(
            unit().intersect(&ray(Vec3::new(3.0, 0.0, 5.0), -Vec3::Z)),
            None
        );
        assert_eq!(
            unit().intersect(&ray(Vec3::new(0.0, 0.0, 5.0), Vec3::Z)),
            None
        );
        let diagonal = ray(Vec3::new(5.0, 0.0, 5.0), Vec3::new(-1.0, 0.0, 0.2));
        assert_eq!(unit().intersect(&diagonal), None);
    }

    /// A ray starting inside the box hits at distance zero.
    #[test]
    fn ray_from_inside_hits_at_zero() {
        assert_eq!(unit().intersect(&ray(Vec3::ZERO, Vec3::X)), Some(0.0));
    }

    /// The renderer's `Aabb` and `Ray` are the very types from
    /// `simbiguity-geometry`, not look-alikes: a box built here can be
    /// handed to a geometry BVH without conversion. (The box arithmetic
    /// itself is tested in `simbiguity-geometry`'s `aabb::tests`.)
    #[test]
    fn pick_types_are_the_shared_geometry_types() {
        let shared: simbiguity_geometry::Aabb = unit().transformed(&Mat4::IDENTITY);
        let bvh = simbiguity_geometry::Bvh::build(&[shared]);
        let r: simbiguity_geometry::Ray = ray(Vec3::new(0.0, 0.0, 5.0), -Vec3::Z);
        assert_eq!(
            bvh.nearest(&r, |i| [shared][i].intersect(&r)),
            Some((0, 4.0))
        );
    }
}
